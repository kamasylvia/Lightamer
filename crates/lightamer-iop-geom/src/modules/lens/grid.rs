// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/lens.cc @ 932be3daa
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-04 transcribed to Rust (the lensfun
// sampling grids; the OpenCL upload leg is not transcribed).
//! Lensfun sampling grids for `lens`: sparse lensfun values, bilinear rows.
//!
//! Upstream anchors (`src/iop/lens.cc` @ `932be3daa`): the four grid
//! defines plus `_lens_grid_eval/_lens_coords_finite/_lens_grid_build/
//! _lens_grid_row/_lens_grids` (`:1104-1394`). The cache is gone: every
//! `process` rebuilds fresh, which is the single-round behavior the oracle
//! computes. `buffer` is always false (the CPU leg): step-1 grids carry no
//! data and rows evaluate through the shared modifier.
use std::ffi::c_int;

use lightamer_iop_traits::{PipeError, Roi};
use lightamer_lensfun::ffi::{
    LF_MODIFY_DISTORTION, LF_MODIFY_GEOMETRY, LF_MODIFY_SCALE, LF_MODIFY_TCA, LF_MODIFY_VIGNETTING,
};
use lightamer_lensfun::Modifier;
/// Sample every step-th pixel (`LENS_GRID_STEP`).
const GRID_STEP: i32 = 8;
/// Coordinate tolerance (`LENS_GRID_TOL_COORD`).
const TOL_COORD: f32 = 0.01;
/// Vignetting tolerance (`LENS_GRID_TOL_VIG`).
const TOL_VIG: f32 = 1e-4;
/// Accepted lensfun self-noise (`LENS_GRID_NOISE_COORD`).
const NOISE_COORD: f32 = 0.05;

/// Legs that need the coordinate grid.
const COORD_BITS: c_int = LF_MODIFY_TCA | LF_MODIFY_DISTORTION | LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE;

/// `mixf` (`mixf.inc` verbatim, early returns included: the `a == 1` arm
/// is observable, fused multiply-add is not a substitute for it).
fn mixf(x: f32, y: f32, a: f32) -> f32 {
    if a == 0.0 {
        return x;
    }
    if a == 1.0 {
        return y;
    }
    (y - x).mul_add(a, x)
}

/// 16-byte-aligned f32 scratch for lensfun's vector legs (the seat's
/// `check_aligned` gate refuses anything else): over-allocates four floats
/// and rounds the start forward, like the seat's probe buffers.
pub struct AlignedF32 {
    /// Backing store (four spare floats past the window).
    buf: Vec<f32>,
    /// Window start (16-byte aligned).
    start: usize,
    /// Window length in floats.
    len: usize,
}

/// One pixel's worth of 16-byte-aligned scratch: lensfun refuses the
/// `&mut out[6..]` window a row loop would hand it (24 bytes off).
#[repr(C, align(16))]
struct Aligned6([f32; 6]);

impl AlignedF32 {
    /// Allocates an aligned window of `len` floats.
    #[must_use]
    pub fn new(len: usize) -> Self {
        let buf = vec![0.0f32; len + 4];
        let off = (16 - (buf.as_ptr() as usize) % 16) % 16 / 4;
        Self {
            buf,
            start: off,
            len,
        }
    }

    /// Borrows the aligned window mutably.
    pub fn as_mut_slice(&mut self) -> &mut [f32] {
        let (start, len) = (self.start, self.len);
        &mut self.buf[start..start + len]
    }
}

/// One sampling grid (`dt_iop_lens_grid_t`): `data` is [`None`] exactly for
/// step-1 grids (no data is kept; rows evaluate through the modifier).
#[derive(Debug)]
pub struct Grid {
    /// Grid values (`gwidth * gheight * stride`), or [`None`] at step 1.
    pub data: Option<Vec<f32>>,
    /// Sampling step (8, 4, 2, or 1).
    pub step: i32,
    /// Floats per point (6 coordinates, 4 vignetting).
    pub stride: usize,
    /// Pixel of the first point.
    pub x0: i32,
    /// Pixel of the first point.
    pub y0: i32,
    /// Points across/down.
    pub gwidth: i32,
    /// Points down. Rows never index past the build by construction, so
    /// nothing reads this; it mirrors the C struct.
    #[allow(dead_code)]
    pub gheight: i32,
}

/// Both grids of one run ([`None`] = step 0: the leg is off).
#[derive(Debug, Default)]
pub struct Grids {
    /// Coordinate grid (distortion/TCA/geometry/scale legs).
    pub coords: Option<Grid>,
    /// Vignetting-factor grid.
    pub vig: Option<Grid>,
}

/// `_lens_grid_eval`: lensfun's values for `n` pixels of a row, `stride`
/// floats each. lensfun is asked one pixel at a time into an aligned
/// scratch: its whole-row call drifts by up to ~0.3 px (and differs
/// bitwise), and `&mut out[6..]` is 24 bytes off, which the seat's
/// alignment gate refuses.
fn eval(
    modifier: &Modifier<'_>,
    vig: bool,
    x: i32,
    y: i32,
    n: i32,
    out: &mut [f32],
) -> Result<(), PipeError> {
    let map = |err| PipeError::Backend(format!("lens grid eval failed: {err}"));
    if vig {
        modifier
            .sample_vignetting(x as f32, y as f32, n as u32, out)
            .map_err(map)
    } else {
        let len = (n as usize) * 6;
        assert!(out.len() >= len, "lens grid eval needs {len} floats");
        let mut pixel = Aligned6([0.0; 6]);
        for k in 0..n {
            modifier
                .apply_subpixel_geometry((x + k) as f32, y as f32, 1, 1, &mut pixel.0)
                .map_err(map)?;
            let off = (k as usize) * 6;
            out[off..off + 6].copy_from_slice(&pixel.0);
        }
        Ok(())
    }
}

/// `_lens_coords_finite`: every coordinate at one pixel is finite.
fn coords_finite(modifier: &Modifier<'_>, x: i32, y: i32) -> Result<bool, PipeError> {
    let mut probe = AlignedF32::new(6);
    eval(modifier, false, x, y, 1, probe.as_mut_slice())?;
    Ok(probe.as_mut_slice().iter().all(|v| v.is_finite()))
}

/// `_lens_grid_build` with `buffer` false, serial: the oracle's `DT_OMP_FOR`
/// stubs are empty, so its fill and error loops run in this same order.
///
/// # Errors
///
/// [`PipeError::Backend`] when the grid does not fit memory or a lensfun
/// evaluation fails.
#[allow(clippy::too_many_lines)]
// One transcribed function; splitting would hide the port diff.
fn build(
    modifier: &Modifier<'_>,
    vig: bool,
    x0: i32,
    y0: i32,
    width: i32,
    height: i32,
) -> Result<Grid, PipeError> {
    let stride: usize = if vig { 4 } else { 6 };
    let count: usize = if vig { 3 } else { 6 };
    let tol = if vig { TOL_VIG } else { TOL_COORD };
    let noise_max = if vig { TOL_VIG } else { NOISE_COORD };
    let mut prev_err = f32::INFINITY;
    let mut step = GRID_STEP;
    loop {
        // One more point than needed in each direction, so that the last
        // pixels interpolate rather than extrapolate. An even row length
        // keeps the rows 16-byte aligned, which lensfun's SSE code requires.
        let gw = ((width - 1) / step + 3) & !1;
        let gh = (height - 1) / step + 2;
        if step == 1 {
            return Ok(Grid {
                data: None,
                step,
                stride,
                x0,
                y0,
                gwidth: gw,
                gheight: gh,
            });
        }
        // Where lensfun can't map a pixel, it's usually at the edge of the
        // image, so check the edge before filling the whole grid.
        if !vig {
            let x1 = x0 + (gw - 1) * step;
            let y1 = y0 + (gh - 1) * step;
            let mut edge_finite = true;
            for i in 0..gw {
                if !edge_finite {
                    break;
                }
                edge_finite = coords_finite(modifier, x0 + i * step, y0)?
                    && coords_finite(modifier, x0 + i * step, y1)?;
            }
            for j in 0..gh {
                if !edge_finite {
                    break;
                }
                edge_finite = coords_finite(modifier, x0, y0 + j * step)?
                    && coords_finite(modifier, x1, y0 + j * step)?;
            }
            if !edge_finite {
                // Upstream assigns 2 and the `for` halves to 1.
                step = 1;
                continue;
            }
        }
        let cells = gw as u64 * gh as u64 * stride as u64;
        let cells = usize::try_from(cells)
            .map_err(|_| PipeError::Backend("lens grid too large".to_owned()))?;
        let mut data = Vec::new();
        data.try_reserve_exact(cells)
            .map_err(|_| PipeError::Backend("lens grid too large".to_owned()))?;
        data.resize(cells, 0.0);
        let mut finite = true;
        let mut cell = AlignedF32::new(stride);
        for j in 0..gh {
            let row = &mut data[j as usize * gw as usize * stride..][..gw as usize * stride];
            for i in 0..gw {
                let slot = &mut row[i as usize * stride..][..stride];
                eval(
                    modifier,
                    vig,
                    x0 + i * step,
                    y0 + j * step,
                    1,
                    cell.as_mut_slice(),
                )?;
                slot.copy_from_slice(&cell.as_mut_slice()[..stride]);
                for n in 0..count {
                    finite = finite && slot[n].is_finite();
                }
            }
        }
        // Non-finite coordinates mark pixels lensfun can't map, and
        // interpolating would spread them over whole cells.
        if !finite {
            // Upstream assigns 2 and the `for` halves to 1.
            step = 1;
            continue;
        }
        let mut err = 0.0f32;
        let mut probe = AlignedF32::new(6);
        let mut j = 0;
        while j < gh - 1 {
            let mut i = 0;
            while i < gw - 1 {
                eval(
                    modifier,
                    vig,
                    x0 + i * step + step / 2,
                    y0 + j * step + step / 2,
                    1,
                    probe.as_mut_slice(),
                )?;
                let exact = probe.as_mut_slice();
                let base = (j as usize * gw as usize + i as usize) * stride;
                let row_len = gw as usize * stride;
                for n in 0..count {
                    let mid = 0.25
                        * (data[base + n]
                            + data[base + stride + n]
                            + data[base + row_len + n]
                            + data[base + row_len + stride + n]);
                    let e = (mid - exact[n]).abs();
                    err = if e.is_finite() { err.max(e) } else { f32::INFINITY };
                }
                i += 4;
            }
            j += 4;
        }
        // Halving the step quarters the error of a smooth field. When it
        // doesn't even halve, the error is noise in lensfun's own values.
        // Its per-pixel values carry the same noise, so the grid is kept
        // unless the noise is large.
        let noise = err > 0.5 * prev_err;
        if err > tol && !(noise && err <= noise_max) {
            drop(data);
            // The `for` halves after every retry (2 lands on 1 next round).
            if noise {
                step = 1;
            } else {
                step /= 2;
            }
            prev_err = err;
            continue;
        }
        return Ok(Grid {
            data: Some(data),
            step,
            stride,
            x0,
            y0,
            gwidth: gw,
            gheight: gh,
        });
    }
}

/// `_lens_grid_row`: row `y` of the grid, relative to its origin,
/// interpolated to `width` pixels of `stride` floats. `row` must be
/// 16-byte aligned (step-1 rows evaluate through lensfun directly).
///
/// # Errors
///
/// [`PipeError::Backend`] when a step-1 row evaluation fails;
/// [`PipeError::RoiMismatch`] when `row` is short for the interpolated run.
pub fn row(
    grid: &Grid,
    modifier: &Modifier<'_>,
    y: i32,
    width: i32,
    row: &mut [f32],
) -> Result<(), PipeError> {
    let step = grid.step;
    let stride = grid.stride;
    let Some(data) = grid.data.as_ref() else {
        return eval(modifier, stride == 4, grid.x0, grid.y0 + y, width, row);
    };
    if row.len() < width as usize * stride {
        return Err(PipeError::RoiMismatch("lens grid row is short".to_owned()));
    }
    if step == 1 {
        // Unreachable with `buffer` false (step-1 grids carry no data);
        // kept so the port reads against the C arm for arm.
        row[..width as usize * stride]
            .copy_from_slice(&data[y as usize * grid.gwidth as usize * stride..][..width as usize * stride]);
        return Ok(());
    }
    let j = y / step;
    let ty = (y - j * step) as f32 / step as f32;
    let g0 = &data[j as usize * grid.gwidth as usize * stride..];
    let g1 = &g0[grid.gwidth as usize * stride..];
    let mut tx = [0.0f32; GRID_STEP as usize];
    for (k, slot) in tx.iter_mut().enumerate().take(step as usize) {
        *slot = k as f32 / step as f32;
    }
    let mut x0 = 0;
    let mut i = 0usize;
    while x0 < width {
        let mut left = [0.0f32; 6];
        let mut right = [0.0f32; 6];
        for n in 0..stride {
            left[n] = mixf(g0[i * stride + n], g1[i * stride + n], ty);
            right[n] = mixf(g0[(i + 1) * stride + n], g1[(i + 1) * stride + n], ty);
        }
        let n_x = step.min(width - x0);
        let out = &mut row[x0 as usize * stride..][..n_x as usize * stride];
        for (k, pixel) in out.chunks_exact_mut(stride).enumerate() {
            for n in 0..stride {
                pixel[n] = mixf(left[n], right[n], tx[k]);
            }
        }
        x0 += step;
        i += 1;
    }
    Ok(())
}

/// `_lens_grids` for one CPU run: the coordinate grid over `roi_out` and,
/// when the vignetting leg is armed, the factor grid over the vignetting
/// region (output in reverse mode, input otherwise).
///
/// # Errors
///
/// [`PipeError::Backend`] when a grid cannot be built.
pub fn build_grids(
    modifier: &Modifier<'_>,
    modflags: c_int,
    roi_in: &Roi,
    roi_out: &Roi,
    inverse: bool,
) -> Result<Grids, PipeError> {
    let mut grids = Grids::default();
    if modflags & COORD_BITS != 0 {
        grids.coords = Some(build(
            modifier,
            false,
            roi_out.x,
            roi_out.y,
            roi_out.width,
            roi_out.height,
        )?);
    }
    if modflags & LF_MODIFY_VIGNETTING != 0 {
        let vroi = if inverse { roi_out } else { roi_in };
        grids.vig = Some(build(
            modifier,
            true,
            vroi.x,
            vroi.y,
            vroi.width,
            vroi.height,
        )?);
    }
    Ok(grids)
}
