// SPDX-License-Identifier: GPL-3.0-or-later
//! Upstream `exif.cc` decision trees as pure functions (`0217b5f1d5`).
//!
//! Extraction ([`crate::exif`]) feeds these what `kamadak-exif` can read
//! (standard tags); makernote-sourced slots always arrive [`None`] (the
//! crate parses no makernotes) and fall to upstream's defaults. Each
//! unreadable branch is registered on the slot that feeds it, and unit
//! tests pin the formulas with synthetic inputs. Float-domain note: the
//! vendor arms compute in `f32` throughout, while upstream's C promotes
//! some operands to `double` (`pow`, `fmax`, `/ 100.0`); the arms agree
//! with upstream to ~1 ulp and never execute in production (their slots
//! always read [`None`]) until a makernote reader lands.

/// Static crop-factor overrides (`dt_cropfactors[]`, `exif.cc:92-115`),
/// verbatim model names and values; matched after every computed leg.
pub const CROP_FACTORS: [(&str, f32); 7] = [
    ("Canon EOS 5D Mark IV", 1.0),
    ("Canon EOS 6D Mark II", 1.0),
    ("FinePix SL1000", 5.6),
    ("FinePix E550", 4.65),
    ("XF10", 1.5),
    ("FinePix S1", 5.6),
    ("FinePix HS10 HS11", 5.64),
];

/// Full-frame reference diagonal in mm, computed exactly like upstream's
/// `dt_fast_hypotf(36.0f, 24.0f)` (`sqrtf(x*x + y*y)`, `math.h:435`).
fn fullframe_diagonal_mm() -> f32 {
    (36.0f32 * 36.0 + 24.0 * 24.0).sqrt()
}

/// Aperture f-number (`exif.cc:2277-2285`): `FNumber` (photo, else image)
/// wins; else the APEX value converts as `2^(v/2)`. Pentax/Samsung `FNumber`
/// variants need makernotes and are unreadable. Absent all → 0.
#[must_use]
pub fn fill_aperture(photo: Option<f32>, image: Option<f32>, apex: Option<f32>) -> f32 {
    if let Some(v) = photo.or(image) {
        return v;
    }
    apex.map_or(0.0, |v| exp2f(v / 2.0))
}

/// `2^x` in `f32` (upstream's `exp2f`), the APEX conversion.
fn exp2f(x: f32) -> f32 {
    x.exp2()
}

/// Focal length in mm (`exif.cc:2325-2332`): photo, else image. The Canon
/// 4-count quirk reads a makernote tag and is unreadable, as are the
/// NikonLd/Minolta/Pentax/Casio variants. Absent → 0.
#[must_use]
pub fn fill_focal_length(photo: Option<f32>, image: Option<f32>) -> f32 {
    photo.or(image).unwrap_or(0.0)
}

/// Focal-plane resolution inputs for the diagonal leg.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FocalPlane {
    /// Pixels per unit, horizontal (`FocalPlaneXResolution`).
    pub x: Option<f32>,
    /// Pixels per unit, vertical (`FocalPlaneYResolution`).
    pub y: Option<f32>,
    /// Unit (`FocalPlaneResolutionUnit`): 2 = inch, 3 = cm, else as-is;
    /// absent reads 1 upstream, which converts nothing.
    pub unit: Option<u32>,
}

/// Image dimensions for the diagonal leg, in upstream's preference order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CropDims {
    /// `PixelXDimension` / `PixelYDimension`.
    pub pixel: (Option<u32>, Option<u32>),
    /// First `SubIFD` dims, already gated on `NewSubfileType == 0` upstream
    /// (`exif.cc:2383-2394`); [`None`] when absent or not primary.
    pub subifd: Option<(u32, u32)>,
    /// `ImageWidth` / `ImageLength` (last resort; often preview dims).
    pub image: (Option<u32>, Option<u32>),
}

/// Crop factor (`exif.cc:2331-2448`): 35mm ratio, else the focal-plane
/// diagonal (only when the 35mm leg explicitly zeroed the factor), else the
/// Olympus diagonal (makernote: unreadable, always skipped here), else the
/// static table overrides by model. No 35mm tag at all leaves the 1.0 init.
/// The 1.0/2.0 snap lives inside the diagonal leg only (`:2416-2417`).
#[must_use]
pub fn fill_crop(
    focal_length: f32,
    focal_35mm: Option<f32>,
    plane: FocalPlane,
    dims: CropDims,
    model: &str,
) -> f32 {
    let mut crop = 1.0;
    if let Some(mm_35) = focal_35mm {
        if mm_35 > 0.0 && focal_length > 0.0 {
            crop = mm_35 / focal_length;
        } else {
            crop = 0.0;
        }
    }
    if crop == 0.0 {
        crop = diagonal_crop(plane, dims);
    }
    // Olympus `FocalPlaneDiagonal` is a makernote tag: unreadable, skipped.
    for (name, factor) in CROP_FACTORS {
        if model == name {
            crop = factor;
            break;
        }
    }
    crop
}

/// Diagonal leg (`exif.cc:2342-2420`): sensor size from resolution and
/// dims, full-frame diagonal over sensor diagonal, snapped near 1.0/2.0.
/// Missing resolution or dims yield 0 ("no data").
fn diagonal_crop(plane: FocalPlane, dims: CropDims) -> f32 {
    let Some(x_res) = plane.x else {
        return 0.0;
    };
    let mut y_res = plane.y.unwrap_or(0.0);
    let mut x_res = x_res;
    match plane.unit.unwrap_or(1) {
        2 => {
            x_res /= 25.4;
            y_res /= 25.4;
        }
        3 => {
            x_res /= 10.0;
            y_res /= 10.0;
        }
        _ => {}
    }
    let (w, h) = pick_dims(dims);
    if w == 0 || h == 0 || x_res == 0.0 || y_res == 0.0 {
        return 0.0;
    }
    // `w/x_res` with u32/f32 operands; magnitudes stay far from overflow.
    #[expect(clippy::cast_precision_loss)]
    let (w_mm, h_mm) = (w as f32 / x_res, h as f32 / y_res);
    let sensor = (w_mm * w_mm + h_mm * h_mm).sqrt();
    if sensor == 0.0 {
        return 0.0;
    }
    let mut crop = fullframe_diagonal_mm() / sensor;
    if (1.0 - crop).abs() < 0.1 {
        crop = 1.0;
    }
    if (2.0 - crop).abs() < 0.1 {
        crop = 2.0;
    }
    crop
}

/// Dimension preference (`exif.cc:2366-2401`): pixel, else primary `SubIFD`,
/// else image tags.
fn pick_dims(dims: CropDims) -> (u32, u32) {
    // Upstream gates each leg on the width alone (`image_width == 0`);
    // a zero height then fails the later `width && height` check.
    let (w, h) = (dims.pixel.0.unwrap_or(0), dims.pixel.1.unwrap_or(0));
    if w != 0 {
        return (w, h);
    }
    if let Some((w, h)) = dims.subifd.filter(|d| d.0 != 0) {
        return (w, h);
    }
    (dims.image.0.unwrap_or(0), dims.image.1.unwrap_or(0))
}

/// Makernote-sourced focus readings. Extraction always yields
/// [`MakerFocus::none`] (`kamadak-exif` parses no makernotes); the slots
/// exist so unit tests pin each vendor formula with synthetic inputs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MakerFocus {
    /// Nikon Z lens gate: `NikonLd4.LensID != 0` (`exif.cc:2472-2492`).
    pub nikon_ld4_lens_id: Option<i64>,
    /// Nikon Z distance (`NikonLd4.FocusDistance2`, exiv2 ≥ 0.28.1: /256).
    pub nikon_ld4_focus2: Option<f32>,
    /// Nikon F distance (`NikonLd2/3.FocusDistance`, `Ld4` pre-0.28.1).
    pub nikon_focus: Option<f32>,
    /// Olympus numerator (`OlympusFi.FocusDistance`, mm, `/1000`).
    pub olympus_num: Option<i32>,
    /// Canon upper/lower (`CanonFi.FocusDistanceUpper/Lower`, `/100`).
    pub canon_upper: Option<f32>,
    /// Canon lower bound (averaged with the upper when sane).
    pub canon_lower: Option<f32>,
    /// Canon shot distance (`CanonSi.SubjectDistance`, `/100`).
    pub canon_subject: Option<f32>,
    /// Sony focus position (`Sony2Fp.FocusPosition2`, needs the 35mm tag).
    pub sony_focus_pos: Option<f32>,
}

impl MakerFocus {
    /// No makernote data: what extraction always produces.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            nikon_ld4_lens_id: None,
            nikon_ld4_focus2: None,
            nikon_focus: None,
            olympus_num: None,
            canon_upper: None,
            canon_lower: None,
            canon_subject: None,
            sony_focus_pos: None,
        }
    }
}

/// Focus distance in meters (`exif.cc:2472-2559`): Nikon Z, Nikon F,
/// Olympus, Canon-Fi, Canon-Si, standard `SubjectDistance` (photo, else
/// image), Sony — first present branch wins. Absent all → 0 (unknown).
/// The Minolta/Casio arms live inside exiv2's `subjectDistance` only and
/// are unreadable.
#[must_use]
pub fn fill_focus_distance(
    subject: Option<f32>,
    maker: MakerFocus,
    focal_35mm: Option<f32>,
) -> f32 {
    if maker.nikon_ld4_lens_id.is_some_and(|id| id != 0) {
        if let Some(v) = maker.nikon_ld4_focus2 {
            return 0.01 * 10.0f32.powf(v / 256.0 / 40.0);
        }
        // A Z lens without the distance tag ends the chain with nothing
        // (upstream's outer `if` matched, so no later arm runs).
        return 0.0;
    } else if let Some(v) = maker.nikon_focus {
        return 0.01 * 10.0f32.powf(v / 40.0);
    } else if let Some(nom) = maker.olympus_num {
        #[expect(clippy::cast_precision_loss)]
        let meters = 0.001 * nom as f32;
        return meters.max(0.0);
    } else if let Some(upper) = maker.canon_upper {
        // Upstream compares `(int)value` against `0xffff`; on sane finite
        // input the float comparison decides identically, without a cast.
        if upper <= 0.0 || upper >= 65535.0 {
            return 0.0;
        }
        let mut distance = upper / 100.0;
        if let Some(lower) = maker.canon_lower.filter(|l| *l > 0.0 && *l < 65535.0) {
            distance += lower / 100.0;
            distance /= 2.0;
        }
        return distance;
    } else if let Some(v) = maker.canon_subject {
        return v / 100.0;
    } else if let Some(v) = subject {
        return v;
    } else if let (Some(pos), Some(mm_35)) =
        (maker.sony_focus_pos.filter(|p| *p != 0.0), focal_35mm)
    {
        return (2.0f32.powf(pos / 16.0 - 5.0) + 1.0) * mm_35 / 1000.0;
    }
    0.0
}

/// Makernote-sourced highlight-preservation readings (`exif.cc:1947-2083`).
/// Extraction always yields [`MakerHilite::none`]; slots pin the vendor
/// table in tests. Sony DRO arms are upstream TODO no-ops (no fields).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MakerHilite {
    /// Canon ALO state: classic `LightingOpt[2]` wins, else CR3
    /// `AutoLightingOptimizer[0]` (upstream's if/else-if priority).
    pub canon_alo: Option<i64>,
    /// Canon highlight-tone priority (`HighlightTonePriority[0]`).
    pub canon_htp: Option<i64>,
    /// Fuji dynamic range (`DevelopmentDynamicRange` / `AutoDynamicRange`).
    pub fuji_dr: Option<i64>,
    /// Nikon HLG tone mode (`Nikon3.ColorSpace`; acts only when 4).
    pub nikon_colorspace: Option<i64>,
    /// Nikon active D-lighting (`Nikon3.ActiveDLighting`).
    pub nikon_adl: Option<i64>,
    /// Olympus gradation states (`Gradation[0..=3]`, 4th defaults 0).
    pub olympus_grad: Option<(i64, i64, i64, i64)>,
    /// Pentax expansion on/off (`DynamicRangeExpansion` value 0).
    pub pentax_on: Option<bool>,
}

impl MakerHilite {
    /// No makernote data: what extraction always produces.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            canon_alo: None,
            canon_htp: None,
            fuji_dr: None,
            nikon_colorspace: None,
            nikon_adl: None,
            olympus_grad: None,
            pentax_on: None,
        }
    }
}

/// Withheld exposure in EV (`exif.cc:1947-2083`): Canon ALO (own `if`),
/// then the HTP-headed else-if chain (HTP presence alone takes the chain,
/// adding only when its state is positive), then Fuji/Nikon-HLG/Nikon-ADL/
/// Olympus/Pentax. A present-but-unmatched tag stops the chain — except
/// Nikon HLG, whose `== 4` is part of the condition, so a non-4 value
/// falls through to ADL. Absent all → 0 (none).
#[must_use]
pub fn fill_highlight_preservation(maker: MakerHilite) -> f32 {
    let mut hilite = 0.0;
    if let Some(state) = maker.canon_alo {
        if state == 0 {
            hilite = 0.50;
        } else if state == 1 {
            hilite = 0.33;
        } else if state == 2 {
            hilite = 0.66;
        }
    }
    if let Some(state) = maker.canon_htp {
        if state > 0 {
            hilite += 1.0;
        }
    } else if let Some(dr) = maker.fuji_dr {
        if dr == 200 {
            hilite = 1.0;
        } else if dr == 400 {
            hilite = 2.0;
        }
    } else if maker.nikon_colorspace == Some(4) {
        hilite = 2.0;
    } else if let Some(adl) = maker.nikon_adl {
        hilite = match adl {
            3 => 0.33,
            5 => 0.66,
            7 => 1.00,
            8 => 1.10,
            9 => 1.20,
            10 => 1.30,
            11 => 1.33,
            _ => hilite,
        };
    } else if let Some((s1, s2, s3, s4)) = maker.olympus_grad {
        if s4 == 1 {
            hilite = 0.33;
        } else if s1 == -1 && s2 == -1 && s3 == 1 {
            hilite = 0.66;
        }
    } else if maker.pentax_on == Some(true) {
        hilite = 1.0;
    }
    hilite
}

/// DNG baseline exposure in EV (`exif.cc:1075-1098`): `BaselineExposure`
/// plus `BaselineExposureOffset`, clamped to ±10 EV at fill time, like
/// upstream. Neither tag → 0.
#[must_use]
pub fn fill_baseline_exposure(exposure: Option<f32>, offset: Option<f32>) -> f32 {
    match (exposure, offset) {
        (None, None) => 0.0,
        (a, b) => (a.unwrap_or(0.0) + b.unwrap_or(0.0)).clamp(-10.0, 10.0),
    }
}

/// Upstream's lens-name pretty print (`exif.cc:2740-2774`): Canon RF/RF-S
/// expansion, NIKKOR/TAMRON/VILTROX decapitalization, Sigma prefix from
/// `LensMake`. The makernote lens-ID chain and the `LensSpecification`
/// fallback are unreadable; the caller passes `Photo.LensModel`.
#[must_use]
pub fn prettify_lens(lens: &str, lens_make: Option<&str>) -> String {
    let mut out = lens.to_owned();
    if let Some(after) = out.strip_prefix("RF") {
        if let Some(rest) = after.strip_prefix('-') {
            let tail = rest.get(1..).unwrap_or("");
            out = format!("Canon RF-S {tail}");
        } else {
            out = format!("Canon RF {after}");
        }
    }
    for brand in ["NIKKOR ", "TAMRON ", "VILTROX"] {
        if let Some(rest) = out.strip_prefix(brand) {
            let head: String = brand.chars().take(1).collect();
            let lowered: String = brand.chars().skip(1).collect::<String>().to_lowercase();
            out = format!("{head}{lowered}{rest}");
            break;
        }
    }
    if lens_make == Some("SIGMA") && !out.eq_ignore_ascii_case("Sigma") {
        out = format!("Sigma {out}");
    }
    out
}

/// Trailing-space trim for Make/Model (`_find_exif_maker/model`,
/// `exif.cc:2179-2221`): cuts trailing spaces (and NULs, already stripped
/// at parse), keeps leading ones.
#[must_use]
pub fn trim_make_model(text: &str) -> &str {
    text.trim_end_matches([' ', '\0'])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        CROP_FACTORS, CropDims, FocalPlane, MakerFocus, MakerHilite, fill_aperture,
        fill_baseline_exposure, fill_crop, fill_focal_length, fill_focus_distance,
        fill_highlight_preservation, prettify_lens, trim_make_model,
    };

    fn plane(x: f32, y: f32, unit: u32) -> FocalPlane {
        FocalPlane {
            x: Some(x),
            y: Some(y),
            unit: Some(unit),
        }
    }

    fn dims(pixel: (u32, u32)) -> CropDims {
        CropDims {
            pixel: (Some(pixel.0), Some(pixel.1)),
            subifd: None,
            image: (None, None),
        }
    }

    #[test]
    fn aperture_prefers_fnumber_then_apex() {
        assert_eq!(fill_aperture(Some(1.2), Some(2.8), Some(6.0)), 1.2);
        assert_eq!(fill_aperture(None, Some(2.8), Some(6.0)), 2.8);
        assert!((fill_aperture(None, None, Some(6.0)) - 8.0).abs() < 1e-6);
        assert_eq!(fill_aperture(None, None, None).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn focal_length_prefers_photo() {
        assert_eq!(fill_focal_length(Some(50.0), Some(24.0)), 50.0);
        assert_eq!(fill_focal_length(None, Some(24.0)), 24.0);
        assert_eq!(fill_focal_length(None, None).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn crop_ratio_and_init() {
        let no_plane = FocalPlane::default();
        let no_dims = CropDims::default();
        assert_eq!(fill_crop(50.0, Some(50.0), no_plane, no_dims, "X"), 1.0);
        assert_eq!(fill_crop(45.0, Some(36.0), no_plane, no_dims, "X"), 0.8);
        // No 35mm tag at all: the 1.0 init survives (legs need crop == 0).
        assert_eq!(fill_crop(50.0, None, no_plane, no_dims, "X"), 1.0);
    }

    #[test]
    fn crop_diagonal_dng_shape_snaps_to_one() {
        // 5D3 DNG shape: 5920x3950 at 160/mm both axes (1600/cm).
        let dims = CropDims {
            pixel: (None, None),
            subifd: Some((5920, 3950)),
            image: (Some(256), Some(171)),
        };
        let crop = fill_crop(70.0, Some(0.0), plane(1600.0, 1600.0, 3), dims, "Y");
        assert_eq!(crop.to_bits(), 1.0f32.to_bits());
    }

    #[test]
    fn crop_diagonal_snaps_to_two() {
        let crop = fill_crop(
            20.0,
            Some(0.0),
            plane(100.0, 100.0, 1),
            dims((1730, 1300)),
            "Y",
        );
        assert_eq!(crop.to_bits(), 2.0f32.to_bits());
    }

    #[test]
    fn crop_diagonal_missing_data_yields_zero() {
        assert_eq!(
            fill_crop(
                20.0,
                Some(0.0),
                FocalPlane::default(),
                dims((1730, 1300)),
                "Y"
            )
            .to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            fill_crop(
                20.0,
                Some(0.0),
                plane(100.0, 100.0, 1),
                CropDims::default(),
                "Y"
            )
            .to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn crop_dim_preference_and_width_gate() {
        let plane = plane(100.0, 100.0, 1);
        // Pixel wins over SubIFD over image.
        let all = CropDims {
            pixel: (Some(1730), Some(1300)),
            subifd: Some((100, 100)),
            image: (Some(50), Some(50)),
        };
        assert_eq!(
            fill_crop(20.0, Some(0.0), plane, all, "Y").to_bits(),
            2.0f32.to_bits()
        );
        // Zero pixel width falls through to the SubIFD.
        let zero_pixel = CropDims {
            pixel: (Some(0), Some(1300)),
            subifd: Some((1730, 1300)),
            image: (None, None),
        };
        assert_eq!(
            fill_crop(20.0, Some(0.0), plane, zero_pixel, "Y").to_bits(),
            2.0f32.to_bits()
        );
        // Half-present SubIFD dims fail the leg with 0 (no fallthrough to
        // the image leg: the width already stopped there, like upstream).
        let half = CropDims {
            pixel: (None, None),
            subifd: Some((1730, 0)),
            image: (Some(1730), Some(1300)),
        };
        assert_eq!(
            fill_crop(20.0, Some(0.0), plane, half, "Y").to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn crop_static_table_overrides() {
        assert_eq!(CROP_FACTORS.len(), 7);
        let no_plane = FocalPlane::default();
        let no_dims = CropDims::default();
        // A listed model wins over the computed ratio ...
        assert_eq!(
            fill_crop(45.0, Some(36.0), no_plane, no_dims, "XF10").to_bits(),
            1.5f32.to_bits()
        );
        // ... and over the 1.0 init when no tag exists.
        assert_eq!(
            fill_crop(45.0, None, no_plane, no_dims, "FinePix SL1000").to_bits(),
            5.6f32.to_bits()
        );
        // Near-miss names do not match (the CC0 DNG is a 5D Mark III).
        assert_eq!(
            fill_crop(70.0, None, no_plane, no_dims, "Canon EOS 5D Mark III").to_bits(),
            1.0f32.to_bits()
        );
    }

    #[test]
    fn focus_distance_vendor_formulas() {
        let none = MakerFocus::none();
        assert_eq!(fill_focus_distance(Some(3.5), none, None), 3.5);
        assert_eq!(
            fill_focus_distance(None, none, None).to_bits(),
            0.0f32.to_bits()
        );
        let mut nikon = MakerFocus::none();
        nikon.nikon_focus = Some(40.0);
        assert!((fill_focus_distance(None, nikon, None) - 0.1).abs() < 1e-6);
        let mut olympus = MakerFocus::none();
        olympus.olympus_num = Some(1500);
        assert!((fill_focus_distance(None, olympus, None) - 1.5).abs() < 1e-6);
        let mut canon = MakerFocus::none();
        canon.canon_upper = Some(150.0);
        canon.canon_lower = Some(100.0);
        assert_eq!(fill_focus_distance(None, canon, None), 1.25);
        let mut canon_si = MakerFocus::none();
        canon_si.canon_subject = Some(250.0);
        assert_eq!(fill_focus_distance(None, canon_si, None), 2.5);
        let mut sony = MakerFocus::none();
        sony.sony_focus_pos = Some(16.0);
        assert!((fill_focus_distance(None, sony, Some(50.0)) - 0.053_125).abs() < 1e-6);
    }

    #[test]
    fn focus_distance_chain_order_and_guards() {
        // Nikon Z without the distance tag ends the chain with nothing,
        // even when a standard distance exists.
        let mut z_no_dist = MakerFocus::none();
        z_no_dist.nikon_ld4_lens_id = Some(7);
        assert_eq!(
            fill_focus_distance(Some(3.5), z_no_dist, None).to_bits(),
            0.0f32.to_bits()
        );
        // Insane Canon upper bounds zero out instead of averaging.
        let mut insane = MakerFocus::none();
        insane.canon_upper = Some(70000.0);
        insane.canon_lower = Some(100.0);
        assert_eq!(
            fill_focus_distance(None, insane, None).to_bits(),
            0.0f32.to_bits()
        );
        // Standard distance loses to any earlier makernote arm.
        let mut olympus = MakerFocus::none();
        olympus.olympus_num = Some(1500);
        assert!((fill_focus_distance(Some(3.5), olympus, None) - 1.5).abs() < 1e-6);
    }

    #[test]
    fn highlight_vendor_table() {
        assert_eq!(
            fill_highlight_preservation(MakerHilite::none()).to_bits(),
            0.0f32.to_bits()
        );
        for (state, want) in [(0, 0.50f32), (1, 0.33f32), (2, 0.66f32), (3, 0.0f32)] {
            let mut maker = MakerHilite::none();
            maker.canon_alo = Some(state);
            assert_eq!(fill_highlight_preservation(maker).to_bits(), want.to_bits());
        }
        let mut htp = MakerHilite::none();
        htp.canon_alo = Some(0);
        htp.canon_htp = Some(1);
        assert_eq!(fill_highlight_preservation(htp).to_bits(), 1.5f32.to_bits());
        let mut fuji = MakerHilite::none();
        fuji.fuji_dr = Some(400);
        assert_eq!(
            fill_highlight_preservation(fuji).to_bits(),
            2.0f32.to_bits()
        );
        // Present-but-unmatched stops the else-if chain (Nikon arm skipped).
        let mut stopped = MakerHilite::none();
        stopped.fuji_dr = Some(100);
        stopped.nikon_adl = Some(7);
        assert_eq!(
            fill_highlight_preservation(stopped).to_bits(),
            0.0f32.to_bits()
        );
        let mut adl = MakerHilite::none();
        adl.nikon_adl = Some(7);
        assert_eq!(fill_highlight_preservation(adl).to_bits(), 1.0f32.to_bits());
        let mut hlg = MakerHilite::none();
        hlg.nikon_colorspace = Some(4);
        assert_eq!(fill_highlight_preservation(hlg).to_bits(), 2.0f32.to_bits());
        // HLG present-but-not-4 falls through to ADL (the chain exception).
        let mut fallthrough = MakerHilite::none();
        fallthrough.nikon_colorspace = Some(2);
        fallthrough.nikon_adl = Some(5);
        assert_eq!(
            fill_highlight_preservation(fallthrough).to_bits(),
            0.66f32.to_bits()
        );
        // HTP presence alone takes the chain head, blocking Fuji.
        let mut blocked = MakerHilite::none();
        blocked.canon_htp = Some(0);
        blocked.fuji_dr = Some(400);
        assert_eq!(
            fill_highlight_preservation(blocked).to_bits(),
            0.0f32.to_bits()
        );
        let mut oly = MakerHilite::none();
        oly.olympus_grad = Some((-1, -1, 1, 0));
        assert_eq!(
            fill_highlight_preservation(oly).to_bits(),
            0.66f32.to_bits()
        );
        let mut auto = MakerHilite::none();
        auto.olympus_grad = Some((0, 0, 0, 1));
        assert_eq!(
            fill_highlight_preservation(auto).to_bits(),
            0.33f32.to_bits()
        );
        let mut pentax = MakerHilite::none();
        pentax.pentax_on = Some(true);
        assert_eq!(
            fill_highlight_preservation(pentax).to_bits(),
            1.0f32.to_bits()
        );
    }

    #[test]
    fn baseline_sums_and_clamps() {
        assert_eq!(fill_baseline_exposure(Some(0.25), None), 0.25);
        assert_eq!(fill_baseline_exposure(Some(0.25), Some(0.5)), 0.75);
        assert_eq!(fill_baseline_exposure(Some(20.0), None), 10.0);
        assert_eq!(fill_baseline_exposure(Some(-20.0), Some(-20.0)), -10.0);
        assert_eq!(
            fill_baseline_exposure(None, None).to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn lens_pretty_print() {
        assert_eq!(
            prettify_lens("RF-S18-150mm F3.5-6.3", None),
            "Canon RF-S 18-150mm F3.5-6.3"
        );
        assert_eq!(
            prettify_lens("RF50mm F1.8 STM", None),
            "Canon RF 50mm F1.8 STM"
        );
        assert_eq!(
            prettify_lens("NIKKOR Z 14-24mm f/2.8 S", None),
            "Nikkor Z 14-24mm f/2.8 S"
        );
        assert_eq!(
            prettify_lens("TAMRON 28-75mm F2.8", None),
            "Tamron 28-75mm F2.8"
        );
        assert_eq!(
            prettify_lens("VILTROX 85mm F1.8", None),
            "Viltrox 85mm F1.8"
        );
        assert_eq!(
            prettify_lens("24-70mm F2.8 DG DN", Some("SIGMA")),
            "Sigma 24-70mm F2.8 DG DN"
        );
        assert_eq!(prettify_lens("Sigma", Some("SIGMA")), "Sigma");
        assert_eq!(prettify_lens("FE 50mm F1.2 GM", None), "FE 50mm F1.2 GM");
    }

    #[test]
    fn make_model_trim_is_trailing_only() {
        assert_eq!(trim_make_model("SONY   "), "SONY");
        assert_eq!(trim_make_model("  SONY"), "  SONY");
        assert_eq!(trim_make_model("ILCE-7RM5"), "ILCE-7RM5");
    }
}
