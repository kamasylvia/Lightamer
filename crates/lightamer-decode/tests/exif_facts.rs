// SPDX-License-Identifier: GPL-3.0-or-later
//! EXIF capture facts over the CC0 corpus: pinned per-sample table
//! (print-run values cross-checked against `exiv2`/`mdls`, see
//! `B81-REPORT.md` §3), raster facts, and EXIF-less defaults.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use lightamer_decode::{decode_file, decode_raster, pipe::pipe_image, pipe::pipe_image_for_raster};

/// CC0 sample directory (read-only).
fn sample_dir() -> PathBuf {
    let home = std::env::var("HOME").expect("HOME unset");
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Lightamer")
        .join("TestRAW")
}

#[test]
fn arw_facts_match_independent_values() {
    // `exiv2`: SONY / ILCE-7RM5 / FE 50mm F1.2 GM, F1.2, 50mm, bias 0,
    // 35mm 50; `mdls`: f/1.2, 50mm. No baseline/focus/hilite data.
    let path = sample_dir().join("7RM5-LosslessCompressedLarge.ARW");
    if !path.is_file() {
        return;
    }
    let decoded = decode_file(&path).expect("decode");
    let image = pipe_image(&decoded.meta).expect("pipe_image");
    let e = &image.exif;
    assert_eq!(e.maker.as_str(), "SONY");
    assert_eq!(e.model.as_str(), "ILCE-7RM5");
    assert_eq!(e.lens.as_str(), "FE 50mm F1.2 GM");
    assert_eq!(e.focal_length, 50.0);
    assert_eq!(e.aperture, 1.2);
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 1.0);
    assert_eq!(e.baseline_exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.exposure_bias.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
    // First-SubIFD dims (exiv2 `SubImage1`: 9728x6656); unused here since
    // the 35mm leg decides the crop.
    assert_eq!(decoded.meta.subifd_w, Some(9728));
    assert_eq!(decoded.meta.subifd_h, Some(6656));
}

#[test]
fn nef_facts_match_independent_values() {
    // `exiv2`: NIKON CORPORATION / NIKON Z 8 / NIKKOR Z 14-24mm f/2.8 S
    // (pretty-printed to `Nikkor ...`), F8, 24mm, bias +1/3, 35mm 24;
    // `mdls`: f/8, 24mm.
    let path = sample_dir().join("Nikon_Z8_raw_14_bit_lossless_compression.NEF");
    if !path.is_file() {
        return;
    }
    let decoded = decode_file(&path).expect("decode");
    let image = pipe_image(&decoded.meta).expect("pipe_image");
    let e = &image.exif;
    assert_eq!(e.maker.as_str(), "NIKON CORPORATION");
    assert_eq!(e.model.as_str(), "NIKON Z 8");
    assert_eq!(e.lens.as_str(), "Nikkor Z 14-24mm f/2.8 S");
    assert_eq!(e.focal_length, 24.0);
    assert_eq!(e.aperture, 8.0);
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 1.0);
    assert_eq!(e.baseline_exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.exposure_bias.to_bits(), 0x3eaa_aaab);
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
    assert_eq!(decoded.meta.lens_make.as_deref(), Some("NIKON"));
}

#[test]
fn dng_facts_match_independent_values() {
    // `exiv2`: Canon / 5D Mark III / EF70-200mm f/2.8L IS II USM, FNumber
    // F2.8 (wins over the APEX twin), 70mm, bias 0, baseline 25/100,
    // focal-plane 1600/cm, SubImage1 primary 5920x3950, thumbnail 256x171.
    // No 35mm tag: the diagonal leg runs and snaps to 1.0.
    let path = sample_dir().join("5G4A9394-compressed-lossless.DNG");
    if !path.is_file() {
        return;
    }
    let decoded = decode_file(&path).expect("decode");
    let image = pipe_image(&decoded.meta).expect("pipe_image");
    let e = &image.exif;
    assert_eq!(e.maker.as_str(), "Canon");
    assert_eq!(e.model.as_str(), "Canon EOS 5D Mark III");
    assert_eq!(e.lens.as_str(), "EF70-200mm f/2.8L IS II USM");
    assert_eq!(e.focal_length, 70.0);
    assert_eq!(e.aperture, 2.8);
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 1.0);
    assert_eq!(e.baseline_exposure, 0.25);
    assert_eq!(e.exposure_bias.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
    assert_eq!(decoded.meta.focal_35mm, None);
    assert_eq!(decoded.meta.subifd_w, Some(5920));
    assert_eq!(decoded.meta.subifd_h, Some(3950));
    // The 5D Mark III is not the static table's 5D Mark IV: no override.
    assert_eq!(decoded.meta.baseline_exposure, Some(0.25));
    assert_eq!(decoded.meta.baseline_offset, None);
}

#[test]
fn gfx_raf_facts_match_independent_values() {
    // `exiv2` (container) agrees with the preview EXIF this path reads:
    // FUJIFILM / GFX100S / GF45mmF2.8 R WR, F4, 45mm, bias 0, 35mm 36
    // (crop 0.8; the present focal-plane leg loses to the 35mm leg).
    let path = sample_dir().join("Fujifilm-GFX100S-14bits-uncompress-4_3.RAF");
    if !path.is_file() {
        return;
    }
    let decoded = decode_file(&path).expect("decode");
    let image = pipe_image(&decoded.meta).expect("pipe_image");
    let e = &image.exif;
    assert_eq!(e.maker.as_str(), "FUJIFILM");
    assert_eq!(e.model.as_str(), "GFX100S");
    assert_eq!(e.lens.as_str(), "GF45mmF2.8 R WR");
    assert_eq!(e.focal_length, 45.0);
    assert_eq!(e.aperture, 4.0);
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 0.8);
    assert_eq!(e.baseline_exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.exposure_bias.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
}

#[test]
fn xt5_raf_facts_match_independent_values() {
    // `mdls`: f/4, 18mm; preview EXIF: 35mm 27 (crop 1.5), bias 0.
    let path = sample_dir().join("DSCF0021.RAF");
    if !path.is_file() {
        return;
    }
    let decoded = decode_file(&path).expect("decode");
    let image = pipe_image(&decoded.meta).expect("pipe_image");
    let e = &image.exif;
    assert_eq!(e.maker.as_str(), "FUJIFILM");
    assert_eq!(e.model.as_str(), "X-T5");
    assert_eq!(e.lens.as_str(), "XF18mmF2 R");
    assert_eq!(e.focal_length, 18.0);
    assert_eq!(e.aperture, 4.0);
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 1.5);
    assert_eq!(e.baseline_exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.exposure_bias.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
}

#[test]
fn raster_facts_carry_size_and_default_exif() {
    // The CC0 preview JPG carries no EXIF (`exiv2` prints nothing): the
    // raster ctor still reports size and upstream defaults, no RAW facts.
    // Absent bias reads the unset sentinel (`-FLT_MAX`).
    let path = sample_dir().join("Nikon_Z8_raw_14_bit_lossless_compression-preview4.jpg");
    if !path.is_file() {
        return;
    }
    let raster = decode_raster(&path).expect("raster");
    let image = pipe_image_for_raster(&raster, &path).expect("raster facts");
    assert_eq!((image.width, image.height), (raster.width, raster.height));
    assert!(image.raw.is_none());
    assert!(!image.is_raw());
    let e = &image.exif;
    assert!(e.maker.is_empty() && e.model.is_empty() && e.lens.is_empty());
    assert_eq!(e.focal_length.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.aperture.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.focus_distance.to_bits(), 0.0f32.to_bits());
    assert_eq!(e.crop, 1.0);
    assert_eq!(e.baseline_exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(
        e.exposure_bias.to_bits(),
        lightamer_iop_traits::EXPOSURE_BIAS_UNSET.to_bits()
    );
    assert_eq!(e.highlight_preservation.to_bits(), 0.0f32.to_bits());
}

#[test]
fn raster_facts_missing_file_reports_not_found() {
    let path = sample_dir().join("Nikon_Z8_raw_14_bit_lossless_compression-preview4.jpg");
    if !path.is_file() {
        return;
    }
    let raster = decode_raster(&path).expect("raster");
    let missing = sample_dir().join("no-such-file.jpg");
    let err = pipe_image_for_raster(&raster, &missing).expect_err("must fail typed");
    assert_eq!(err.code(), lightamer_decode::ErrorCode::NotFound);
}

#[test]
fn orientation_mapping_matches_upstream_table() {
    use lightamer_decode::exif::orientation_to_flip_bits;
    // `dt_image_orientation_to_flip_bits` (`src/common/image.h:650-673`),
    // value for value; no tag keeps the NULL init.
    assert_eq!(orientation_to_flip_bits(None), -1);
    for (raw, bits) in [
        (1, 0),
        (2, 2),
        (3, 3),
        (4, 1),
        (5, 4),
        (6, 5),
        (7, 7),
        (8, 6),
    ] {
        assert_eq!(orientation_to_flip_bits(Some(raw)), bits, "raw {raw}");
    }
    for raw in [0, 9, 100, 256] {
        assert_eq!(orientation_to_flip_bits(Some(raw)), 0, "illegal {raw}");
    }
}

#[test]
fn sample_orientations_pinned() {
    // (file, raw EXIF value, flip bits). Raw values cross-checked with
    // `decode --dump` (B9-1 report §5); the CR3 sample has no rawspeed
    // decoder here, so the fifth pin is the second ARW (raw 8).
    for (file, raw, bits) in [
        ("7RM5-LosslessCompressedLarge.ARW", 1, 0),
        ("DSCF0021.RAF", 1, 0),
        ("Nikon_Z8_raw_14_bit_lossless_compression.NEF", 1, 0),
        ("5G4A9394-compressed-lossless.DNG", 1, 0),
        ("ColorChecker.ARW", 8, 6),
    ] {
        let path = sample_dir().join(file);
        if !path.is_file() {
            continue;
        }
        let decoded = decode_file(&path).expect("decode");
        assert_eq!(decoded.meta.orientation, Some(raw), "{file} raw");
        let image = pipe_image(&decoded.meta).expect("pipe_image");
        assert_eq!(image.exif.orientation, bits, "{file} bits");
    }
}
