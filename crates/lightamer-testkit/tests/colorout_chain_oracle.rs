// SPDX-License-Identifier: GPL-3.0-or-later
//! The full RAW chain through `colorout` (and the trailing `gamma`) against
//! the verbatim upstream oracle on four true ARW tiles, plus the chain's
//! whole/tiled/streamed renders compared bitwise.
//!
//! Lives in testkit (L5) because the pipe and the module crates meet only
//! above their layers. Each tile compares as its own image at origin zero.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile origins, small exact extents).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ImageInfo, PipeKind as TraitsKind, PixelFormat as WireFormat,
    SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, StreamPiece};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use lightamer_testkit::{RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const TILE: u32 = 256;

fn lookup(id: &str) -> Option<SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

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

fn facts_for_oracle(image: &ImageInfo) -> oracle::ColorFacts {
    let raw = image.raw.expect("mosaic facts");
    let black = [
        u16::try_from(raw.black[0]).expect("black fits u16"),
        u16::try_from(raw.black[1]).expect("black fits u16"),
        u16::try_from(raw.black[2]).expect("black fits u16"),
        u16::try_from(raw.black[3]).expect("black fits u16"),
    ];
    let cells = match raw.cfa {
        CfaPattern::Bayer(cells) => Some(cells),
        CfaPattern::XTrans(_) | CfaPattern::None => None,
    }
    .expect("chain test runs Bayer only");
    oracle::ColorFacts {
        base: oracle::Facts {
            width: i32::try_from(image.width).expect("width fits"),
            height: i32::try_from(image.height).expect("height fits"),
            p_width: raw.p_width,
            p_height: raw.p_height,
            crop: [raw.crop_x, raw.crop_y, 0, 0],
            black,
            white: raw.white,
            filters: bayer_filters(cells),
            xtrans: [0; 36],
            flags: oracle::DT_IMAGE_RAW,
            buf_channels: 1,
            buf_datatype: oracle::BufferType::Uint16,
            id: 1,
        },
        iso: raw.iso,
        wb: raw.wb,
        xyz_to_cam: raw.xyz_to_cam_d65,
        d65_color_matrix: None,
        profile: None,
        camera_makermodel: "oracle".to_owned(),
    }
}

fn tile_image(full: &ImageInfo, edge: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(edge).expect("edge fits");
    raw.p_height = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, full.input_space)
        .with_format(WireFormat::MonoF32)
        .with_raw(raw)
}

fn as_shot_case(coeffs: [f64; 4]) -> (Map<String, Value>, oracle::TempParams) {
    let normed = [
        coeffs[0] / coeffs[1],
        1.0,
        coeffs[2] / coeffs[1],
        coeffs[3] / coeffs[1],
    ];
    let fourth = if normed[3].is_finite() {
        normed[3]
    } else {
        1.0
    };
    let json = json!({
        "red": {"type": "float", "value": normed[0]},
        "green": {"type": "float", "value": 1.0},
        "blue": {"type": "float", "value": normed[2]},
        "various": {"type": "float", "value": fourth},
        "preset": {"type": "int", "value": 0},
        "late_correction": {"type": "bool", "value": false},
    });
    (
        json.as_object().cloned().expect("object"),
        oracle::TempParams {
            red: normed[0] as f32,
            green: 1.0,
            blue: normed[2] as f32,
            various: fourth as f32,
            preset: 0,
            late_correction: false,
        },
    )
}

fn opposed_case() -> (Map<String, Value>, oracle::HlParams) {
    let json = json!({
        "mode": {"type": "int", "value": 5},
        "strength": {"type": "float", "value": 0.0},
        "clip": {"type": "float", "value": 1.0},
        "noise_level": {"type": "float", "value": 0.0},
        "iterations": {"type": "int", "value": 30},
        "scales": {"type": "int", "value": 6},
        "candidating": {"type": "float", "value": 0.4},
        "combine": {"type": "float", "value": 2.0},
        "recovery": {"type": "int", "value": 0},
        "solid_color": {"type": "float", "value": 0.0},
    });
    (
        json.as_object().cloned().expect("object"),
        oracle::HlParams {
            mode: 5,
            strength: 0.0,
            clip: 1.0,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        },
    )
}

fn hotpixels_case() -> (Map<String, Value>, oracle::HotParams) {
    let json = json!({
        "strength": {"type": "float", "value": 0.25},
        "threshold": {"type": "float", "value": 0.05},
        "markfixed": {"type": "bool", "value": false},
        "permissive": {"type": "bool", "value": false},
    });
    (
        json.as_object().cloned().expect("object"),
        oracle::HotParams {
            strength: 0.25,
            threshold: 0.05,
            markfixed: false,
            permissive: false,
        },
    )
}

fn demosaic_case() -> (Map<String, Value>, oracle::DemoParams) {
    let json = json!({
        "green_eq": {"type": "int", "value": 0},
        "median_thrs": {"type": "float", "value": 0.0},
        "color_smoothing": {"type": "int", "value": 0},
        "demosaicing_method": {"type": "int", "value": 5},
        "lmmse_refine": {"type": "int", "value": 1},
        "dual_thrs": {"type": "float", "value": 0.2},
        "cs_radius": {"type": "float", "value": 0.5},
        "cs_thrs": {"type": "float", "value": 0.4},
        "cs_boost": {"type": "float", "value": 0.0},
        "cs_iter": {"type": "int", "value": 8},
        "cs_center": {"type": "float", "value": 0.0},
        "cs_enabled": {"type": "bool", "value": false},
        "moire_thrs": {"type": "float", "value": 0.0},
        "moire_mix": {"type": "float", "value": 0.0},
        "dng_gainmap": {"type": "bool", "value": true},
    });
    (
        json.as_object().cloned().expect("object"),
        oracle::DemoParams::defaults(),
    )
}

fn node(id: &str, params: &Map<String, Value>) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params: params.clone(),
        blend: None,
    }
}

fn tile_regions(sample: &RawSample) -> [(&'static str, u32, u32); 4] {
    let (width, height) = sample.size();
    assert!(width > TILE && height > TILE, "sample holds 256px tiles");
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
    [
        ("top-left", 0, 0),
        ("center", (width - TILE) / 2, (height - TILE) / 2),
        ("brightest", best.0 * TILE, best.1 * TILE),
        ("darkest", worst.0 * TILE, worst.1 * TILE),
    ]
}

fn assert_bitwise(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_eq!(ours.len(), theirs.len(), "{label}: same pixel count");
    let diff = compare_planes(ours, theirs);
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6}",
        diff.mean_abs, diff.max_abs, diff.in_tolerance
    );
    assert_eq!(diff.max_abs, 0.0, "{label}: not bitwise");
}

fn to_oracle_roi(roi: GeomRoi) -> oracle::Roi {
    oracle::Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

struct Cases {
    rp_params: Map<String, Value>,
    rp_oracle: oracle::Params,
    tp_params: Map<String, Value>,
    tp_oracle: oracle::TempParams,
    hl_params: Map<String, Value>,
    hl_oracle: oracle::HlParams,
    hot_params: Map<String, Value>,
    hot_oracle: oracle::HotParams,
    dm_params: Map<String, Value>,
    dm_oracle: oracle::DemoParams,
    colorin_oracle: oracle::ColorParams,
}

fn cases(full: &ImageInfo) -> Cases {
    use lightamer_iop_color::modules::temperature::default_coeffs;
    let raw = full.raw.expect("raw facts");
    let (tp_params, tp_oracle) = as_shot_case(default_coeffs(&raw));
    let (hl_params, hl_oracle) = opposed_case();
    let (hot_params, hot_oracle) = hotpixels_case();
    let (dm_params, dm_oracle) = demosaic_case();
    Cases {
        rp_params: Map::new(),
        rp_oracle: oracle::rawprepare_defaults(&facts_for_oracle(full).base)
            .expect("oracle defaults"),
        tp_params,
        tp_oracle,
        hl_params,
        hl_oracle,
        hot_params,
        hot_oracle,
        dm_params,
        dm_oracle,
        colorin_oracle: oracle::ColorParams {
            profile_type: 12, // DT_COLORSPACE_ENHANCED_MATRIX
            filename: String::new(),
            intent: 0,
            normalize: 0,
            blue_mapping: false,
            work_type: 4, // DT_COLORSPACE_LIN_REC2020
            filename_work: String::new(),
            output_rgb: true,
        },
    }
}

fn chain_nodes(cases: &Cases, colorout: &Map<String, Value>, with_gamma: bool) -> Vec<PipeNode> {
    let mut nodes = vec![
        node("rawprepare", &cases.rp_params),
        node("temperature", &cases.tp_params),
        node("highlights", &cases.hl_params),
        node("hotpixels", &cases.hot_params),
        node("demosaic", &cases.dm_params),
        node("colorin", &Map::new()),
        node("colorout", colorout),
    ];
    if with_gamma {
        nodes.push(node("gamma", &Map::new()));
    }
    nodes
}

fn render_whole(
    sample: &RawSample,
    image: &ImageInfo,
    x: u32,
    y: u32,
    nodes: &[PipeNode],
) -> (Vec<f32>, u32, u32) {
    let extent = FrameExtent::new(
        i32::try_from(x).expect("tile x"),
        i32::try_from(y).expect("tile y"),
        TILE,
        TILE,
    );
    let (frame, _) = sample.region(extent).expect("region converts");
    let input = Frame::from_parts(
        frame.as_slice().to_vec(),
        FrameExtent::new(0, 0, TILE, TILE),
        PixelFormat::MonoF32,
    )
    .expect("input frame");
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let cancel = || false;
    let req = RenderRequest {
        nodes,
        lookup: &lookup,
        image,
        input: &input,
        input_id: 1,
        process: 1,
        final_out: GeomRoi::new(
            0,
            0,
            i32::try_from(TILE).expect("tile"),
            i32::try_from(TILE).expect("tile"),
            1.0,
        )
        .expect("frame roi"),
        cancel: &cancel,
    };
    let rendered = pipe.render(&req).expect("chain renders");
    let extent = rendered.frame().extent();
    (
        rendered.frame().as_slice().to_vec(),
        extent.width,
        extent.height,
    )
}

#[test]
#[allow(clippy::too_many_lines)] // one chain, two profiles, one oracle call each
fn seven_module_chain_matches_oracle_on_true_tiles() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let cases = cases(&full);
    for (profile_label, profile_type) in [("sRGB", 1), ("DisplayP3", 26)] {
        let colorout_params = json!({
            "type": {"type": "int", "value": profile_type},
            "filename": {"type": "text", "value": ""},
            "intent": {"type": "int", "value": 0},
        });
        let colorout_params = colorout_params.as_object().cloned().expect("object");
        let colorout_oracle = oracle::ColoroutParams {
            profile_type,
            filename: String::new(),
            intent: 0,
        };
        let nodes = chain_nodes(&cases, &colorout_params, false);
        for (label, x, y) in tile_regions(&sample) {
            let (ours, width, height) = render_whole(&sample, &image, x, y, &nodes);
            let extent = FrameExtent::new(
                i32::try_from(x).expect("tile x"),
                i32::try_from(y).expect("tile y"),
                TILE,
                TILE,
            );
            let (frame, _) = sample.region(extent).expect("region converts");
            let tile = frame.as_slice().to_vec();
            let (theirs, state, rout) =
                oracle::run_raw_temperature_highlights_hotpixels_demosaic_colorin_colorout(
                    &facts,
                    &cases.rp_oracle,
                    &cases.tp_oracle,
                    &cases.hl_oracle,
                    &cases.hot_oracle,
                    &cases.dm_oracle,
                    &cases.colorin_oracle,
                    &colorout_oracle,
                    oracle::PipeType::Full,
                    oracle::TileInput::F32(&tile),
                    to_oracle_roi(
                        GeomRoi::new(
                            0,
                            0,
                            i32::try_from(TILE).expect("tile"),
                            i32::try_from(TILE).expect("tile"),
                            1.0,
                        )
                        .expect("roi"),
                    ),
                )
                .expect("oracle chain runs");
            assert_eq!(
                (
                    i32::try_from(width).expect("width"),
                    i32::try_from(height).expect("height")
                ),
                (rout.width, rout.height),
                "{label}: output sizes agree"
            );
            assert_bitwise(&format!("chain7 {profile_label} {label}"), &ours, &theirs);
            assert!(state.enabled, "{label}: oracle stays enabled");
        }
    }
}

#[test]
fn eight_module_chain_with_gamma_matches_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let cases = cases(&full);
    let colorout_oracle = oracle::ColoroutParams::defaults();
    let nodes = chain_nodes(&cases, &Map::new(), true);
    for (label, x, y) in tile_regions(&sample) {
        let (ours, _, _) = render_whole(&sample, &image, x, y, &nodes);
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let tile = frame.as_slice().to_vec();
        let (theirs, _, _) =
            oracle::run_raw_temperature_highlights_hotpixels_demosaic_colorin_colorout_gamma(
                &facts,
                &cases.rp_oracle,
                &cases.tp_oracle,
                &cases.hl_oracle,
                &cases.hot_oracle,
                &cases.dm_oracle,
                &cases.colorin_oracle,
                &colorout_oracle,
                &oracle::GammaParams::defaults(),
                oracle::PipeType::Full,
                oracle::TileInput::F32(&tile),
                to_oracle_roi(
                    GeomRoi::new(
                        0,
                        0,
                        i32::try_from(TILE).expect("tile"),
                        i32::try_from(TILE).expect("tile"),
                        1.0,
                    )
                    .expect("roi"),
                ),
            )
            .expect("oracle chain runs");
        assert_bitwise(&format!("chain8 {label}"), &ours, &theirs);
        // gamma's normal arm forces lane 3 to 1.0 on both sides.
        for pixel in ours.as_chunks::<4>().0 {
            assert_eq!(pixel[3], 1.0, "{label}: opaque alpha");
        }
    }
}

/// The `colorin` -> RGB->Lab -> `colorout` segment renders the same bytes
/// whole-frame, tiled, and streamed (both modules are pixel-local and
/// overlap-free).
#[test]
#[allow(clippy::too_many_lines)] // one whole/tiled/stream comparison
fn colorin_colorout_whole_tiled_and_streamed_agree() {
    let side = 256u32;
    let frame_bytes = u64::from(side) * u64::from(side) * 4 * 4;
    let mut buf = Vec::with_capacity(side as usize * side as usize * 4);
    for y in 0..side {
        for x in 0..side {
            let fx = x as f32 / (side - 1) as f32;
            let fy = y as f32 / (side - 1) as f32;
            buf.extend_from_slice(&[fx, fy, 1.0 - fx * fy, 1.0]);
        }
    }
    let extent = FrameExtent::new(0, 0, side, side);
    let input = Frame::from_parts(buf, extent, PixelFormat::RgbaF32Premul).expect("input");
    let image = ImageInfo::new(side, side, lightamer_iop_traits::ColorSpace::Rgb)
        .with_format(WireFormat::RgbaF32Premul);
    let colorin_params = json!({
        "type": {"type": "int", "value": 3}, // DT_COLORSPACE_LIN_REC709
        "type_work": {"type": "int", "value": 4}, // DT_COLORSPACE_LIN_REC2020
    });
    let colorin_params = colorin_params.as_object().cloned().expect("object");
    let colorout_params = json!({
        "type": {"type": "int", "value": 1}, // DT_COLORSPACE_SRGB
    });
    let colorout_params = colorout_params.as_object().cloned().expect("object");
    let nodes = [
        node("colorin", &colorin_params),
        node("colorout", &colorout_params),
    ];
    let final_out = GeomRoi::new(
        0,
        0,
        i32::try_from(side).expect("side"),
        i32::try_from(side).expect("side"),
        1.0,
    )
    .expect("frame roi");
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let mut whole_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let whole = whole_pipe.render(&req).expect("whole render");
    let whole_bytes = whole.frame().as_slice().to_vec();

    let mut tiled_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, frame_bytes * 5 / 2, 0);
    let tiled = tiled_pipe.render(&req).expect("tiled render");
    assert!(
        tiled_pipe
            .last_trace()
            .iter()
            .any(|report| report.process_calls > 1),
        "the tight budget tiles at least one node"
    );
    {
        let t = tiled.frame().as_slice();
        for (index, (a, b)) in t.iter().zip(whole_bytes.iter()).enumerate() {
            let pixel = index / 4;
            assert!(
                a.to_bits() == b.to_bits(),
                "tiled differs at value {index} (pixel {pixel} = {px},{py}) : {a} vs {b}",
                px = pixel % side as usize,
                py = pixel / side as usize
            );
        }
    }
    assert_eq!(
        tiled.frame().as_slice(),
        whole_bytes.as_slice(),
        "tiled differs from whole frame"
    );

    let mut out = Frame::alloc(extent, PixelFormat::RgbaF32Premul).expect("output frame");
    let mut stream_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let summary = stream_pipe
        .render_stream(&req, |piece: StreamPiece| {
            let src = piece.plane.frame.as_slice();
            let ox = usize::try_from(piece.extent.x).expect("ox");
            let oy = usize::try_from(piece.extent.y).expect("oy");
            for row in 0..piece.extent.height as usize {
                let seg = &src[row * piece.extent.width as usize * 4
                    ..(row + 1) * piece.extent.width as usize * 4];
                let dst = out
                    .row_mut(u32::try_from(oy + row).expect("row"))
                    .expect("row");
                dst[ox * 4..ox * 4 + seg.len()].copy_from_slice(seg);
            }
            Ok(())
        })
        .expect("stream render");
    assert!(summary.pieces >= 1);
    assert_eq!(
        out.as_slice(),
        whole_bytes.as_slice(),
        "streamed differs from whole frame"
    );
}
