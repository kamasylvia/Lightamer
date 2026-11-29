// SPDX-License-Identifier: GPL-3.0-or-later
//! The five-module RAW-head chain (`rawprepare` -> `temperature` ->
//! `highlights` (opposed) -> `hotpixels` -> `demosaic`, upstream order)
//! against the verbatim upstream oracle: four true ARW tiles run both
//! sides and compare pixels plus chain state.
//!
//! Lives here (not in any module crate) because the module crates sit on
//! layer L1 and same-layer edges are forbidden: testkit sits at L5 and may
//! depend on all of them. One decode for the binary.
//!
//! Every tile compares as its own image (tile-sized facts, origin zero):
//! opposed refuses sub-frame calls, so the fact box always matches the tile
//! box. Temperature runs fixed as-shot multipliers; highlights runs the
//! default opposed method; hotpixels and demosaic run defaults.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile origins, share ratios): values are small
// and exact, so the casts below cannot lose anything.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const TILE: u32 = 256;

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2).
fn bayer_number(cell: CfaColor) -> Option<u32> {
    match cell {
        CfaColor::Red => Some(0),
        CfaColor::Green => Some(1),
        CfaColor::Blue => Some(2),
        _ => None,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated).
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let number = |index: usize| bayer_number(cells[index]).expect("RGB Bayer cell");
    let low = number(0) | number(1) << 2 | number(2) << 4 | number(3) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Maps decoded facts to oracle demosaic-plus-temperature facts (Bayer
/// only, like the temperature chain test).
fn facts_for_oracle(image: &ImageInfo) -> oracle::DemoTempFacts {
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
    oracle::DemoTempFacts {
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
        wb: raw.wb,
        xyz_to_cam: raw.xyz_to_cam_d65,
        iso: raw.iso,
    }
}

/// Tile-sized facts over a real capture: same levels, white balance, ISO,
/// and CFA, frame box shrunk to the tile with zero loader crop (each tile
/// compares as its own image).
fn tile_image(full: &ImageInfo, edge: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(edge).expect("edge fits");
    raw.p_height = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, full.input_space).with_raw(raw)
}

/// As-shot temperature params both sides take (green-normalized, preset 0).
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
    let params = json.as_object().cloned().expect("object");
    let scalars = oracle::TempParams {
        red: normed[0] as f32,
        green: 1.0,
        blue: normed[2] as f32,
        various: fourth as f32,
        preset: 0,
        late_correction: false,
    };
    (params, scalars)
}

/// Default opposed highlights params both sides take.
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
    let params = json.as_object().cloned().expect("object");
    let scalars = oracle::HlParams {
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
    };
    (params, scalars)
}

/// Default hotpixels params both sides take.
fn hotpixels_case() -> (Map<String, Value>, oracle::HotParams) {
    let json = json!({
        "strength": {"type": "float", "value": 0.25},
        "threshold": {"type": "float", "value": 0.05},
        "markfixed": {"type": "bool", "value": false},
        "permissive": {"type": "bool", "value": false},
    });
    let params = json.as_object().cloned().expect("object");
    let scalars = oracle::HotParams {
        strength: 0.25,
        threshold: 0.05,
        markfixed: false,
        permissive: false,
    };
    (params, scalars)
}

/// Default demosaic params both sides take (RCD, everything else neutral).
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
    let params = json.as_object().cloned().expect("object");
    (params, oracle::DemoParams::defaults())
}

/// Runs our five-module chain over one tile: five commits in order, then
/// five processes with the state evolving. Middles stay 1-wide; only the
/// demosaic output widens to 4.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
// Five mechanical commit/process stages mirroring the three-stage chain
// test's shape; splitting would scatter one chain.
fn run_ours_chain(
    rawprepare: &SharedModule,
    temperature: &SharedModule,
    highlights: &SharedModule,
    hotpixels: &SharedModule,
    demosaic: &SharedModule,
    rp_params: &Map<String, Value>,
    tp_params: &Map<String, Value>,
    hl_params: &Map<String, Value>,
    hot_params: &Map<String, Value>,
    dm_params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    rin: Roi,
    kind: PipeKind,
) -> (Vec<f32>, PipeState, Roi) {
    let mut commit_state = PipeState::from_image(image);
    let rp_data = rawprepare
        .commit(rp_params, image, &mut commit_state, kind)
        .expect("rawprepare commit");
    let mid0 = rawprepare.roi_out(&rp_data, rin);
    let tp_data = temperature
        .commit(tp_params, image, &mut commit_state, kind)
        .expect("temperature commit");
    let mid1 = temperature.roi_out(&tp_data, mid0);
    let hl_data = highlights
        .commit(hl_params, image, &mut commit_state, kind)
        .expect("highlights commit");
    let mid2 = highlights.roi_out(&hl_data, mid1);
    let hot_data = hotpixels
        .commit(hot_params, image, &mut commit_state, kind)
        .expect("hotpixels commit");
    let mid3 = hotpixels.roi_out(&hot_data, mid2);
    let dm_data = demosaic
        .commit(dm_params, image, &mut commit_state, kind)
        .expect("demosaic commit");
    let rout = demosaic.roi_out(&dm_data, mid3);
    let tile = |roi: Roi| {
        let w = u32::try_from(roi.width).expect("tile width");
        let h = u32::try_from(roi.height).expect("tile height");
        (w, h, usize::try_from(roi.width).expect("tile stride"))
    };
    let (in_w, in_h, in_stride) = tile(rin);
    let (m0_w, m0_h, m0_stride) = tile(mid0);
    let (m1_w, m1_h, m1_stride) = tile(mid1);
    let (m2_w, m2_h, m2_stride) = tile(mid2);
    let (m3_w, m3_h, m3_stride) = tile(mid3);
    let mut middle0 = vec![0.0; m0_stride * usize::try_from(m0_h).expect("m0 rows")];
    let mut middle1 = vec![0.0; m1_stride * usize::try_from(m1_h).expect("m1 rows")];
    let mut middle2 = vec![0.0; m2_stride * usize::try_from(m2_h).expect("m2 rows")];
    let mut middle3 = vec![0.0; m3_stride * usize::try_from(m3_h).expect("m3 rows")];
    let out_w = u32::try_from(rout.width).expect("out width");
    let out_h = u32::try_from(rout.height).expect("out height");
    let out_stride = usize::try_from(rout.width).expect("out stride") * 4;
    let mut output = vec![0.0; out_stride * usize::try_from(out_h).expect("out rows")];
    let mut state = PipeState::from_image(image);
    macro_rules! stage {
        ($module:expr, $data:expr, $in_buf:expr, $in_w:expr, $in_h:expr, $in_s:expr, $out_buf:expr, $out_w:expr, $out_h:expr, $out_s:expr, $in_ch:expr, $out_ch:expr, $rin:expr, $rout:expr, $what:literal) => {{
            let input_plane =
                Plane::from_slice_channels(&$in_buf, $in_w, $in_h, $in_s, $in_ch).expect($what);
            let mut output_plane =
                PlaneMut::from_slice_channels(&mut $out_buf, $out_w, $out_h, $out_s, $out_ch)
                    .expect($what);
            $module
                .process(
                    &$data,
                    &input_plane,
                    &mut output_plane,
                    $rin,
                    $rout,
                    &mut state,
                )
                .expect($what);
        }};
    }
    stage!(
        rawprepare,
        rp_data,
        input,
        in_w,
        in_h,
        in_stride,
        middle0,
        m0_w,
        m0_h,
        m0_stride,
        1,
        1,
        rin,
        mid0,
        "rawprepare"
    );
    stage!(
        temperature,
        tp_data,
        middle0,
        m0_w,
        m0_h,
        m0_stride,
        middle1,
        m1_w,
        m1_h,
        m1_stride,
        1,
        1,
        mid0,
        mid1,
        "temperature"
    );
    stage!(
        highlights,
        hl_data,
        middle1,
        m1_w,
        m1_h,
        m1_stride,
        middle2,
        m2_w,
        m2_h,
        m2_stride,
        1,
        1,
        mid1,
        mid2,
        "highlights"
    );
    stage!(
        hotpixels,
        hot_data,
        middle2,
        m2_w,
        m2_h,
        m2_stride,
        middle3,
        m3_w,
        m3_h,
        m3_stride,
        1,
        1,
        mid2,
        mid3,
        "hotpixels"
    );
    stage!(
        demosaic, dm_data, middle3, m3_w, m3_h, m3_stride, output, out_w, out_h, out_stride, 1, 4,
        mid3, rout, "demosaic"
    );
    (output, state, rout)
}

/// Asserts the gate triple and prints the numbers for the report, including
/// the bitwise share.
fn assert_gate(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_eq!(ours.len(), theirs.len(), "{label}: same pixel count");
    let diff = compare_planes(ours, theirs);
    let identical = ours
        .iter()
        .zip(theirs.iter())
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count();
    let share = identical as f64 / ours.len().max(1) as f64;
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6} bitwise={identical}/{} ({share:.6})",
        diff.mean_abs,
        diff.max_abs,
        diff.in_tolerance,
        ours.len(),
    );
    assert!(
        diff.mean_abs < f64::from(MEAN_ABS_GATE),
        "{label}: mean_abs {} over gate",
        diff.mean_abs
    );
    assert!(
        diff.in_tolerance > IN_TOLERANCE_GATE,
        "{label}: in_tol {} under gate",
        diff.in_tolerance
    );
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

/// Four tile regions: top-left, center, brightest, darkest 256px blocks.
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

#[test]
fn five_module_chain_matches_oracle_on_four_true_tiles() {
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
    let rawprepare = lightamer_iop_raw::lookup_implemented("rawprepare").expect("implemented");
    let temperature = lightamer_iop_color::lookup_implemented("temperature").expect("implemented");
    let highlights = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let hotpixels = lightamer_iop_raw::lookup_implemented("hotpixels").expect("implemented");
    let demosaic = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let raw = image.raw.expect("raw facts");
    let (tp_params, tp_oracle) = as_shot_case(default_coeffs(&raw));
    let (hl_params, hl_oracle) = opposed_case();
    let (hot_params, hot_oracle) = hotpixels_case();
    let (dm_params, dm_oracle) = demosaic_case();
    let rp_params = Map::new();
    let rp_oracle = oracle::rawprepare_defaults(&facts.base).expect("oracle defaults");
    for (label, x, y) in tile_regions(&sample) {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let tile = frame.as_slice().to_vec();
        // Each tile runs as its own image at origin zero (the opposed
        // whole-frame gate needs the fact box to match the tile box).
        let w = i32::try_from(TILE).expect("tile fits");
        let rin = Roi::new(0, 0, w, w, 1.0);
        let (ours, our_state, our_rout) = run_ours_chain(
            &rawprepare,
            &temperature,
            &highlights,
            &hotpixels,
            &demosaic,
            &rp_params,
            &tp_params,
            &hl_params,
            &hot_params,
            &dm_params,
            &image,
            &tile,
            rin,
            PipeKind::Full,
        );
        let (theirs, their_state, their_rout) =
            oracle::run_rawprepare_temperature_highlights_hotpixels_demosaic(
                &facts,
                &rp_oracle,
                &tp_oracle,
                &hl_oracle,
                &hot_oracle,
                &dm_oracle,
                oracle::PipeType::Full,
                oracle::TileInput::F32(&tile),
                to_oracle_roi(rin),
            )
            .expect("oracle chain runs");
        let tag = format!("chain5 {label}");
        assert_eq!(
            (our_rout.width, our_rout.height),
            (their_rout.width, their_rout.height),
            "{tag}: roi widths agree"
        );
        assert_gate(&tag, &ours, &theirs);
        assert!(their_state.enabled, "{tag}: oracle stays enabled");
        assert!(their_state.temp_enabled, "{tag}: oracle publishes wb");
        assert_eq!(
            our_state.temperature.coeffs, their_state.temp_coeffs,
            "{tag}: published coeffs"
        );
        assert_eq!(
            our_state.processed_maximum, their_state.processed_maximum,
            "{tag}: maxima"
        );
        assert_eq!(
            our_state.temperature.late_correction, their_state.temp_late,
            "{tag}: late flag"
        );
    }
}
