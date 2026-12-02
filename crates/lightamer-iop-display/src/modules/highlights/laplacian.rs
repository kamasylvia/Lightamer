// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/laplacian.c,
// decompose_2D_Bspline and its passes from src/common/bspline.h,
// dwt_interleave_rows from src/common/dwt.h, interpolate_bilinear from
// src/common/fast_guided_filter.h, the poisson noise leg from
// src/develop/noise_generator.h, and dt_box_mean from
// src/common/box_filters.cc @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers).
// Modified for Lightamer: 2026-11-29 transcribed to Rust (guided-laplacian
// wavelet leg with its bspline/dwt/bilinear/noise/box-mean dependencies).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (loop-constant
// hoist needs no code change: pure-function values, identical; the gates
// prove it).
// Modified for Lightamer: 2026-12-02 re-pinned to 0217b5f1d5 (`_remosaic_and_replace`
// blends through `mixf` with endpoint early exits; upstream box-mean/blur
// pragmas are gone, so the oracle compiles them with its strict flags).
//! Guided-laplacian highlight reconstruction: the Bayer wavelet leg.
//!
//! Anchors (`src/iop/hlreconstruct/laplacian.c` @ `0217b5f1d5`):
//! `process_laplacian_bayer` `:591-690`, `_interpolate_and_mask` `:43-177`,
//! `_remosaic_and_replace` `:179-199`, `guide_laplacians` `:201-381`,
//! `heat_PDE_diffusion` `:384-516`, `wavelets_process` `:518-588`,
//! `scale_type` `:35-41`; `decompose_2D_Bspline` et al
//! (`src/common/bspline.h:69-139,178-220`), `dwt_interleave_rows`
//! (`src/common/dwt.h:87-98`), `interpolate_bilinear`
//! (`src/common/fast_guided_filter.h:92-150`), the poisson leg
//! (`src/develop/noise_generator.h:192-267`), `dt_box_mean`
//! (`src/common/box_filters.cc:598-627` with its templates).
//!
//! Scheduling mirrors the oracle build (no OpenMP there): every row loop
//! runs row-parallel (rayon, disjoint rows). One lane loop is order
//! sensitive — the guided fit updates `high_frequency` in place while later
//! lanes still read the guide lane — so it stays a sequential in-place lane
//! loop, like the serial upstream build (an `omp simd` build would read all
//! lanes from the un-updated pixel instead; the oracle pins the serial
//! meaning, so this does too).
//!
//! Sub-4px tiles refuse typed: the `/4` downsample collapses to an empty
//! plane there, where upstream reads out of bounds. Such tiles never occur
//! in this pipe (the planner and the streamer cut far bigger blocks).

use std::cell::RefCell;

use rayon::prelude::*;

use super::ShiftedCfa;
use lightamer_iop_traits::{PipeError, PipeState};

/// Downsample factor of the wavelet plane (`highlights.c:46`).
pub(super) const DS_FACTOR: usize = 4;
/// Same factor as floats, for the scale and tiling formulas.
const DS_FACTOR_F: f32 = 4.0;
/// Input buffers are always full-resolution here, like the oracle chain
/// (`piece->iscale = 1.0`): nothing downscales before this module.
const ISCALE: f32 = 1.0;
/// Wavelet scale cap (`highlights.c:47`).
const MAX_NUM_SCALES: i32 = 12;
/// B-spline Gaussian sigma (`bspline.h:35`, all digits).
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
// Verbatim upstream decimals: separators would obscure the text they must
// match digit for digit; the extra digits round to the same `f32` the C
// literal denotes.
const B_SPLINE_SIGMA: f32 = 1.0553651328015339;
/// Wavelet-to-laplacian normalization (`bspline.h:39`, all digits).
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
// Verbatim upstream decimals (see above).
const B_SPLINE_TO_LAPLACIAN: f32 = 3.182727439285017;
/// B-spline 5-tap filter (`bspline.h:73-77`): exact binary fractions, so the
/// quotients equal the compiler-folded C constants.
const BSPLINE_TAPS: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
/// 2π float (`math.h:61`, all digits).
#[allow(clippy::unreadable_literal, clippy::excessive_precision, clippy::approx_constant)]
// Verbatim upstream decimals (see above); not folded to `TAU` so the text
// matches the C header digit for digit.
const TWO_PI: f32 = 6.28318530717958647693;
/// Box-mean vector width (`box_filters.cc:37`): 16 on every platform (the
/// Apple-32 branch stays commented out upstream).
const MAX_VECT: usize = 16;
/// 2^-24 (`noise_generator.h:65`, `0x1.0p-24f`): exact scaling, so the
/// quotient equals the C constant.
const INV_2P24: f32 = 1.0 / 16_777_216.0;
/// Wavelet scale flags (`laplacian.c:27-32`).
const ANY_SCALE: u32 = 1;
/// First scale: the accumulator starts here.
const FIRST_SCALE: u32 = 2;
/// Last scale: residual, noise, and ratio split happen here.
const LAST_SCALE: u32 = 4;

/// Scale flags for scale `step` of `count` (`scale_type`, `:35-41`).
fn scale_type(step: i32, count: i32) -> u32 {
    let mut scale = ANY_SCALE;
    if step == 0 {
        scale |= FIRST_SCALE;
    }
    if step == count - 1 {
        scale |= LAST_SCALE;
    }
    scale
}

/// Working scale and wavelet count for a UI diameter at a tile scale
/// (`process_laplacian_bayer`, `:648-652`, same shape as the tiling arm):
/// the count feeds the decompose loop, the scale feeds the noise level.
pub(super) fn scale_and_count(diameter: i32, tile_scale: f32) -> (f32, i32) {
    let scale = (DS_FACTOR_F * ISCALE / tile_scale).max(1.0);
    #[expect(clippy::cast_precision_loss)]
    // UI diameters stay 0..=11, so the radius stays tiny and exact.
    let radius = (1 << diameter) as f32 / scale;
    #[expect(clippy::cast_possible_truncation)]
    // The ceiling stays in [-2, 11]; truncation matches the C `(int)` cast.
    let count = (radius.log2().ceil() as i32).clamp(1, MAX_NUM_SCALES);
    (scale, count)
}

/// Tiling overlap for a UI diameter at a tile scale
/// (`tiling_callback`, `highlights.c:450-466`): the wavelet radius scaled
/// back to full resolution, truncated like the C assignment.
pub(super) fn tiling_overlap(diameter: i32, tile_scale: f32) -> u32 {
    let (_, count) = scale_and_count(diameter, tile_scale);
    #[expect(clippy::cast_precision_loss)]
    // Radii stay well below 2^24; the quotient is exact.
    let overlap = (1 << count) as f32 * 1.5 / DS_FACTOR_F;
    #[expect(clippy::cast_possible_truncation)]
    #[expect(clippy::cast_sign_loss)]
    // Positive and tiny; truncation matches the C assignment.
    let truncated = overlap as u32;
    truncated
}

/// Largest temp buffer, in image buffers (`tiling_callback`,
/// `highlights.c:459`): the per-thread decompose row over the tile height.
pub(super) fn tiling_maxbuf(tile_height: i32, threads: usize) -> f32 {
    #[expect(clippy::cast_precision_loss)]
    // Thread counts are single digits; the quotient needs no precision.
    let lanes = threads as f32;
    #[expect(clippy::cast_precision_loss)]
    // Tile heights stay exact below 2^24.
    let height = tile_height.max(1) as f32;
    1.0 / height * lanes * 4.0 / DS_FACTOR_F
}

/// Equivalent sigma after stacking `steps` blurs (`bspline.h:41-52`),
/// iterative over the same recurrence the C recursion evaluates.
fn equivalent_sigma(sigma: f32, steps: u32) -> f32 {
    let mut radius = sigma;
    for step in 1..=steps {
        #[expect(clippy::cast_precision_loss)]
        // Steps stay below 48; the exponent is exact.
        let doubled = f32::exp2(step as f32) * sigma;
        radius = (radius * radius + doubled * doubled).sqrt();
    }
    radius
}

/// Reads one RGBA pixel; out-of-range reads zero (callers verify geometry
/// upfront, like the checked dims at the process entry).
fn read_pixel(buf: &[f32], pixel: usize) -> [f32; 4] {
    let base = pixel.saturating_mul(4);
    [
        buf.get(base).copied().unwrap_or(0.0),
        buf.get(base.saturating_add(1)).copied().unwrap_or(0.0),
        buf.get(base.saturating_add(2)).copied().unwrap_or(0.0),
        buf.get(base.saturating_add(3)).copied().unwrap_or(0.0),
    ]
}

/// Writes one RGBA pixel; out-of-range writes drop (unreachable after the
/// upfront geometry check, like the reads above).
fn write_pixel(buf: &mut [f32], pixel: usize, value: [f32; 4]) {
    let base = pixel.saturating_mul(4);
    let [r, g, b, a] = value;
    if let Some(slot) = buf.get_mut(base) {
        *slot = r;
    }
    if let Some(slot) = buf.get_mut(base.saturating_add(1)) {
        *slot = g;
    }
    if let Some(slot) = buf.get_mut(base.saturating_add(2)) {
        *slot = b;
    }
    if let Some(slot) = buf.get_mut(base.saturating_add(3)) {
        *slot = a;
    }
}

// One row of scratch per thread, resized per use: the decompose and
// box-mean passes need a thread-private row buffer, and rayon offers no
// stable thread index. Leaf use only (no nested borrows): every borrower
// is a row closure that never borrows again.
thread_local! {
    static ROW_SCRATCH: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

/// Runs `work` over a thread-private scratch row of `len` floats.
fn with_row_scratch<R>(len: usize, work: impl FnOnce(&mut [f32]) -> R) -> R {
    ROW_SCRATCH.with(|cell| {
        let mut borrow = cell.borrow_mut();
        borrow.resize(len, 0.0);
        work(&mut borrow)
    })
}

/// `SplitMix32` seeder (`noise_generator.h:31-38`).
#[allow(clippy::unreadable_literal)]
// Verbatim upstream hex words: separators would obscure the text they must
// match digit for digit.
fn splitmix32(seed: u64) -> u32 {
    let mut result = (seed ^ (seed >> 33)).wrapping_mul(0x62a9d9ed799705f5);
    result = (result ^ (result >> 28)).wrapping_mul(0xcb24d0a5c88c35b3);
    (result >> 32) as u32
}

/// One xoshiro128+ draw (`noise_generator.h:49-66`): the state updates in
/// upstream order, the top 24 bits become the mantissa.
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

/// Poissonian noise over one pixel (`poisson_noise_simd`, `:196-230`): the
/// `u1`/`u2` draws interleave per lane, then all four lanes run the
/// Box-Muller plus Anscombe legs — lane 3 included, off the zero
/// initialization (its NaN washes out downstream, like upstream).
fn poisson_noise_simd(
    mu: [f32; 4],
    sigma: [f32; 4],
    flip: [bool; 4],
    state: &mut [u32; 4],
) -> [f32; 4] {
    let mut u1 = [0.0f32; 4];
    let mut u2 = [0.0f32; 4];
    for lane in 0..3 {
        if let Some(slot) = u1.get_mut(lane) {
            *slot = xoshiro128plus(state).max(f32::MIN_POSITIVE);
        }
        if let Some(slot) = u2.get_mut(lane) {
            *slot = xoshiro128plus(state);
        }
    }
    let mut out = [0.0f32; 4];
    for lane in 0..4 {
        let gauss = (-2.0 * u1.get(lane).copied().unwrap_or(0.0).ln()).sqrt();
        let angle = TWO_PI * u2.get(lane).copied().unwrap_or(0.0);
        let flip_lane = flip.get(lane).copied().unwrap_or(false);
        let noise = if flip_lane {
            gauss * angle.cos()
        } else {
            gauss * angle.sin()
        };
        let mu_lane = mu.get(lane).copied().unwrap_or(0.0);
        let sigma_lane = sigma.get(lane).copied().unwrap_or(0.0);
        let r = noise * sigma_lane + 2.0 * (mu_lane + 3.0 / 8.0).max(0.0).sqrt();
        if let Some(slot) = out.get_mut(lane) {
            *slot = (r * r - sigma_lane * sigma_lane) / 4.0 - 3.0 / 8.0;
        }
    }
    out
}

/// Box-mean scratch floats for one thread (`_alloc_scratch_space`,
/// `box_filters.cc:341-353`): one row plus the vertical circular window.
fn box_scratch_len(channels: usize, height: usize, width: usize, radius: usize) -> usize {
    let mut effective = 2usize;
    let mut span = 2usize.saturating_mul(radius).saturating_add(1);
    while span > 1 {
        effective <<= 1;
        span >>= 1;
    }
    effective = effective.min(height);
    channels
        .saturating_mul(width)
        .max(height.max(MAX_VECT.saturating_mul(effective)))
}

/// Adds one value set to the moving sum (`_load_add`, `box_filters.cc:43-73`,
/// plain leg): the scratch keeps the values for the trailing subtraction.
/// `at` is the absolute float offset into `buf`, `keep_at` the group index
/// into `scratch` (linear for horizontal rows, circular-masked for columns).
/// The hit count stays with the caller: upstream only bumps it while the
/// window grows, never in the bulk loop.
fn blur_add<const LANES: usize>(
    buf: &[f32],
    acc: &mut [f32; LANES],
    scratch: &mut [f32],
    at: usize,
    keep_at: usize,
) {
    for lane in 0..LANES {
        let value = buf.get(at.saturating_add(lane)).copied().unwrap_or(0.0);
        if let Some(keep) = scratch.get_mut(keep_at.saturating_mul(LANES).saturating_add(lane)) {
            *keep = value;
        }
        if let Some(slot) = acc.get_mut(lane) {
            *slot += value;
        }
    }
}

/// Drops one value set from the moving sum (`_sub`, `:79-103`, plain leg).
fn blur_sub<const LANES: usize>(acc: &mut [f32; LANES], scratch: &[f32], keep_at: usize) {
    for lane in 0..LANES {
        let value = scratch
            .get(keep_at.saturating_mul(LANES).saturating_add(lane))
            .copied()
            .unwrap_or(0.0);
        if let Some(slot) = acc.get_mut(lane) {
            *slot -= value;
        }
    }
}

/// Stores the moving mean (`_store_scaled`, `:123-131`): `at` is the
/// absolute float offset into `buf`.
fn blur_store<const LANES: usize>(buf: &mut [f32], acc: &[f32; LANES], at: usize, hits: usize) {
    #[expect(clippy::cast_precision_loss)]
    // Hit counts stay in the single digits.
    let scale = hits as f32;
    for lane in 0..LANES {
        let value = acc.get(lane).copied().unwrap_or(0.0) / scale;
        if let Some(slot) = buf.get_mut(at.saturating_add(lane)) {
            *slot = value;
        }
    }
}

/// One horizontal box pass over a row (`_blur_horizontal`,
/// `box_filters.cc:179-234`, 4 lanes).
fn blur_horizontal(buf: &mut [f32], width: usize, radius: usize, scratch: &mut [f32]) {
    let mut acc = [0.0f32; 4];
    let mut hits = 0usize;
    for x in 0..radius.min(width) {
        blur_add(buf, &mut acc, scratch, x.saturating_mul(4), x);
        hits += 1;
    }
    let mut x = 0usize;
    while x <= radius && x.saturating_add(radius) < width {
        let fresh = x.saturating_add(radius);
        blur_add(buf, &mut acc, scratch, fresh.saturating_mul(4), fresh);
        hits += 1;
        blur_store(buf, &acc, x.saturating_mul(4), hits);
        x += 1;
    }
    while x <= radius && x < width {
        blur_store(buf, &acc, x.saturating_mul(4), hits);
        x += 1;
    }
    while x.saturating_add(radius) < width {
        blur_sub(&mut acc, scratch, x.saturating_sub(radius).saturating_sub(1));
        let fresh = x.saturating_add(radius);
        blur_add(buf, &mut acc, scratch, fresh.saturating_mul(4), fresh);
        blur_store(buf, &acc, x.saturating_mul(4), hits);
        x += 1;
    }
    while x < width {
        blur_sub(&mut acc, scratch, x.saturating_sub(radius).saturating_sub(1));
        hits = hits.saturating_sub(1);
        blur_store(buf, &acc, x.saturating_mul(4), hits);
        x += 1;
    }
}
/// One vertical box pass over a column group (`_blur_vertical`,
/// `box_filters.cc:237-300`): the scratch is a power-of-two circular window
/// (the mask keeps the index arithmetic division-free, like upstream).
/// `buf` starts at the group's first column, `stride` is the full row width
/// in floats.
fn blur_vertical<const LANES: usize>(
    buf: &mut [f32],
    height: usize,
    stride: usize,
    radius: usize,
    scratch: &mut [f32],
) {
    let mut mask = 1usize;
    let mut span = 2usize.saturating_mul(radius).saturating_add(1);
    while span > 1 {
        mask = (mask << 1) | 1;
        span >>= 1;
    }
    let mut acc = [0.0f32; LANES];
    let mut hits = 0usize;
    for row in 0..radius.min(height) {
        blur_add(buf, &mut acc, scratch, row.saturating_mul(stride), row & mask);
        hits += 1;
    }
    let mut row = 0usize;
    while row <= radius && row.saturating_add(radius) < height {
        let fresh = row.saturating_add(radius);
        blur_add(buf, &mut acc, scratch, fresh.saturating_mul(stride), fresh & mask);
        hits += 1;
        blur_store(buf, &acc, row.saturating_mul(stride), hits);
        row += 1;
    }
    while row <= radius && row < height {
        blur_store(buf, &acc, row.saturating_mul(stride), hits);
        row += 1;
    }
    while row.saturating_add(radius) < height {
        blur_sub(&mut acc, scratch, row.saturating_sub(radius).saturating_sub(1) & mask);
        let fresh = row.saturating_add(radius);
        blur_add(buf, &mut acc, scratch, fresh.saturating_mul(stride), fresh & mask);
        blur_store(buf, &acc, row.saturating_mul(stride), hits);
        row += 1;
    }
    while row < height {
        blur_sub(&mut acc, scratch, row.saturating_sub(radius).saturating_sub(1) & mask);
        hits = hits.saturating_sub(1);
        blur_store(buf, &acc, row.saturating_mul(stride), hits);
        row += 1;
    }
}

/// One vertical column group (`_blur_vertical_1ch` body,
/// `box_filters.cc:302-329`, plain leg): the caller picks the lane count
/// (16-wide groups, the ragged tail in 4s then singly).
#[allow(clippy::too_many_arguments)]
// One column group plus its plane geometry; splitting would scatter the
// dispatch upstream keeps in one loop.
fn blur_column_group(
    plane: &mut [f32],
    start: usize,
    lanes: usize,
    height: usize,
    stride: usize,
    radius: usize,
    scratch_len: usize,
) {
    with_row_scratch(scratch_len, |scratch| {
        let Some(group) = plane.get_mut(start..) else {
            return;
        };
        match lanes {
            MAX_VECT => blur_vertical::<MAX_VECT>(group, height, stride, radius, scratch),
            4 => blur_vertical::<4>(group, height, stride, radius, scratch),
            _ => blur_vertical::<1>(group, height, stride, radius, scratch),
        }
    });
}

/// In-place 4-lane box mean (`_box_mean<4>`, `box_filters.cc:355-382`):
/// one horizontal pass per row, then the vertical column groups, per
/// iteration. Rows and column groups are disjoint, so both run parallel.
fn box_mean_4(buf: &mut [f32], height: usize, width: usize, radius: usize, iterations: u32) {
    let row_floats = width.saturating_mul(4);
    let scratch_len = box_scratch_len(4, height, width, radius);
    for _ in 0..iterations {
        buf.par_chunks_exact_mut(row_floats.max(1))
            .take(height)
            .for_each(|row| {
                with_row_scratch(scratch_len, |scratch| {
                    blur_horizontal(row, width, radius, scratch);
                });
            });
        let stride = row_floats;
        // Column starts step by 16 floats; the tail splits into 4s and 1s
        // (`_blur_vertical_1ch` shape).
        let mut starts = Vec::new();
        let mut col = 0usize;
        while col.saturating_add(MAX_VECT) <= stride {
            starts.push((col, MAX_VECT));
            col = col.saturating_add(MAX_VECT);
        }
        while col.saturating_add(4) <= stride {
            starts.push((col, 4));
            col = col.saturating_add(4);
        }
        while col < stride {
            starts.push((col, 1));
            col = col.saturating_add(1);
        }
        // Groups touch disjoint columns but interleave across rows, which
        // safe Rust cannot split into parallel mutable borrows — so groups
        // run serially. The float math is identical either way (upstream
        // parallelizes the same disjoint columns).
        for (start, lanes) in starts {
            blur_column_group(buf, start, lanes, height, stride, radius, scratch_len);
        }
    }
}
/// B-spline dot product over 5 taps (`sparse_scalar_product`,
/// `bspline.h:69-103`): the negative clip is the glib `MAX` ternary, kept
/// explicit so NaN takes the sum arm, like upstream.
fn sparse_scalar_product(buf: &[f32], base: usize, taps_at: [usize; 5], clip: bool) -> [f32; 4] {
    let mut result = [0.0f32; 4];
    for lane in 0..4 {
        let mut sum = 0.0f32;
        for (tap, at) in BSPLINE_TAPS.iter().zip(taps_at.iter()) {
            let sample = buf.get(base.saturating_add(*at).saturating_add(lane)).copied().unwrap_or(0.0);
            sum += tap * sample;
        }
        let value = if clip && 0.0 > sum { 0.0 } else { sum };
        if let Some(slot) = result.get_mut(lane) {
            *slot = value;
        }
    }
    result
}

/// Vertical B-spline pass over one row (`_bspline_vertical_pass`,
/// `:105-122`): tap offsets stay constant across the row, like upstream.
/// Saturating index math matches the C `MAX`/`MIN` clamps (all operands
/// stay non-negative).
fn bspline_vertical(buf: &[f32], temp: &mut [f32], row: usize, width: usize, height: usize, mult: usize) {
    let edge = height.saturating_sub(1);
    let double = mult.saturating_mul(2);
    let [t0, t1, t2, t3, t4] = [
        row.saturating_sub(double),
        row.saturating_sub(mult),
        row,
        row.saturating_add(mult).min(edge),
        row.saturating_add(double).min(edge),
    ];
    let offsets = [
        t0.saturating_mul(4).saturating_mul(width),
        t1.saturating_mul(4).saturating_mul(width),
        t2.saturating_mul(4).saturating_mul(width),
        t3.saturating_mul(4).saturating_mul(width),
        t4.saturating_mul(4).saturating_mul(width),
    ];
    for col in 0..width {
        let pixel = sparse_scalar_product(buf, col.saturating_mul(4), offsets, true);
        write_pixel(temp, col, pixel);
    }
}

/// Horizontal B-spline pass over one pixel (`_bspline_horizontal`,
/// `:124-139`): tap offsets recompute per pixel near the row ends.
fn bspline_horizontal(temp: &[f32], out: &mut [f32], pixel: usize, col: usize, width: usize, mult: usize) {
    let edge = width.saturating_sub(1);
    let double = mult.saturating_mul(2);
    let [t0, t1, t2, t3, t4] = [
        col.saturating_sub(double),
        col.saturating_sub(mult),
        col,
        col.saturating_add(mult).min(edge),
        col.saturating_add(double).min(edge),
    ];
    let offsets = [
        t0.saturating_mul(4),
        t1.saturating_mul(4),
        t2.saturating_mul(4),
        t3.saturating_mul(4),
        t4.saturating_mul(4),
    ];
    write_pixel(out, pixel, sparse_scalar_product(temp, 0, offsets, true));
}

/// Wavelet decompose (`decompose_2D_Bspline`, `:178-220`, direct-write arm):
/// the blur lands in `low`, the input-minus-blur in `high`, per row
/// parallel. Negatives always clip, like both upstream call sites. Rows run
/// in physical order: upstream interleaves them for cache warmth only
/// (`dwt.h`), and rows are independent, so the results match exactly.
fn decompose_2d_bspline(
    input: &[f32],
    high: &mut [f32],
    low: &mut [f32],
    width: usize,
    height: usize,
    mult: usize,
) {
    if width == 0 || height == 0 {
        return;
    }
    let row_floats = width.saturating_mul(4);
    low.par_chunks_exact_mut(row_floats)
        .zip(high.par_chunks_exact_mut(row_floats))
        .enumerate()
        .take(height)
        .for_each(|(prow, (low_row, high_row))| {
            with_row_scratch(row_floats, |temp| {
                bspline_vertical(input, temp, prow, width, height, mult);
                for col in 0..width {
                    bspline_horizontal(temp, low_row, col, col, width, mult);
                    let blurred = read_pixel(low_row, col);
                    let mut detail = [0.0f32; 4];
                    for lane in 0..4 {
                        let sample = input
                            .get(prow.saturating_mul(row_floats).saturating_add(col.saturating_mul(4)).saturating_add(lane))
                            .copied()
                            .unwrap_or(0.0);
                        if let Some(slot) = detail.get_mut(lane) {
                            *slot = sample - blurred.get(lane).copied().unwrap_or(0.0);
                        }
                    }
                    write_pixel(high_row, col, detail);
                }
            });
        });
}
/// Bilinear resample (`interpolate_bilinear`,
/// `fast_guided_filter.h:92-150`): per-pixel independent, so rows run
/// parallel. Coordinates divide in `f32`, like upstream.
#[allow(clippy::too_many_arguments)]
// Source plus destination geometry; splitting would scatter the resample
// upstream keeps in one loop.
fn interpolate_bilinear(
    input: &[f32],
    width_in: usize,
    height_in: usize,
    output: &mut [f32],
    width_out: usize,
    height_out: usize,
) {
    if width_in == 0 || height_in == 0 || width_out == 0 || height_out == 0 {
        return;
    }
    #[expect(clippy::cast_precision_loss)]
    // Tile sides stay in the thousands; the ratios need no precision.
    let win = width_in as f32;
    #[expect(clippy::cast_precision_loss)]
    let hin = height_in as f32;
    #[expect(clippy::cast_precision_loss)]
    let wout = width_out as f32;
    #[expect(clippy::cast_precision_loss)]
    let hout = height_out as f32;
    let row_floats = width_out.saturating_mul(4);
    output
        .par_chunks_exact_mut(row_floats)
        .enumerate()
        .take(height_out)
        .for_each(|(row, out_row)| {
            #[expect(clippy::cast_precision_loss)]
            let prow = row as f32;
            let y_out = prow / hout;
            let y_in = y_out * hin;
            #[expect(clippy::cast_possible_truncation)]
            #[expect(clippy::cast_sign_loss)]
            // Coordinates stay non-negative and tiny; truncation matches C.
            let mut y_prev = y_in.floor() as usize;
            let mut y_next = y_prev.saturating_add(1);
            if y_prev >= height_in {
                y_prev = height_in.saturating_sub(1);
            }
            if y_next >= height_in {
                y_next = height_in.saturating_sub(1);
            }
            #[expect(clippy::cast_precision_loss)]
            // Clamped indices stay tiny. Weights named by the side they
            // pull from (`Dy_next`/`Dx_next` weight the north/west nodes).
            let north_w = y_next as f32 - y_in;
            let south_w = 1.0 - north_w;
            for col in 0..width_out {
                #[expect(clippy::cast_precision_loss)]
                let pcol = col as f32;
                let x_out = pcol / wout;
                let x_in = x_out * win;
                #[expect(clippy::cast_possible_truncation)]
                #[expect(clippy::cast_sign_loss)]
                // Coordinates stay non-negative and tiny; truncation matches C.
                let mut x_prev = x_in.floor() as usize;
                let mut x_next = x_prev.saturating_add(1);
                if x_prev >= width_in {
                    x_prev = width_in.saturating_sub(1);
                }
                if x_next >= width_in {
                    x_next = width_in.saturating_sub(1);
                }
                #[expect(clippy::cast_precision_loss)]
                // Clamped indices stay tiny.
                let left_w = x_next as f32 - x_in;
                let right_w = 1.0 - left_w;
                let nw = read_pixel(input, y_prev.saturating_mul(width_in).saturating_add(x_prev));
                let ne = read_pixel(input, y_prev.saturating_mul(width_in).saturating_add(x_next));
                let se = read_pixel(input, y_next.saturating_mul(width_in).saturating_add(x_next));
                let sw = read_pixel(input, y_next.saturating_mul(width_in).saturating_add(x_prev));
                let mut pixel = [0.0f32; 4];
                for lane in 0..4 {
                    let north = nw.get(lane).copied().unwrap_or(0.0) * left_w
                        + ne.get(lane).copied().unwrap_or(0.0) * right_w;
                    let south = sw.get(lane).copied().unwrap_or(0.0) * left_w
                        + se.get(lane).copied().unwrap_or(0.0) * right_w;
                    if let Some(slot) = pixel.get_mut(lane) {
                        *slot = south_w * south + north_w * north;
                    }
                }
                write_pixel(out_row, col, pixel);
            }
        });
}
/// Eight neighbors of an interior sensel plus its center value.
struct Neighbors {
    north: f32,
    south: f32,
    west: f32,
    east: f32,
    north_west: f32,
    north_east: f32,
    south_west: f32,
    south_east: f32,
}

/// One interpolated channel plus whether any contributing sensel clipped.
struct ChannelSample {
    value: f32,
    clipped: bool,
}

/// Green channel of an interior sensel (`_interpolate_and_mask`, `:97-107`).
fn sample_green(
    center: f32,
    color: usize,
    clip: f32,
    near: &Neighbors,
) -> ChannelSample {
    if color == 1 {
        ChannelSample {
            value: center,
            clipped: center > clip,
        }
    } else {
        ChannelSample {
            value: (near.north + near.south + near.east + near.west) / 4.0,
            clipped: near.north > clip || near.south > clip || near.east > clip || near.west > clip,
        }
    }
}

/// Red channel of an interior sensel (`:109-135`): column, row, or square
/// interpolation by the surrounding red layout.
#[allow(clippy::too_many_arguments, clippy::manual_midpoint)]
// The sensel plus its cross/square neighbors and CFA lookups; splitting
// would scatter the branch upstream keeps in one block.
fn sample_red(
    center: f32,
    color: usize,
    clip: f32,
    near: &Neighbors,
    col_red: bool,
    row_red: bool,
) -> ChannelSample {
    if color == 0 {
        ChannelSample {
            value: center,
            clipped: center > clip,
        }
    } else if col_red {
        ChannelSample {
            value: (near.north + near.south) / 2.0,
            clipped: near.north > clip || near.south > clip,
        }
    } else if row_red {
        ChannelSample {
            value: (near.west + near.east) / 2.0,
            clipped: near.west > clip || near.east > clip,
        }
    } else {
        ChannelSample {
            value: (near.north_west + near.north_east + near.south_east + near.south_west) / 4.0,
            clipped: near.north_west > clip
                || near.north_east > clip
                || near.south_west > clip
                || near.south_east > clip,
        }
    }
}

/// Blue channel of an interior sensel (`:137-164`): same three layouts.
#[allow(clippy::too_many_arguments, clippy::manual_midpoint)]
// Same shape as the red sampler above. The halving divisions are verbatim
// upstream arithmetic, not midpoints (different rounding).
fn sample_blue(
    center: f32,
    color: usize,
    clip: f32,
    near: &Neighbors,
    col_blue: bool,
    row_blue: bool,
) -> ChannelSample {
    if color == 2 {
        ChannelSample {
            value: center,
            clipped: center > clip,
        }
    } else if col_blue {
        ChannelSample {
            value: (near.north + near.south) / 2.0,
            clipped: near.north > clip || near.south > clip,
        }
    } else if row_blue {
        ChannelSample {
            value: (near.west + near.east) / 2.0,
            clipped: near.west > clip || near.east > clip,
        }
    } else {
        ChannelSample {
            value: (near.north_west + near.north_east + near.south_east + near.south_west) / 4.0,
            clipped: near.north_west > clip
                || near.north_east > clip
                || near.south_west > clip
                || near.south_east > clip,
        }
    }
}

/// Bilinear full-color image plus clipping mask (`_interpolate_and_mask`,
/// `:43-177`): edges copy the center (all three clip flags share the
/// center comparison, like the chained C assignment), interior sensels
/// interpolate per channel, then every lane divides by white balance and
/// clamps at zero.
#[allow(clippy::too_many_arguments)]
// Source, destinations, geometry, CFA, clip lines, white balance: the
// whole interpolate step, like the single upstream function.
fn interpolate_and_mask(
    input: &[f32],
    interpolated: &mut [f32],
    mask: &mut [f32],
    clips: [f32; 4],
    white: [f32; 4],
    width: usize,
    height: usize,
    stride: usize,
    cfa: ShiftedCfa,
) {
    let row_floats = width.saturating_mul(4);
    interpolated
        .par_chunks_exact_mut(row_floats.max(1))
        .zip(mask.par_chunks_exact_mut(row_floats.max(1)))
        .enumerate()
        .take(height)
        .for_each(|(row, (out_row, mask_row))| {
            let edge_row = row == 0 || row.saturating_add(1) == height;
            for col in 0..width {
                let color = cfa.color_at(row, col);
                let center = input
                    .get(row.saturating_mul(stride).saturating_add(col))
                    .copied()
                    .unwrap_or(0.0);
                let (rgb, clipped) = if edge_row || col == 0 || col.saturating_add(1) == width {
                    let over = center > clips.get(color).copied().unwrap_or(f32::INFINITY);
                    ([center, center, center], [over, over, over])
                } else {
                    let at = |r: usize, c: usize| {
                        input.get(r.saturating_mul(stride).saturating_add(c)).copied().unwrap_or(0.0)
                    };
                    let near = Neighbors {
                        north: at(row.saturating_sub(1), col),
                        south: at(row.saturating_add(1), col),
                        west: at(row, col.saturating_sub(1)),
                        east: at(row, col.saturating_add(1)),
                        north_west: at(row.saturating_sub(1), col.saturating_sub(1)),
                        north_east: at(row.saturating_sub(1), col.saturating_add(1)),
                        south_west: at(row.saturating_add(1), col.saturating_sub(1)),
                        south_east: at(row.saturating_add(1), col.saturating_add(1)),
                    };
                    let green = sample_green(center, color, clips.get(1).copied().unwrap_or(f32::INFINITY), &near);
                    let col_red = cfa.color_at(row.saturating_sub(1), col) == 0
                        && cfa.color_at(row.saturating_add(1), col) == 0;
                    let row_red = cfa.color_at(row, col.saturating_sub(1)) == 0
                        && cfa.color_at(row, col.saturating_add(1)) == 0;
                    let red = sample_red(center, color, clips.first().copied().unwrap_or(f32::INFINITY), &near, col_red, row_red);
                    let col_blue = cfa.color_at(row.saturating_sub(1), col) == 2
                        && cfa.color_at(row.saturating_add(1), col) == 2;
                    let row_blue = cfa.color_at(row, col.saturating_sub(1)) == 2
                        && cfa.color_at(row, col.saturating_add(1)) == 2;
                    let blue = sample_blue(center, color, clips.get(2).copied().unwrap_or(f32::INFINITY), &near, col_blue, row_blue);
                    (
                        [red.value, green.value, blue.value],
                        [red.clipped, green.clipped, blue.clipped],
                    )
                };
                let chan_r = rgb.first().copied().unwrap_or(0.0);
                let chan_g = rgb.get(1).copied().unwrap_or(0.0);
                let chan_b = rgb.get(2).copied().unwrap_or(0.0);
                let norm = (chan_r * chan_r + chan_g * chan_g + chan_b * chan_b).sqrt();
                let full = [chan_r, chan_g, chan_b, norm];
                let any = clipped.first().copied().unwrap_or(false)
                    || clipped.get(1).copied().unwrap_or(false)
                    || clipped.get(2).copied().unwrap_or(false);
                let flags = [
                    f32::from(clipped.first().copied().unwrap_or(false)),
                    f32::from(clipped.get(1).copied().unwrap_or(false)),
                    f32::from(clipped.get(2).copied().unwrap_or(false)),
                    f32::from(any),
                ];
                let mut pixel = [0.0f32; 4];
                let mut mask_px = [0.0f32; 4];
                for lane in 0..4 {
                    if let Some(slot) = pixel.get_mut(lane) {
                        *slot = (full.get(lane).copied().unwrap_or(0.0) / white.get(lane).copied().unwrap_or(1.0)).max(0.0);
                    }
                    if let Some(slot) = mask_px.get_mut(lane) {
                        *slot = flags.get(lane).copied().unwrap_or(0.0);
                    }
                }
                write_pixel(out_row, col, pixel);
                write_pixel(mask_row, col, mask_px);
            }
        });
}

/// Mix, verbatim `mixf` (`math.h:143-150`): the endpoint early exits make
/// `a == 0`/`a == 1` bit-exact, everything else is one fused multiply-add.
#[expect(clippy::float_cmp)] // Exact endpoint tests are the upstream semantics.
fn mixf(x: f32, y: f32, a: f32) -> f32 {
    if a == 0.0 {
        return x;
    }
    if a == 1.0 {
        return y;
    }
    a.mul_add(y - x, x)
}

/// Remosaics the reconstruction (`_remosaic_and_replace`, `:179-199`): the
/// blurred mask opacity blends reconstructed sensels over the input.
#[allow(clippy::too_many_arguments)]
// Input, reconstruction, mask, output, geometry: the whole remosaic step.
fn remosaic_and_replace(
    input: &[f32],
    interpolated: &[f32],
    mask: &[f32],
    output: &mut [f32],
    white: [f32; 4],
    width: usize,
    height: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
) {
    output
        .par_chunks_exact_mut(dst_stride.max(1))
        .take(height)
        .enumerate()
        .for_each(|(row, out_row)| {
            for col in 0..width {
                let color = cfa.color_at(row, col);
                let pixel = row.saturating_mul(width).saturating_add(col);
                let mask_px = read_pixel(mask, pixel);
                let interp_px = read_pixel(interpolated, pixel);
                // The `CLIP` macro (`math.h:76`), explicit: NaN reads 0.
                let opacity = if mask_px.get(3).copied().unwrap_or(0.0) >= 0.0 {
                    if mask_px.get(3).copied().unwrap_or(0.0) <= 1.0 {
                        mask_px.get(3).copied().unwrap_or(0.0)
                    } else {
                        1.0
                    }
                } else {
                    0.0
                };
                let entry = input.get(row.saturating_mul(src_stride).saturating_add(col)).copied().unwrap_or(0.0);
                let rebuilt = (interp_px.get(color).copied().unwrap_or(0.0) * white.get(color).copied().unwrap_or(1.0)).max(0.0);
                if let Some(slot) = out_row.get_mut(col) {
                    *slot = mixf(entry, rebuilt, opacity);
                }
            }
        });
}
/// Gathers the 9 high-frequency neighbors at stride `mult`, clamped to the
/// plane (`guide_laplacians`, `:244-265`, same shape in the heat solver).
fn gather_neighbors(high: &[f32], row: usize, col: usize, width: usize, height: usize, mult: usize) -> [[f32; 4]; 9] {
    let edge_h = height.saturating_sub(1);
    let edge_w = width.saturating_sub(1);
    let rows = [
        row.saturating_sub(mult),
        row,
        row.saturating_add(mult).min(edge_h),
    ];
    let cols = [
        col.saturating_sub(mult),
        col,
        col.saturating_add(mult).min(edge_w),
    ];
    let [r0, r1, r2] = rows;
    let [c0, c1, c2] = cols;
    [
        read_pixel(high, r0.saturating_mul(width).saturating_add(c0)),
        read_pixel(high, r0.saturating_mul(width).saturating_add(c1)),
        read_pixel(high, r0.saturating_mul(width).saturating_add(c2)),
        read_pixel(high, r1.saturating_mul(width).saturating_add(c0)),
        read_pixel(high, r1.saturating_mul(width).saturating_add(c1)),
        read_pixel(high, r1.saturating_mul(width).saturating_add(c2)),
        read_pixel(high, r2.saturating_mul(width).saturating_add(c0)),
        read_pixel(high, r2.saturating_mul(width).saturating_add(c1)),
        read_pixel(high, r2.saturating_mul(width).saturating_add(c2)),
    ]
}

/// Guided chroma fit over the 9 neighbors (`guide_laplacians`, `:267-319`):
/// per-lane mean, variance, guide-lane pick (first strict maximum over RGB,
/// alpha losing ties at zero), covariance, then the in-place lane update.
/// Lanes update sequentially — later lanes read the already-updated guide
/// lane — like the serial upstream build (see the module docs).
fn fit_guided_chroma(high: &mut [f32; 4], near: &[[f32; 4]; 9], alpha_ch: [f32; 4], scale_mult: f32) {
    let mut means = [0.0f32; 4];
    for sample in near {
        for (slot, value) in means.iter_mut().zip(sample.iter()) {
            *slot += value / 9.0;
        }
    }
    let mut variance = [0.0f32; 4];
    for sample in near {
        for (slot, (value, mean)) in variance.iter_mut().zip(sample.iter().zip(means.iter())) {
            let delta = value - mean;
            *slot += delta * delta / 9.0;
        }
    }
    let mut guide_lane = 3usize;
    let mut guide_value = 0.0f32;
    for lane in 0..3 {
        let value = variance.get(lane).copied().unwrap_or(0.0);
        if value > guide_value {
            guide_value = value;
            guide_lane = lane;
        }
    }
    let mut covariance = [0.0f32; 4];
    for sample in near {
        let guide_delta = sample.get(guide_lane).copied().unwrap_or(0.0)
            - means.get(guide_lane).copied().unwrap_or(0.0);
        for (slot, (value, mean)) in covariance.iter_mut().zip(sample.iter().zip(means.iter())) {
            let delta = value - mean;
            *slot += delta * guide_delta / 9.0;
        }
    }
    let guide_var = variance.get(guide_lane).copied().unwrap_or(0.0);
    let guide_mean = means.get(guide_lane).copied().unwrap_or(0.0);
    for lane in 0..4 {
        let slope = (covariance.get(lane).copied().unwrap_or(0.0) / guide_var).max(0.0);
        let intercept = means.get(lane).copied().unwrap_or(0.0) - slope * guide_mean;
        let fitted = slope * high.get(guide_lane).copied().unwrap_or(0.0) + intercept;
        let weight = alpha_ch.get(lane).copied().unwrap_or(0.0) * scale_mult;
        if let Some(slot) = high.get_mut(lane) {
            *slot = weight * fitted + (1.0 - weight) * *slot;
        }
    }
}

/// Last-scale noise (`guide_laplacians`, `:343-371`): per-pixel deterministic
/// seeds, four warmup draws, poisson noise, then the brighten-only blend.
/// Upstream always passes the poissonian distribution, so the dispatcher's
/// other arms are dead here.
#[allow(clippy::too_many_arguments)]
// The pixel plus its coordinates, mask, and noise level: one upstream block.
fn apply_last_scale_noise(
    out: &mut [f32; 4],
    row: usize,
    col: usize,
    alpha: f32,
    alpha_comp: f32,
    noise_level: f32,
) {
    // Upstream multiplies 32-bit `(j+1)*(i+3)` and widens to 64 bits. The
    // product stays positive and far below 2^31 on every reachable tile
    // (even a 61 MP frame peaks near 2^26), so the direct 64-bit product
    // equals the C value exactly.
    let col1 = u64::try_from(col).unwrap_or(u64::MAX).saturating_add(1);
    let row3 = u64::try_from(row).unwrap_or(u64::MAX).saturating_add(3);
    let mut state = [
        splitmix32(col1),
        splitmix32(col1.saturating_mul(row3)),
        splitmix32(1337),
        splitmix32(666),
    ];
    for _ in 0..4 {
        xoshiro128plus(&mut state);
    }
    let mut sigma = [0.0f32; 4];
    for lane in 0..4 {
        if let Some(slot) = sigma.get_mut(lane) {
            *slot = out.get(lane).copied().unwrap_or(0.0) * noise_level;
        }
    }
    let flip = [true, false, true, false];
    let noise = poisson_noise_simd(*out, sigma, flip, &mut state);
    for lane in 0..4 {
        let fresh = out.get(lane).copied().unwrap_or(0.0)
            + (noise.get(lane).copied().unwrap_or(0.0) - out.get(lane).copied().unwrap_or(0.0)).abs();
        if let Some(slot) = out.get_mut(lane) {
            *slot = (alpha * fresh + alpha_comp * *slot).max(0.0);
        }
    }
}
/// Guided-laplacian reconstruction pass (`guide_laplacians`, `:201-381`):
/// per-pixel guided fit where the mask is open, scale accumulation, then
/// the last-scale residual, noise, and ratio split. Rows run parallel in
/// physical order (see [`decompose_2d_bspline`]).
#[allow(clippy::too_many_arguments)]
// High/low/mask/output planes plus pass tuning: one upstream function.
fn guide_laplacians(
    high: &[f32],
    low: &[f32],
    mask: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    mult: usize,
    noise_level: f32,
    salt: bool,
    scale: u32,
    radius_sq: f32,
) {
    let row_floats = width.saturating_mul(4);
    output
        .par_chunks_exact_mut(row_floats.max(1))
        .enumerate()
        .take(height)
        .for_each(|(row, out_row)| {
            for col in 0..width {
                let pixel = row.saturating_mul(width).saturating_add(col);
                let mask_px = read_pixel(mask, pixel);
                let alpha = mask_px.get(3).copied().unwrap_or(0.0);
                let mut freq = read_pixel(high, pixel);
                if alpha > 0.0 {
                    let near = gather_neighbors(high, row, col, width, height, mult);
                    let alpha_ch = [
                        mask_px.first().copied().unwrap_or(0.0),
                        mask_px.get(1).copied().unwrap_or(0.0),
                        mask_px.get(2).copied().unwrap_or(0.0),
                        alpha,
                    ];
                    fit_guided_chroma(&mut freq, &near, alpha_ch, 1.0 / radius_sq);
                }
                let mut acc = if scale & FIRST_SCALE != 0 {
                    freq
                } else {
                    let mut acc = read_pixel(out_row, col);
                    for lane in 0..4 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot += freq.get(lane).copied().unwrap_or(0.0);
                        }
                    }
                    acc
                };
                if scale & LAST_SCALE != 0 {
                    let low_px = read_pixel(low, pixel);
                    for lane in 0..4 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot = (*slot + low_px.get(lane).copied().unwrap_or(0.0)).max(0.0);
                        }
                    }
                    if salt && alpha > 0.0 {
                        apply_last_scale_noise(&mut acc, row, col, alpha, 1.0 - alpha, noise_level);
                    }
                    let chan_r = acc.first().copied().unwrap_or(0.0);
                    let chan_g = acc.get(1).copied().unwrap_or(0.0);
                    let chan_b = acc.get(2).copied().unwrap_or(0.0);
                    let norm = (chan_r * chan_r + chan_g * chan_g + chan_b * chan_b).sqrt().max(1e-6);
                    for lane in 0..4 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot /= norm;
                        }
                    }
                    if let Some(slot) = acc.get_mut(3) {
                        *slot = norm;
                    }
                }
                write_pixel(out_row, col, acc);
            }
        });
}

/// Heat-diffusion reconstruction pass (`heat_PDE_diffusion`, `:384-516`):
/// anisotropic laplacian diffusion where the mask is open (the norm lane
/// restores after), scale accumulation, then the last-scale residual,
/// renormalization, and RGB rebuild.
#[allow(clippy::too_many_arguments)]
// High/low/mask/output planes plus pass tuning: one upstream function.
fn heat_pde_diffusion(
    high: &[f32],
    low: &[f32],
    mask: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    mult: usize,
    scale: u32,
    first_order: f32,
) {
    const KERNEL: [f32; 9] = [0.25, 0.5, 0.25, 0.5, -3.0, 0.5, 0.25, 0.5, 0.25];
    let row_floats = width.saturating_mul(4);
    output
        .par_chunks_exact_mut(row_floats.max(1))
        .enumerate()
        .take(height)
        .for_each(|(row, out_row)| {
            for col in 0..width {
                let pixel = row.saturating_mul(width).saturating_add(col);
                let mask_px = read_pixel(mask, pixel);
                let mut freq = read_pixel(high, pixel);
                let norm_backup = freq.get(3).copied().unwrap_or(0.0);
                let alpha_open = mask_px.get(3).copied().unwrap_or(0.0) > 0.0;
                if alpha_open {
                    let near = gather_neighbors(high, row, col, width, height, mult);
                    let mut laplacian = [0.0f32; 4];
                    for (sample, tap) in near.iter().zip(KERNEL.iter()) {
                        for lane in 0..4 {
                            if let Some(slot) = laplacian.get_mut(lane) {
                                *slot += sample.get(lane).copied().unwrap_or(0.0) * tap;
                            }
                        }
                    }
                    // Folded once, like the upstream multiplier array: lanes
                    // scale by the reciprocal, never divide by the constant.
                    let inv_laplacian = 1.0 / B_SPLINE_TO_LAPLACIAN;
                    for lane in 0..3 {
                        let diffused = laplacian.get(lane).copied().unwrap_or(0.0)
                            - first_order * freq.get(lane).copied().unwrap_or(0.0);
                        if let Some(slot) = freq.get_mut(lane) {
                            *slot += mask_px.get(lane).copied().unwrap_or(0.0) * inv_laplacian * diffused;
                        }
                    }
                    if let Some(slot) = freq.get_mut(3) {
                        *slot = norm_backup;
                    }
                }
                let mut acc = if scale & FIRST_SCALE != 0 {
                    freq
                } else {
                    let mut acc = read_pixel(out_row, col);
                    for lane in 0..4 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot += freq.get(lane).copied().unwrap_or(0.0);
                        }
                    }
                    acc
                };
                if scale & LAST_SCALE != 0 {
                    let low_px = read_pixel(low, pixel);
                    for lane in 0..4 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot = (*slot + low_px.get(lane).copied().unwrap_or(0.0)).max(0.0);
                        }
                    }
                    if alpha_open {
                        let chan_r = acc.first().copied().unwrap_or(0.0);
                        let chan_g = acc.get(1).copied().unwrap_or(0.0);
                        let chan_b = acc.get(2).copied().unwrap_or(0.0);
                        let norm = (chan_r * chan_r + chan_g * chan_g + chan_b * chan_b).sqrt();
                        for lane in 0..4 {
                            let divisor = if lane != 3 && norm > 1e-4 { norm } else { 1.0 };
                            if let Some(slot) = acc.get_mut(lane) {
                                *slot /= divisor;
                            }
                        }
                    }
                    let restored = acc.get(3).copied().unwrap_or(0.0);
                    for lane in 0..3 {
                        if let Some(slot) = acc.get_mut(lane) {
                            *slot *= restored;
                        }
                    }
                }
                write_pixel(out_row, col, acc);
            }
        });
}
/// Wavelet reconstruction driver (`wavelets_process`, `:518-588`): per
/// scale, decompose into the ping-pong low buffers plus `high`, then run
/// the guided (`rgb` true) or heat pass. The upstream `gint` success is a
/// constant true with no reader, so this returns nothing.
#[allow(clippy::too_many_arguments)]
// Source, accumulator, mask, scale buffers, tuning: one upstream driver.
fn wavelets_process(
    input: &[f32],
    output: &mut [f32],
    mask: &[f32],
    width: usize,
    height: usize,
    count: i32,
    high: &mut [f32],
    low_odd: &mut [f32],
    low_even: &mut [f32],
    rgb: bool,
    noise_level: f32,
    salt: bool,
    first_order: f32,
) {
    for step in 0..count {
        let mult = 1usize.checked_shl(u32::try_from(step).unwrap_or(0)).unwrap_or(1).max(1);
        if step == 0 {
            decompose_2d_bspline(input, high, low_odd, width, height, mult);
        } else if step % 2 != 0 {
            decompose_2d_bspline(low_odd, high, low_even, width, height, mult);
        } else {
            decompose_2d_bspline(low_even, high, low_odd, width, height, mult);
        }
        let kind = scale_type(step, count);
        let stepped = u32::try_from(step).unwrap_or(0);
        let ds = u32::try_from(DS_FACTOR).unwrap_or(4);
        let radius = equivalent_sigma(B_SPLINE_SIGMA, stepped.saturating_mul(ds));
        let radius_sq = radius * radius;
        let low = if step == 0 {
            &*low_odd
        } else if step % 2 != 0 {
            &*low_even
        } else {
            &*low_odd
        };
        if rgb {
            guide_laplacians(high, low, mask, output, width, height, mult, noise_level, salt, kind, radius_sq);
        } else {
            heat_pde_diffusion(high, low, mask, output, width, height, mult, kind, first_order);
        }
    }
}
/// Live tuning for one laplacian run: the four settings this leg reads
/// (`process_laplacian_bayer` reads `scales`, `noise_level`, `iterations`,
/// and `solid_color` as the heat first-order factor; `clip` arrives folded
/// into `clips` by the caller, like upstream's `process`).
#[derive(Debug, Clone, Copy)]
pub(super) struct LaplacianTune {
    /// Wavelet diameter tag, 0..=11.
    pub scales: i32,
    /// Diffusion iterations, 1..=256.
    pub iterations: i32,
    /// Blend noise level (UI value; the run divides by the working scale).
    pub noise_level: f32,
    /// Heat first-order factor (the `solid_color` setting).
    pub solid_color: f32,
}

/// Allocates one zeroed float plane or refuses typed when the reservation
/// fails (upstream falls back to a silent copy on OOM; this pipe refuses
/// loudly instead, like the opposed mask).
fn alloc_plane(floats: usize, what: &str) -> Result<Vec<f32>, PipeError> {
    let mut plane = Vec::new();
    plane.try_reserve_exact(floats).map_err(|_| {
        PipeError::Backend(format!("highlights laplacian {what} over budget"))
    })?;
    plane.resize(floats, 0.0);
    Ok(plane)
}

/// Guided-laplacian reconstruction over one tile
/// (`process_laplacian_bayer`, `:586-685`): white balance from the
/// published temperature (unit when unpublished or its red lane reads
/// zero, like the upstream `coeffs[0] != 0` gate), working scale from the
/// tile scale, then interpolate, mask blur, downsample, iterate, upsample,
/// remosaic.
///
/// # Errors
///
/// [`PipeError::RoiMismatch`] when the downsampled plane collapses (tiles
/// under 4px, where upstream reads out of bounds);
/// [`PipeError::Backend`] when a working plane cannot be allocated.
#[allow(clippy::too_many_arguments)]
// Source, destination, geometry, CFA, clip lines, tuning, chain state: the
// whole laplacian step, like the single upstream function.
pub(super) fn run(
    clips: [f32; 4],
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
    tune: LaplacianTune,
    tile_scale: f32,
    state: &PipeState,
) -> Result<(), PipeError> {
    if rows == 0 || width == 0 {
        return Ok(()); // empty loops upstream
    }
    let temp = state.temperature;
    // Upstream gate verbatim (`:597-603`, `coeffs[0] != 0.f` only, no
    // `enabled` check): unpublished chains carry unit multipliers, so both
    // arms agree there; temperature always publishes the pair together.
    let published = temp.coeffs.first().copied().unwrap_or(0.0) != 0.0;
    let white = if published {
        [
            temp.coeffs.first().copied().unwrap_or(1.0),
            temp.coeffs.get(1).copied().unwrap_or(1.0),
            temp.coeffs.get(2).copied().unwrap_or(1.0),
            1.0,
        ]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    let ds_width = width / DS_FACTOR;
    let ds_height = rows / DS_FACTOR;
    if ds_width == 0 || ds_height == 0 {
        return Err(PipeError::RoiMismatch(format!(
            "highlights laplacian needs tiles of at least 4px, got {width}x{rows}"
        )));
    }
    let (scale, count) = scale_and_count(tune.scales, tile_scale);
    let noise_level = tune.noise_level / scale;
    let full_floats = width
        .checked_mul(rows)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| PipeError::Backend("highlights laplacian plane size overflows".to_owned()))?;
    let ds_floats = ds_width
        .checked_mul(ds_height)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| PipeError::Backend("highlights laplacian plane size overflows".to_owned()))?;
    let mut interpolated = alloc_plane(full_floats, "interpolated")?;
    let mut mask = alloc_plane(full_floats, "clipping mask")?;
    let mut low_odd = alloc_plane(ds_floats, "wavelet low")?;
    let mut low_even = alloc_plane(ds_floats, "wavelet low")?;
    let mut temp_plane = alloc_plane(ds_floats, "wavelet accumulator")?;
    let mut high = alloc_plane(ds_floats, "wavelet high")?;
    let mut ds_interpolated = alloc_plane(ds_floats, "downsampled image")?;
    let mut ds_mask = alloc_plane(ds_floats, "downsampled mask")?;
    interpolate_and_mask(src, &mut interpolated, &mut mask, clips, white, width, rows, src_stride, cfa);
    box_mean_4(&mut mask, rows, width, 2, 1);
    interpolate_bilinear(&mask, width, rows, &mut ds_mask, ds_width, ds_height);
    interpolate_bilinear(&interpolated, width, rows, &mut ds_interpolated, ds_width, ds_height);
    for iter in 0..tune.iterations {
        let salt = iter == tune.iterations.saturating_sub(1);
        wavelets_process(
            &ds_interpolated,
            &mut temp_plane,
            &ds_mask,
            ds_width,
            ds_height,
            count,
            &mut high,
            &mut low_odd,
            &mut low_even,
            true,
            noise_level,
            salt,
            tune.solid_color,
        );
        wavelets_process(
            &temp_plane,
            &mut ds_interpolated,
            &ds_mask,
            ds_width,
            ds_height,
            count,
            &mut high,
            &mut low_odd,
            &mut low_even,
            false,
            noise_level,
            salt,
            tune.solid_color,
        );
    }
    interpolate_bilinear(&ds_interpolated, ds_width, ds_height, &mut interpolated, width, rows);
    remosaic_and_replace(src, &interpolated, &mask, dst, white, width, rows, src_stride, dst_stride, cfa);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::mixf;

    #[test]
    fn mixf_endpoints_are_exact() {
        assert_eq!(mixf(1.5, 2.5, 0.0), 1.5);
        assert_eq!(mixf(1.5, 2.5, 1.0), 2.5);
    }
}
