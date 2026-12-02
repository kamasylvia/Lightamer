// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/inpaint.c @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers).
// Modified for Lightamer: 2026-11-29 transcribed to Rust (both inpaint legs).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (verbatim
// bytes, anchors only: the file is identical at both pins).
//! Color inpainting: both upstream legs, verbatim arithmetic.
//!
//! Anchors (`src/iop/hlreconstruct/inpaint.c` @ `0217b5f1d5`):
//! `interpolate_color` `:177-281` (Bayer), `interpolate_color_xtrans`
//! `:48-175` with `interp_pix_xtrans` `:20-46` (X-Trans), dispatched from
//! `process` (`src/iop/highlights.c:953-995`) with per-lane clip lines from
//! the threshold times the process-time maxima (`:955-957`, fourth lane 1.0).
//!
//! Each leg walks every row left-to-right, right-to-left, then every column
//! top-to-bottom, bottom-to-top, carrying one color-ratio state per line and
//! rebuilding clipped sensels from the neighbour in walk direction. The four
//! passes accumulate into the output (pass 0 writes, passes 1-2 add, pass 3
//! averages over four); unclipped sensels land on pass 3. Rows are disjoint,
//! so the two row passes run row-parallel (rayon); the two column passes run
//! serially (columns share rows, so safe Rust cannot split them mutably —
//! same discipline as the laplacian vertical pass). Either order matches the
//! serial upstream build bitwise: lines never interact.
//!
//! `fminf`/`fmaxf` below are `f32::min`/`f32::max` (same NaN-to-other-arm
//! semantics); `max3f` is the nested-`fmaxf` upstream shape.

use rayon::prelude::*;

use super::ShiftedCfa;

/// Clipped-vs-unclipped slack (`1e-5f` at every upstream comparison).
const SLACK: f32 = 1e-5;

/// Color-ratio table (`roff`, `:70-72`): red→blue is `[0][2]`, blue→red is
/// `[2][0]`; the sign says whether to divide or multiply by the ratio.
const ROFF: [[i32; 3]; 3] = [[0, -1, -2], [1, 0, -3], [2, 3, 0]];

/// Interpolates one X-Trans sensel from its neighbour (`interp_pix_xtrans`,
/// `:20-46`): a clipped neighbour yields the joint clip line, else the
/// neighbour scaled by the line's color ratio. `ratio_next` is usually
/// nonzero (off-diagonal color pairs) but reads 0 when both diagonals share
/// the sensel's color — upstream sails through with the unit ratio there
/// (its `assert` compiles out in Release), and so does the `else` arm below
/// via the never-written `ratios[0]`.
#[allow(clippy::indexing_slicing)]
// `roff` hands out ±1..±3, or 0 for uniform diagonals; the ratio table has
// 4 lanes and lane 0 stays the unit init.
fn interp_xtrans(
    ratio_next: i32,
    neighbour: f32,
    clip0: f32,
    clip_next: f32,
    ratios: &[f32; 4],
) -> f32 {
    // Exceeding this sensel's own clip line from a neighbour is the point.
    let clip_val = clip0.max(clip_next);
    if neighbour >= clip_next - SLACK {
        clip_val
    } else if ratio_next > 0 {
        #[expect(clippy::cast_sign_loss)]
        // `roff` hands out 1..=3 in this arm.
        let lane = ratio_next as usize;
        (neighbour / ratios[lane]).min(clip_val)
    } else {
        #[expect(clippy::cast_sign_loss)]
        // `roff` hands out -3..=0 in this arm.
        let lane = (-ratio_next) as usize;
        (neighbour * ratios[lane]).min(clip_val)
    }
}

/// One Bayer row walked in `dir` (`interpolate_color` with `dim == 0`,
/// `:177-281`): ratio state per row, pass accumulation into `d_row`. Reads
/// stay on row `r`; the caller guarantees `d_row` spans the row stride.
#[allow(clippy::indexing_slicing)]
// Interior reads stay one step inside the tile by the border guard below;
// lanes index the fixed clip table.
#[allow(clippy::too_many_arguments)]
fn bayer_row_pass(
    src: &[f32],
    src_stride: usize,
    d_row: &mut [f32],
    r: usize,
    rows: usize,
    width: usize,
    lanes: &[f32; 4],
    cfa: ShiftedCfa,
    dir: isize,
    pass: usize,
) {
    let mut ratio = 1.0f32;
    for s in 0..width {
        let c = if dir == 1 { s } else { width - 1 - s };
        // Upstream `k & 1`: `k` is the absolute position, which is `c`.
        let odd = (c & 1) != 0;
        if r == 0 || r + 1 == rows || c == 0 || c + 1 == width {
            if pass == 3 {
                d_row[c] = src[r * src_stride + c];
            }
        } else {
            let clip0 = lanes[cfa.color_at(r, c)];
            // Ahead cell, always +1 whatever the direction (`:237-238`).
            let clip1 = lanes[cfa.color_at(r, c + 1)];
            let here = src[r * src_stride + c];
            let nc = if dir == 1 { c + 1 } else { c - 1 };
            let next = src[r * src_stride + nc];
            if here < clip0 && here > SLACK && next < clip1 && next > SLACK {
                // Exponential decay (`:244-252`).
                if odd {
                    ratio = (3.0 * ratio + here / next) / 4.0;
                } else {
                    ratio = (3.0 * ratio + next / here) / 4.0;
                }
            }
            if here >= clip0 - SLACK {
                let add = if next >= clip1 - SLACK {
                    clip0.max(clip1)
                } else if odd {
                    next * ratio
                } else {
                    next / ratio
                };
                if pass == 0 {
                    d_row[c] = add;
                } else if pass == 3 {
                    d_row[c] = (d_row[c] + add) / 4.0;
                } else {
                    d_row[c] += add;
                }
            } else if pass == 3 {
                d_row[c] = here;
            }
        }
    }
}

/// One Bayer column walked in `dir` (`interpolate_color` with `dim == 1`, `:177-281`).
#[allow(clippy::indexing_slicing)]
// Interior reads stay one step inside the tile by the border guard below;
// lanes index the fixed clip table.
#[allow(clippy::too_many_arguments)]
fn bayer_col_pass(
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    c: usize,
    lanes: &[f32; 4],
    cfa: ShiftedCfa,
    dir: isize,
    pass: usize,
) {
    let mut ratio = 1.0f32;
    for s in 0..rows {
        let r = if dir == 1 { s } else { rows - 1 - s };
        let odd = (r & 1) != 0;
        if r == 0 || r + 1 == rows || c == 0 || c + 1 == width {
            if pass == 3 {
                dst[r * dst_stride + c] = src[r * src_stride + c];
            }
        } else {
            let clip0 = lanes[cfa.color_at(r, c)];
            let clip1 = lanes[cfa.color_at(r + 1, c)];
            let here = src[r * src_stride + c];
            let nr = if dir == 1 { r + 1 } else { r - 1 };
            let next = src[nr * src_stride + c];
            if here < clip0 && here > SLACK && next < clip1 && next > SLACK {
                if odd {
                    ratio = (3.0 * ratio + here / next) / 4.0;
                } else {
                    ratio = (3.0 * ratio + next / here) / 4.0;
                }
            }
            if here >= clip0 - SLACK {
                let add = if next >= clip1 - SLACK {
                    clip0.max(clip1)
                } else if odd {
                    next * ratio
                } else {
                    next / ratio
                };
                let slot = &mut dst[r * dst_stride + c];
                if pass == 0 {
                    *slot = add;
                } else if pass == 3 {
                    *slot = (*slot + add) / 4.0;
                } else {
                    *slot += add;
                }
            } else if pass == 3 {
                dst[r * dst_stride + c] = here;
            }
        }
    }
}

/// One X-Trans row walked in `dir` (`interpolate_color_xtrans` with
/// `dim == 0`, `:48-175`): per-pair ratio table per row, pass accumulation
/// into `d_row`. Diagonal fallbacks read the adjacent rows of `src`.
#[allow(clippy::indexing_slicing)]
// Interior reads stay one step inside the tile by the border guard below;
// lanes index the fixed clip and ratio tables.
#[allow(clippy::too_many_arguments)]
fn xtrans_row_pass(
    src: &[f32],
    src_stride: usize,
    d_row: &mut [f32],
    r: usize,
    rows: usize,
    width: usize,
    lanes: &[f32; 4],
    clip_max: f32,
    cfa: ShiftedCfa,
    dir: isize,
    pass: usize,
) {
    let mut ratios = [1.0f32; 4];
    for s in 0..width {
        let c = if dir == 1 { s } else { width - 1 - s };
        if r == 0 || r + 1 == rows || c == 0 || c + 1 == width {
            if pass == 3 {
                d_row[c] = clip_max.min(src[r * src_stride + c]);
            }
        } else {
            let nc = if dir == 1 { c + 1 } else { c - 1 };
            let f0 = cfa.color_at(r, c);
            let f1 = cfa.color_at(r, nc);
            let here = src[r * src_stride + c];
            let next = src[r * src_stride + nc];
            let clip0 = lanes[f0];
            let clip1 = lanes[f1];
            if f0 != f1 && here < clip0 && here > SLACK && next < clip1 && next > SLACK {
                let r = ROFF[f0][f1];
                // Off-diagonal pairs only (`f0 != f1` above), so `r` is
                // nonzero here, like upstream's asserted `r != 0` (`:138`).
                let lane = r.unsigned_abs() as usize;
                if r > 0 {
                    ratios[lane] = (3.0 * ratios[lane] + next / here) / 4.0;
                } else {
                    ratios[lane] = (3.0 * ratios[lane] + here / next) / 4.0;
                }
            }
            if here >= clip0 - SLACK {
                // At a 2x2 green start, look diagonally (`:149-157`); else
                // the next sensel differs in color and interpolates directly
                // (upstream tests `f0 != f1` first; the arms are swapped here
                // for the negated-condition lint, pixel-identical).
                let add = if f0 == f1 {
                    let fl = cfa.color_at(r - 1, nc);
                    if fl == f0 {
                        let fr = cfa.color_at(r + 1, nc);
                        interp_xtrans(ROFF[f0][fr], src[(r + 1) * src_stride + nc], clip0, lanes[fr], &ratios)
                    } else {
                        interp_xtrans(ROFF[f0][fl], src[(r - 1) * src_stride + nc], clip0, lanes[fl], &ratios)
                    }
                } else {
                    interp_xtrans(ROFF[f0][f1], next, clip0, clip1, &ratios)
                };
                if pass == 0 {
                    d_row[c] = add;
                } else if pass == 3 {
                    d_row[c] = clip_max.min((d_row[c] + add) / 4.0);
                } else {
                    d_row[c] += add;
                }
            } else if pass == 3 {
                d_row[c] = here;
            }
        }
    }
}

/// One X-Trans column walked in `dir` (`interpolate_color_xtrans` with
/// `dim == 1`, `:48-175`).
#[allow(clippy::indexing_slicing)]
// Interior reads stay one step inside the tile by the border guard below;
// lanes index the fixed clip and ratio tables.
#[allow(clippy::too_many_arguments)]
fn xtrans_col_pass(
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    c: usize,
    lanes: &[f32; 4],
    clip_max: f32,
    cfa: ShiftedCfa,
    dir: isize,
    pass: usize,
) {
    let mut ratios = [1.0f32; 4];
    for s in 0..rows {
        let r = if dir == 1 { s } else { rows - 1 - s };
        if r == 0 || r + 1 == rows || c == 0 || c + 1 == width {
            if pass == 3 {
                dst[r * dst_stride + c] = clip_max.min(src[r * src_stride + c]);
            }
        } else {
            let nr = if dir == 1 { r + 1 } else { r - 1 };
            let f0 = cfa.color_at(r, c);
            let f1 = cfa.color_at(nr, c);
            let here = src[r * src_stride + c];
            let next = src[nr * src_stride + c];
            let clip0 = lanes[f0];
            let clip1 = lanes[f1];
            if f0 != f1 && here < clip0 && here > SLACK && next < clip1 && next > SLACK {
                let r = ROFF[f0][f1];
                // Off-diagonal pairs only (`f0 != f1` above), so `r` is
                // nonzero here, like upstream's asserted `r != 0` (`:138`).
                let lane = r.unsigned_abs() as usize;
                if r > 0 {
                    ratios[lane] = (3.0 * ratios[lane] + next / here) / 4.0;
                } else {
                    ratios[lane] = (3.0 * ratios[lane] + here / next) / 4.0;
                }
            }
            if here >= clip0 - SLACK {
                // At a 2x2 green start, look diagonally (`:149-157`); else
                // the next sensel differs in color and interpolates directly
                // (upstream tests `f0 != f1` first; the arms are swapped here
                // for the negated-condition lint, pixel-identical).
                let add = if f0 == f1 {
                    let fl = cfa.color_at(nr, c - 1);
                    if fl == f0 {
                        let fr = cfa.color_at(nr, c + 1);
                        interp_xtrans(ROFF[f0][fr], src[nr * src_stride + c + 1], clip0, lanes[fr], &ratios)
                    } else {
                        interp_xtrans(ROFF[f0][fl], src[nr * src_stride + c - 1], clip0, lanes[fl], &ratios)
                    }
                } else {
                    interp_xtrans(ROFF[f0][f1], next, clip0, clip1, &ratios)
                };
                let slot = &mut dst[r * dst_stride + c];
                if pass == 0 {
                    *slot = add;
                } else if pass == 3 {
                    *slot = clip_max.min((*slot + add) / 4.0);
                } else {
                    *slot += add;
                }
            } else if pass == 3 {
                dst[r * dst_stride + c] = here;
            }
        }
    }
}

/// Renders the Bayer inpaint leg: row passes 0-1 row-parallel, column passes
/// 2-3 serial (`process` inpaint arm, `highlights.c:977-990`). `lanes` is the
/// caller-computed per-lane line (threshold times process-time maxima).
#[allow(clippy::too_many_arguments)]
pub(super) fn run_bayer(
    lanes: [f32; 4],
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
    for (pass, dir) in [(0usize, 1isize), (1, -1)] {
        dst.par_chunks_exact_mut(dst_stride)
            .take(rows)
            .enumerate()
            .for_each(|(r, d_row)| {
                bayer_row_pass(src, src_stride, d_row, r, rows, width, &lanes, cfa, dir, pass);
            });
    }
    for (pass, dir) in [(2usize, 1isize), (3, -1)] {
        for c in 0..width {
            bayer_col_pass(
                src,
                &mut *dst,
                rows,
                width,
                src_stride,
                dst_stride,
                c,
                &lanes,
                cfa,
                dir,
                pass,
            );
        }
    }
}

/// Renders the X-Trans inpaint leg, same pass shape as [`run_bayer`]
/// (`highlights.c:959-973`).
#[allow(clippy::too_many_arguments)]
pub(super) fn run_xtrans(
    lanes: [f32; 4],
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
    // `max3f(clip)`: nested `fmaxf` over the first three lanes.
    let [c0, c1, c2, _] = lanes;
    let clip_max = c0.max(c1).max(c2);
    for (pass, dir) in [(0usize, 1isize), (1, -1)] {
        dst.par_chunks_exact_mut(dst_stride)
            .take(rows)
            .enumerate()
            .for_each(|(r, d_row)| {
                xtrans_row_pass(
                    src, src_stride, d_row, r, rows, width, &lanes, clip_max, cfa, dir, pass,
                );
            });
    }
    for (pass, dir) in [(2usize, 1isize), (3, -1)] {
        for c in 0..width {
            xtrans_col_pass(
                src,
                &mut *dst,
                rows,
                width,
                src_stride,
                dst_stride,
                c,
                &lanes,
                clip_max,
                cfa,
                dir,
                pass,
            );
        }
    }
}
