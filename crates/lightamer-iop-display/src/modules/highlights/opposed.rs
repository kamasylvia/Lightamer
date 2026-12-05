// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/opposed.c and
// _calc_refavg from src/iop/hlreconstruct/segbased.c:196-232 @
// 0217b5f1d5 (Copyright (C) 2022-2026 darktable developers).
// Modified for Lightamer: 2026-11-28 transcribed to Rust (mosaic opposed
// leg; the linear-RAW leg is refused with non-mosaic input).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (clamped
// cmap, full-map initial masks, separate dilate buffer, double chrominance
// sums, pipe->wb late correction; the GUI chrominance cache is gone).
//! Inpaint-opposed reconstruction: the mosaic leg, verbatim arithmetic.
//!
//! Anchors (`src/iop/hlreconstruct/opposed.c` @ `0217b5f1d5`):
//! `_process_opposed` `:238-461` (`run` renders the `keep = FALSE` arm,
//! `run_keep` the kept buffer of the `TRUE` arm for the segmentation
//! driver), `_mask_dilated` `:61-78`, `_raw_to_cmap` `:56-59`,
//! and `_calc_refavg` (`src/iop/hlreconstruct/segbased.c:196-232`).
//!
//! Scheduling mirrors the oracle build (no OpenMP there): the mask build,
//! dilation, and output loops run row-parallel (rayon, disjoint rows), while
//! the chrominance sums accumulate serially in row-major order, like the
//! upstream serial build — a parallel reduction would reorder the double sum
//! and break the bitwise match. The GUI chrominance cache has no counterpart
//! here (no GUI struct), so every run recomputes, like a fresh upstream
//! process.

use rayon::prelude::*;

use lightamer_iop_traits::{PipeError, PipeState};

use super::{ShiftedCfa, narrow};

/// Downsampled-map cell of raw `(row, col)` (`_raw_to_cmap`, `:56-59`):
/// clamped, so ragged edges land on the last cell instead of past the plane.
fn raw_to_cmap(width: usize, height: usize, row: usize, col: usize) -> usize {
    (row / 3).min(height.saturating_sub(1)) * width + (col / 3).min(width.saturating_sub(1))
}

/// Outer dilation ring offsets (`_mask_dilated`, `:71-77`), as `(row, col)`
/// pairs: the 7x7 square minus its four corners.
const RING: [(isize, isize); 36] = [
    (-3, -2),
    (-3, -1),
    (-3, 0),
    (-3, 1),
    (-3, 2),
    (-2, -3),
    (-2, -2),
    (-2, -1),
    (-2, 0),
    (-2, 1),
    (-2, 2),
    (-2, 3),
    (-1, -3),
    (-1, -2),
    (-1, 2),
    (-1, 3),
    (0, -3),
    (0, -2),
    (0, 2),
    (0, 3),
    (1, -3),
    (1, -2),
    (1, 2),
    (1, 3),
    (2, -3),
    (2, -2),
    (2, -1),
    (2, 0),
    (2, 1),
    (2, 2),
    (2, 3),
    (3, -2),
    (3, -1),
    (3, 0),
    (3, 1),
    (3, 2),
];

/// Whether the dilated neighborhood around a mask cell holds any clipped
/// mark (`_mask_dilated`, `:61-78`): the center, its 3x3 ring, then the
/// 36-offset outer ring, as `(row, col)` pairs. Values are 0/1, so the OR
/// decides; out-of-plane reads (upstream is out of bounds there) read zero.
fn mask_dilated(plane: &[i8], row: usize, col: usize, stride: usize) -> bool {
    let at = |dr: isize, dc: isize| -> bool {
        let r = row.wrapping_add_signed(dr);
        let c = col.wrapping_add_signed(dc);
        r.checked_mul(stride)
            .and_then(|base| base.checked_add(c))
            .and_then(|idx| plane.get(idx))
            .is_some_and(|v| *v != 0)
    };
    if at(0, 0) {
        return true;
    }
    for dr in -1isize..=1 {
        for dc in -1isize..=1 {
            if (dr != 0 || dc != 0) && at(dr, dc) {
                return true;
            }
        }
    }
    RING.iter().any(|(dr, dc)| at(*dr, *dc))
}

/// Opposing-channels reference average at one sensel (`_calc_refavg`,
/// `segbased.c:196-232`): per-channel means over the clamped 3x3 window,
/// cube-rooted after the late-correction scaling, then the mean of the two
/// opposing channels, cubed back to linear unless `linear` is false (the
/// segmentation driver reads the cube-root form). `correction` is the
/// caller-computed D65/applied-coeffs scale (unit without late correction).
#[allow(clippy::too_many_arguments)]
pub(super) fn calc_refavg(
    src: &[f32],
    stride: usize,
    rows: usize,
    cols: usize,
    row: usize,
    col: usize,
    cfa: ShiftedCfa,
    correction: [f32; 4],
    linear: bool,
) -> f32 {
    let color = cfa.color_at(row, col);
    let mut mean = [0.0f32; 4];
    let mut count = [0u32; 4];
    // Clamped window, exclusive upper edge (`:209-216`): note the upper
    // bound is `row + 2`, not `row + 1`.
    let row_lo = row.saturating_sub(1);
    let col_lo = col.saturating_sub(1);
    let row_hi = (rows - 1).min(row + 2);
    let col_hi = (cols - 1).min(col + 2);
    for dy in row_lo..row_hi {
        for dx in col_lo..col_hi {
            let val = src.get(dy * stride + dx).copied().unwrap_or(0.0).max(0.0);
            let lane = cfa.color_at(dy, dx);
            if let (Some(m), Some(k)) = (mean.get_mut(lane), count.get_mut(lane)) {
                *m += val;
                *k += 1;
            }
        }
    }
    // All four lanes, like `for_each_channel` (`DT_PIXEL_SIMD_CHANNELS` is 4
    // without OpenMP); the fourth lane stays zero.
    for ((m, k), f) in mean.iter_mut().zip(count.iter()).zip(correction.iter()) {
        #[allow(clippy::cast_precision_loss)]
        // Sensel counts below 2^24 convert exactly.
        let lanes = *k as f32;
        *m = if *k > 0 { (*f * *m / lanes).cbrt() } else { 0.0 };
    }
    #[allow(clippy::manual_midpoint)]
    // Upstream adds then halves (`0.5f * (a + b)`); `midpoint` would change
    // the rounding.
    let opp = |a: usize, b: usize| -> f32 {
        0.5 * (mean.get(a).copied().unwrap_or(0.0) + mean.get(b).copied().unwrap_or(0.0))
    };
    let opposing = match color {
        0 => opp(1, 2),
        1 => opp(0, 2),
        2 => opp(0, 1),
        _ => 0.0,
    };
    // `(linear) ? fcube(croot) : croot` (`:231`).
    if linear {
        opposing * opposing * opposing
    } else {
        opposing
    }
}

/// Builds the three clip-mask planes row-parallel (`:307-334`): one mark per
/// 3x3 cell holding a clipped sensel of that color (ragged-edge cells scan
/// only their in-frame sensels). Returns whether any sensel clipped. Rows
/// are independent across the three planes; the OR reduction is order-free.
#[allow(clippy::too_many_arguments)]
fn build_masks(
    mask: &mut [i8],
    src: &[f32],
    stride: usize,
    rows: usize,
    width: usize,
    map_w: usize,
    map_h: usize,
    msize: usize,
    clips: &[f32; 4],
    cfa: ShiftedCfa,
) -> bool {
    let (red, rest) = mask.split_at_mut(msize);
    let (green, blue) = rest.split_at_mut(msize);
    red.par_chunks_mut(map_w)
        .enumerate()
        .take(map_h)
        .zip(green.par_chunks_mut(map_w).enumerate().take(map_h))
        .zip(blue.par_chunks_mut(map_w).enumerate().take(map_h))
        .map(|(((mrow, r0), (_, r1)), (_, r2))| {
            let mut hit = false;
            let irow = 3 * mrow;
            let mut planes = [r0, r1, r2];
            for mcol in 0..map_w {
                let icol = 3 * mcol;
                let mut marked = [0u32; 3];
                for y in irow..irow + 3 {
                    for x in icol..icol + 3 {
                        if y < rows && x < width {
                            let lane = cfa.color_at(y, x);
                            let val = src.get(y * stride + x).copied().unwrap_or(0.0);
                            let cut = clips.get(lane).copied().unwrap_or(0.0);
                            if let Some(slot) = marked.get_mut(lane) {
                                *slot += u32::from(val >= cut);
                            }
                        }
                    }
                }
                for (plane_no, row) in planes.iter_mut().enumerate() {
                    let count = marked.get(plane_no).copied().unwrap_or(0);
                    if let Some(slot) = row.get_mut(mcol) {
                        *slot = i8::from(count != 0);
                    }
                    hit |= count != 0;
                }
            }
            hit
        })
        .reduce(|| false, |a, b| a | b)
}

/// Dilates the three clip masks into the output buffer row-parallel
/// (`:346-356`): safe cells (3-cell margins, so every dilation read lands
/// inside the plane) dilate, edge cells copy. The margin test is
/// overflow-free: `col + 3 < map_w` equals upstream's wrapping
/// `col < map_w - 3` wherever the `col >= 3` guard can pass.
fn dilate_masks(mask: &[i8], omask: &mut [i8], map_w: usize, map_h: usize, msize: usize) {
    for (input, output) in mask.chunks(msize).zip(omask.chunks_mut(msize)).take(3) {
        output
            .par_chunks_mut(map_w)
            .enumerate()
            .take(map_h)
            .for_each(|(mrow, row)| {
                for (mcol, slot) in row.iter_mut().enumerate() {
                    let safe =
                        mcol >= 3 && mrow >= 3 && mcol + 3 < map_w && mrow + 3 < map_h;
                    *slot = if safe && mask_dilated(input, mrow, mcol, map_w) {
                        1
                    } else if safe {
                        0
                    } else {
                        input.get(mrow * map_w + mcol).copied().unwrap_or(0)
                    };
                }
            });
    }
}

/// Accumulates the chrominance sums serially in row-major order
/// (`:359-382`): unclipped sensels above 20% of the clip line, sitting on
/// dilated mask cells, vote `input - refavg` into double sums (the
/// difference itself stays float, widened on the way in). Serial like the
/// upstream serial build, so the sums match bitwise.
#[allow(clippy::too_many_arguments)]
fn accumulate_chroma(
    omask: &[i8],
    src: &[f32],
    stride: usize,
    rows: usize,
    width: usize,
    map_w: usize,
    map_h: usize,
    msize: usize,
    clips: &[f32; 4],
    cfa: ShiftedCfa,
    correction: [f32; 4],
) -> [f32; 4] {
    let mut sums = [0.0f64; 3];
    let mut counts = [0u32; 3];
    let lo = [0.2 * clips[0], 0.2 * clips[1], 0.2 * clips[2]];
    for row in 0..rows {
        for col in 0..width {
            let color = cfa.color_at(row, col);
            let inval = src.get(row * stride + col).copied().unwrap_or(0.0);
            let cut = clips.get(color).copied().unwrap_or(0.0);
            let floor = lo.get(color).copied().unwrap_or(0.0);
            let cell = raw_to_cmap(map_w, map_h, row, col);
            let marked = omask
                .get(color * msize + cell)
                .copied()
                .unwrap_or(0)
                != 0;
            if inval < cut && inval > floor && marked {
                let refr = calc_refavg(src, stride, rows, width, row, col, cfa, correction, true);
                if let (Some(s), Some(k)) = (sums.get_mut(color), counts.get_mut(color)) {
                    *s += f64::from(inval - refr);
                    *k += 1;
                }
            }
        }
    }
    let mut chrominance = [0.0f32; 4];
    for (slot, (sum, count)) in chrominance.iter_mut().zip(sums.iter().zip(counts.iter())) {
        #[allow(clippy::cast_precision_loss)]
        // Sensel counts below 2^24 convert exactly.
        let lanes = f64::from(*count);
        *slot = if *count > 100 {
            narrow(*sum / lanes)
        } else {
            0.0
        };
    }
    chrominance
}

/// Renders the opposed leg (`_process_opposed`, `:238-461`, `keep = FALSE`):
/// per-channel clip masks, dilation, chrominance from near-clipped sensels
/// (all on the whole input, `:307-382`), then per-sensel
/// `max(input, refavg + chrominance)` written to the output window only
/// (`:432-459`): `irow = row + win_y`, `icol = col + win_x`, out-of-input
/// pixels read `0.0`. Colors and reference averages use input coordinates.
///
/// # Errors
///
/// [`PipeError::Backend`] when the mask buffers cannot be allocated.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    clip: f32,
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    out_rows: usize,
    out_width: usize,
    src_stride: usize,
    dst_stride: usize,
    win_x: usize,
    win_y: usize,
    cfa: ShiftedCfa,
    state: &mut PipeState,
) -> Result<(), PipeError> {
    if rows == 0 || width == 0 {
        return Ok(()); // empty loops upstream
    }
    // Per-channel clip lines from the process-time white balance
    // (`:245-257`): unit multipliers when temperature published nothing.
    // `clip` is the caller-computed effective line (UI value times the
    // opposed magic 0.987). The fourth lane reads 1.0, like upstream's
    // fully-initialized `clips` array.
    let temp = state.temperature;
    let cut_of = |lane: usize| -> f32 {
        clip
            * if temp.enabled {
                temp.coeffs.get(lane).copied().unwrap_or(1.0)
            } else {
                1.0
            }
    };
    let clips = [cut_of(0), cut_of(1), cut_of(2), 1.0];
    // Late-correction scaling for the reference average
    // (`dt_dev_wb_get_rgb_correction`, `format.h:46-55`): D65 over the
    // applied multipliers per lane (the double ratio narrowed once, like
    // upstream's float store), unit without late correction or below the
    // 1e-6 multiplier guard. The gate is `dt_dev_wb_late_correction`
    // (`format.h:104-108`): enabled and flag together.
    let correction = if temp.enabled && temp.late_correction {
        let [c0, c1, c2, _] = temp.coeffs;
        let [d0, d1, d2, _] = temp.d65_coeffs;
        let lane = |c: f32, d: f64| {
            if c > 1e-6 {
                narrow(d / f64::from(c))
            } else {
                1.0
            }
        };
        [lane(c0, d0), lane(c1, d1), lane(c2, d2), 1.0]
    } else {
        [1.0; 4]
    };
    let map_w = width / 3;
    let map_h = rows / 3;
    let msize = map_w.checked_mul(map_h).ok_or_else(|| {
        PipeError::Backend("highlights opposed mask size overflows".to_owned())
    })?;
    let cells = 3usize.checked_mul(msize).ok_or_else(|| {
        PipeError::Backend("highlights opposed mask size overflows".to_owned())
    })?;
    let mut mask = Vec::new();
    mask.try_reserve_exact(cells)
        .map_err(|_| PipeError::Backend("highlights opposed mask over budget".to_owned()))?;
    mask.resize(cells, 0i8);
    let mut omask = Vec::new();
    omask
        .try_reserve_exact(cells)
        .map_err(|_| PipeError::Backend("highlights opposed mask over budget".to_owned()))?;
    omask.resize(cells, 0i8);
    // Tiles below 3 pixels hold no map cell; upstream skips the chrominance
    // through its `anyclipped` gate there, and this leg guards explicitly
    // (`chunks(0)` would panic) with the same meaning: zero chrominance,
    // reconstructed from the reference average alone.
    let mut chrominance = [0.0f32; 4];
    if map_w > 0
        && map_h > 0
        && build_masks(
            &mut mask, src, src_stride, rows, width, map_w, map_h, msize, &clips, cfa,
        ) {
        dilate_masks(&mask, &mut omask, map_w, map_h, msize);
        chrominance = accumulate_chroma(
            &omask, src, src_stride, rows, width, map_w, map_h, msize, &clips, cfa, correction,
        );
    }
    dst.par_chunks_exact_mut(dst_stride)
        .take(out_rows)
        .enumerate()
        .for_each(|(r, d_row)| {
            // Saturating add: the bounds gate below turns any overflowed
            // coordinate into the upstream out-of-range `0.0`, like the C
            // `size_t` wrap failing the `< iwidth/iheight` compare.
            let irow = r.saturating_add(win_y);
            let in_row = irow < rows;
            for (c, slot) in d_row.iter_mut().take(out_width).enumerate() {
                let icol = c.saturating_add(win_x);
                *slot = if in_row && icol < width {
                    let inval = src.get(irow * src_stride + icol).copied().unwrap_or(0.0);
                    let color = cfa.color_at(irow, icol);
                    let cut = clips.get(color).copied().unwrap_or(0.0);
                    if inval >= cut {
                        let refr = calc_refavg(src, src_stride, rows, width, irow, icol, cfa, correction, true);
                        let cand = refr + chrominance.get(color).copied().unwrap_or(0.0);
                        // glib `MAX`: the taken arm decides NaN.
                        if inval > cand { inval } else { cand }
                    } else {
                        inval
                    }
                } else {
                    0.0
                };
            }
        });
    Ok(())
}

/// Renders the opposed pre-pass into an owned buffer (`_process_opposed`,
/// `:238-461`, `keep = TRUE`): the segmentation driver's input. Same
/// per-sensel math as [`run`]; the upstream output loop over `ovoid` only
/// survives on the early bail (`goto finish` skips the final write), which
/// the driver reproduces by copying this buffer — so only the kept buffer
/// comes back.
///
/// # Errors
///
/// [`PipeError::Backend`] when the mask or kept buffer cannot be allocated.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_keep(
    clip: f32,
    src: &[f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    cfa: ShiftedCfa,
    state: &mut PipeState,
) -> Result<Vec<f32>, PipeError> {
    let cells = rows.checked_mul(width).ok_or_else(|| {
        PipeError::Backend("highlights opposed kept buffer overflows".to_owned())
    })?;
    let mut kept = Vec::new();
    kept.try_reserve_exact(cells)
        .map_err(|_| PipeError::Backend("highlights opposed kept buffer over budget".to_owned()))?;
    kept.resize(cells, 0.0);
    run(clip, src, &mut kept, rows, width, rows, width, src_stride, width, 0, 0, cfa, state)?;
    Ok(kept)
}
