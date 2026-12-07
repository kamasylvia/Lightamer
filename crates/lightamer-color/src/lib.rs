// SPDX-License-Identifier: GPL-3.0-or-later
//! Color management: the lcms2 leg plus matrix math.
//!
//! [`white_point_from_temp`] feeds temperature's daylight spectrum;
//! [`profile`] and [`matrix`] carry colorin's profile machinery (built-in
//! ICC profiles, the matrix/TRC extraction, and the padded 3x3 helpers);
//! [`lab`] holds the Lab/XYZ/ProPhoto/HSV conversions the Lab-output and
//! DNG-look legs need; [`curve`] holds the shared tone-curve sampler.
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

/// Lab / XYZ / ProPhoto / HSV conversions (`colorspaces_inline_conversions.h`).
pub mod lab;
/// Padded 3x3 matrix math (`dttypes.h`, `matrices.c`).
pub mod matrix;
/// ICC profile machinery: built-in profiles, matrix/TRC extraction, profile info.
pub mod profile;
/// Work-profile RGB <-> Lab conversion (`dt_ioppr_transform_image_colorspace`)
/// and RGB <-> RGB conversion (`dt_ioppr_transform_image_colorspace_rgb`).
pub mod transform;

/// Shared tone-curve sampler (`curve_tools.c` + `draw.h` `dt_draw_curve_*`).
pub mod curve;
/// CIE xy white point of a daylight source at `temp_kelvin`: thin wrapper
/// over lcms2's `cmsWhitePointFromTemp` (what upstream's `_spd_daylight`
/// calls at `src/iop/temperature.c:329`).
///
/// [`None`] when lcms2 refuses the temperature (outside its valid range).
/// Links the system lcms2 via `lcms2-sys`' default dynamic feature, the
/// same library the oracle's C side links, so both sides compute this
/// identically.
#[must_use]
pub fn white_point_from_temp(temp_kelvin: f64) -> Option<(f64, f64)> {
    lcms2::white_point_from_temp(temp_kelvin).map(|white| (white.x, white.y))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #[test]
    fn package_metadata_resolves() {
        assert_ne!(env!("CARGO_PKG_NAME"), "");
        assert_ne!(env!("CARGO_PKG_VERSION"), "");
    }
    #[test]
    fn white_point_known_value() {
        // D65 neighborhood at 6504 K (lcms2 computes it, so this only pins
        // the wiring, not the algorithm: observed 0.3127/0.32912).
        let (x, y) = super::white_point_from_temp(6504.0).expect("valid temp");
        assert!((x - 0.3127).abs() < 5e-4, "x = {x}");
        assert!((y - 0.3290).abs() < 5e-4, "y = {y}");
    }
}
