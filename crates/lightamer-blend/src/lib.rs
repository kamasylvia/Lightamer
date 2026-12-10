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

mod blendif;
pub mod mask;
mod mask_ffi;
pub mod path;

pub use mask::{CropSpace, IdentitySpace, MaskShapeSettings, MaskSpace, MaskSpec, RoiGeometry};

/// Blend settings: opacity plus an optional drawn mask.
///
/// `None` at the instance/node level means no blending at all (upstream's
/// `mask_mode == DEVELOP_MASK_DISABLED` short-circuit); `Some` with no mask
/// means uniform blending; `Some` with a mask blends per pixel through the
/// rasterized shape group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlendSettings {
    /// Opacity in percent, 0–100 inclusive. Validated at construction.
    pub opacity: f32,
    /// Drawn mask; absent (and a missing key on load) means uniform
    /// blending. Not a module parameter: only the pipe reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<MaskSpec>,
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
        Ok(Self {
            opacity: narrowed,
            mask: None,
        })
    }

    /// Opacity as a 0–1 factor. Exact for validated inputs by construction.
    #[must_use]
    pub fn factor(&self) -> f32 {
        self.opacity / 100.0
    }
}

/// What blending refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendError {
    /// Opacity outside 0–100, or non-finite.
    OpacityOutOfRange,
    /// Input and output faces differ in length, or the shared length is not
    /// a whole number of four-channel pixels (a mask plane must be one value
    /// per pixel).
    ShapeMismatch,
    /// A mask that cannot render: no shapes, a non-finite number, a negative
    /// radius/border, a zero-size circle, a member opacity outside 0..1, or a
    /// parametric member with any channel other than the Lab L input/output
    /// pair (A/B/C/h), a non-zero `channel`, or a non-zero boost.
    MaskInvalid,
}

impl std::fmt::Display for BlendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlendError::OpacityOutOfRange => write!(f, "opacity is outside 0-100"),
            BlendError::ShapeMismatch => {
                write!(f, "blend planes are not equal four-channel frames")
            }
            BlendError::MaskInvalid => write!(f, "mask is not renderable"),
        }
    }
}

impl std::error::Error for BlendError {}

/// Four-channel pixel as an array: the only shape the row loops destructure.
type Pixel = [f32; 4];

/// Channels per pixel, matching [`Pixel`].
const CHANNELS: usize = 4;

fn check_opacity(opacity: f32) -> Result<f32, BlendError> {
    if !opacity.is_finite() || opacity < BLEND_OPACITY_MIN || opacity > BLEND_OPACITY_MAX {
        return Err(BlendError::OpacityOutOfRange);
    }
    Ok(opacity / 100.0)
}

fn check_faces(a: &[f32], out: &[f32]) -> Result<(), BlendError> {
    if a.len() != out.len() || !a.len().is_multiple_of(CHANNELS) {
        return Err(BlendError::ShapeMismatch);
    }
    Ok(())
}

/// One mixed RGB pixel, upstream `_blend_normal_unbounded` verbatim:
/// `out = a * (1 - m) + b * m`, fourth channel `m`.
#[inline]
fn mix_rgb_pixel(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [a0 * inv + b0 * m, a1 * inv + b1 * m, a2 * inv + b2 * m, m]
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
    let m = check_opacity(opacity)?;
    check_faces(a, out)?;
    // `check_faces` holds equal lengths that are whole pixels, so the
    // remainders below are empty and the zipped heads cover every lane.
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for (pa, po) in a_pixels.iter().zip(out_pixels.iter_mut()) {
        *po = mix_rgb_pixel(*pa, *po, m);
    }
    Ok(())
}

/// Drawn-mask normal blend in display RGB, in place: the same row math with
/// `m = mask[pixel] * opacity / 100`.
///
/// Upstream's order is the mask plane first scaled by the global opacity
/// (`dt_iop_image_mul_const`, `blendif_rgb_hsl.c:263-275`) and then handed to
/// `_blend_normal_unbounded` per pixel, which is what this loop computes.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_rgb(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
) -> Result<(), BlendError> {
    let global = check_opacity(opacity)?;
    check_faces(a, out)?;
    if mask.len() != a.len() / CHANNELS {
        return Err(BlendError::ShapeMismatch);
    }
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for ((pa, po), &raw) in a_pixels.iter().zip(out_pixels.iter_mut()).zip(mask) {
        *po = mix_rgb_pixel(*pa, *po, raw * global);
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

/// One mixed Lab pixel: scale both faces, lerp, rescale; fourth channel `m`.
#[inline]
fn mix_lab_pixel(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    let [n0, n1, n2, _] = scale_pixel(
        [
            a0 * inv + b0 * m,
            a1 * inv + b1 * m,
            a2 * inv + b2 * m,
            a3 * inv + b3 * m,
        ],
        LAB_RESCALE,
    );
    [n0, n1, n2, m]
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
    let m = check_opacity(opacity)?;
    check_faces(a, out)?;
    // Same whole-pixel cover as the RGB twin above.
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for (pa, po) in a_pixels.iter().zip(out_pixels.iter_mut()) {
        *po = mix_lab_pixel(*pa, *po, m);
    }
    Ok(())
}

/// Drawn-mask normal blend in Lab, in place: `mix_lab_pixel` with
/// `m = mask[pixel] * opacity / 100`, same order as [`blend_masked_rgb`].
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_lab(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
) -> Result<(), BlendError> {
    let global = check_opacity(opacity)?;
    check_faces(a, out)?;
    if mask.len() != a.len() / CHANNELS {
        return Err(BlendError::ShapeMismatch);
    }
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for ((pa, po), &raw) in a_pixels.iter().zip(out_pixels.iter_mut()).zip(mask) {
        *po = mix_lab_pixel(*pa, *po, raw * global);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        BlendError, BlendSettings, blend_masked_lab, blend_masked_rgb, blend_uniform_lab,
        blend_uniform_rgb,
    };

    #[test]
    fn mask_invalid_reads_as_the_parametric_refusal_too() {
        assert_eq!(
            BlendError::MaskInvalid.to_string(),
            "mask is not renderable"
        );
    }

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
    fn masked_blend_uses_the_per_pixel_mask() {
        // opacity 100: the mask value is the mix factor, so 0 keeps the input
        // face and 1 keeps the module output, pixel by pixel.
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut out = b;
        blend_masked_rgb(&a, &mut out, 100.0, &[0.0, 1.0]).unwrap();
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0, 1.0]);
        // Half opacity halves the mask before the row math.
        let mut out = b;
        blend_masked_rgb(&a, &mut out, 50.0, &[1.0, 0.0]).unwrap();
        assert_eq!(out, [5.0, 5.0, 5.0, 0.5, 5.0, 6.0, 7.0, 0.0]);
    }

    #[test]
    fn masked_endpoint_planes_match_the_uniform_face() {
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut uniform = b;
        blend_uniform_rgb(&a, &mut uniform, 37.5).unwrap();
        let mut masked = b;
        blend_masked_rgb(&a, &mut masked, 100.0, &[0.375, 0.375]).unwrap();
        assert_eq!(uniform, masked);
        let mut uniform = b;
        blend_uniform_lab(&a, &mut uniform, 37.5).unwrap();
        let mut masked = b;
        blend_masked_lab(&a, &mut masked, 100.0, &[0.375, 0.375]).unwrap();
        assert_eq!(uniform, masked);
    }

    #[test]
    fn masked_blend_refuses_a_short_mask() {
        let a = [0.0f32; 8];
        let mut out = [0.0f32; 8];
        assert_eq!(
            blend_masked_rgb(&a, &mut out, 50.0, &[1.0]),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_masked_lab(&a, &mut out, 50.0, &[1.0]),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_masked_rgb(&a, &mut out, f32::NAN, &[1.0, 1.0]),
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
