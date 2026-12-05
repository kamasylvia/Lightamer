// SPDX-License-Identifier: GPL-3.0-or-later
//! EXIF optics over `kamadak-exif` (B2-b).
//!
//! rawspeed exposes no EXIF optics (shutter, aperture, focal length, lens),
//! so this module reads them from the original file: TIFF-based RAWs
//! (ARW/NEF/DNG) and JPEGs go through the crate's container sniffing, Fuji
//! RAF goes through its embedded JPEG preview (fixed offsets, big-endian),
//! everything else yields empty fields.
//!
//! [`read_exif`] only fails when the file cannot be opened
//! ([`ErrorCode::NotFound`]). Absent or corrupt EXIF yields empty fields,
//! never an error: optics are auxiliary — pixels stay the product, and a
//! broken metadata block must not fail a decode.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::error::{DecodeError, ErrorCode};

/// Shutter/aperture/focal/lens/capture-time/orientation plus the B8-1
/// optics (maker/model strings, APEX and image-IFD fallbacks, bias,
/// DNG baseline, 35mm and focal-plane inputs, SubIFD/image dims, subject
/// distance) from EXIF.
///
/// The white-balance slots are always [`None`]: no standard EXIF tag carries
/// kelvin/tint (vendor makernotes do, and parsing those is out of scope).
/// Makernote-sourced readings are absent by construction for the same
/// reason; [`crate::facts`] documents each unreadable branch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExifOptics {
    /// Exposure time in seconds (`ExposureTime`).
    pub exposure_time: Option<f64>,
    /// Aperture f-number (`FNumber`).
    pub aperture: Option<f32>,
    /// Aperture f-number from the image IFD (fallback when `FNumber` is absent).
    pub aperture_image: Option<f32>,
    /// APEX aperture (`ApertureValue`, photo else image; converts as `2^(v/2)`).
    pub aperture_apex: Option<f32>,
    /// Focal length in mm (`FocalLength`).
    pub focal_length: Option<f32>,
    /// Focal length from the image IFD (fallback).
    pub focal_image: Option<f32>,
    /// Lens model (`LensModel`, verbatim like upstream).
    pub lens_model: Option<String>,
    /// Lens make (`LensMake`, for the Sigma pretty-print branch).
    pub lens_make: Option<String>,
    /// Capture time (`DateTimeOriginal`), verbatim `YYYY:MM:DD HH:MM:SS`.
    pub capture_time: Option<String>,
    /// Orientation (`Orientation`), raw 1-8 value.
    pub orientation: Option<u16>,
    /// Camera maker (`Make`), trailing spaces trimmed like upstream.
    pub make: Option<String>,
    /// Camera model (`Model`), trailing spaces trimmed like upstream.
    pub model: Option<String>,
    /// Exposure bias in EV (`ExposureBiasValue`, signed).
    pub exposure_bias: Option<f32>,
    /// DNG baseline exposure (`BaselineExposure`, `0xC62A`, single value).
    pub baseline_exposure: Option<f32>,
    /// DNG baseline offset (`BaselineExposureOffset`, `0xC7A5`, single value).
    pub baseline_offset: Option<f32>,
    /// 35mm-equivalent focal length (`FocalLengthIn35mmFilm`).
    pub focal_35mm: Option<f32>,
    /// Focal-plane x/y resolution (`FocalPlaneX/YResolution`).
    pub focal_plane_x: Option<f32>,
    /// Focal-plane y resolution (see above).
    pub focal_plane_y: Option<f32>,
    /// Focal-plane resolution unit (`FocalPlaneResolutionUnit`).
    pub focal_plane_unit: Option<u32>,
    /// `PixelXDimension` / `PixelYDimension`.
    pub pixel_x: Option<u32>,
    /// `PixelYDimension` (see above).
    pub pixel_y: Option<u32>,
    /// First `SubIFD` dims, gated on `NewSubfileType == 0` (TIFF files only).
    pub subifd_w: Option<u32>,
    /// First `SubIFD` height (see above).
    pub subifd_h: Option<u32>,
    /// `ImageWidth` / `ImageLength` (last-resort dims).
    pub image_w: Option<u32>,
    /// `ImageLength` (see above).
    pub image_h: Option<u32>,
    /// Subject distance in meters (`SubjectDistance`, photo else image).
    pub subject_distance: Option<f32>,
    /// In-camera white-balance kelvin. Always [`None`] (see above).
    pub white_balance_kelvin: Option<f32>,
    /// In-camera white-balance tint. Always [`None`] (see above).
    pub white_balance_tint: Option<f32>,
}

/// Fuji RAF magic (16 bytes).
const RAF_MAGIC: &[u8; 16] = b"FUJIFILMCCD-RAW ";
/// RAF embedded-preview offset/length fields (big-endian `u32`).
const RAF_PREVIEW_OFFSET_AT: u64 = 84;
const RAF_PREVIEW_LENGTH_AT: u64 = 88;
/// JPEG SOI marker (preview sanity check).
const JPEG_SOI: [u8; 2] = [0xFF, 0xD8];

/// First rational of a primary-IFD tag, denominator non-zero.
fn first_rational(parsed: &exif::Exif, tag: exif::Tag) -> Option<(u32, u32)> {
    let field = parsed.get_field(tag, exif::In::PRIMARY)?;
    if let exif::Value::Rational(values) = &field.value {
        let first = values.first()?;
        if first.denom != 0 {
            return Some((first.num, first.denom));
        }
    }
    None
}

/// One IFD's tag value as a `u32` list (Short and Long forms both).
pub(crate) fn ifd_tag_u32s(parsed: &exif::Exif, ifd: u16, tag: u16) -> Option<Vec<u32>> {
    let field = parsed.get_field(exif::Tag(exif::Context::Tiff, tag), exif::In(ifd))?;
    match &field.value {
        exif::Value::Short(values) => Some(values.iter().map(|v| u32::from(*v)).collect()),
        exif::Value::Long(values) => Some(values.clone()),
        _ => None,
    }
}

/// One IFD's tag value as a single `u32`.
pub(crate) fn ifd_tag_u32(parsed: &exif::Exif, ifd: u16, tag: u16) -> Option<u32> {
    ifd_tag_u32s(parsed, ifd, tag)?.first().copied()
}

/// First non-empty ASCII string of a primary-IFD tag, trimmed.
fn first_ascii(parsed: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let field = parsed.get_field(tag, exif::In::PRIMARY)?;
    if let exif::Value::Ascii(values) = &field.value {
        for raw in values {
            let text = String::from_utf8_lossy(raw);
            let trimmed = text.trim_matches(['\0', ' ']);
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Rational to `f32` (via `f64`: `u32` is exact in `f64`, and optical values
/// are small enough that the final narrowing is lossless in practice).
#[expect(clippy::cast_possible_truncation)] // See above; f/1.2-class values.
fn ratio_f32(num: u32, denom: u32) -> f32 {
    (f64::from(num) / f64::from(denom)) as f32
}

/// Signed rational to `f32` (same path as [`ratio_f32`], for bias and DNG
/// baseline tags, which the spec types `SRATIONAL`).
#[expect(clippy::cast_possible_truncation)] // See above; single-digit EV.
fn sratio_f32(num: i32, denom: i32) -> f32 {
    (f64::from(num) / f64::from(denom)) as f32
}

/// First numeric value of a primary-IFD tag as `f32`: upstream `toFloat`
/// over rational, signed rational, short, and long forms (denominators
/// non-zero; a zero denominator reads absent, never infinite).
fn first_number(parsed: &exif::Exif, tag: exif::Tag) -> Option<f32> {
    let field = parsed.get_field(tag, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Rational(values) => {
            let first = values.first()?;
            (first.denom != 0).then(|| ratio_f32(first.num, first.denom))
        }
        exif::Value::SRational(values) => {
            let first = values.first()?;
            (first.denom != 0).then(|| sratio_f32(first.num, first.denom))
        }
        exif::Value::Short(values) => values.first().map(|v| f32::from(*v)),
        exif::Value::Long(values) => {
            #[expect(clippy::cast_precision_loss)] // Small tag values.
            values.first().map(|v| *v as f32)
        }
        _ => None,
    }
}

/// First short/long value of a primary-IFD tag (dimension and unit tags).
fn first_u32(parsed: &exif::Exif, tag: exif::Tag) -> Option<u32> {
    let field = parsed.get_field(tag, exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::Short(values) => values.first().map(|v| u32::from(*v)),
        exif::Value::Long(values) => values.first().copied(),
        _ => None,
    }
}

/// Single-count signed rational of a primary-IFD tag (DNG baseline tags:
/// upstream requires `count() == 1`).
fn first_single_srational(parsed: &exif::Exif, tag: u16) -> Option<f32> {
    let field = parsed.get_field(exif::Tag(exif::Context::Tiff, tag), exif::In::PRIMARY)?;
    match &field.value {
        exif::Value::SRational(values) if values.len() == 1 => {
            let first = values.first()?;
            (first.denom != 0).then(|| sratio_f32(first.num, first.denom))
        }
        exif::Value::Rational(values) if values.len() == 1 => {
            let first = values.first()?;
            (first.denom != 0).then(|| ratio_f32(first.num, first.denom))
        }
        _ => None,
    }
}

/// DNG `BaselineExposure` (`0xC62A`, DNG 1.7.1 §4).
const TAG_BASELINE_EXPOSURE: u16 = 0xC62A;
/// DNG `BaselineExposureOffset` (`0xC7A5`, DNG 1.7.1 §4).
const TAG_BASELINE_EXPOSURE_OFFSET: u16 = 0xC7A5;
/// Image-IFD `FNumber` (fallback when the photo tag is absent).
const TAG_IMAGE_FNUMBER: u16 = 0x829D;
/// Image-IFD `ApertureValue`.
const TAG_IMAGE_APERTURE_VALUE: u16 = 0x9202;
/// Image-IFD `FocalLength`.
const TAG_IMAGE_FOCAL_LENGTH: u16 = 0x920A;
/// Image-IFD `SubjectDistance`.
const TAG_IMAGE_SUBJECT_DISTANCE: u16 = 0x9206;
/// Image-IFD `ExposureBiasValue`.
const TAG_IMAGE_EXPOSURE_BIAS: u16 = 0x9204;

/// First ASCII string of a primary-IFD tag, verbatim: lossy-decoded and
/// cut at the first NUL (upstream's C-string semantics), otherwise
/// untrimmed (upstream stores `exif_lens` as-is).
fn first_ascii_verbatim(parsed: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let field = parsed.get_field(tag, exif::In::PRIMARY)?;
    if let exif::Value::Ascii(values) = &field.value {
        for raw in values {
            let text = String::from_utf8_lossy(raw);
            let cut = text.split('\0').next().unwrap_or("");
            if !cut.is_empty() {
                return Some(cut.to_owned());
            }
        }
    }
    None
}

/// First ASCII string of a primary-IFD tag for Make/Model: verbatim, then
/// trailing spaces cut (upstream's `_find_exif_maker/model` trim).
fn first_ascii_trim_end(parsed: &exif::Exif, tag: exif::Tag) -> Option<String> {
    first_ascii_verbatim(parsed, tag).map(|text| text.trim_end_matches([' ', '\0']).to_owned())
}

/// Raw EXIF `Orientation` (1..8) to upstream flip bits (`0..=7`):
/// `dt_image_orientation_to_flip_bits` (`src/common/image.h:650-673` @
/// `0217b5f1d5`), transcribed value for value. No tag reads `-1`
/// (`ORIENTATION_NULL`): upstream only overwrites the init value when a
/// tag is present (`src/common/image.c:2567`, `src/exif.cc:2577-2591`).
#[must_use]
pub const fn orientation_to_flip_bits(orientation: Option<u16>) -> i32 {
    match orientation {
        None => -1,
        Some(2) => 2,
        Some(3) => 3,
        Some(4) => 1,
        Some(5) => 4,
        Some(6) => 5,
        Some(7) => 7,
        Some(8) => 6,
        // 1 and illegal values read NONE, like upstream's explicit
        // `EXIF_ORIENTATION_NONE` arm and its `default` arm (both 0).
        Some(_) => 0,
    }
}

/// Extract the optics from one parsed EXIF block (primary IFD).
fn optics_from_parsed(parsed: &exif::Exif) -> ExifOptics {
    let exposure_time = first_rational(parsed, exif::Tag::ExposureTime)
        .map(|(num, denom)| f64::from(num) / f64::from(denom));
    let aperture =
        first_rational(parsed, exif::Tag::FNumber).map(|(num, denom)| ratio_f32(num, denom));
    let focal_length =
        first_rational(parsed, exif::Tag::FocalLength).map(|(num, denom)| ratio_f32(num, denom));
    let tiff = exif::Context::Tiff;
    ExifOptics {
        exposure_time,
        aperture,
        aperture_image: first_number(parsed, exif::Tag(tiff, TAG_IMAGE_FNUMBER)),
        aperture_apex: first_number(parsed, exif::Tag::ApertureValue)
            .or_else(|| first_number(parsed, exif::Tag(tiff, TAG_IMAGE_APERTURE_VALUE))),
        focal_length,
        focal_image: first_number(parsed, exif::Tag(tiff, TAG_IMAGE_FOCAL_LENGTH)),
        lens_model: first_ascii_verbatim(parsed, exif::Tag::LensModel),
        lens_make: first_ascii_verbatim(parsed, exif::Tag::LensMake),
        capture_time: first_ascii(parsed, exif::Tag::DateTimeOriginal),
        orientation: parsed
            .get_field(exif::Tag::Orientation, exif::In::PRIMARY)
            .and_then(|field| {
                if let exif::Value::Short(values) = &field.value {
                    values.first().copied()
                } else {
                    None
                }
            }),
        make: first_ascii_trim_end(parsed, exif::Tag::Make),
        model: first_ascii_trim_end(parsed, exif::Tag::Model),
        exposure_bias: first_number(parsed, exif::Tag::ExposureBiasValue)
            .or_else(|| first_number(parsed, exif::Tag(tiff, TAG_IMAGE_EXPOSURE_BIAS))),
        baseline_exposure: first_single_srational(parsed, TAG_BASELINE_EXPOSURE),
        baseline_offset: first_single_srational(parsed, TAG_BASELINE_EXPOSURE_OFFSET),
        focal_35mm: first_number(parsed, exif::Tag::FocalLengthIn35mmFilm),
        focal_plane_x: first_number(parsed, exif::Tag::FocalPlaneXResolution),
        focal_plane_y: first_number(parsed, exif::Tag::FocalPlaneYResolution),
        focal_plane_unit: first_u32(parsed, exif::Tag::FocalPlaneResolutionUnit),
        pixel_x: first_u32(parsed, exif::Tag::PixelXDimension),
        pixel_y: first_u32(parsed, exif::Tag::PixelYDimension),
        // SubIFD dims need a file walk, attached by `read_exif` below.
        subifd_w: None,
        subifd_h: None,
        image_w: first_u32(parsed, exif::Tag::ImageWidth),
        image_h: first_u32(parsed, exif::Tag::ImageLength),
        subject_distance: first_number(parsed, exif::Tag::SubjectDistance)
            .or_else(|| first_number(parsed, exif::Tag(tiff, TAG_IMAGE_SUBJECT_DISTANCE))),
        white_balance_kelvin: None,
        white_balance_tint: None,
    }
}

/// Read exactly `len` bytes at `offset`; [`None`] on any failure (seek error,
/// short read). Bounds come free: reads past EOF fail.
fn read_at(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0_u8; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Big-endian `u32` at `offset`; [`None`] on any failure.
fn read_u32_be_at(file: &mut File, offset: u64) -> Option<u32> {
    let bytes = read_at(file, offset, 4)?;
    let arr: [u8; 4] = bytes.as_slice().try_into().ok()?;
    Some(u32::from_be_bytes(arr))
}

/// Length of `file` via end-seek; [`None`] when the seek fails.
fn file_len(file: &mut File) -> Option<u64> {
    file.seek(SeekFrom::End(0)).ok()
}

/// Read the RAF embedded-preview bytes (bounds-checked, SOI-verified).
///
/// # Errors
///
/// Returns [`ErrorCode::NotFound`] when the file cannot be opened,
/// [`ErrorCode::Truncated`] when the header or the preview range is short,
/// out of range, or fails the SOI check.
pub(crate) fn read_raf_preview_bytes(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let mut file =
        File::open(path).map_err(|err| DecodeError::new(ErrorCode::NotFound, err.to_string()))?;
    let magic = read_at(&mut file, 0, RAF_MAGIC.len())
        .ok_or_else(|| DecodeError::new(ErrorCode::Truncated, "file shorter than RAF magic"))?;
    if magic.as_slice() != RAF_MAGIC {
        return Err(DecodeError::new(
            ErrorCode::Truncated,
            "not a RAF file (bad magic)",
        ));
    }
    let offset = read_u32_be_at(&mut file, RAF_PREVIEW_OFFSET_AT)
        .ok_or_else(|| DecodeError::new(ErrorCode::Truncated, "RAF preview offset unreadable"))?;
    let len = read_u32_be_at(&mut file, RAF_PREVIEW_LENGTH_AT)
        .ok_or_else(|| DecodeError::new(ErrorCode::Truncated, "RAF preview length unreadable"))?;
    let total = file_len(&mut file)
        .ok_or_else(|| DecodeError::new(ErrorCode::NotFound, "cannot stat RAF file"))?;
    let end = u64::from(offset)
        .checked_add(u64::from(len))
        .ok_or_else(|| DecodeError::new(ErrorCode::Truncated, "RAF preview range overflows"))?;
    if len < 2 || end > total {
        return Err(DecodeError::new(
            ErrorCode::Truncated,
            "RAF preview range out of bounds",
        ));
    }
    let bytes = usize::try_from(len)
        .ok()
        .and_then(|n| read_at(&mut file, u64::from(offset), n))
        .ok_or_else(|| DecodeError::new(ErrorCode::Truncated, "RAF preview short read"))?;
    if bytes.first() != JPEG_SOI.first() || bytes.get(1) != JPEG_SOI.get(1) {
        return Err(DecodeError::new(
            ErrorCode::Truncated,
            "RAF preview fails the JPEG SOI check",
        ));
    }
    Ok(bytes)
}

/// TIFF tag holding `SubIFD` offsets (`SubIFDs`).
const TAG_SUB_IFDS: u16 = 0x014A;
/// `NewSubfileType` (0 = primary image).
const TAG_NEW_SUBFILE_TYPE: u16 = 0x00FE;
/// `ImageWidth` / `ImageLength`.
const TAG_IMAGE_WIDTH: u16 = 0x0100;
/// `ImageLength` (see above).
const TAG_IMAGE_LENGTH: u16 = 0x0101;
/// Cap on IFD entries walked (defense against corrupt counts).
const MAX_IFD_ENTRIES: u64 = 512;

/// Byte order of a TIFF header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TiffOrder {
    /// Little-endian (`II`).
    Little,
    /// Big-endian (`MM`).
    Big,
}

/// Minimal TIFF walk: `(u16, u32)` reads under one byte order, bounded by
/// the file length. Everything returns [`None`] on any anomaly (short
/// file, bad magic, out-of-range offset): optics are auxiliary.
struct TiffWalk<'a> {
    /// Open file positioned per read (seeks only, no bulk load).
    file: &'a mut File,
    /// Byte order from the header.
    order: TiffOrder,
    /// File length; every read must end at or before it.
    total: u64,
}

impl TiffWalk<'_> {
    /// Two bytes at `offset`.
    fn u16_at(&mut self, offset: u64) -> Option<u16> {
        let bytes = read_at(self.file, offset, 2)?;
        let arr: [u8; 2] = bytes.as_slice().try_into().ok()?;
        Some(match self.order {
            TiffOrder::Little => u16::from_le_bytes(arr),
            TiffOrder::Big => u16::from_be_bytes(arr),
        })
    }

    /// Four bytes at `offset`.
    fn u32_at(&mut self, offset: u64) -> Option<u32> {
        let bytes = read_at(self.file, offset, 4)?;
        let arr: [u8; 4] = bytes.as_slice().try_into().ok()?;
        Some(match self.order {
            TiffOrder::Little => u32::from_le_bytes(arr),
            TiffOrder::Big => u32::from_be_bytes(arr),
        })
    }

    /// One IFD entry's inline value: the tag's SHORT/LONG payload when it
    /// fits the 4-byte value field, else [`None`] (offset-chased values
    /// never occur for the single-count numeric tags read here).
    fn entry_value(&mut self, entry_at: u64, want_tag: u16) -> Option<u32> {
        let end = entry_at.checked_add(12)?;
        if end > self.total {
            return None;
        }
        let tag = self.u16_at(entry_at)?;
        if tag != want_tag {
            return None;
        }
        let kind = self.u16_at(entry_at.checked_add(2)?)?;
        let count = self.u32_at(entry_at.checked_add(4)?)?;
        if count != 1 {
            return None;
        }
        let raw = self.u32_at(entry_at.checked_add(8)?)?;
        match kind {
            // SHORT inline layout: low word (LE) or high word (BE).
            3 => Some(match self.order {
                TiffOrder::Little => raw & 0xFFFF,
                TiffOrder::Big => raw >> 16,
            }),
            4 => Some(raw),
            _ => None,
        }
    }

    /// First value of `want_tag` in the IFD at `ifd_at` ([`None`] when the
    /// IFD is out of range, over the entry cap, or lacks the tag).
    fn ifd_value(&mut self, ifd_at: u64, want_tag: u16) -> Option<u32> {
        let count = self.u16_at(ifd_at)?;
        if u64::from(count) > MAX_IFD_ENTRIES {
            return None;
        }
        let mut at = ifd_at.checked_add(2)?;
        for _ in 0..count {
            if let Some(value) = self.entry_value(at, want_tag) {
                return Some(value);
            }
            at = at.checked_add(12)?;
        }
        None
    }

    /// Offsets listed by the `SubIFDs` tag of the IFD at `ifd_at` ([`None`]
    /// when absent or malformed). A single offset reads inline; several
    /// read through the offset table (first one wins, like upstream).
    fn subifd_offsets(&mut self, ifd_at: u64) -> Option<Vec<u32>> {
        let count = self.u16_at(ifd_at)?;
        if u64::from(count) > MAX_IFD_ENTRIES {
            return None;
        }
        let mut at = ifd_at.checked_add(2)?;
        for _ in 0..count {
            let end = at.checked_add(12)?;
            if end > self.total {
                return None;
            }
            let tag = self.u16_at(at)?;
            let kind = self.u16_at(at.checked_add(2)?)?;
            let num = self.u32_at(at.checked_add(4)?)?;
            let raw = self.u32_at(at.checked_add(8)?)?;
            if tag == TAG_SUB_IFDS && kind == 4 && num >= 1 && u64::from(num) <= MAX_IFD_ENTRIES {
                if num == 1 {
                    return Some(vec![raw]);
                }
                let table = u64::from(raw);
                let mut out = Vec::new();
                for i in 0..num {
                    let slot = table.checked_add(u64::from(i).checked_mul(4)?)?;
                    if slot.checked_add(4)? > self.total {
                        return None;
                    }
                    out.push(self.u32_at(slot)?);
                }
                return Some(out);
            }
            at = at.checked_add(12)?;
        }
        None
    }
}

/// Dims of the first `SubIFD` ([`None`] unless it exists and carries
/// `NewSubfileType == 0`). Width/height read 0 when their tags are absent
/// (upstream reads each independently); JPEGs, PNGs, and corrupt files
/// read [`None`] without error.
fn read_subifd_dims(path: &Path) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let total = file_len(&mut file)?;
    let header = read_at(&mut file, 0, 8)?;
    let order = match header.as_slice().first_chunk::<2>() {
        Some([0x49, 0x49]) => TiffOrder::Little,
        Some([0x4D, 0x4D]) => TiffOrder::Big,
        _ => return None,
    };
    let mut walk = TiffWalk {
        file: &mut file,
        order,
        total,
    };
    if walk.u16_at(2)? != 42 {
        return None;
    }
    let ifd0 = u64::from(walk.u32_at(4)?);
    if ifd0.checked_add(2)? > total {
        return None;
    }
    let first = walk.subifd_offsets(ifd0)?.first().copied()?;
    let sub = u64::from(first);
    if sub.checked_add(2)? > total {
        return None;
    }
    if walk.ifd_value(sub, TAG_NEW_SUBFILE_TYPE)? != 0 {
        return None;
    }
    let w = walk.ifd_value(sub, TAG_IMAGE_WIDTH).unwrap_or(0);
    let h = walk.ifd_value(sub, TAG_IMAGE_LENGTH).unwrap_or(0);
    Some((w, h))
}

/// Read the EXIF optics of `path`.
///
/// TIFF-based files and JPEGs parse directly; RAF parses through its embedded
/// preview's APP1 block; anything else (PNG, corrupt metadata, bare bytes)
/// yields empty fields.
///
/// # Errors
///
/// Returns [`ErrorCode::NotFound`] only when the file cannot be opened.
/// Every other failure (no EXIF, corrupt EXIF, short file) yields
/// [`ExifOptics::default`].
pub fn read_exif(path: &Path) -> Result<ExifOptics, DecodeError> {
    let mut probe =
        File::open(path).map_err(|err| DecodeError::new(ErrorCode::NotFound, err.to_string()))?;
    let Some(magic) = read_at(&mut probe, 0, RAF_MAGIC.len()) else {
        return Ok(ExifOptics::default());
    };
    drop(probe);
    if magic.as_slice() == RAF_MAGIC {
        let Ok(preview) = read_raf_preview_bytes(path) else {
            return Ok(ExifOptics::default());
        };
        let mut cursor = std::io::Cursor::new(preview);
        match exif::Reader::new().read_from_container(&mut cursor) {
            Ok(parsed) => return Ok(optics_from_parsed(&parsed)),
            Err(_) => return Ok(ExifOptics::default()),
        }
    }
    let file =
        File::open(path).map_err(|err| DecodeError::new(ErrorCode::NotFound, err.to_string()))?;
    let mut reader = BufReader::new(file);
    match exif::Reader::new().read_from_container(&mut reader) {
        Ok(parsed) => {
            let mut optics = optics_from_parsed(&parsed);
            // `kamadak-exif` follows the top-level IFD chain only, never
            // SubIFDs, so the first-SubIFD dims need this direct walk
            // (upstream's `Exif.SubImage1.*`, `exif.cc:2383-2394`).
            if let Some((w, h)) = read_subifd_dims(path) {
                optics.subifd_w = Some(w);
                optics.subifd_h = Some(h);
            }
            Ok(optics)
        }
        Err(_) => Ok(ExifOptics::default()),
    }
}
