// SPDX-License-Identifier: GPL-3.0-or-later
//! One-way XMP fixtures for the oracle: strongly-typed params → darktable bytes.
//!
//! Layouts mirror the oracle binary (darktable 5.6.2, params `repr(C)` LE);
//! field tables live in `fixtures/oracle/README.md`. Future modules add one
//! [`DtParamsEncoder`] each; the document writer stays untouched.

use std::fmt::Write as _;

use lightamer_blend::BlendMode;
use lightamer_blend::mask::MaskOperator;

/// Encoder from strongly-typed module params to darktable's param blob.
///
/// Implementors write exactly the bytes the oracle binary `memcpy`s for
/// `(operation, modversion)`; see `fixtures/oracle/README.md`.
pub trait DtParamsEncoder {
    /// darktable operation name, e.g. `exposure`.
    fn operation(&self) -> &'static str;
    /// Module version the oracle binary expects.
    fn modversion(&self) -> u32;
    /// Little-endian param bytes, exactly `params_size` long.
    fn encode_le(&self) -> Vec<u8>;
}

/// Blend version/params every fixture entry carries (verbatim from the proven spike XMP).
pub const BLENDOP_VERSION: u32 = 10;
/// Compressed default blend blob; accepted as-is by the 5.6.2 oracle.
pub const BLENDOP_PARAMS: &str = "gz14eJxjYIAACQYYOOHEgAYY0QVwggZ7CB6pfNoAAEkgGQQ=";
/// Current blend params version: the verbatim `dt_develop_blend_params_t`
/// (`src/develop/blend.h:31`, pinned by the `blend-params` oracle entry).
pub const BLENDOP_VERSION_V15: u32 = 15;

/// `dt_develop_blend_colorspace_t` (`src/develop/blend.h:39-46`): the space
/// the blend operator works in, stored as `blend_cst` in the blob.
///
/// `CS_NONE (0)` is deliberately not exposed: `dt_develop_blend_process`
/// (`blend.c:1244-1275` and `:1344-1365`) falls through both its
/// `switch (blend_csp)` arms to `default: break;`, skipping the mask ×
/// opacity multiply and the blend operator, so the module's 100% output
/// passes through unmixed. The darkroom always stores a real space
/// (`dt_develop_blend_init_blend_parameters`, `blend.c:121-127`).
///
/// `Raw (1)` and `RgbScene (4)` land with the first wave that needs them;
/// `RgbScene` also rewrites four `blendif_boost_factors` to `-6.64385619f`
/// (`blend.c:100-119`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendColorspace {
    /// `DEVELOP_BLEND_CS_LAB` (2): Lab modules (`tonecurve`, ...).
    Lab = 2,
    /// `DEVELOP_BLEND_CS_RGB_DISPLAY` (3): RGB modules under
    /// `plugins/darkroom/workflow=none` (`exposure`, ...).
    RgbDisplay = 3,
}

/// Strongly-typed uniform blend settings for one history entry's
/// `blendop_params` blob (`dt_develop_blend_params_t`, v15, 420 bytes).
///
/// Only the uniform case this wave: `mask_mode`, `blend_cst`, `mode` and
/// `opacity` are settable, every other field carries `_default_blendop_params`
/// (`blend.c:41-64`) as rewritten by `dt_develop_blend_init_blend_parameters`
/// (`blend.c:121-127`), which stores the module's own blend colorspace.
/// The baseline migrates a bare `mask_mode = 1` entry to flexi (17) on read
/// and blends the same bytes (B14-0b probe).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendParams {
    /// `mask_mode`: 1 = uniform (`DEVELOP_MASK_ENABLED`); 17 = a drawn flexi
    /// mask (`DEVELOP_MASK_ENABLED | DEVELOP_MASK_FLEXI`).
    pub mask_mode: u32,
    /// Blend operator colorspace; `CS_NONE` would disable blending entirely.
    pub blend_cst: BlendColorspace,
    /// Mixing opacity in percent, darktable's unit.
    pub opacity: f32,
    /// `blend_mode` (offset 8): the blend operator, one of the twelve
    /// `DEVELOP_BLEND_*` codes (`src/develop/blend.h:50-96`); `Normal2`
    /// (0x18) writes what every fixture written before B14-2b carried.
    pub mode: BlendMode,
    /// `mask_id`: the drawn mask group this history entry blends through,
    /// `0` (`NO_MASKID`) for a uniform entry.
    pub mask_id: i32,
}

impl BlendParams {
    /// Uniform blend at this opacity in this colorspace: bare struct, no
    /// mask shapes.
    #[must_use]
    pub fn uniform(blend_cst: BlendColorspace, opacity: f32) -> Self {
        Self {
            mask_mode: 1,
            blend_cst,
            opacity,
            mode: BlendMode::Normal2,
            mask_id: 0,
        }
    }

    /// Drawn-mask blend: `mask_mode = 17` plus the group id the entry's
    /// `masks_history` rows carry.
    #[must_use]
    pub fn shaped(blend_cst: BlendColorspace, opacity: f32, mask_id: i32) -> Self {
        Self {
            mask_mode: 17,
            blend_cst,
            opacity,
            mode: BlendMode::Normal2,
            mask_id,
        }
    }

    /// These settings with another blend operator (builder form). `uniform`
    /// and `shaped` stay at `Normal2`, so every pre-B14-2b fixture keeps its
    /// bytes; only `blend_mode` at offset 8 moves.
    #[must_use]
    pub fn with_blend_mode(mut self, mode: BlendMode) -> Self {
        self.mode = mode;
        self
    }

    /// 420 little-endian bytes mirroring the verbatim struct; field offsets
    /// are pinned by `blend_blob_layout_matches_the_verbatim_tu`.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(420);
        out.extend_from_slice(&self.mask_mode.to_le_bytes()); // 0
        out.extend_from_slice(&(self.blend_cst as i32).to_le_bytes()); // 4 blend_cst
        out.extend_from_slice(&blend_mode_code(self.mode).to_le_bytes()); // 8 blend_mode
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 12 blend_parameter (unread in Lab / RGB display)
        out.extend_from_slice(&self.opacity.to_le_bytes()); // 16 opacity
        out.extend_from_slice(&0u32.to_le_bytes()); // 20 mask_combine = NORM_EXCL
        out.extend_from_slice(&self.mask_id.to_le_bytes()); // 24 mask_id
        out.extend_from_slice(&0u32.to_le_bytes()); // 28 blendif
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 32 feathering_radius
        out.extend_from_slice(&5u32.to_le_bytes()); // 36 feathering_guide = IN_AFTER_BLUR
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 40 blur_radius
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 44 contrast
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 48 brightness
        out.extend_from_slice(&0.0f32.to_le_bytes()); // 52 details
        out.extend_from_slice(&1u32.to_le_bytes()); // 56 feather_version
        out.extend_from_slice(&0u32.to_le_bytes()); // 60 mask_lock
        out.extend_from_slice(&0i32.to_le_bytes()); // 64 blend_mask_id = NO_MASKID
        for _ in 0..16 {
            // 68 + ch*16: blendif_parameters per channel {0, 0, 1, 1}
            out.extend_from_slice(&0.0f32.to_le_bytes());
            out.extend_from_slice(&0.0f32.to_le_bytes());
            out.extend_from_slice(&1.0f32.to_le_bytes());
            out.extend_from_slice(&1.0f32.to_le_bytes());
        }
        for _ in 0..16 {
            out.extend_from_slice(&0.0f32.to_le_bytes()); // 324 boost
        }
        out.extend_from_slice(&[0u8; 20]); // 388 raster_mask_source
        out.extend_from_slice(&0i32.to_le_bytes()); // 408 raster_mask_instance
        out.extend_from_slice(&(-1i32).to_le_bytes()); // 412 raster_mask_id = INVALID_MASKID
        out.extend_from_slice(&0i32.to_le_bytes()); // 416 raster_mask_invert = FALSE
        out
    }
}

/// The upstream `blend_mode` code of one wire mode (`src/develop/blend.h:50-96`).
/// Exhaustive on purpose: a new variant must not silently reuse a code.
fn blend_mode_code(mode: BlendMode) -> u32 {
    match mode {
        BlendMode::Normal2 => 0x18,
        BlendMode::Average => 0x05,
        BlendMode::Difference2 => 0x17,
        BlendMode::Bounded => 0x19,
        BlendMode::Lighten => 0x02,
        BlendMode::Darken => 0x03,
        BlendMode::Screen => 0x09,
        BlendMode::Multiply => 0x04,
        BlendMode::Add => 0x06,
        BlendMode::Subtract => 0x07,
        BlendMode::Overlay => 0x0A,
        BlendMode::SoftLight => 0x0B,
    }
}

/// The inverse of [`blend_mode_code`]; exact u32 match, so a code carrying
/// `DEVELOP_BLEND_REVERSE` (`0x8000_0000`) or any other out-of-set value
/// refuses instead of being masked to its low byte. Test-only: the writer
/// never needs to read a code back.
#[cfg(test)]
fn blend_mode_from_code(code: u32) -> Option<BlendMode> {
    Some(match code {
        0x18 => BlendMode::Normal2,
        0x05 => BlendMode::Average,
        0x17 => BlendMode::Difference2,
        0x19 => BlendMode::Bounded,
        0x02 => BlendMode::Lighten,
        0x03 => BlendMode::Darken,
        0x09 => BlendMode::Screen,
        0x04 => BlendMode::Multiply,
        0x06 => BlendMode::Add,
        0x07 => BlendMode::Subtract,
        0x0A => BlendMode::Overlay,
        0x0B => BlendMode::SoftLight,
        _ => return None,
    })
}

/// One history entry plus its blend blob: `None` writes the legacy default
/// (v10 + compressed), `Some` writes the entry's own v15 hex blob.
pub struct BlendEntry<'a> {
    /// The module params entry.
    pub encoder: &'a dyn DtParamsEncoder,
    /// The entry's own blend blob, if it carries one.
    pub blend: Option<BlendParams>,
}

/// Fixed `DateTimeOriginal` all fixtures carry (byte-stable output).
pub const FIXTURE_DATETIME: &str = "2026:11:25 00:00:00";

/// Strongly-typed `exposure` params (`dt_iop_exposure_params_t`, v7, 28 bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExposureParams {
    /// 0 = manual, 1 = deflicker.
    pub mode: i32,
    /// Black level correction.
    pub black: f32,
    /// Exposure correction in EV.
    pub exposure: f32,
    /// Deflicker percentile.
    pub percentile: f32,
    /// Deflicker target level.
    pub target_level: f32,
    /// Compensate exposure bias.
    pub compensate_bias: bool,
    /// Compensate highlight preservation.
    pub compensate_highlight: bool,
}

impl ExposureParams {
    /// Manual mode, +1 EV, spike-proven companion values.
    #[must_use]
    pub fn manual_plus_1ev() -> Self {
        Self {
            mode: 0,
            black: 0.0,
            exposure: 1.0,
            percentile: 50.0,
            target_level: -4.0,
            compensate_bias: false,
            compensate_highlight: true,
        }
    }
}

impl DtParamsEncoder for ExposureParams {
    fn operation(&self) -> &'static str {
        "exposure"
    }

    fn modversion(&self) -> u32 {
        7
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(28);
        out.extend_from_slice(&self.mode.to_le_bytes());
        out.extend_from_slice(&self.black.to_le_bytes());
        out.extend_from_slice(&self.exposure.to_le_bytes());
        out.extend_from_slice(&self.percentile.to_le_bytes());
        out.extend_from_slice(&self.target_level.to_le_bytes());
        out.extend_from_slice(&i32::from(self.compensate_bias).to_le_bytes());
        out.extend_from_slice(&i32::from(self.compensate_highlight).to_le_bytes());
        out
    }
}

/// Strongly-typed `flip` params (`dt_iop_flip_params_t`, v2, 4 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlipParams {
    /// `dt_image_orientation_t` bits; 2 = flip horizontally.
    pub orientation: u32,
}

impl FlipParams {
    /// Horizontal flip (`ORIENTATION_FLIP_X`).
    #[must_use]
    pub fn horizontal() -> Self {
        Self { orientation: 2 }
    }
    /// Any orientation bits (`dt_image_orientation_t`, 0..=7).
    #[must_use]
    pub fn from_bits(orientation: u32) -> Self {
        Self { orientation }
    }
}

impl DtParamsEncoder for FlipParams {
    fn operation(&self) -> &'static str {
        "flip"
    }

    fn modversion(&self) -> u32 {
        2
    }

    fn encode_le(&self) -> Vec<u8> {
        self.orientation.to_le_bytes().to_vec()
    }
}

/// Strongly-typed `crop` params (`dt_iop_crop_params_t`, v3, 24 bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropParams {
    /// Left edge as a fraction of the frame (`cx`).
    pub cx: f32,
    /// Top edge as a fraction of the frame (`cy`).
    pub cy: f32,
    /// Right edge as a fraction of the frame (`cw`).
    pub cw: f32,
    /// Bottom edge as a fraction of the frame (`ch`).
    pub ch: f32,
    /// Ratio numerator (`ratio_n`, -1 = freehand default).
    pub ratio_n: i32,
    /// Ratio denominator (`ratio_d`, -1 = freehand default).
    pub ratio_d: i32,
}

impl DtParamsEncoder for CropParams {
    fn operation(&self) -> &'static str {
        "crop"
    }

    fn modversion(&self) -> u32 {
        3
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(24);
        for edge in [self.cx, self.cy, self.cw, self.ch] {
            out.extend_from_slice(&edge.to_le_bytes());
        }
        out.extend_from_slice(&self.ratio_n.to_le_bytes());
        out.extend_from_slice(&self.ratio_d.to_le_bytes());
        out
    }
}

/// Strongly-typed `ashift` params (`dt_iop_ashift_params_t`, v5, 892 bytes).
///
/// Only the thirteen manual cells are typed; `cropmode` is fixed to 0
/// (`ASHIFT_CROP_OFF`: this build never computes an automatic crop, and
/// upstream's commit does not read it), and the saved-lines/quad arrays
/// stay zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AshiftParams {
    /// Rotation in degrees.
    pub rotation: f32,
    /// Vertical lens shift.
    pub lensshift_v: f32,
    /// Horizontal lens shift.
    pub lensshift_h: f32,
    /// Shear.
    pub shear: f32,
    /// Focal length in mm (`SPECIFIC` mode).
    pub f_length: f32,
    /// Crop factor (`SPECIFIC` mode).
    pub crop_factor: f32,
    /// Lens dependence (`SPECIFIC` mode).
    pub orthocorr: f32,
    /// Aspect adjust (`SPECIFIC` mode).
    pub aspect: f32,
    /// 0 = generic, anything else = specific.
    pub mode: i32,
    /// Crop-box left.
    pub cl: f32,
    /// Crop-box right.
    pub cr: f32,
    /// Crop-box top.
    pub ct: f32,
    /// Crop-box bottom.
    pub cb: f32,
}

impl DtParamsEncoder for AshiftParams {
    fn operation(&self) -> &'static str {
        "ashift"
    }

    fn modversion(&self) -> u32 {
        5
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(892);
        for value in [
            self.rotation,
            self.lensshift_v,
            self.lensshift_h,
            self.shear,
            self.f_length,
            self.crop_factor,
            self.orthocorr,
            self.aspect,
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.mode.to_le_bytes());
        // `cropmode` = ASHIFT_CROP_OFF; see the type docs.
        out.extend_from_slice(&0i32.to_le_bytes());
        for value in [self.cl, self.cr, self.ct, self.cb] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        // last_drawn_lines[200] + count + last_quad_lines[8].
        out.resize(892, 0);
        out
    }
}

/// Strongly-typed `rgbcurve` params (`dt_iop_rgbcurve_params_t`, v1, 516 bytes).
///
/// Three channels of twenty `(x, y)` node pairs (only the first `num[ch]`
/// entries are read upstream), node counts, spline type codes, the
/// linked/independent switch, the middle-grey switch, and the color
/// preservation code. Node slots past `num[ch]` encode zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbCurveParams {
    /// Node pairs per channel (`curve_nodes`).
    pub nodes: [[[f32; 2]; 20]; 3],
    /// Node counts per channel (`curve_num_nodes`).
    pub num: [i32; 3],
    /// Spline type codes per channel (`curve_type`): 0 cubic, 1 Catmull-Rom,
    /// 2 monotone Hermite.
    pub types: [i32; 3],
    /// 0 = linked, 1 = independent (`curve_autoscale`).
    pub autoscale: i32,
    /// Middle-grey compensation (`compensate_middle_grey`).
    pub compensate: i32,
    /// Color preservation (`preserve_colors`): 0 none, 1 luminance, 2 max,
    /// 3 average, 4 sum, 5 norm, 6 power.
    pub preserve: i32,
}

impl RgbCurveParams {
    /// Shipped defaults: two identity nodes per channel, monotone-Hermite,
    /// linked, no compensation, luminance preservation (`init`, v1).
    #[must_use]
    pub fn defaults() -> Self {
        let mut nodes = [[[0.0f32; 2]; 20]; 3];
        for ch in &mut nodes {
            ch[1] = [1.0, 1.0];
        }
        Self {
            nodes,
            num: [2, 2, 2],
            types: [2, 2, 2],
            autoscale: 0,
            compensate: 0,
            preserve: 1,
        }
    }

    /// S-curve sample: three unequally spaced nodes per channel, one spline
    /// kind each, independent arms, compensation on, max preservation.
    #[must_use]
    pub fn s_curve_sample() -> Self {
        let mut params = Self::defaults();
        params.nodes[0][0] = [0.0, 0.0];
        params.nodes[0][1] = [0.4, 0.3];
        params.nodes[0][2] = [1.0, 1.0];
        params.nodes[1][0] = [0.1, 0.05];
        params.nodes[1][1] = [0.5, 0.55];
        params.nodes[1][2] = [0.9, 0.95];
        params.nodes[2][0] = [0.0, 0.0];
        params.nodes[2][1] = [0.6, 0.5];
        params.nodes[2][2] = [1.0, 1.0];
        params.num = [3, 3, 3];
        params.types = [0, 1, 2];
        params.autoscale = 1;
        params.compensate = 1;
        params.preserve = 2;
        params
    }
}

impl DtParamsEncoder for RgbCurveParams {
    fn operation(&self) -> &'static str {
        "rgbcurve"
    }

    fn modversion(&self) -> u32 {
        1
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(516);
        for ch in &self.nodes {
            for pair in ch {
                out.extend_from_slice(&pair[0].to_le_bytes());
                out.extend_from_slice(&pair[1].to_le_bytes());
            }
        }
        for value in self.num {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in self.types {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.autoscale.to_le_bytes());
        out.extend_from_slice(&self.compensate.to_le_bytes());
        out.extend_from_slice(&self.preserve.to_le_bytes());
        out
    }
}

/// Strongly-typed `rgblevels` params (`dt_iop_rgblevels_params_t`, v1, 44 bytes).
///
/// One `[black, grey, white]` triplet per channel, the linked/independent
/// switch, and the color preservation code. Upstream reads no other field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbLevelsParams {
    /// 0 = linked, 1 = independent (`autoscale`).
    pub autoscale: i32,
    /// Color preservation (`preserve_colors`): 0 none, 1 luminance, 2 max,
    /// 3 average, 4 sum, 5 norm, 6 power.
    pub preserve: i32,
    /// Level triplets per channel (`levels[3][3]`, `[black, grey, white]`).
    pub levels: [[f32; 3]; 3],
}

impl RgbLevelsParams {
    /// Shipped defaults: every channel `0 / 0.5 / 1`, linked, luminance
    /// preservation (`init`, v1).
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            autoscale: 0,
            preserve: 1,
            levels: [[0.0, 0.5, 1.0], [0.0, 0.5, 1.0], [0.0, 0.5, 1.0]],
        }
    }

    /// Independent-arms sample: three distinct triplets, average
    /// preservation (every byte differs from [`Self::defaults`]).
    #[must_use]
    pub fn independent_sample() -> Self {
        Self {
            autoscale: 1,
            preserve: 3,
            levels: [[0.05, 0.4, 0.95], [0.1, 0.55, 0.9], [0.0, 0.6, 1.0]],
        }
    }
}

impl DtParamsEncoder for RgbLevelsParams {
    fn operation(&self) -> &'static str {
        "rgblevels"
    }

    fn modversion(&self) -> u32 {
        1
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(44);
        out.extend_from_slice(&self.autoscale.to_le_bytes());
        out.extend_from_slice(&self.preserve.to_le_bytes());
        for ch in &self.levels {
            for lane in ch {
                out.extend_from_slice(&lane.to_le_bytes());
            }
        }
        out
    }
}

/// Strongly-typed `tonecurve` params (`dt_iop_tonecurve_params_t`, v5, 520 bytes).
///
/// Three channels of twenty `(x, y)` node pairs (only the first `num[ch]`
/// entries are read upstream), node counts, spline type codes, the
/// saturation-handling mode, the unused preset slot, the a/b unbinding
/// switch, and the color preservation code. Node slots past `num[ch]`
/// encode zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneCurveParams {
    /// Node pairs per channel (`tonecurve`).
    pub nodes: [[[f32; 2]; 20]; 3],
    /// Node counts per channel (`tonecurve_nodes`).
    pub num: [i32; 3],
    /// Spline type codes per channel (`tonecurve_type`): 0 cubic,
    /// 1 Catmull-Rom, 2 monotone Hermite.
    pub types: [i32; 3],
    /// Saturation arm (`tonecurve_autoscale_ab`): 0 independent, 1 Lab,
    /// 2 XYZ, 3 RGB.
    pub autoscale: i32,
    /// Unused preset slot (`tonecurve_preset`): round-trips, never read.
    pub preset: i32,
    /// Two-sided a/b extrapolation (`tonecurve_unbound_ab`): 0 clamp, 1 fit.
    pub unbound: i32,
    /// Color preservation (`preserve_colors`): 0 none, 1 luminance, 2 max,
    /// 3 average, 4 sum, 5 norm, 6 power.
    pub preserve: i32,
}

impl ToneCurveParams {
    /// Shipped defaults: L two identity nodes, a/b three identity nodes
    /// with the midpoint, monotone-Hermite, RGB-linked, unbound a/b,
    /// average preservation (`init`, v5).
    #[must_use]
    pub fn defaults() -> Self {
        let mut nodes = [[[0.0f32; 2]; 20]; 3];
        nodes[0][1] = [1.0, 1.0];
        for channel in nodes.iter_mut().skip(1) {
            channel[1] = [0.5, 0.5];
            channel[2] = [1.0, 1.0];
        }
        Self {
            nodes,
            num: [2, 3, 3],
            types: [2, 2, 2],
            autoscale: 3,
            preset: 0,
            unbound: 1,
            preserve: 3,
        }
    }

    /// Independent-arms sample: three unequally spaced node groups, one
    /// spline kind each (every byte differs from [`Self::defaults`]).
    #[must_use]
    pub fn independent_sample() -> Self {
        let mut params = Self::defaults();
        params.nodes[0][1] = [0.4, 0.3];
        params.nodes[0][2] = [1.0, 1.0];
        params.nodes[1][0] = [0.0, 0.0];
        params.nodes[1][1] = [0.3, 0.35];
        params.nodes[1][2] = [0.7, 0.65];
        params.nodes[1][3] = [1.0, 1.0];
        params.nodes[2][0] = [0.0, 0.0];
        params.nodes[2][1] = [1.0, 1.0];
        params.num = [3, 4, 2];
        params.types = [0, 1, 2];
        params.autoscale = 0;
        params.unbound = 0;
        params.preserve = 0;
        params
    }
}

impl DtParamsEncoder for ToneCurveParams {
    fn operation(&self) -> &'static str {
        "tonecurve"
    }

    fn modversion(&self) -> u32 {
        5
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(520);
        for ch in &self.nodes {
            for pair in ch {
                out.extend_from_slice(&pair[0].to_le_bytes());
                out.extend_from_slice(&pair[1].to_le_bytes());
            }
        }
        for value in self.num {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in self.types {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.autoscale.to_le_bytes());
        out.extend_from_slice(&self.preset.to_le_bytes());
        out.extend_from_slice(&self.unbound.to_le_bytes());
        out.extend_from_slice(&self.preserve.to_le_bytes());
        out
    }
}

/// Strongly-typed `lens` params (`dt_iop_lens_params_t`, v10, 356 bytes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensParams {
    /// Correction method (0 = embedded, 1 = Lensfun, 2 = vignette-only).
    pub method: i32,
    /// `DT_IOP_LENS_MODFLAG_*` selector.
    pub modify_flags: i32,
    /// 0 = correct, 1 = distort.
    pub inverse: i32,
    /// Extra scale factor.
    pub scale: f32,
    /// Crop factor.
    pub crop: f32,
    /// Focal length in mm.
    pub focal: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focus distance in meters.
    pub distance: f32,
    /// Target geometry code.
    pub target_geom: i32,
    /// Camera name (`char[128]`, NUL-padded).
    pub camera: [u8; 128],
    /// Lens name (`char[128]`, NUL-padded).
    pub lens: [u8; 128],
    /// Manual TCA override switch.
    pub tca_override: bool,
    /// Manual TCA red/blue factors.
    pub tca_r: f32,
    /// Manual TCA blue factor.
    pub tca_b: f32,
    /// Embedded-metadata fine-tune quad.
    pub cor_dist_ft: f32,
    /// Embedded vignetting fine-tune.
    pub cor_vig_ft: f32,
    /// Embedded TCA-red fine-tune.
    pub cor_ca_r_ft: f32,
    /// Embedded TCA-blue fine-tune.
    pub cor_ca_b_ft: f32,
    /// Embedded v1 scale fine-tune (kept for compatibility).
    pub scale_md_v1: f32,
    /// Embedded-metadata algorithm version.
    pub md_version: i32,
    /// Embedded image scale.
    pub scale_md: f32,
    /// Whether the params were already computed (false = auto-resolve).
    pub has_been_set: bool,
    /// Manual vignette strength/radius/steepness.
    pub v_strength: f32,
    /// Manual vignette radius.
    pub v_radius: f32,
    /// Manual vignette steepness.
    pub v_steepness: f32,
}

impl LensParams {
    /// Lensfun auto-resolve: `method = LENSFUN`, everything else zero (the
    /// unset leg replaces the zeros from EXIF + the lensfun database).
    #[must_use]
    pub fn auto_lensfun() -> Self {
        Self {
            method: 1,
            modify_flags: 0,
            inverse: 0,
            scale: 0.0,
            crop: 0.0,
            focal: 0.0,
            aperture: 0.0,
            distance: 0.0,
            target_geom: 0,
            camera: [0u8; 128],
            lens: [0u8; 128],
            tca_override: false,
            tca_r: 0.0,
            tca_b: 0.0,
            cor_dist_ft: 0.0,
            cor_vig_ft: 0.0,
            cor_ca_r_ft: 0.0,
            cor_ca_b_ft: 0.0,
            scale_md_v1: 0.0,
            md_version: 0,
            scale_md: 0.0,
            has_been_set: false,
            v_strength: 0.0,
            v_radius: 0.0,
            v_steepness: 0.0,
        }
    }
}

impl DtParamsEncoder for LensParams {
    fn operation(&self) -> &'static str {
        "lens"
    }

    fn modversion(&self) -> u32 {
        10
    }

    fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(356);
        out.extend_from_slice(&self.method.to_le_bytes());
        out.extend_from_slice(&self.modify_flags.to_le_bytes());
        out.extend_from_slice(&self.inverse.to_le_bytes());
        out.extend_from_slice(&self.scale.to_le_bytes());
        out.extend_from_slice(&self.crop.to_le_bytes());
        out.extend_from_slice(&self.focal.to_le_bytes());
        out.extend_from_slice(&self.aperture.to_le_bytes());
        out.extend_from_slice(&self.distance.to_le_bytes());
        out.extend_from_slice(&self.target_geom.to_le_bytes());
        out.extend_from_slice(&self.camera);
        out.extend_from_slice(&self.lens);
        out.extend_from_slice(&i32::from(self.tca_override).to_le_bytes());
        out.extend_from_slice(&self.tca_r.to_le_bytes());
        out.extend_from_slice(&self.tca_b.to_le_bytes());
        out.extend_from_slice(&self.cor_dist_ft.to_le_bytes());
        out.extend_from_slice(&self.cor_vig_ft.to_le_bytes());
        out.extend_from_slice(&self.cor_ca_r_ft.to_le_bytes());
        out.extend_from_slice(&self.cor_ca_b_ft.to_le_bytes());
        out.extend_from_slice(&self.scale_md_v1.to_le_bytes());
        out.extend_from_slice(&self.md_version.to_le_bytes());
        out.extend_from_slice(&self.scale_md.to_le_bytes());
        out.extend_from_slice(&i32::from(self.has_been_set).to_le_bytes());
        out.extend_from_slice(&self.v_strength.to_le_bytes());
        out.extend_from_slice(&self.v_radius.to_le_bytes());
        out.extend_from_slice(&self.v_steepness.to_le_bytes());
        out.extend_from_slice(&0.0f32.to_le_bytes());
        out.extend_from_slice(&0.0f32.to_le_bytes());
        debug_assert_eq!(out.len(), 356);
        out
    }
}

/// One lowercase hex digit for a 4-bit nibble.
fn hex_nibble(nibble: u8) -> char {
    (match nibble {
        0..=9 => b'0' + nibble,
        _ => b'a' + (nibble - 10),
    }) as char
}

/// Lowercase hex of bytes (darktable's default XMP encoding).
#[must_use]
pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(hex_nibble(byte >> 4));
        out.push(hex_nibble(byte & 0xf));
    }
    out
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Emit a minimal darktable sidecar with per-entry blend blobs: changed
/// modules only, auto-presets off, no XML comments (a leading comment makes
/// darktable reject the whole file).
#[must_use]
pub fn emit_xmp_with_blends(derived_from: &str, entries: &[BlendEntry]) -> String {
    let mut doc = String::with_capacity(2048);
    doc.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    doc.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"XMP Core 4.4.0-Exiv2\">\n");
    doc.push_str(" <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    doc.push_str("  <rdf:Description rdf:about=\"\"\n");
    doc.push_str("    xmlns:exif=\"http://ns.adobe.com/exif/1.0/\"\n");
    doc.push_str("    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n");
    doc.push_str("    xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"\n");
    doc.push_str("    xmlns:darktable=\"http://darktable.sf.net/\"\n");
    let _ = writeln!(doc, "   exif:DateTimeOriginal=\"{FIXTURE_DATETIME}\"");
    doc.push_str("   xmp:Rating=\"0\"\n");
    let _ = writeln!(
        doc,
        "   xmpMM:DerivedFrom=\"{}\"",
        escape_attr(derived_from)
    );
    doc.push_str("   darktable:xmp_version=\"4\"\n");
    doc.push_str("   darktable:raw_params=\"0\"\n");
    doc.push_str("   darktable:auto_presets_applied=\"0\"\n");
    let _ = writeln!(doc, "   darktable:history_end=\"{}\">", entries.len());
    doc.push_str("   <darktable:masks_history>\n");
    doc.push_str("    <rdf:Seq/>\n");
    doc.push_str("   </darktable:masks_history>\n");
    doc.push_str("   <darktable:history>\n");
    doc.push_str("    <rdf:Seq>\n");
    for (num, entry) in entries.iter().enumerate() {
        let params = hex_lower(&entry.encoder.encode_le());
        doc.push_str("     <rdf:li\n");
        let _ = writeln!(doc, "      darktable:num=\"{num}\"");
        let _ = writeln!(
            doc,
            "      darktable:operation=\"{}\"",
            entry.encoder.operation()
        );
        doc.push_str("      darktable:enabled=\"1\"\n");
        let _ = writeln!(
            doc,
            "      darktable:modversion=\"{}\"",
            entry.encoder.modversion()
        );
        let _ = writeln!(doc, "      darktable:params=\"{params}\"");
        doc.push_str("      darktable:multi_name=\"\"\n");
        doc.push_str("      darktable:multi_priority=\"0\"\n");
        match &entry.blend {
            None => {
                let _ = writeln!(doc, "      darktable:blendop_version=\"{BLENDOP_VERSION}\"");
                let _ = writeln!(doc, "      darktable:blendop_params=\"{BLENDOP_PARAMS}\"/>");
            }
            Some(blend) => {
                let blob = hex_lower(&blend.encode_le());
                let _ = writeln!(
                    doc,
                    "      darktable:blendop_version=\"{BLENDOP_VERSION_V15}\""
                );
                let _ = writeln!(doc, "      darktable:blendop_params=\"{blob}\"/>");
            }
        }
    }
    doc.push_str("    </rdf:Seq>\n");
    doc.push_str("   </darktable:history>\n");
    doc.push_str("  </rdf:Description>\n");
    doc.push_str(" </rdf:RDF>\n");
    doc.push_str("</x:xmpmeta>\n");
    doc
}

/// Drawn-mask form type bits (`dt_masks_type_t`, `masks.h:36-52`).
pub mod mask_type {
    /// `DT_MASKS_CIRCLE` (`masks.h:39`).
    pub const CIRCLE: u32 = 1;
    /// `DT_MASKS_PATH` (`masks.h:40`).
    pub const PATH: u32 = 1 << 1;
    /// `DT_MASKS_GROUP` (`masks.h:41`).
    pub const GROUP: u32 = 1 << 2;
    /// `DT_MASKS_GRADIENT` (`masks.h:44`).
    pub const GRADIENT: u32 = 1 << 4;
    /// `DT_MASKS_ELLIPSE` (`masks.h:44`).
    pub const ELLIPSE: u32 = 1 << 5;
    /// `DT_MASKS_PARAMETRIC` (`masks.h:50`): a blendif member of a group.
    pub const PARAMETRIC: u32 = 1 << 9;
}

/// `dt_masks_point_circle_t` (`masks.h:232-238`): the center is normalized
/// by the image width/height, `radius`/`border` by `min(width, height)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircleMask {
    /// Center `[x, y]`, fractions of width/height.
    pub center: [f32; 2],
    /// Hard radius, fraction of the smaller side.
    pub radius: f32,
    /// Feathering width outside the hard radius, same unit.
    pub border: f32,
}

impl CircleMask {
    /// 16 little-endian bytes mirroring the verbatim point struct.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16);
        for value in [self.center[0], self.center[1], self.radius, self.border] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }
}

/// `dt_masks_point_gradient_t` (`masks.h:289-298`): anchor normalized by
/// width/height, `rotation` in degrees (the renderer takes `-rotation`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientMask {
    /// Anchor `[x, y]`, fractions of width/height.
    pub anchor: [f32; 2],
    /// Rotation in degrees.
    pub rotation: f32,
    /// Compression (the sigmoid width), >= 0.001 at render.
    pub compression: f32,
    /// Steepness, stored but unused by the ROI renderer.
    pub steepness: f32,
    /// Curvature.
    pub curvature: f32,
    /// `dt_masks_gradient_states_t`: linear or sigmoidal falloff.
    pub linear: bool,
}

impl GradientMask {
    /// 28 little-endian bytes mirroring the verbatim point struct.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(28);
        for value in [
            self.anchor[0],
            self.anchor[1],
            self.rotation,
            self.compression,
            self.steepness,
            self.curvature,
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        // DT_MASKS_GRADIENT_STATE_LINEAR = 1, SIGMOIDAL = 2 (`masks.h:180-184`).
        let state: i32 = if self.linear { 1 } else { 2 };
        out.extend_from_slice(&state.to_le_bytes());
        out
    }
}

/// One drawn shape of a mask group.
// One variant carries the 340-byte parametric point; this is a member-level
// value, not a hot per-pixel enum, so the size spread is fine.
#[expect(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum MaskShape {
    /// A `DT_MASKS_CIRCLE` form.
    Circle(CircleMask),
    /// A `DT_MASKS_GRADIENT` form.
    Gradient(GradientMask),
    /// A `DT_MASKS_ELLIPSE` form.
    Ellipse(EllipseMask),
    /// A `DT_MASKS_PATH` form: one point struct per node, in form order.
    Path(PathMask),
    /// A `DT_MASKS_PARAMETRIC` form: a blendif member with no geometry.
    Parametric(ParametricMask),
}

/// `dt_masks_point_ellipse_t` (`masks.h:240-247`): the center is normalized
/// by width/height, both radii and `border` by `min(width, height)`;
/// `flags` is `DT_MASKS_ELLIPSE_EQUIDISTANT` (0) or `_PROPORTIONAL` (1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EllipseMask {
    /// Center `[x, y]`, fractions of width/height.
    pub center: [f32; 2],
    /// Hard radii `[x, y]`, fractions of the smaller side.
    pub radius: [f32; 2],
    /// Rotation in degrees.
    pub rotation: f32,
    /// Feathering width outside the hard radii.
    pub border: f32,
    /// `DT_MASKS_ELLIPSE_PROPORTIONAL`: the border scales with the radius.
    pub proportional: bool,
}

impl EllipseMask {
    /// 28 little-endian bytes mirroring the verbatim point struct.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(28);
        for value in [
            self.center[0],
            self.center[1],
            self.radius[0],
            self.radius[1],
            self.rotation,
            self.border,
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        // DT_MASKS_ELLIPSE_EQUIDISTANT = 0, _PROPORTIONAL = 1 (`masks.h:200-204`).
        let flags: i32 = i32::from(self.proportional);
        out.extend_from_slice(&flags.to_le_bytes());
        out
    }
}

/// `dt_masks_point_parametric_t` (`blend.h:241-254`): a parametric
/// (blendif) member of a group, 340 bytes. It has no geometry; its mask is
/// the module's input / output pixels filtered through its own ranges, so
/// the point carries the ranges and nothing else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParametricMask {
    /// Active channel bits plus their polarity bits at `16..` (Lab L input
    /// is `1 << 0`, L output `1 << 4`).
    pub blendif: u32,
    /// Raw ranges, four per channel, 0..1 (L is a fraction of `L / 100`).
    pub parameters: [f32; 64],
    /// Per-channel `exp2` range boost; all zero for a Lab fixture.
    pub boost: [f32; 16],
    /// `dt_develop_blend_colorspace_t` the form was made in: 2 = Lab.
    pub colorspace: u32,
    /// Index into that colorspace's channel table; 0 = Lab L.
    pub channel: u32,
    /// GUI-only slider choice upstream (`dt_masks_param_view_t`); stored,
    /// never read by the renderer, so the fixtures keep 0.
    pub in_out: u32,
    /// Bit 0: the input range is off; bit 1: the output range is off.
    pub disabled: u32,
}

impl ParametricMask {
    /// 340 little-endian bytes mirroring the verbatim point struct: the
    /// active bits, 64 range floats, 16 boost floats, then the four words.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(340);
        out.extend_from_slice(&self.blendif.to_le_bytes());
        for value in &self.parameters {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.boost {
            out.extend_from_slice(&value.to_le_bytes());
        }
        for word in [self.colorspace, self.channel, self.in_out, self.disabled] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        debug_assert_eq!(out.len(), 340);
        out
    }
}

/// `dt_masks_point_path_t` (`masks.h:266-274`): the node position and its
/// incoming/outgoing Bezier controls are fractions of the image
/// width/height, the feather radii fractions of the smaller side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPoint {
    /// Node position `[x, y]`.
    pub corner: [f32; 2],
    /// Incoming Bezier control point.
    pub ctrl1: [f32; 2],
    /// Outgoing Bezier control point.
    pub ctrl2: [f32; 2],
    /// Feather radii `[incoming, outgoing]`.
    pub border: [f32; 2],
    /// Point state: upstream stores `dt_masks_points_states_t` as `int`,
    /// the same 4 little-endian bytes as this `u32`; the renderer never
    /// reads it, so no conversion exists here.
    pub state: u32,
}

impl PathPoint {
    /// 36 little-endian bytes mirroring the verbatim point struct, field
    /// order as stored upstream, `state` at offset 32.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(36);
        for value in [
            self.corner[0],
            self.corner[1],
            self.ctrl1[0],
            self.ctrl1[1],
            self.ctrl2[0],
            self.ctrl2[1],
            self.border[0],
            self.border[1],
        ] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.state.to_le_bytes());
        out
    }
}

/// One path form's point list: one point struct per node, in form order.
#[derive(Debug, Clone, PartialEq)]
pub struct PathMask {
    /// Outline nodes in form order.
    pub points: Vec<PathPoint>,
}

impl PathMask {
    /// `36 * n` little-endian bytes, one verbatim point struct per node.
    /// Callers pass a non-empty list: an empty form has no upstream meaning.
    #[must_use]
    pub fn encode_le(&self) -> Vec<u8> {
        debug_assert!(!self.points.is_empty(), "a path form needs nodes");
        let mut out = Vec::with_capacity(36 * self.points.len());
        for point in &self.points {
            out.extend_from_slice(&point.encode_le());
        }
        out
    }
}

impl MaskShape {
    /// The form's `dt_masks_type_t` bits.
    #[must_use]
    pub fn type_bits(&self) -> u32 {
        match self {
            MaskShape::Circle(_) => mask_type::CIRCLE,
            MaskShape::Gradient(_) => mask_type::GRADIENT,
            MaskShape::Ellipse(_) => mask_type::ELLIPSE,
            MaskShape::Path(_) => mask_type::PATH,
            MaskShape::Parametric(_) => mask_type::PARAMETRIC,
        }
    }

    /// The form's point blob: one point at masks version 7, or one point
    /// struct per path node.
    #[must_use]
    pub fn points_le(&self) -> Vec<u8> {
        match self {
            MaskShape::Circle(circle) => circle.encode_le(),
            MaskShape::Gradient(gradient) => gradient.encode_le(),
            MaskShape::Ellipse(ellipse) => ellipse.encode_le(),
            MaskShape::Path(path) => path.encode_le(),
            MaskShape::Parametric(parametric) => parametric.encode_le(),
        }
    }
}

/// One member of a drawn-mask group: the shape plus its fold settings.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskMember {
    /// The shape's own form id (must be > 0, distinct from the group's).
    pub formid: i32,
    /// The stored form name.
    pub name: &'static str,
    /// One drawn shape.
    pub shape: MaskShape,
    /// Fold opacity, 0..1 (the member's `opacity` field).
    pub opacity: f32,
    /// `DT_MASKS_STATE_INVERSE` on the member's group entry.
    pub invert: bool,
}

impl MaskMember {
    /// The member's `dt_masks_point_group_t` record (`masks.h:325-343`),
    /// masks version 7 layout, 240 bytes: `formid`, `parentid`, `state`,
    /// `opacity`, the zeroed 28-byte refinement, a 128-byte name, the group
    /// opacity and a 64-byte preset note.
    #[must_use]
    pub fn group_point_le(&self, parentid: i32) -> Vec<u8> {
        let mut out = Vec::with_capacity(240);
        out.extend_from_slice(&self.formid.to_le_bytes());
        out.extend_from_slice(&parentid.to_le_bytes());
        // DT_MASKS_STATE_INVERSE = 1 << 2, no combine bit in a flexi group.
        let state: i32 = if self.invert { 1 << 2 } else { 0 };
        out.extend_from_slice(&state.to_le_bytes());
        out.extend_from_slice(&self.opacity.to_le_bytes());
        out.extend_from_slice(&[0u8; 28]); // refinement: disabled, all zero
        out.extend_from_slice(&[0u8; 128]); // name
        out.extend_from_slice(&1.0f32.to_le_bytes()); // group_opacity (unused here)
        out.extend_from_slice(&[0u8; 64]); // preset_note
        debug_assert_eq!(out.len(), 240);
        out
    }
}

/// One drawn-mask group: the marker plus its members, written to
/// `darktable:masks_history` for the magnitude-0 history entry.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskGroup {
    /// The group's form id: the `mask_id` a shaped blend blob names.
    pub formid: i32,
    /// Member shapes in fold order.
    pub members: Vec<MaskMember>,
    /// How the members fold together: the marker's `DT_MASKS_STATE_FLEXI_*`
    /// bit (`masks.h:60-126`); none set is [`MaskOperator::Maximum`].
    pub operator: MaskOperator,
    /// `DT_MASKS_STATE_OP_INVERT` (`1 << 16`) on the marker: invert the
    /// folded mask before `group_opacity`. Not a member's `INVERSE` bit.
    pub invert_output: bool,
    /// The marker's `group_opacity` (offset 172): a multiplicative gain on
    /// the folded mask, applied after the output inversion; 1.0 is neutral.
    pub group_opacity: f32,
}

/// The pre-B14-1c group: maximum fold, no output inversion, unit opacity.
/// Hand-written because `f32`'s `Default` is 0.0, which would turn every
/// default group into an empty mask.
impl Default for MaskGroup {
    fn default() -> Self {
        Self {
            formid: 0,
            members: Vec::new(),
            operator: MaskOperator::Maximum,
            invert_output: false,
            group_opacity: 1.0,
        }
    }
}

/// The marker `state` bit naming `operator` (`masks.h:60-126`): none for the
/// default maximum.
fn operator_state_bit(operator: MaskOperator) -> i32 {
    match operator {
        MaskOperator::Maximum => 0,
        MaskOperator::Screen => 1 << 9,
        MaskOperator::Minimum => 1 << 12,
        MaskOperator::Product => 1 << 15,
        MaskOperator::Sum => 1 << 19,
        MaskOperator::Difference => 1 << 20,
        MaskOperator::Exclusion => 1 << 21,
    }
}

impl MaskGroup {
    /// The group form's point blob: the marker record
    /// (`DT_MASKS_STATE_GROUP_MARKER = 1 << 18`) followed by one record per
    /// member, all at masks version 7 (240 bytes each).
    #[must_use]
    pub fn group_points_le(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(240 * (1 + self.members.len()));
        // The marker carries the group's own settings: its id in its own
        // list, no parent, the fold operator and invert-output bits, opacity
        // 1 (the marker's own field is never read for the mask), then the
        // group opacity at offset 172.
        let state = (1i32 << 18)
            | operator_state_bit(self.operator)
            | if self.invert_output { 1 << 16 } else { 0 };
        out.extend_from_slice(&self.formid.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&state.to_le_bytes());
        out.extend_from_slice(&1.0f32.to_le_bytes());
        out.extend_from_slice(&[0u8; 28]);
        out.extend_from_slice(&[0u8; 128]);
        out.extend_from_slice(&self.group_opacity.to_le_bytes());
        out.extend_from_slice(&[0u8; 64]);
        for member in &self.members {
            out.extend_from_slice(&member.group_point_le(self.formid));
        }
        out
    }
}

/// One `darktable:masks_history` row: a stored form at masks version 7.
fn emit_mask_row(
    doc: &mut String,
    formid: i32,
    type_bits: u32,
    name: &str,
    points: &[u8],
    nb_points: usize,
) {
    // `masks_history.num` is the history entry the form belongs to; every
    // fixture carries one entry, so all rows sit at num 0.
    doc.push_str("    <rdf:li\n");
    doc.push_str("     darktable:mask_num=\"0\"\n");
    let _ = writeln!(doc, "     darktable:mask_id=\"{formid}\"");
    let _ = writeln!(doc, "     darktable:mask_type=\"{type_bits}\"");
    let _ = writeln!(doc, "     darktable:mask_name=\"{name}\"");
    doc.push_str("     darktable:mask_version=\"7\"\n");
    let _ = writeln!(doc, "     darktable:mask_points=\"{}\"", hex_lower(points));
    let _ = writeln!(doc, "     darktable:mask_nb=\"{nb_points}\"");
    // source[3] floats, zero: the shape's anchor pick, unused by rendering.
    let _ = writeln!(
        doc,
        "     darktable:mask_src=\"{}\"/>",
        hex_lower(&[0u8; 12])
    );
}

/// Emit the sidecar of [`emit_xmp_with_blends`] with the entry's drawn mask
/// group in `darktable:masks_history` (group row first, then its members).
///
/// The history entries themselves are byte-identical to
/// [`emit_xmp_with_blends`]; only the empty `<rdf:Seq/>` under
/// `masks_history` is replaced, so the two writers cannot drift.
///
/// # Panics
///
/// When the shared prologue's empty `masks_history` literal is gone: that is
/// a writer refactor that would silently drop the mask from the fixture.
#[must_use]
pub fn emit_xmp_with_masks(
    derived_from: &str,
    entries: &[BlendEntry],
    group: &MaskGroup,
) -> String {
    let mut rows = String::with_capacity(1024);
    emit_mask_row(
        &mut rows,
        group.formid,
        mask_type::GROUP,
        "group",
        &group.group_points_le(),
        1 + group.members.len(),
    );
    for member in &group.members {
        // A path member stores one point struct per node, so its row
        // carries the node count; every other shape stores one point.
        let nb_points = match &member.shape {
            MaskShape::Path(path) => path.points.len(),
            _ => 1,
        };
        emit_mask_row(
            &mut rows,
            member.formid,
            member.shape.type_bits(),
            member.name,
            &member.shape.points_le(),
            nb_points,
        );
    }
    let empty = "   <darktable:masks_history>\n    <rdf:Seq/>\n   </darktable:masks_history>\n";
    let filled = format!(
        "   <darktable:masks_history>\n    <rdf:Seq>\n{rows}    </rdf:Seq>\n   </darktable:masks_history>\n"
    );
    let mut doc = emit_xmp_with_blends(derived_from, entries);
    // The one literal the prologue writes; a miss would silently drop the
    // mask, so assert instead of returning an unshaped fixture.
    assert!(doc.contains(empty), "masks_history prologue drifted");
    doc = doc.replacen(empty, &filled, 1);
    doc
}

/// Emit a minimal darktable sidecar: changed modules only, auto-presets off,
/// no XML comments (a leading comment makes darktable reject the whole file).
#[must_use]
pub fn emit_xmp(derived_from: &str, entries: &[&dyn DtParamsEncoder]) -> String {
    let wrapped: Vec<BlendEntry> = entries
        .iter()
        .map(|encoder| BlendEntry {
            encoder: *encoder,
            blend: None,
        })
        .collect();
    emit_xmp_with_blends(derived_from, &wrapped)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Canonical file name the golden fixtures use.
    const GOLDEN_NAME: &str = "7RM5-LosslessCompressedLarge.ARW";

    fn fixture(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/oracle")
            .join(name);
        let text = std::fs::read_to_string(&path);
        assert!(text.is_ok(), "missing {name}");
        text.unwrap_or_default()
    }

    #[test]
    fn exposure_encodes_spike_hex() {
        let bytes = ExposureParams::manual_plus_1ev().encode_le();
        assert_eq!(bytes.len(), 28);
        assert_eq!(
            hex_lower(&bytes),
            "00000000000000000000803f00004842000080c00000000001000000"
        );
    }

    #[test]
    fn flip_encodes_orientation_bits() {
        assert_eq!(FlipParams::horizontal().encode_le(), vec![2, 0, 0, 0]);
    }

    #[test]
    fn flip_from_bits_encodes_any_direction() {
        let params = FlipParams::from_bits(5);
        assert_eq!(params.operation(), "flip");
        assert_eq!(params.modversion(), 2);
        assert_eq!(params.encode_le(), vec![5, 0, 0, 0]);
    }

    #[test]
    fn crop_encodes_v3_box_and_ratio() {
        let params = CropParams {
            cx: 0.25,
            cy: 0.25,
            cw: 0.75,
            ch: 0.75,
            ratio_n: -1,
            ratio_d: -1,
        };
        assert_eq!(params.operation(), "crop");
        assert_eq!(params.modversion(), 3);
        let bytes = params.encode_le();
        assert_eq!(bytes.len(), 24);
        assert_eq!(&bytes[0..4], &0.25f32.to_le_bytes());
        assert_eq!(&bytes[4..8], &0.25f32.to_le_bytes());
        assert_eq!(&bytes[8..12], &0.75f32.to_le_bytes());
        assert_eq!(&bytes[12..16], &0.75f32.to_le_bytes());
        assert_eq!(&bytes[16..20], &(-1i32).to_le_bytes());
        assert_eq!(&bytes[20..24], &(-1i32).to_le_bytes());
    }

    #[test]
    fn lens_auto_encodes_v10_unset_blob() {
        let params = LensParams::auto_lensfun();
        assert_eq!(params.operation(), "lens");
        assert_eq!(params.modversion(), 10);
        let bytes = params.encode_le();
        assert_eq!(bytes.len(), 356);
        assert_eq!(&bytes[0..4], &1i32.to_le_bytes());
        assert_eq!(&bytes[4..332], &vec![0u8; 328][..]);
        // `has_been_set` sits at byte 332..336 and reads false.
        assert_eq!(&bytes[332..336], &0i32.to_le_bytes());
        assert_eq!(&bytes[336..356], &vec![0u8; 20][..]);
        assert_eq!(hex_lower(&bytes).len(), 712);
    }

    #[test]
    fn lens_entry_emits_one_item_history() {
        let lens = LensParams::auto_lensfun();
        let doc = emit_xmp("DSCF0021.RAF", &[&lens]);
        assert!(doc.contains("darktable:history_end=\"1\""));
        assert!(doc.contains("darktable:operation=\"lens\""));
        assert!(doc.contains("darktable:modversion=\"10\""));
        assert!(doc.contains(&format!(
            "darktable:params=\"{}\"",
            hex_lower(&lens.encode_le())
        )));
    }

    #[test]
    fn g3_matches_golden_byte_for_byte() {
        let lens = LensParams::auto_lensfun();
        let doc = emit_xmp("DSCF0021.RAF", &[&lens]);
        assert_eq!(doc, fixture("expected-g3-lens.xmp"));
    }

    #[test]
    fn g1_matches_golden_byte_for_byte() {
        let exposure = ExposureParams::manual_plus_1ev();
        let doc = emit_xmp(GOLDEN_NAME, &[&exposure]);
        assert_eq!(doc, fixture("expected-g1-exposure.xmp"));
    }

    #[test]
    fn g2_matches_golden_byte_for_byte() {
        let exposure = ExposureParams::manual_plus_1ev();
        let flip = FlipParams::horizontal();
        let doc = emit_xmp(GOLDEN_NAME, &[&exposure, &flip]);
        assert_eq!(doc, fixture("expected-g2-exposure-flip.xmp"));
    }

    fn g12_document() -> String {
        let group = MaskGroup {
            formid: 1,
            members: vec![MaskMember {
                formid: 2,
                name: "circle",
                shape: MaskShape::Circle(CircleMask {
                    center: [0.5, 0.5],
                    radius: 0.25,
                    border: 0.05,
                }),
                opacity: 1.0,
                invert: false,
            }],
            ..MaskGroup::default()
        };
        let exposure = ExposureParams::manual_plus_1ev();
        emit_xmp_with_masks(
            GOLDEN_NAME,
            &[BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::shaped(BlendColorspace::RgbDisplay, 100.0, 1)),
            }],
            &group,
        )
    }

    #[test]
    fn g12_matches_golden_byte_for_byte() {
        assert_eq!(
            g12_document(),
            fixture("expected-g12-exposure-circle.xmp"),
            "g12 exposure+circle mask drifted"
        );
    }

    #[test]
    fn g13_matches_golden_byte_for_byte() {
        assert_eq!(
            g13_document(),
            fixture("expected-g13-exposure-ellipse.xmp"),
            "g13 exposure+ellipse mask drifted"
        );
    }

    fn g13_document() -> String {
        let group = MaskGroup {
            formid: 1,
            members: vec![MaskMember {
                formid: 2,
                name: "ellipse",
                shape: MaskShape::Ellipse(EllipseMask {
                    center: [0.5, 0.5],
                    radius: [0.30, 0.18],
                    rotation: 30.0,
                    border: 0.05,
                    proportional: false,
                }),
                opacity: 1.0,
                invert: false,
            }],
            ..MaskGroup::default()
        };
        let exposure = ExposureParams::manual_plus_1ev();
        emit_xmp_with_masks(
            GOLDEN_NAME,
            &[BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::shaped(BlendColorspace::RgbDisplay, 100.0, 1)),
            }],
            &group,
        )
    }

    #[test]
    fn ellipse_member_writes_the_28_byte_point_at_type_32() {
        let shape = MaskShape::Ellipse(EllipseMask {
            center: [0.5, 0.5],
            radius: [0.30, 0.18],
            rotation: 30.0,
            border: 0.05,
            proportional: false,
        });
        assert_eq!(shape.type_bits(), 32);
        let bytes = shape.points_le();
        assert_eq!(bytes.len(), 28);
        assert_eq!(&bytes[0..4], &0.5f32.to_le_bytes(), "center x");
        assert_eq!(&bytes[8..12], &0.30f32.to_le_bytes(), "radius x");
        assert_eq!(&bytes[16..20], &30.0f32.to_le_bytes(), "rotation");
        assert_eq!(&bytes[24..28], &0i32.to_le_bytes(), "equidistant flags");
        let proportional = MaskShape::Ellipse(EllipseMask {
            center: [0.5, 0.5],
            radius: [0.30, 0.18],
            rotation: 30.0,
            border: 0.05,
            proportional: true,
        });
        let prop_bytes = proportional.points_le();
        assert_eq!(&prop_bytes[..24], &bytes[..24], "flags are the last word");
        assert_eq!(
            &prop_bytes[24..28],
            &1i32.to_le_bytes(),
            "proportional flags"
        );
    }

    #[test]
    fn masks_history_rows_carry_the_group_then_its_member() {
        let aligned = g12_document();
        assert!(aligned.contains("darktable:mask_id=\"1\""), "group row");
        assert!(aligned.contains("darktable:mask_type=\"4\""), "group type");
        assert!(aligned.contains("darktable:mask_id=\"2\""), "member row");
        assert!(aligned.contains("darktable:mask_type=\"1\""), "circle type");
        assert!(
            aligned.contains("darktable:mask_version=\"7\""),
            "masks version"
        );
        // 240-byte group record + 16-byte circle record, hex encoded.
        let group_points = hex_lower(&{
            let group = MaskGroup {
                formid: 1,
                members: vec![MaskMember {
                    formid: 2,
                    name: "circle",
                    shape: MaskShape::Circle(CircleMask {
                        center: [0.5, 0.5],
                        radius: 0.25,
                        border: 0.05,
                    }),
                    opacity: 1.0,
                    invert: false,
                }],
                ..MaskGroup::default()
            };
            group.group_points_le()
        });
        assert_eq!(group_points.len(), (240 * 2) * 2, "group point bytes");
        assert!(
            aligned.contains(&group_points),
            "group points in the document"
        );
    }

    /// The default group marker, 240 bytes: formid 1, parentid 0,
    /// `DT_MASKS_STATE_GROUP_MARKER` (`1 << 18`), marker opacity 1, zeroed
    /// 28-byte refinement, empty 128-byte name, group opacity 1 at offset
    /// 172, zeroed 64-byte preset note. Spelled out by hand: the default
    /// bytes are the pre-B14-1c group and must not drift.
    const DEFAULT_MARKER_HEX: &str = concat!(
        "0100000000000000000004000000803f0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
        "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000803f00000000",
        "000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000",
    );

    #[test]
    fn default_group_marker_is_pinned_byte_for_byte() {
        let group = MaskGroup {
            formid: 1,
            members: vec![],
            ..MaskGroup::default()
        };
        let marker = group.group_points_le();
        assert_eq!(marker.len(), 240, "default group has only its marker");
        assert_eq!(hex_lower(&marker), DEFAULT_MARKER_HEX, "default marker");
    }

    /// The marker's `state` word (bytes 8..12), little-endian.
    fn marker_state_hex(group: &MaskGroup) -> String {
        hex_lower(&group.group_points_le()[8..12])
    }

    /// `1 << 18` (`DT_MASKS_STATE_GROUP_MARKER`) plus the operator's
    /// `DT_MASKS_STATE_FLEXI_*` bit, spelled out by hand (`masks.h:60-126`).
    #[test]
    fn operator_state_bits_are_pinned() {
        use lightamer_blend::mask::MaskOperator;
        for (operator, state) in [
            (MaskOperator::Maximum, "00000400"),
            (MaskOperator::Screen, "00020400"),
            (MaskOperator::Minimum, "00100400"),
            (MaskOperator::Product, "00800400"),
            (MaskOperator::Sum, "00000c00"),
            (MaskOperator::Difference, "00001400"),
            (MaskOperator::Exclusion, "00002400"),
        ] {
            let group = MaskGroup {
                operator,
                ..MaskGroup::default()
            };
            assert_eq!(marker_state_hex(&group), state, "{operator:?}");
        }
    }

    /// `DT_MASKS_STATE_OP_INVERT` is `1 << 16`; the member's own `INVERSE`
    /// (bit 2) never rides the marker.
    #[test]
    fn output_invert_sets_bit_16() {
        let group = MaskGroup {
            invert_output: true,
            ..MaskGroup::default()
        };
        assert_eq!(marker_state_hex(&group), "00000500");
    }

    /// The group opacity sits at offset 172 (4 + 4 + 4 + 4 + 28 + 128).
    #[test]
    fn group_opacity_rides_offset_172() {
        for (opacity, hex) in [(1.0f32, "0000803f"), (0.6, "9a99193f"), (0.0, "00000000")] {
            let group = MaskGroup {
                group_opacity: opacity,
                ..MaskGroup::default()
            };
            let marker = group.group_points_le();
            assert_eq!(hex_lower(&marker[172..176]), hex, "opacity {opacity}");
        }
    }

    /// Spelling the default out explicitly must not move a byte: the marker
    /// writes the operator's bit only when set.
    #[test]
    fn explicit_default_settings_write_the_pinned_marker() {
        let group = MaskGroup {
            formid: 1,
            members: vec![],
            operator: lightamer_blend::mask::MaskOperator::Maximum,
            invert_output: false,
            group_opacity: 1.0,
        };
        assert_eq!(hex_lower(&group.group_points_le()), DEFAULT_MARKER_HEX);
    }

    #[test]
    fn output_has_no_xml_comments() {
        let exposure = ExposureParams::manual_plus_1ev();
        let flip = FlipParams::horizontal();
        for doc in [
            emit_xmp(GOLDEN_NAME, &[&exposure]),
            emit_xmp(GOLDEN_NAME, &[&exposure, &flip]),
            emit_xmp(GOLDEN_NAME, &[]),
        ] {
            assert!(!doc.contains("<!--"), "XML comment leaked into XMP");
        }
    }

    #[test]
    fn interface_accepts_future_encoders() {
        struct Dummy;
        impl DtParamsEncoder for Dummy {
            fn operation(&self) -> &'static str {
                "dummy"
            }
            fn modversion(&self) -> u32 {
                1
            }
            fn encode_le(&self) -> Vec<u8> {
                vec![1, 2, 3, 4]
            }
        }
        let dummy = Dummy;
        let doc = emit_xmp("a.RAW", &[&dummy]);
        assert!(doc.contains("darktable:operation=\"dummy\""));
        assert!(doc.contains("darktable:params=\"01020304\""));
        assert!(doc.contains("darktable:history_end=\"1\""));
    }

    /// The golden fixture's parameter set (SPECIFIC mode, every cell nonzero
    /// except the fixed `cropmode`).
    fn ashift_sample() -> AshiftParams {
        AshiftParams {
            rotation: 3.0,
            lensshift_v: 0.2,
            lensshift_h: -0.15,
            shear: 0.05,
            f_length: 50.0,
            crop_factor: 1.5,
            orthocorr: 80.0,
            aspect: 1.25,
            mode: 1,
            cl: 0.05,
            cr: 0.95,
            ct: 0.1,
            cb: 0.9,
        }
    }

    /// Test-only decoder for the documented layout: proves the typed
    /// round trip and refuses any nonzero `cropmode`/tail.
    fn decode_ashift(bytes: &[u8]) -> Option<AshiftParams> {
        if bytes.len() != 892 {
            return None;
        }
        let field = |offset: usize| -> Option<f32> {
            let cell: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
            Some(f32::from_le_bytes(cell))
        };
        let mode = i32::from_le_bytes(bytes.get(32..36)?.try_into().ok()?);
        if bytes.get(36..40)? != [0, 0, 0, 0] {
            return None;
        }
        if bytes.get(56..)?.iter().any(|byte| *byte != 0) {
            return None;
        }
        Some(AshiftParams {
            rotation: field(0)?,
            lensshift_v: field(4)?,
            lensshift_h: field(8)?,
            shear: field(12)?,
            f_length: field(16)?,
            crop_factor: field(20)?,
            orthocorr: field(24)?,
            aspect: field(28)?,
            mode,
            cl: field(40)?,
            cr: field(44)?,
            ct: field(48)?,
            cb: field(52)?,
        })
    }

    #[test]
    fn ashift_blob_length_matches_the_verbatim_tu() {
        // The authoritative size is the transcribed TU's `params_size`; the
        // baseline silently falls back to disabled defaults on a mismatch.
        let params = ashift_sample();
        assert_eq!(params.encode_le().len(), 892);
        assert_eq!(lightamer_oracle::ashift_params_size(), 892);
    }

    #[test]
    fn ashift_encodes_manual_layout_and_round_trips() {
        let params = ashift_sample();
        assert_eq!(params.operation(), "ashift");
        assert_eq!(params.modversion(), 5);
        let bytes = params.encode_le();
        for (offset, value) in [
            (0, params.rotation),
            (4, params.lensshift_v),
            (8, params.lensshift_h),
            (12, params.shear),
            (16, params.f_length),
            (20, params.crop_factor),
            (24, params.orthocorr),
            (28, params.aspect),
            (40, params.cl),
            (44, params.cr),
            (48, params.ct),
            (52, params.cb),
        ] {
            assert_eq!(
                &bytes[offset..offset + 4],
                &value.to_le_bytes(),
                "field at {offset}"
            );
        }
        assert_eq!(&bytes[32..36], &params.mode.to_le_bytes());
        assert_eq!(&bytes[36..40], &0i32.to_le_bytes(), "cropmode is off");
        assert!(bytes[56..].iter().all(|byte| *byte == 0), "tail is zero");
        let decoded = decode_ashift(&bytes).expect("layout decodes");
        for (got, want) in [
            (decoded.rotation, params.rotation),
            (decoded.lensshift_v, params.lensshift_v),
            (decoded.lensshift_h, params.lensshift_h),
            (decoded.shear, params.shear),
            (decoded.f_length, params.f_length),
            (decoded.crop_factor, params.crop_factor),
            (decoded.orthocorr, params.orthocorr),
            (decoded.aspect, params.aspect),
            (decoded.cl, params.cl),
            (decoded.cr, params.cr),
            (decoded.ct, params.ct),
            (decoded.cb, params.cb),
        ] {
            assert_eq!(got.to_bits(), want.to_bits());
        }
        assert_eq!(decoded.mode, params.mode);
        assert_eq!(decoded, params);
    }

    #[test]
    fn g4_matches_golden_byte_for_byte() {
        let ashift = ashift_sample();
        let doc = emit_xmp(GOLDEN_NAME, &[&ashift]);
        assert_eq!(doc, fixture("expected-g4-ashift.xmp"));
    }

    /// Test-only decoder for the documented layout: node pairs, counts,
    /// codes, and switches at their clang-measured offsets; node slots past
    /// the count still decode (they encode zero).
    fn decode_rgbcurve(bytes: &[u8]) -> Option<RgbCurveParams> {
        if bytes.len() != 516 {
            return None;
        }
        let pair = |offset: usize| -> Option<[f32; 2]> {
            let x = f32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?);
            let y = f32::from_le_bytes(bytes.get(offset + 4..offset + 8)?.try_into().ok()?);
            Some([x, y])
        };
        let int = |offset: usize| -> Option<i32> {
            Some(i32::from_le_bytes(
                bytes.get(offset..offset + 4)?.try_into().ok()?,
            ))
        };
        let mut nodes = [[[0.0f32; 2]; 20]; 3];
        for (ch, channel) in nodes.iter_mut().enumerate() {
            for (k, slot) in channel.iter_mut().enumerate() {
                *slot = pair(ch * 160 + k * 8)?;
            }
        }
        let mut num = [0i32; 3];
        let mut types = [0i32; 3];
        for (ch, (n, t)) in num.iter_mut().zip(types.iter_mut()).enumerate() {
            *n = int(480 + ch * 4)?;
            *t = int(492 + ch * 4)?;
        }
        Some(RgbCurveParams {
            nodes,
            num,
            types,
            autoscale: int(504)?,
            compensate: int(508)?,
            preserve: int(512)?,
        })
    }

    #[test]
    fn rgbcurve_blob_layout_matches_the_verbatim_struct() {
        // clang-measured `sizeof`/`offsetof` (`dt_iop_rgbcurve_params_t` @
        // 0217b5f1d5: 516 bytes; channels stride 160; num 480, types 492,
        // autoscale 504, compensate 508, preserve 512).
        for params in [RgbCurveParams::defaults(), RgbCurveParams::s_curve_sample()] {
            assert_eq!(params.operation(), "rgbcurve");
            assert_eq!(params.modversion(), 1);
            let bytes = params.encode_le();
            assert_eq!(bytes.len(), 516);
            for (ch, channel) in params.nodes.iter().enumerate() {
                for (k, pair) in channel.iter().enumerate() {
                    let offset = ch * 160 + k * 8;
                    assert_eq!(
                        &bytes[offset..offset + 4],
                        &pair[0].to_le_bytes(),
                        "node x at {offset}"
                    );
                    assert_eq!(
                        &bytes[offset + 4..offset + 8],
                        &pair[1].to_le_bytes(),
                        "node y at {offset}"
                    );
                }
            }
            for (ch, (&n, &t)) in params.num.iter().zip(params.types.iter()).enumerate() {
                assert_eq!(&bytes[480 + ch * 4..484 + ch * 4], &n.to_le_bytes());
                assert_eq!(&bytes[492 + ch * 4..496 + ch * 4], &t.to_le_bytes());
            }
            assert_eq!(&bytes[504..508], &params.autoscale.to_le_bytes());
            assert_eq!(&bytes[508..512], &params.compensate.to_le_bytes());
            assert_eq!(&bytes[512..516], &params.preserve.to_le_bytes());
            let decoded = decode_rgbcurve(&bytes).expect("layout decodes");
            assert_eq!(decoded, params);
        }
        assert_eq!(decode_rgbcurve(&[0u8; 515]), None, "short blob refused");
        assert_eq!(decode_rgbcurve(&[0u8; 517]), None, "long blob refused");
        // A single-field tamper decodes to an isolated change: flipping the
        // first channel's type code moves only that field.
        let mut tampered = RgbCurveParams::defaults().encode_le();
        tampered[492] = 0;
        let decoded = decode_rgbcurve(&tampered).expect("tampered layout decodes");
        assert_eq!(decoded.types, [0, 2, 2]);
        assert_eq!(decoded.num, [2, 2, 2]);
        assert_eq!(decoded.autoscale, 0);
    }

    #[test]
    fn g5_matches_golden_byte_for_byte() {
        let rgbcurve = RgbCurveParams::defaults();
        let doc = emit_xmp(GOLDEN_NAME, &[&rgbcurve]);
        assert_eq!(doc, fixture("expected-g5-rgbcurve.xmp"));
    }

    #[test]
    fn g6_matches_golden_byte_for_byte() {
        let rgbcurve = RgbCurveParams::s_curve_sample();
        let doc = emit_xmp(GOLDEN_NAME, &[&rgbcurve]);
        assert_eq!(doc, fixture("expected-g6-rgbcurve.xmp"));
    }

    /// Test-only decoder for the documented layout: the two switches at
    /// their clang-measured offsets, then the three triplets.
    fn decode_rgblevels(bytes: &[u8]) -> Option<RgbLevelsParams> {
        if bytes.len() != 44 {
            return None;
        }
        // Degenerate triplets never encode: black must sit strictly below
        // white, grey inside the closed range, every lane finite.
        let lane = |offset: usize| -> Option<f32> {
            let value = f32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?);
            value.is_finite().then_some(value)
        };
        let int = |offset: usize| -> Option<i32> {
            Some(i32::from_le_bytes(
                bytes.get(offset..offset + 4)?.try_into().ok()?,
            ))
        };
        let autoscale = int(0)?;
        if autoscale != 0 && autoscale != 1 {
            return None;
        }
        let preserve = int(4)?;
        if !(0..=6).contains(&preserve) {
            return None;
        }
        let mut levels = [[0.0f32; 3]; 3];
        for (ch, channel) in levels.iter_mut().enumerate() {
            for (k, slot) in channel.iter_mut().enumerate() {
                *slot = lane(8 + ch * 12 + k * 4)?;
            }
            if !(slot_ok(channel)) {
                return None;
            }
        }
        Some(RgbLevelsParams {
            autoscale,
            preserve,
            levels,
        })
    }

    /// One decoded triplet is encodable: black below white, grey inside.
    fn slot_ok(triplet: &[f32; 3]) -> bool {
        triplet[0].is_finite()
            && triplet[1].is_finite()
            && triplet[2].is_finite()
            && triplet[0] < triplet[2]
            && triplet[1] >= triplet[0]
            && triplet[1] <= triplet[2]
    }

    #[test]
    fn rgblevels_blob_layout_matches_the_verbatim_struct() {
        // clang-measured `sizeof`/`offsetof` (`dt_iop_rgblevels_params_t` @
        // 0217b5f1d5: 44 bytes; autoscale 0, preserve 4, triplets from 8,
        // channel stride 12).
        let samples = [
            RgbLevelsParams::defaults(),
            RgbLevelsParams::independent_sample(),
        ];
        assert_ne!(samples[0].encode_le(), samples[1].encode_le());
        for params in samples {
            assert_eq!(params.operation(), "rgblevels");
            assert_eq!(params.modversion(), 1);
            let bytes = params.encode_le();
            assert_eq!(bytes.len(), 44);
            assert_eq!(&bytes[0..4], &params.autoscale.to_le_bytes());
            assert_eq!(&bytes[4..8], &params.preserve.to_le_bytes());
            for (ch, channel) in params.levels.iter().enumerate() {
                for (k, lane) in channel.iter().enumerate() {
                    let offset = 8 + ch * 12 + k * 4;
                    assert_eq!(&bytes[offset..offset + 4], &lane.to_le_bytes());
                }
            }
            let decoded = decode_rgblevels(&bytes).expect("layout decodes");
            assert_eq!(decoded, params);
        }
        assert_eq!(decode_rgblevels(&[0u8; 43]), None, "short blob refused");
        assert_eq!(decode_rgblevels(&[0u8; 45]), None, "long blob refused");
        // All-zero bytes decode the switch but refuse the triplets (black
        // is not below white), so only the length legs accept.
        assert_eq!(decode_rgblevels(&[0u8; 44]), None, "degenerate refused");
        // A single-field tamper decodes to an isolated change: bumping the
        // green grey moves only that lane.
        let mut tampered = RgbLevelsParams::defaults().encode_le();
        tampered[24..28].copy_from_slice(&0.75f32.to_le_bytes());
        let decoded = decode_rgblevels(&tampered).expect("tampered layout decodes");
        assert_eq!(decoded.levels[1], [0.0, 0.75, 1.0]);
        assert_eq!(decoded.levels[0], [0.0, 0.5, 1.0]);
        // Illegal switch codes refuse.
        let mut bad_switch = RgbLevelsParams::defaults().encode_le();
        bad_switch[0] = 2;
        assert_eq!(decode_rgblevels(&bad_switch), None, "autoscale refused");
        let mut bad_norm = RgbLevelsParams::defaults().encode_le();
        bad_norm[4] = 7;
        assert_eq!(decode_rgblevels(&bad_norm), None, "preserve refused");
    }

    #[test]
    fn g7_matches_golden_byte_for_byte() {
        let rgblevels = RgbLevelsParams::defaults();
        let doc = emit_xmp(GOLDEN_NAME, &[&rgblevels]);
        assert_eq!(doc, fixture("expected-g7-rgblevels.xmp"));
    }

    #[test]
    fn g8_matches_golden_byte_for_byte() {
        let rgblevels = RgbLevelsParams::independent_sample();
        let doc = emit_xmp(GOLDEN_NAME, &[&rgblevels]);
        assert_eq!(doc, fixture("expected-g8-rgblevels.xmp"));
    }

    /// Test-only decoder for the documented layout: three node blocks at
    /// their clang-measured offsets, then counts, codes, and switches.
    /// Node slots past the count still decode (they encode zero).
    fn decode_tonecurve(bytes: &[u8]) -> Option<ToneCurveParams> {
        if bytes.len() != 520 {
            return None;
        }
        let pair = |offset: usize| -> Option<[f32; 2]> {
            let x = f32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?);
            let y = f32::from_le_bytes(bytes.get(offset + 4..offset + 8)?.try_into().ok()?);
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            Some([x, y])
        };
        let int = |offset: usize| -> Option<i32> {
            Some(i32::from_le_bytes(
                bytes.get(offset..offset + 4)?.try_into().ok()?,
            ))
        };
        let mut nodes = [[[0.0f32; 2]; 20]; 3];
        for (ch, channel) in nodes.iter_mut().enumerate() {
            for (k, slot) in channel.iter_mut().enumerate() {
                *slot = pair(ch * 160 + k * 8)?;
            }
        }
        let mut num = [0i32; 3];
        let mut types = [0i32; 3];
        for (ch, (n, t)) in num.iter_mut().zip(types.iter_mut()).enumerate() {
            *n = int(480 + ch * 4)?;
            *t = int(492 + ch * 4)?;
            if !(1..=20).contains(n) || !(0..=2).contains(t) {
                return None;
            }
        }
        let autoscale = int(504)?;
        let preset = int(508)?;
        let unbound = int(512)?;
        let preserve = int(516)?;
        if !(0..=3).contains(&autoscale)
            || !(0..=1).contains(&unbound)
            || !(0..=6).contains(&preserve)
        {
            return None;
        }
        Some(ToneCurveParams {
            nodes,
            num,
            types,
            autoscale,
            preset,
            unbound,
            preserve,
        })
    }

    #[test]
    fn tonecurve_blob_layout_matches_the_verbatim_struct() {
        // clang-measured `sizeof`/`offsetof` (`dt_iop_tonecurve_params_t` @
        // 0217b5f1d5: 520 bytes; channels stride 160; num 480, types 492,
        // autoscale 504, preset 508, unbound 512, preserve 516).
        let samples = [
            ToneCurveParams::defaults(),
            ToneCurveParams::independent_sample(),
        ];
        assert_ne!(samples[0].encode_le(), samples[1].encode_le());
        for params in samples {
            assert_eq!(params.operation(), "tonecurve");
            assert_eq!(params.modversion(), 5);
            let bytes = params.encode_le();
            assert_eq!(bytes.len(), 520);
            for (ch, channel) in params.nodes.iter().enumerate() {
                for (k, pair) in channel.iter().enumerate() {
                    let offset = ch * 160 + k * 8;
                    assert_eq!(&bytes[offset..offset + 4], &pair[0].to_le_bytes());
                    assert_eq!(&bytes[offset + 4..offset + 8], &pair[1].to_le_bytes());
                }
            }
            for (ch, (&n, &t)) in params.num.iter().zip(params.types.iter()).enumerate() {
                assert_eq!(&bytes[480 + ch * 4..484 + ch * 4], &n.to_le_bytes());
                assert_eq!(&bytes[492 + ch * 4..496 + ch * 4], &t.to_le_bytes());
            }
            assert_eq!(&bytes[504..508], &params.autoscale.to_le_bytes());
            assert_eq!(&bytes[508..512], &params.preset.to_le_bytes());
            assert_eq!(&bytes[512..516], &params.unbound.to_le_bytes());
            assert_eq!(&bytes[516..520], &params.preserve.to_le_bytes());
            let decoded = decode_tonecurve(&bytes).expect("layout decodes");
            assert_eq!(decoded, params);
        }
        assert_eq!(decode_tonecurve(&[0u8; 519]), None, "short blob refused");
        assert_eq!(decode_tonecurve(&[0u8; 521]), None, "long blob refused");
        // All-zero bytes decode the switches but refuse the counts (zero is
        // outside 1..=20), so only the length legs accept.
        assert_eq!(decode_tonecurve(&[0u8; 520]), None, "zero counts refused");
        // A single-field tamper decodes to an isolated change: flipping the
        // L channel's type code moves only that field.
        let mut tampered = ToneCurveParams::defaults().encode_le();
        tampered[492] = 0;
        let decoded = decode_tonecurve(&tampered).expect("tampered layout decodes");
        assert_eq!(decoded.types, [0, 2, 2]);
        assert_eq!(decoded.num, [2, 3, 3]);
        // Illegal switch codes refuse.
        let mut bad_mode = ToneCurveParams::defaults().encode_le();
        bad_mode[504] = 4;
        assert_eq!(decode_tonecurve(&bad_mode), None, "mode refused");
        let mut bad_norm = ToneCurveParams::defaults().encode_le();
        bad_norm[516] = 7;
        assert_eq!(decode_tonecurve(&bad_norm), None, "preserve refused");
        let mut bad_num = ToneCurveParams::defaults().encode_le();
        bad_num[480] = 0;
        assert_eq!(decode_tonecurve(&bad_num), None, "num refused");
    }

    #[test]
    fn g9_matches_golden_byte_for_byte() {
        let tonecurve = ToneCurveParams::defaults();
        let doc = emit_xmp(GOLDEN_NAME, &[&tonecurve]);
        assert_eq!(doc, fixture("expected-g9-tonecurve.xmp"));
    }

    #[test]
    fn g10_matches_golden_byte_for_byte() {
        let tonecurve = ToneCurveParams::independent_sample();
        let doc = emit_xmp(GOLDEN_NAME, &[&tonecurve]);
        assert_eq!(doc, fixture("expected-g10-tonecurve.xmp"));
    }

    #[test]
    fn blend_blob_layout_matches_the_verbatim_tu() {
        // The authoritative geometry is the transcribed TU's `sizeof` plus
        // its 23 field offsets; the writer below must mirror them exactly.
        assert_eq!(
            BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0)
                .encode_le()
                .len(),
            420
        );
        assert_eq!(lightamer_oracle::blend_params_size(), 420);
        assert_eq!(
            lightamer_oracle::blend_params_layout(),
            [
                420, 0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56, 60, 64, 68, 324, 388,
                408, 412, 416,
            ]
        );
    }

    #[test]
    fn blend_uniform_encodes_defaults_with_three_live_fields() {
        let bytes = BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0).encode_le();
        assert_eq!(bytes.len(), 420);
        assert_eq!(&bytes[0..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &3i32.to_le_bytes());
        assert_eq!(&bytes[8..12], &0x18u32.to_le_bytes());
        assert_eq!(&bytes[12..16], &0.0f32.to_le_bytes());
        assert_eq!(&bytes[16..20], &50.0f32.to_le_bytes());
        assert_eq!(&bytes[20..24], &0u32.to_le_bytes());
        assert_eq!(&bytes[24..28], &0i32.to_le_bytes());
        assert_eq!(&bytes[28..32], &0u32.to_le_bytes());
        assert_eq!(&bytes[32..36], &0.0f32.to_le_bytes());
        assert_eq!(&bytes[36..40], &5u32.to_le_bytes());
        assert_eq!(&bytes[40..56], &vec![0u8; 16][..]);
        assert_eq!(&bytes[56..60], &1u32.to_le_bytes());
        assert_eq!(&bytes[60..64], &0u32.to_le_bytes());
        assert_eq!(&bytes[64..68], &0i32.to_le_bytes());
        let (pattern, rest) = bytes[68..324].as_chunks::<16>();
        assert!(
            rest.is_empty(),
            "256 bytes split into sixteen 16-byte lanes"
        );
        // One blendif channel: {0.0, 0.0, 1.0, 1.0} as LE bytes.
        let lane: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 128, 63];
        for chunk in pattern {
            assert_eq!(chunk, &lane);
        }
        assert_eq!(&bytes[324..388], &vec![0u8; 64][..]);
        assert_eq!(&bytes[388..408], &vec![0u8; 20][..]);
        assert_eq!(&bytes[408..412], &0i32.to_le_bytes());
        assert_eq!(&bytes[412..416], &(-1i32).to_le_bytes());
        assert_eq!(&bytes[416..420], &0i32.to_le_bytes());

        // Lab moves only the colorspace word; every other byte is identical.
        let lab = BlendParams::uniform(BlendColorspace::Lab, 50.0).encode_le();
        assert_eq!(&lab[4..8], &2i32.to_le_bytes());
        assert_eq!(&lab[..4], &bytes[..4]);
        assert_eq!(&lab[8..], &bytes[8..]);
    }

    /// Test-local decoder over the Q1 offset table: type reads back
    /// field-exact. `mask_combine` and the tail refuse tampering.
    fn decode_blend_params(bytes: &[u8]) -> Option<BlendParams> {
        if bytes.len() != 420 {
            return None;
        }
        let u = |range: std::ops::Range<usize>| -> Option<u32> {
            Some(u32::from_le_bytes(bytes.get(range)?.try_into().ok()?))
        };
        let i = |range: std::ops::Range<usize>| -> Option<i32> {
            Some(i32::from_le_bytes(bytes.get(range)?.try_into().ok()?))
        };
        // Field-exact byte compares (no float margin: the writer mirrors
        // the verbatim struct's LE bytes, so any bit drift refuses).
        let f_eq = |range: std::ops::Range<usize>, want: f32| -> Option<bool> {
            Some(bytes.get(range)? == want.to_le_bytes())
        };
        if !matches!(i(4..8)?, 2 | 3) || u(20..24)? != 0 || u(28..32)? != 0 {
            return None;
        }
        let mode = blend_mode_from_code(u(8..12)?)?;
        if !f_eq(12..16, 0.0)? || !f_eq(32..36, 0.0)? || u(36..40)? != 5 {
            return None;
        }
        if !f_eq(40..44, 0.0)? || !f_eq(44..48, 0.0)? || !f_eq(48..52, 0.0)? || !f_eq(52..56, 0.0)?
        {
            return None;
        }
        if u(56..60)? != 1 || u(60..64)? != 0 || i(64..68)? != 0 {
            return None;
        }
        let (pattern, rest) = bytes.get(68..324)?.as_chunks::<16>();
        if !rest.is_empty() {
            return None;
        }
        let lane: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 63, 0, 0, 128, 63];
        for chunk in pattern {
            if chunk != &lane {
                return None;
            }
        }
        if bytes.get(324..388)?.iter().any(|b| *b != 0)
            || bytes.get(388..408)?.iter().any(|b| *b != 0)
            || i(408..412)? != 0
            || i(412..416)? != -1
            || i(416..420)? != 0
        {
            return None;
        }
        Some(BlendParams {
            mask_mode: u(0..4)?,
            blend_cst: match i(4..8)? {
                2 => BlendColorspace::Lab,
                3 => BlendColorspace::RgbDisplay,
                _ => return None,
            },
            opacity: f32::from_le_bytes(bytes.get(16..20)?.try_into().ok()?),
            mode,
            mask_id: i(24..28)?,
        })
    }

    /// The code table is the oracle's: all twelve codes, in `ALL` order.
    #[test]
    fn blend_mode_codes_match_the_oracle_probe() {
        let codes = lightamer_oracle::blend_mode_codes();
        for (index, mode) in BlendMode::ALL.into_iter().enumerate() {
            assert_eq!(blend_mode_code(mode), codes[index], "{mode:?}");
            assert_eq!(blend_mode_from_code(codes[index]), Some(mode), "{mode:?}");
        }
    }

    #[test]
    fn blend_modes_ride_offset_eight_and_round_trip() {
        let base = BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0).encode_le();
        assert_eq!(
            &base[8..12],
            &0x18u32.to_le_bytes(),
            "uniform stays normal2"
        );
        for mode in BlendMode::ALL {
            let bytes = BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0)
                .with_blend_mode(mode)
                .encode_le();
            assert_eq!(bytes.len(), 420);
            assert_eq!(
                &bytes[8..12],
                &blend_mode_code(mode).to_le_bytes(),
                "{mode:?}"
            );
            assert_eq!(&bytes[12..16], &0.0f32.to_le_bytes(), "{mode:?}");
            assert_eq!(&bytes[..8], &base[..8], "{mode:?}");
            assert_eq!(&bytes[16..], &base[16..], "{mode:?}");
            let decoded = decode_blend_params(&bytes).expect("layout decodes");
            assert_eq!(decoded.mode, mode);
            assert_eq!(
                decoded,
                BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0).with_blend_mode(mode)
            );
        }
    }

    #[test]
    fn blend_params_round_trip() {
        for params in [
            BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0),
            BlendParams::uniform(BlendColorspace::Lab, 50.0),
        ] {
            let decoded = decode_blend_params(&params.encode_le()).expect("layout decodes");
            assert_eq!(decoded, params);
        }
        let params = BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0);
        assert_eq!(decode_blend_params(&[0u8; 419]), None, "short blob refused");
        let mut cs_none = params.encode_le();
        cs_none[4..8].copy_from_slice(&0i32.to_le_bytes());
        assert_eq!(
            decode_blend_params(&cs_none),
            None,
            "CS_NONE refused: the baseline skips blending in 0"
        );
        let mut bad_cst = params.encode_le();
        bad_cst[4] = 4;
        assert_eq!(
            decode_blend_params(&bad_cst),
            None,
            "unexposed colorspace refused"
        );
        // 0x1A is Lab lightness, outside this wave's twelve codes.
        let mut bad_mode = params.encode_le();
        bad_mode[8..12].copy_from_slice(&0x1Au32.to_le_bytes());
        assert_eq!(
            decode_blend_params(&bad_mode),
            None,
            "an out-of-set mode refuses"
        );
        // The reverse bit is not masked off: 0x8000_0018 is not Normal2.
        let mut reversed = params.encode_le();
        reversed[8..12].copy_from_slice(&0x8000_0018u32.to_le_bytes());
        assert_eq!(
            decode_blend_params(&reversed),
            None,
            "a reverse-flagged code refuses"
        );
        let mut bad_tail = params.encode_le();
        bad_tail[412] = 0;
        assert_eq!(decode_blend_params(&bad_tail), None, "tail tamper refused");
    }

    #[test]
    fn g11_matches_golden_byte_for_byte() {
        let exposure = ExposureParams::manual_plus_1ev();
        let doc = emit_xmp_with_blends(
            "5G4A9394-compressed-lossless.DNG",
            &[BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::uniform(BlendColorspace::RgbDisplay, 50.0)),
            }],
        );
        assert_eq!(doc, fixture("expected-g11-exposure-blend50.xmp"));
    }

    /// Two nodes of a path form, field by field: the blob is two verbatim
    /// `dt_masks_point_path_t` structs back to back, `state` at offset 32.
    fn path_fixture() -> PathMask {
        PathMask {
            points: vec![
                PathPoint {
                    corner: [0.5, 0.5],
                    ctrl1: [0.25, 0.25],
                    ctrl2: [0.75, 0.75],
                    border: [0.0, 0.0],
                    state: 1,
                },
                PathPoint {
                    corner: [1.0, 0.0],
                    ctrl1: [0.0, 1.0],
                    ctrl2: [0.5, 0.25],
                    border: [0.125, 0.0625],
                    state: 2,
                },
            ],
        }
    }

    #[test]
    fn path_encodes_two_nodes_at_36_bytes_each() {
        let mask = path_fixture();
        let shape = MaskShape::Path(mask.clone());
        assert_eq!(shape.type_bits(), 2, "DT_MASKS_PATH");
        let bytes = shape.points_le();
        assert_eq!(bytes.len(), 36 * 2);
        // Hand-written gold: every word below is one f32/u32 in
        // little-endian order, no encoder involved.
        assert_eq!(
            hex_lower(&bytes),
            concat!(
                "0000003f0000003f", // corner [0.5, 0.5]
                "0000803e0000803e", // ctrl1 [0.25, 0.25]
                "0000403f0000403f", // ctrl2 [0.75, 0.75]
                "0000000000000000", // border [0, 0]
                "01000000",         // NORMAL at offset 32
                "0000803f00000000", // corner [1.0, 0.0]
                "000000000000803f", // ctrl1 [0.0, 1.0]
                "0000003f0000803e", // ctrl2 [0.5, 0.25]
                "0000003e0000803d", // border [0.125, 0.0625]
                "02000000",         // USER at offset 68
            )
        );
        // The same words read back through the float/int converters, so a
        // hand-slip in the literal above cannot hide behind itself.
        let (chunks, rest) = bytes.as_chunks::<4>();
        assert!(rest.is_empty(), "36 * n divides by 4");
        let words: Vec<u32> = chunks
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        for (node, point) in mask.points.iter().enumerate() {
            let base = node * 9;
            let floats = [
                point.corner[0],
                point.corner[1],
                point.ctrl1[0],
                point.ctrl1[1],
                point.ctrl2[0],
                point.ctrl2[1],
                point.border[0],
                point.border[1],
            ];
            for (offset, value) in floats.iter().enumerate() {
                assert_eq!(
                    words[base + offset],
                    value.to_bits(),
                    "node {node} float word {offset}"
                );
            }
            assert_eq!(words[base + 8], point.state, "node {node} state word");
        }
    }

    #[test]
    fn path_member_row_carries_the_node_count() {
        let exposure = ExposureParams::manual_plus_1ev();
        let doc = emit_xmp_with_masks(
            GOLDEN_NAME,
            &[BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::shaped(BlendColorspace::RgbDisplay, 100.0, 1)),
            }],
            &MaskGroup {
                formid: 1,
                members: vec![MaskMember {
                    formid: 2,
                    name: "path",
                    shape: MaskShape::Path(path_fixture()),
                    opacity: 1.0,
                    invert: false,
                }],
                ..MaskGroup::default()
            },
        );
        assert!(
            doc.contains("darktable:mask_version=\"7\""),
            "masks version"
        );
        // The member row sits past its own id: the group row (id 1) carries
        // the same count here (1 member), so slice at the member id first.
        let member = doc
            .split("darktable:mask_id=\"2\"")
            .nth(1)
            .expect("member row");
        assert!(
            member.contains("darktable:mask_type=\"2\""),
            "path type bits, got: {member}"
        );
        assert!(
            member.contains("darktable:mask_nb=\"2\""),
            "node count, got: {member}"
        );
    }

    /// A Lab L input member with the fixture range `[0.4, 0.6, 1.0, 1.0]`:
    /// every other channel keeps the module default `{0, 0, 1, 1}`.
    fn parametric_fixture() -> ParametricMask {
        let mut parameters = [0.0f32; 64];
        for channel in parameters.as_chunks_mut::<4>().0 {
            *channel = [0.0, 0.0, 1.0, 1.0];
        }
        parameters[0..4].copy_from_slice(&[0.4, 0.6, 1.0, 1.0]);
        ParametricMask {
            blendif: 1,
            parameters,
            boost: [0.0; 16],
            colorspace: 2,
            channel: 0,
            in_out: 0,
            disabled: 0,
        }
    }

    #[test]
    fn parametric_point_encodes_the_l_input_range_golden() {
        let shape = MaskShape::Parametric(parametric_fixture());
        assert_eq!(shape.type_bits(), 512, "DT_MASKS_PARAMETRIC");
        let bytes = shape.points_le();
        assert_eq!(bytes.len(), 340);
        // Hand-written gold: one LE word per float, no encoder involved. The
        // L input range is 0.4 / 0.6 / 1 / 1; the other 15 channels keep
        // {0, 0, 1, 1}, boost is all zero, and the tail is colorspace 2
        // followed by three zero words.
        let mut expected = String::new();
        expected.push_str("01000000"); // blendif: L input active
        expected.push_str("cdcccc3e9a99193f0000803f0000803f"); // L input
        for _ in 0..15 {
            expected.push_str("00000000000000000000803f0000803f"); // {0,0,1,1}
        }
        for _ in 0..16 {
            expected.push_str("00000000"); // boost
        }
        expected.push_str("02000000"); // colorspace Lab
        expected.push_str("00000000"); // channel
        expected.push_str("00000000"); // in_out
        expected.push_str("00000000"); // disabled
        assert_eq!(hex_lower(&bytes), expected);
    }

    #[test]
    fn parametric_member_row_carries_type_512_and_one_point() {
        let exposure = ExposureParams::manual_plus_1ev();
        let doc = emit_xmp_with_masks(
            GOLDEN_NAME,
            &[BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::shaped(BlendColorspace::Lab, 100.0, 1)),
            }],
            &MaskGroup {
                formid: 1,
                members: vec![MaskMember {
                    formid: 2,
                    name: "parametric",
                    shape: MaskShape::Parametric(parametric_fixture()),
                    opacity: 1.0,
                    invert: false,
                }],
                ..MaskGroup::default()
            },
        );
        let member = doc
            .split("darktable:mask_id=\"2\"")
            .nth(1)
            .expect("member row");
        assert!(
            member.contains("darktable:mask_type=\"512\""),
            "parametric type bits, got: {member}"
        );
        assert!(
            member.contains("darktable:mask_nb=\"1\""),
            "one point, got: {member}"
        );
        assert!(
            member.contains(&hex_lower(&parametric_fixture().encode_le())),
            "point bytes, got: {member}"
        );
    }

    #[test]
    fn parametric_point_layout_matches_the_verbatim_tu() {
        // The authoritative geometry is the transcribed TU's `sizeof` plus
        // its seven field offsets; the writer mirrors them word for word.
        assert_eq!(lightamer_oracle::parametric_point_size(), 340);
        assert_eq!(
            lightamer_oracle::parametric_point_layout(),
            [340, 0, 4, 260, 324, 328, 332, 336]
        );
    }
}
