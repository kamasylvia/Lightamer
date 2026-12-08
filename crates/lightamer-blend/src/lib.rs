// SPDX-License-Identifier: GPL-3.0-or-later
//! Uniform-opacity normal blending over full frames (B14-0).
//!
//! Upstream counterpart: `dt_develop_blend_process`'s uniform leg
//! (`src/develop/blend.c:1104-1110`, mask filled with `opacity / 100`) feeding the
//! per-space `_blend_normal_unbounded` row functions
//! (`src/develop/blends/blendif_rgb_hsl.c:387-403`,
//! `src/develop/blends/blendif_lab.c:371-394`).
//! Only the uniform (whole-frame, single opacity) case lives here; shaped,
//! parametric, and raster masks arrive with B14-1.
//!
//! # Why f32 on the wire
//!
//! Opacity travels as `f32`: the blend math, the C probes, and the pixel
//! planes are all `float`. The one `f64` (command JSON) → `f32` narrowing
//! happens inside [`BlendSettings::checked`], after the range check, so no
//! caller converts on its own.
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use lightamer_iop_traits::{BLEND_OPACITY_MAX, BLEND_OPACITY_MIN};
use serde::{Deserialize, Serialize};

/// Uniform blend settings: whole-frame opacity in percent, darktable's unit.
///
/// `None` at the instance/node level means no blending at all (upstream's
/// `mask_mode == DEVELOP_MASK_DISABLED` short-circuit); `Some` with no mask
/// (B14-1 adds the mask field) means uniform blending.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlendSettings {
    /// Opacity in percent, 0–100 inclusive. Validated at construction.
    pub opacity: f32,
}

impl BlendSettings {
    /// Builds validated settings from a command-level number.
    ///
    /// # Errors
    ///
    /// [`BlendError::OpacityOutOfRange`] for a non-finite value or anything
    /// outside 0–100. Values are never silently clamped: upstream clamps with
    /// `CLIP(opacity / 100)` (`blend.c:1083`), we refuse instead (report §Q5).
    pub fn checked(opacity: f64) -> Result<Self, BlendError> {
        if !opacity.is_finite()
            || opacity < f64::from(BLEND_OPACITY_MIN)
            || opacity > f64::from(BLEND_OPACITY_MAX)
        {
            return Err(BlendError::OpacityOutOfRange);
        }
        // Range-checked above, so the narrowing only drops f64 decimal dust
        // the f32 math never observes.
        #[expect(clippy::cast_possible_truncation)]
        let narrowed = opacity as f32;
        Ok(Self { opacity: narrowed })
    }

    /// Opacity as a 0–1 factor. Exact for validated inputs by construction.
    #[must_use]
    pub fn factor(&self) -> f32 {
        self.opacity / 100.0
    }
}

/// What uniform blending refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendError {
    /// Opacity outside 0–100, or non-finite.
    OpacityOutOfRange,
    /// Input and output faces differ in length, or the shared length is not
    /// a whole number of four-channel pixels.
    ShapeMismatch,
}

impl std::fmt::Display for BlendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlendError::OpacityOutOfRange => write!(f, "opacity is outside 0-100"),
            BlendError::ShapeMismatch => {
                write!(f, "blend planes are not equal four-channel frames")
            }
        }
    }
}

impl std::error::Error for BlendError {}

/// Four-channel pixel as an array: the only shape the row loops destructure.
type Pixel = [f32; 4];

/// Channels per pixel, matching [`Pixel`].
const CHANNELS: usize = 4;

fn check_planes(a: &[f32], out: &[f32], opacity: f32) -> Result<f32, BlendError> {
    if !opacity.is_finite() || opacity < BLEND_OPACITY_MIN || opacity > BLEND_OPACITY_MAX {
        return Err(BlendError::OpacityOutOfRange);
    }
    if a.len() != out.len() || !a.len().is_multiple_of(CHANNELS) {
        return Err(BlendError::ShapeMismatch);
    }
    Ok(opacity / 100.0)
}

/// Uniform normal blend in display RGB, in place:
/// `out = a * (1 - m) + out * m`, `out[3] = m`.
///
/// Verbatim of `_blend_normal_unbounded`
/// (`src/develop/blends/blendif_rgb_hsl.c:387-403`): no clamping, no
/// simplification, the fourth channel overwritten with the mask value.
/// `a` is the module's input face, `out` its output face on entry.
/// In place because the render already owns both full-frame buffers; a
/// three-slice form would spend a second full frame per blended node.
/// Per-pixel op order matches the upstream row function exactly, so the
/// oracle gate compares this directly against the C probe.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_rgb(a: &[f32], out: &mut [f32], opacity: f32) -> Result<(), BlendError> {
    let m = check_planes(a, out, opacity)?;
    let inv = 1.0 - m;
    // `check_planes` holds equal lengths that are whole pixels, so the
    // remainders below are empty and the zipped heads cover every lane.
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for (pa, po) in a_pixels.iter().zip(out_pixels.iter_mut()) {
        let [a0, a1, a2, _] = *pa;
        let [b0, b1, b2, _] = *po;
        *po = [a0 * inv + b0 * m, a1 * inv + b1 * m, a2 * inv + b2 * m, m];
    }
    Ok(())
}

/// Per-channel Lab scales, upstream `_blend_Lab_scale` values verbatim.
const LAB_SCALE: Pixel = [1.0 / 100.0, 1.0 / 128.0, 1.0 / 128.0, 1.0];
/// Per-channel Lab rescales, upstream `_blend_Lab_rescale` values verbatim.
const LAB_RESCALE: Pixel = [100.0, 128.0, 128.0, 1.0];

fn scale_pixel(px: Pixel, scale: Pixel) -> Pixel {
    let [x0, x1, x2, x3] = px;
    let [s0, s1, s2, s3] = scale;
    [x0 * s0, x1 * s1, x2 * s2, x3 * s3]
}

/// Uniform normal blend in Lab, in place: scale → lerp → rescale, `out[3] = m`.
///
/// Verbatim of `_blend_normal_unbounded`
/// (`src/develop/blends/blendif_lab.c:371-394`) with `_blend_Lab_scale`
/// / `_blend_Lab_rescale` (`:327-341`): the round trip is f32 both ways, so
/// Lab blending is not the same as lerping Lab directly. Same face contract
/// as [`blend_uniform_rgb`].
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_lab(a: &[f32], out: &mut [f32], opacity: f32) -> Result<(), BlendError> {
    let m = check_planes(a, out, opacity)?;
    let inv = 1.0 - m;
    // Same whole-pixel cover as the RGB twin above.
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for (pa, po) in a_pixels.iter().zip(out_pixels.iter_mut()) {
        let [a0, a1, a2, a3] = scale_pixel(*pa, LAB_SCALE);
        let [b0, b1, b2, b3] = scale_pixel(*po, LAB_SCALE);
        let [n0, n1, n2, _] = scale_pixel(
            [
                a0 * inv + b0 * m,
                a1 * inv + b1 * m,
                a2 * inv + b2 * m,
                a3 * inv + b3 * m,
            ],
            LAB_RESCALE,
        );
        *po = [n0, n1, n2, m];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{BlendError, BlendSettings, blend_uniform_lab, blend_uniform_rgb};

    #[test]
    fn checked_accepts_the_closed_range() {
        assert_eq!(
            BlendSettings::checked(0.0).unwrap().opacity.to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            BlendSettings::checked(100.0).unwrap().opacity.to_bits(),
            100.0f32.to_bits()
        );
        assert_eq!(
            BlendSettings::checked(33.3).unwrap().factor().to_bits(),
            (33.3f32 / 100.0).to_bits()
        );
    }

    #[test]
    fn checked_refuses_without_repair() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.5, 100.5] {
            assert_eq!(
                BlendSettings::checked(bad),
                Err(BlendError::OpacityOutOfRange)
            );
        }
    }

    #[test]
    fn planes_must_match_in_four_channel_steps() {
        let a = [0.0f32; 8];
        let mut out = [0.0f32; 4];
        assert_eq!(
            blend_uniform_rgb(&a, &mut out, 50.0),
            Err(BlendError::ShapeMismatch)
        );
        let b = [0.0f32; 8];
        let mut out = [0.0f32; 8];
        assert_eq!(
            blend_uniform_rgb(&b[..6], &mut out, 50.0),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_uniform_lab(&b, &mut out, f32::NAN),
            Err(BlendError::OpacityOutOfRange)
        );
    }

    #[test]
    fn uniform_endpoints_hold_their_face() {
        // m = 0 keeps the module input face; m = 1 keeps the module output.
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut out = b;
        blend_uniform_rgb(&a, &mut out, 0.0).unwrap();
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0]);
        let mut out = b;
        blend_uniform_rgb(&a, &mut out, 100.0).unwrap();
        assert_eq!(out, [9.0, 8.0, 7.0, 1.0, 1.0, 2.0, 3.0, 1.0]);
    }
}
