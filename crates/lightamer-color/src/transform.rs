// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]
// Verbatim upstream arithmetic: indices are constant-bounded lanes and the
// comparisons are the exact ones the C code makes.
//! Working-space RGB <-> Lab conversion, transcribed from darktable's
//! `dt_ioppr_transform_image_colorspace` CPU path
//! (`src/common/iop_profile.c:345-436, 1135-1210` @ 0217b5f1d5).
//!
//! The matrix arm is upstream's `_transform_rgb_to_lab_matrix` /
//! `_transform_lab_to_rgb_matrix` (decode the input TRC, one transposed
//! matrix, XYZ<->Lab, alpha preserved); the fallback arm is
//! `_transform_from_to_rgb_lab_lcms2` for a profile that does not reduce to
//! a matrix (CLUT/device profiles). Rows run in parallel.
//!
//! Our pipeline calls this whenever a node's declared input colorspace
//! differs from the upstream buffer's, the way upstream's
//! `_dev_pixelpipe_process_rec` runs it before the node's `process`.

use std::sync::Mutex;

use lcms2::{Flags, GlobalContext, Intent, Transform};
use rayon::prelude::*;

use crate::lab::{apply_transposed, lab_to_xyz, xyz_to_lab};
use crate::matrix::Mat3;
use crate::profile::{
    BuiltinProfile, LABA_FLT, Profile, ProfileInfo, RGBA_FLT, builtin_profile, decode_rgb,
    encode_rgb, profile_info,
};

/// Direction of one work-profile conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabDirection {
    /// Working RGB to Lab.
    RgbToLab,
    /// Lab to working RGB.
    LabToRgb,
}

/// Why a work-profile converter could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabConvertError {
    /// The profile is not RGB (`cmsSigRgbData`), so it cannot describe the
    /// pipeline's working space.
    NotRgb,
    /// The built-in Lab profile lcms2 builds for the fallback leg was
    /// refused.
    NoLabProfile,
    /// lcms2 refused a fallback transform.
    Lcms(String),
}

impl std::fmt::Display for LabConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRgb => f.write_str("profile color space is not RGB"),
            Self::NoLabProfile => f.write_str("lcms2 refused the built-in Lab profile"),
            Self::Lcms(text) => write!(f, "lcms2 refused the RGB/Lab transform: {text}"),
        }
    }
}

impl std::error::Error for LabConvertError {}

/// One lcms2 float RGBA/LabA transform without lcms2's one-pixel cache, so
/// rows may call it concurrently (`cmsFLAGS_COPY_ALPHA` keeps lane 3).
type RowTransform = Transform<[f32; 4], [f32; 4], GlobalContext, lcms2::DisallowCache>;

/// A working-profile converter: matrix fast path or lcms2 fallback.
pub struct LabConverter {
    kind: Kind,
}

enum Kind {
    /// Both padded matrices extracted; `lut*`/`unbounded*` feed the TRCs.
    Matrix(Box<ProfileInfo>),
    /// lcms2 fallback for a profile with no usable matrix.
    Lcms {
        to_lab: Mutex<RowTransform>,
        to_rgb: Mutex<RowTransform>,
    },
}

impl std::fmt::Debug for LabConverter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabConverter")
            .field(
                "kind",
                &match self.kind {
                    Kind::Matrix(_) => "matrix",
                    Kind::Lcms { .. } => "lcms2",
                },
            )
            .finish()
    }
}

impl LabConverter {
    /// Builds the converter for `profile` the way
    /// `dt_ioppr_transform_image_colorspace` picks its arm: the matrix leg
    /// when both directions reduce to a matrix + TRCs, lcms2 otherwise.
    ///
    /// # Errors
    ///
    /// [`LabConvertError::NotRgb`] for a non-RGB profile;
    /// [`LabConvertError::Lcms`] when the fallback transforms cannot link.
    pub fn new(profile: &Profile, lutsize: usize, intent: Intent) -> Result<Self, LabConvertError> {
        if !crate::profile::is_rgb(profile) {
            return Err(LabConvertError::NotRgb);
        }
        if let Some(info) = profile_info(profile, lutsize) {
            return Ok(Self {
                kind: Kind::Matrix(Box::new(info)),
            });
        }
        let lab = builtin_profile(BuiltinProfile::Lab).ok_or(LabConvertError::NoLabProfile)?;
        // `_transform_from_to_rgb_lab_lcms2`: `cmsFLAGS_COPY_ALPHA`, float
        // 4-lane both directions, the profile's intent.
        let flags = Flags::NO_CACHE | Flags::COPY_ALPHA;
        let to_lab = Transform::new_flags_context(
            GlobalContext::new(),
            profile,
            RGBA_FLT,
            &lab,
            LABA_FLT,
            intent,
            flags,
        )
        .map_err(|err| LabConvertError::Lcms(err.to_string()))?;
        let to_rgb = Transform::new_flags_context(
            GlobalContext::new(),
            &lab,
            LABA_FLT,
            profile,
            RGBA_FLT,
            intent,
            flags,
        )
        .map_err(|err| LabConvertError::Lcms(err.to_string()))?;
        Ok(Self {
            kind: Kind::Lcms {
                to_lab: Mutex::new(to_lab),
                to_rgb: Mutex::new(to_rgb),
            },
        })
    }

    /// Whether this converter takes the matrix fast path.
    #[must_use]
    pub fn is_matrix(&self) -> bool {
        matches!(self.kind, Kind::Matrix(_))
    }

    /// Converts `image` in place; `width` is the pixel width of one row.
    ///
    /// # Panics
    ///
    /// Never: a length that is not a whole number of `width`-pixel rows is
    /// left unprocessed past the last full row.
    pub fn convert_in_place(&self, direction: LabDirection, image: &mut [f32], width: usize) {
        let stride = width.saturating_mul(4);
        let rows = image.len() / stride.max(1);
        self.convert_rows_in_place(direction, image, rows, width, stride);
    }

    /// Converts `rows` rows of `width` pixels inside a strided buffer
    /// (scratch planes are sized to the widest tile, so their stride can
    /// exceed the tile's own row).
    pub fn convert_rows_in_place(
        &self,
        direction: LabDirection,
        image: &mut [f32],
        rows: usize,
        width: usize,
        stride: usize,
    ) {
        let row_len = width.saturating_mul(4);
        if row_len == 0 || stride < row_len {
            return;
        }
        match &self.kind {
            Kind::Matrix(info) => {
                image.par_chunks_mut(stride).take(rows).for_each(|row| {
                    if let Some(row) = row.get_mut(..row_len) {
                        convert_row_matrix(info, direction, row);
                    }
                });
            }
            Kind::Lcms { to_lab, to_rgb } => {
                let transform = if direction == LabDirection::RgbToLab {
                    to_lab
                } else {
                    to_rgb
                };
                let transform = transform
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // One lcms2 call per row, like upstream's chunked
                // `cmsDoTransform` (rows stay independent).
                image.par_chunks_mut(stride).take(rows).for_each(|row| {
                    let Some(row) = row.get_mut(..row_len) else {
                        return;
                    };
                    let split = row.as_chunks_mut::<4>().0;
                    let src: Vec<[f32; 4]> = split.to_vec();
                    transform.transform_pixels(&src, split);
                });
            }
        }
    }

    /// Converts `source` into `dest` (same length, whole rows of `width`).
    ///
    /// # Panics
    ///
    /// Never: mismatched lengths convert only the common whole rows.
    pub fn convert(&self, direction: LabDirection, source: &[f32], dest: &mut [f32], width: usize) {
        let row_len = width.saturating_mul(4);
        if row_len == 0 {
            return;
        }
        match &self.kind {
            Kind::Matrix(info) => {
                dest.par_chunks_mut(row_len)
                    .zip(source.par_chunks(row_len))
                    .for_each(|(dst_row, src_row)| {
                        let len = dst_row.len().min(src_row.len());
                        dst_row[..len].copy_from_slice(&src_row[..len]);
                        convert_row_matrix(info, direction, &mut dst_row[..len]);
                    });
            }
            Kind::Lcms { to_lab, to_rgb } => {
                let transform = if direction == LabDirection::RgbToLab {
                    to_lab
                } else {
                    to_rgb
                };
                let transform = transform
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                dest.par_chunks_mut(row_len)
                    .zip(source.par_chunks(row_len))
                    .for_each(|(dst_row, src_row)| {
                        let len = dst_row.len().min(src_row.len()) / 4;
                        let (Some(dst_row), Some(src_row)) =
                            (dst_row.get_mut(..len * 4), src_row.get(..len * 4))
                        else {
                            return;
                        };
                        let src: Vec<[f32; 4]> = src_row.as_chunks::<4>().0.to_vec();
                        transform.transform_pixels(&src, dst_row.as_chunks_mut::<4>().0);
                    });
            }
        }
    }
}

/// One row through the matrix arm; a short trailing partial pixel is
/// impossible for frame buffers (lengths are `width * 4`) and is skipped.
fn convert_row_matrix(info: &ProfileInfo, direction: LabDirection, row: &mut [f32]) {
    match direction {
        LabDirection::RgbToLab => {
            for pixel in row.as_chunks_mut::<4>().0 {
                let rgb = decode_rgb(*pixel, info);
                let xyz = apply_transposed(rgb, rows_of(&info.matrix_in_transposed));
                let mut lab = xyz_to_lab(xyz);
                lab[3] = pixel[3];
                *pixel = lab;
            }
        }
        LabDirection::LabToRgb => {
            for pixel in row.as_chunks_mut::<4>().0 {
                let alpha = pixel[3];
                let xyz = lab_to_xyz(*pixel);
                let mut rgb = apply_transposed(xyz, rows_of(&info.matrix_out_transposed));
                rgb[3] = alpha;
                *pixel = encode_rgb(rgb, info);
            }
        }
    }
}

fn rows_of(matrix: &Mat3) -> &[[f32; 4]] {
    &matrix[..3]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lcms2::Intent;

    use super::{LabConverter, LabDirection};
    use crate::profile::{BuiltinProfile, LUT_SAMPLES, builtin_profile};

    fn converter(kind: BuiltinProfile) -> LabConverter {
        let profile = builtin_profile(kind).expect("profile");
        LabConverter::new(&profile, LUT_SAMPLES, Intent::Perceptual).expect("converter")
    }

    #[test]
    fn rec2020_round_trips_through_lab() {
        let conv = converter(BuiltinProfile::LinearRec2020);
        assert!(conv.is_matrix());
        let mut pixels = vec![0.2f32, 0.5, 0.8, 0.25, 0.6, 0.6, 0.6, 1.0];
        let original = pixels.clone();
        conv.convert_in_place(LabDirection::RgbToLab, &mut pixels, 2);
        assert!((pixels[3] - 0.25).abs() < 1e-6, "alpha kept");
        conv.convert_in_place(LabDirection::LabToRgb, &mut pixels, 2);
        for (got, want) in pixels.iter().zip(&original) {
            assert!((got - want).abs() < 2e-4, "got {got}, want {want}");
        }
    }

    #[test]
    fn neutral_gray_maps_to_a_zero_chroma_lab() {
        let conv = converter(BuiltinProfile::LinearRec2020);
        let mut pixels = vec![0.18f32, 0.18, 0.18, 1.0];
        conv.convert_in_place(LabDirection::RgbToLab, &mut pixels, 1);
        // Rec2020 white is D65, Lab is D50: the a/b lanes sit near zero.
        assert!(pixels[0] > 40.0 && pixels[0] < 60.0, "L = {}", pixels[0]);
        assert!(pixels[1].abs() < 20.0, "a = {}", pixels[1]);
        assert!(pixels[2].abs() < 20.0, "b = {}", pixels[2]);
        assert_eq!(pixels[3], 1.0);
    }

    #[test]
    fn separated_convert_matches_in_place() {
        let conv = converter(BuiltinProfile::LinearRec2020);
        let src = vec![0.1f32, 0.2, 0.3, 1.0, 0.7, 0.4, 0.1, 0.5];
        let mut in_place = src.clone();
        conv.convert_in_place(LabDirection::RgbToLab, &mut in_place, 2);
        let mut dest = vec![0.0f32; src.len()];
        conv.convert(LabDirection::RgbToLab, &src, &mut dest, 2);
        assert_eq!(in_place, dest);
    }

    #[test]
    fn non_rgb_profiles_are_refused() {
        let lab = builtin_profile(BuiltinProfile::Lab).expect("profile");
        let err = LabConverter::new(&lab, LUT_SAMPLES, Intent::Perceptual).unwrap_err();
        assert!(matches!(err, super::LabConvertError::NotRgb));
    }
}
