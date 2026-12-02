// SPDX-License-Identifier: GPL-3.0-or-later
//! `colorout` against the verbatim upstream oracle: every SDR output
//! profile (matrix path and the XYZ/Lab lcms2 legs), a hand-built CLUT ICC
//! file, the missing-file sRGB fallback, and the Lab/leave-out passthrough.
//! Every comparison is bitwise (`max_abs == 0`), alpha lane included.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use std::path::PathBuf;

use lightamer_iop_traits::{
    ColorSpace, CommitData, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_testkit::{compare_planes, write_clut_icc};
use serde_json::{Map, Value, json};

const SIDE: u32 = 16;

fn oracle_facts(width: u32, height: u32) -> oracle::ColorFacts {
    oracle::ColorFacts {
        base: oracle::Facts {
            width: i32::try_from(width).expect("width"),
            height: i32::try_from(height).expect("height"),
            p_width: i32::try_from(width).expect("width"),
            p_height: i32::try_from(height).expect("height"),
            crop: [0, 0, 0, 0],
            black: [0; 4],
            white: 65535,
            filters: 0,
            xtrans: [0; 36],
            flags: 0,
            buf_channels: 4,
            buf_datatype: oracle::BufferType::Float,
            id: 1,
        },
        iso: 0.0,
        wb: [1.0; 4],
        xyz_to_cam: None,
        d65_color_matrix: None,
        profile: None,
        camera_makermodel: String::new(),
    }
}

fn image() -> ImageInfo {
    ImageInfo::new(SIDE, SIDE, ColorSpace::Lab)
}

/// Lab spread: below black, above white (unbounded extrapolation), full
/// chroma, and alpha 0/0.3/1.
fn lab_tile() -> Vec<f32> {
    let mut out = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let fx = x as f32 / (SIDE - 1) as f32;
            let fy = y as f32 / (SIDE - 1) as f32;
            let lab = [
                -10.0 + 170.0 * fx,
                -100.0 + 200.0 * fy,
                -100.0 + 200.0 * fx * fy,
                match (x + y) % 3 {
                    0 => 0.0,
                    1 => 0.3,
                    _ => 1.0,
                },
            ];
            out.extend_from_slice(&lab);
        }
    }
    out
}

fn lookup() -> SharedModule {
    lightamer_iop_color::lookup_implemented("colorout").expect("colorout implemented")
        as SharedModule
}

fn params(profile_type: i32, filename: &str, intent: i32) -> Map<String, Value> {
    json!({
        "type": {"type": "int", "value": profile_type},
        "filename": {"type": "text", "value": filename},
        "intent": {"type": "int", "value": intent},
    })
    .as_object()
    .expect("object")
    .clone()
}

fn run_ours(
    profile_type: i32,
    filename: &str,
    intent: i32,
    input: &[f32],
) -> (Vec<f32>, CommitData) {
    let module = lookup();
    let image = image();
    let mut commit_state = PipeState::from_image(&image);
    let params = params(profile_type, filename, intent);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let rout = module.roi_out(&data, roi());
    let stride = usize::try_from(SIDE).expect("side") * 4;
    let mut output = vec![f32::NAN; stride * usize::try_from(SIDE).expect("side")];
    let plane = Plane::from_slice_channels(input, SIDE, SIDE, stride, 4).expect("in");
    let mut out_plane =
        PlaneMut::from_slice_channels(&mut output, SIDE, SIDE, stride, 4).expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, roi(), rout, &mut state)
        .expect("process");
    (output, data)
}

fn roi() -> Roi {
    Roi::new(
        0,
        0,
        i32::try_from(SIDE).expect("side"),
        i32::try_from(SIDE).expect("side"),
        1.0,
    )
}

fn run_theirs(profile_type: i32, filename: &str, intent: i32, input: &[f32]) -> Vec<f32> {
    let facts = oracle_facts(SIDE, SIDE);
    let params = oracle::ColoroutParams {
        profile_type,
        filename: filename.to_owned(),
        intent,
    };
    let (output, _) = oracle::run_colorout(
        &facts,
        &params,
        oracle::PipeType::Full,
        input,
        oracle::Roi {
            x: 0,
            y: 0,
            width: i32::try_from(SIDE).expect("side"),
            height: i32::try_from(SIDE).expect("side"),
            scale: 1.0,
        },
        oracle::Roi {
            x: 0,
            y: 0,
            width: i32::try_from(SIDE).expect("side"),
            height: i32::try_from(SIDE).expect("side"),
            scale: 1.0,
        },
    )
    .expect("oracle run");
    output
}

fn assert_bitwise(label: &str, ours: &[f32], theirs: &[f32]) {
    let diff = compare_planes(ours, theirs);
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6}",
        diff.mean_abs, diff.max_abs, diff.in_tolerance
    );
    for (index, (a, b)) in ours.iter().zip(theirs).enumerate() {
        assert!(
            a.to_bits() == b.to_bits(),
            "{label}: first diff at {index}: ours {a} ({:08x}) vs oracle {b} ({:08x})",
            a.to_bits(),
            b.to_bits()
        );
    }
    assert_eq!(diff.max_abs, 0.0, "{label}: not bitwise");
}

#[test]
fn every_sdr_output_profile_is_bitwise() {
    let input = lab_tile();
    for (label, profile_type) in [
        ("sRGB", 1),
        ("AdobeRGB", 2),
        ("LinearRec709", 3),
        ("LinearRec2020", 4),
        ("XYZ", 5),
        ("Rec709", 20),
        ("ProPhoto", 21),
        ("DisplayP3", 26),
    ] {
        let (ours, _) = run_ours(profile_type, "", 0, &input);
        let theirs = run_theirs(profile_type, "", 0, &input);
        assert_bitwise(label, &ours, &theirs);
    }
}

#[test]
fn every_intent_is_bitwise_on_the_lcms_leg() {
    let input = lab_tile();
    for intent in 0..=3 {
        let (ours, _) = run_ours(5, "", intent, &input);
        let theirs = run_theirs(5, "", intent, &input);
        assert_bitwise(&format!("xyz intent {intent}"), &ours, &theirs);
    }
}

#[test]
fn lab_output_passes_the_tile_through() {
    let input = lab_tile();
    let (ours, data) = run_ours(6, "", 0, &input);
    assert_eq!(ours, input);
    assert_eq!(
        lookup().colorspaces_for(&data),
        (ColorSpace::Lab, ColorSpace::Lab)
    );
}

#[test]
fn leave_out_keeps_the_working_rgb() {
    let input: Vec<f32> = (0..(SIDE * SIDE * 4))
        .map(|i| {
            let i = i as f32;
            i * 0.001 - 1.0
        })
        .collect();
    let (ours, data) = run_ours(-1, "", 0, &input);
    assert_eq!(ours, input);
    assert_eq!(
        lookup().colorspaces_for(&data),
        (ColorSpace::Rgb, ColorSpace::Rgb)
    );
}

fn unique_icc_path() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "lightamer-colorout-clut-{}-{nanos}.icc",
        std::process::id()
    ))
}

#[test]
fn clut_icc_file_takes_the_lcms_leg_and_is_bitwise() {
    let path = unique_icc_path();
    write_clut_icc(&path).expect("write CLUT ICC");
    assert!(oracle::add_file_profile(path.to_str().expect("utf-8 path")));
    let input = lab_tile();
    let filename = path.to_str().expect("utf-8 path");
    let (ours, data) = run_ours(0, filename, 0, &input);
    let theirs = run_theirs(0, filename, 0, &input);
    assert_bitwise("clut file", &ours, &theirs);
    assert!(
        lookup().notices(&data).is_empty(),
        "a valid CLUT profile must not report a substitution"
    );
    std::fs::remove_file(&path).ok();
}

#[test]
fn missing_file_falls_back_to_srgb_like_upstream() {
    let input = lab_tile();
    let filename = "/nonexistent/lightamer/out.icc";
    let (ours, data) = run_ours(0, filename, 0, &input);
    let theirs = run_theirs(0, filename, 0, &input);
    assert_bitwise("missing file", &ours, &theirs);
    let notices = lookup().notices(&data);
    assert_eq!(notices.len(), 1, "{notices:?}");
}
