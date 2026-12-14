// SPDX-License-Identifier: GPL-3.0-or-later
//! colorin against the verbatim upstream oracle: real ARW tiles on the
//! camera-matrix path (bitwise gate), synthetic primaries/gradients, the
//! explicit sRGB `.icc` file leg, the DNG embedded-matrix leg, and
//! tiling parity.
//!
//! One decode per binary: the true-tile test holds a single `RawSample`.
//! The six-module chain test lives in testkit (layering).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile origins, channel ramps): values are small
// and exact, so the casts below cannot lose anything.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi,
    SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const DNG: &str = "5G4A9394-compressed-lossless.DNG";
const TILE: u32 = 256;

fn bayer_number(cell: CfaColor) -> Option<u32> {
    match cell {
        CfaColor::Red => Some(0),
        CfaColor::Green => Some(1),
        CfaColor::Blue => Some(2),
        _ => None,
    }
}

fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let number = |index: usize| bayer_number(cells[index]).expect("RGB Bayer cell");
    let low = number(0) | number(1) << 2 | number(2) << 4 | number(3) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Oracle color facts over one decoded image. The DNG-embedded matrix slot
/// is filled only when `d65` is given (the DNG leg); ARW runs leave it
/// absent, like upstream.
fn facts_for_oracle(image: &ImageInfo, d65: Option<[f32; 9]>) -> oracle::ColorFacts {
    let raw = image.raw.expect("mosaic facts");
    let black = [
        u16::try_from(raw.black[0]).expect("black fits u16"),
        u16::try_from(raw.black[1]).expect("black fits u16"),
        u16::try_from(raw.black[2]).expect("black fits u16"),
        u16::try_from(raw.black[3]).expect("black fits u16"),
    ];
    let (filters, xtrans) = match raw.cfa {
        CfaPattern::Bayer(cells) => (bayer_filters(cells), [0; 36]),
        CfaPattern::XTrans(cells) => {
            let mut table = [0u8; 36];
            for (slot, cell) in table.iter_mut().zip(cells.iter()) {
                *slot = match cell {
                    CfaColor::Red => 0,
                    CfaColor::Green => 1,
                    CfaColor::Blue => 2,
                    _ => 255,
                };
            }
            (9, table)
        }
        CfaPattern::None => (0, [0; 36]),
    };
    oracle::ColorFacts {
        base: oracle::Facts {
            width: i32::try_from(image.width).expect("width fits"),
            height: i32::try_from(image.height).expect("height fits"),
            p_width: raw.p_width,
            p_height: raw.p_height,
            crop: [raw.crop_x, raw.crop_y, 0, 0],
            black,
            white: raw.white,
            filters,
            xtrans,
            flags: oracle::DT_IMAGE_RAW,
            buf_channels: 4,
            buf_datatype: oracle::BufferType::Float,
            id: 1,
        },
        iso: raw.iso,
        wb: raw.wb,
        xyz_to_cam: raw.xyz_to_cam_d65,
        d65_color_matrix: d65,
        profile: None,
        camera_makermodel: "oracle".to_owned(),
    }
}

/// Upstream's post-reload default params for a RAW matrix image: the
/// enhanced-matrix request falls back to the embedded/standard matrix in
/// commit exactly like ours.
fn default_oracle_params() -> oracle::ColorParams {
    oracle::ColorParams {
        profile_type: 12, // DT_COLORSPACE_ENHANCED_MATRIX
        filename: String::new(),
        intent: 0,
        normalize: 0,
        blue_mapping: false,
        work_type: 4, // DT_COLORSPACE_LIN_REC2020
        filename_work: String::new(),
        output_rgb: true,
    }
}

fn run_ours(
    module: &SharedModule,
    params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    rin: Roi,
    kind: PipeKind,
) -> (Vec<f32>, PipeState, Roi) {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, kind)
        .expect("commit");
    let rout = module.roi_out(&data, rin);
    let w = u32::try_from(rout.width).expect("rout width");
    let h = u32::try_from(rout.height).expect("rout height");
    let stride = usize::try_from(rout.width).expect("stride") * 4;
    let mut output = vec![0.0; stride * usize::try_from(h).expect("rows")];
    let in_stride = usize::try_from(rin.width).expect("in stride") * 4;
    let input_plane = Plane::from_slice_channels(
        input,
        u32::try_from(rin.width).expect("rin width"),
        u32::try_from(rin.height).expect("rin height"),
        in_stride,
        4,
    )
    .expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, w, h, stride, 4).expect("output plane");
    let mut state = PipeState::from_image(image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("process");
    (output, state, rout)
}

fn assert_bitwise(label: &str, ours: &[f32], theirs: &[f32]) {
    let diff = compare_planes(ours, theirs);
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6}",
        diff.mean_abs, diff.max_abs, diff.in_tolerance
    );
    assert!(
        diff.mean_abs < f64::from(MEAN_ABS_GATE),
        "{label}: mean_abs over gate"
    );
    assert!(
        diff.in_tolerance > IN_TOLERANCE_GATE,
        "{label}: in_tol under gate"
    );
    assert_eq!(diff.max_abs, 0.0, "{label}: not bitwise");
}

fn to_oracle_roi(roi: Roi) -> oracle::Roi {
    oracle::Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

/// Expands a mono tile into RGBA: three channel-scaled copies plus alpha.
fn expand_rgb(mono: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(mono.len() * 4);
    for &v in mono {
        out.extend_from_slice(&[v, v * 0.9, v * 0.8, 1.0]);
    }
    out
}

#[test]
fn lookup_and_tables_cover_colorin() {
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    assert_eq!(module.id(), "colorin");
    assert!(
        lightamer_iop_color::MODULES
            .iter()
            .any(|desc| desc.id == "colorin"),
        "descriptor table holds colorin"
    );
    assert_eq!(module.desc().params.fields.expect("fields").len(), 8);
    assert_eq!(
        module.colorspaces(),
        (ColorSpace::Rgb, ColorSpace::Rgb),
        "source: the static callbacks answer RGB (the Lab arm is per-commit)"
    );
}

#[test]
fn camera_matrix_path_is_bitwise_on_six_true_tiles() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let oracle_facts = facts_for_oracle(&image, None);
    let oracle_params = default_oracle_params();
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let (width, height) = sample.size();
    assert!(width >= TILE && height >= TILE, "sample holds 256px tiles");
    let means = sample.block_means(TILE);
    let stride = usize::try_from(width.div_ceil(TILE)).expect("grid stride");
    let full_cols = width / TILE;
    let full_rows = height / TILE;
    let mut best = (0u32, 0u32, f32::MIN);
    let mut worst = (0u32, 0u32, f32::MAX);
    for row in 0..full_rows {
        for col in 0..full_cols {
            let mean = means
                [usize::try_from(row).expect("row") * stride + usize::try_from(col).expect("col")];
            if mean > best.2 {
                best = (col, row, mean);
            }
            if mean < worst.2 {
                worst = (col, row, mean);
            }
        }
    }
    let regions = [
        ("top-left", 0, 0),
        ("top-right", width - TILE, 0),
        ("bottom-left", 0, height - TILE),
        ("bottom-right", width - TILE, height - TILE),
        ("center", (width - TILE) / 2, (height - TILE) / 2),
        ("brightest", best.0 * TILE, best.1 * TILE),
    ];
    for (label, x, y) in regions {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let input = expand_rgb(frame.as_slice());
        let w = i32::try_from(TILE).expect("tile fits");
        let rin = Roi::new(extent.x, extent.y, w, w, 1.0);
        let (ours, _, our_rout) =
            run_ours(&module, &Map::new(), &image, &input, rin, PipeKind::Full);
        let (theirs, _) = oracle::run_colorin(
            &oracle_facts,
            &oracle_params,
            oracle::PipeType::Full,
            &input,
            to_oracle_roi(rin),
            to_oracle_roi(our_rout),
        )
        .expect("oracle run");
        assert_bitwise(&format!("matrix/{label}"), &ours, &theirs);
    }
    let _ = worst;
}

#[test]
fn synthetic_primaries_and_gradients_are_bitwise() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let oracle_facts = facts_for_oracle(&image, None);
    let oracle_params = default_oracle_params();
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let side = 64u32;
    let mut cases: Vec<(String, Vec<f32>)> = Vec::new();
    let mut solids = Vec::new();
    for rgb in [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 0.0],
        [0.25, 0.25, 0.25],
    ] {
        solids.push([rgb[0], rgb[1], rgb[2], 1.0]);
    }
    let mut flat = Vec::new();
    for pixel in &solids {
        for _ in 0..usize::try_from(side * side).expect("area") {
            flat.extend_from_slice(pixel);
        }
    }
    cases.push(("solids".to_owned(), flat));
    let mut ramp = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            ramp.extend_from_slice(&[fx, fy, 1.0 - fx, 1.0]);
        }
    }
    cases.push(("ramp".to_owned(), ramp));
    let roi = Roi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    );
    for (label, input) in cases {
        let (ours, _, rout) = run_ours(&module, &Map::new(), &image, &input, roi, PipeKind::Full);
        let (theirs, _) = oracle::run_colorin(
            &oracle_facts,
            &oracle_params,
            oracle::PipeType::Full,
            &input,
            to_oracle_roi(roi),
            to_oracle_roi(rout),
        )
        .expect("oracle run");
        assert_bitwise(&label, &ours, &theirs);
    }
}

/// Lab-output cmatrix leg: `output_rgb = false` runs `dt_XYZ_to_Lab` on
/// every pixel, and a dark ramp lands in its `x <= epsilon` branch, where
/// upstream multiplies by the rounded `1 / 116` (a plain `/ 116` is 1 ulp
/// away for some inputs).
#[test]
fn lab_output_matrix_path_is_bitwise_in_the_dark_leg() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let oracle_facts = facts_for_oracle(&image, None);
    let mut oracle_params = default_oracle_params();
    oracle_params.output_rgb = false;
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let params = json!({"output_rgb": {"type": "bool", "value": false}})
        .as_object()
        .cloned()
        .expect("object");
    let side = 64u32;
    let mut input = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            input.extend_from_slice(&[0.02 * fx, 0.02 * fy, 0.001 * fx * fy, 1.0]);
        }
    }
    let roi = Roi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    );
    let (ours, _, rout) = run_ours(&module, &params, &image, &input, roi, PipeKind::Full);
    let (theirs, _) = oracle::run_colorin(
        &oracle_facts,
        &oracle_params,
        oracle::PipeType::Full,
        &input,
        to_oracle_roi(roi),
        to_oracle_roi(rout),
    )
    .expect("oracle run");
    assert_bitwise("lab-dark", &ours, &theirs);
}

#[test]
fn tiled_rows_match_the_whole_tile() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let side = 128u32;
    let mut input = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            input.extend_from_slice(&[fx, fy, 1.0 - fx, 1.0]);
        }
    }
    let roi = Roi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    );
    let (whole, _, _) = run_ours(&module, &Map::new(), &image, &input, roi, PipeKind::Full);
    // Two horizontal bands with their own origins: the module is pointwise,
    // so the bytes must not move.
    let mut stitched = vec![0.0f32; whole.len()];
    for y in [0i32, 64i32] {
        let band_roi = Roi::new(0, y, i32::try_from(side).expect("side"), 64, 1.0);
        let band_input = &input[usize::try_from(y).expect("y") * side as usize * 4..];
        let (part, _, _) = run_ours(
            &module,
            &Map::new(),
            &image,
            band_input,
            band_roi,
            PipeKind::Full,
        );
        let dst = &mut stitched[usize::try_from(y).expect("y") * side as usize * 4..];
        dst[..part.len()].copy_from_slice(&part);
    }
    assert_eq!(whole, stitched, "tiled rows moved bytes");
}

#[test]
fn explicit_srgb_icc_matches_the_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let Some(profile) =
        lightamer_color::profile::builtin_profile(lightamer_color::profile::BuiltinProfile::Srgb)
    else {
        skip!(Corpus, "lcms2 refuses to build sRGB");
        return;
    };
    let Ok(bytes) = profile.icc() else {
        skip!(Corpus, "lcms2 cannot serialize sRGB");
        return;
    };
    let path = std::env::temp_dir().join(format!(
        "lightamer-colorin-{}-{}.icc",
        std::process::id(),
        TILE
    ));
    if std::fs::write(&path, &bytes).is_err() {
        skip!(Corpus, "cannot write a temp ICC");
        return;
    }
    let path_text = path.to_string_lossy().into_owned();
    assert!(
        oracle::add_file_profile(&path_text),
        "oracle registers the ICC"
    );
    let oracle_facts = facts_for_oracle(&image, None);
    let mut oracle_params = default_oracle_params();
    oracle_params.profile_type = 0; // DT_COLORSPACE_FILE
    oracle_params.filename = path_text.clone();
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let params = json!({
        "type": {"type": "int", "value": 0},
        "filename": {"type": "text", "value": path_text},
    })
    .as_object()
    .cloned()
    .expect("object");
    let side = 64u32;
    let mut input = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            input.extend_from_slice(&[fx, fy, 1.0 - fx, 1.0]);
        }
    }
    let roi = Roi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    );
    let (ours, _, rout) = run_ours(&module, &params, &image, &input, roi, PipeKind::Full);
    let (theirs, _) = oracle::run_colorin(
        &oracle_facts,
        &oracle_params,
        oracle::PipeType::Full,
        &input,
        to_oracle_roi(roi),
        to_oracle_roi(rout),
    )
    .expect("oracle run");
    let diff = compare_planes(&ours, &theirs);
    eprintln!(
        "icc/srgb: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6}",
        diff.mean_abs, diff.max_abs, diff.in_tolerance
    );
    assert_eq!(diff.max_abs, 0.0, "icc not bitwise: {}", diff.max_abs);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn dng_embedded_matrix_leg_matches_the_oracle() {
    let Some(sample) = RawSample::open(DNG) else {
        skip!(Corpus, "missing {DNG}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {DNG}");
        return;
    };
    let Some(matrix) = image.raw.expect("raw facts").xyz_to_cam_d65 else {
        skip!(Corpus, "{DNG} carries no D65 color matrix");
        return;
    };
    // The pipe carries rawspeed's D65 matrix as the embedded matrix fact
    // (darktable's EXIF leg differs only by AnalogBalance/CameraCalibration/
    // illuminant adaptation, absent in this corpus file).
    let oracle_facts = facts_for_oracle(&image, Some(matrix));
    let mut oracle_params = default_oracle_params();
    oracle_params.profile_type = 10; // DT_COLORSPACE_EMBEDDED_MATRIX
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let side = 64u32;
    let mut input = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            input.extend_from_slice(&[fx, fy, 1.0 - fx, 1.0]);
        }
    }
    let roi = Roi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    );
    let (ours, _, rout) = run_ours(&module, &Map::new(), &image, &input, roi, PipeKind::Full);
    let (theirs, _) = oracle::run_colorin(
        &oracle_facts,
        &oracle_params,
        oracle::PipeType::Full,
        &input,
        to_oracle_roi(roi),
        to_oracle_roi(rout),
    )
    .expect("oracle run");
    assert_bitwise("dng/embedded-matrix", &ours, &theirs);
}
