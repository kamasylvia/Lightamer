// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/segbased.c,
// src/common/distance_transform.c, the 9x9 fast blur
// (dt_gaussian_fast_blur + _calc_9x9_gauss_coeffs + _fast_9x9_kernel_1)
// from src/common/gaussian.c, the scalar poisson leg from
// src/develop/noise_generator.h, and scharr/feqf/sqrf/CLAMPF/fast hypot
// from src/common/math.h @ 0217b5f1d5
// (Copyright (C) 2022-2026 darktable developers).
// Modified for Lightamer: 2026-11-29 transcribed to safe Rust (the opposed
// pre-pass reuses opposed::run_keep; the GUI mask arms are dead without a
// GUI and stay out; allocation failures refuse typed).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (corrected
// cube coefficients, stepped populate grid, normalized candidate weights,
// pipe->wb late correction; the candidate-mark bit is written but only the
// GUI mask arm reads it).
// Modified for Lightamer: 2026-12-02 re-pinned to 0217b5f1d5 (the Scharr
// magnitude is `sqrt` over the f32 sum like upstream; the fast-hypot helper
// lost its non-Release `hypotf` leg).
//! Segmentation-based highlight reconstruction: the verbatim driver.
//!
//! Anchors (`src/iop/hlreconstruct/segbased.c` @ `0217b5f1d5` unless
//! noted): `_process_segmentation` `:459-776`, `_calc_plane_candidates`
//! `:130-194`, `_calc_weight` `:108-128`, `_local_std_deviation` `:91-106`,
//! `_initial_gradients` `:234-252`, `_segment_maxdistance` `:254-275`,
//! `_segment_attenuation` `:277-287`, `_segment_correction` `:289-296`,
//! `_calc_distance_ring` `:298-338`, `_segment_gradients` `:340-394`,
//! `_add_poisson_noise` `:396-422`, `_raw_to_plane` `:424-427`,
//! `_masks_extend_border` `:429-457`, the distance transform
//! (`src/common/distance_transform.c:59-155`), the fast gaussian
//! (`src/common/gaussian.c:90-125,550-622,787-811`), the scalar poisson
//! leg (`src/develop/noise_generator.h:95-108`), and the 1-wide box mean
//! (`src/common/box_filters.cc`, `_box_mean<1>` route).
//!
//! Scheduling mirrors the oracle build (no OpenMP there): disjoint
//! row-parallel loops use rayon, everything with cross-cell order uses the
//! upstream serial order. In particular the candidate writeback loop runs
//! serially in row-major order: several raw cells share one plane cell, so
//! upstream's parallel build races there and only the serial order is
//! defined (the oracle pins it). The distance rings read the plane they
//! write, so they run serially too; the Poisson state chains row-major per
//! segment, also serial.
//!
//! The GUI mask arms (`do_masking`, `:716-764`) are dead: `vmode` is
//! `DT_HIGHLIGHTS_MASK_OFF` without a GUI, so the final loop copies the
//! kept buffer and the `luminance`/`gradient` mask reads stay out. The
//! `goto finish` early bail (`:581-582`) copies the opposed pre-pass
//! through, like upstream's pre-pass output loop does.

use rayon::prelude::*;

use lightamer_iop_traits::{PipeError, PipeState};

use super::opposed;
use super::segmentation::{SEG_ID_CANDIDATE, SEG_ID_MASK, Segmentation};
use super::{ShiftedCfa, narrow};

/// Segments tiling factor: upstream declares 3.0x (`tiling_callback`,
/// `highlights.c:470-477`) for the pipe's memory check, but the measured
/// peak runs at 5.04x the plane (kept buffer + masks + 8 float planes + 4
/// segment tables, B3-2e 2048px probe), so the declaration covers the
/// measured planes with headroom instead.
pub(super) fn tiling_factor() -> f32 {
    5.5
}

/// Segments tiling overhead (`:473-474`): 100 bytes per 4000 output
/// pixels for the segment tables, verbatim.
pub(super) fn tiling_overhead(width: i32, height: i32) -> u64 {
    let pixels = i64::from(width.max(0)) * i64::from(height.max(0));
    u64::try_from(pixels / 4000 * 100).unwrap_or(0)
}

/// Plane border (`HL_BORDER`, `segbased.c:89`).
const HL_BORDER: i32 = 8;
/// Per-mode closing radius (`recovery_closing`, `:488`), indexed by the
/// validated rebuild mode 0..=6.
const RECOVERY_CLOSE: [i32; 7] = [0, 0, 0, 2, 2, 0, 2];
/// Per-mode gradient attenuation (`attenuate`, `:279`).
const ATTENUATE: [f32; 7] = [0.0, 1.7, 1.0, 1.7, 1.0, 1.0, 1.0];
/// Distance marker (`DT_DISTANCE_TRANSFORM_MAX`).
const DISTANCE_MAX: f32 = 1e20;
/// 2π float (`math.h:61`, all digits).
#[allow(clippy::unreadable_literal, clippy::excessive_precision, clippy::approx_constant)]
// Verbatim upstream decimal; not folded to `TAU` so the text matches the C
// header digit for digit (laplacian's sibling copy).
const TWO_PI: f32 = 6.28318530717958647693;
/// 2^-24 (`noise_generator.h:65`, `0x1.0p-24f`): exact scaling, so the
/// quotient equals the C constant (laplacian's sibling copy).
const INV_2P24: f32 = 1.0 / 16_777_216.0;

/// Rounds up to a multiple (`dt_round_size` for small alignments).
fn round_up(value: usize, align: usize) -> usize {
    value.div_ceil(align) * align
}

/// Row-major plane offset, or out of range (reads zero, writes drop).
fn offset(width: i32, row: i32, col: i32) -> usize {
    usize::try_from(i64::from(row) * i64::from(width) + i64::from(col)).unwrap_or(usize::MAX)
}

/// One plane cell, zero outside the plane (unreachable behind the guards).
fn plane_at(cells: &[f32], width: i32, row: i32, col: i32) -> f32 {
    cells.get(offset(width, row, col)).copied().unwrap_or(0.0)
}

/// Writes one plane cell, dropping out-of-range writes (unreachable).
fn plane_set(cells: &mut [f32], width: i32, row: i32, col: i32, value: f32) {
    if let Some(slot) = cells.get_mut(offset(width, row, col)) {
        *slot = value;
    }
}

/// Clamp with NaN to the floor (`CLAMPF`, `math.h:83`): NaN compares false
/// and lands on `mn` (Rust's `clamp` would keep the NaN).
fn clampf(value: f32, mn: f32, mx: f32) -> f32 {
    if value >= mn {
        if value <= mx { value } else { mx }
    } else {
        mn
    }
}

/// `SplitMix32` seeder (`noise_generator.h:31-38`; laplacian's sibling copy).
#[allow(clippy::unreadable_literal)]
// Verbatim upstream hex words: separators would obscure the text they must
// match digit for digit.
fn splitmix32(seed: u64) -> u32 {
    let mut result = (seed ^ (seed >> 33)).wrapping_mul(0x62a9d9ed799705f5);
    result = (result ^ (result >> 28)).wrapping_mul(0xcb24d0a5c88c35b3);
    (result >> 32) as u32
}

/// One xoshiro128+ draw (`noise_generator.h:49-66`; laplacian's sibling
/// copy): the state updates in place, the top 24 bits scale to unit.
fn xoshiro128plus(state: &mut [u32; 4]) -> f32 {
    let [s0, s1, s2, s3] = *state;
    let result = s0.wrapping_add(s3);
    let t = s1 << 9;
    let n2 = s2 ^ s0;
    let n3 = s3 ^ s1;
    *state = [s0 ^ n3, s1 ^ n2, n2 ^ t, n3.rotate_left(11)];
    #[expect(clippy::cast_precision_loss)]
    // 24-bit values widen exactly.
    let draw = (result >> 8) as f32;
    draw * INV_2P24
}

/// Scalar poissonian noise (`poisson_noise`, `:96-108`): Box-Muller with
/// the Anscombe transform, the draw order verbatim.
fn poisson_noise(mu: f32, sigma: f32, flip: i32, state: &mut [u32; 4]) -> f32 {
    let u1 = xoshiro128plus(state).max(f32::MIN_POSITIVE);
    let u2 = xoshiro128plus(state);
    let noise = if flip != 0 {
        (-2.0 * u1.ln()).sqrt() * (TWO_PI * u2).cos()
    } else {
        (-2.0 * u1.ln()).sqrt() * (TWO_PI * u2).sin()
    };
    let r = noise * sigma + 2.0 * (mu + 3.0 / 8.0).max(0.0).sqrt();
    (r * r - sigma * sigma) / 4.0 - 3.0 / 8.0
}

/// Scharr gradient magnitude (`scharr_gradient`, `math.h:440-453`): `sqrt`
/// takes the promoted `f64` sum and the `f32` return rounds once, exactly
/// like C's `sqrt(gx * gx + gy * gy)` on floats.
fn scharr_gradient(luminance: &[f32], width: i32, row: i32, col: i32) -> f32 {
    let at = |dy: i32, dx: i32| plane_at(luminance, width, row + dy, col + dx);
    let gx = 47.0 / 255.0 * (at(-1, -1) - at(-1, 1) + at(1, -1) - at(1, 1))
        + 162.0 / 255.0 * (at(0, -1) - at(0, 1));
    let gy = 47.0 / 255.0 * (at(-1, -1) - at(1, -1) + at(-1, 1) - at(1, 1))
        + 162.0 / 255.0 * (at(-1, 0) - at(1, 0));
    let sum = gx * gx + gy * gy;
    #[expect(clippy::cast_possible_truncation)] // The f64 sqrt of an f32 sum rounds back to f32, like C's sqrt return to float.
    let magnitude = f64::from(sum).sqrt() as f32;
    magnitude
}

/// Extends the border band from the interior (`_masks_extend_border`,
/// `:429-457`): the sideways loop runs over disjoint rows in parallel,
/// the top/bottom loop serially (strided shares, same values either way).
fn masks_extend_border(mask: &mut [f32], width: i32, height: i32, border: i32) {
    if border <= 0 {
        return;
    }
    let stride = usize::try_from(width).unwrap_or(0).max(1);
    let edge = usize::try_from(border).unwrap_or(0);
    mask.par_chunks_mut(stride).enumerate().for_each(|(row, line)| {
        let Ok(row) = i32::try_from(row) else {
            return;
        };
        if row < border || row >= height - border {
            return;
        }
        let left = line.get(edge).copied().unwrap_or(0.0);
        let right = line
            .get(usize::try_from(width - border - 1).unwrap_or(0))
            .copied()
            .unwrap_or(0.0);
        for slot in line.iter_mut().take(edge) {
            *slot = left;
        }
        for slot in line.iter_mut().skip(usize::try_from(width - border).unwrap_or(0)) {
            *slot = right;
        }
    });
    // Upstream reads the edge rows after the sideways pass; the pick is the
    // nested glib MIN/MAX verbatim (no clamp: tiny planes legitimately read
    // below the border here).
    for col in 0..width {
        let pick = (width - border - 1).min(col.max(border));
        let top = plane_at(mask, width, border, pick);
        let bot = plane_at(mask, width, height - border - 1, pick);
        for i in 0..border {
            plane_set(mask, width, i, col, top);
            plane_set(mask, width, height - i - 1, col, bot);
        }
    }
}

/// Local standard deviation over the 21-cell diamond (`_local_std_deviation`,
/// `:91-106`): the average and the squared-deviation sum in source order.
fn local_std_deviation(cells: &[f32], width: i32, row: i32, col: i32) -> f32 {
    let at = |dy: i32, dx: i32| plane_at(cells, width, row + dy, col + dx);
    let av = (at(-2, -1)
        + at(-2, 0)
        + at(-2, 1)
        + at(-1, -2)
        + at(-1, -1)
        + at(-1, 0)
        + at(-1, 1)
        + at(-1, 2)
        + at(0, -2)
        + at(0, -1)
        + at(0, 0)
        + at(0, 1)
        + at(0, 2)
        + at(1, -2)
        + at(1, -1)
        + at(1, 0)
        + at(1, 1)
        + at(1, 2)
        + at(2, -1)
        + at(2, 0)
        + at(2, 1))
        / 21.0;
    let sq = |v: f32| {
        let d = v - av;
        d * d
    };
    ((sq(at(-2, -1))
        + sq(at(-2, 0))
        + sq(at(-2, 1))
        + sq(at(-1, -2))
        + sq(at(-1, -1))
        + sq(at(-1, 0))
        + sq(at(-1, 1))
        + sq(at(-1, 2))
        + sq(at(0, -2))
        + sq(at(0, -1))
        + sq(at(0, 0))
        + sq(at(0, 1))
        + sq(at(0, 2))
        + sq(at(1, -2))
        + sq(at(1, -1))
        + sq(at(1, 0))
        + sq(at(1, 1))
        + sq(at(1, 2))
        + sq(at(2, -1))
        + sq(at(2, 0))
        + sq(at(2, 1)))
        / 21.0)
        .sqrt()
}

/// Candidate weight (`_calc_weight`, `:108-128`): smoothness from the local
/// deviation times the squared normalized 3x3 medium (zero past the clip
/// line: over-clip cells can never win). The square stays a multiply:
/// upstream calls `sqrf` there.
fn calc_weight(cells: &[f32], width: i32, row: i32, col: i32, clipval: f32) -> f32 {
    let smoothness = (1.0 - 10.0 * local_std_deviation(cells, width, row, col).sqrt()).max(0.0);
    let mut val = 0.0f32;
    for dy in -1..2 {
        for dx in -1..2 {
            val += plane_at(cells, width, row + dy, col + dx);
        }
    }
    let medium = val / (9.0 * clipval);
    let sval = if medium < 1.0 { medium * medium } else { 0.0 };
    sval * smoothness
}

/// Searches every segment's best candidate (`_calc_plane_candidates`,
/// `:130-194`), serially over ids (upstream's dynamic schedule feeds
/// disjoint ids, so any order matches; serial is simplest).
fn calc_plane_candidates(
    plane: &[f32],
    refavg: &[f32],
    seg: &mut Segmentation,
    clipval: f32,
    badlevel: f32,
) {
    const WEIGHTS: [[f32; 5]; 5] = [
        [1.0, 4.0, 6.0, 4.0, 1.0],
        [4.0, 16.0, 24.0, 16.0, 4.0],
        [6.0, 24.0, 36.0, 24.0, 6.0],
        [4.0, 16.0, 24.0, 16.0, 4.0],
        [1.0, 4.0, 6.0, 4.0, 1.0],
    ];
    let (width, height, border) = (seg.width, seg.height, seg.border);
    for id in 2..seg.nr {
        let slot = usize::try_from(id).unwrap_or(usize::MAX);
        if let Some(cell) = seg.val1.get_mut(slot) {
            *cell = 0.0;
        }
        if let Some(cell) = seg.val2.get_mut(slot) {
            *cell = 0.0;
        }
        let ymin = seg.ymin.get(slot).copied().unwrap_or(0);
        let ymax = seg.ymax.get(slot).copied().unwrap_or(0);
        let xmin = seg.xmin.get(slot).copied().unwrap_or(0);
        let xmax = seg.xmax.get(slot).copied().unwrap_or(0);
        if ymax - ymin > 2 && xmax - xmin > 2 {
            let mut testref: Option<(i32, i32)> = None;
            let mut testweight = 0.0f32;
            for row in (border + 2).max(ymin - 2)..(height - border - 2).min(ymax + 3) {
                for col in (border + 2).max(xmin - 2)..(width - border - 2).min(xmax + 3) {
                    let pos = offset(width, row, col);
                    if seg.segment_id(pos) == u32::try_from(id).unwrap_or(0)
                        && plane_at(plane, width, row, col) < clipval
                    {
                        let bordered =
                            seg.data.get(pos).copied().unwrap_or(0) & SEG_ID_MASK != 0;
                        let wht = calc_weight(plane, width, row, col, clipval)
                            * if bordered { 1.0 } else { 0.75 };
                        if wht > testweight {
                            testweight = wht;
                            testref = Some((row, col));
                        }
                    }
                }
            }
            if let Some((trow, tcol)) = testref
                && testweight > 1.0 - badlevel
            {
                let mut sum = 0.0f32;
                let mut pix = 0.0f32;
                for dy in -2..3 {
                    for dx in -2..3 {
                        let here = plane_at(plane, width, trow + dy, tcol + dx);
                        let weight = WEIGHTS
                            .get(usize::try_from(dy + 2).unwrap_or(5))
                            .and_then(|r| r.get(usize::try_from(dx + 2).unwrap_or(5)))
                            .copied()
                            .unwrap_or(0.0);
                        if here < clipval {
                            sum += here * weight;
                            pix += weight;
                        }
                    }
                }
                let av = sum / pix.max(1.0);
                if av > 0.125 * clipval {
                    if let Some(cell) = seg.val1.get_mut(slot) {
                        *cell = clipval.min(av);
                    }
                    if let Some(cell) = seg.val2.get_mut(slot) {
                        *cell = plane_at(refavg, width, trow, tcol);
                    }
                    // Candidate-mark bit (`:189`): only the GUI mask arm
                    // reads it back, but the table stays verbatim.
                    let mark = offset(width, trow, tcol);
                    if let Some(cell) = seg.data.get_mut(mark) {
                        *cell |= SEG_ID_CANDIDATE;
                    }
                }
            }
        }
    }
}

/// Raw cell to plane cell (`_raw_to_plane`, `:424-427`).
fn raw_to_plane(pwidth: usize, row: usize, col: usize) -> usize {
    (HL_BORDER as usize + row / 3) * pwidth + col / 3 + HL_BORDER as usize
}

/// Seed gradients from the luminance Scharr response (`_initial_gradients`,
/// `:234-252`): disjoint cells, row-parallel.
fn initial_gradients(
    luminance: &[f32],
    distance: &[f32],
    gradient: &mut [f32],
    width: i32,
    height: i32,
) {
    let stride = usize::try_from(width).unwrap_or(0).max(1);
    gradient
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(row, out_row)| {
            let Ok(row) = i32::try_from(row) else {
                return;
            };
            if row < HL_BORDER + 2 || row >= height - HL_BORDER - 2 {
                return;
            }
            for (col, slot) in out_row.iter_mut().enumerate() {
                let Ok(col) = i32::try_from(col) else {
                    continue;
                };
                if col < HL_BORDER + 2 || col >= width - HL_BORDER - 2 {
                    continue;
                }
                let here = plane_at(distance, width, row, col);
                *slot = if here > 0.0 && here < 2.0 {
                    4.0 * scharr_gradient(luminance, width, row, col)
                } else {
                    0.0
                };
            }
        });
}

/// Largest distance inside one segment (`_segment_maxdistance`, `:254-275`),
/// serial (upstream's max reduction is order-free, so any order matches).
fn segment_maxdistance(distance: &[f32], seg: &Segmentation, id: i32) -> f32 {
    let slot = usize::try_from(id).unwrap_or(usize::MAX);
    let (width, height, border) = (seg.width, seg.height, seg.border);
    let xmin = seg.xmin.get(slot).copied().unwrap_or(0).saturating_sub(2).max(border);
    let xmax = seg.xmax.get(slot).copied().unwrap_or(0).saturating_add(3).min(width - border);
    let ymin = seg.ymin.get(slot).copied().unwrap_or(0).saturating_sub(2).max(border);
    let ymax = seg.ymax.get(slot).copied().unwrap_or(0).saturating_add(3).min(height - border);
    let uid = u32::try_from(id).unwrap_or(0);
    let mut peak = 0.0f32;
    for row in ymin..ymax {
        for col in xmin..xmax {
            let pos = offset(width, row, col);
            if seg.data.get(pos).copied().unwrap_or(0) == uid {
                peak = peak.max(plane_at(distance, width, row, col));
            }
        }
    }
    peak
}

/// Gradient attenuation for one segment (`_segment_attenuation`, `:277-287`):
/// the table below `ADAPT` (mode 5), the size-adaptive form at/above it.
fn segment_attenuation(seg: &Segmentation, id: i32, mode: i32) -> f32 {
    if mode < 5 {
        ATTENUATE.get(usize::try_from(mode).unwrap_or(0)).copied().unwrap_or(0.0)
    } else {
        let slot = usize::try_from(id).unwrap_or(usize::MAX);
        let maxdist = seg.val1.get(slot).copied().unwrap_or(0.0).max(1.0);
        (0.9 + 3.0 / maxdist).min(1.7)
    }
}

/// Gradient strength (`_segment_correction`, `:289-296`).
fn segment_correction(seg: &Segmentation, id: i32, mode: i32, recovery_close: i32) -> f32 {
    #[expect(clippy::cast_precision_loss)]
    // Closing radii stay single-digit.
    let close = recovery_close as f32;
    segment_attenuation(seg, id, mode) - 0.1 * close
}

/// Propagates one distance ring (`_calc_distance_ring`, `:298-338`),
/// serially in row-major order: the ring reads the plane it writes
/// (previous-ring values), so only the serial order is defined.
#[allow(clippy::too_many_arguments)]
fn calc_distance_ring(
    xmin: i32,
    xmax: i32,
    ymin: i32,
    ymax: i32,
    gradient: &mut [f32],
    distance: &[f32],
    attenuate: f32,
    dist: f32,
    seg: &Segmentation,
    id: u32,
) {
    let width = seg.width;
    for row in ymin..ymax {
        for col in xmin..xmax {
            let here = plane_at(distance, width, row, col);
            let pos = offset(width, row, col);
            if here >= dist && here < dist + 1.5 && seg.data.get(pos).copied().unwrap_or(0) == id {
                let mut grd = 0.0f32;
                let mut cnt = 0.0f32;
                for dy in -2..3 {
                    for dx in -2..3 {
                        let dd = plane_at(distance, width, row + dy, col + dx);
                        if dd >= dist - 1.5 && dd < dist {
                            cnt += 1.0;
                            grd += plane_at(gradient, width, row + dy, col + dx);
                        }
                    }
                }
                if cnt > 0.0 {
                    plane_set(
                        gradient,
                        width,
                        row,
                        col,
                        (grd / cnt * (1.0 + 1.0 / here.powf(attenuate))).min(1.5),
                    );
                }
            }
        }
    }
}

/// Stores the moving mean (`_store_scaled`): `at` is the absolute offset.
fn mean_store(buf: &mut [f32], acc: f32, at: usize, hits: usize) {
    #[expect(clippy::cast_precision_loss)]
    // Hit counts stay in the dozens.
    let scale = hits as f32;
    if let Some(slot) = buf.get_mut(at) {
        *slot = acc / scale;
    }
}

/// One horizontal 1-wide box pass (`_blur_horizontal`, `box_filters.cc`,
/// `N = 1` plain leg): the moving sum with its four phases.
fn box_horizontal(buf: &mut [f32], width: usize, radius: usize, scratch: &mut [f32]) {
    let mut acc = 0.0f32;
    let mut hits = 0usize;
    for x in 0..radius.min(width) {
        let value = buf.get(x).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(x) {
            *slot = value;
        }
        acc += value;
        hits += 1;
    }
    let mut x = 0usize;
    while x <= radius && x.saturating_add(radius) < width {
        let fresh = x.saturating_add(radius);
        let value = buf.get(fresh).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(fresh) {
            *slot = value;
        }
        acc += value;
        hits += 1;
        mean_store(buf, acc, x, hits);
        x += 1;
    }
    while x <= radius && x < width {
        mean_store(buf, acc, x, hits);
        x += 1;
    }
    while x.saturating_add(radius) < width {
        let stale = x.saturating_sub(radius).saturating_sub(1);
        acc -= scratch.get(stale).copied().unwrap_or(0.0);
        let fresh = x.saturating_add(radius);
        let value = buf.get(fresh).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(fresh) {
            *slot = value;
        }
        acc += value;
        mean_store(buf, acc, x, hits);
        x += 1;
    }
    while x < width {
        let stale = x.saturating_sub(radius).saturating_sub(1);
        acc -= scratch.get(stale).copied().unwrap_or(0.0);
        hits = hits.saturating_sub(1);
        mean_store(buf, acc, x, hits);
        x += 1;
    }
}

/// One vertical 1-wide box pass (`_blur_vertical`, `N = 1`): the scratch is
/// the power-of-two circular window, like upstream. `stride` is the full
/// row width; `start` the column offset into `buf`.
fn box_vertical(buf: &mut [f32], start: usize, height: usize, stride: usize, radius: usize) {
    let mut mask = 1usize;
    let mut span = 2usize.saturating_mul(radius).saturating_add(1);
    while span > 1 {
        mask = (mask << 1) | 1;
        span >>= 1;
    }
    let mut scratch = vec![0.0f32; mask + 1];
    let mut acc = 0.0f32;
    let mut hits = 0usize;
    for row in 0..radius.min(height) {
        let value = buf.get(start.saturating_add(row.saturating_mul(stride))).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(row & mask) {
            *slot = value;
        }
        acc += value;
        hits += 1;
    }
    let mut row = 0usize;
    while row <= radius && row.saturating_add(radius) < height {
        let fresh = row.saturating_add(radius);
        let value =
            buf.get(start.saturating_add(fresh.saturating_mul(stride))).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(fresh & mask) {
            *slot = value;
        }
        acc += value;
        hits += 1;
        mean_store(buf, acc, start.saturating_add(row.saturating_mul(stride)), hits);
        row += 1;
    }
    while row <= radius && row < height {
        mean_store(buf, acc, start.saturating_add(row.saturating_mul(stride)), hits);
        row += 1;
    }
    while row.saturating_add(radius) < height {
        let stale = row.saturating_sub(radius).saturating_sub(1) & mask;
        acc -= scratch.get(stale).copied().unwrap_or(0.0);
        let fresh = row.saturating_add(radius);
        let value =
            buf.get(start.saturating_add(fresh.saturating_mul(stride))).copied().unwrap_or(0.0);
        if let Some(slot) = scratch.get_mut(fresh & mask) {
            *slot = value;
        }
        acc += value;
        mean_store(buf, acc, start.saturating_add(row.saturating_mul(stride)), hits);
        row += 1;
    }
    while row < height {
        let stale = row.saturating_sub(radius).saturating_sub(1) & mask;
        acc -= scratch.get(stale).copied().unwrap_or(0.0);
        hits = hits.saturating_sub(1);
        mean_store(buf, acc, start.saturating_add(row.saturating_mul(stride)), hits);
        row += 1;
    }
}

/// 1-wide box mean (`_box_mean<1>`, the `ch == 1` dispatch): rows run
/// parallel (disjoint), columns serial (strided shares, same values either
/// way — every lane computes independently, so the upstream 16/4/1 column
/// grouping reads identically).
fn box_mean_1ch(buf: &mut [f32], height: usize, width: usize, radius: usize, iterations: u32) {
    for _ in 0..iterations {
        buf.par_chunks_mut(width.max(1)).take(height).for_each(|line| {
            let mut scratch = vec![0.0f32; width];
            box_horizontal(line, width.min(line.len()), radius, &mut scratch);
        });
        for col in 0..width {
            box_vertical(buf, col, height, width, radius);
        }
    }
}

/// Reconstructs one all-clipped segment's gradients (`_segment_gradients`,
/// `:340-394`): ring propagation, the size-dependent box blur suppressing
/// ridges, then the strength scaling.
#[allow(clippy::too_many_arguments)]
fn segment_gradients(
    distance: &[f32],
    gradient: &mut [f32],
    tmp: &mut [f32],
    mode: i32,
    seg: &mut Segmentation,
    id: i32,
    recovery_close: i32,
) {
    let slot = usize::try_from(id).unwrap_or(usize::MAX);
    let (width, height, border) = (seg.width, seg.height, seg.border);
    let xmin = seg.xmin.get(slot).copied().unwrap_or(0).saturating_sub(1).max(border);
    let xmax = seg.xmax.get(slot).copied().unwrap_or(0).saturating_add(2).min(width - border);
    let ymin = seg.ymin.get(slot).copied().unwrap_or(0).saturating_sub(1).max(border);
    let ymax = seg.ymax.get(slot).copied().unwrap_or(0).saturating_add(2).min(height - border);
    let attenuate = segment_attenuation(seg, id, mode);
    let strength = segment_correction(seg, id, mode, recovery_close);
    let val1 = seg.val1.get(slot).copied().unwrap_or(0.0);
    let uid = u32::try_from(id).unwrap_or(0);
    let mut ring = 1.5f32;
    while ring < val1 {
        calc_distance_ring(xmin, xmax, ymin, ymax, gradient, distance, attenuate, ring, seg, uid);
        ring += 1.5;
    }
    if ring > 4.0 {
        for row in ymin..ymax {
            for col in xmin..xmax {
                let from = offset(width, row, col);
                let to = offset(xmax - xmin, row - ymin, col - xmin);
                let value = gradient.get(from).copied().unwrap_or(0.0);
                if let Some(slot) = tmp.get_mut(to) {
                    *slot = value;
                }
            }
        }
        let region_h = usize::try_from(ymax - ymin).unwrap_or(0);
        let region_w = usize::try_from(xmax - xmin).unwrap_or(0);
        #[expect(clippy::cast_possible_truncation)]
        // Truncation toward zero is the C float-to-int conversion; ring
        // distances stay positive past the 4.0 gate above.
        let radius = (ring as i32).min(15);
        if let Some(region) = tmp.get_mut(..region_h.saturating_mul(region_w)) {
            box_mean_1ch(
                region,
                region_h,
                region_w,
                usize::try_from(radius).unwrap_or(0),
                2,
            );
        }
        for row in ymin..ymax {
            for col in xmin..xmax {
                let pos = offset(width, row, col);
                if seg.data.get(pos).copied().unwrap_or(0) == uid {
                    let from = offset(xmax - xmin, row - ymin, col - xmin);
                    let value = tmp.get(from).copied().unwrap_or(0.0);
                    if let Some(slot) = gradient.get_mut(pos) {
                        *slot = value;
                    }
                }
            }
        }
    }
    let stride = usize::try_from(width).unwrap_or(0).max(1);
    let seg_data = &seg.data;
    gradient
        .par_chunks_mut(stride)
        .enumerate()
        .for_each(|(row, out_row)| {
            let Ok(row) = i32::try_from(row) else {
                return;
            };
            if row < ymin || row >= ymax {
                return;
            }
            for (col, slot) in out_row.iter_mut().enumerate() {
                let Ok(col) = i32::try_from(col) else {
                    continue;
                };
                if col < xmin || col >= xmax {
                    continue;
                }
                if seg_data.get(offset(width, row, col)).copied().unwrap_or(0) == uid {
                    *slot *= strength;
                }
            }
        });
}

/// Adds Poisson noise over one segment (`_add_poisson_noise`, `:396-422`):
/// the generator state chains in row-major order, so the loop is serial.
/// The seeds are the box origin plus the two constants — deterministic.
fn add_poisson_noise(luminance: &mut [f32], seg: &Segmentation, id: i32, noise_level: f32) {
    let slot = usize::try_from(id).unwrap_or(usize::MAX);
    let (width, height, border) = (seg.width, seg.height, seg.border);
    let xmin = seg.xmin.get(slot).copied().unwrap_or(0).max(border);
    let xmax = seg.xmax.get(slot).copied().unwrap_or(0).saturating_add(1).min(width - border);
    let ymin = seg.ymin.get(slot).copied().unwrap_or(0).max(border);
    let ymax = seg.ymax.get(slot).copied().unwrap_or(0).saturating_add(1).min(height - border);
    let uid = u32::try_from(id).unwrap_or(0);
    let mut state = [
        splitmix32(u64::try_from(ymin).unwrap_or(0)),
        splitmix32(u64::try_from(xmin).unwrap_or(0)),
        splitmix32(1337),
        splitmix32(666),
    ];
    for _ in 0..4 {
        xoshiro128plus(&mut state);
    }
    for row in ymin..ymax {
        for col in xmin..xmax {
            let pos = offset(width, row, col);
            if seg.data.get(pos).copied().unwrap_or(0) == uid
                && let Some(slot) = luminance.get_mut(pos)
            {
                let pnoise = poisson_noise(*slot * noise_level, noise_level, col & 1, &mut state);
                *slot += pnoise;
            }
        }
    }
}

/// One 1-D squared-distance pass (`_image_distance_transform`,
/// `distance_transform.c:59-91`): lower-envelope parabolas, verbatim order.
/// The envelope index never runs below zero (the first intersection sits
/// at `-MAX`), so the saturating step matches the C decrement.
#[allow(clippy::cast_precision_loss)]
// Line lengths stay in the thousands; every conversion mirrors a C
// int-to-float.
#[allow(clippy::many_single_char_names)]
// Single letters mirror upstream's `f`/`z`/`d`/`v`/`n`/`k`/`q`/`s`.
fn distance_line(f: &[f32], z: &mut [f32], d: &mut [f32], v: &mut [i32], n: usize) {
    let mut k = 0usize;
    if let Some(slot) = v.get_mut(0) {
        *slot = 0;
    }
    if let Some(slot) = z.get_mut(0) {
        *slot = -DISTANCE_MAX;
    }
    if let Some(slot) = z.get_mut(1) {
        *slot = DISTANCE_MAX;
    }
    for q in 1..n {
        let qi = i32::try_from(q).unwrap_or(0);
        let at = |v: &[i32], k: usize| v.get(k).copied().unwrap_or(0);
        let fq = f.get(q).copied().unwrap_or(0.0);
        let mut s = (fq + qi as f32 * qi as f32)
            - (f.get(usize::try_from(at(v, k)).unwrap_or(0)).copied().unwrap_or(0.0)
                + at(v, k) as f32 * at(v, k) as f32);
        loop {
            let vk = at(v, k);
            if s > z.get(k).copied().unwrap_or(0.0) * (2 * qi - 2 * vk) as f32 {
                break;
            }
            k = k.saturating_sub(1);
            let vk = at(v, k);
            s = (fq + qi as f32 * qi as f32)
                - (f.get(usize::try_from(vk).unwrap_or(0)).copied().unwrap_or(0.0)
                    + vk as f32 * vk as f32);
        }
        let vk = at(v, k);
        s /= (2 * qi - 2 * vk) as f32;
        k += 1;
        if let Some(slot) = v.get_mut(k) {
            *slot = qi;
        }
        if let Some(slot) = z.get_mut(k) {
            *slot = s;
        }
        if let Some(slot) = z.get_mut(k + 1) {
            *slot = DISTANCE_MAX;
        }
    }
    k = 0;
    for q in 0..n {
        let qi = i32::try_from(q).unwrap_or(0);
        while z.get(k + 1).copied().unwrap_or(DISTANCE_MAX) < qi as f32 {
            k += 1;
        }
        let vk = v.get(k).copied().unwrap_or(0);
        let span = (qi - vk) as f32;
        if let Some(slot) = d.get_mut(q) {
            *slot =
                span * span + f.get(usize::try_from(vk).unwrap_or(0)).copied().unwrap_or(0.0);
        }
    }
}

/// Euclidean distance transform in place (`dt_image_distance_transform`,
/// `distance_transform.c:93-155`, `DT_DISTANCE_TRANSFORM_NONE`): the
/// column pass then the row pass with the root and the running maximum.
/// The `MASK` and default arms have no caller (the driver pre-fills the
/// plane and always passes `NONE`), so they stay out.
#[allow(clippy::many_single_char_names)]
// Single letters mirror upstream's `f`/`z`/`d`/`v` scratch plus the `w`/`h`
// dims.
fn distance_transform(out: &mut [f32], width: i32, height: i32) -> Result<f32, PipeError> {
    let w = usize::try_from(width).unwrap_or(0);
    let h = usize::try_from(height).unwrap_or(0);
    let maxdim = w.max(h);
    let mut f = Vec::new();
    f.try_reserve_exact(maxdim)
        .map_err(|_| PipeError::Backend("highlights segments distance over budget".to_owned()))?;
    f.resize(maxdim, 0.0);
    let mut z = Vec::new();
    z.try_reserve_exact(maxdim.saturating_add(1))
        .map_err(|_| PipeError::Backend("highlights segments distance over budget".to_owned()))?;
    z.resize(maxdim + 1, 0.0);
    let mut d = Vec::new();
    d.try_reserve_exact(maxdim)
        .map_err(|_| PipeError::Backend("highlights segments distance over budget".to_owned()))?;
    d.resize(maxdim, 0.0);
    let mut v = Vec::new();
    v.try_reserve_exact(maxdim)
        .map_err(|_| PipeError::Backend("highlights segments distance over budget".to_owned()))?;
    v.resize(maxdim, 0);
    for x in 0..w {
        let Ok(x) = i32::try_from(x) else {
            continue;
        };
        for (y, slot) in f.iter_mut().enumerate().take(h) {
            let Ok(y) = i32::try_from(y) else {
                continue;
            };
            *slot = plane_at(out, width, y, x);
        }
        distance_line(&f, &mut z, &mut d, &mut v, h);
        for (y, value) in d.iter().enumerate().take(h) {
            let Ok(y) = i32::try_from(y) else {
                continue;
            };
            plane_set(out, width, y, x, *value);
        }
    }
    let mut peak = 0.0f32;
    for y in 0..h {
        let Ok(y) = i32::try_from(y) else {
            continue;
        };
        for (x, slot) in f.iter_mut().enumerate().take(w) {
            let Ok(x) = i32::try_from(x) else {
                continue;
            };
            *slot = plane_at(out, width, y, x);
        }
        distance_line(&f, &mut z, &mut d, &mut v, w);
        for (x, value) in d.iter().enumerate().take(w) {
            let Ok(x) = i32::try_from(x) else {
                continue;
            };
            let rooted = value.sqrt();
            plane_set(out, width, y, x, rooted);
            peak = peak.max(rooted);
        }
    }
    Ok(peak)
}

/// 9x9 gaussian coefficients (`_calc_9x9_gauss_coeffs`, `gaussian.c:90-125`):
/// the quarter table from the normalized radial kernel.
fn gauss_coeffs(sigma: f32) -> [f32; 25] {
    let mut kernel = [0.0f32; 81];
    let range = 4.5 * 4.5;
    let temp = -2.0 * sigma * sigma;
    let mut sum = 0.0f32;
    for k in -4..5 {
        for j in -4..5 {
            let rr = k * k + j * j;
            #[expect(clippy::cast_precision_loss)]
            // Single-digit radii widen exactly.
            let rad = rr as f32;
            let at = usize::try_from((k + 4) * 9 + (j + 4)).unwrap_or(usize::MAX);
            if rad <= range {
                let value = (rad / temp).exp();
                if let Some(slot) = kernel.get_mut(at) {
                    *slot = value;
                }
                sum += value;
            } else if let Some(slot) = kernel.get_mut(at) {
                *slot = 0.0;
            }
        }
    }
    let mut coeffs = [0.0f32; 25];
    for k in 0..5 {
        for j in 0..5 {
            let from = kernel.get((k + 4) * 9 + (j + 4)).copied().unwrap_or(0.0);
            if let Some(slot) = coeffs.get_mut(5 * k + j) {
                *slot = from / sum;
            }
        }
    }
    coeffs
}

/// 1-wide 9x9 fast blur (`_fast_9x9_kernel_1`, `gaussian.c:550-622`):
/// interior cells run the folded 13-term sum, edge cells the clamped
/// triple loop; disjoint rows run parallel.
fn fast_blur_1ch(
    src: &[f32],
    dst: &mut [f32],
    width: i32,
    height: i32,
    sigma: f32,
    min: f32,
    max: f32,
) {
    let kern = gauss_coeffs(sigma);
    let k = |i: usize| kern.get(i).copied().unwrap_or(0.0);
    let stride = usize::try_from(width).unwrap_or(0).max(1);
    dst.par_chunks_mut(stride).enumerate().for_each(|(row, out_row)| {
        let Ok(row) = i32::try_from(row) else {
            return;
        };
        if row < 0 || row >= height {
            return;
        }
        for (col, slot) in out_row.iter_mut().enumerate() {
            let Ok(col) = i32::try_from(col) else {
                continue;
            };
            if col < 0 || col >= width {
                continue;
            }
            let at = |dy: i32, dx: i32| plane_at(src, width, row + dy, col + dx);
            let mut val = 0.0f32;
            if col >= 4 && row >= 4 && col + 4 < width && row + 4 < height {
                val = k(10 + 4)
                    * (at(-4, -2)
                        + at(-4, 2)
                        + at(-2, -4)
                        + at(-2, 4)
                        + at(2, -4)
                        + at(2, 4)
                        + at(4, -2)
                        + at(4, 2))
                    + k(5 + 4)
                        * (at(-4, -1)
                            + at(-4, 1)
                            + at(-1, -4)
                            + at(-1, 4)
                            + at(1, -4)
                            + at(1, 4)
                            + at(4, -1)
                            + at(4, 1))
                    + k(4) * (at(-4, 0) + at(0, -4) + at(0, 4) + at(4, 0))
                    + k(15 + 3) * (at(-3, -3) + at(-3, 3) + at(3, -3) + at(3, 3))
                    + k(10 + 3)
                        * (at(-3, -2)
                            + at(-3, 2)
                            + at(-2, -3)
                            + at(-2, 3)
                            + at(2, -3)
                            + at(2, 3)
                            + at(3, -2)
                            + at(3, 2))
                    + k(5 + 3)
                        * (at(-3, -1)
                            + at(-3, 1)
                            + at(-1, -3)
                            + at(-1, 3)
                            + at(1, -3)
                            + at(1, 3)
                            + at(3, -1)
                            + at(3, 1))
                    + k(3) * (at(-3, 0) + at(0, -3) + at(0, 3) + at(3, 0))
                    + k(10 + 2) * (at(-2, -2) + at(-2, 2) + at(2, -2) + at(2, 2))
                    + k(5 + 2)
                        * (at(-2, -1)
                            + at(-2, 1)
                            + at(-1, -2)
                            + at(-1, 2)
                            + at(1, -2)
                            + at(1, 2)
                            + at(2, -1)
                            + at(2, 1))
                    + k(2) * (at(-2, 0) + at(0, -2) + at(0, 2) + at(2, 0))
                    + k(5 + 1) * (at(-1, -1) + at(-1, 1) + at(1, -1) + at(1, 1))
                    + k(1) * (at(-1, 0) + at(0, -1) + at(0, 1) + at(1, 0))
                    + k(0) * at(0, 0);
            } else {
                for ir in -4..5 {
                    let irow = row + ir;
                    if irow >= 0 && irow < height {
                        for ic in -4..5 {
                            let icol = col + ic;
                            if icol >= 0 && icol < width {
                                let coeff =
                                    k(usize::try_from(5 * ir.abs() + ic.abs()).unwrap_or(24));
                                val += coeff * plane_at(src, width, irow, icol);
                            }
                        }
                    }
                }
            }
            *slot = clampf(val, min, max);
        }
    });
}

/// Copies the kept buffer's window to the output tile (`:716-764` with
/// `do_masking` false: the copy at `:729` reads `tmpout[idx]`, the mask arms
/// stay out): `inrow = row + win_y`, `incol = col + win_x`, out-of-input
/// pixels read `0.0` (`:762`). A whole-frame window copies one to one.
#[allow(clippy::too_many_arguments)]
// One windowed copy with its kept/output geometry; a struct for nine scalars
// would scatter the two call sites.
fn write_output(
    dst: &mut [f32],
    dst_stride: usize,
    kept: &[f32],
    kept_rows: usize,
    kept_width: usize,
    out_rows: usize,
    out_width: usize,
    win_x: usize,
    win_y: usize,
) {
    if out_rows == 0 || out_width == 0 {
        return; // empty loops upstream
    }
    for (r, d_row) in dst.chunks_mut(dst_stride.max(1)).take(out_rows).enumerate() {
        // Saturating add plus an explicit gate: overflowed coordinates fail
        // the compare and read `0.0`, like the C out-of-range arm.
        let irow = r.saturating_add(win_y);
        let in_row = irow < kept_rows;
        for (c, slot) in d_row.iter_mut().take(out_width).enumerate() {
            let icol = c.saturating_add(win_x);
            *slot = if in_row && icol < kept_width {
                kept.get(irow * kept_width + icol).copied().unwrap_or(0.0)
            } else {
                0.0
            };
        }
    }
}

/// Populates the third-size planes and clip masks (`:527-579`), serially in
/// row-major order like the no-OpenMP build (the integer reductions are
/// order-free, so any order matches; serial is simplest). Returns the
/// clipped-lane count plus whether any cell clips in all lanes.
#[allow(clippy::too_many_arguments)]
fn populate(
    tmpout: &[f32],
    red: &mut [f32],
    green: &mut [f32],
    blue: &mut [f32],
    ref_red: &mut [f32],
    ref_green: &mut [f32],
    ref_blue: &mut [f32],
    seg_red: &mut Segmentation,
    seg_green: &mut Segmentation,
    seg_blue: &mut Segmentation,
    seg_all: &mut Segmentation,
    rows: usize,
    width: usize,
    cfa: ShiftedCfa,
    correction: &[f32; 4],
    cube_coeffs: &[f32; 3],
    is_bayer: bool,
    pwidth: usize,
) -> (i32, bool) {
    let mut cntclipped = 0i32;
    let mut has_allclipped = false;
    for row in (0..rows).step_by(3) {
        // Bayer boxes align to a green left edge so the 3x3 holds a 5:2:2
        // ratio (`:537`); X-Trans starts at 0 like upstream.
        let col_start = usize::from(is_bayer && cfa.color_at(row, 0) != 1);
        for col in (col_start..width).step_by(3) {
            let mut mean = [0.0f32; 4];
            let mut count = [0u32; 4];
            for dy in row..row + 3 {
                for dx in col..col + 3 {
                    if dx < width && dy < rows {
                        let val = tmpout.get(dy * width + dx).copied().unwrap_or(0.0);
                        let lane = cfa.color_at(dy, dx);
                        if let (Some(m), Some(k)) = (mean.get_mut(lane), count.get_mut(lane)) {
                            *m += val;
                            *k += 1;
                        }
                    }
                }
            }
            for ((m, k), f) in mean.iter_mut().zip(count.iter()).zip(correction.iter()) {
                #[allow(clippy::cast_precision_loss)]
                // Sensel counts below 2^24 convert exactly.
                let lanes = *k as f32;
                *m = if *k > 0 { (f * *m / lanes).cbrt() } else { 0.0 };
            }
            #[allow(clippy::manual_midpoint)]
            // Upstream adds then halves; `midpoint` would round
            // differently (opposed's sibling closure).
            let opp = |a: usize, b: usize| -> f32 {
                0.5 * (mean.get(a).copied().unwrap_or(0.0) + mean.get(b).copied().unwrap_or(0.0))
            };
            let cube_refavg = [opp(1, 2), opp(0, 2), opp(0, 1)];
            let o = raw_to_plane(pwidth, row, col);
            let mut allclipped = 0;
            for lane in 0..3 {
                let value = mean.get(lane).copied().unwrap_or(0.0);
                if lane == 0 {
                    if let Some(slot) = red.get_mut(o) {
                        *slot = value;
                    }
                    if let Some(slot) = ref_red.get_mut(o) {
                        *slot = cube_refavg.get(lane).copied().unwrap_or(0.0);
                    }
                } else if lane == 1 {
                    if let Some(slot) = green.get_mut(o) {
                        *slot = value;
                    }
                    if let Some(slot) = ref_green.get_mut(o) {
                        *slot = cube_refavg.get(lane).copied().unwrap_or(0.0);
                    }
                } else {
                    if let Some(slot) = blue.get_mut(o) {
                        *slot = value;
                    }
                    if let Some(slot) = ref_blue.get_mut(o) {
                        *slot = cube_refavg.get(lane).copied().unwrap_or(0.0);
                    }
                }
                if value > cube_coeffs.get(lane).copied().unwrap_or(0.0) {
                    allclipped += 1;
                    if lane == 0 {
                        if let Some(slot) = seg_red.data.get_mut(o) {
                            *slot = 1;
                        }
                    } else if lane == 1 {
                        if let Some(slot) = seg_green.data.get_mut(o) {
                            *slot = 1;
                        }
                    } else if let Some(slot) = seg_blue.data.get_mut(o) {
                        *slot = 1;
                    }
                }
            }
            if let Some(slot) = seg_all.data.get_mut(o) {
                *slot = u32::from(allclipped == 3);
            }
            has_allclipped |= allclipped == 3;
            cntclipped += allclipped;
        }
    }
    (cntclipped, has_allclipped)
}

/// Candidate writeback (`:606-631`), serially in row-major order (see the
/// module docs): clipped sensels take the segment candidate's chrominance
/// relative to the local reference, at least their input value — into both
/// the kept buffer and the lane plane.
#[allow(clippy::too_many_arguments, clippy::float_cmp)]
// Bitwise `!=` is upstream's missing-candidate guard (`candidate != 0.0f`).
fn candidate_writeback(
    input: &[f32],
    kept: &mut [f32],
    red: &mut [f32],
    green: &mut [f32],
    blue: &mut [f32],
    seg_red: &Segmentation,
    seg_green: &Segmentation,
    seg_blue: &Segmentation,
    rows: usize,
    width: usize,
    src_stride: usize,
    cfa: ShiftedCfa,
    correction: &[f32; 4],
    clips: &[f32; 3],
    pwidth: usize,
) {
    for row in 1..rows.saturating_sub(1) {
        for col in 1..width.saturating_sub(1) {
            let here = row * src_stride + col;
            let inval = input.get(here).copied().unwrap_or(0.0).max(0.0);
            let color = cfa.color_at(row, col);
            if inval > clips.get(color).copied().unwrap_or(0.0) {
                let o = raw_to_plane(pwidth, row, col);
                let seg = if color == 0 {
                    seg_red
                } else if color == 1 {
                    seg_green
                } else {
                    seg_blue
                };
                let pid = seg.segment_id(o);
                if pid > 1 && pid < u32::try_from(seg.nr).unwrap_or(0) {
                    let slot = usize::try_from(pid).unwrap_or(usize::MAX);
                    let candidate = seg.val1.get(slot).copied().unwrap_or(0.0);
                    if candidate != 0.0 {
                        let reference = seg.val2.get(slot).copied().unwrap_or(0.0);
                        let local = opposed::calc_refavg(
                            input, src_stride, rows, width, row, col, cfa, *correction, false,
                        );
                        let cubed = local + candidate - reference;
                        let oval = cubed * cubed * cubed;
                        let value = inval.max(oval);
                        if let Some(slot) = kept.get_mut(row * width + col) {
                            *slot = value;
                        }
                        if color == 0 {
                            if let Some(slot) = red.get_mut(o) {
                                *slot = value;
                            }
                        } else if color == 1 {
                            if let Some(slot) = green.get_mut(o) {
                                *slot = value;
                            }
                        } else if let Some(slot) = blue.get_mut(o) {
                            *slot = value;
                        }
                    }
                }
            }
        }
    }
}

/// Rebuild preparation (`:644-661`): all-clipped combine, the gradient
/// and distance fills, the luminance proxy plus distance prefill, the
/// border extend, and the proxy blur. Split out so `rebuild` stays under
/// the line cap.
#[allow(clippy::too_many_arguments)]
fn rebuild_prepare(
    red: &[f32],
    green: &[f32],
    blue: &[f32],
    distance: &mut [f32],
    gradient: &mut [f32],
    luminance: &mut [f32],
    tmp: &mut [f32],
    seg_all: &mut Segmentation,
    recovery_close: i32,
    strength: f32,
    icoeffs: &[f32; 3],
    pwidth: i32,
    pheight: i32,
) {
    seg_all.combine(recovery_close);
    let fill = (5.0 * strength).min(1.0);
    let area = usize::try_from(pwidth).unwrap_or(0) * usize::try_from(pheight).unwrap_or(0);
    for slot in gradient.iter_mut().take(area) {
        *slot = fill;
    }
    for slot in distance.iter_mut().take(area) {
        *slot = 0.0;
    }
    // Luminance proxy plus the distance prefill (`:649-659`), disjoint
    // rows in parallel.
    let border = seg_all.border;
    let stride = usize::try_from(pwidth).unwrap_or(0).max(1);
    let seg_data = &seg_all.data;
    tmp.par_chunks_mut(stride)
        .zip(distance.par_chunks_mut(stride))
        .enumerate()
        .for_each(|(row, (t_row, d_row))| {
            let Ok(row) = i32::try_from(row) else {
                return;
            };
            if row < border || row >= pheight - border {
                return;
            }
            for (col, (t_slot, d_slot)) in t_row.iter_mut().zip(d_row.iter_mut()).enumerate() {
                let Ok(col) = i32::try_from(col) else {
                    continue;
                };
                if col < border || col >= pwidth - border {
                    continue;
                }
                let pos = offset(pwidth, row, col);
                *t_slot = (red.get(pos).copied().unwrap_or(0.0) * icoeffs[0]
                    + green.get(pos).copied().unwrap_or(0.0) * icoeffs[1]
                    + blue.get(pos).copied().unwrap_or(0.0) * icoeffs[2])
                    / 3.0;
                *d_slot = if seg_data.get(pos).copied().unwrap_or(0) == 1 {
                    DISTANCE_MAX
                } else {
                    0.0
                };
            }
        });
    masks_extend_border(tmp, pwidth, pheight, border);
    fast_blur_1ch(tmp, luminance, pwidth, pheight, 1.2, 0.0, 20.0);
}

/// Sigmoid-weighted rebuild writeback (`:694-711`): disjoint sensels in
/// parallel, into the kept buffer. Split out so `rebuild` stays under the
/// line cap.
#[allow(clippy::too_many_arguments)]
fn rebuild_writeback(
    kept: &mut [f32],
    input: &[f32],
    distance: &[f32],
    gradient: &[f32],
    clips: &[f32; 3],
    rows: usize,
    width: usize,
    src_stride: usize,
    cfa: ShiftedCfa,
    pwidth: i32,
    strength: f32,
    recovery_close: i32,
) {
    #[expect(clippy::cast_precision_loss)]
    // Closing radii stay single-digit.
    let dshift = 2.0 + recovery_close as f32;
    kept.par_chunks_mut(width.max(1))
        .enumerate()
        .take(rows)
        .for_each(|(row, k_row)| {
            for (col, slot) in k_row.iter_mut().take(width).enumerate() {
                if row == 0 || row + 1 >= rows || col == 0 || col + 1 >= width {
                    continue;
                }
                let ival = input.get(row * src_stride + col).copied().unwrap_or(0.0).max(0.0);
                let color = cfa.color_at(row, col);
                if ival > clips.get(color).copied().unwrap_or(0.0) {
                    let o = raw_to_plane(usize::try_from(pwidth).unwrap_or(0), row, col);
                    let dist = distance.get(o).copied().unwrap_or(0.0);
                    let effect = strength / (1.0 + (-(dist - dshift)).exp());
                    *slot += (gradient.get(o).copied().unwrap_or(0.0) * effect).max(0.0);
                }
            }
        });
}

/// All-clipped gradient rebuild (`:634-712`): luminance proxy, distance
/// transform, per-segment gradients, blur, optional noise, and the
/// sigmoid-weighted writeback into the kept buffer.
#[allow(clippy::too_many_arguments)]
fn rebuild(
    kept: &mut [f32],
    input: &[f32],
    red: &[f32],
    green: &[f32],
    blue: &[f32],
    distance: &mut [f32],
    gradient: &mut [f32],
    luminance: &mut [f32],
    recout: &mut [f32],
    tmp: &mut [f32],
    seg_all: &mut Segmentation,
    recovery: i32,
    recovery_close: i32,
    strength: f32,
    noise_level: f32,
    icoeffs: &[f32; 3],
    clips: &[f32; 3],
    rows: usize,
    width: usize,
    src_stride: usize,
    cfa: ShiftedCfa,
    pwidth: i32,
    pheight: i32,
) -> Result<(), PipeError> {
    rebuild_prepare(
        red, green, blue, distance, gradient, luminance, tmp, seg_all, recovery_close,
        strength, icoeffs, pwidth, pheight,
    );
    // Upstream enters on `max_distance > 3.0` (`:689`), so NaN skips the
    // rebuild; the negated form below keeps that (unreachable: the plane
    // holds only 0/`MAX`-derived distances).
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    // The negation is the point: NaN must skip, like upstream's `if(>)`.
    if !(distance_transform(distance, pwidth, pheight)? > 3.0) {
        return Ok(());
    }
    seg_all.segmentize()?;
    initial_gradients(luminance, distance, recout, pwidth, pheight);
    masks_extend_border(recout, pwidth, pheight, seg_all.border);
    for id in 2..seg_all.nr {
        let slot = usize::try_from(id).unwrap_or(usize::MAX);
        let peak = segment_maxdistance(distance, seg_all, id);
        if let Some(cell) = seg_all.val1.get_mut(slot) {
            *cell = peak;
        }
        if peak > 2.0 {
            segment_gradients(distance, recout, tmp, recovery, seg_all, id, recovery_close);
        }
    }
    fast_blur_1ch(recout, gradient, pwidth, pheight, 1.2, 0.0, 20.0);
    if noise_level > 0.0 {
        for id in 2..seg_all.nr {
            let slot = usize::try_from(id).unwrap_or(usize::MAX);
            if seg_all.val1.get(slot).copied().unwrap_or(0.0) > 3.0 {
                add_poisson_noise(gradient, seg_all, id, noise_level);
            }
        }
    }
    rebuild_writeback(
        kept, input, distance, gradient, clips, rows, width, src_stride, cfa, pwidth, strength,
        recovery_close,
    );
    Ok(())
}

/// Clip lines and correction (`:472-484`): the floored threshold, the raw
/// white-balance multipliers, the late-correction scaling, and the
/// correction-folded cube roots. Split out so `run` stays under the line cap.
fn setup_lines(
    clipper: f32,
    wb: &lightamer_iop_traits::TemperatureState,
) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 4]) {
    // Effective line (`:472`, glib `MAX` against the 0.1 floor).
    let clipval = if 0.1 > clipper { 0.1 } else { clipper };
    // Published white balance (`:474`, read raw like upstream): unpublished
    // chains read the memset pipe's zeros here (single-module harness only;
    // in-pipe temperature always publishes), so the gate below mirrors the
    // C zeros instead of this pipe's unit default.
    let icoeffs = if wb.enabled {
        [
            wb.coeffs.first().copied().unwrap_or(1.0),
            wb.coeffs.get(1).copied().unwrap_or(1.0),
            wb.coeffs.get(2).copied().unwrap_or(1.0),
        ]
    } else {
        [0.0; 3]
    };
    let clips = [clipval * icoeffs[0], clipval * icoeffs[1], clipval * icoeffs[2]];
    // Late-correction scaling (`dt_dev_wb_get_rgb_correction`,
    // `format.h:46-55`): D65 over the applied multipliers per lane (the
    // double ratio narrows once, like upstream's float store), unit
    // without late correction or below the 1e-6 multiplier guard. The gate
    // is `dt_dev_wb_late_correction` (`format.h:104-108`): enabled and
    // flag together.
    let correction = if wb.enabled && wb.late_correction {
        let [c0, c1, c2, _] = wb.coeffs;
        let [d0, d1, d2, _] = wb.d65_coeffs;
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
    // Cube-rooted clip lines (`:481-484`), folded with the correction.
    let cube_coeffs = [
        (clips[0] * correction[0]).cbrt(),
        (clips[1] * correction[1]).cbrt(),
        (clips[2] * correction[2]).cbrt(),
    ];
    (icoeffs, clips, cube_coeffs, correction)
}

/// Plane geometry (`:490-494`): third-size dimensions, the rounded plane
/// size, and the slot budget (frame pixels times the scale squared over
/// 4000, truncated like the C conversion). Split out so `run` stays under
/// the line cap.
///
/// # Errors
///
/// [`PipeError::Backend`] when the dimensions overflow.
fn setup_geometry(
    rows: usize,
    width: usize,
    tile_scale: f32,
) -> Result<(i32, i32, usize, i32), PipeError> {
    #[expect(clippy::cast_precision_loss)]
    // Frame sizes stay in the tens of millions.
    let pixels = (i64::try_from(rows).unwrap_or(0) * i64::try_from(width).unwrap_or(0)) as f32;
    #[expect(clippy::cast_possible_truncation)]
    // Truncation toward zero is the C float-to-int conversion.
    let segmentation_limit = (pixels * (tile_scale * tile_scale) / 4000.0) as i32;
    let pwidth = i32::try_from(round_up(width / 3, 2) + 2 * HL_BORDER as usize)
        .map_err(|_| PipeError::Backend("highlights segments plane overflows".to_owned()))?;
    let pheight = i32::try_from(round_up(rows / 3, 2) + 2 * HL_BORDER as usize)
        .map_err(|_| PipeError::Backend("highlights segments plane overflows".to_owned()))?;
    let p_size = round_up(
        usize::try_from(pwidth)
            .ok()
            .and_then(|w| usize::try_from(pheight).ok().and_then(|h| w.checked_mul(h)))
            .ok_or_else(|| PipeError::Backend("highlights segments plane overflows".to_owned()))?,
        64,
    );
    Ok((pwidth, pheight, p_size, segmentation_limit))
}

/// Allocates the eight float planes (`:496-509`), typed on failure. Split
/// out so `run` stays under the line cap.
///
/// # Errors
///
/// [`PipeError::Backend`] when a plane cannot be allocated.
fn alloc_planes(p_size: usize) -> Result<[Vec<f32>; 8], PipeError> {
    let mut planes: [Vec<f32>; 8] = [
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ];
    for plane in &mut planes {
        plane
            .try_reserve_exact(p_size)
            .map_err(|_| PipeError::Backend("highlights segments plane over budget".to_owned()))?;
        plane.resize(p_size, 0.0);
    }
    Ok(planes)
}

/// Segmentation-based reconstruction (`_process_segmentation`, `:449-757`):
/// the opposed pre-pass, per-lane segmentation with candidate inpainting,
/// then the optional all-clipped gradient rebuild. Everything runs on the
/// whole input; only the final copy writes the output window (`:715-764`).
///
/// # Errors
///
/// [`PipeError::Backend`] when a plane, table, or kept buffer cannot be
/// allocated (upstream logs and bails or copies through; this pipe refuses
/// typed instead of rendering partial planes).
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    clipper: f32,
    strength: f32,
    noise_level: f32,
    candidating: f32,
    combine: f32,
    recovery: i32,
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
    is_xtrans: bool,
    tile_scale: f32,
    state: &mut PipeState,
) -> Result<(), PipeError> {
    if rows == 0 || width == 0 {
        return Ok(()); // empty loops upstream
    }
    // Opposed pre-pass (`process` `:1008`, `keep = TRUE`): same clip line,
    // kept buffer only.
    let mut tmpout = opposed::run_keep(clipper, src, rows, width, src_stride, cfa, state)?;
    let wb = state.temperature;
    let (icoeffs, clips, cube_coeffs, correction) = setup_lines(clipper, &wb);
    let recovery_close =
        RECOVERY_CLOSE.get(usize::try_from(recovery).unwrap_or(0)).copied().unwrap_or(0);
    let (pwidth, pheight, p_size, segmentation_limit) = setup_geometry(rows, width, tile_scale)?;
    let [mut red, mut green, mut blue, mut distance, mut gradient, mut luminance, mut recout, mut tmp] =
        alloc_planes(p_size)?;
    let mut seg_red = Segmentation::init(pwidth, pheight, HL_BORDER + 1, segmentation_limit)?;
    let mut seg_green = Segmentation::init(pwidth, pheight, HL_BORDER + 1, segmentation_limit)?;
    let mut seg_blue = Segmentation::init(pwidth, pheight, HL_BORDER + 1, segmentation_limit)?;
    let mut seg_all = Segmentation::init(pwidth, pheight, HL_BORDER + 1, segmentation_limit)?;
    // The reference planes alias the auxiliary slots (`:507-509`): the
    // candidate search reads them before the rebuild reuses the slots.
    let (anyclipped, has_allclipped) = populate(
        &tmpout,
        &mut red,
        &mut green,
        &mut blue,
        &mut gradient,
        &mut luminance,
        &mut recout,
        &mut seg_red,
        &mut seg_green,
        &mut seg_blue,
        &mut seg_all,
        rows,
        width,
        cfa,
        &correction,
        &cube_coeffs,
        !is_xtrans,
        usize::try_from(pwidth).unwrap_or(0),
    );
    if anyclipped < 20 {
        // Nothing to rebuild (`:581-582`, `vmode` is always off here): the
        // output keeps the pre-pass, like upstream's pre-pass output loop.
        write_output(dst, dst_stride, &tmpout, rows, width, out_rows, out_width, win_x, win_y);
        return Ok(());
    }
    masks_extend_border(&mut red, pwidth, pheight, HL_BORDER);
    masks_extend_border(&mut green, pwidth, pheight, HL_BORDER);
    masks_extend_border(&mut blue, pwidth, pheight, HL_BORDER);
    #[expect(clippy::cast_possible_truncation)]
    // Upstream passes the float into the int parameter (truncation); the UI
    // domain 0..=8 keeps it in range.
    let combine_radius = combine as i32;
    seg_red.combine(combine_radius);
    seg_green.combine(combine_radius);
    seg_blue.combine(combine_radius);
    seg_red.segmentize()?;
    seg_green.segmentize()?;
    seg_blue.segmentize()?;
    calc_plane_candidates(&red, &gradient, &mut seg_red, cube_coeffs[0], candidating);
    calc_plane_candidates(&green, &luminance, &mut seg_green, cube_coeffs[1], candidating);
    calc_plane_candidates(&blue, &recout, &mut seg_blue, cube_coeffs[2], candidating);
    candidate_writeback(
        src,
        &mut tmpout,
        &mut red,
        &mut green,
        &mut blue,
        &seg_red,
        &seg_green,
        &seg_blue,
        rows,
        width,
        src_stride,
        cfa,
        &correction,
        &clips,
        usize::try_from(pwidth).unwrap_or(0),
    );
    if recovery != 0 && has_allclipped && strength > 0.0 {
        rebuild(
            &mut tmpout,
            src,
            &red,
            &green,
            &blue,
            &mut distance,
            &mut gradient,
            &mut luminance,
            &mut recout,
            &mut tmp,
            &mut seg_all,
            recovery,
            recovery_close,
            strength,
            noise_level,
            &icoeffs,
            &clips,
            rows,
            width,
            src_stride,
            cfa,
            pwidth,
            pheight,
        )?;
    }
    write_output(dst, dst_stride, &tmpout, rows, width, out_rows, out_width, win_x, win_y);
    Ok(())
}
