// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/flip.c @ 0217b5f1d5
// (Copyright (C) 2011-2026 darktable developers).
// Modified for Lightamer: 2026-12-05 transcribed to Rust (the params,
// commit, roi pair, distort pair, and CPU process; legacy params, OpenCL,
// presets, and the GUI are not transcribed).
//! `flip` (interface name `orientation`): flip or rotate by 90-degree steps.
//!
//! Upstream anchors (`src/iop/flip.c` @ `0217b5f1d5`): params `:44-49`,
//! `flags()`/`operation_tags()` `:86-95`, `get_corner`/`adjust_aabb`
//! `:56-69`, `backtransform` `:183-212`, the distort pair `:214-281`,
//! `modify_roi_out` `:299-313`, `modify_roi_in` `:315-350`, `process`
//! `:354-370`, `commit_params` `:410-425`, `init/cleanup_pipe` `:427-440`.
//! Pixels come from the ported `dt_imageio_flip_buffers`
//! (`src/imageio/imageio.c:881-929`).
//!
//! Documented deviation: upstream disables the piece when the resolved
//! orientation is NONE (`flip.c:423-424`); this pipeline has no enabled
//! bit and nodes always process, so NONE renders as the identity (the
//! same memcpy shape `dt_imageio_flip_buffers` takes for 0).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::doc_markdown
)]
// Every site mirrors a C assignment: dims narrow to the i32 C fields,
// buffer subscripts mirror the C offsets (the dims gate proves them
// in-bounds), and the terse names mirror the C locals.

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

/// Corner `i` of the `aabb` (`flip.c:57-61`).
fn get_corner(aabb: &[i32; 4], i: i32) -> [i32; 2] {
    let mut p = [0, 0];
    for k in 0..2i32 {
        p[k as usize] = aabb[(2 * ((i >> k) & 1) + k) as usize];
    }
    p
}

/// Folds point `p` into the `aabb` (`flip.c:63-69`).
fn adjust_aabb(p: [i32; 2], aabb: &mut [i32; 4]) {
    aabb[0] = aabb[0].min(p[0]);
    aabb[1] = aabb[1].min(p[1]);
    aabb[2] = aabb[2].max(p[0]);
    aabb[3] = aabb[3].max(p[1]);
}

/// Backtransforms one corner (`flip.c:183-212`).
fn backtransform(point: [i32; 2], orientation: i32, iw: i32, ih: i32) -> [i32; 2] {
    let (mut iw, mut ih) = (iw, ih);
    let mut o;
    if orientation & ORIENTATION_SWAP_XY != 0 {
        o = [point[1], point[0]];
        (iw, ih) = (ih, iw);
    } else {
        o = [point[0], point[1]];
    }
    if orientation & ORIENTATION_FLIP_X != 0 {
        o[0] = iw - o[0] - 1;
    }
    if orientation & ORIENTATION_FLIP_Y != 0 {
        o[1] = ih - o[1] - 1;
    }
    o
}

/// `modify_roi_in` (`flip.c:315-350`): backtransforms the output corners
/// into the input frame sized `buf_w` by `buf_h` at `scale`.
fn compute_roi_in(orientation: i32, buf_w: i32, buf_h: i32, rout: Roi) -> Roi {
    // C passes `buf_out.width * scale` (float) into `int32_t` params:
    // truncation toward zero.
    let iw = (buf_w as f32 * rout.scale) as i32;
    let ih = (buf_h as f32 * rout.scale) as i32;
    debug_assert!(iw >= 0 && ih >= 0, "frame dims stay far below 2^31");
    let aabb = [
        rout.x,
        rout.y,
        rout.x + rout.width - 1,
        rout.y + rout.height - 1,
    ];
    let mut aabb_in = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for c in 0..4 {
        let p = get_corner(&aabb, c);
        let o = backtransform(p, orientation, iw, ih);
        adjust_aabb(o, &mut aabb_in);
    }
    Roi::new(
        aabb_in[0],
        aabb_in[1],
        aabb_in[2] - aabb_in[0] + 1,
        aabb_in[3] - aabb_in[1] + 1,
        rout.scale,
    )
}

/// Checked process geometry: 4 lanes, planes covering their rois, and the
/// input/output dims consistent with the orientation.
struct ProcessDims {
    rows: usize,
    width: usize,
}

/// `process` geometry gate (`flip.c:354-370` shape): without SWAP the
/// regions match, with SWAP they transpose.
fn process_dims(
    orientation: i32,
    input: &Plane<'_>,
    output: &PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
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
    let swapped = orientation & ORIENTATION_SWAP_XY != 0;
    let consistent = if swapped {
        rin.width == rout.height && rin.height == rout.width
    } else {
        rin.width == rout.width && rin.height == rout.height
    };
    if !consistent {
        return Err(PipeError::RoiMismatch(format!(
            "flip orientation {orientation} needs rin {}x{} to {} rout {}x{}",
            rin.width,
            rin.height,
            if swapped { "transpose" } else { "match" },
            rout.width,
            rout.height
        )));
    }
    Ok(ProcessDims {
        rows: rin.height as usize,
        width: rin.width as usize,
    })
}

/// `dt_imageio_flip_buffers` (`src/imageio/imageio.c:881-929`) in f32
/// lanes: `bpp` is 4, strides are the planes' own.
fn flip_buffers(
    output: &mut PlaneMut<'_>,
    input: &Plane<'_>,
    dims: &ProcessDims,
    orientation: i32,
) {
    let (in_stride, out_stride) = (input.stride(), output.stride());
    let out = output.as_mut_slice();
    let input_slice = input.as_slice();
    if orientation == 0 {
        for j in 0..dims.rows {
            let src = &input_slice[j * in_stride..j * in_stride + dims.width * 4];
            let dst = &mut out[j * out_stride..j * out_stride + dims.width * 4];
            dst.copy_from_slice(src);
        }
        return;
    }
    // The C walk (`:898-916`) steps byte offsets through a tight output;
    // here the same walk runs in output pixels so strided planes work:
    // without SWAP the input col/row steps move along the output col/row,
    // with SWAP they cross. Verified term by term against the C offsets.
    let (wd, ht) = (dims.width as isize, dims.rows as isize);
    let (mut ii, mut jj) = (0isize, 0isize);
    let swapped = orientation & ORIENTATION_SWAP_XY != 0;
    // Step magnitudes in pixels (only the signs are read below).
    let (mut si, mut sj) = if swapped { (ht, 1) } else { (1, wd) };
    if orientation & ORIENTATION_FLIP_Y != 0 {
        jj = ht - jj - 1;
        sj = -sj;
    }
    if orientation & ORIENTATION_FLIP_X != 0 {
        ii = wd - ii - 1;
        si = -si;
    }
    // Output pixel of input (i, j): base + col step * i + row step * j.
    let (base, step_i, step_j) = if swapped {
        ((ii, jj), (si.signum(), 0), (0, sj.signum()))
    } else {
        ((jj, ii), (0, si.signum()), (sj.signum(), 0))
    };
    for j in 0..dims.rows {
        let j = j as isize;
        for i in 0..dims.width {
            let i = i as isize;
            let row = (base.0 + step_j.0 * j + step_i.0 * i) as usize;
            let col = (base.1 + step_j.1 * j + step_i.1 * i) as usize;
            let o = row * out_stride + col * 4;
            let s = (j as usize) * in_stride + (i as usize) * 4;
            out[o..o + 4].copy_from_slice(&input_slice[s..s + 4]);
        }
    }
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
        // `commit_params` (`flip.c:410-425`): NULL reads the image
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
        // `reload_defaults` (`flip.c:479-486`): NULL params + reset-enabled,
        // but `commit_params` (`:411-424`) disables the piece when the
        // resolved orientation is NONE — and this commit has no enabled bit
        // to clear, so the hook answers the post-commit effective state: on
        // exactly when autodetect resolves off NONE. The database
        // legacy-flip migration (`:487-508`) has no counterpart.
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
        // `modify_roi_out` (`flip.c:299-313`).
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
        // `modify_roi_in` (`flip.c:315-350`): the frame comes from
        // `buf_out`, like upstream (`:338-339`).
        let Ok(commit) = commit_of(data) else {
            return rout;
        };
        compute_roi_in(
            commit.orientation,
            ctx.buf_out.width,
            ctx.buf_out.height,
            rout,
        )
    }

    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        // `distort_transform` (`flip.c:214-247`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.orientation == 0 {
            return true;
        }
        let (w, h) = (ctx.buf_in.width as f32, ctx.buf_in.height as f32);
        for pair in pts.as_chunks_mut::<2>().0 {
            let mut x = pair[0];
            let mut y = pair[1];
            if commit.orientation & ORIENTATION_FLIP_X != 0 {
                x = w - pair[0];
            }
            if commit.orientation & ORIENTATION_FLIP_Y != 0 {
                y = h - pair[1];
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
        // `distort_backtransform` (`flip.c:249-281`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.orientation == 0 {
            return true;
        }
        let (w, h) = (ctx.buf_in.width as f32, ctx.buf_in.height as f32);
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
                x = w - x;
            }
            if commit.orientation & ORIENTATION_FLIP_Y != 0 {
                y = h - y;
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
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let commit = commit_of(data)?;
        let dims = process_dims(commit.orientation, input, output, rin, rout)?;
        flip_buffers(output, input, &dims, commit.orientation);
        Ok(())
    }
}
