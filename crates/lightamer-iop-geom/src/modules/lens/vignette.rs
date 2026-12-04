// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/lens.cc @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-04 transcribed to Rust (the manual
// vignette spline and its preprocessing pass).
//! Manual vignette for `lens`: the 512-tap spline and its preprocess.
//!
//! Upstream anchors (`src/iop/lens.cc` @ `0217b5f1d5`):
//! `_init_vignette_spline`/`_calc_vignette_spline`/`_preprocess_vignette`
//! (`:2240-2305`).

use lightamer_iop_traits::{PipeError, Roi};
use rayon::prelude::*;

/// Spline taps (`VIGSPLINES`).
pub const VIGSPLINES: usize = 512;

/// `_init_vignette_spline`: the RawTherapee-idea curve in `f64`, narrowed
/// per tap. Both sides call the system `tanh` (same machine, same libm).
#[must_use]
pub fn init_spline(v_radius: f32, v_steepness: f32) -> [f32; VIGSPLINES] {
    let mut out = [0.0f32; VIGSPLINES];
    for (i, slot) in out.iter_mut().enumerate() {
        let radius = i as f64 / (VIGSPLINES - 1) as f64;
        let v = f64::from(v_steepness);
        let b = 1.0 + f64::from(v_radius) * 10.0;
        let mul = -v / b.tanh();
        *slot = (v + mul * (b * (1.0 - radius)).tanh()) as f32;
    }
    out
}

/// `_calc_vignette_spline`: linear interpolation between taps (`fmaf`
/// fused, like the C).
#[must_use]
pub fn calc_spline(radius: f32, spline: &[f32; VIGSPLINES]) -> f32 {
    if radius >= 1.0 {
        return spline[VIGSPLINES - 1];
    }
    let r = radius * (VIGSPLINES - 1) as f32;
    let frac = r - r.trunc();
    let i = r as usize;
    let p0 = spline[i];
    (spline[i + 1] - p0).mul_add(frac, p0)
}

/// `_preprocess_vignette` without the mask leg (`mask` is always false:
/// the engine has no vignette-mask display): multiplies the RGB lanes by
/// `1 + strength * spline(radius)`, copying alpha. Rows are disjoint, so
/// the parallel loop equals the serial one bit for bit.
///
/// # Errors
///
/// [`PipeError::RoiMismatch`] for a non-positive extent or buffers short
/// for the region.
pub fn preprocess(
    data: &[f32],
    out: &mut [f32],
    roi: &Roi,
    full_w: u32,
    full_h: u32,
    v_strength: f32,
    spline: &[f32; VIGSPLINES],
) -> Result<(), PipeError> {
    if roi.width < 1 || roi.height < 1 {
        return Err(PipeError::RoiMismatch("lens vignette needs a positive roi".to_owned()));
    }
    let (w, h) = (roi.width as usize, roi.height as usize);
    let need = w * h * 4;
    if data.len() < need || out.len() < need {
        return Err(PipeError::RoiMismatch(format!(
            "lens vignette needs {need} floats, holds {}/{}",
            data.len(),
            out.len()
        )));
    }
    let w2 = 0.5 * roi.scale * full_w as f32;
    let h2 = 0.5 * roi.scale * full_h as f32;
    let inv_maxr = 1.0 / w2.hypot(h2);
    let strength = 2.0 * v_strength;
    let (x0, y0) = (roi.x, roi.y);
    // Over-long buffers render exactly the region (upstream sizes them
    // exactly; the tail stays untouched either way).
    let (data, out) = (&data[..need], &mut out[..need]);
    data.par_chunks_exact(w * 4)
        .zip(out.par_chunks_exact_mut(w * 4))
        .enumerate()
        .for_each(|(row, (irow, orow))| {
            let y = y0 + row as i32;
            for col in 0..w {
                let x = x0 + col as i32;
                let dx = (x as f32) - w2;
                let dy = (y as f32) - h2;
                let radius = dx.hypot(dy) * inv_maxr;
                let gated = strength * calc_spline(radius, spline);
                // `MAX(0.0f, …)`: the glib ternary, verbatim.
                let val = if gated > 0.0 { gated } else { 0.0 };
                let base = col * 4;
                orow[base] = (1.0 + val) * irow[base];
                orow[base + 1] = (1.0 + val) * irow[base + 1];
                orow[base + 2] = (1.0 + val) * irow[base + 2];
                orow[base + 3] = irow[base + 3];
            }
        });
    Ok(())
}
