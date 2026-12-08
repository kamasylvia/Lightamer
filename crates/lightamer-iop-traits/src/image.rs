// SPDX-License-Identifier: GPL-3.0-or-later
//! Decoded-image facts a module's commit may read.

use std::hash::{Hash, Hasher};

use super::{ColorSpace, PixelFormat};

/// What `commit` knows about the image: decoded full-frame size, the camera
/// input colorspace, the buffer format the pipe actually holds, the EXIF
/// capture facts every capture carries, and — for RAW captures — the sensor
/// facts RAW modules transcribe from `dt_image_t`
/// (`src/common/image.h` in `refs/dt-master`).
///
/// Stays [`Copy`]: the three string facts are fixed-capacity byte arrays
/// ([`ExifStr`]), mirroring upstream's `char[64]`/`char[128]` fields, so no
/// heap and no global interner is involved. The file name stays deferred to
/// a later wave, when the session library owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageInfo {
    /// Decoded full-frame width in pixels.
    pub width: u32,
    /// Decoded full-frame height in pixels.
    pub height: u32,
    /// Colorspace of the camera input feeding the pipe.
    pub input_space: ColorSpace,
    /// Buffer format of the frames this render holds. The probe reports it
    /// alongside the extent so sizing never assumes RGBA.
    pub format: PixelFormat,
    /// EXIF capture facts (optics + exposure), present for every capture;
    /// unknown fields read their upstream defaults (see [`ExifFacts`]).
    pub exif: ExifFacts,
    /// Sensor facts for RAW captures; [`None`] for anything else.
    pub raw: Option<RawFacts>,
}

impl ImageInfo {
    /// Builds image facts for a non-RAW RGBA render.
    #[must_use]
    pub const fn new(width: u32, height: u32, input_space: ColorSpace) -> Self {
        Self {
            width,
            height,
            input_space,
            format: PixelFormat::RgbaF32Premul,
            exif: ExifFacts::empty(),
            raw: None,
        }
    }

    /// Sets the buffer format these facts describe.
    #[must_use]
    pub const fn with_format(self, format: PixelFormat) -> Self {
        Self {
            width: self.width,
            height: self.height,
            input_space: self.input_space,
            format,
            exif: self.exif,
            raw: self.raw,
        }
    }

    /// Attaches RAW sensor facts, marking this a RAW capture.
    #[must_use]
    pub const fn with_raw(self, raw: RawFacts) -> Self {
        Self {
            width: self.width,
            height: self.height,
            input_space: self.input_space,
            format: self.format,
            exif: self.exif,
            raw: Some(raw),
        }
    }

    /// Attaches EXIF capture facts, replacing the unknown-everything default.
    #[must_use]
    pub const fn with_exif(self, exif: ExifFacts) -> Self {
        Self {
            width: self.width,
            height: self.height,
            input_space: self.input_space,
            format: self.format,
            exif,
            raw: self.raw,
        }
    }

    /// Whether this is a RAW (mosaic) capture: exactly when sensor facts
    /// are present. The engine sorts on this.
    #[must_use]
    pub const fn is_raw(self) -> bool {
        self.raw.is_some()
    }
}

/// Fixed-capacity EXIF string: `len` valid UTF-8 bytes in a zero-padded
/// `[u8; N]`, mirroring upstream's `char[N]` fields (`exif_maker[64]`,
/// `exif_model[64]`, `exif_lens[128]` in `src/common/image.h`).
/// Capacity reserves one byte for upstream's NUL: at most `N - 1` content
/// bytes are kept, cut at a UTF-8 boundary. Equality and hashing read only
/// the content bytes, so padding never distinguishes two facts.
#[derive(Clone, Copy)]
pub struct ExifStr<const N: usize> {
    len: u8,
    bytes: [u8; N],
}

impl<const N: usize> ExifStr<N> {
    /// Empty string, usable in `const` contexts.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            len: 0,
            bytes: [0; N],
        }
    }

    /// Stores `text`, cut at the first NUL (upstream's C-string semantics)
    /// and truncated to `N - 1` bytes at a UTF-8 boundary. Over-long
    /// non-ASCII input keeps whole characters only, never a split sequence
    /// (upstream's byte cut can differ there by a char).
    #[must_use]
    pub fn new(text: &str) -> Self {
        let text = text.split('\0').next().unwrap_or("");
        let cap = N.saturating_sub(1).min(usize::from(u8::MAX));
        let mut len = 0;
        for (idx, ch) in text.char_indices() {
            let end = idx.saturating_add(ch.len_utf8());
            if end > cap {
                break;
            }
            len = end;
        }
        let mut bytes = [0; N];
        for (slot, byte) in bytes.iter_mut().zip(text.bytes()).take(len) {
            *slot = byte;
        }
        // `len` counts bytes under `cap`, which fits `u8` by construction.
        #[expect(clippy::cast_possible_truncation)]
        let len_u8 = len.min(usize::from(u8::MAX)) as u8;
        Self { len: len_u8, bytes }
    }

    /// Content length in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether no content was stored.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Stored content. Infallible by construction (only whole `str` prefixes
    /// are kept); the fallback only guards hand-built values.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len())
            .and_then(|prefix| core::str::from_utf8(prefix).ok())
            .unwrap_or("")
    }
}

impl<const N: usize> PartialEq for ExifStr<N> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self
                .bytes
                .iter()
                .take(self.len())
                .eq(other.bytes.iter().take(other.len()))
    }
}

impl<const N: usize> Eq for ExifStr<N> {}

impl<const N: usize> Hash for ExifStr<N> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u8(self.len);
        for byte in self.bytes.iter().take(self.len()) {
            state.write_u8(*byte);
        }
    }
}

impl<const N: usize> core::fmt::Debug for ExifStr<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("ExifStr").field(&self.as_str()).finish()
    }
}

/// Exposure-bias "tag absent" sentinel: upstream's
/// `DT_EXIF_TAG_UNINITIALIZED` (`-FLT_MAX`, `src/common/image.h:137`).
/// Stored verbatim at fill time; the exposure module (B8-2) maps it to 0
/// and clamps present values to ±5 EV at its single consumption point.
pub const EXPOSURE_BIAS_UNSET: f32 = -f32::MAX;

/// EXIF capture facts every capture carries into `commit`: the `dt_image_t`
/// optics and exposure fields (`src/common/image.h`) the lens and exposure
/// modules read. Unlike [`RawFacts`], this is always present — upstream
/// fills these for raster captures too.
/// Floats compare and hash by bits (see the manual impls below), like
/// [`RawFacts`]: facts that differ re-key the pipe cache, facts that
/// repeat hit it.
#[derive(Debug, Clone, Copy)]
pub struct ExifFacts {
    /// Camera maker (`exif_maker[64]`); empty when the file carries none.
    pub maker: ExifStr<64>,
    /// Camera model (`exif_model[64]`); empty when the file carries none.
    pub model: ExifStr<64>,
    /// Lens name (`exif_lens[128]`); empty when the file carries none.
    pub lens: ExifStr<128>,
    /// Focal length in mm (`exif_focal_length`); 0 when the file carries none.
    pub focal_length: f32,
    /// Aperture f-number (`exif_aperture`); 0 when the file carries none.
    pub aperture: f32,
    /// Focus distance in meters (`exif_focus_distance`); 0 means unknown.
    pub focus_distance: f32,
    /// Crop factor (`exif_crop`); 1.0 default, 0 means explicitly no data.
    pub crop: f32,
    /// DNG baseline exposure in EV (`dng_baseline_exposure`), clamped to
    /// ±10 EV at fill time like upstream; 0 for non-DNG captures.
    pub baseline_exposure: f32,
    /// In-camera exposure compensation in EV (`exif_exposure_bias`),
    /// verbatim: [`EXPOSURE_BIAS_UNSET`] when the tag is absent.
    pub exposure_bias: f32,
    /// Withheld exposure of an in-camera highlight-preservation mode in EV
    /// (`exif_highlight_preservation`); 0 means none.
    pub highlight_preservation: f32,
    /// EXIF orientation in flip bits (`dt_image_t.orientation`,
    /// `src/common/image.h:274`); `-1` (`ORIENTATION_NULL`) when the file
    /// carries no tag, else `0..=7` via `dt_image_orientation_to_flip_bits`.
    pub orientation: i32,
}

impl ExifFacts {
    /// Unknown-everything state: upstream's `dt_image_init` values
    /// (`src/common/image.c`), usable in `const` contexts.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            maker: ExifStr::empty(),
            model: ExifStr::empty(),
            lens: ExifStr::empty(),
            focal_length: 0.0,
            aperture: 0.0,
            focus_distance: 0.0,
            crop: 1.0,
            baseline_exposure: 0.0,
            exposure_bias: EXPOSURE_BIAS_UNSET,
            highlight_preservation: 0.0,
            orientation: -1,
        }
    }
}

impl Default for ExifFacts {
    fn default() -> Self {
        Self::empty()
    }
}

impl PartialEq for ExifFacts {
    fn eq(&self, other: &Self) -> bool {
        self.maker == other.maker
            && self.model == other.model
            && self.lens == other.lens
            && self.focal_length.to_bits() == other.focal_length.to_bits()
            && self.aperture.to_bits() == other.aperture.to_bits()
            && self.focus_distance.to_bits() == other.focus_distance.to_bits()
            && self.crop.to_bits() == other.crop.to_bits()
            && self.baseline_exposure.to_bits() == other.baseline_exposure.to_bits()
            && self.exposure_bias.to_bits() == other.exposure_bias.to_bits()
            && self.highlight_preservation.to_bits() == other.highlight_preservation.to_bits()
            && self.orientation == other.orientation
    }
}

impl Eq for ExifFacts {}

impl Hash for ExifFacts {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.maker.hash(state);
        self.model.hash(state);
        self.lens.hash(state);
        state.write_u32(self.focal_length.to_bits());
        state.write_u32(self.aperture.to_bits());
        state.write_u32(self.focus_distance.to_bits());
        state.write_u32(self.crop.to_bits());
        state.write_u32(self.baseline_exposure.to_bits());
        state.write_u32(self.exposure_bias.to_bits());
        state.write_u32(self.highlight_preservation.to_bits());
        state.write_i32(self.orientation);
    }
}

/// One CFA cell color, mirroring `lightamer_decode::CfaColor` one to one so
/// the fill loses nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfaColor {
    /// Red.
    Red,
    /// Green.
    Green,
    /// Blue.
    Blue,
    /// Cyan.
    Cyan,
    /// Magenta.
    Magenta,
    /// Yellow.
    Yellow,
    /// White.
    White,
    /// Fuji green.
    FujiGreen,
    /// Anything else.
    Unknown,
}

/// CFA layout: none, 2x2 Bayer, or 6x6 X-Trans. Cells are row-major.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CfaPattern {
    /// No CFA (monochrome or already demosaiced).
    None,
    /// 2x2 Bayer, row-major.
    Bayer([CfaColor; 4]),
    /// 6x6 X-Trans, row-major.
    XTrans([CfaColor; 36]),
}

/// Sensor facts a RAW capture carries into `commit`: the `dt_image_t` fields
/// (`src/common/image.h`) the raw-head modules read, with upstream's flag
/// bits decoded into named booleans.
///
/// Floats compare and hash by bits (see the manual impls below): facts that
/// differ re-key the pipe cache, facts that repeat hit it.
#[expect(clippy::struct_excessive_bools)]
// Seven named facts mirror seven upstream flag reads; a bitfield would hide them.
#[derive(Debug, Clone, Copy)]
pub struct RawFacts {
    /// Per-channel black levels, row-major 2x2 (`raw_black_level_separate`;
    /// `u32` holds darktable's `u16` values and the decode `i32`s).
    pub black: [u32; 4],
    /// White level (`raw_white_point`); HDR captures store float bits here.
    pub white: u32,
    /// As-shot white-balance multipliers (`wb_coeffs`): R/G/B/G2. Only the
    /// first three are valid unless [`RawFacts::four_bayer`] is set.
    pub wb: [f32; 4],
    /// XYZ(D65)-to-camera matrix, verbatim rawspeed, row-major; [`None`]
    /// when the file carries none.
    pub xyz_to_cam_d65: Option<[f32; 9]>,
    /// Camera-to-XYZ(D65) matrix, inverted in `f64`; [`None`] when absent
    /// or singular.
    pub cam_to_xyz_d65: Option<[f32; 9]>,
    /// CFA layout.
    pub cfa: CfaPattern,
    /// Left crop (`crop_x`).
    pub crop_x: i32,
    /// Top crop (`crop_y`).
    pub crop_y: i32,
    /// Cropped width in pixels (`p_width`): the active area, like upstream's
    /// `imageio_rawspeed.cc:324-341` crop application (despite the
    /// "before crop" reading the old comment suggested).
    pub p_width: i32,
    /// Cropped height in pixels (`p_height`); see [`RawFacts::p_width`].
    pub p_height: i32,
    /// Uncropped sensor width (`getUncroppedDim().x`): the full raw buffer the
    /// pipe feeds, and the frame drawn masks normalize against
    /// (`src/imageio/imageio_rawspeed.cc:323-324`).
    pub uncropped_width: i32,
    /// Uncropped sensor height; see [`RawFacts::uncropped_width`].
    pub uncropped_height: i32,
    /// Sensor linearity ceiling (`linear_response_limit`).
    pub linear_response_limit: f32,
    /// EXIF ISO (`exif_iso`); 0 when the file reports none, like upstream's
    /// init. The demosaic green equilibration reads it.
    pub iso: f32,
    /// Float-normalized HDR capture (`DT_IMAGE_HDR`): white holds float
    /// bits and levels normalize by it (rawprepare).
    pub hdr: bool,
    /// Four-color Bayer (`DT_IMAGE_4BAYER`): all four `wb` entries valid
    /// (temperature).
    pub four_bayer: bool,
    /// Small-RAW container (`DT_IMAGE_S_RAW`): with `monochrome` marks a
    /// supported monochrome RAW (hotpixels).
    pub s_raw: bool,
    /// Monochrome capture (`DT_IMAGE_MONOCHROME`): with `s_raw` marks a
    /// supported monochrome RAW (hotpixels).
    pub monochrome: bool,
    /// Bayer-mono sensor (`DT_IMAGE_MONOCHROME_BAYER`, hotpixels).
    pub monochrome_bayer: bool,
    /// The load succeeded (`DT_IMAGEIO_OK` or `DT_IMAGEIO_CACHE_FULL`):
    /// white-balance complaints apply (temperature).
    pub load_ok: bool,
    /// No sample for this camera yet (`camera_missing_sample`, temperature).
    pub camera_missing_sample: bool,
}

/// Bitwise equality over float arrays: equal bits compare equal (even NaN),
/// so facts round-trip through the cache key honestly.
fn floats_eq<const N: usize>(a: &[f32; N], b: &[f32; N]) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| x.to_bits() == y.to_bits())
}

fn opt_floats_eq<const N: usize>(a: Option<&[f32; N]>, b: Option<&[f32; N]>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => floats_eq(x, y),
        (None, Some(_)) | (Some(_), None) => false,
    }
}
fn hash_floats<H: Hasher, const N: usize>(values: &[f32; N], state: &mut H) {
    for v in values {
        state.write_u32(v.to_bits());
    }
}

fn hash_opt_floats<H: Hasher, const N: usize>(values: Option<&[f32; N]>, state: &mut H) {
    match values {
        None => state.write_u8(0),
        Some(v) => {
            state.write_u8(1);
            hash_floats(v, state);
        }
    }
}
impl PartialEq for RawFacts {
    fn eq(&self, other: &Self) -> bool {
        self.black == other.black
            && self.white == other.white
            && floats_eq(&self.wb, &other.wb)
            && opt_floats_eq(self.xyz_to_cam_d65.as_ref(), other.xyz_to_cam_d65.as_ref())
            && opt_floats_eq(self.cam_to_xyz_d65.as_ref(), other.cam_to_xyz_d65.as_ref())
            && self.cfa == other.cfa
            && self.crop_x == other.crop_x
            && self.crop_y == other.crop_y
            && self.p_width == other.p_width
            && self.p_height == other.p_height
            && self.uncropped_width == other.uncropped_width
            && self.uncropped_height == other.uncropped_height
            && self.linear_response_limit.to_bits() == other.linear_response_limit.to_bits()
            && self.iso.to_bits() == other.iso.to_bits()
            && self.hdr == other.hdr
            && self.four_bayer == other.four_bayer
            && self.s_raw == other.s_raw
            && self.monochrome == other.monochrome
            && self.monochrome_bayer == other.monochrome_bayer
            && self.load_ok == other.load_ok
            && self.camera_missing_sample == other.camera_missing_sample
    }
}

impl Eq for RawFacts {}

impl Hash for RawFacts {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.black.hash(state);
        self.white.hash(state);
        hash_floats(&self.wb, state);
        hash_opt_floats(self.xyz_to_cam_d65.as_ref(), state);
        hash_opt_floats(self.cam_to_xyz_d65.as_ref(), state);
        self.cfa.hash(state);
        self.crop_x.hash(state);
        self.crop_y.hash(state);
        self.p_width.hash(state);
        self.p_height.hash(state);
        self.uncropped_width.hash(state);
        self.uncropped_height.hash(state);
        state.write_u32(self.linear_response_limit.to_bits());
        state.write_u32(self.iso.to_bits());
        self.hdr.hash(state);
        self.four_bayer.hash(state);
        self.s_raw.hash(state);
        self.monochrome.hash(state);
        self.monochrome_bayer.hash(state);
        self.load_ok.hash(state);
        self.camera_missing_sample.hash(state);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        CfaColor, CfaPattern, ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo,
        PixelFormat, RawFacts,
    };

    #[test]
    fn carries_decoded_size_and_input_space() {
        let info = ImageInfo::new(9568, 6376, ColorSpace::Raw);
        assert_eq!((info.width, info.height), (9568, 6376));
        assert_eq!(info.input_space, ColorSpace::Raw);
    }

    fn sample_raw() -> RawFacts {
        RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
            wb: [2.0, 1.0, 1.5, 1.0],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
            crop_x: 0,
            crop_y: 0,
            p_width: 9568,
            p_height: 6376,
            uncropped_width: 9568,
            uncropped_height: 6376,
            linear_response_limit: 1.0,
            iso: 0.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        }
    }

    #[test]
    fn new_defaults_to_rgba_and_non_raw() {
        let info = ImageInfo::new(64, 48, ColorSpace::Rgb);
        assert_eq!(info.format, PixelFormat::RgbaF32Premul);
        assert!(info.raw.is_none());
        assert!(!info.is_raw());
    }

    #[test]
    fn builders_attach_format_and_facts() {
        let info = ImageInfo::new(9568, 6376, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(sample_raw());
        assert_eq!(info.format, PixelFormat::MonoF32);
        assert!(info.is_raw());
        assert_eq!(info.raw, Some(sample_raw()));
    }

    #[test]
    fn raw_facts_compare_floats_bitwise() {
        let base = sample_raw();
        assert_eq!(base, sample_raw());
        let mut neg_zero = sample_raw();
        neg_zero.wb[1] = -0.0;
        assert_ne!(base, neg_zero);
        let mut nan_a = sample_raw();
        let mut nan_b = sample_raw();
        nan_a.wb[0] = f32::from_bits(0x7fc0_0001);
        nan_b.wb[0] = f32::from_bits(0x7fc0_0001);
        assert_eq!(nan_a, nan_b);
        nan_b.wb[0] = f32::from_bits(0x7fc0_0002);
        assert_ne!(nan_a, nan_b);
        let mut matrix = sample_raw();
        matrix.cam_to_xyz_d65 = Some([0.0; 9]);
        assert_ne!(base, matrix);
    }

    #[test]
    fn raw_facts_hash_floats_bitwise() {
        use std::collections::hash_map::DefaultHasher;

        fn hash_of(facts: &RawFacts) -> u64 {
            let mut state = DefaultHasher::new();
            std::hash::Hash::hash(facts, &mut state);
            std::hash::Hasher::finish(&state)
        }

        let base = sample_raw();
        assert_eq!(hash_of(&base), hash_of(&sample_raw()));
        let mut neg_zero = sample_raw();
        neg_zero.wb[1] = -0.0;
        assert_ne!(hash_of(&base), hash_of(&neg_zero));
        let mut nan_a = sample_raw();
        let mut nan_b = sample_raw();
        nan_a.wb[0] = f32::from_bits(0x7fc0_0001);
        nan_b.wb[0] = f32::from_bits(0x7fc0_0001);
        assert_eq!(hash_of(&nan_a), hash_of(&nan_b));
    }

    #[test]
    fn exif_defaults_match_upstream_init() {
        let facts = ExifFacts::empty();
        assert!(facts.maker.is_empty());
        assert!(facts.model.is_empty());
        assert!(facts.lens.is_empty());
        assert_eq!(facts.focal_length.to_bits(), 0.0f32.to_bits());
        assert_eq!(facts.aperture.to_bits(), 0.0f32.to_bits());
        assert_eq!(facts.focus_distance.to_bits(), 0.0f32.to_bits());
        assert_eq!(facts.crop.to_bits(), 1.0f32.to_bits());
        assert_eq!(facts.baseline_exposure.to_bits(), 0.0f32.to_bits());
        assert_eq!(facts.exposure_bias.to_bits(), EXPOSURE_BIAS_UNSET.to_bits());
        assert_eq!(facts.highlight_preservation.to_bits(), 0.0f32.to_bits());
        assert_eq!(EXPOSURE_BIAS_UNSET.to_bits(), (-f32::MAX).to_bits());
        assert_eq!(ExifFacts::default(), facts);
    }

    #[test]
    fn new_carries_empty_exif_and_builder_replaces_it() {
        let info = ImageInfo::new(64, 48, ColorSpace::Rgb);
        assert_eq!(info.exif, ExifFacts::empty());
        let mut facts = ExifFacts::empty();
        facts.maker = ExifStr::new("SONY");
        facts.crop = 1.5;
        let info = info.with_exif(facts);
        assert_eq!(info.exif.maker.as_str(), "SONY");
        assert_eq!(info.exif.crop.to_bits(), 1.5f32.to_bits());
        let carried = info
            .with_format(PixelFormat::MonoF32)
            .with_raw(sample_raw());
        assert_eq!(carried.exif, facts);
    }

    #[test]
    fn exif_str_truncates_ascii_byte_exact() {
        let full = "FE 50mm F1.2 GM";
        assert_eq!(ExifStr::<64>::new(full).as_str(), full);
        let long = "A".repeat(100);
        let cut: ExifStr<64> = ExifStr::new(&long);
        assert_eq!(cut.len(), 63);
        assert_eq!(cut.as_str(), "A".repeat(63));
        let lens: ExifStr<128> = ExifStr::new(&long);
        assert_eq!(lens.len(), 100);
    }

    #[test]
    fn exif_str_keeps_utf8_boundary() {
        // Three CJK chars (9 bytes) in a 8-byte payload: keeps two whole
        // chars, never a split sequence.
        let cut = ExifStr::<8>::new("佳能尼");
        assert_eq!(cut.as_str(), "佳能");
        assert_eq!(ExifStr::<64>::new("").as_str(), "");
        assert!(ExifStr::<64>::empty().is_empty());
        // Embedded NUL cuts like upstream's C strings (defense in depth:
        // extraction already cuts, and the fields are private).
        assert_eq!(ExifStr::<64>::new("AB\0CD").as_str(), "AB");
    }

    #[test]
    fn exif_str_compares_and_hashes_content_only() {
        use std::collections::hash_map::DefaultHasher;
        fn hash_of<const N: usize>(text: &ExifStr<N>) -> u64 {
            let mut state = DefaultHasher::new();
            std::hash::Hash::hash(text, &mut state);
            std::hash::Hasher::finish(&state)
        }
        let a = ExifStr::<64>::new("SONY");
        let b = ExifStr::<64>::new("SONY");
        assert_eq!(a, b);
        assert_eq!(hash_of(&a), hash_of(&b));
        assert_ne!(a, ExifStr::<64>::new("Canon"));
        assert_ne!(hash_of(&a), hash_of(&ExifStr::<64>::new("Canon")));
        assert_ne!(a, ExifStr::<64>::empty());
        // Same content in different capacities compares by content; the
        // length prefix keeps unequal lengths apart within one capacity.
        assert_ne!(a, ExifStr::<64>::new("SONYX"));
    }

    #[test]
    fn exif_facts_compare_floats_bitwise() {
        let base = ExifFacts::empty();
        assert_eq!(base, ExifFacts::empty());
        let mut neg_zero = ExifFacts::empty();
        neg_zero.aperture = -0.0;
        assert_ne!(base, neg_zero);
        let mut named = ExifFacts::empty();
        named.model = ExifStr::new("ILCE-7RM5");
        assert_ne!(base, named);
        let mut cropped = ExifFacts::empty();
        cropped.crop = 1.5;
        assert_ne!(base, cropped);
    }

    #[test]
    fn exif_facts_hash_matches_eq() {
        use std::collections::hash_map::DefaultHasher;
        fn hash_of(facts: &ExifFacts) -> u64 {
            let mut state = DefaultHasher::new();
            std::hash::Hash::hash(facts, &mut state);
            std::hash::Hasher::finish(&state)
        }
        let base = ExifFacts::empty();
        assert_eq!(hash_of(&base), hash_of(&ExifFacts::empty()));
        let mut other = ExifFacts::empty();
        other.lens = ExifStr::new("FE 50mm F1.2 GM");
        assert_ne!(hash_of(&base), hash_of(&other));
        other = ExifFacts::empty();
        other.exposure_bias = 0.5;
        assert_ne!(hash_of(&base), hash_of(&other));
    }
}
