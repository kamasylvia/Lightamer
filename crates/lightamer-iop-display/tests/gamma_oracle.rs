// SPDX-License-Identifier: GPL-3.0-or-later
//! `gamma` against the verbatim upstream oracle: the normal-mode copy
//! (channels 0..3, lane 3 = 1.0) over plain, alpha-varied, high and
//! negative pixels. Bitwise.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    ColorSpace, CommitData, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi,
};
use lightamer_oracle as oracle;
use lightamer_testkit::compare_planes;
use serde_json::{Map, Value};

const WIDTH: u32 = 16;
const HEIGHT: u32 = 4;

fn image() -> ImageInfo {
    ImageInfo::new(WIDTH, HEIGHT, ColorSpace::Rgb)
}

fn facts() -> oracle::ColorFacts {
    oracle::ColorFacts {
        base: oracle::Facts {
            width: i32::try_from(WIDTH).expect("width"),
            height: i32::try_from(HEIGHT).expect("height"),
            p_width: i32::try_from(WIDTH).expect("width"),
            p_height: i32::try_from(HEIGHT).expect("height"),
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

fn params() -> Map<String, Value> {
    Map::new()
}

fn run_ours(input: &[f32]) -> (Vec<f32>, CommitData) {
    let module = lightamer_iop_display::lookup_implemented("gamma").expect("gamma implemented");
    let image = image();
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params(), &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let stride = usize::try_from(WIDTH).expect("width") * 4;
    let mut output = vec![f32::NAN; stride * usize::try_from(HEIGHT).expect("height")];
    let plane = Plane::from_slice_channels(input, WIDTH, HEIGHT, stride, 4).expect("in");
    let mut out_plane =
        PlaneMut::from_slice_channels(&mut output, WIDTH, HEIGHT, stride, 4).expect("out");
    let roi = Roi::new(
        0,
        0,
        i32::try_from(WIDTH).expect("width"),
        i32::try_from(HEIGHT).expect("height"),
        1.0,
    );
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    (output, data)
}

fn run_theirs(input: &[f32]) -> Vec<f32> {
    let roi = oracle::Roi {
        x: 0,
        y: 0,
        width: i32::try_from(WIDTH).expect("width"),
        height: i32::try_from(HEIGHT).expect("height"),
        scale: 1.0,
    };
    let (output, _) = oracle::run_gamma(
        &facts(),
        &oracle::GammaParams::defaults(),
        oracle::PipeType::Full,
        input,
        roi,
        roi,
    )
    .expect("oracle run");
    output
}

#[test]
fn normal_mode_copy_is_bitwise() {
    let mut input = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for i in 0..WIDTH * HEIGHT {
        let v = i as f32 * 0.017 - 0.4;
        input.extend_from_slice(&[
            v,
            1.5 - v,
            -v * 0.5,
            match i % 5 {
                0 => 0.0,
                1 => 0.3,
                2 => 1.0,
                3 => -2.0,
                _ => 0.75,
            },
        ]);
    }
    let (ours, _) = run_ours(&input);
    let theirs = run_theirs(&input);
    let diff = compare_planes(&ours, &theirs);
    eprintln!(
        "gamma: mean_abs={:.3e} max_abs={:.3e}",
        diff.mean_abs, diff.max_abs
    );
    assert_eq!(diff.max_abs, 0.0, "gamma: not bitwise");
    for pixel in ours.as_chunks::<4>().0 {
        assert_eq!(pixel[3], 1.0, "lane 3 is forced opaque");
    }
}

#[test]
fn module_lives_in_the_display_table() {
    let module = lightamer_iop_display::lookup_implemented("gamma").expect("implemented");
    assert_eq!(module.id(), "gamma");
    assert!(
        lightamer_iop_display::MODULES
            .iter()
            .any(|d| d.id == "gamma"),
        "descriptor table holds gamma"
    );
    assert_eq!(module.colorspaces(), (ColorSpace::Rgb, ColorSpace::Rgb));
}
