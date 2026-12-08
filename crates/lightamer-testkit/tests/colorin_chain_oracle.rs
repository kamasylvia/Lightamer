// SPDX-License-Identifier: GPL-3.0-or-later
//! The six-module RAW chain through `colorin` (`rawprepare` -> `temperature`
//! -> `highlights` (opposed) -> `hotpixels` -> `demosaic` -> `colorin`,
//! upstream order) against the verbatim upstream oracle on four true ARW
//! tiles, plus colorin's whole/tiled/streamed renders compared bitwise.
//!
//! Lives here (testkit, L5) because the pipe and the module crates meet only
//! above their layers. Each tile compares as its own image at origin zero
//! (the opposed whole-frame gate needs the fact box to match the tile box).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile origins, small exact extents).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ImageInfo, PipeKind as TraitsKind, PixelFormat as WireFormat, RawFacts,
    SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, StreamPiece};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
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

/// Oracle color facts over one tile-sized image (no DNG matrix: ARW).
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

fn assert_gate(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_eq!(ours.len(), theirs.len(), "{label}: same pixel count");
    let diff = compare_planes(ours, theirs);
    let identical = ours
        .iter()
        .zip(theirs.iter())
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count();
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6} bitwise={identical}/{}",
        diff.mean_abs,
        diff.max_abs,
        diff.in_tolerance,
        ours.len()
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

fn to_oracle_roi(roi: GeomRoi) -> oracle::Roi {
    oracle::Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

#[test]
#[allow(clippy::too_many_lines)] // one six-stage chain plus its oracle call
fn six_module_chain_matches_oracle_on_four_true_tiles() {
    use lightamer_iop_color::modules::temperature::default_coeffs;
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let raw = image.raw.expect("raw facts");
    let (tp_params, tp_oracle) = as_shot_case(default_coeffs(&raw));
    let (hl_params, hl_oracle) = opposed_case();
    let (hot_params, hot_oracle) = hotpixels_case();
    let (dm_params, dm_oracle) = demosaic_case();
    let rp_params = Map::new();
    let rp_oracle = oracle::rawprepare_defaults(&facts.base).expect("oracle defaults");
    let colorin_params = Map::new();
    let colorin_oracle = oracle::ColorParams {
        profile_type: 12, // DT_COLORSPACE_ENHANCED_MATRIX
        filename: String::new(),
        intent: 0,
        normalize: 0,
        blue_mapping: false,
        work_type: 4, // DT_COLORSPACE_LIN_REC2020
        filename_work: String::new(),
        output_rgb: true,
    };
    let nodes = vec![
        node("rawprepare", &rp_params),
        node("temperature", &tp_params),
        node("highlights", &hl_params),
        node("hotpixels", &hot_params),
        node("demosaic", &dm_params),
        node("colorin", &colorin_params),
    ];
    for (label, x, y) in tile_regions(&sample) {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let tile = frame.as_slice().to_vec();
        let input = Frame::from_parts(
            tile.clone(),
            FrameExtent::new(0, 0, TILE, TILE),
            PixelFormat::MonoF32,
        )
        .expect("input frame");
        let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
        let cancel = || false;
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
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
        let ours = rendered.frame().as_slice();
        let (theirs, their_state, their_rout) =
            oracle::run_raw_temperature_highlights_hotpixels_demosaic_colorin(
                &facts,
                &rp_oracle,
                &tp_oracle,
                &hl_oracle,
                &hot_oracle,
                &dm_oracle,
                &colorin_oracle,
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
                i32::try_from(rendered.frame().extent().width).expect("width"),
                i32::try_from(rendered.frame().extent().height).expect("height"),
            ),
            (their_rout.width, their_rout.height),
            "{label}: output sizes agree"
        );
        assert_gate(&format!("chain6 {label}"), ours, &theirs);
        assert!(their_state.enabled, "{label}: oracle stays enabled");
        assert!(their_state.temp_enabled, "{label}: oracle publishes wb");
    }
}

/// colorin alone through the pipe: whole, tiled, and streamed renders are
/// bitwise equal (pointwise module, zero declared overlap).
#[test]
fn colorin_tiled_and_streamed_match_whole_frame() {
    let edge = 256u32;
    let mut raw = RawFacts {
        black: [0; 4],
        white: 65535,
        wb: [1.0; 4],
        xyz_to_cam_d65: Some([
            0.4124, 0.3576, 0.1804, //
            0.2126, 0.7152, 0.0722, //
            0.0193, 0.1192, 0.9503, //
        ]),
        cam_to_xyz_d65: None,
        cfa: CfaPattern::Bayer([
            CfaColor::Red,
            CfaColor::Green,
            CfaColor::Green,
            CfaColor::Blue,
        ]),
        crop_x: 0,
        crop_y: 0,
        p_width: i32::try_from(edge).expect("edge"),
        p_height: i32::try_from(edge).expect("edge"),
        uncropped_width: i32::try_from(edge).expect("edge"),
        uncropped_height: i32::try_from(edge).expect("edge"),
        linear_response_limit: 1.0,
        iso: 100.0,
        hdr: false,
        four_bayer: false,
        s_raw: false,
        monochrome: false,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    };
    raw.crop_x = 0;
    let image = ImageInfo::new(edge, edge, lightamer_iop_traits::ColorSpace::Rgb)
        .with_format(WireFormat::RgbaF32Premul)
        .with_raw(raw);
    let mut pixels = Vec::with_capacity(usize::try_from(edge * edge).expect("area") * 4);
    for y in 0..edge {
        for x in 0..edge {
            let fx = x as f32 / (edge - 1) as f32;
            let fy = y as f32 / (edge - 1) as f32;
            pixels.extend_from_slice(&[fx, fy, 1.0 - fx, 1.0]);
        }
    }
    let input = Frame::from_parts(
        pixels,
        FrameExtent::new(0, 0, edge, edge),
        PixelFormat::RgbaF32Premul,
    )
    .expect("input frame");
    let nodes = vec![node("colorin", &Map::new())];
    let cancel = || false;
    let roi = GeomRoi::new(
        0,
        0,
        i32::try_from(edge).expect("edge"),
        i32::try_from(edge).expect("edge"),
        1.0,
    )
    .expect("roi");
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 2,
        process: 1,
        final_out: roi,
        cancel: &cancel,
    };
    let mut whole_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let whole = whole_pipe.render(&req).expect("whole renders");
    let want = whole.frame().as_slice().to_vec();
    // The planner's no-gain gate (upstream 2.2, `tiling.c:599-610`) refuses
    // to tile a factor-2 module, so the pipeline tiled path is unreachable
    // for colorin by design; the module-level forced-tile test lives in
    // lightamer-iop-color/tests/colorin_oracle.rs.
    let mut stream_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let stride = usize::try_from(edge).expect("edge") * 4;
    let mut streamed = vec![0.0f32; want.len()];
    stream_pipe
        .render_stream(&req, |piece: StreamPiece| {
            let src = piece.plane.frame.as_slice();
            let pw = usize::try_from(piece.extent.width).expect("piece width") * 4;
            let ph = usize::try_from(piece.extent.height).expect("piece height");
            let ox = usize::try_from(piece.extent.x).expect("piece x") * 4;
            let oy = usize::try_from(piece.extent.y).expect("piece y");
            for r in 0..ph {
                let from = &src[r * pw..(r + 1) * pw];
                let base = (oy + r) * stride + ox;
                streamed[base..base + pw].copy_from_slice(from);
            }
            Ok(())
        })
        .expect("colorin streams");
    assert_eq!(streamed, want, "streamed moved bytes");
}
