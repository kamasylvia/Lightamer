// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/crop.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-05 transcribed to Rust (the params,
// commit, roi pair, distort pair, and CPU process; legacy params, OpenCL,
// presets, the GUI box helpers, and the camera-ratio auto-enable are not
// transcribed).
//! `crop`: change the framing (unit-box crop + export alignment).
//!
//! Upstream anchors (`src/iop/crop.c` @ `0217b5f1d5`): params `:60-68`,
//! `flags()`/`operation_tags()` `:144-154`, `_reduce_aligners`
//! `:304-321`, `_get_crop_offset` `:454-464`, the distort pair `:466-508`,
//! `modify_roi_out` `:520-577`, `modify_roi_in` `:579-595`, `process`
//! `:597-605`, `commit_params` `:620-659`, `init/cleanup_pipe` `:716-729`.
//! The sensor ratio is `dt_image_get_sensor_ratio`
//! (`src/common/image.c:1505-1510`); pixels come from the ported
//! `dt_iop_copy_image_roi` (`src/common/imagebuf.c:188-242`).
//!
//! Documented deviations: (1) the focus + basic-pipe shortcut
//! (`crop.c:628-635`) has no counterpart (no focus, no basic pipe kind)
//! and always takes the main arm; (2) `reload_defaults` preloads the
//! full box because the DNG `usercrop` facts have no reader here, and
//! the camera-ratio auto-enable stays out (C-0).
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
// in-bounds), float/int mixes truncate toward zero like the C casts,
// and the terse names mirror the C locals.

use std::sync::Arc;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule, get_float, get_int,
};
use serde_json::{Map, Value};

/// Minimum crop width/height as a fraction (`MIN_CROP_SIZE`, `crop.c:45`).
pub const MIN_CROP_SIZE: f32 = 0.01;

/// Settings: the unit box + the ratio pair (`crop.c:60-68`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "cx",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cy",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cw",
        ty: ParamType::Float,
    },
    ParamField {
        name: "ch",
        ty: ParamType::Float,
    },
    ParamField {
        name: "ratio_n",
        ty: ParamType::Int,
    },
    ParamField {
        name: "ratio_d",
        ty: ParamType::Int,
    },
];

/// Module descriptor: base group, upstream orders, RGB on both sides,
/// single-instance (upstream `ONE_INSTANCE`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "crop",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 24.5,
            tie: 29,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 30,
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
    Arc::new(CropModule)
}

/// The crop module: stateless, everything seals into the commit.
#[derive(Debug, Default)]
pub struct CropModule;

/// Sealed commit product: the clamped box, the ratio pair, the forced
/// aspect, and the export-pipe fact.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropCommit {
    /// Left edge, clamped (`d->cx`).
    pub cx: f32,
    /// Top edge, clamped (`d->cy`).
    pub cy: f32,
    /// Right edge, clamped (`d->cw`).
    pub cw: f32,
    /// Bottom edge, clamped (`d->ch`).
    pub ch: f32,
    /// Ratio numerator (`d->ratio_n`).
    pub ratio_n: i32,
    /// Ratio denominator (`d->ratio_d`).
    pub ratio_d: i32,
    /// Forced aspect ratio (`d->aspect`).
    pub aspect: f32,
    /// Whether this commit serves an export/thumbnail pipe
    /// (`dt_pipe_is_export || dt_pipe_is_thumb`, `crop.c:538`).
    pub exporting: bool,
}

/// Float clamp (`CLAMPF`, `src/common/math.h:83`): pure ternary, no
/// assignment. NaN falls to `mn`, like the C comparison chain
/// (`f32::clamp` would panic instead).
fn clampf(value: f32, mn: f32, mx: f32) -> f32 {
    if value >= mn {
        if value <= mx { value } else { mx }
    } else {
        mn
    }
}

/// `MAX(1, abs(x))` with defined behavior at `i32::MIN` (C `abs` is
/// undefined there; the ratio inputs never approach it, but the helper
/// keeps the port total).
fn abs_max1(value: i32) -> i32 {
    let mag = if value == i32::MIN {
        i32::MAX
    } else {
        value.abs()
    };
    mag.max(1)
}

/// `_reduce_aligners` (`crop.c:304-321`): strips common factors 7..2,
/// reports whether the reduced pair still aligns.
fn reduce_aligners(align_w: &mut i32, align_h: &mut i32) -> bool {
    let mut w = abs_max1(*align_w);
    let mut h = abs_max1(*align_h);
    for i in (2..=7).rev() {
        while w % i == 0 && h % i == 0 {
            w /= i;
            h /= i;
        }
    }
    *align_w = w;
    *align_h = h;
    w <= 16 && h <= 16 && (w > 1 || h > 1)
}

/// `dt_image_get_sensor_ratio` (`src/common/image.c:1505-1510`).
fn sensor_ratio(p_width: i32, p_height: i32) -> f32 {
    let sw = p_width.max(1) as f32;
    let sh = p_height.max(1) as f32;
    if sw > sh { sw / sh } else { sh / sw }
}

/// `modify_roi_out` (`crop.c:520-577`).
///
/// Note on `:551-558`: upstream computes `width`/`height` (ratio forcing
/// off the longer side) but only feeds them to the debug print — the roi
/// itself is only trimmed by the aligner remainders below. The dead
/// locals are not ported; the roi math is verbatim.
fn compute_roi_out(commit: &CropCommit, rin: Roi) -> Roi {
    let px = rin.width as f32 * commit.cx;
    let py = rin.height as f32 * commit.cy;
    let odx = rin.width as f32 * (commit.cw - commit.cx);
    let ody = rin.height as f32 * (commit.ch - commit.cy);
    let mut rout = Roi::new(
        0.max(px as i32),
        0.max(py as i32),
        4.max(odx as i32),
        4.max(ody as i32),
        rin.scale,
    );
    let aligned = commit.ratio_d != 0 && commit.ratio_n != 0;
    if !commit.exporting || !aligned {
        return rout;
    }
    // (`odx`/`ody` are floored upstream too, but only for the debug print
    // whose locals stay unported — see the note above.)
    let mut align_w = if rout.width >= rout.height {
        commit.ratio_d
    } else {
        commit.ratio_n
    };
    let mut align_h = if rout.width >= rout.height {
        commit.ratio_n
    } else {
        commit.ratio_d
    };
    let exact = reduce_aligners(&mut align_w, &mut align_h);
    let dw = if exact { rout.width % align_w } else { 0 };
    let dh = if exact { rout.height % align_h } else { 0 };
    rout.x += dw / 2;
    rout.y += dh / 2;
    rout.width = 4.max(rout.width - dw);
    rout.height = 4.max(rout.height - dh);
    rout
}

/// `_get_crop_offset` (`crop.c:454-464`): replays `modify_roi_out` over
/// the full-frame input and takes the origin.
fn crop_offset(commit: &CropCommit, buf_in: Roi) -> (f32, f32) {
    let rout = compute_roi_out(commit, buf_in);
    (rout.x as f32, rout.y as f32)
}

/// `modify_roi_in` (`crop.c:579-595`): `x += iw * cx` is int-plus-float,
/// truncation toward zero, then clamped to `[0, floor]`.
fn compute_roi_in(commit: &CropCommit, buf_in: Roi, rout: Roi) -> Roi {
    let iw = buf_in.width as f32 * rout.scale;
    let ih = buf_in.height as f32 * rout.scale;
    let x = (rout.x as f32 + iw * commit.cx) as i32;
    let y = (rout.y as f32 + ih * commit.cy) as i32;
    Roi::new(
        x.clamp(0, iw.floor() as i32),
        y.clamp(0, ih.floor() as i32),
        rout.width,
        rout.height,
        rout.scale,
    )
}

/// Checked process geometry: 4 lanes, planes covering their rois. The
/// regions may differ arbitrarily (copy semantics).
struct ProcessDims {
    rows_out: usize,
    width_out: usize,
}

fn process_dims(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::RoiMismatch(format!(
            "crop needs RGBA planes, got {} in and {} out",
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
                "crop needs non-empty {what} roi, got {}x{}",
                roi.width, roi.height
            )));
        }
        let (w, h) = (u32::try_from(roi.width), u32::try_from(roi.height));
        if w != Ok(plane_w) || h != Ok(plane_h) {
            return Err(PipeError::RoiMismatch(format!(
                "crop {what} roi {}x{} disagrees with its plane {plane_w}x{plane_h}",
                roi.width, roi.height
            )));
        }
    }
    Ok(ProcessDims {
        rows_out: rout.height as usize,
        width_out: rout.width as usize,
    })
}

/// `dt_iop_copy_image_roi` (`src/common/imagebuf.c:188-242`) in f32
/// lanes: the equal-shape fast path, the per-line path, and the
/// per-pixel path with zero fill. Offsets run in `i64` (the C `int`
/// math is undefined on extreme rois; same answers everywhere sane).
fn copy_image_roi(
    output: &mut PlaneMut<'_>,
    input: &Plane<'_>,
    dims: &ProcessDims,
    rin: Roi,
    rout: Roi,
) {
    let (in_stride, out_stride) = (input.stride(), output.stride());
    let out = output.as_mut_slice();
    let input_slice = input.as_slice();
    if rin.width == rout.width && rin.height == rout.height {
        for j in 0..dims.rows_out {
            let src = &input_slice[j * in_stride..j * in_stride + dims.width_out * 4];
            let dst = &mut out[j * out_stride..j * out_stride + dims.width_out * 4];
            dst.copy_from_slice(src);
        }
        return;
    }
    let dy = i64::from(rout.y) - i64::from(rin.y);
    let dx = i64::from(rout.x) - i64::from(rin.x);
    if dx >= 0
        && dy >= 0
        && i64::from(rin.width) - dx >= i64::from(rout.width)
        && i64::from(rin.height) - dy >= i64::from(rout.height)
    {
        for row in 0..dims.rows_out {
            let o = row * out_stride;
            let s = ((row as i64 + dy) as usize) * in_stride + (dx as usize) * 4;
            out[o..o + dims.width_out * 4]
                .copy_from_slice(&input_slice[s..s + dims.width_out * 4]);
        }
        return;
    }
    for row in 0..dims.rows_out {
        for col in 0..dims.width_out {
            let irow = row as i64 + dy;
            let icol = col as i64 + dx;
            let o = row * out_stride + col * 4;
            let avail = irow >= 0
                && irow < i64::from(rin.height)
                && icol >= 0
                && icol < i64::from(rin.width);
            if avail {
                let s = (irow as usize) * in_stride + (icol as usize) * 4;
                out[o..o + 4].copy_from_slice(&input_slice[s..s + 4]);
            } else {
                out[o..o + 4].fill(0.0);
            }
        }
    }
}

fn commit_of(data: &CommitData) -> Result<&CropCommit, PipeError> {
    data.downcast_ref::<CropCommit>()
        .ok_or_else(|| PipeError::Backend("crop commit is foreign".to_owned()))
}

fn get_param_int(params: &Map<String, Value>, name: &str, default: i32) -> Result<i32, PipeError> {
    if params.contains_key(name) {
        let v = get_int(params, name)?;
        i32::try_from(v).map_err(|_| {
            PipeError::InvalidParams(format!("crop '{name}' wants i32, found {v}"))
        })
    } else {
        Ok(default)
    }
}

fn get_param_float(params: &Map<String, Value>, name: &str, default: f32) -> Result<f32, PipeError> {
    if params.contains_key(name) {
        Ok(get_float(params, name)? as f32)
    } else {
        Ok(default)
    }
}

impl IopModule for CropModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        // `commit_params` (`crop.c:620-659`): the focus + basic shortcut
        // (`:628-635`) has no counterpart and always takes the main arm.
        // Missing cells default like `reload_defaults` (full box, -1/-1).
        let cx = clampf(get_param_float(params, "cx", 0.0)?, 0.0, 1.0 - MIN_CROP_SIZE);
        let cy = clampf(get_param_float(params, "cy", 0.0)?, 0.0, 1.0 - MIN_CROP_SIZE);
        let cw = clampf(get_param_float(params, "cw", 1.0)?, MIN_CROP_SIZE, 1.0);
        let ch = clampf(get_param_float(params, "ch", 1.0)?, MIN_CROP_SIZE, 1.0);
        let rn = get_param_int(params, "ratio_n", -1)?;
        let rd = get_param_int(params, "ratio_d", -1)?;
        let aspect = if rn == 0 && (rd == 1 || rd == -1) {
            let (pw, ph) = if let Some(raw) = &image.raw {
                (raw.p_width, raw.p_height)
            } else {
                let w = i32::try_from(image.width).map_err(|_| {
                    PipeError::InvalidParams(format!("crop width {} overflows", image.width))
                })?;
                let h = i32::try_from(image.height).map_err(|_| {
                    PipeError::InvalidParams(format!("crop height {} overflows", image.height))
                })?;
                (w, h)
            };
            let pratio = sensor_ratio(pw, ph);
            if rd > 0 { pratio } else { -pratio }
        } else if rn == 0 {
            0.0
        } else {
            rd as f32 / rn as f32
        };
        Ok(Arc::new(CropCommit {
            cx,
            cy,
            cw,
            ch,
            ratio_n: rn,
            ratio_d: rd,
            aspect,
            exporting: matches!(kind, PipeKind::Export | PipeKind::Thumbnail),
        }))
    }

    fn image_defaults(&self, _image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`crop.c:889-901`): full box + -1/-1, off. The
        // `usercrop` preload reads DNG facts no reader fills here, and the
        // camera-ratio auto-enable (`:903-960`) stays out (C-0).
        let mut out = Map::new();
        for (name, value) in [("cx", 0.0), ("cy", 0.0), ("cw", 1.0), ("ch", 1.0)] {
            out.insert(
                name.to_owned(),
                serde_json::json!({"type": "float", "value": value}),
            );
        }
        for name in ["ratio_n", "ratio_d"] {
            out.insert(name.to_owned(), serde_json::json!({"type": "int", "value": -1}));
        }
        ImageDefaults {
            params: out,
            enabled: false,
        }
    }

    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        let Ok(commit) = commit_of(data) else {
            return rin;
        };
        compute_roi_out(commit, rin)
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, ctx: RoiCtx) -> Roi {
        // The frame comes from `buf_in`, like upstream (`crop.c:587-588`).
        let Ok(commit) = commit_of(data) else {
            return rout;
        };
        compute_roi_in(commit, ctx.buf_in, rout)
    }

    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        // `distort_transform` (`crop.c:466-486`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        let (left, top) = crop_offset(commit, ctx.buf_in);
        if top <= 0.0 && left <= 0.0 {
            return true;
        }
        for pair in pts.as_chunks_mut::<2>().0 {
            pair[0] -= left;
            pair[1] -= top;
        }
        true
    }

    fn distort_backtransform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        // `distort_backtransform` (`crop.c:488-508`).
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        let (left, top) = crop_offset(commit, ctx.buf_in);
        if top <= 0.0 && left <= 0.0 {
            return true;
        }
        for pair in pts.as_chunks_mut::<2>().0 {
            pair[0] += left;
            pair[1] += top;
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
        let _ = commit_of(data)?;
        let dims = process_dims(input, output, rin, rout)?;
        copy_image_roi(output, input, &dims, rin, rout);
        Ok(())
    }
}
