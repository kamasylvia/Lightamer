// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/common/interpolation.c @ 0217b5f1d5
// (Copyright (C) 2012-2026 darktable developers). Modified for Lightamer:
// 2026-12-03 transcribed to Rust (the CPU scalar path: `_maketaps_*`,
// `_compute_upsampling_kernel`, `_compute_downsampling_kernel`,
// `dt_interpolation_compute_pixel4c`, `_prepare_resampling_plan`,
// `_resample`, `dt_interpolation_resample{,_roi,_tile}`; the OpenCL path,
// `dt_interpolation_resample_mask`, and the single-sample
// `dt_interpolation_compute_sample` are not transcribed).
//! CPU image resampling: the shared scaling engine.
//!
//! Upstream anchors (`src/common/interpolation.c` @ `0217b5f1d5`):
//! `_maketaps_bilinear` `:161-187`, `_maketaps_bicubic` `:193-258`,
//! `_maketaps_lanczos` `:304-374`, `dt_interpolator[]` `:387-408`,
//! `_compute_upsampling_kernel` `:414-436`,
//! `_compute_downsampling_kernel` `:449-482`, `dt_interpolation_compute_pixel4c`
//! `:582-680`, `_prepare_resampling_plan` `:796-976`, `_resample`
//! `:992-1171`, `dt_interpolation_resample{,_roi,_tile}` `:1176-1220`.
//!
//! Every float operation mirrors the C evaluation order (no FMA: the oracle
//! builds with `-ffp-contract=off`, and this port never calls `mul_add`),
//! including the 4-at-a-time tap accumulation, the per-axis kernel-norm
//! reciprocal, and the power-of-two vertical reduction tree. Output rows are
//! independent, so the row loop runs over `rayon` with bitwise-identical
//! results at any thread count.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::doc_markdown,
    clippy::needless_range_loop
)]
// Taps narrow to the f32 C fields, plan sizes fit `i32` (roi widths are
// `i32`), and kernel/index loops mirror the C index arithmetic — every
// site ports a C loop by index, so iterator rewrites would hide drift.

use std::fmt;

use rayon::prelude::*;

use lightamer_geom::Roi;

/// Resampling filter, mirroring `dt_interpolation_type`
/// (`src/common/interpolation.h:32-44` @ `0217b5f1d5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InterpolatorKind {
    /// `bilinear` (tent filter, half width 1).
    Bilinear,
    /// `bicubic` (Catmull-Rom `-0.5`, half width 2).
    Bicubic,
    /// `lanczos2` (2 lobes, half width 2).
    Lanczos2,
    /// `lanczos3` (3 lobes, half width 3). The default, matching
    /// `plugins/lighttable/export/pixel_interpolator` in
    /// `data/darktableconfig.xml.in`.
    #[default]
    Lanczos3,
}

impl InterpolatorKind {
    /// Internal name, mirroring `dt_interpolator[].name`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bilinear => "bilinear",
            Self::Bicubic => "bicubic",
            Self::Lanczos2 => "lanczos2",
            Self::Lanczos3 => "lanczos3",
        }
    }

    /// Parses an internal name; [`None`] for anything else.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        // Byte compare, no allocation.
        if name.as_bytes() == b"bilinear" {
            Some(Self::Bilinear)
        } else if name.as_bytes() == b"bicubic" {
            Some(Self::Bicubic)
        } else if name.as_bytes() == b"lanczos2" {
            Some(Self::Lanczos2)
        } else if name.as_bytes() == b"lanczos3" {
            Some(Self::Lanczos3)
        } else {
            None
        }
    }

    /// Kernel half width, mirroring `dt_interpolator[].width`. Public: the
    /// `lens` module's ROI math reads the warp filter's width (bicubic: 2).
    #[must_use]
    pub const fn half_width(self) -> usize {
        match self {
            Self::Bilinear => 1,
            Self::Bicubic | Self::Lanczos2 => 2,
            Self::Lanczos3 => 3,
        }
    }
}

/// Why resampling refused the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterpolationError {
    /// Either roi has a zero width or height.
    EmptyRoi,
    /// The input buffer is short for its roi (`need` vs `have` floats).
    InputTooSmall {
        /// Required floats (`width * height * 4`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
    /// The output buffer is short for its roi (`need` vs `have` floats).
    OutputTooSmall {
        /// Required floats (`width * height * 4`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
    /// The sample lane is not an RGBA lane (`lane` vs 4 lanes).
    BadLane {
        /// Requested lane.
        lane: u32,
    },
}

impl fmt::Display for InterpolationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyRoi => write!(f, "interpolation roi is empty"),
            Self::InputTooSmall { need, have } => {
                write!(f, "input holds {have} floats, roi needs {need}")
            }
            Self::OutputTooSmall { need, have } => {
                write!(f, "output holds {have} floats, roi needs {need}")
            }
            Self::BadLane { lane } => write!(f, "interpolation lane {lane} is not an RGBA lane"),
        }
    }
}

impl std::error::Error for InterpolationError {}

/// Floats one roi holds: `width * height * 4` in `u64`, never wrapping.
fn roi_floats(roi: &Roi) -> u64 {
    u64::from(roi.width.max(0) as u32) * u64::from(roi.height.max(0) as u32) * 4
}

/// Checks both rois are non-empty and both buffers hold their rois.
fn check_buffers(
    out: &[f32],
    roi_out: &Roi,
    in_buf: &[f32],
    roi_in: &Roi,
) -> Result<(), InterpolationError> {
    if roi_out.width <= 0 || roi_out.height <= 0 || roi_in.width <= 0 || roi_in.height <= 0 {
        return Err(InterpolationError::EmptyRoi);
    }
    let need_in = roi_floats(roi_in);
    if (in_buf.len() as u64) < need_in {
        return Err(InterpolationError::InputTooSmall {
            need: need_in,
            have: in_buf.len() as u64,
        });
    }
    let need_out = roi_floats(roi_out);
    if (out.len() as u64) < need_out {
        return Err(InterpolationError::OutputTooSmall {
            need: need_out,
            have: out.len() as u64,
        });
    }
    Ok(())
}

/// `_clip` (`interpolation.c:74-128`) at `RESAMPLING_BORDER_MODE`
/// (`BORDER_REPLICATE`): clamps into `[min, max]`.
fn clip(i: i32, min: i32, max: i32) -> i32 {
    i.clamp(min, max)
}

/// `_mirror` (`interpolation.c:492-500`): single-step mirror for
/// [`compute_pixel4c`]. The trailing clamp only bites where C reads out of
/// bounds (an image narrower than the kernel); in-bounds results are exact.
fn mirror(i: i64, max: i64) -> i64 {
    let once = if i < 0 {
        -i
    } else if i > max {
        max - (i - max)
    } else {
        i
    };
    once.clamp(0, max)
}

/// One bilinear tap (`_maketaps_bilinear`, `interpolation.c:161-187`).
fn tap_bilinear(v: f32) -> f32 {
    1.0 - v.abs()
}

/// One bicubic tap (`_maketaps_bicubic`, `interpolation.c:193-258`):
/// Catmull-Rom with `-0.5`, same operation order as the C lanes.
fn tap_bicubic(v: f32) -> f32 {
    let vt_abs = v.abs();
    let t2 = v * v;
    let t5 = 5.0 * vt_abs;
    let mt2_add_t5_sub_8 = t5 - 8.0 - t2;
    let b = vt_abs * mt2_add_t5_sub_8 + 4.0;
    let r12 = b * 0.5;
    let t23 = 3.0 * t2 - t5;
    let e = t23 * vt_abs + 2.0;
    let r01 = e * 0.5;
    if vt_abs <= 1.0 { r01 } else { r12 }
}

/// `dt_vector_sin` (`src/common/math.h:813-838` @ `0217b5f1d5`), scalar: the
/// `[-pi, pi]` rational sine approximation, same operation order.
fn vector_sin(arg: f32) -> f32 {
    // `4 / (M_PI_F * M_PI_F)` in f32, like the C static const.
    let pi = core::f32::consts::PI;
    let a = 4.0 / (pi * pi);
    let abs_arg = arg.abs();
    let scaled = a * arg * (pi - abs_arg);
    let abs_scaled = scaled.abs();
    scaled * (0.225 * (abs_scaled - 1.0) + 1.0)
}

/// One Lanczos tap (`_maketaps_lanczos`, `interpolation.c:304-374`), same
/// operation order as the C lanes.
fn tap_lanczos(v: f32, width: f32) -> f32 {
    const EPS: f32 = 1e-9;
    let pi = core::f32::consts::PI;
    let a = v as i32;
    let r = v - a as f32;
    let sign = if a & 1 != 0 { -1.0 } else { 1.0 };
    let sine1 = vector_sin(pi * r);
    let sine2 = vector_sin(pi * v / width);
    let num = width * sign * sine1 * sine2 + EPS;
    let denom = pi * pi * v * v + EPS;
    num / denom
}

/// Tap-function selector: `width` only reaches the Lanczos arm.
fn tap(kind: InterpolatorKind, v: f32, width: f32) -> f32 {
    match kind {
        InterpolatorKind::Bilinear => tap_bilinear(v),
        InterpolatorKind::Bicubic => tap_bicubic(v),
        InterpolatorKind::Lanczos2 | InterpolatorKind::Lanczos3 => tap_lanczos(v, width),
    }
}

/// Fills `taps` runs-of-4 like the C `_maketaps_*`: `vt` starts at
/// `first_tap + lane * interval` and advances by `4 * interval` per run, so
/// the tap arguments accumulate exactly as upstream. `taps` must hold the
/// padded `num_taps.div_ceil(4) * 4` entries (the C scratchpad overruns the
/// same way); only the first `num_taps` are read back.
fn maketaps(
    kind: InterpolatorKind,
    taps: &mut [f32],
    num_taps: usize,
    width: f32,
    first_tap: f32,
    interval: f32,
) {
    let mut vt = [
        first_tap,
        first_tap + interval,
        first_tap + 2.0 * interval,
        first_tap + 3.0 * interval,
    ];
    let iter = 4.0 * interval;
    let runs = num_taps.div_ceil(4);
    for i in 0..runs {
        for c in 0..4 {
            taps[i * 4 + c] = tap(kind, vt[c], width);
            vt[c] += iter;
        }
    }
}

/// `_compute_upsampling_kernel` (`interpolation.c:414-436`): fills the
/// `2 * half_width` taps for input position `t`, returning the kernel norm
/// and the first contributing input index.
fn upsampling_kernel(kind: InterpolatorKind, kernel: &mut [f32], t: f32) -> (f32, i32) {
    let half = kind.half_width();
    let first = t.floor() as i32 - half as i32 + 1;
    let shifted = t - first as f32;
    maketaps(kind, kernel, 2 * half, half as f32, shifted, -1.0);
    // Bilinear/bicubic norms are 1.0 by construction; Lanczos sums its taps
    // (`_maketaps_lanczos` tail), like the C return values.
    let norm = match kind {
        InterpolatorKind::Bilinear | InterpolatorKind::Bicubic => 1.0,
        InterpolatorKind::Lanczos2 | InterpolatorKind::Lanczos3 => {
            let mut norm = 0.0;
            for i in 0..2 * half {
                norm += kernel[i];
            }
            norm
        }
    };
    (norm, first)
}

/// `_compute_downsampling_kernel` (`interpolation.c:449-482`): fills the
/// taps for output position `xout` at `outoinratio`, returning the tap count
/// and the first contributing input index.
fn downsampling_kernel(
    kind: InterpolatorKind,
    kernel: &mut [f32],
    outoinratio: f32,
    xout: f32,
) -> (usize, i32) {
    let half = kind.half_width();
    let w = half as f32;
    let xin = ((xout - w) / outoinratio).ceil();
    let first = xin as i32;
    let t = xin * outoinratio - xout;
    let taps = ((w - t) / outoinratio) as i32;
    // Upstream casts straight to `int` (always >= 1 where the plan runs);
    // the clamp only guards float edge dust and never changes a real count.
    let taps = taps.max(1) as usize;
    maketaps(kind, kernel, taps, w, t, outoinratio);
    (taps, first)
}

/// One-axis resampling plan (`_prepare_resampling_plan`,
/// `interpolation.c:796-976`): per-output-pixel tap counts, normalized
/// kernels, and clipped input indices, plus the per-pixel start triplets.
struct Plan {
    lengths: Vec<i32>,
    kernel: Vec<f32>,
    index: Vec<i32>,
    meta: Vec<i32>,
}

/// Builds one axis plan over `out` output pixels from `input` input pixels.
/// [`None`] at `scale == 1.0`: no resampling required (the caller copies).
fn prepare_plan(
    kind: InterpolatorKind,
    input: i32,
    out: i32,
    shift: f32,
    scale: f32,
) -> Option<Plan> {
    if scale == 1.0 {
        return None;
    }
    let half = kind.half_width();
    // Worst case per pixel, like `maxtapsapixel` (only sizes scratch here).
    let max_taps = if scale > 1.0 {
        2 * half
    } else {
        (2.0 * half as f32 / scale).ceil() as usize
    };
    let out_usize = out.max(0) as usize;
    let mut plan = Plan {
        lengths: Vec::with_capacity(out_usize),
        kernel: Vec::with_capacity(max_taps * out_usize),
        index: Vec::with_capacity(max_taps * out_usize),
        meta: Vec::with_capacity(3 * out_usize),
    };
    let mut scratch = vec![0.0f32; max_taps.div_ceil(4) * 4 + 4];
    let upscale = scale > 1.0;
    for x in 0..out {
        plan.meta.push(plan.lengths.len() as i32);
        plan.meta.push(plan.kernel.len() as i32);
        plan.meta.push(plan.index.len() as i32);
        let (taps, first) = if upscale {
            let fx = (shift + x as f32) / scale;
            let (_, first) = upsampling_kernel(kind, &mut scratch, fx);
            (2 * half, first)
        } else {
            downsampling_kernel(kind, &mut scratch, scale, shift + x as f32)
        };
        // `BORDER_REPLICATE` keeps every tap (`_prepare_tap_boundaries`
        // leaves `0..filterwidth`); only `BORDER_CLAMP` trims.
        plan.lengths.push(taps as i32);
        let mut norm = 0.0;
        for tap in 0..taps {
            norm += scratch[tap];
        }
        norm = 1.0 / norm;
        for tap in 0..taps {
            plan.kernel.push(scratch[tap] * norm);
            plan.index.push(clip(first + tap as i32, 0, input - 1));
        }
    }
    Some(plan)
}

/// `_roundToNextPowerOfTwo` (`interpolation.c:978-988`).
fn round_to_next_power_of_two(mut x: u32) -> u32 {
    x = x.wrapping_sub(1);
    x |= x >> 1;
    x |= x >> 2;
    x |= x >> 4;
    x |= x >> 8;
    x |= x >> 16;
    x.wrapping_add(1)
}

/// Core resampler (`_resample`, `interpolation.c:992-1171`): `xshift` /
/// `yshift` place the first output pixel, exactly as the three public entry
/// points pass them. Buffers hold exactly their rois; the output rows run in
/// parallel over `rayon` (rows are independent, so any thread count computes
/// bitwise-identical pixels).
#[expect(clippy::similar_names)]
// Index names mirror the C locals (`vlidx`/`vkidx`/`viidx`) so the port
// diffs line by line; renaming would hide transcription drift.
fn resample_inner(
    kind: InterpolatorKind,
    out: &mut [f32],
    roi_out: &Roi,
    in_buf: &[f32],
    roi_in: &Roi,
    xshift: f32,
    yshift: f32,
) {
    let out_w = roi_out.width;
    let out_h = roi_out.height;
    let in_w = roi_in.width;
    let out_stride = out_w as usize * 4;
    let in_stride = in_w as usize * 4;

    // Fast path for 1:1 copy, only the crop can change.
    if roi_out.scale == 1.0 {
        let dx = roi_out.x.max(0);
        let dy = roi_out.y.max(0);
        let cp_floats = (4 * 0.max(out_w.min(in_w - dx))) as usize;
        let rows = out_h as usize;
        out.par_chunks_mut(out_stride)
            .take(rows)
            .enumerate()
            .for_each(|(row, o)| {
                let row = row as i32;
                // A past-the-frame origin copies nothing: the C arm memcpys
                // 0 bytes there (`cp_width` clamps to 0 and the source row
                // pointer may overhang); slicing would panic, so zero-fill.
                let src_y = row + dy;
                if src_y >= 0 && src_y < roi_in.height && dx < roi_in.width && cp_floats > 0 {
                    let base = (src_y as usize * in_stride) + (dx as usize * 4);
                    let end = base + cp_floats;
                    if end <= in_buf.len() {
                        o[..cp_floats].copy_from_slice(&in_buf[base..end]);
                        o[cp_floats..out_stride].fill(0.0);
                        return;
                    }
                }
                o[..out_stride].fill(0.0);
            });
        return;
    }

    let hplan = prepare_plan(kind, in_w, out_w, xshift, roi_out.scale);
    let vplan = prepare_plan(kind, roi_in.height, out_h, yshift, roi_out.scale);
    // Both plans exist: `scale != 1.0` took the early return above, and the
    // axis lengths are positive (checked by the caller).
    let (Some(hplan), Some(vplan)) = (hplan, vplan) else {
        return;
    };
    let mut vmax = 0i32;
    for y in 0..out_h as usize {
        vmax = vmax.max(vplan.lengths[y]);
    }
    let vtaps = round_to_next_power_of_two(vmax.max(1) as u32) as usize;

    out.par_chunks_mut(out_stride)
        .take(out_h as usize)
        .enumerate()
        .for_each(|(oy, orow)| {
            // Per-row reduction buffer (`dt_alloc_perthread` hands each C
            // thread one; rows never share state either way).
            let mut buffer = vec![0.0f32; vtaps * 4];
            let vlidx = vplan.meta[3 * oy];
            let mut vkidx = vplan.meta[3 * oy + 1] as usize;
            let mut viidx = vplan.meta[3 * oy + 2] as usize;
            let vl = vplan.lengths[vlidx as usize] as usize;
            let vkidx_base = vkidx;
            let viidx_base = viidx;
            let mut hkidx = 0usize;
            for ox in 0..out_w as usize {
                let hl = hplan.lengths[ox] as usize;
                for iy in 0..vl {
                    let vrow = vplan.index[viidx] as usize * in_stride;
                    viidx += 1;
                    let mut vhs = [0.0f32; 4];
                    for _ix in 0..hl {
                        let base = vrow + hplan.index[hkidx] as usize * 4;
                        let htap = hplan.kernel[hkidx];
                        hkidx += 1;
                        for c in 0..4 {
                            vhs[c] += in_buf[base + c] * htap;
                        }
                    }
                    let vtap = vplan.kernel[vkidx];
                    vkidx += 1;
                    for c in 0..4 {
                        buffer[iy * 4 + c] = vhs[c] * vtap;
                    }
                    hkidx -= hl;
                }
                // The power-of-two reduction tree, zero-padded past `vl`.
                for iy in vl..vtaps {
                    for c in 0..4 {
                        buffer[iy * 4 + c] = 0.0;
                    }
                }
                let mut offset = vtaps / 2;
                while offset > 0 {
                    for iy in 0..offset {
                        for c in 0..4 {
                            buffer[iy * 4 + c] += buffer[(iy + offset) * 4 + c];
                        }
                    }
                    offset >>= 1;
                }
                for c in 0..4 {
                    orow[ox * 4 + c] = buffer[c];
                }
                viidx = viidx_base;
                vkidx = vkidx_base;
                hkidx += hl;
            }
        });
}

/// Resamples `in_buf` (`roi_in`) into `out` (`roi_out`) with `kind`
/// (`dt_interpolation_resample`, `interpolation.c:1176-1183`): the first
/// output pixel sits at `(max(0, roi_out.x), max(0, roi_out.y))`.
///
/// # Errors
///
/// [`InterpolationError::EmptyRoi`] for a zero-sized roi, or
/// [`InterpolationError::InputTooSmall`] /
/// [`InterpolationError::OutputTooSmall`] for a short buffer.
pub fn resample(
    kind: InterpolatorKind,
    out: &mut [f32],
    roi_out: &Roi,
    in_buf: &[f32],
    roi_in: &Roi,
) -> Result<(), InterpolationError> {
    check_buffers(out, roi_out, in_buf, roi_in)?;
    resample_inner(
        kind,
        out,
        roi_out,
        in_buf,
        roi_in,
        roi_out.x.max(0) as f32,
        roi_out.y.max(0) as f32,
    );
    Ok(())
}

/// Resamples one roi (`dt_interpolation_resample_roi`,
/// `interpolation.c:1190-1203`): the buffers hold exactly their rois, so
/// the `x`/`y` offsets zero out (the export path).
///
/// # Errors
///
/// Same as [`resample`].
pub fn resample_roi(
    kind: InterpolatorKind,
    out: &mut [f32],
    roi_out: &Roi,
    in_buf: &[f32],
    roi_in: &Roi,
) -> Result<(), InterpolationError> {
    check_buffers(out, roi_out, in_buf, roi_in)?;
    let mut oroi = *roi_out;
    oroi.x = 0;
    oroi.y = 0;
    let mut iroi = *roi_in;
    iroi.x = 0;
    iroi.y = 0;
    resample_inner(kind, out, &oroi, in_buf, &iroi, 0.0, 0.0);
    Ok(())
}

/// Resamples one tile of a larger resampling
/// (`dt_interpolation_resample_tile`, `interpolation.c:1205-1220`): the roi
/// offsets place the tile in the full image, and the tile samples where the
/// full image does.
///
/// # Errors
///
/// Same as [`resample`].
pub fn resample_tile(
    kind: InterpolatorKind,
    out: &mut [f32],
    roi_out: &Roi,
    in_buf: &[f32],
    roi_in: &Roi,
) -> Result<(), InterpolationError> {
    check_buffers(out, roi_out, in_buf, roi_in)?;
    let mut oroi = *roi_out;
    oroi.x = 0;
    oroi.y = 0;
    let mut iroi = *roi_in;
    iroi.x = 0;
    iroi.y = 0;
    resample_inner(
        kind,
        out,
        &oroi,
        in_buf,
        &iroi,
        roi_out.x as f32 - roi_in.x as f32 * roi_out.scale,
        roi_out.y as f32 - roi_in.y as f32 * roi_out.scale,
    );
    Ok(())
}

/// Interpolates one 4-channel pixel (`dt_interpolation_compute_pixel4c`,
/// `interpolation.c:582-680`): `in_buf` is a tight `width * height` RGBA
/// image, `(x, y)` the sample position. Out-of-range positions (past the
/// one-pixel mirror apron) read zeros, like upstream.
///
/// # Errors
///
/// [`InterpolationError::InputTooSmall`] when the buffer is short for
/// `width * height`, [`InterpolationError::EmptyRoi`] for a zero extent.
#[expect(clippy::similar_names)]
// `kernelh`/`kernelv` mirror the C locals; same port-diff rationale.
pub fn compute_pixel4c(
    kind: InterpolatorKind,
    in_buf: &[f32],
    width: u32,
    height: u32,
    x: f32,
    y: f32,
) -> Result<[f32; 4], InterpolationError> {
    if width == 0 || height == 0 {
        return Err(InterpolationError::EmptyRoi);
    }
    let need = u64::from(width) * u64::from(height) * 4;
    if (in_buf.len() as u64) < need {
        return Err(InterpolationError::InputTooSmall {
            need,
            have: in_buf.len() as u64,
        });
    }
    let half = kind.half_width();
    let taps = 2 * half;
    let mut kernelh = vec![0.0f32; taps.div_ceil(4) * 4];
    let mut kernelv = vec![0.0f32; taps.div_ceil(4) * 4];
    let (normh, _) = upsampling_kernel(kind, &mut kernelh, x);
    let (normv, _) = upsampling_kernel(kind, &mut kernelv, y);
    let oonorm = 1.0 / (normh * normv);
    let (w, h) = (i64::from(width), i64::from(height));
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let hw = half as i64;
    let stride = w as usize * 4;
    if ix >= hw - 1 && iy >= hw - 1 && ix < w - hw && iy < h - hw {
        // Inside the image: index straight at the top-left tap.
        let mut pixel = [0.0f32; 4];
        for i in 0..taps {
            let row =
                ((iy - (hw - 1) + i as i64) as usize) * stride + ((ix - (hw - 1)) as usize) * 4;
            let mut lane = [0.0f32; 4];
            for j in 0..taps {
                let kern = kernelh[j];
                for c in 0..4 {
                    lane[c] += kern * in_buf[row + j * 4 + c];
                }
            }
            for c in 0..4 {
                pixel[c] += kernelv[i] * lane[c];
            }
        }
        for c in 0..4 {
            pixel[c] *= oonorm;
        }
        Ok(pixel)
    } else if ix >= -1 && iy >= -1 && ix < w && iy < h {
        // Mirror apron: clip each tap index once, like `_mirror`.
        let ox = ix - (hw - 1);
        let oy = iy - (hw - 1);
        let mut pixel = [0.0f32; 4];
        for i in 0..taps {
            let clip_y = mirror(oy + i as i64, h - 1) as usize;
            let mut lane = [0.0f32; 4];
            for j in 0..taps {
                let clip_x = mirror(ox + j as i64, w - 1) as usize;
                let kern = kernelh[j];
                let base = clip_y * stride + clip_x * 4;
                for c in 0..4 {
                    lane[c] += kern * in_buf[base + c];
                }
            }
            for c in 0..4 {
                pixel[c] += kernelv[i] * lane[c];
            }
        }
        for c in 0..4 {
            pixel[c] *= oonorm;
        }
        Ok(pixel)
    } else {
        Ok([0.0; 4])
    }
}

/// Interpolates one lane of one pixel (`dt_interpolation_compute_sample`,
/// `interpolation.c:502-574`): `in_buf` is a tight `width * height` RGBA
/// image, `lane` the lane to sample, `(x, y)` the sample position.
/// Out-of-range positions read zeros, like upstream. The `lens` module
/// samples each channel at its own TCA-shifted position through this.
///
/// # Errors
///
/// [`InterpolationError::InputTooSmall`] when the buffer is short for
/// `width * height`, [`InterpolationError::EmptyRoi`] for a zero extent,
/// [`InterpolationError::BadLane`] when `lane` is past the RGBA lanes.
#[expect(clippy::similar_names)]
// `kernelh`/`kernelv` mirror the C locals; same port-diff rationale.
#[allow(clippy::too_many_arguments)] // Seven narrow scalars, like the C signature.
#[allow(clippy::many_single_char_names)] // `x`/`y`/`w`/`h` are the C coordinates.
pub fn compute_sample(
    kind: InterpolatorKind,
    in_buf: &[f32],
    width: u32,
    height: u32,
    lane: u32,
    x: f32,
    y: f32,
) -> Result<f32, InterpolationError> {
    if width == 0 || height == 0 {
        return Err(InterpolationError::EmptyRoi);
    }
    if lane >= 4 {
        return Err(InterpolationError::BadLane { lane });
    }
    let need = u64::from(width) * u64::from(height) * 4;
    if (in_buf.len() as u64) < need {
        return Err(InterpolationError::InputTooSmall {
            need,
            have: in_buf.len() as u64,
        });
    }
    let half = kind.half_width();
    let taps = 2 * half;
    let mut kernelh = vec![0.0f32; taps.div_ceil(4) * 4];
    let mut kernelv = vec![0.0f32; taps.div_ceil(4) * 4];
    let (normh, _) = upsampling_kernel(kind, &mut kernelh, x);
    let (normv, _) = upsampling_kernel(kind, &mut kernelv, y);
    let oonorm = 1.0 / (normh * normv);
    let (w, h) = (i64::from(width), i64::from(height));
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let hw = half as i64;
    let stride = w as usize * 4;
    let lane = lane as usize;
    if ix >= hw - 1 && iy >= hw - 1 && ix < w - hw && iy < h - hw {
        // Inside the image: index straight at the top-left tap.
        let mut s = 0.0f32;
        for i in 0..taps {
            let row = ((iy - (hw - 1) + i as i64) as usize) * stride
                + ((ix - (hw - 1)) as usize) * 4
                + lane;
            let mut lane_sum = 0.0f32;
            for j in 0..taps {
                lane_sum += kernelh[j] * in_buf[row + j * 4];
            }
            s += kernelv[i] * lane_sum;
        }
        Ok(s * oonorm)
    } else if ix >= -1 && iy >= -1 && ix < w && iy < h {
        // Mirror apron: clip each tap index once, like `_mirror`.
        let ox = ix - (hw - 1);
        let oy = iy - (hw - 1);
        let mut s = 0.0f32;
        for i in 0..taps {
            let clip_y = mirror(oy + i as i64, h - 1) as usize;
            let mut lane_sum = 0.0f32;
            for j in 0..taps {
                let clip_x = mirror(ox + j as i64, w - 1) as usize;
                lane_sum += kernelh[j] * in_buf[clip_y * stride + clip_x * 4 + lane];
            }
            s += kernelv[i] * lane_sum;
        }
        Ok(s * oonorm)
    } else {
        Ok(0.0)
    }
}

/// Why bilinear interpolation refused the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BilinearError {
    /// A zero input or output width or height.
    EmptyExtent,
    /// Zero channels (upstream loops `ch` times; nothing to interpolate).
    ZeroChannels,
    /// `channels * width * height` overflows `u64` (unreachable short of
    /// `u32::MAX`-scale extents; upstream multiplies unchecked there too).
    SizeOverflow,
    /// The input buffer is short for its extent (`need` vs `have` floats).
    InputTooSmall {
        /// Required floats (`channels * width_in * height_in`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
    /// The output buffer is short for its extent (`need` vs `have` floats).
    OutputTooSmall {
        /// Required floats (`channels * width_out * height_out`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
}

impl fmt::Display for BilinearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExtent => write!(f, "bilinear extent is empty"),
            Self::ZeroChannels => write!(f, "bilinear needs at least one channel"),
            Self::SizeOverflow => write!(f, "bilinear extent overflows u64"),
            Self::InputTooSmall { need, have } => {
                write!(f, "input holds {have} floats, extent needs {need}")
            }
            Self::OutputTooSmall { need, have } => {
                write!(f, "output holds {have} floats, extent needs {need}")
            }
        }
    }
}

impl std::error::Error for BilinearError {}

/// Bilinear resampling (`interpolate_bilinear`,
/// `src/common/fast_guided_filter.h:91-150` @ `0217b5f1d5`): `input` is a
/// tight `width_in * height_in` image of `channels` floats per pixel,
/// `output` the tight `width_out * height_out` image. Output rows are
/// independent, so they run over `rayon` with bitwise-identical results at
/// any thread count. Buffers must not alias (upstream `restrict`).
///
/// # Errors
///
/// [`BilinearError::EmptyExtent`] for a zero extent,
/// [`BilinearError::ZeroChannels`] for zero channels,
/// [`BilinearError::SizeOverflow`] for a `u64`-overflowing extent, or
/// [`BilinearError::InputTooSmall`] / [`BilinearError::OutputTooSmall`]
/// for a short buffer.
#[expect(clippy::similar_names)]
// `q_nw/ne/se/sw` and `dx/dy` mirror the C locals (`Q_NW/NE/SE/SW`,
// `Dx/Dy`); renaming would hide transcription drift.
pub fn interpolate_bilinear(
    input: &[f32],
    width_in: u32,
    height_in: u32,
    output: &mut [f32],
    width_out: u32,
    height_out: u32,
    channels: u32,
) -> Result<(), BilinearError> {
    if width_in == 0 || height_in == 0 || width_out == 0 || height_out == 0 {
        return Err(BilinearError::EmptyExtent);
    }
    if channels == 0 {
        return Err(BilinearError::ZeroChannels);
    }
    let need_in = crate::gaussian::plane_floats(channels, width_in, height_in)
        .ok_or(BilinearError::SizeOverflow)?;
    if (input.len() as u64) < need_in {
        return Err(BilinearError::InputTooSmall {
            need: need_in,
            have: input.len() as u64,
        });
    }
    let need_out = crate::gaussian::plane_floats(channels, width_out, height_out)
        .ok_or(BilinearError::SizeOverflow)?;
    if (output.len() as u64) < need_out {
        return Err(BilinearError::OutputTooSmall {
            need: need_out,
            have: output.len() as u64,
        });
    }
    let ch = channels as usize;
    let win = width_in as usize;
    let hin = height_in as usize;
    let wout = width_out as usize;
    output
        .par_chunks_mut(wout * ch)
        .take(height_out as usize)
        .enumerate()
        .for_each(|(i, row)| {
            for j in 0..wout {
                let x_out = j as f32 / width_out as f32;
                let y_out = i as f32 / height_out as f32;
                let x_in = x_out * width_in as f32;
                let y_in = y_out * height_in as f32;
                let mut x_prev = x_in.floor() as usize;
                let mut x_next = x_prev + 1;
                let mut y_prev = y_in.floor() as usize;
                let mut y_next = y_prev + 1;
                x_prev = if x_prev < win { x_prev } else { win - 1 };
                x_next = if x_next < win { x_next } else { win - 1 };
                y_prev = if y_prev < hin { y_prev } else { hin - 1 };
                y_next = if y_next < hin { y_next } else { hin - 1 };
                let y_prev_row = y_prev * win;
                let y_next_row = y_next * win;
                let q_nw = (y_prev_row + x_prev) * ch;
                let q_ne = (y_prev_row + x_next) * ch;
                let q_se = (y_next_row + x_next) * ch;
                let q_sw = (y_next_row + x_prev) * ch;
                let dy_next = y_next as f32 - y_in;
                let dy_prev = 1.0f32 - dy_next;
                let dx_next = x_next as f32 - x_in;
                let dx_prev = 1.0f32 - dx_next;
                let pixel = &mut row[j * ch..(j + 1) * ch];
                for c in 0..ch {
                    pixel[c] = dy_prev * (input[q_sw + c] * dx_next + input[q_se + c] * dx_prev)
                        + dy_next * (input[q_nw + c] * dx_next + input[q_ne + c] * dx_prev);
                }
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{InterpolationError, InterpolatorKind, compute_pixel4c, compute_sample, resample};
    use lightamer_geom::Roi;

    fn roi(x: i32, y: i32, w: i32, h: i32, scale: f32) -> Roi {
        Roi::new(x, y, w, h, scale).expect("roi")
    }

    #[test]
    fn names_roundtrip_and_default_is_lanczos3() {
        assert_eq!(InterpolatorKind::default(), InterpolatorKind::Lanczos3);
        for kind in [
            InterpolatorKind::Bilinear,
            InterpolatorKind::Bicubic,
            InterpolatorKind::Lanczos2,
            InterpolatorKind::Lanczos3,
        ] {
            assert_eq!(InterpolatorKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(InterpolatorKind::from_name("nearest"), None);
        assert_eq!(InterpolatorKind::from_name(""), None);
    }

    #[test]
    fn unit_scale_copies_bytes() {
        let input: Vec<f32> = (0..64).map(|i| i as f32 * 0.25).collect();
        let mut output = vec![f32::NAN; 64];
        resample(
            InterpolatorKind::Lanczos3,
            &mut output,
            &roi(0, 0, 4, 4, 1.0),
            &input,
            &roi(0, 0, 4, 4, 1.0),
        )
        .expect("copy");
        assert_eq!(output, input);
    }

    #[test]
    fn unit_scale_past_the_frame_zero_fills_without_panic() {
        // M8: a 1:1 origin past the input frame memcpys 0 bytes upstream;
        // slicing must not panic here either.
        let input = vec![1.0f32; 64];
        let mut output = vec![f32::NAN; 64];
        resample(
            InterpolatorKind::Lanczos3,
            &mut output,
            &roi(100, 0, 4, 4, 1.0),
            &input,
            &roi(0, 0, 4, 4, 1.0),
        )
        .expect("copy");
        assert_eq!(output, vec![0.0f32; 64]);
    }

    #[test]
    fn empty_roi_and_short_buffers_refuse_typed() {
        let input = vec![0.0f32; 64];
        let mut output = vec![0.0f32; 64];
        let err = resample(
            InterpolatorKind::Bilinear,
            &mut output,
            &roi(0, 0, 0, 4, 1.0),
            &input,
            &roi(0, 0, 4, 4, 1.0),
        )
        .expect_err("empty out");
        assert_eq!(err, InterpolationError::EmptyRoi);
        let short = vec![0.0f32; 8];
        let err = resample(
            InterpolatorKind::Bilinear,
            &mut output,
            &roi(0, 0, 4, 4, 1.0),
            &short,
            &roi(0, 0, 4, 4, 1.0),
        )
        .expect_err("short in");
        assert_eq!(err, InterpolationError::InputTooSmall { need: 64, have: 8 });
        let mut tiny = vec![0.0f32; 8];
        let err = resample(
            InterpolatorKind::Bilinear,
            &mut tiny,
            &roi(0, 0, 4, 4, 1.0),
            &input,
            &roi(0, 0, 4, 4, 1.0),
        )
        .expect_err("short out");
        assert_eq!(
            err,
            InterpolationError::OutputTooSmall { need: 64, have: 8 }
        );
        assert_eq!(
            compute_pixel4c(InterpolatorKind::Bilinear, &short, 4, 4, 1.0, 1.0).expect_err("px"),
            InterpolationError::InputTooSmall { need: 64, have: 8 }
        );
    }

    #[test]
    fn downscale_is_deterministic_across_thread_counts() {
        let input: Vec<f32> = (0..64 * 48 * 4u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) % 1000) as f32 / 1000.0)
            .collect();
        let run = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("pool");
            pool.install(|| {
                let mut output = vec![0.0f32; 32 * 24 * 4];
                resample(
                    InterpolatorKind::Lanczos3,
                    &mut output,
                    &roi(0, 0, 32, 24, 0.5),
                    &input,
                    &roi(0, 0, 64, 48, 1.0),
                )
                .expect("resample");
                output
            })
        };
        let one = run(1);
        let many = run(8);
        assert_eq!(one.len(), many.len());
        for (a, b) in one.iter().zip(many.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn pixel4c_out_of_range_reads_zero() {
        let input = vec![1.0f32; 8 * 8 * 4];
        assert_eq!(
            compute_pixel4c(InterpolatorKind::Bicubic, &input, 8, 8, 50.0, 50.0).expect("far"),
            [0.0; 4]
        );
    }

    #[test]
    fn sample_matches_pixel4c_lane_by_lane() {
        // Same kernels, same mirror, same accumulation: one lane sampled
        // alone must equal that lane of the four-channel sample, on the
        // fast path, the mirror apron, and out of range.
        let input: Vec<f32> = (0..16 * 12 * 4u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) % 1000) as f32 / 1000.0)
            .collect();
        for (x, y) in [
            (5.25, 6.75),
            (0.0, 0.0),
            (-0.5, 11.9),
            (15.5, -0.5),
            (50.0, 50.0),
        ] {
            let four =
                compute_pixel4c(InterpolatorKind::Bicubic, &input, 16, 12, x, y).expect("4c");
            for lane in 0..4 {
                let one = compute_sample(InterpolatorKind::Bicubic, &input, 16, 12, lane, x, y)
                    .expect("1c");
                assert_eq!(
                    one.to_bits(),
                    four[lane as usize].to_bits(),
                    "({x}, {y}) lane {lane}"
                );
            }
        }
        assert_eq!(
            compute_sample(InterpolatorKind::Bicubic, &input, 16, 12, 4, 1.0, 1.0),
            Err(InterpolationError::BadLane { lane: 4 })
        );
    }
}
