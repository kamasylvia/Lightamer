// SPDX-License-Identifier: GPL-3.0-or-later
//! Field-mirror guards: the header member order plus known entry values.
//!
//! `header_member_order_matches_mirror` parses the public member sequence of
//! the three entry structs from `lensfun.h.in` and compares it against the
//! order the Rust mirror declares; any upstream reorder/rename/retype goes
//! red here instead of silently shifting reads. `known_entry_values` loads
//! the pinned database and pins real field values end to end.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::mem::{offset_of, size_of};
use std::path::PathBuf;

use lightamer_lensfun::ffi::{lfCamera, lfLens, lfMount};
use lightamer_lensfun::{Geometry, LensfunDb};

/// Workspace root derived from this crate's manifest dir.
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

/// Public members of one header struct as (type, name), in declaration
/// order: the lines between `struct LF_EXPORT <name>` and the C++ section.
fn header_members(struct_name: &str) -> Vec<(String, String)> {
    let path = workspace_root().join("external/lensfun/include/lensfun/lensfun.h.in");
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text
        .find(&format!("struct LF_EXPORT {struct_name}"))
        .unwrap();
    let after = &text[start..];
    let end = after.find("#ifdef __cplusplus").unwrap();
    let mut out = Vec::new();
    let mut in_block = false;
    for raw in after[..end].lines() {
        let mut line = String::new();
        let mut rest = raw;
        while !rest.is_empty() {
            if in_block {
                if let Some(i) = rest.find("*/") {
                    rest = &rest[i + 2..];
                    in_block = false;
                } else {
                    rest = "";
                }
            } else if let Some(i) = rest.find("/*") {
                line.push_str(&rest[..i]);
                rest = &rest[i + 2..];
                in_block = true;
            } else if let Some(i) = rest.find("//") {
                line.push_str(&rest[..i]);
                rest = "";
            } else {
                line.push_str(rest);
                rest = "";
            }
        }
        let line = line.trim();
        if line.is_empty() || line == "{" || line.starts_with("struct ") {
            continue;
        }
        assert!(line.ends_with(';'), "unexpected header line: {line}");
        let decl = line.trim_end_matches(';').trim();
        let (head, tail) = decl.rsplit_once(char::is_whitespace).unwrap();
        let ptr_depth = tail.chars().take_while(|&c| c == '*').count();
        let name = tail[ptr_depth..].to_owned();
        let ty = if ptr_depth == 0 {
            head.trim().to_owned()
        } else {
            format!("{} {}", head.trim(), "*".repeat(ptr_depth))
        };
        out.push((ty, name));
    }
    assert!(!out.is_empty(), "{struct_name}: no members parsed");
    out
}

#[test]
fn header_member_order_matches_mirror() {
    // Expected sequences = the Rust mirror's field order (`src/ffi.rs`).
    // Types are header spellings; `lfMLstr` is `char *` (a single pointer).
    let mount: &[(String, String)] = &[
        ("lfMLstr".to_owned(), "Name".to_owned()),
        ("char **".to_owned(), "Compat".to_owned()),
    ];
    assert_eq!(header_members("lfMount"), mount, "lfMount order drift");
    let camera: &[(String, String)] = &[
        ("lfMLstr".to_owned(), "Maker".to_owned()),
        ("lfMLstr".to_owned(), "Model".to_owned()),
        ("lfMLstr".to_owned(), "Variant".to_owned()),
        ("char *".to_owned(), "Mount".to_owned()),
        ("float".to_owned(), "CropFactor".to_owned()),
        ("int".to_owned(), "Score".to_owned()),
    ];
    assert_eq!(header_members("lfCamera"), camera, "lfCamera order drift");
    let lens: &[(String, String)] = &[
        ("lfMLstr".to_owned(), "Maker".to_owned()),
        ("lfMLstr".to_owned(), "Model".to_owned()),
        ("float".to_owned(), "MinFocal".to_owned()),
        ("float".to_owned(), "MaxFocal".to_owned()),
        ("float".to_owned(), "MinAperture".to_owned()),
        ("float".to_owned(), "MaxAperture".to_owned()),
        ("char **".to_owned(), "Mounts".to_owned()),
        ("float".to_owned(), "CenterX".to_owned()),
        ("float".to_owned(), "CenterY".to_owned()),
        ("float".to_owned(), "CropFactor".to_owned()),
        ("float".to_owned(), "AspectRatio".to_owned()),
        ("lfLensType".to_owned(), "Type".to_owned()),
        (
            "lfLensCalibDistortion **".to_owned(),
            "CalibDistortion".to_owned(),
        ),
        ("lfLensCalibTCA **".to_owned(), "CalibTCA".to_owned()),
        (
            "lfLensCalibVignetting **".to_owned(),
            "CalibVignetting".to_owned(),
        ),
        ("lfLensCalibCrop **".to_owned(), "CalibCrop".to_owned()),
        ("lfLensCalibFov **".to_owned(), "CalibFov".to_owned()),
        (
            "lfLensCalibRealFocal **".to_owned(),
            "CalibRealFocal".to_owned(),
        ),
        ("int".to_owned(), "Score".to_owned()),
    ];
    assert_eq!(header_members("lfLens"), lens, "lfLens order drift");

    // Sizes (LP64: pointers 8, float/int/enum 4).
    // lfMount: 2 pointers, no padding.
    assert_eq!(size_of::<lfMount>(), 16);
    // lfCamera: 4 pointers (32) + float + int, no padding.
    assert_eq!(size_of::<lfCamera>(), 40);
    // lfLens: 2 pointers (16) + 4 floats (32) + pointer (40) + 4 floats
    // (56) + enum (60) + 4 pad (first calib pointer needs align 8 at 64)
    // + 6 pointers (112) + int (116) + 4 tail pad (align 8) = 120.
    assert_eq!(size_of::<lfLens>(), 120);

    // Rust-side anchor: every mirror field sits at its C offset.
    assert_eq!(offset_of!(lfMount, Name), 0);
    assert_eq!(offset_of!(lfMount, Compat), 8);
    assert_eq!(offset_of!(lfCamera, Maker), 0);
    assert_eq!(offset_of!(lfCamera, Model), 8);
    assert_eq!(offset_of!(lfCamera, Variant), 16);
    assert_eq!(offset_of!(lfCamera, Mount), 24);
    assert_eq!(offset_of!(lfCamera, CropFactor), 32);
    assert_eq!(offset_of!(lfCamera, Score), 36);
    assert_eq!(offset_of!(lfLens, Maker), 0);
    assert_eq!(offset_of!(lfLens, Model), 8);
    assert_eq!(offset_of!(lfLens, MinFocal), 16);
    assert_eq!(offset_of!(lfLens, MaxFocal), 20);
    assert_eq!(offset_of!(lfLens, MinAperture), 24);
    assert_eq!(offset_of!(lfLens, MaxAperture), 28);
    assert_eq!(offset_of!(lfLens, Mounts), 32);
    assert_eq!(offset_of!(lfLens, CenterX), 40);
    assert_eq!(offset_of!(lfLens, CenterY), 44);
    assert_eq!(offset_of!(lfLens, CropFactor), 48);
    assert_eq!(offset_of!(lfLens, AspectRatio), 52);
    assert_eq!(offset_of!(lfLens, Type), 56);
    assert_eq!(offset_of!(lfLens, CalibDistortion), 64);
    assert_eq!(offset_of!(lfLens, CalibTCA), 72);
    assert_eq!(offset_of!(lfLens, CalibVignetting), 80);
    assert_eq!(offset_of!(lfLens, CalibCrop), 88);
    assert_eq!(offset_of!(lfLens, CalibFov), 96);
    assert_eq!(offset_of!(lfLens, CalibRealFocal), 104);
    assert_eq!(offset_of!(lfLens, Score), 112);
}

#[test]
fn known_entry_values() {
    let mut db = LensfunDb::open().unwrap();
    let dir = workspace_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    db.load_dir(&dir).unwrap();

    // Display strings need not equal the EXIF search strings (values below
    // were printed from the pinned database first, then pinned here).
    for (maker, model, want_model, want_mount) in [
        ("SONY", "ILCE-7RM5", "Alpha 7R V", "Sony E"),
        ("Nikon", "Nikon Z 8", "Z 8", "Nikon Z"),
    ] {
        let cams = db.find_cameras(Some(maker), Some(model)).unwrap();
        assert!(!cams.is_empty(), "{maker}/{model} must be found");
        let cam = &cams[0];
        assert_eq!(cam.model(), Some(want_model));
        assert_eq!(cam.mount(), Some(want_mount));
        assert_eq!(cam.crop_factor(), 1.0);
    }

    let cams = db
        .find_cameras(Some("Canon"), Some("Canon EOS 5D Mark IV"))
        .unwrap();
    let fisheyes = db
        .find_lenses(
            Some(&cams[0]),
            None,
            Some("Canon EF 8-15mm f/4L Fisheye USM"),
        )
        .unwrap();
    assert!(!fisheyes.is_empty(), "EF 8-15 fisheye must be found");
    let fish = &fisheyes[0];
    assert_eq!(fish.lens_type(), Geometry::FisheyeEquisolid);
    assert_eq!(fish.min_focal(), 8.0);

    let cams = db
        .find_cameras(Some("Canon"), Some("Canon EOS R5"))
        .unwrap();
    let primes = db
        .find_lenses(Some(&cams[0]), None, Some("Canon RF 50mm F1.8 STM"))
        .unwrap();
    assert!(!primes.is_empty(), "RF 50/1.8 must be found");
    let prime = &primes[0];
    assert_eq!(prime.lens_type(), Geometry::Rectilinear);
    assert_eq!(prime.min_aperture(), 1.8);
}
