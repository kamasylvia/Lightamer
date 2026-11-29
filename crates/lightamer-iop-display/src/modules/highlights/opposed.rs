// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/opposed.c and
// _calc_refavg from src/iop/hlreconstruct/segbased.c:186-222 @
// release-5.7.0 (Copyright (C) 2022-2026 darktable developers).
// Modified for Lightamer: 2026-11-28 transcribed to Rust (mosaic opposed
// leg; the linear-RAW leg is refused with non-mosaic input).
//! Inpaint-opposed reconstruction: the mosaic leg, verbatim arithmetic.
//!
//! Anchors (`src/iop/hlreconstruct/opposed.c` @ `release-5.7.0`):
//! `_process_opposed` `:217-409` (`run` renders the `keep = FALSE` arm,
//! `run_keep` the kept buffer of the `TRUE` arm for the segmentation
//! driver), `_mask_dilated` `:62-79`, `_raw_to_cmap` `:57-60`,
//! and `_calc_refavg` (`src/iop/hlreconstruct/segbased.c:186-222`).
//!
//! Scheduling mirrors the oracle build (no OpenMP there): the mask build,
//! dilation, and output loops run row-parallel (rayon, disjoint rows), while
//! the chrominance sums accumulate serially in row-major order, like the
//! upstream serial build — a parallel reduction would reorder the float sum
//! and break the bitwise match. Quality is always full here: the thumbnail
//! fast path reads a GUI config with no counterpart in this pipe, so
//! thumbnails render full quality and stay bitwise consistent across kinds.
//!
//! Upstream edge quirk (kept byte-identical where defined): `_raw_to_cmap`
//! can address past a mask plane's nominal `mwidth * mheight` cells into
//! the round-up slack (or a neighboring plane) when a side is not a multiple
//! of 3. Out-of-allocation reads (only when both map sides are multiples of
//! 4 with a ragged edge — no test size hits this) read zero here instead of
//! upstream's out-of-bounds bytes.

use rayon::prelude::*;

use lightamer_iop_traits::{PipeError, PipeState};

use super::{ShiftedCfa, narrow};

/// Downsampled-map cell of raw `(row, col)` (`_raw_to_cmap`, `:57-60`).
fn raw_to_cmap(width: usize, row: usize, col: usize) -> usize {
    (row / 3) * width + (col / 3)
}

/// Outer dilation ring offsets (`_mask_dilated`, `:72-78`), as `(row, col)`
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
/// mark (`_mask_dilated`, `:62-79`): the center, its 3x3 ring, then the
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
/// `segbased.c:186-222`): per-channel means over the clamped 3x3 window,
/// cube-rooted after the late-correction scaling, then the mean of the two
/// opposing channels, cubed back to linear unless `linear` is false (the
/// segmentation driver reads the cube-root form). `correction` is the
/// caller-computed D65/as-shot scale (unit without late correction).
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
    let mut count = [0.0f32; 4];
    // Clamped window, exclusive upper edge (`:199-208`): note the upper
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
                *k += 1.0;
            }
        }
    }
    // All four lanes, like `for_each_channel` (`DT_PIXEL_SIMD_CHANNELS` is 4
    // without OpenMP); the fourth lane stays zero.
    for ((m, k), f) in mean.iter_mut().zip(count.iter()).zip(correction.iter()) {
        *m = if *k > 0.0 { (*f * *m / *k).cbrt() } else { 0.0 };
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
    // `(linear) ? fcube(croot) : croot` (`:221`).
    if linear {
        opposing * opposing * opposing
    } else {
        opposing
    }
}

/// Builds the three clip-mask planes row-parallel (`:267-289`): one mark per
/// 3x3 cell holding a clipped sensel of that color. Returns whether any
/// sensel clipped. Per-plane loops are independent; the OR reduction is
/// order-free.
#[allow(clippy::too_many_arguments)]
fn build_masks(
    mask: &mut [i8],
    src: &[f32],
    stride: usize,
    map_w: usize,
    map_h: usize,
    msize: usize,
    clips: &[f32; 4],
    cfa: ShiftedCfa,
) -> bool {
    let mut any_clipped = false;
    for (color, plane) in mask.chunks_mut(msize).take(3).enumerate() {
        let hit = plane
            .par_chunks_mut(map_w)
            .enumerate()
            .take(map_h.saturating_sub(1))
            .map(|(mrow, row)| {
                let mut hit = false;
                for (mcol, slot) in row.iter_mut().take(map_w.saturating_sub(1)).enumerate() {
                    let mut marked = 0;
                    for y in 0..3 {
                        for x in 0..3 {
                            let rr = 3 * mrow + y;
                            let cc = 3 * mcol + x;
                            let lane = cfa.color_at(rr, cc);
                            let val = src.get(rr * stride + cc).copied().unwrap_or(0.0);
                            let cut = clips.get(lane).copied().unwrap_or(0.0);
                            if lane == color && val >= cut {
                                marked += 1;
                            }
                        }
                    }
                    *slot = i8::from(marked > 0);
                    hit |= marked > 0;
                }
                hit
            })
            .reduce(|| false, |a, b| a | b);
        any_clipped |= hit;
    }
    any_clipped
}

/// Dilates the three clip masks into planes 3..6 row-parallel (`:301-312`):
/// safe cells (3-cell margins, so every dilation read lands inside the
/// plane) dilate, edge cells copy. The margin test is overflow-free: `col +
/// 4 < map_w` equals upstream's wrapping `col < map_w - 4` wherever the
/// `col >= 3` guard can pass.
fn dilate_masks(mask: &mut [i8], map_w: usize, map_h: usize, msize: usize) {
    let (ins, outs) = mask.split_at_mut(3 * msize);
    for (input, output) in ins.chunks(msize).zip(outs.chunks_mut(msize)) {
        output
            .par_chunks_mut(map_w)
            .enumerate()
            .take(map_h)
            .for_each(|(mrow, row)| {
                for (mcol, slot) in row.iter_mut().enumerate() {
                    let safe =
                        mcol >= 3 && mrow >= 3 && mcol + 4 < map_w && mrow + 4 < map_h;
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
/// (`:316-335`): unclipped sensels above 20% of the clip line, sitting on
/// dilated mask cells, vote `input - refavg`. Serial like the upstream
/// serial build, so the float sums match bitwise.
#[allow(clippy::too_many_arguments)]
fn accumulate_chroma(
    mask: &[i8],
    src: &[f32],
    stride: usize,
    rows: usize,
    width: usize,
    map_w: usize,
    msize: usize,
    clips: &[f32; 4],
    cfa: ShiftedCfa,
    correction: [f32; 4],
) -> [f32; 4] {
    let mut sums = [0.0f32; 4];
    let mut counts = [0.0f32; 4];
    for row in 0..rows {
        for col in 0..width {
            let color = cfa.color_at(row, col);
            let inval = src.get(row * stride + col).copied().unwrap_or(0.0);
            let cut = clips.get(color).copied().unwrap_or(0.0);
            let cell = raw_to_cmap(map_w, row, col);
            let marked = mask
                .get((color + 3) * msize + cell)
                .copied()
                .unwrap_or(0)
                != 0;
            if inval < cut && inval > 0.2 * cut && marked {
                let refr = calc_refavg(src, stride, rows, width, row, col, cfa, correction, true);
                if let (Some(s), Some(k)) = (sums.get_mut(color), counts.get_mut(color)) {
                    *s += inval - refr;
                    *k += 1.0;
                }
            }
        }
    }
    let mut chrominance = [0.0f32; 4];
    for (slot, (sum, count)) in chrominance.iter_mut().zip(sums.iter().zip(counts.iter())) {
        *slot = if *count > 100.0 { *sum / *count } else { 0.0 };
    }
    chrominance
}

/// Renders the opposed leg (`_process_opposed`, `:217-409`, `keep = FALSE`):
/// per-channel clip masks, dilation, chrominance from near-clipped sensels,
/// then per-sensel `max(input, refavg + chrominance)`.
///
/// # Errors
///
/// [`PipeError::Backend`] when the mask buffer cannot be allocated.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    clip: f32,
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
    state: &mut PipeState,
) -> Result<(), PipeError> {
    if rows == 0 || width == 0 {
        return Ok(()); // empty loops upstream
    }
    // Per-channel clip lines from the process-time white balance
    // (`:230-235`): unit multipliers when temperature published nothing.
    // `clip` is the caller-computed effective line (UI value times the
    // opposed magic 0.987). The fourth lane is zero, like upstream's
    // partially-initialized `clips` array.
    let temp = state.temperature;
    let cut_of = |lane: usize| -> f32 {
        clip
            * if temp.enabled {
                temp.coeffs.get(lane).copied().unwrap_or(1.0)
            } else {
                1.0
            }
    };
    let clips = [cut_of(0), cut_of(1), cut_of(2), 0.0];
    // Late-correction scaling for the reference average (`:239-243`): D65
    // over as-shot per lane (the double ratio narrowed once, like upstream's
    // float cast), unit without late correction. The gate reads the late flag
    // alone, like upstream.
    let correction = if temp.late_correction {
        let [s0, s1, s2, _] = temp.as_shot;
        let [d0, d1, d2, _] = temp.d65_coeffs;
        let scaled = |d: f64, s: f64| narrow(d / s);
        [scaled(d0, s0), scaled(d1, s1), scaled(d2, s2), 1.0]
    } else {
        [1.0; 4]
    };
    let map_w = width / 3;
    let map_h = rows / 3;
    let round4 = |v: usize| -> usize { v.div_ceil(4) * 4 };
    let msize = round4(map_w).checked_mul(round4(map_h)).ok_or_else(|| {
        PipeError::Backend("highlights opposed mask size overflows".to_owned())
    })?;
    let cells = 6usize.checked_mul(msize).ok_or_else(|| {
        PipeError::Backend("highlights opposed mask size overflows".to_owned())
    })?;
    let mut mask = Vec::new();
    mask.try_reserve_exact(cells)
        .map_err(|_| PipeError::Backend("highlights opposed mask over budget".to_owned()))?;
    mask.resize(cells, 0i8);
    // Tiles below 3 pixels hold no map cell; upstream indexes out of bounds
    // there, so this leg skips the chrominance and reconstructs from the
    // reference average alone.
    let mut chrominance = [0.0f32; 4];
    if map_w > 0 && map_h > 0 && build_masks(&mut mask, src, src_stride, map_w, map_h, msize, &clips, cfa) {
        dilate_masks(&mut mask, map_w, map_h, msize);
        chrominance = accumulate_chroma(
            &mask, src, src_stride, rows, width, map_w, msize, &clips, cfa, correction,
        );
    }
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, d_row)| {
            for (c, slot) in d_row.iter_mut().take(width).enumerate() {
                let inval = src.get(r * src_stride + c).copied().unwrap_or(0.0);
                let color = cfa.color_at(r, c);
                let cut = clips.get(color).copied().unwrap_or(0.0);
                *slot = if inval >= cut {
                    let refr = calc_refavg(src, src_stride, rows, width, r, c, cfa, correction, true);
                    let cand = refr + chrominance.get(color).copied().unwrap_or(0.0);
                    // glib `MAX`: the taken arm decides NaN.
                    if inval > cand { inval } else { cand }
                } else {
                    inval
                };
            }
        });
    Ok(())
}

/// Renders the opposed pre-pass into an owned buffer (`_process_opposed`,
/// `:217-409`, `keep = TRUE`): the segmentation driver's input. Same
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
    run(clip, src, &mut kept, rows, width, src_stride, width, cfa, state)?;
    Ok(kept)
}
