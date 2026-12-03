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

/// Identity of one RGB conversion endpoint, mirroring `_same_content`
/// (`iop_profile.c:1219-1229`): a built-in `dt_colorspaces_color_profile_type_t`
/// value or an ICC file path. The key decides the copy fast path only; the
/// conversion itself reads the built profiles. Narrower than upstream
/// (pointer equality): same type and path always copy here, even across
/// registry instances or intents — equivalent while the intent stays
/// `RelativeColorimetric` and the registry holds one instance per type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RgbProfileKey {
    /// Built-in profile type.
    Builtin(i32),
    /// ICC file profile, by path.
    File(String),
}

/// Why an RGB converter could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RgbConvertError {
    /// Either endpoint's color space is not RGB (XYZ, Lab, CMYK, gray).
    NotRgb,
    /// lcms2 refused to link the fallback transform.
    Lcms(String),
}

impl std::fmt::Display for RgbConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RgbConvertError::NotRgb => write!(f, "RGB conversion needs RGB profiles"),
            RgbConvertError::Lcms(err) => write!(f, "lcms2 refused the RGB transform: {err}"),
        }
    }
}

impl std::error::Error for RgbConvertError {}

/// An RGB <-> RGB converter: copy, matrix, or lcms2, picked the way
/// `dt_ioppr_transform_image_colorspace_rgb` picks its arm
/// (`iop_profile.c:1230-1284`).
pub struct RgbConverter {
    kind: RgbKind,
}

enum RgbKind {
    /// Same content on both ends: a plain copy.
    Copy,
    /// Both ends reduce to a matrix + TRCs: decode, one product matrix,
    /// encode (`_transform_matrix_rgb`, `iop_profile.c:381-401`).
    Matrix {
        from: Box<ProfileInfo>,
        product: Mat3,
        to: Box<ProfileInfo>,
    },
    /// Otherwise lcms2 (`_transform_rgb_to_rgb_lcms2`, non-HDR leg).
    Lcms { transform: Mutex<RowTransform> },
}

impl std::fmt::Debug for RgbConverter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let arm = match &self.kind {
            RgbKind::Copy => "Copy",
            RgbKind::Matrix { .. } => "Matrix",
            RgbKind::Lcms { .. } => "Lcms",
        };
        f.debug_struct("RgbConverter").field("kind", &arm).finish()
    }
}

impl RgbConverter {
    /// Builds the converter between two endpoints: copy when the keys match,
    /// the matrix leg when both profiles reduce to one, lcms2 otherwise.
    ///
    /// # Errors
    ///
    /// [`RgbConvertError::NotRgb`] for a non-RGB endpoint;
    /// [`RgbConvertError::Lcms`] when the fallback transform cannot link.
    pub fn new(
        from_key: &RgbProfileKey,
        from: &Profile,
        to_key: &RgbProfileKey,
        to: &Profile,
        lutsize: usize,
        intent: Intent,
    ) -> Result<Self, RgbConvertError> {
        if from_key == to_key {
            return Ok(Self {
                kind: RgbKind::Copy,
            });
        }
        if !crate::profile::is_rgb(from) || !crate::profile::is_rgb(to) {
            return Err(RgbConvertError::NotRgb);
        }
        if let (Some(from_info), Some(to_info)) =
            (profile_info(from, lutsize), profile_info(to, lutsize))
        {
            // `product = to.matrix_out * from.matrix_in`, transposed once
            // (`_transform_matrix_rgb`).
            let product = crate::matrix::transpose(&crate::profile::mat_mul(
                &to_info.matrix_out,
                &from_info.matrix_in,
            ));
            return Ok(Self {
                kind: RgbKind::Matrix {
                    from: Box::new(from_info),
                    product,
                    to: Box::new(to_info),
                },
            });
        }
        // `_transform_rgb_to_rgb_lcms2`: `cmsFLAGS_COPY_ALPHA`, float
        // 4-lane, the caller's intent; the HDR/CMYK legs stay out.
        let flags = Flags::NO_CACHE | Flags::COPY_ALPHA;
        let transform = Transform::new_flags_context(
            GlobalContext::new(),
            from,
            RGBA_FLT,
            to,
            RGBA_FLT,
            intent,
            flags,
        )
        .map_err(|err| RgbConvertError::Lcms(err.to_string()))?;
        Ok(Self {
            kind: RgbKind::Lcms {
                transform: Mutex::new(transform),
            },
        })
    }

    /// Whether this converter plain-copies (equal endpoint keys).
    #[must_use]
    pub fn is_copy(&self) -> bool {
        matches!(self.kind, RgbKind::Copy)
    }

    /// Whether this converter takes the matrix fast path.
    #[must_use]
    pub fn is_matrix(&self) -> bool {
        matches!(self.kind, RgbKind::Matrix { .. })
    }

    /// Converts `source` into `dest` (same length, whole rows of `width`).
    ///
    /// # Panics
    ///
    /// Never: mismatched lengths convert only the common whole rows.
    pub fn convert(&self, source: &[f32], dest: &mut [f32], width: usize) {
        let row_len = width.saturating_mul(4);
        if row_len == 0 {
            return;
        }
        match &self.kind {
            RgbKind::Copy => {
                dest.par_chunks_mut(row_len)
                    .zip(source.par_chunks(row_len))
                    .for_each(|(dst_row, src_row)| {
                        let len = dst_row.len().min(src_row.len());
                        dst_row[..len].copy_from_slice(&src_row[..len]);
                    });
            }
            RgbKind::Matrix { from, product, to } => {
                dest.par_chunks_mut(row_len)
                    .zip(source.par_chunks(row_len))
                    .for_each(|(dst_row, src_row)| {
                        let len = dst_row.len().min(src_row.len());
                        dst_row[..len].copy_from_slice(&src_row[..len]);
                        convert_row_rgb_matrix(from, product, to, &mut dst_row[..len]);
                    });
            }
            RgbKind::Lcms { transform } => {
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

/// One row through the matrix arm: decode the source TRC, the product
/// matrix, encode the destination TRC (`_transform_matrix_rgb`).
fn convert_row_rgb_matrix(from: &ProfileInfo, product: &Mat3, to: &ProfileInfo, row: &mut [f32]) {
    for pixel in row.as_chunks_mut::<4>().0 {
        let rgb = decode_rgb(*pixel, from);
        let mut converted = apply_transposed(rgb, rows_of(product));
        converted[3] = rgb[3];
        *pixel = encode_rgb(converted, to);
    }
}

/// `dt_ioppr_rgb_luminance` (`iop_profile.h:416-424`): decode the profile
/// TRC, then the second matrix row times the linear RGB.
#[must_use]
pub fn rgb_luminance(rgb: [f32; 4], info: &ProfileInfo) -> f32 {
    let linear = decode_rgb(rgb, info);
    info.matrix_in[1][0] * linear[0]
        + info.matrix_in[1][1] * linear[1]
        + info.matrix_in[1][2] * linear[2]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lcms2::Intent;

    use super::{LabConverter, LabDirection, RgbConverter, RgbProfileKey, rgb_luminance};
    use crate::profile::{BuiltinProfile, LUT_SAMPLES, builtin_profile, profile_info};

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

    fn rgb_converter(from: BuiltinProfile, to: BuiltinProfile) -> RgbConverter {
        let from_profile = builtin_profile(from).expect("profile");
        let to_profile = builtin_profile(to).expect("profile");
        // Keys name the dt types (sRGB = 1, linear Rec2020 = 4); only
        // equality matters here.
        let key = |kind: BuiltinProfile| {
            RgbProfileKey::Builtin(if kind == BuiltinProfile::Srgb { 1 } else { 4 })
        };
        RgbConverter::new(
            &key(from),
            &from_profile,
            &key(to),
            &to_profile,
            LUT_SAMPLES,
            Intent::Perceptual,
        )
        .expect("converter")
    }

    #[test]
    fn equal_keys_copy_verbatim() {
        let conv = rgb_converter(BuiltinProfile::Srgb, BuiltinProfile::Srgb);
        assert!(conv.is_copy());
        let src = vec![0.1f32, 0.2, 0.3, 1.0, -0.5, 2.0, 0.0, 0.5];
        let mut dest = vec![0.0f32; src.len()];
        conv.convert(&src, &mut dest, 2);
        assert_eq!(dest, src);
    }

    #[test]
    fn matrix_arm_round_trips_and_keeps_alpha() {
        let there = rgb_converter(BuiltinProfile::Srgb, BuiltinProfile::LinearRec2020);
        assert!(there.is_matrix());
        assert!(!there.is_copy());
        let back = rgb_converter(BuiltinProfile::LinearRec2020, BuiltinProfile::Srgb);
        let src = vec![0.2f32, 0.5, 0.8, 0.25, 0.6, 0.6, 0.6, 1.0];
        let mut mid = vec![0.0f32; src.len()];
        there.convert(&src, &mut mid, 2);
        let mut dest = vec![0.0f32; src.len()];
        back.convert(&mid, &mut dest, 2);
        for (got, want) in dest.iter().zip(&src) {
            assert!((got - want).abs() < 2e-3, "got {got}, want {want}");
        }
        assert!((dest[3] - 0.25).abs() < 1e-6, "alpha kept");
    }

    #[test]
    fn rgb_luminance_matches_the_matrix_row() {
        let profile = builtin_profile(BuiltinProfile::Srgb).expect("profile");
        let info = profile_info(&profile, LUT_SAMPLES).expect("info");
        let lum = rgb_luminance([0.5, 0.5, 0.5, 1.0], &info);
        let linear = crate::profile::decode_rgb([0.5, 0.5, 0.5, 1.0], &info);
        let expect = info.matrix_in[1][0] * linear[0]
            + info.matrix_in[1][1] * linear[1]
            + info.matrix_in[1][2] * linear[2];
        assert_eq!(lum.to_bits(), expect.to_bits());
        assert!(lum > 0.1 && lum < 0.3, "lum = {lum}");
    }

    #[test]
    fn rgb_converter_refuses_non_rgb() {
        let lab = builtin_profile(BuiltinProfile::Lab).expect("profile");
        let srgb = builtin_profile(BuiltinProfile::Srgb).expect("profile");
        let err = RgbConverter::new(
            &RgbProfileKey::Builtin(6),
            &lab,
            &RgbProfileKey::Builtin(1),
            &srgb,
            LUT_SAMPLES,
            Intent::Perceptual,
        )
        .unwrap_err();
        assert!(matches!(err, super::RgbConvertError::NotRgb));
    }
}
