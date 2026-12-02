// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/demosaicing/rcd.c + ppg.c @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers; RCD by Luis Sanz Rodriguez,
// GPL-3.0; tiling by Ingo Weyrich).
// Modified for Lightamer: 2026-11-29 transcribed to Rust (rcd_demosaic,
// demosaic_ppg sans the median leg, passthrough pair, green equilibration,
// color smoothing; X-Trans/VNG/LMMSE/AMaZE/dual/capture, GUI, OpenCL not
// transcribed).
// Modified for Lightamer: 2026-12-02 re-pinned to 0217b5f1d5 (`mixf` gained
// endpoint early exits; upstream dropped `DT_FMA` and the file-local pragmas).
//! Ratio-corrected demosaicing and its helpers: the RCD tiles, the PPG
//! pre-pass, the passthrough pair, green equilibration, color smoothing.
//!
//! Upstream anchors (`src/iop/demosaicing/` @ `0217b5f1d5`): `rcd_demosaic`
//! (`rcd.c:122-396`, tile geometry `:47-56`, `_safe_in` `:59-62`,
//! `_cardinal_eps` `:109-119`), `demosaic_ppg` (`ppg.c:20-225`),
//! `passthrough_monochrome`/`passthrough_color` (`passthrough.c:20-59`),
//! `green_equilibration_lavg`/`favg` (`basics.c:149-234`),
//! `color_smoothing` (`basics.c:91-146`), `FC`/`fcol`
//! (`develop/imageop_math.h:162-165,219-226`), `sqrf`/`mixf`
//! (`common/math.h:137-150`), `DT_RCD_TILESIZE` (`common/darktable.h:286`).
use rayon::prelude::*;

/// RCD tile edge (`DT_RCD_TILESIZE`).
const TILE: usize = 112;
/// Tiles overlap this far (`RCD_BORDER`): the valid rects meet exactly.
const BORDER: usize = 10;
/// Outermost tiles discard a smaller edge (`RCD_MARGIN`).
const MARGIN: usize = 9;
/// Valid stride between tile starts (`RCD_TILEVALID`).
const TILEVALID: usize = TILE - 2 * BORDER;
/// Zero-guard (`eps`).
const EPS: f32 = 1e-5;
/// Squared zero-guard (`epssq`).
const EPSSQ: f32 = 1e-10;

/// Bayer color at `(row, col)`: `filters` nibble select, verbatim `FC`.
pub(crate) fn fc(row: usize, col: usize, filters: u32) -> usize {
    (filters >> ((((row << 1) & 0xE) + (col & 0x1)) << 1) & 0x3) as usize
}

/// Square, verbatim `sqrf`.
fn sqrf(a: f32) -> f32 {
    a * a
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

/// Unit clamp, verbatim `CLIP` (NaN reads false and lands on 0).
fn clip01(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 { x } else { 1.0 }
    } else {
        0.0
    }
}

/// Non-negative normalize, verbatim `_safe_in` (`rcd.c:59-62`).
fn safe_in(a: f32, scale: f32) -> f32 {
    a.max(0.0) * scale
}

/// Gradient-adaptive cardinal epsilon, verbatim `_cardinal_eps`
/// (`rcd.c:109-119`).
fn cardinal_eps(grad: f32) -> f32 {
    let flat_end = EPS + 1e-4;
    let edge_start = EPS + 1e-3;
    let t = (grad - flat_end) / (edge_start - flat_end);
    // Upstream's chained ternary clamps verbatim (`NaN` falls through both
    // comparisons into `t`, like `clamp`).
    let u = t.clamp(0.0, 1.0);
    EPS * (1.0 - u * u * (3.0 - 2.0 * u))
}

/// PPG demosaic: the RCD pre-pass (and the fallback border). Called with
/// `margin = RCD_BORDER` only; the `thrs > 0` median leg is dead there, so
/// this transcription pins it off (`ppg.c:62-69` unreachable) instead of
/// carrying `pre_median`.
#[allow(clippy::indexing_slicing)]
// Addresses are loop-derived and pre-bounded (border guard, `3..n-3`
// interiors, skip jumps that only move forward); mirrors `ppg.c` line order.
#[allow(clippy::too_many_lines, clippy::similar_names)]
// One transcribed function per upstream function: the three PPG passes and
// their `pyM`/`pxM` neighbor names mirror `ppg.c` line for line; renaming
// or splitting would break the mapping the oracle tests pin down.
pub(crate) fn demosaic_ppg(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    margin: usize,
) {
    // Border interpolate for the outermost 3 pixels (`:33-59`): the skip
    // jumps over the interior (`i = width - 3` past `i == 3`), so only the
    // border band runs. Neighbor ranges clamp instead of guarding, so no
    // signed arithmetic is needed (same cells as the guarded C loops).
    for j in 0..height {
        let mut i = 0;
        while i < width {
            if i == 3 && j >= 3 && j + 3 < height {
                i = width.saturating_sub(3);
            }
            if i >= width {
                break;
            }
            let mut sum = [0.0f32; 8];
            for y in j.saturating_sub(1)..(j + 2).min(height) {
                for x in i.saturating_sub(1)..(i + 2).min(width) {
                    let f = fc(y, x, filters);
                    let at = y * width + x;
                    sum[f] += input[at];
                    sum[f + 4] += 1.0;
                }
            }
            let f = fc(j, i, filters);
            let base = (j * width + i) * 4;
            for c in 0..3 {
                out[base + c] = if c != f && sum[c + 4] > 0.0 {
                    (sum[c] / sum[c + 4]).max(0.0)
                } else {
                    input[j * width + i].max(0.0)
                };
            }
            i += 1;
        }
    }

    // Green interpolate (`:71-134`), row-parallel like the `DT_OMP_FOR`.
    // Rows are independent (reads come from `input`, writes land on their
    // own row). The interior skip jumps `i` to `width - border`; it only
    // moves forward past `width > 2 * border`, and narrower buffers would
    // spin upstream back onto the trigger, so the transcription guards the
    // jump there (no upstream behavior exists on those shapes to match —
    // upstream hangs — while every wider buffer runs verbatim).
    let border = margin + 3;
    let skip = width > 2 * border && height > 2 * border;
    if width == 0 || height == 0 {
        return;
    }
    out.par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(j, row)| {
            if j < 3 || j + 3 >= height {
                return;
            }
            let mut i = 3usize;
            while i + 3 < width {
                if skip && i == border && j >= border && j + border < height {
                    i = width - border;
                }
                if i == width {
                    break;
                }
                let c = fc(j, i, filters);
                let src = j * width + i;
                let pc = input[src];
                let mut color = [0.0f32; 4];
                if c == 0 || c == 2 {
                    color[c] = pc;
                    let pym = input[src - width];
                    let pym2 = input[src - 2 * width];
                    let pym3 = input[src - 3 * width];
                    let pym_ = input[src + width];
                    let pym2_ = input[src + 2 * width];
                    let pym3_ = input[src + 3 * width];
                    let pxm = input[src - 1];
                    let pxm2 = input[src - 2];
                    let pxm3 = input[src - 3];
                    let pxm_ = input[src + 1];
                    let pxm2_ = input[src + 2];
                    let pxm3_ = input[src + 3];
                    let guessx = (pxm + pc + pxm_) * 2.0 - pxm2_ - pxm2;
                    let diffx = ((pxm2 - pc).abs() + (pxm2_ - pc).abs() + (pxm - pxm_).abs())
                        * 3.0
                        + ((pxm3_ - pxm_).abs() + (pxm3 - pxm).abs()) * 2.0;
                    let guessy = (pym + pc + pym_) * 2.0 - pym2_ - pym2;
                    let diffy = ((pym2 - pc).abs() + (pym2_ - pc).abs() + (pym - pym_).abs())
                        * 3.0
                        + ((pym3_ - pym_).abs() + (pym3 - pym).abs()) * 2.0;
                    if diffx > diffy {
                        let m = pym.min(pym_);
                        let m_ = pym.max(pym_);
                        color[1] = (guessy * 0.25).min(m_).max(m);
                    } else {
                        let m = pxm.min(pxm_);
                        let m_ = pxm.max(pxm_);
                        color[1] = (guessx * 0.25).min(m_).max(m);
                    }
                } else {
                    color[1] = pc;
                }
                color[3] = 0.0;
                let dst = i * 4;
                for (k, slot) in row[dst..dst + 4].iter_mut().enumerate() {
                    *slot = color[k].max(0.0);
                }
                i += 1;
            }
        });

    // Red/blue interpolate (`:136-224`): serial, like the no-OpenMP oracle.
    // Each row reads the row above out of `out` (already rewritten this
    // pass) and the row below (not yet), so rows are ordered; upstream's
    // `DT_OMP_FOR` races here, and the transcription pins the serial side.
    // Same hang guard on the interior skip as the green loop above.
    let skip_rb = width > 2 * margin && height > 2 * margin;
    for j in 0..height {
        let mut i = 0usize;
        while i < width {
            if skip_rb && i == margin && j >= margin && j + margin < height {
                i = width - margin;
            }
            if i == width {
                break;
            }
            let base = (j * width + i) * 4;
            let mut color = [out[base], out[base + 1], out[base + 2], out[base + 3]];
            if j > 0 && i > 0 && i + 1 < width && j + 1 < height {
                let c = fc(j, i, filters);
                if c & 1 == 1 {
                    let nt = base - 4 * width;
                    let nb = base + 4 * width;
                    let nl = base - 4;
                    let nr = base + 4;
                    if fc(j, i + 1, filters) == 0 {
                        color[2] =
                            (out[nt + 2] + out[nb + 2] + 2.0 * color[1] - out[nt + 1] - out[nb + 1])
                                * 0.5;
                        color[0] =
                            (out[nl] + out[nr] + 2.0 * color[1] - out[nl + 1] - out[nr + 1]) * 0.5;
                    } else {
                        color[0] =
                            (out[nt] + out[nb] + 2.0 * color[1] - out[nt + 1] - out[nb + 1]) * 0.5;
                        color[2] =
                            (out[nl + 2] + out[nr + 2] + 2.0 * color[1] - out[nl + 1] - out[nr + 1])
                                * 0.5;
                    }
                } else {
                    let ntl = base - 4 - 4 * width;
                    let ntr = base + 4 - 4 * width;
                    let nbl = base - 4 + 4 * width;
                    let nbr = base + 4 + 4 * width;
                    if c == 0 {
                        let diff1 = (out[ntl + 2] - out[nbr + 2]).abs()
                            + (out[ntl + 1] - color[1]).abs()
                            + (out[nbr + 1] - color[1]).abs();
                        let guess1 =
                            out[ntl + 2] + out[nbr + 2] + 2.0 * color[1] - out[ntl + 1] - out[nbr + 1];
                        let diff2 = (out[ntr + 2] - out[nbl + 2]).abs()
                            + (out[ntr + 1] - color[1]).abs()
                            + (out[nbl + 1] - color[1]).abs();
                        let guess2 =
                            out[ntr + 2] + out[nbl + 2] + 2.0 * color[1] - out[ntr + 1] - out[nbl + 1];
                        if diff1 > diff2 {
                            color[2] = guess2 * 0.5;
                        } else if diff1 < diff2 {
                            color[2] = guess1 * 0.5;
                        } else {
                            color[2] = (guess1 + guess2) * 0.25;
                        }
                    } else {
                        let diff1 = (out[ntl] - out[nbr]).abs()
                            + (out[ntl + 1] - color[1]).abs()
                            + (out[nbr + 1] - color[1]).abs();
                        let guess1 =
                            out[ntl] + out[nbr] + 2.0 * color[1] - out[ntl + 1] - out[nbr + 1];
                        let diff2 = (out[ntr] - out[nbl]).abs()
                            + (out[ntr + 1] - color[1]).abs()
                            + (out[nbl + 1] - color[1]).abs();
                        let guess2 =
                            out[ntr] + out[nbl] + 2.0 * color[1] - out[ntr + 1] - out[nbl + 1];
                        if diff1 > diff2 {
                            color[0] = guess2 * 0.5;
                        } else if diff1 < diff2 {
                            color[0] = guess1 * 0.5;
                        } else {
                            color[0] = (guess1 + guess2) * 0.25;
                        }
                    }
                }
            }
            out[base] = color[0].max(0.0);
            out[base + 1] = color[1].max(0.0);
            out[base + 2] = color[2].max(0.0);
            out[base + 3] = color[3].max(0.0);
            i += 1;
        }
    }
}

/// Per-band scratch: the six RCD tile buffers, reused across the band's
/// tiles. `vh` is zeroed per tile (upstream `calloc` plus the partial-tile
/// `memset`); `pq` shares with the low-pass pass exactly like upstream's
/// `lpf`/`PQ_Dir` aliasing, because step 4 reads cells step 4.1 never
/// wrote and only the low-pass leftovers there keep both sides equal;
/// `rgb` is zeroed for partial tiles only, like upstream.
struct RcdScratch {
    vh: Vec<f32>,
    pq: Vec<f32>,
    cfa: Vec<f32>,
    p_diff: Vec<f32>,
    q_diff: Vec<f32>,
    rgb: Vec<f32>,
}

impl RcdScratch {
    fn fresh() -> Self {
        Self {
            vh: vec![0.0; TILE * TILE],
            pq: vec![0.0; TILE * TILE / 2],
            cfa: vec![0.0; TILE * TILE],
            p_diff: vec![0.0; TILE * TILE / 2],
            q_diff: vec![0.0; TILE * TILE / 2],
            rgb: vec![0.0; 3 * TILE * TILE],
        }
    }
}

/// Runs one RCD tile over `input` into `out`, verbatim steps 0-4 plus the
/// valid-rect writeback (`rcd.c:166-386`). `row_start`/`col_start` anchor
/// the tile; `out` is the band slice starting at `out_top`, so absolute
/// rows shift by it; tile buffers index relatively (`idx`).
/// `first_v`/`last_v`/`first_h`/`last_h` bound the valid rect this tile owns.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
// One transcribed function per upstream function: the steps share index
// math (`indx`/`lpindx`/`pqindx` derivations) that splitting would scatter
// across signatures.
#[allow(clippy::indexing_slicing)]
// Every address is range-derived: step loops bound their indices (see the
// saturating bounds), tile buffers are freshly sized, and the writeback
// stays inside the valid rect the driver carved.
#[allow(clippy::similar_names)]
// Direction families (`N/S/W/E`, `NW/NE/SW/SE`) are upstream's own names;
// renaming them would break the line-by-line mapping.
fn rcd_tile(
    scratch: &mut RcdScratch,
    out: &mut [f32],
    out_top: usize,
    input: &[f32],
    width: usize,
    row_start: usize,
    col_start: usize,
    row_end: usize,
    col_end: usize,
    first_v: usize,
    last_v: usize,
    first_h: usize,
    last_h: usize,
    filters: u32,
    scaler: f32,
    revscaler: f32,
) {
    let tile_rows = row_end - row_start;
    let tile_cols = col_end - col_start;
    let RcdScratch {
        vh,
        pq,
        cfa,
        p_diff,
        q_diff,
        rgb,
    } = scratch;
    vh.fill(0.0);
    let partial = tile_rows < TILE || tile_cols < TILE;
    if partial {
        rgb.fill(0.0);
    }
    let w1 = TILE;
    let w2 = 2 * TILE;
    let w3 = 3 * TILE;
    let w4 = 4 * TILE;

    // Step 0: fill (`:196-204`).
    for row in row_start..row_end {
        let c0 = fc(row, col_start, filters);
        let c1 = fc(row, col_start + 1, filters);
        let base = (row - row_start) * TILE;
        let in_base = row * width + col_start;
        for (k, _col) in (col_start..col_end).enumerate() {
            let v = safe_in(input[in_base + k], revscaler);
            let indx = base + k;
            cfa[indx] = v;
            rgb[c0 * TILE * TILE + indx] = v;
            rgb[c1 * TILE * TILE + indx] = v;
        }
    }

    // Step 1.1: vertical high-pass squares into the rolling buffer (`:209-215`).
    let mut buffer_v = [[0.0f32; TILE - 8]; 3];
    for row in 3..tile_rows.saturating_sub(3).min(5) {
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            buffer_v[row - 3][col - 4] = sqrf(
                (cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3])
                    - 3.0 * (cfa[indx - w2] + cfa[indx + w2])
                    + 6.0 * cfa[indx],
            );
        }
    }

    // Step 1.2: directional discrimination (`:225-243`), rolling line
    // pointers verbatim.
    let mut buffer_h = [0.0f32; TILE];
    let (mut v0, mut v1, mut v2) = (0usize, 1usize, 2usize);
    for row in 4..tile_rows.saturating_sub(4) {
        for col in 3..tile_cols.saturating_sub(3) {
            let indx = row * TILE + col;
            buffer_h[col - 3] = sqrf(
                (cfa[indx - 3] - cfa[indx - 1] - cfa[indx + 1] + cfa[indx + 3])
                    - 3.0 * (cfa[indx - 2] + cfa[indx + 2])
                    + 6.0 * cfa[indx],
            );
        }
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = (row + 1) * TILE + col;
            buffer_v[v2][col - 4] = sqrf(
                (cfa[indx - w3] - cfa[indx - w1] - cfa[indx + w1] + cfa[indx + w3])
                    - 3.0 * (cfa[indx - w2] + cfa[indx + w2])
                    + 6.0 * cfa[indx],
            );
        }
        for col in 4..tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            let v_stat = (buffer_v[v0][col - 4] + buffer_v[v1][col - 4] + buffer_v[v2][col - 4])
                .max(EPSSQ);
            let h_stat =
                (buffer_h[col - 4] + buffer_h[col - 3] + buffer_h[col - 2]).max(EPSSQ);
            vh[indx] = v_stat / (v_stat + h_stat);
        }
        (v0, v1, v2) = (v1, v2, v0);
    }

    // Step 2: low-pass filter (`:247-255`), packed into the shared `pq`
    // buffer (upstream's `lpf` is `PQ_Dir`).
    for row in 2..tile_rows.saturating_sub(2) {
        let parity = fc(row, 0, filters) & 1;
        let mut col = 2 + parity;
        while col < tile_cols.saturating_sub(2) {
            let indx = row * TILE + col;
            let lp_indx = indx / 2;
            pq[lp_indx] = cfa[indx]
                + 0.5 * (cfa[indx - w1] + cfa[indx + w1] + cfa[indx - 1] + cfa[indx + 1])
                + 0.25
                    * (cfa[indx - w1 - 1]
                        + cfa[indx - w1 + 1]
                        + cfa[indx + w1 - 1]
                        + cfa[indx + w1 + 1]);
            col += 2;
        }
    }

    // Step 3: green at red/blue sites (`:258-290`).
    for row in 4..tile_rows.saturating_sub(4) {
        let parity = fc(row, 0, filters) & 1;
        let mut col = 4 + parity;
        while col < tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            let lpindx = indx / 2;
            let cfai = cfa[indx];
            let n_grad = EPS
                + (cfa[indx - w1] - cfa[indx + w1]).abs()
                + (cfai - cfa[indx - w2]).abs()
                + (cfa[indx - w1] - cfa[indx - w3]).abs()
                + (cfa[indx - w2] - cfa[indx - w4]).abs();
            let s_grad = EPS
                + (cfa[indx + w1] - cfa[indx - w1]).abs()
                + (cfai - cfa[indx + w2]).abs()
                + (cfa[indx + w1] - cfa[indx + w3]).abs()
                + (cfa[indx + w2] - cfa[indx + w4]).abs();
            let w_grad = EPS
                + (cfa[indx - 1] - cfa[indx + 1]).abs()
                + (cfai - cfa[indx - 2]).abs()
                + (cfa[indx - 1] - cfa[indx - 3]).abs()
                + (cfa[indx - 2] - cfa[indx - 4]).abs();
            let e_grad = EPS
                + (cfa[indx + 1] - cfa[indx - 1]).abs()
                + (cfai - cfa[indx + 2]).abs()
                + (cfa[indx + 1] - cfa[indx + 3]).abs()
                + (cfa[indx + 2] - cfa[indx + 4]).abs();
            let grad_max = n_grad.max(s_grad).max(w_grad).max(e_grad);
            let cardinal = cardinal_eps(grad_max);
            let lpfi = pq[lpindx];
            let n_est =
                (cfa[indx - w1] * (lpfi + lpfi + cardinal)) / (EPS + lpfi + pq[lpindx - w1]);
            let s_est =
                (cfa[indx + w1] * (lpfi + lpfi + cardinal)) / (EPS + lpfi + pq[lpindx + w1]);
            let w_est =
                (cfa[indx - 1] * (lpfi + lpfi + cardinal)) / (EPS + lpfi + pq[lpindx - 1]);
            let e_est =
                (cfa[indx + 1] * (lpfi + lpfi + cardinal)) / (EPS + lpfi + pq[lpindx + 1]);
            let v_est = (s_grad * n_est + n_grad * s_est) / (n_grad + s_grad);
            let h_est = (w_grad * e_est + e_grad * w_est) / (e_grad + w_grad);
            let central = vh[indx];
            let neighbourhood =
                0.25 * (vh[indx - w1 - 1] + vh[indx - w1 + 1] + vh[indx + w1 - 1] + vh[indx + w1 + 1]);
            let disc = if (0.5 - central).abs() < (0.5 - neighbourhood).abs() {
                neighbourhood
            } else {
                central
            };
            rgb[TILE * TILE + indx] = mixf(v_est, h_est, clip01(disc));
            col += 2;
        }
    }

    // Step 4.0: diagonal high-pass squares (`:295-302`).
    for row in 3..tile_rows.saturating_sub(3) {
        let mut col = 3usize;
        while col < tile_cols.saturating_sub(3) {
            let indx = row * TILE + col;
            let indx2 = indx / 2;
            p_diff[indx2] = sqrf(
                (cfa[indx - w3 - 3] - cfa[indx - w1 - 1] - cfa[indx + w1 + 1]
                    + cfa[indx + w3 + 3])
                    - 3.0 * (cfa[indx - w2 - 2] + cfa[indx + w2 + 2])
                    + 6.0 * cfa[indx],
            );
            q_diff[indx2] = sqrf(
                (cfa[indx - w3 + 3] - cfa[indx - w1 + 1] - cfa[indx + w1 - 1]
                    + cfa[indx + w3 - 3])
                    - 3.0 * (cfa[indx - w2 + 2] + cfa[indx + w2 - 2])
                    + 6.0 * cfa[indx],
            );
            col += 2;
        }
    }

    // Step 4.1: diagonal discrimination (`:304-312`).
    for row in 4..tile_rows.saturating_sub(4) {
        let parity = fc(row, 0, filters) & 1;
        let mut col = 4 + parity;
        while col < tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            let indx2 = indx / 2;
            let indx3 = (indx - w1 - 1) / 2;
            let indx4 = (indx + w1 - 1) / 2;
            let p_stat = (p_diff[indx3] + p_diff[indx2] + p_diff[indx4 + 1]).max(EPSSQ);
            let q_stat = (q_diff[indx3 + 1] + q_diff[indx2] + q_diff[indx4]).max(EPSSQ);
            pq[indx2] = p_stat / (p_stat + q_stat);
            col += 2;
        }
    }

    // Step 4.2: red/blue at opposite sites (`:315-344`).
    for row in 4..tile_rows.saturating_sub(4) {
        let parity = fc(row, 0, filters) & 1;
        let mut col = 4 + parity;
        while col < tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            let c = 2 - fc(row, col, filters);
            let pqindx = indx / 2;
            let pqindx2 = (indx - w1 - 1) / 2;
            let pqindx3 = (indx + w1 - 1) / 2;
            let central = pq[pqindx];
            let neighbourhood =
                0.25 * (pq[pqindx2] + pq[pqindx2 + 1] + pq[pqindx3] + pq[pqindx3 + 1]);
            let disc = if (0.5 - central).abs() < (0.5 - neighbourhood).abs() {
                neighbourhood
            } else {
                central
            };
            let base_c = c * TILE * TILE;
            let base_g = TILE * TILE;
            let nw_grad = EPS
                + (rgb[base_c + indx - w1 - 1] - rgb[base_c + indx + w1 + 1]).abs()
                + (rgb[base_c + indx - w1 - 1] - rgb[base_c + indx - w3 - 3]).abs()
                + (rgb[base_g + indx] - rgb[base_g + indx - w2 - 2]).abs();
            let ne_grad = EPS
                + (rgb[base_c + indx - w1 + 1] - rgb[base_c + indx + w1 - 1]).abs()
                + (rgb[base_c + indx - w1 + 1] - rgb[base_c + indx - w3 + 3]).abs()
                + (rgb[base_g + indx] - rgb[base_g + indx - w2 + 2]).abs();
            let sw_grad = EPS
                + (rgb[base_c + indx - w1 + 1] - rgb[base_c + indx + w1 - 1]).abs()
                + (rgb[base_c + indx + w1 - 1] - rgb[base_c + indx + w3 - 3]).abs()
                + (rgb[base_g + indx] - rgb[base_g + indx + w2 - 2]).abs();
            let se_grad = EPS
                + (rgb[base_c + indx - w1 - 1] - rgb[base_c + indx + w1 + 1]).abs()
                + (rgb[base_c + indx + w1 + 1] - rgb[base_c + indx + w3 + 3]).abs()
                + (rgb[base_g + indx] - rgb[base_g + indx + w2 + 2]).abs();
            let nw_est = rgb[base_c + indx - w1 - 1] - rgb[base_g + indx - w1 - 1];
            let ne_est = rgb[base_c + indx - w1 + 1] - rgb[base_g + indx - w1 + 1];
            let sw_est = rgb[base_c + indx + w1 - 1] - rgb[base_g + indx + w1 - 1];
            let se_est = rgb[base_c + indx + w1 + 1] - rgb[base_g + indx + w1 + 1];
            let p_est = (nw_grad * se_est + se_grad * nw_est) / (nw_grad + se_grad);
            let q_est = (ne_grad * sw_est + sw_grad * ne_est) / (ne_grad + sw_grad);
            rgb[base_c + indx] = rgb[base_g + indx] + mixf(p_est, q_est, clip01(disc));
            col += 2;
        }
    }

    // Step 4.3: red/blue at green sites (`:347-391`).
    for row in 4..tile_rows.saturating_sub(4) {
        let parity = fc(row, 1, filters) & 1;
        let mut col = 4 + parity;
        while col < tile_cols.saturating_sub(4) {
            let indx = row * TILE + col;
            let central = vh[indx];
            let neighbourhood =
                0.25 * (vh[indx - w1 - 1] + vh[indx - w1 + 1] + vh[indx + w1 - 1] + vh[indx + w1 + 1]);
            let disc = if (0.5 - central).abs() < (0.5 - neighbourhood).abs() {
                neighbourhood
            } else {
                central
            };
            let base_g = TILE * TILE;
            let rgb1 = rgb[base_g + indx];
            let n1 = EPS + (rgb1 - rgb[base_g + indx - w2]).abs();
            let s1 = EPS + (rgb1 - rgb[base_g + indx + w2]).abs();
            let w1_ = EPS + (rgb1 - rgb[base_g + indx - 2]).abs();
            let e1 = EPS + (rgb1 - rgb[base_g + indx + 2]).abs();
            let rgb1mw1 = rgb[base_g + indx - w1];
            let rgb1pw1 = rgb[base_g + indx + w1];
            let rgb1m1 = rgb[base_g + indx - 1];
            let rgb1p1 = rgb[base_g + indx + 1];
            for c in (0..=2).step_by(2) {
                let base_c = c * TILE * TILE;
                let snabs = (rgb[base_c + indx - w1] - rgb[base_c + indx + w1]).abs();
                let ewabs = (rgb[base_c + indx - 1] - rgb[base_c + indx + 1]).abs();
                let n_grad = n1 + snabs + (rgb[base_c + indx - w1] - rgb[base_c + indx - w3]).abs();
                let s_grad = s1 + snabs + (rgb[base_c + indx + w1] - rgb[base_c + indx + w3]).abs();
                let w_grad = w1_ + ewabs + (rgb[base_c + indx - 1] - rgb[base_c + indx - 3]).abs();
                let e_grad = e1 + ewabs + (rgb[base_c + indx + 1] - rgb[base_c + indx + 3]).abs();
                let n_est = rgb[base_c + indx - w1] - rgb1mw1;
                let s_est = rgb[base_c + indx + w1] - rgb1pw1;
                let w_est = rgb[base_c + indx - 1] - rgb1m1;
                let e_est = rgb[base_c + indx + 1] - rgb1p1;
                let v_est = (n_grad * s_est + s_grad * n_est) / (n_grad + s_grad);
                let h_est = (e_grad * w_est + w_grad * e_est) / (e_grad + w_grad);
                rgb[base_c + indx] = rgb1 + mixf(v_est, h_est, clip01(disc));
            }
            col += 2;
        }
    }

    // Valid-rect writeback (`:398-407`). Degenerate tiles (a partial edge
    // narrower than the margins) own an empty rect, like the C loop that
    // starts past its end.
    let last_v = last_v.max(first_v);
    let last_h = last_h.max(first_h);
    for row in first_v..last_v {
        for col in first_h..last_h {
            let idx = (row - row_start) * TILE + col - col_start;
            let o_idx = ((row - out_top) * width + col) * 4;
            out[o_idx] = scaler * rgb[idx].max(0.0);
            out[o_idx + 1] = scaler * rgb[TILE * TILE + idx].max(0.0);
            out[o_idx + 2] = scaler * rgb[2 * TILE * TILE + idx].max(0.0);
            out[o_idx + 3] = 0.0;
        }
    }
}

/// RCD demosaic driver, verbatim `rcd_demosaic` (`rcd.c:122-396`): the PPG
/// pre-pass first (it owns the border the tiles discard), then one tile
/// per 92 valid pixels. Bands (tile rows) run in parallel over disjoint
/// output row ranges; tiles inside a band run serially, sharing one
/// scratch set. Each band's slice is carved out up front, so the
/// parallelism is disjoint by construction.
#[allow(clippy::indexing_slicing)]
// Band bounds index a vector the driver just filled; tile math is RCD's own.
pub(crate) fn rcd_demosaic(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    scaler: f32,
) {
    demosaic_ppg(out, input, width, height, filters, BORDER);
    if width < 2 * BORDER || height < 2 * BORDER {
        return;
    }
    let revscaler = 1.0 / scaler;
    // Upstream divides `(n - 21) / 92` in signed ints (C truncation gives 0
    // at exactly 20 pixels, one tile); saturating unsigned math matches on
    // every size past the gate above.
    let num_vertical = 1 + height.saturating_sub(2 * BORDER + 1) / TILEVALID;
    let num_horizontal = 1 + width.saturating_sub(2 * BORDER + 1) / TILEVALID;

    // Band boundaries: band `v` owns output rows `bounds[v]..bounds[v+1]`.
    // Bands meet at the valid-rect seams (`v*92 + 102` both sides); the top
    // and bottom margin rows ride the edge bands untouched (PPG owns them).
    let mut bounds = Vec::with_capacity(num_vertical + 1);
    bounds.push(0);
    for tv in 0..num_vertical {
        let row_start = tv * TILEVALID;
        let row_end = (row_start + TILE).min(height);
        let last_v = row_end - if tv + 1 == num_vertical { MARGIN } else { BORDER };
        bounds.push(if tv + 1 == num_vertical { height } else { last_v });
    }
    // Carve disjoint slices up front; bands then run in parallel.
    let mut slices: Vec<(usize, &mut [f32])> = Vec::with_capacity(num_vertical);
    let mut rest: &mut [f32] = out;
    for tv in 0..num_vertical {
        let rows = bounds[tv + 1] - bounds[tv];
        let (band, tail) = rest.split_at_mut(rows * width * 4);
        slices.push((bounds[tv], band));
        rest = tail;
    }
    slices.into_par_iter().enumerate().for_each(|(tv, (top, band))| {
        let row_start = tv * TILEVALID;
        let row_end = (row_start + TILE).min(height);
        let first_v = row_start + if tv == 0 { MARGIN } else { BORDER };
        let last_v = row_end - if tv + 1 == num_vertical { MARGIN } else { BORDER };
        let mut scratch = RcdScratch::fresh();
        for th in 0..num_horizontal {
            let col_start = th * TILEVALID;
            let col_end = (col_start + TILE).min(width);
            let first_h = col_start + if th == 0 { MARGIN } else { BORDER };
            let last_h = col_end - if th + 1 == num_horizontal { MARGIN } else { BORDER };
            rcd_tile(
                &mut scratch,
                band,
                top,
                input,
                width,
                row_start,
                col_start,
                row_end,
                col_end,
                first_v,
                last_v,
                first_h,
                last_h,
                filters,
                scaler,
                revscaler,
            );
        }
    });
}

/// Passthrough monochrome, verbatim `passthrough_monochrome`
/// (`passthrough.c:20-37`): every lane copies the photosite, alpha reads 0.
/// Rows are independent; row-parallel.
#[allow(clippy::indexing_slicing)]
// `r`/`c` stay in range by loop bounds; the 4-lane write is exact.
pub(crate) fn passthrough_monochrome(out: &mut [f32], input: &[f32], width: usize, height: usize) {
    if width == 0 || height == 0 {
        return;
    }
    out.par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(r, row)| {
            for c in 0..width {
                let v = input[r * width + c];
                row[c * 4] = v;
                row[c * 4 + 1] = v;
                row[c * 4 + 2] = v;
                row[c * 4 + 3] = 0.0;
            }
        });
}

/// Photosite color on Bayer, verbatim `passthrough_color`
/// (`passthrough.c:39-59`) with `fcol` on a Bayer word: the photosite
/// value lands on its own channel, the rest read 0. Rows are independent;
/// row-parallel.
#[allow(clippy::indexing_slicing)]
// Same bounds as the monochrome leg; `ch` stays below 4 (Bayer words here
// never hold the G2 nibble — see the filters builder).
pub(crate) fn passthrough_color_bayer(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
) {
    if width == 0 || height == 0 {
        return;
    }
    out.par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(r, row)| {
            for c in 0..width {
                let v = input[r * width + c];
                let ch = fc(r, c, filters);
                row[c * 4] = 0.0;
                row[c * 4 + 1] = 0.0;
                row[c * 4 + 2] = 0.0;
                row[c * 4 + 3] = 0.0;
                row[c * 4 + ch] = v;
            }
        });
}

/// Photosite color on X-Trans: same shape, the channel comes from the
/// (origin-shifted) 6x6 table, verbatim `FCNxtrans` (`imageop_math.h`
/// `:203-215`; `+600` is a multiple of 6, so plain remainders match).
#[allow(clippy::indexing_slicing)]
// Same bounds as above; table cells stay below 3 by construction.
pub(crate) fn passthrough_color_xtrans(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    table: [[u8; 6]; 6],
) {
    if width == 0 || height == 0 {
        return;
    }
    out.par_chunks_mut(width * 4)
        .enumerate()
        .for_each(|(r, row)| {
            for c in 0..width {
                let v = input[r * width + c];
                let ch = table[r % 6][c % 6] as usize;
                row[c * 4] = 0.0;
                row[c * 4 + 1] = 0.0;
                row[c * 4 + 2] = 0.0;
                row[c * 4 + 3] = 0.0;
                row[c * 4 + ch] = v;
            }
        });
}

/// Local green equilibration, verbatim `green_equilibration_lavg`
/// (`basics.c:149-197`). The `(oj, oi)` search walks the same three
/// probes (both stay within `{2, 3}`: the third probe can only undo the
/// first). Rows are independent (reads come from `input`); row-parallel.
#[allow(clippy::indexing_slicing)]
// `oj`/`oi` stay in `{2, 3}`, so every `±2` read lands in range on the
// `2..n-2` loops.
pub(crate) fn green_equilibration_lavg(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    threshold: f32,
) {
    let (mut oj, mut oi) = (2usize, 2usize);
    if fc(oj, oi, filters) != 1 {
        oj += 1;
    }
    if fc(oj, oi, filters) != 1 {
        oi += 1;
    }
    if fc(oj, oi, filters) != 1 {
        oj -= 1;
    }
    out.copy_from_slice(input);
    if width == 0 || height == 0 {
        return;
    }
    out.par_chunks_mut(width)
        .enumerate()
        .for_each(|(j, row)| {
            if j < oj || j + 2 >= height || !(j - oj).is_multiple_of(2) {
                return;
            }
            let mut i = oi;
            while i + 2 < width {
                let o11 = input[(j - 1) * width + i - 1];
                let o12 = input[(j - 1) * width + i + 1];
                let o13 = input[(j + 1) * width + i - 1];
                let o14 = input[(j + 1) * width + i + 1];
                let o21 = input[(j - 2) * width + i];
                let o22 = input[(j + 2) * width + i];
                let o23 = input[j * width + i - 2];
                let o24 = input[j * width + i + 2];
                let m1 = (o11 + o12 + o13 + o14) / 4.0;
                let m2 = (o21 + o22 + o23 + o24) / 4.0;
                if m2 > 0.0 && m1 > 0.0 && m1 / m2 < 2.0 {
                    let c1 = ((o11 - o12).abs()
                        + (o11 - o13).abs()
                        + (o11 - o14).abs()
                        + (o12 - o13).abs()
                        + (o13 - o14).abs()
                        + (o12 - o14).abs())
                        / 6.0;
                    let c2 = ((o21 - o22).abs()
                        + (o21 - o23).abs()
                        + (o21 - o24).abs()
                        + (o22 - o23).abs()
                        + (o23 - o24).abs()
                        + (o22 - o24).abs())
                        / 6.0;
                    if input[j * width + i] < 0.95 && c1 < threshold && c2 < threshold {
                        row[i] = (input[j * width + i] * m1 / m2).max(0.0);
                    }
                }
                i += 2;
            }
        });
}

/// Full-average green equilibration, verbatim `green_equilibration_favg`
/// (`basics.c:199-234`). The two sums accumulate in `f64` in loop order
/// (a parallel reduction would reorder them); only the ratio multiply
/// below runs row-parallel.
#[allow(clippy::indexing_slicing)]
// Sum loops mirror the C bounds exactly; `i + g2` stays in range because
// the start and the bound move together (see below).
pub(crate) fn green_equilibration_favg(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
) {
    let oj = 0usize;
    let mut oi = 0usize;
    if fc(oj, oi, filters) & 1 != 1 {
        oi += 1;
    }
    // `+1` when `oi == 0`, `-1` when `oi == 1`: the bound below moves
    // with it, so `i + g2` never leaves the row.
    let g2: i32 = if oi == 0 { 1 } else { -1 };
    out.copy_from_slice(input);
    if width == 0 || height == 0 {
        return;
    }
    let mut sum1 = 0.0f64;
    let mut sum2 = 0.0f64;
    let end = if g2 == 1 {
        width.saturating_sub(2)
    } else {
        width
    };
    for j in (oj..height.saturating_sub(1)).step_by(2) {
        let mut i = oi;
        while i < end {
            sum1 += f64::from(input[j * width + i]);
            let gi = if g2 == 1 { i + 1 } else { i - 1 };
            sum2 += f64::from(input[(j + 1) * width + gi]);
            i += 2;
        }
    }
    if sum1 <= 0.0 || sum2 <= 0.0 {
        return;
    }
    #[expect(clippy::cast_possible_truncation)]
    // The C `(float)(sum2 / sum1)` rounds once, like this cast.
    let gr_ratio = (sum2 / sum1) as f32;
    out.par_chunks_mut(width)
        .enumerate()
        .for_each(|(j, row)| {
            if j < oj || j >= height.saturating_sub(1) || !(j - oj).is_multiple_of(2) {
                return;
            }
            let mut i = oi;
            while i < end {
                row[i] = (input[j * width + i] * gr_ratio).max(0.0);
                i += 2;
            }
        });
}

/// Color smoothing, verbatim `color_smoothing` (`basics.c:91-146`): per
/// pass and channel (red, blue), stash the channel into lane 3, then a
/// 3x3 median of the channel-minus-green differences. Serial, like the
/// no-OpenMP oracle (rows only read pre-pass lanes, so they are
/// independent, but serial needs no aliasing dance for the neighbor
/// reads and smoothing never dominates runtime).
#[allow(clippy::indexing_slicing)]
// Copy and median loops mirror the C bounds; the 9-tap reads stay one
// pixel inside every edge.
pub(crate) fn color_smoothing(out: &mut [f32], width: usize, height: usize, passes: i32) {
    let width4 = 4 * width;
    for _ in 0..passes.max(0) {
        for c in (0..3).step_by(2) {
            for px in 0..out.len() / 4 {
                let base = px * 4;
                let v = out[base + c];
                out[base + 3] = v;
            }
            for j in 1..height.saturating_sub(1) {
                for i in 1..width.saturating_sub(1) {
                    let top = (j - 1) * width4;
                    let mid = j * width4;
                    let bot = (j + 1) * width4;
                    let left = (i - 1) * 4;
                    let center = i * 4;
                    let right = (i + 1) * 4;
                    let mut med = [
                        out[top + left + 3] - out[top + left + 1],
                        out[top + center + 3] - out[top + center + 1],
                        out[top + right + 3] - out[top + right + 1],
                        out[mid + left + 3] - out[mid + left + 1],
                        out[mid + center + 3] - out[mid + center + 1],
                        out[mid + right + 3] - out[mid + right + 1],
                        out[bot + left + 3] - out[bot + left + 1],
                        out[bot + center + 3] - out[bot + center + 1],
                        out[bot + right + 3] - out[bot + right + 1],
                    ];
                    // Optimal 9-element median search, swap order verbatim.
                    let swap = |med: &mut [f32; 9], a: usize, b: usize| {
                        if med[a] > med[b] {
                            med.swap(a, b);
                        }
                    };
                    swap(&mut med, 1, 2);
                    swap(&mut med, 4, 5);
                    swap(&mut med, 7, 8);
                    swap(&mut med, 0, 1);
                    swap(&mut med, 3, 4);
                    swap(&mut med, 6, 7);
                    swap(&mut med, 1, 2);
                    swap(&mut med, 4, 5);
                    swap(&mut med, 7, 8);
                    swap(&mut med, 0, 3);
                    swap(&mut med, 5, 8);
                    swap(&mut med, 4, 7);
                    swap(&mut med, 3, 6);
                    swap(&mut med, 1, 4);
                    swap(&mut med, 2, 5);
                    swap(&mut med, 4, 7);
                    swap(&mut med, 4, 2);
                    swap(&mut med, 6, 4);
                    swap(&mut med, 4, 2);
                    let base = j * width4 + i * 4;
                    out[base + c] = (med[4] + out[base + 1]).max(0.0);
                }
            }
        }
    }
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
