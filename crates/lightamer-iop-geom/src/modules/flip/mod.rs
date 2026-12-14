// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/flip.c @ 932be3daa
// (Copyright (C) 2011-2026 darktable developers).
// Modified for Lightamer: 2026-12-14 re-transcribed from the scaled-mirror
// rewrite (the params, commit, roi pair, distort pair, and CPU process;
// legacy params, OpenCL, presets, and the GUI are not transcribed).
//! `flip` (interface name `orientation`): flip or rotate by 90-degree steps.
//!
//! Upstream anchors (`src/iop/flip.c` @ `932be3daa`): params `:44-49`,
//! `flags()`/`operation_tags()` `:71-81`, `_size`/`_mirror_axis`
//! `:174-191`, `_flip_axis_t`/`_axis` `:193-220`, `_mirror` `:222-261`,
//! `_gather` `:263-290`, the distort pair `:292-365`, `distort_mask`
//! `:367-382`, `modify_roi_out` `:384-398`, `modify_roi_in` `:400-416`,
//! `process` `:420-435`, `commit_params` `:483-498`, `init/cleanup_pipe`
//! `:500-513`.
//!
//! Documented deviations: upstream disables the piece when the resolved
//! orientation is NONE (`flip.c:496-497`); this pipeline has no enabled bit
//! and nodes always process, so NONE renders as the identity (`_gather` with
//! no flip bit and no swap reads the same pixel it writes).
//!
//! Upstream's `_mirror` also has two preview arms this renderer never
//! reaches: `iscale <= 0` (the v1 mask migration's pipe-less piece,
//! `flip.c:236-242`) and `iscale > 1` (the darkroom preview pipe,
//! `:243-257`). There is no preview pipe here — masks ride full-resolution
//! point transforms through [`lightamer_iop_traits::RoiCtx`] — so only the
//! main arm (`:258-260`) is transcribed, fed by
//! [`lightamer_iop_traits::RoiCtx::processed_scale`].
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::doc_markdown,
    clippy::many_single_char_names
)]
// Every site mirrors a C assignment: dims narrow to the i32 C fields,
// buffer subscripts mirror the C offsets (clamped by construction, like the
// C `CLAMP`), and the terse names mirror the C locals.

use std::sync::Arc;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule, get_int,
};
use serde_json::{Map, Value};

/// No rotation (`ORIENTATION_NONE`, `src/common/image.h:140`).
pub const ORIENTATION_NONE: i32 = 0;
/// Vertical flip bit (`ORIENTATION_FLIP_Y`, `:141`).
pub const ORIENTATION_FLIP_Y: i32 = 1;
/// Horizontal flip bit (`ORIENTATION_FLIP_X`, `:142`).
pub const ORIENTATION_FLIP_X: i32 = 2;
/// Transpose bit (`ORIENTATION_SWAP_XY`, `:143`).
pub const ORIENTATION_SWAP_XY: i32 = 4;
/// Autodetect (`ORIENTATION_NULL`, `:139`): commit reads the image.
pub const ORIENTATION_NULL: i32 = -1;

/// Settings: the single orientation cell (`flip.c:44-49`).
static FIELDS: &[ParamField] = &[ParamField {
    name: "orientation",
    ty: ParamType::Int,
}];

/// Module descriptor: base group, upstream orders, RGB on both sides,
/// single-instance (upstream `ONE_INSTANCE`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "flip",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 16.0,
            tie: 18,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 19,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(
        ModuleFlags::TILING
            .union(ModuleFlags::TILING_FULL_ROI)
            .union(ModuleFlags::DISTORT),
    ),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Rgb,
        input: ColorSpace::Rgb,
        output: ColorSpace::Rgb,
    }),
    panel: None,
    history: Some(HistoryKeys {
        aliases: &[],
        multi_instance: false,
        doc_level: false,
    }),
};

/// Builds the module behind a shared pointer (auto-discovery entry).
#[must_use]
pub fn create() -> SharedModule {
    Arc::new(FlipModule)
}

/// The flip module: stateless, everything seals into the commit.
#[derive(Debug, Default)]
pub struct FlipModule;

/// Sealed commit product: the resolved orientation (`0..=7` flip bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlipCommit {
    /// Resolved orientation bits (NULL already mapped through the image).
    pub orientation: i32,
}

/// `_size` (`flip.c:174-186`): the size the scaled buffer is guaranteed to
/// have. A scale that lands exactly on an integer size takes it; otherwise
/// the product is floored after subtracting the float rounding error.
fn axis_size(full: f32, scale: f32) -> i32 {
    let n = (full * scale).round() as i32;
    if n > 0 && ((n as f32) / full - scale).abs() <= scale * f32::EPSILON {
        return n;
    }
    1.max((full * scale * (1.0 - 2.0 * f32::EPSILON)) as i32)
}

/// `_mirror_axis` (`flip.c:187-191`): the mirror axis in whole pixels of the
/// scaled buffer — the closer of `w - 1` and `w` to the ideal
/// `full * scale - 1` (the last pixel of the full-resolution image).
fn mirror_axis(full: f32, scale: f32) -> i32 {
    let w = axis_size(full, scale);
    ((full * scale - 1.0).round() as i32).clamp(w - 1, w)
}

/// One axis of the input read (`_flip_axis_t`, `flip.c:196-199`): output
/// pixel `t` along the output axis that feeds it reads input pixel
/// `b + s * t`, counted from position 0 of the image. `[lo, hi]` is the input
/// range read, clamped to the frame, `len` the output extent and `w` the
/// scaled frame size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FlipAxis {
    b: i32,
    s: i32,
    lo: i32,
    hi: i32,
    len: i32,
    w: i32,
}

/// `_axis` (`flip.c:201-220`): how one input axis is read for `rout`; `full`
/// is measured on `buf_in` (the dimensions-row anchor, never `buf_out`).
fn compute_axis(buf_in: Roi, orientation: i32, rout: Roi, is_x: bool) -> FlipAxis {
    let swap = orientation & ORIENTATION_SWAP_XY != 0;
    let mirrored = orientation & if is_x { ORIENTATION_FLIP_X } else { ORIENTATION_FLIP_Y } != 0;
    let full = if is_x { buf_in.width } else { buf_in.height } as f32;
    // The output axis this input axis comes out on.
    let along_x = is_x != swap;
    let o = if along_x { rout.x } else { rout.y };
    let len = if along_x { rout.width } else { rout.height };
    let w = axis_size(full, rout.scale);
    let s = if mirrored { -1 } else { 1 };
    let b = if mirrored {
        mirror_axis(full, rout.scale) - o
    } else {
        o
    };
    let e = b + s * (len - 1);
    FlipAxis {
        b,
        s,
        lo: b.min(e).clamp(0, w - 1),
        hi: b.max(e).clamp(0, w - 1),
        len,
        w,
    }
}

/// `_mirror` main arm (`flip.c:258-260`): the mirror axes in points, on whole
/// pixels of the scaled buffer (at `scale == 1.0` that is `full - 1`, not
/// `full`). The preview arms (`:236-257`) need a piece outside this renderer
/// and stay untranscribed (see the module doc).
fn mirror_axes(ctx: RoiCtx) -> (f32, f32) {
    let scale = if ctx.processed_scale > 0.0 {
        ctx.processed_scale
    } else {
        1.0
    };
    (
        mirror_axis(ctx.buf_in.width as f32, scale) as f32 / scale,
        mirror_axis(ctx.buf_in.height as f32, scale) as f32 / scale,
    )
}

/// `_gather` (`flip.c:264-290`): `out(i, j)` from `in` through the axes,
/// `channels` per pixel. Reads past the frame replicate the edge pixel, so
/// `rin` and `rout` need not agree (the scaled mirror axis can leave `rin` a
/// pixel narrower than `rout`).
#[expect(clippy::too_many_arguments)] // one C-shaped gather: planes, lanes, rois, swap, axes
fn gather(
    output: &mut PlaneMut<'_>,
    input: &Plane<'_>,
    channels: usize,
    rin: Roi,
    rout: Roi,
    swap: bool,
    ax: &FlipAxis,
    ay: &FlipAxis,
) {
    let out_stride = output.stride();
    let in_stride = input.stride();
    let out = output.as_mut_slice();
    let src = input.as_slice();
    let (ow, oh) = (rout.width as usize, rout.height as usize);
    let (iw, ih) = (rin.width, rin.height);
    for j in 0..oh {
        let jj = j as i32;
        for i in 0..ow {
            let ii = i as i32;
            let x = (ax.b - rin.x + ax.s * if swap { jj } else { ii }).clamp(0, iw - 1);
            let y = (ay.b - rin.y + ay.s * if swap { ii } else { jj }).clamp(0, ih - 1);
            let d = j * out_stride + i * channels;
            let s = y as usize * in_stride + x as usize * channels;
            out[d..d + channels].copy_from_slice(&src[s..s + channels]);
        }
    }
}

/// Checked process geometry: four lanes per pixel, positive rois, and both
/// planes covering their rois. The regions are deliberately not required to
/// be consistent with the orientation: `_gather` clamps every read, which is
/// exactly how a downscaled mirror's narrower input stays legal.
fn check_process(
    input: &Plane<'_>,
    output: &PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<(), PipeError> {
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::RoiMismatch(format!(
            "flip needs RGBA planes, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    for (what, roi, plane_w, plane_h) in [
        ("input", rin, input.width(), input.height()),
        ("output", rout, output.width(), output.height()),
    ] {
        if roi.width <= 0 || roi.height <= 0 {
            return Err(PipeError::RoiMismatch(format!(
                "flip needs non-empty {what} roi, got {}x{}",
                roi.width, roi.height
            )));
        }
        let (w, h) = (u32::try_from(roi.width), u32::try_from(roi.height));
        if w != Ok(plane_w) || h != Ok(plane_h) {
            return Err(PipeError::RoiMismatch(format!(
                "flip {what} roi {}x{} disagrees with its plane {plane_w}x{plane_h}",
                roi.width, roi.height
            )));
        }
    }
    Ok(())
}

fn commit_of(data: &CommitData) -> Result<&FlipCommit, PipeError> {
    data.downcast_ref::<FlipCommit>()
        .ok_or_else(|| PipeError::Backend("flip commit is foreign".to_owned()))
}

impl IopModule for FlipModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        // `commit_params` (`flip.c:483-498`): NULL reads the image
        // (`dt_image_orientation`, `image.h:644-648`); a missing cell
        // defaults to NULL like `reload_defaults`.
        let p = if params.contains_key("orientation") {
            get_int(params, "orientation")?
        } else {
            i64::from(ORIENTATION_NULL)
        };
        let p = i32::try_from(p).map_err(|_| {
            PipeError::InvalidParams(format!("flip 'orientation' wants i32, found {p}"))
        })?;
        let orientation = if p == ORIENTATION_NULL {
            if image.exif.orientation == ORIENTATION_NULL {
                ORIENTATION_NONE
            } else {
                image.exif.orientation
            }
        } else {
            p
        };
        Ok(Arc::new(FlipCommit { orientation }))
    }

    fn image_defaults(&self, image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`flip.c:552-582`): NULL params + reset-enabled
        // (`:556-558`), but `commit_params` (`:491-497`) disables the piece
        // when the resolved orientation is NONE — and this commit has no
        // enabled bit to clear, so the hook answers the post-commit effective
        // state: on exactly when autodetect resolves off NONE. The database
        // legacy-flip migration (`:560-581`) has no counterpart.
        let mut out = Map::new();
        out.insert(
            "orientation".to_owned(),
            serde_json::json!({"type": "int", "value": ORIENTATION_NULL}),
        );
        let resolved = if image.exif.orientation == ORIENTATION_NULL {
            ORIENTATION_NONE
        } else {
            image.exif.orientation
        };
        ImageDefaults {
            params: out,
            enabled: resolved != ORIENTATION_NONE,
        }
    }

    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        // `modify_roi_out` (`flip.c:384-398`).
        let Ok(commit) = commit_of(data) else {
            return rin;
        };
        if commit.orientation & ORIENTATION_SWAP_XY != 0 {
            Roi::new(rin.x, rin.y, rin.height, rin.width, rin.scale)
        } else {
            rin
        }
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, ctx: RoiCtx) -> Roi {
        // `modify_roi_in` (`flip.c:400-416`): the frame is `buf_in` (never
        // `buf_out`), and the read range is the axis's clamped `[lo, hi]`.
        let Ok(commit) = commit_of(data) else {
            return rout;
        };
        let ax = compute_axis(ctx.buf_in, commit.orientation, rout, true);
        let ay = compute_axis(ctx.buf_in, commit.orientation, rout, false);
        Roi::new(
            ax.lo,
            ay.lo,
            ax.hi - ax.lo + 1,
            ay.hi - ay.lo + 1,
            rout.scale,
        )
    }

    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        // `distort_transform` (`flip.c:292-328`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.orientation == 0 {
            return true;
        }
        let (mx, my) = mirror_axes(ctx);
        for pair in pts.as_chunks_mut::<2>().0 {
            let mut x = pair[0];
            let mut y = pair[1];
            if commit.orientation & ORIENTATION_FLIP_X != 0 {
                x = mx - pair[0];
            }
            if commit.orientation & ORIENTATION_FLIP_Y != 0 {
                y = my - pair[1];
            }
            if commit.orientation & ORIENTATION_SWAP_XY != 0 {
                (x, y) = (y, x);
            }
            pair[0] = x;
            pair[1] = y;
        }
        true
    }

    fn distort_backtransform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        // `distort_backtransform` (`flip.c:330-365`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.orientation == 0 {
            return true;
        }
        let (mx, my) = mirror_axes(ctx);
        for pair in pts.as_chunks_mut::<2>().0 {
            let (mut x, mut y);
            if commit.orientation & ORIENTATION_SWAP_XY != 0 {
                y = pair[0];
                x = pair[1];
            } else {
                x = pair[0];
                y = pair[1];
            }
            if commit.orientation & ORIENTATION_FLIP_X != 0 {
                x = mx - x;
            }
            if commit.orientation & ORIENTATION_FLIP_Y != 0 {
                y = my - y;
            }
            pair[0] = x;
            pair[1] = y;
        }
        true
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        state: &mut PipeState,
    ) -> Result<(), PipeError> {
        // `process` (`flip.c:420-435`): the axes measure against the piece's
        // full-frame input anchor (`piece->buf_in`), not the render region.
        let commit = commit_of(data)?;
        check_process(input, output, rin, rout)?;
        let ax = compute_axis(state.buf_in, commit.orientation, rout, true);
        let ay = compute_axis(state.buf_in, commit.orientation, rout, false);
        let swap = commit.orientation & ORIENTATION_SWAP_XY != 0;
        let channels = input.channels() as usize;
        gather(output, input, channels, rin, rout, swap, &ax, &ay);
        Ok(())
    }
}
