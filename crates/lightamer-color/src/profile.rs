// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::doc_markdown,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]
// Verbatim upstream arithmetic and docs: indices are constant-bounded
// loops and the comparisons are the exact ones the C code makes.
// ICC profile machinery for colorin, transcribed from darktable's
// `src/common/colorspaces.c` and `src/common/iop_profile.c` @ 932be3daa
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-02 transcribed to Rust (built-in profile construction, the
// matrix/tone-curve extraction, and the profile-info half colorin reads;
// display/soft-proof/registry code stays out).
// Modified for Lightamer: 2026-12-02 re-pinned to 932be3daa
// (`extrapolate_lut` blends through `mixf`; upstream dropped the iop_profile
// optimize pragma, so the oracle compiles that file with its strict flags).

use lcms2::{
    CIExyY, CIExyYTRIPLE, GlobalContext, Tag, TagSignature, ToneCurve, ToneCurveRef, Transform,
};

// Re-exported so downstream modules name the profile vocabulary through this
// crate instead of depending on lcms2 directly.
pub use lcms2::{Intent, PixelFormat, Profile};

use crate::matrix::{Mat3, inv3_flat, inv3_padded, mul, transpose};

/// Tone-curve LUT size (`LUT_SAMPLES`, `colorin.c:67`).
pub const LUT_SAMPLES: usize = 0x10000;

/// `TYPE_RGBA_FLT` (`lcms2.h`: PT_RGB 4, float, RGBA).
pub const RGBA_FLT: PixelFormat = PixelFormat::RGBA_FLT;
/// `TYPE_LabA_FLT` (`lcms2.h`: PT_Lab 10, float, 3 channels + alpha).
pub const LABA_FLT: PixelFormat = PixelFormat::LabA_FLT;
/// `TYPE_XYZA_FLT` (`colorspaces.h:31-33`: PT_XYZ 9, float, 3 channels + alpha).
pub const XYZA_FLT: PixelFormat = PixelFormat(0x0049_009C);

/// D65 white point (`D65xyY`, `colorspaces.h:46`).
pub const D65: CIExyY = CIExyY {
    x: 0.31271,
    y: 0.32902,
    Y: 1.0,
};
/// D50 white point (`D50xyY`, `colorspaces.h:43`).
pub const D50: CIExyY = CIExyY {
    x: 0.34567,
    y: 0.35850,
    Y: 1.0,
};

const SRGB_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: CIExyY {
        x: 0.6400,
        y: 0.3300,
        Y: 1.0,
    },
    Green: CIExyY {
        x: 0.3000,
        y: 0.6000,
        Y: 1.0,
    },
    Blue: CIExyY {
        x: 0.1500,
        y: 0.0600,
        Y: 1.0,
    },
};
const REC709_PRIMARIES: CIExyYTRIPLE = SRGB_PRIMARIES;
const REC2020_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: CIExyY {
        x: 0.7080,
        y: 0.2920,
        Y: 1.0,
    },
    Green: CIExyY {
        x: 0.1700,
        y: 0.7970,
        Y: 1.0,
    },
    Blue: CIExyY {
        x: 0.1310,
        y: 0.0460,
        Y: 1.0,
    },
};
const ADOBE_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: CIExyY {
        x: 0.6400,
        y: 0.3300,
        Y: 1.0,
    },
    Green: CIExyY {
        x: 0.2100,
        y: 0.7100,
        Y: 1.0,
    },
    Blue: CIExyY {
        x: 0.1500,
        y: 0.0600,
        Y: 1.0,
    },
};
const P3_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: CIExyY {
        x: 0.680,
        y: 0.320,
        Y: 1.0,
    },
    Green: CIExyY {
        x: 0.265,
        y: 0.690,
        Y: 1.0,
    },
    Blue: CIExyY {
        x: 0.150,
        y: 0.060,
        Y: 1.0,
    },
};
const PROPHOTO_PRIMARIES: CIExyYTRIPLE = CIExyYTRIPLE {
    Red: CIExyY {
        x: 0.734_699,
        y: 0.265_301,
        Y: 1.0,
    },
    Green: CIExyY {
        x: 0.159_597,
        y: 0.840_403,
        Y: 1.0,
    },
    Blue: CIExyY {
        x: 0.036_598,
        y: 0.000_105,
        Y: 1.0,
    },
};

/// Built-in profiles colorin can name (`dt_colorspaces_color_profile_type_t`
/// values this pipe supports).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinProfile {
    /// `DT_COLORSPACE_SRGB`.
    Srgb,
    /// `DT_COLORSPACE_ADOBERGB`.
    AdobeRgb,
    /// `DT_COLORSPACE_LIN_REC709`.
    LinearRec709,
    /// `DT_COLORSPACE_LIN_REC2020`.
    LinearRec2020,
    /// `DT_COLORSPACE_REC709` (20): Rec709 gamma, D65.
    Rec709,
    /// `DT_COLORSPACE_PROPHOTO_RGB` (21): linear ProPhoto, D50.
    ProPhotoRgb,
    /// `DT_COLORSPACE_DISPLAY_P3` (26): Display P3, D65.
    DisplayP3,
    /// `DT_COLORSPACE_XYZ`.
    Xyz,
    /// `DT_COLORSPACE_LAB`.
    Lab,
}

impl BuiltinProfile {
    /// Built-in profile named by a `dt_colorspaces_color_profile_type_t`
    /// value: the seven SDR profiles this crate builds (`colorspaces.c`
    /// registry entries). `DT_COLORSPACE_NONE`/`FILE` and the HDR/gamut
    /// kinds answer [`None`].
    #[must_use]
    pub fn from_dt_type(kind: i32) -> Option<Self> {
        match kind {
            1 => Some(Self::Srgb),
            2 => Some(Self::AdobeRgb),
            3 => Some(Self::LinearRec709),
            4 => Some(Self::LinearRec2020),
            5 => Some(Self::Xyz),
            6 => Some(Self::Lab),
            20 => Some(Self::Rec709),
            21 => Some(Self::ProPhotoRgb),
            26 => Some(Self::DisplayP3),
            _ => None,
        }
    }
}

fn rgb_profile(
    white: &CIExyY,
    primaries: &CIExyYTRIPLE,
    curve: &ToneCurve,
    version: f64,
) -> Option<Profile> {
    let mut profile = Profile::new_rgb(white, primaries, &[curve, curve, curve]).ok()?;
    profile.set_version(version);
    Some(profile)
}

/// One built-in profile, exactly as `dt_colorspaces_init` creates it
/// (`colorspaces.c:400-482`, `635-786`). `None` when lcms2 refuses.
/// The colour/TRC data is what colorin reads; the descriptive MLU tags and
/// the embedded-profile header flag upstream also writes are not mirrored
/// (they never reach a pixel or a matrix).
#[must_use]
pub fn builtin_profile(kind: BuiltinProfile) -> Option<Profile> {
    match kind {
        BuiltinProfile::Srgb => {
            // `_colorspaces_create_srgb_profile(TRUE)`: parametric curve type 4.
            let curve = ToneCurve::new_parametric(
                4,
                &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045],
            )
            .ok()?;
            rgb_profile(&D65, &SRGB_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::AdobeRgb => {
            // AdobeRGB's "2.2" gamma is technically 2 + 51/256.
            let curve = ToneCurve::new(2.199_218_75);
            rgb_profile(&D65, &ADOBE_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::LinearRec709 => {
            let curve = ToneCurve::new(1.0);
            rgb_profile(&D65, &REC709_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::LinearRec2020 => {
            let curve = ToneCurve::new(1.0);
            rgb_profile(&D65, &REC2020_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::Rec709 => {
            // `_colorspaces_create_gamma_rec709_rgb_profile` (`colorspaces.c:430-444`):
            // parametric curve type 4 with the Rec709 OETF constants.
            let curve = ToneCurve::new_parametric(
                4,
                &[1.0 / 0.45, 1.0 / 1.099, 0.099 / 1.099, 1.0 / 4.5, 0.081],
            )
            .ok()?;
            rgb_profile(&D65, &REC709_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::ProPhotoRgb => {
            // `_colorspaces_create_linear_prophoto_rgb_profile`
            // (`colorspaces.c:739-752`): linear, D50 white.
            let curve = ToneCurve::new(1.0);
            rgb_profile(&D50, &PROPHOTO_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::DisplayP3 => {
            // `_colorspaces_create_display_p3_rgb_profile`
            // (`colorspaces.c:723-737`): the sRGB parametric curve on P3 primaries.
            let curve = ToneCurve::new_parametric(
                4,
                &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045],
            )
            .ok()?;
            rgb_profile(&D65, &P3_PRIMARIES, &curve, 2.4)
        }
        BuiltinProfile::Xyz => {
            let mut profile = Profile::new_xyz();
            profile.set_version(2.1);
            Some(profile)
        }
        BuiltinProfile::Lab => Profile::new_lab4_context(GlobalContext::new(), &D50).ok(),
    }
}

/// Profile from a camera-to-XYZ matrix (`dt_colorspaces_create_xyzmatrix_profile`,
/// `colorspaces.c:947-989`): the columns become xy primaries under D65 and a
/// linear gamma profile is built from them.
#[must_use]
pub fn create_xyzmatrix_profile(cam_to_xyz: &[f32; 9]) -> Option<Profile> {
    let mut x = [0.0f32; 3];
    let mut y = [0.0f32; 3];
    for k in 0..3 {
        let norm = cam_to_xyz[k] + cam_to_xyz[3 + k] + cam_to_xyz[6 + k];
        x[k] = cam_to_xyz[k] / norm;
        y[k] = cam_to_xyz[3 + k] / norm;
    }
    let primaries = CIExyYTRIPLE {
        Red: CIExyY {
            x: f64::from(x[0]),
            y: f64::from(y[0]),
            Y: 1.0,
        },
        Green: CIExyY {
            x: f64::from(x[1]),
            y: f64::from(y[1]),
            Y: 1.0,
        },
        Blue: CIExyY {
            x: f64::from(x[2]),
            y: f64::from(y[2]),
            Y: 1.0,
        },
    };
    let curve = ToneCurve::new(1.0);
    // Upstream derives the white point from the hardcoded XYZ triple with
    // `cmsXYZ2xyY` (`colorspaces.c:48, 958-964`), not from `D65xyY`.
    let d65_xyz = [0.950_454_71f64, 1.0, 1.089_050_29];
    let sum = d65_xyz[0] + d65_xyz[1] + d65_xyz[2];
    let white = CIExyY {
        x: d65_xyz[0] / sum,
        y: d65_xyz[1] / sum,
        Y: 1.0,
    };
    rgb_profile(&white, &primaries, &curve, 2.1)
}

/// Profile from an XYZ-to-camera matrix (`dt_colorspaces_create_xyzimatrix_profile`,
/// `colorspaces.c:991-997`): upstream inverts in `float` first.
#[must_use]
pub fn create_xyzimatrix_profile(xyz_to_cam: &[f32; 9]) -> Option<Profile> {
    let inverse = inv3_flat(xyz_to_cam)?;
    create_xyzmatrix_profile(&inverse)
}

/// Why a profile could not be reduced to a matrix + tone curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixProfileError {
    /// Not a matrix-shaper profile (`cmsIsMatrixShaper` false).
    NotMatrixShaper,
    /// Carries a CLUT for some intent, so lcms must apply it.
    HasClut,
    /// One of the colorant/TRC tags is missing.
    MissingTag,
    /// All colorants are zero (broken camera profile).
    ZeroColorants,
    /// The colorant matrix is singular (output direction).
    Singular,
}

impl std::fmt::Display for MatrixProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NotMatrixShaper => "profile is not a matrix shaper",
            Self::HasClut => "profile carries a CLUT",
            Self::MissingTag => "profile lacks a colorant or TRC tag",
            Self::ZeroColorants => "profile colorants are all zero",
            Self::Singular => "profile colorant matrix is singular",
        };
        f.write_str(text)
    }
}

impl std::error::Error for MatrixProfileError {}

/// Matrix plus tone curves extracted from one profile direction.
pub struct ProfileMatrix {
    /// Padded matrix (input direction: RGB-to-XYZ; output: XYZ-to-RGB).
    pub matrix: Mat3,
    /// Per-channel LUTs; [`None`] is upstream's linear marker.
    pub luts: [Option<Vec<f32>>; 3],
}

fn curve_luts(curves: [&ToneCurveRef; 3], lutsize: usize, reverse: bool) -> [Option<Vec<f32>>; 3] {
    let mut luts: [Option<Vec<f32>>; 3] = [None, None, None];
    for (slot, curve) in luts.iter_mut().zip(curves) {
        if curve.is_linear() {
            continue;
        }
        let owned;
        let curve: &ToneCurveRef = if reverse {
            owned = curve.reversed_samples(0x8000);
            &owned
        } else {
            curve
        };
        let mut lut = Vec::with_capacity(lutsize);
        for k in 0..lutsize {
            // lutsize is 65536: exact in f32.
            let x = (k as f32) / ((lutsize - 1) as f32);
            lut.push(curve.eval(x));
        }
        *slot = Some(lut);
    }
    luts
}

/// `_colorspaces_get_matrix_from_profile` (`colorspaces.c:105-230`): the
/// input direction yields RGB-to-XYZ and the profile's TRCs; the output
/// direction inverts the matrix and reverses the TRCs.
///
/// # Errors
///
/// [`MatrixProfileError`] on any case upstream refuses (non-shaper, CLUT,
/// missing tags, zero or singular colorants).
pub fn get_matrix_from_profile(
    profile: &Profile,
    input: bool,
    lutsize: usize,
) -> Result<ProfileMatrix, MatrixProfileError> {
    if !profile.is_matrix_shaper() {
        return Err(MatrixProfileError::NotMatrixShaper);
    }
    // LCMS_USED_AS_INPUT = 0, LCMS_USED_AS_OUTPUT = 1 (`lcms2.h`).
    let used_direction = u32::from(!input);
    for intent in [
        Intent::Perceptual,
        Intent::RelativeColorimetric,
        Intent::AbsoluteColorimetric,
        Intent::Saturation,
    ] {
        if profile.is_clut(intent, used_direction) {
            return Err(MatrixProfileError::HasClut);
        }
    }
    let curve = |sig| match profile.read_tag(sig) {
        Tag::ToneCurve(curve) => Some(curve),
        _ => None,
    };
    let colorant = |sig| match profile.read_tag(sig) {
        Tag::CIEXYZ(xyz) => Some([xyz.X, xyz.Y, xyz.Z]),
        _ => None,
    };
    let (Some(red_curve), Some(green_curve), Some(blue_curve)) = (
        curve(TagSignature::RedTRCTag),
        curve(TagSignature::GreenTRCTag),
        curve(TagSignature::BlueTRCTag),
    ) else {
        return Err(MatrixProfileError::MissingTag);
    };
    let (Some(red), Some(green), Some(blue)) = (
        colorant(TagSignature::RedColorantTag),
        colorant(TagSignature::GreenColorantTag),
        colorant(TagSignature::BlueColorantTag),
    ) else {
        return Err(MatrixProfileError::MissingTag);
    };
    // ICC colorants are f64 in lcms2; upstream stores them in a float
    // matrix, so each narrows once here.
    let mut matrix_tmp = [[0.0f32; 4]; 4];
    for (row, lane) in matrix_tmp.iter_mut().enumerate().take(3) {
        lane[0] = red[row] as f32;
        lane[1] = green[row] as f32;
        lane[2] = blue[row] as f32;
    }
    let sum: f32 = matrix_tmp
        .iter()
        .take(3)
        .flat_map(|row| row.iter().take(3))
        .sum();
    if sum == 0.0 {
        return Err(MatrixProfileError::ZeroColorants);
    }
    let curves = [red_curve, green_curve, blue_curve];
    if input {
        let luts = curve_luts(curves, lutsize, false);
        Ok(ProfileMatrix {
            matrix: matrix_tmp,
            luts,
        })
    } else {
        let matrix = inv3_padded(&matrix_tmp).ok_or(MatrixProfileError::Singular)?;
        let luts = curve_luts(curves, lutsize, true);
        Ok(ProfileMatrix { matrix, luts })
    }
}

/// Unbounded-extrapolation fit (`_init_unbounded_coeffs`, `iop_profile.c:311-344`).
fn init_unbounded(luts: &[Option<Vec<f32>>; 3], lutsize: usize) -> ([[f32; 3]; 3], u32) {
    let mut coeffs = [[0.0f32; 3]; 3];
    let mut nonlinear = 0u32;
    for k in 0..3 {
        match &luts[k] {
            Some(lut) => {
                let x = [0.7f32, 0.8, 0.9, 1.0];
                let y = [
                    extrapolate_lut(lut, x[0], lutsize),
                    extrapolate_lut(lut, x[1], lutsize),
                    extrapolate_lut(lut, x[2], lutsize),
                    extrapolate_lut(lut, x[3], lutsize),
                ];
                coeffs[k] = estimate_exp(&x, &y);
                nonlinear += 1;
            }
            None => coeffs[k][0] = -1.0,
        }
    }
    (coeffs, nonlinear)
}

/// The per-channel extrapolation fits and nonlinear count for one LUT set
/// (`_init_unbounded_coeffs`), exposed for colorin's input TRCs.
#[must_use]
pub fn unbounded_coeffs(luts: &[Option<Vec<f32>>; 3], lutsize: usize) -> ([[f32; 3]; 3], bool) {
    let (coeffs, nonlinear) = init_unbounded(luts, lutsize);
    (coeffs, nonlinear > 0)
}

/// Mix, verbatim `mixf` (`math.h:154-161`): endpoint early exits keep
/// `a == 0`/`a == 1` bit-exact, everything else is one fused multiply-add.
fn mixf(x: f32, y: f32, a: f32) -> f32 {
    if a == 0.0 {
        return x;
    }
    if a == 1.0 {
        return y;
    }
    a.mul_add(y - x, x)
}

/// `extrapolate_lut` (`iop_profile.h:335-346`).
#[must_use]
pub fn extrapolate_lut(lut: &[f32], v: f32, lutsize: usize) -> f32 {
    #[expect(clippy::cast_precision_loss)]
    // lutsize <= 65536: exact in f32.
    let ft = (v * ((lutsize - 1) as f32)).clamp(0.0, (lutsize - 1) as f32);
    let t = if ft < (lutsize - 2) as f32 {
        ft as usize
    } else {
        lutsize - 2
    };
    let f = ft - t as f32;
    let l1 = lut[t];
    let l2 = lut[t + 1];
    mixf(l1, l2, f)
}
/// `dt_iop_estimate_exp` (`imageop_math.h:106-138`).
#[must_use]
pub fn estimate_exp(x: &[f32; 4], y: &[f32; 4]) -> [f32; 3] {
    let x0 = x[3];
    let y0 = y[3];
    let mut g = 0.0f32;
    let mut cnt = 0u32;
    for k in 0..3 {
        let yy = y[k] / y0;
        let xx = x[k] / x0;
        if yy > 0.0 && xx > 0.0 {
            g += (y[k] / y0).ln() / (x[k] / x0).ln();
            cnt += 1;
        }
    }
    if cnt > 0 {
        #[expect(clippy::cast_precision_loss)]
        // cnt is 3 at most.
        {
            g *= 1.0 / (cnt as f32);
        }
    } else {
        g = 1.0;
    }
    [1.0 / x0, y0, g]
}

/// `dt_iop_eval_exp` (`imageop_math.h:141-144`).
#[must_use]
pub fn eval_exp(coeff: [f32; 3], x: f32) -> f32 {
    coeff[1] * (x * coeff[0]).powf(coeff[2])
}

/// `dt_ioppr_apply_trc` (`iop_profile.h:368-381`).
fn apply_trc(
    input: [f32; 4],
    luts: &[Option<Vec<f32>>; 3],
    coeffs: &[[f32; 3]; 3],
    lutsize: usize,
) -> [f32; 4] {
    let mut out = input;
    for c in 0..3 {
        out[c] = match &luts[c] {
            Some(lut) => {
                if input[c] < 1.0 {
                    extrapolate_lut(lut, input[c], lutsize)
                } else {
                    eval_exp(coeffs[c], input[c])
                }
            }
            None => input[c],
        };
    }
    out
}

/// `dt_ioppr_encode_rgb` (`iop_profile.h:396-412`): the output TRC.
#[must_use]
pub fn encode_rgb(input: [f32; 4], info: &ProfileInfo) -> [f32; 4] {
    let mut out = apply_trc(input, &info.lut_out, &info.unbounded_out, info.lutsize);
    out[3] = input[3];
    out
}

/// `dt_ioppr_decode_rgb` (`iop_profile.h:378-394`): the input TRC.
#[must_use]
pub fn decode_rgb(input: [f32; 4], info: &ProfileInfo) -> [f32; 4] {
    let mut out = apply_trc(input, &info.lut_in, &info.unbounded_in, info.lutsize);
    out[3] = input[3];
    out
}

/// What colorin's process reads from a working profile
/// (`dt_iop_order_iccprofile_info_t`, `iop_profile.h:38-58`).
#[derive(Debug, Clone)]
pub struct ProfileInfo {
    /// RGB-to-XYZ (input direction).
    pub matrix_in: Mat3,
    /// XYZ-to-RGB (output direction).
    pub matrix_out: Mat3,
    /// Transposed input matrix, for [`crate::lab::apply_transposed`].
    pub matrix_in_transposed: Mat3,
    /// Transposed output matrix.
    pub matrix_out_transposed: Mat3,
    /// Input TRCs.
    pub lut_in: [Option<Vec<f32>>; 3],
    /// Output TRCs.
    pub lut_out: [Option<Vec<f32>>; 3],
    /// Input extrapolation fits.
    pub unbounded_in: [[f32; 3]; 3],
    /// Output extrapolation fits.
    pub unbounded_out: [[f32; 3]; 3],
    /// Whether any input TRC is non-linear.
    pub nonlinearlut: bool,
    /// LUT size used for [`Self::lut_in`] / [`Self::lut_out`].
    pub lutsize: usize,
}

/// `_ioppr_generate_profile_info` (`iop_profile.c:472-577`), the half
/// colorin uses: both matrices must extract, then the TRCs become LUTs.
/// [`None`] is upstream's non-matrix profile (`_mark_as_nonmatrix_profile`).
#[must_use]
pub fn profile_info(profile: &Profile, lutsize: usize) -> Option<ProfileInfo> {
    let input = get_matrix_from_profile(profile, true, lutsize).ok()?;
    let output = get_matrix_from_profile(profile, false, lutsize).ok()?;
    let (unbounded_in, nonlinear) = init_unbounded(&input.luts, lutsize);
    let (unbounded_out, _) = init_unbounded(&output.luts, lutsize);
    Some(ProfileInfo {
        matrix_in_transposed: transpose(&input.matrix),
        matrix_out_transposed: transpose(&output.matrix),
        matrix_in: input.matrix,
        matrix_out: output.matrix,
        lut_in: input.luts,
        lut_out: output.luts,
        unbounded_in,
        unbounded_out,
        nonlinearlut: nonlinear > 0,
        lutsize,
    })
}

/// Matrix product of two padded matrices, re-exported for colorin's
/// `rgb_matrix = work.matrix_out * cmatrix`.
#[must_use]
pub fn mat_mul(m1: &Mat3, m2: &Mat3) -> Mat3 {
    mul(m1, m2)
}

/// A float RGBA lcms2 transform, shareable across threads (lcms2 transforms
/// are read-only after creation; upstream calls `cmsDoTransform` from its
/// parallel row loop the same way).
pub type RgbaTransform = Transform<[f32; 4], [f32; 4], GlobalContext, lcms2::AllowCache>;

/// Builds one float RGBA transform (`cmsCreateTransform`, flags 0 like
/// upstream's `commit_params`).
///
/// # Errors
///
/// The lcms2 error string when the profiles cannot be linked.
pub fn rgba_transform(
    input: &Profile,
    input_format: PixelFormat,
    output: &Profile,
    output_format: PixelFormat,
    intent: Intent,
) -> Result<RgbaTransform, String> {
    Transform::new(input, input_format, output, output_format, intent)
        .map_err(|err| err.to_string())
}

/// Whether a profile's color space is RGB (`cmsGetColorSpace == cmsSigRgbData`).
#[must_use]
pub fn is_rgb(profile: &Profile) -> bool {
    profile.color_space() == lcms2::ColorSpaceSignature::RgbData
}

/// XYZ profile color space (`cmsSigXYZData`), the one non-RGB input format
/// colorin accepts.
#[must_use]
pub fn is_xyz(profile: &Profile) -> bool {
    profile.color_space() == lcms2::ColorSpaceSignature::XYZData
}

/// RGB norm selector (`dt_iop_rgb_norms_t`, `rgb_norms.h:23-32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RgbNorm {
    /// `DT_RGB_NORM_NONE`.
    None = 0,
    /// `DT_RGB_NORM_LUMINANCE`.
    Luminance = 1,
    /// `DT_RGB_NORM_MAX`.
    Max = 2,
    /// `DT_RGB_NORM_AVERAGE`.
    Average = 3,
    /// `DT_RGB_NORM_SUM`.
    Sum = 4,
    /// `DT_RGB_NORM_NORM`.
    Norm = 5,
    /// `DT_RGB_NORM_POWER`.
    Power = 6,
}

impl RgbNorm {
    /// Maps a stored norm code; unknown codes read as average, like
    /// upstream's trailing `else` leg (`rgb_norms.h:71`).
    #[must_use]
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => Self::None,
            1 => Self::Luminance,
            2 => Self::Max,
            4 => Self::Sum,
            5 => Self::Norm,
            6 => Self::Power,
            // 3 and unknown codes read as average, like upstream's
            // trailing `else` leg (`rgb_norms.h:71`).
            _ => Self::Average,
        }
    }
}

/// Luminance with constant camera coefficients
/// (`dt_camera_rgb_luminance`, `colorspaces_inline_conversions.h:713-716`):
/// the `LUMINANCE` leg when no work profile is attached.
#[must_use]
pub fn camera_luminance(pixel: [f32; 4]) -> f32 {
    pixel[0] * 0.222_504_5 + pixel[1] * 0.716_878_6 + pixel[2] * 0.060_616_9
}

/// Matrix luminance with an optional TRC decode
/// (`dt_ioppr_get_rgb_matrix_luminance`, `iop_profile.h:437-460`): the
/// `LUMINANCE` leg when a work profile is attached. A `None` channel reads
/// as linear, which is upstream's `lut[c][0] < 0` marker leg (`apply_trc`
/// passes the channel through; `curve_luts` stores `None` exactly for
/// linear TRCs).
#[must_use]
pub fn matrix_luminance(pixel: [f32; 4], info: &ProfileInfo) -> f32 {
    if info.nonlinearlut {
        let linear = apply_trc(pixel, &info.lut_in, &info.unbounded_in, info.lutsize);
        info.matrix_in[1][0] * linear[0]
            + info.matrix_in[1][1] * linear[1]
            + info.matrix_in[1][2] * linear[2]
    } else {
        info.matrix_in[1][0] * pixel[0]
            + info.matrix_in[1][1] * pixel[1]
            + info.matrix_in[1][2] * pixel[2]
    }
}

/// The float nearest to 1/3 (`DT_ONE_THIRD`, `math.h:31-42`): upstream's
/// `mean3f` multiplies by it; dividing by 3 lands 1 ulp away for some sums.
const DT_ONE_THIRD: f32 = f32::from_bits(0x3eaa_aaab); // 0x1.555556p-2f

/// Pixel norm (`dt_rgb_norm`, `rgb_norms.h:34-73`). `MAX` reads through
/// `f32::max` twice: same maxNum semantics as upstream's `fmaxf` nesting
/// (a NaN input picks the other lane on both sides; NaN payload bits may
/// still differ, so gates keep NaN out).
#[must_use]
pub fn rgb_norm(pixel: [f32; 4], norm: RgbNorm, profile: Option<&ProfileInfo>) -> f32 {
    match norm {
        RgbNorm::None | RgbNorm::Average => (pixel[0] + pixel[1] + pixel[2]) * DT_ONE_THIRD,
        RgbNorm::Luminance => match profile {
            Some(info) => matrix_luminance(pixel, info),
            None => camera_luminance(pixel),
        },
        RgbNorm::Max => pixel[0].max(pixel[1]).max(pixel[2]),
        RgbNorm::Sum => pixel[0] + pixel[1] + pixel[2],
        RgbNorm::Norm => (pixel[0] * pixel[0] + pixel[1] * pixel[1] + pixel[2] * pixel[2]).sqrt(),
        RgbNorm::Power => {
            let r = pixel[0] * pixel[0];
            let g = pixel[1] * pixel[1];
            let b = pixel[2] * pixel[2];
            let sum = r + g + b;
            if sum == 0.0 {
                0.0
            } else {
                (pixel[0] * r + pixel[1] * g + pixel[2] * b) / sum
            }
        }
    }
}

/// Middle-grey uncompensation (`dt_ioppr_uncompensate_middle_grey`,
/// `iop_profile.h:591-605`): the rgbcurve `compensate_middle_grey` leg.
/// `Lab(x * 100, 0, 0)` through XYZ, the transposed output matrix, and the
/// output TRC, returning the red channel. The HDR transfer leg is dead
/// here: the oracle's `dt_colorspaces_hdr_transfer` answers NONE and
/// product work profiles are never HDR.
#[must_use]
pub fn uncompensate_middle_grey(x: f32, info: &ProfileInfo) -> f32 {
    use crate::lab::lab_to_xyz;
    let xyz = lab_to_xyz([x * 100.0, 0.0, 0.0, 0.0]);
    let mut linear = crate::lab::apply_transposed(xyz, &info.matrix_out_transposed);
    linear[3] = 0.0;
    encode_rgb(linear, info)[0]
}
/// Middle-grey compensation (`dt_ioppr_compensate_middle_grey`,
/// `iop_profile.h:576-588`): the GUI-histogram direction of rgbcurve's
/// `compensate_middle_grey` switch. The pipe direction uses the reverse leg
/// above; this forward function only feeds the oracle gate. Grey `x`
/// through the input TRC, the transposed input matrix, and XYZ-to-Lab,
/// returning `L * 0.01`.
#[must_use]
pub fn compensate_middle_grey(x: f32, info: &ProfileInfo) -> f32 {
    use crate::lab::xyz_to_lab;
    let linear = decode_rgb([x, x, x, 0.0], info);
    let xyz = crate::lab::apply_transposed(linear, &info.matrix_in_transposed);
    xyz_to_lab(xyz)[0] * 0.01
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::indexing_slicing,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::needless_range_loop,
        clippy::manual_memcpy
    )]
    use super::{
        BuiltinProfile, LUT_SAMPLES, builtin_profile, create_xyzimatrix_profile,
        get_matrix_from_profile, profile_info,
    };

    #[test]
    fn extrapolate_lut_is_exact_at_both_endpoints() {
        let lut = [1.0f32, 2.0, 3.0, 4.0];
        // f == 0 and f == 1 take the `mixf` early exits, so both ends come
        // back bit-exact rather than through the fused rounding.
        assert_eq!(super::extrapolate_lut(&lut, 0.0, lut.len()), 1.0);
        assert_eq!(super::extrapolate_lut(&lut, 1.0, lut.len()), 4.0);
    }

    #[test]
    fn linear_rec2020_extracts_a_matrix_and_linear_luts() {
        let profile = builtin_profile(BuiltinProfile::LinearRec2020).expect("profile");
        let matrix = get_matrix_from_profile(&profile, true, LUT_SAMPLES).expect("matrix");
        assert!(matrix.matrix[0][0].is_finite());
        assert!(matrix.luts.iter().all(Option::is_none), "linear TRCs");
        let info = profile_info(&profile, LUT_SAMPLES).expect("info");
        assert!(!info.nonlinearlut);
        // Rec2020 red primary maps near (0.708, 0.292).
        let xyz = crate::lab::apply_transposed(
            [1.0, 0.0, 0.0, 0.0],
            &[
                [
                    info.matrix_in[0][0],
                    info.matrix_in[1][0],
                    info.matrix_in[2][0],
                    0.0,
                ],
                [
                    info.matrix_in[0][1],
                    info.matrix_in[1][1],
                    info.matrix_in[2][1],
                    0.0,
                ],
                [
                    info.matrix_in[0][2],
                    info.matrix_in[1][2],
                    info.matrix_in[2][2],
                    0.0,
                ],
            ],
        );
        let sum = xyz[0] + xyz[1] + xyz[2];
        assert!((xyz[0] / sum - 0.708).abs() < 1e-3, "x = {}", xyz[0] / sum);
    }

    #[test]
    fn srgb_has_a_nonlinear_lut() {
        let profile = builtin_profile(BuiltinProfile::Srgb).expect("profile");
        let info = profile_info(&profile, LUT_SAMPLES).expect("info");
        assert!(info.nonlinearlut);
        let lut = info.lut_in[0].as_ref().expect("sRGB TRC");
        assert_eq!(lut.len(), LUT_SAMPLES);
        // The profile's TRC is the sRGB linearization curve (device ->
        // linear): 0.5 -> ~0.214.
        assert!(
            (lut[LUT_SAMPLES / 2] - 0.2140).abs() < 2e-3,
            "lut = {}",
            lut[LUT_SAMPLES / 2]
        );
    }

    #[test]
    fn xyzimatrix_round_trips_the_matrix() {
        let mut cam_to_xyz = [0.0f32; 9];
        cam_to_xyz[0] = 0.5;
        cam_to_xyz[4] = 0.8;
        cam_to_xyz[8] = 0.9;
        cam_to_xyz[1] = 0.1;
        cam_to_xyz[3] = 0.05;
        let mut xyz_to_cam = [0.0f32; 9];
        for i in 0..9 {
            xyz_to_cam[i] = cam_to_xyz[i];
        }
        let profile = create_xyzimatrix_profile(&xyz_to_cam).expect("profile");
        let matrix = get_matrix_from_profile(&profile, true, LUT_SAMPLES).expect("matrix");
        let info = profile_info(&profile, LUT_SAMPLES).expect("info");
        // The two directions invert each other up to lcms2's colorant
        // quantization (s15Fixed16).
        let product = super::mul(&info.matrix_out, &info.matrix_in);
        for i in 0..3 {
            for j in 0..3 {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (product[i][j] - want).abs() < 1e-3,
                    "({i},{j}) = {}",
                    product[i][j]
                );
            }
        }
        assert!(matrix.matrix[0][0].is_finite());
    }
}
