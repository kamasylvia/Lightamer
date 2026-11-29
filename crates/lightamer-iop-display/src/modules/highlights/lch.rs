// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/lch.c @ 679d594f5d
// (Copyright (C) 2010-2026 darktable developers).
// Modified for Lightamer: 2026-11-28 transcribed to Rust (both LCH legs).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (verbatim
// bytes, pin label only: the file is identical at both pins).
//! LCH highlight reconstruction: both upstream legs, verbatim arithmetic.
//!
//! Anchors (`src/iop/hlreconstruct/lch.c` @ `679d594f5d`):
//! `process_lch_bayer` `:31-130`, `process_lch_xtrans` `:132-261`.
//!
//! Precision notes (ARM64, where C `long double` is 64-bit, like `f64`):
//! the `SQRT3`/`SQRT12` products promote to 64-bit and round once on store,
//! so the transcription computes those terms in `f64` and narrows once with
//! `as f32`. The decimal literals below carry all upstream digits, and Rust
//! parses them correctly rounded, so they equal the C constants bitwise.
//! `MIN`/`MAX` are glib ternaries, not `fmin`/`fmax`: NaN propagates through
//! the taken arm, so every extremum here is an explicit comparison.

use rayon::prelude::*;

use super::ShiftedCfa;

/// √3, all upstream digits (`lch.c:28`).
#[allow(clippy::unreadable_literal)]
// Verbatim upstream decimals: separators would obscure the text they must
// match digit for digit.
const SQRT3: f64 = 1.7320508075688772935274463415058723669;
/// 2√3, all upstream digits (`lch.c:29`).
#[allow(clippy::unreadable_literal)]
// Verbatim upstream decimals (see above).
const SQRT12: f64 = 3.4641016151377545870548926830117447339;

/// glib `MIN(a, b)` (`((a) < (b) ? (a) : (b))`): the taken arm decides NaN.
fn gmin(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// glib `MAX(a, b)` (`((a) > (b) ? (a) : (b))`): the taken arm decides NaN.
fn gmax(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Shared LCH core: per-channel means in, reconstructed sensel out. Upstream
/// inlines this per leg with different samplers (`:85-121`, `:205-252`); the
/// arithmetic is identical, so it sits here once. `sampled` feeds the
/// clipped triple (`Ro`/`Go`/`Bo`), `peaks` the unclipped one (`L`/`C`/`H`),
/// `lane` selects the sensel to write back (0/1/2).
#[allow(clippy::many_single_char_names)]
// Single letters mirror upstream's `R`/`G`/`B`/`L`/`C`/`H`/`Co`/`Ho`.
#[allow(clippy::float_cmp)]
// Bitwise `!=` is upstream's zero-chroma guard (`R != Gmax && Gmax != B`).
fn reconstruct(sampled: [f32; 3], peaks: [f32; 3], clip: f32, lane: usize) -> f32 {
    let [sr, sg, sb] = sampled;
    let [r, g, b] = peaks;
    let ro = gmin(sr, clip);
    let go = gmin(sg, clip);
    let bo = gmin(sb, clip);
    let l = (r + g + b) / 3.0;
    #[expect(clippy::cast_possible_truncation)]
    // One rounding on store, like the C `long double` intermediate.
    let mut c = (SQRT3 * f64::from(r - g)) as f32;
    let mut h = 2.0 * b - g - r;
    #[expect(clippy::cast_possible_truncation)]
    // One rounding on store (see above).
    let co = (SQRT3 * f64::from(ro - go)) as f32;
    let ho = 2.0 * bo - go - ro;
    if r != g && g != b {
        let ratio = ((co * co + ho * ho) / (c * c + h * h)).sqrt();
        c *= ratio;
        h *= ratio;
    }
    let base = f64::from(l - h / 6.0);
    let chroma = f64::from(c) / SQRT12;
    #[expect(clippy::cast_possible_truncation)]
    // One rounding on store (see above).
    let red = (base + chroma) as f32;
    #[expect(clippy::cast_possible_truncation)]
    // One rounding on store (see above).
    let green = (base - chroma) as f32;
    let blue = l + h / 3.0;
    match lane {
        0 => red,
        1 => green,
        _ => blue,
    }
}

/// Renders the Bayer LCH leg row-parallel (rayon): per 2x2 block, clipped
/// blocks rebuild from the LCH ratio, unclipped sensels pass through
/// (`process_lch_bayer`, `:31-130`). Upstream indexes the input with the
/// output shape, which the identity geometry checked by the caller makes
/// exact. Rows are independent.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_bayer(
    clip: f32,
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
) {
    if rows == 0 || width == 0 {
        return; // empty loops upstream, plus a zero stride would panic below
    }
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, d_row)| {
            for (c, slot) in d_row.iter_mut().take(width).enumerate() {
                let sample = |dr: usize, dc: usize| -> f32 {
                    src.get((r + dr) * src_stride + (c + dc)).copied().unwrap_or(0.0)
                };
                if c + 1 >= width || r + 1 >= rows {
                    *slot = gmin(clip, sample(0, 0));
                    continue;
                }
                let mut red = 0.0;
                let mut gmin_v = f32::MAX;
                let mut gmax_v = -f32::MAX;
                let mut blue = 0.0;
                let mut clipped = false;
                for jj in 0..=1 {
                    for ii in 0..=1 {
                        let val = sample(jj, ii);
                        clipped = clipped || val > clip;
                        match cfa.color_at(r + jj, c + ii) {
                            0 => red = val,
                            1 => {
                                gmin_v = gmin(gmin_v, val);
                                gmax_v = gmax(gmax_v, val);
                            }
                            2 => blue = val,
                            _ => {}
                        }
                    }
                }
                *slot = if clipped {
                    reconstruct(
                        [red, gmin_v, blue],
                        [red, gmax_v, blue],
                        clip,
                        cfa.color_at(r, c),
                    )
                } else {
                    sample(0, 0)
                };
            }
        });
}

/// Renders the X-Trans LCH leg row-parallel (rayon): a clipping ring buffer
/// plus a slow-case 3x3 scan decides reconstruction per sensel, then the
/// same LCH core rebuilds from 3x3 means and maxima
/// (`process_lch_xtrans`, `:132-261`). The ring buffer is row-local state,
/// so rows are independent.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_xtrans(
    clip: f32,
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
) {
    if rows == 0 || width == 0 {
        return; // empty loops upstream, plus a zero stride would panic below
    }
    let sample = |rr: usize, cc: usize| -> f32 {
        src.get(rr * src_stride + cc).copied().unwrap_or(0.0)
    };
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, d_row)| {
            // Bit vector used as ring buffer to remember clipping of current
            // and last two columns (`:148-160`).
            let mut ring: i32 = 0;
            for (c, slot) in d_row.iter_mut().take(width).enumerate() {
                ring = (ring << 1) & 6;
                if r >= 2 && r + 3 <= rows {
                    ring |= i32::from(sample(r - 1, c) > clip)
                        | i32::from(sample(r, c) > clip)
                        | i32::from(sample(r + 1, c) > clip);
                }
                *slot = xtrans_pixel(clip, src, src_stride, rows, width, r, c, ring, cfa);
            }
        });
}

/// One X-Trans LCH sensel past the ring-buffer update: border fast path,
/// slow-case 3x3 scan, then the LCH core over 3x3 means and maxima
/// (`:162-256`). The border check keeps every offset below inside the tile,
/// like upstream's pointer walk.
#[allow(clippy::too_many_arguments)]
fn xtrans_pixel(
    clip: f32,
    src: &[f32],
    stride: usize,
    rows: usize,
    width: usize,
    r: usize,
    c: usize,
    ring: i32,
    cfa: ShiftedCfa,
) -> f32 {
    let at = |rr: usize, cc: usize| -> f32 {
        src.get(rr * stride + cc).copied().unwrap_or(0.0)
    };
    if c < 2 || c + 3 > width || r < 2 || r + 3 > rows {
        return gmin(clip, at(r, c));
    }
    let mut clipped = at(r, c) > clip;
    if !clipped && ring != 0 {
        // Slow case: any 3x3 block touching this sensel without clipping
        // spares it (`:176-201`). Stops at the first clean block, like the
        // `if(clipped)` guard upstream.
        let mut state = true;
        for offset_j in -2isize..=0 {
            for offset_i in -2isize..=0 {
                if state {
                    state = false;
                    for jj in offset_j..=offset_j + 2 {
                        for ii in offset_i..=offset_i + 2 {
                            let rr = r.wrapping_add_signed(jj);
                            let cc = c.wrapping_add_signed(ii);
                            state = state || at(rr, cc) > clip;
                        }
                    }
                }
            }
        }
        clipped = state;
    }
    if !clipped {
        return at(r, c);
    }
    let mut mean = [0.0f32; 3];
    let mut peak = [-f32::MAX; 3];
    let mut count = [0i32; 3];
    for jj in -1isize..=1 {
        for ii in -1isize..=1 {
            let rr = r.wrapping_add_signed(jj);
            let cc = c.wrapping_add_signed(ii);
            let val = at(rr, cc);
            let lane = cfa.color_at(rr, cc);
            if let (Some(m), Some(k), Some(p)) = (
                mean.get_mut(lane),
                count.get_mut(lane),
                peak.get_mut(lane),
            ) {
                *m += val;
                *k += 1;
                *p = gmax(*p, val);
            }
        }
    }
    let div = |lane: usize| -> f32 {
        let num = mean.get(lane).copied().unwrap_or(0.0);
        #[expect(clippy::cast_precision_loss)]
        // Counts stay below 10, exact in `f32`.
        let den = count.get(lane).copied().unwrap_or(0) as f32;
        num / den
    };
    reconstruct([div(0), div(1), div(2)], peak, clip, cfa.color_at(r, c))
}
