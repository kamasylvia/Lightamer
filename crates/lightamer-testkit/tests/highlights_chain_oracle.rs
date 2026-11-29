// SPDX-License-Identifier: GPL-3.0-or-later
//! The three-module RAW-head chain (`rawprepare` -> `temperature` ->
//! `highlights`, upstream order) against the verbatim upstream oracle: four
//! true ARW tiles times three highlights methods times five param sets run
//! both sides and compare pixels plus chain state.
//!
//! Lives here (not in any module crate) because all three module crates sit
//! on layer L1 and same-layer edges are forbidden: testkit sits at L5 and
//! may depend on all three. One decode for the binary.
//!
//! Every tile compares as its own image (tile-sized facts, origin zero):
//! opposed refuses sub-frame calls, so the fact box always matches the tile
//! box. Temperature runs fixed as-shot multipliers, so highlights always
//! sees white-balance-published state; the highlights threshold/strength
//! sweep is what varies.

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

/// Test-side highlights params: the twelve settings both sides take.
struct HlCase {
    mode: i32,
    clip: f32,
    strength: f32,
}

impl HlCase {
    fn json(&self) -> Map<String, Value> {
        json!({
            "mode": {"type": "int", "value": self.mode},
            "blendL": {"type": "float", "value": 1.0},
            "blendC": {"type": "float", "value": 0.0},
            "strength": {"type": "float", "value": self.strength},
            "clip": {"type": "float", "value": self.clip},
            "noise_level": {"type": "float", "value": 0.0},
            "iterations": {"type": "int", "value": 30},
            "scales": {"type": "int", "value": 6},
            "candidating": {"type": "float", "value": 0.4},
            "combine": {"type": "float", "value": 2.0},
            "recovery": {"type": "int", "value": 0},
            "solid_color": {"type": "float", "value": 0.0},
        })
        .as_object()
        .cloned()
        .expect("object literal")
    }

    fn oracle(&self) -> oracle::HlParams {
        oracle::HlParams {
            mode: self.mode,
            blend_l: 1.0,
            blend_c: 0.0,
            strength: self.strength,
            clip: self.clip,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        }
    }
}

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2); [`None`] for
/// non-RGB cells (never in these tests).
fn bayer_number(cell: CfaColor) -> Option<u32> {
    match cell {
        CfaColor::Red => Some(0),
        CfaColor::Green => Some(1),
        CfaColor::Blue => Some(2),
        CfaColor::Cyan
        | CfaColor::Magenta
        | CfaColor::Yellow
        | CfaColor::White
        | CfaColor::FujiGreen
        | CfaColor::Unknown => None,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated).
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let number = |index: usize| bayer_number(cells[index]).expect("RGB Bayer cell");
    let low = number(0) | number(1) << 2 | number(2) << 4 | number(3) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Maps decoded facts to oracle temperature facts (Bayer only, like the
/// temperature chain test).
fn facts_for_oracle(image: &ImageInfo) -> oracle::TempFacts {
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
    let (filters, xtrans) = (bayer_filters(cells), [0; 36]);
    oracle::TempFacts {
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
            buf_channels: 1,
            // Stored u16 words (asserted at the test top), like the
            // temperature chain: rawprepare's commit legs read this.
            buf_datatype: oracle::BufferType::Uint16,
            id: 1,
        },
        wb: raw.wb,
        xyz_to_cam: raw.xyz_to_cam_d65,
    }
}

/// Tile-sized facts over a real capture: same levels, white balance, and
/// CFA, frame box shrunk to the tile with zero loader crop (each tile
/// compares as its own image).
fn tile_image(full: &ImageInfo, edge: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(edge).expect("edge fits");
    raw.p_height = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, full.input_space).with_raw(raw)
}

/// Runs our three-module chain over one tile: three commits in order, then
/// three processes with the state evolving.
#[allow(clippy::too_many_arguments)]
fn run_ours_chain(
    rawprepare: &SharedModule,
    temperature: &SharedModule,
    highlights: &SharedModule,
    rp_params: &Map<String, Value>,
    tp_params: &Map<String, Value>,
    hl_params: &Map<String, Value>,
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
    let rout = highlights.roi_out(&hl_data, mid1);
    let tile = |roi: Roi| {
        let w = u32::try_from(roi.width).expect("tile width");
        let h = u32::try_from(roi.height).expect("tile height");
        (w, h, usize::try_from(roi.width).expect("tile stride"))
    };
    let (in_w, in_h, in_stride) = tile(rin);
    let (m0_w, m0_h, m0_stride) = tile(mid0);
    let (m1_w, m1_h, m1_stride) = tile(mid1);
    let (out_w, out_h, out_stride) = tile(rout);
    let mut middle0 = vec![0.0; m0_stride * usize::try_from(m0_h).expect("m0 rows")];
    let mut middle1 = vec![0.0; m1_stride * usize::try_from(m1_h).expect("m1 rows")];
    let mut output = vec![0.0; out_stride * usize::try_from(out_h).expect("out rows")];
    let mut state = PipeState::from_image(image);
    {
        let input_plane =
            Plane::from_slice_channels(input, in_w, in_h, in_stride, 1).expect("chain input");
        let mut middle_plane =
            PlaneMut::from_slice_channels(&mut middle0, m0_w, m0_h, m0_stride, 1)
                .expect("chain middle0");
        rawprepare
            .process(
                &rp_data,
                &input_plane,
                &mut middle_plane,
                rin,
                mid0,
                &mut state,
            )
            .expect("rawprepare process");
    }
    {
        let middle_plane =
            Plane::from_slice_channels(&middle0, m0_w, m0_h, m0_stride, 1).expect("chain m0");
        let mut out_plane = PlaneMut::from_slice_channels(&mut middle1, m1_w, m1_h, m1_stride, 1)
            .expect("chain middle1");
        temperature
            .process(
                &tp_data,
                &middle_plane,
                &mut out_plane,
                mid0,
                mid1,
                &mut state,
            )
            .expect("temperature process");
    }
    {
        let middle_plane =
            Plane::from_slice_channels(&middle1, m1_w, m1_h, m1_stride, 1).expect("chain m1");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, out_w, out_h, out_stride, 1)
                .expect("chain output");
        highlights
            .process(
                &hl_data,
                &middle_plane,
                &mut output_plane,
                mid1,
                rout,
                &mut state,
            )
            .expect("highlights process");
    }
    (output, state, rout)
}

/// Asserts the gate triple and prints the numbers for the report, including
/// the bitwise share (highlights calls through `sqrt`/`cbrt`, where Rust
/// and C need not agree on the last bit).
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

/// Runs every method times every param set over one tile: both chains,
/// gates, and state assertions.
#[allow(clippy::too_many_arguments)]
fn run_tile_sweep(
    rawprepare: &SharedModule,
    temperature: &SharedModule,
    highlights: &SharedModule,
    rp_params: &Map<String, Value>,
    rp_oracle: &oracle::Params,
    tp_params: &Map<String, Value>,
    tp_oracle: &oracle::TempParams,
    image: &ImageInfo,
    facts: &oracle::TempFacts,
    tile: &[f32],
    rin: Roi,
    kind: PipeKind,
    label: &str,
    sets: &[(&str, f32, f32)],
    methods: &[(i32, &str)],
) {
    for (mode, method) in methods {
        for (set, clip, strength) in sets {
            let case = HlCase {
                mode: *mode,
                clip: *clip,
                strength: *strength,
            };
            let hl_params = case.json();
            let hl_oracle = case.oracle();
            let (ours, our_state, our_rout) = run_ours_chain(
                rawprepare,
                temperature,
                highlights,
                rp_params,
                tp_params,
                &hl_params,
                image,
                tile,
                rin,
                kind,
            );
            let (theirs, their_state, their_rout) = oracle::run_rawprepare_temperature_highlights(
                facts,
                rp_oracle,
                tp_oracle,
                &hl_oracle,
                oracle::PipeType::Full,
                oracle::TileInput::F32(tile),
                to_oracle_roi(rin),
            )
            .expect("oracle chain runs");
            let tag = format!("chain {method} {set} {label}");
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
}

#[test]
fn chain_matches_oracle_on_four_tiles_times_three_methods_times_five_param_sets() {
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
    let raw = image.raw.expect("raw facts");
    let as_shot = default_coeffs(&raw);
    let (tp_params, tp_oracle) = as_shot_case(as_shot);
    let rp_params = Map::new();
    let rp_oracle = oracle::rawprepare_defaults(&facts.base).expect("oracle defaults");
    // Default plus the threshold/strength sweep (1.0/0.0 equal the defaults,
    // so the sweep lists the distinct values).
    let sets: [(&str, f32, f32); 5] = [
        ("default", 1.0, 0.0),
        ("clip-0.5", 0.5, 0.0),
        ("clip-2.0", 2.0, 0.0),
        ("strength-0.5", 1.0, 0.5),
        ("strength-1.0", 1.0, 1.0),
    ];
    let methods: [(i32, &str); 3] = [(0, "clip"), (1, "lch"), (5, "opposed")];
    let white = f32::from(u16::try_from(raw.white).expect("white fits u16"));
    for (label, x, y) in tile_regions(&sample) {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let mut tile = frame.as_slice().to_vec();
        // Two tiles carry an artificial overexposed block (twice the white
        // point, so it stays clipped past normalization at every threshold
        // except the highest sweep point).
        let overexposed = label == "brightest" || label == "darkest";
        if overexposed {
            let edge = usize::try_from(TILE).expect("tile edge");
            for r in 100..108 {
                for c in 100..108 {
                    tile[r * edge + c] = 2.0 * white;
                }
            }
        }
        // Each tile runs as its own image at origin zero (the opposed
        // whole-frame gate needs the fact box to match the tile box).
        let w = i32::try_from(TILE).expect("tile fits");
        let rin = Roi::new(0, 0, w, w, 1.0);
        let kind = PipeKind::Full;
        run_tile_sweep(
            &rawprepare,
            &temperature,
            &highlights,
            &rp_params,
            &rp_oracle,
            &tp_params,
            &tp_oracle,
            &image,
            &facts,
            &tile,
            rin,
            kind,
            label,
            &sets,
            &methods,
        );
    }
}

/// Test-side segments params: the six settings the rebuild sweep varies.
struct SegCase {
    clip: f32,
    strength: f32,
    noise_level: f32,
    candidating: f32,
    combine: f32,
    recovery: i32,
}

impl SegCase {
    fn json(&self) -> Map<String, Value> {
        json!({
            "mode": {"type": "int", "value": 4},
            "blendL": {"type": "float", "value": 1.0},
            "blendC": {"type": "float", "value": 0.0},
            "strength": {"type": "float", "value": self.strength},
            "clip": {"type": "float", "value": self.clip},
            "noise_level": {"type": "float", "value": self.noise_level},
            "iterations": {"type": "int", "value": 30},
            "scales": {"type": "int", "value": 6},
            "candidating": {"type": "float", "value": self.candidating},
            "combine": {"type": "float", "value": self.combine},
            "recovery": {"type": "int", "value": self.recovery},
            "solid_color": {"type": "float", "value": 0.0},
        })
        .as_object()
        .cloned()
        .expect("object literal")
    }

    fn oracle(&self) -> oracle::HlParams {
        oracle::HlParams {
            mode: 4,
            blend_l: 1.0,
            blend_c: 0.0,
            strength: self.strength,
            clip: self.clip,
            noise_level: self.noise_level,
            iterations: 30,
            scales: 6,
            candidating: self.candidating,
            combine: self.combine,
            recovery: self.recovery,
            solid_color: 0.0,
        }
    }
}

/// The six segments rebuild sets the chain sweep runs.
fn segments_chain_sets() -> [(&'static str, SegCase); 6] {
    [
        (
            "default",
            SegCase {
                clip: 1.0,
                strength: 0.0,
                noise_level: 0.0,
                candidating: 0.4,
                combine: 2.0,
                recovery: 0,
            },
        ),
        (
            "clip-0.5",
            SegCase {
                clip: 0.5,
                strength: 0.0,
                noise_level: 0.0,
                candidating: 0.4,
                combine: 2.0,
                recovery: 0,
            },
        ),
        (
            "rebuild-small",
            SegCase {
                clip: 1.0,
                strength: 0.5,
                noise_level: 0.1,
                candidating: 0.4,
                combine: 2.0,
                recovery: 1,
            },
        ),
        (
            "rebuild-large",
            SegCase {
                clip: 1.0,
                strength: 0.5,
                noise_level: 0.0,
                candidating: 0.9,
                combine: 2.0,
                recovery: 2,
            },
        ),
        (
            "rebuild-generic",
            SegCase {
                clip: 1.0,
                strength: 0.5,
                noise_level: 0.1,
                candidating: 0.9,
                combine: 7.0,
                recovery: 5,
            },
        ),
        (
            "rebuild-flat",
            SegCase {
                clip: 1.0,
                strength: 1.0,
                noise_level: 0.1,
                candidating: 0.2,
                combine: 0.0,
                recovery: 6,
            },
        ),
    ]
}

/// Runs one segments chain gate both sides and asserts pixels plus state.
#[allow(clippy::too_many_arguments)]
fn assert_segments_chain_gate(
    rawprepare: &SharedModule,
    temperature: &SharedModule,
    highlights: &SharedModule,
    rp_params: &Map<String, Value>,
    rp_oracle: &oracle::Params,
    tp_params: &Map<String, Value>,
    tp_oracle: &oracle::TempParams,
    image: &ImageInfo,
    facts: &oracle::TempFacts,
    tile: &[f32],
    rin: Roi,
    kind: PipeKind,
    set: &str,
    case: &SegCase,
    label: &str,
) {
    let hl_params = case.json();
    let hl_oracle = case.oracle();
    let (ours, our_state, our_rout) = run_ours_chain(
        rawprepare,
        temperature,
        highlights,
        rp_params,
        tp_params,
        &hl_params,
        image,
        tile,
        rin,
        kind,
    );
    let (theirs, their_state, their_rout) = oracle::run_rawprepare_temperature_highlights(
        facts,
        rp_oracle,
        tp_oracle,
        &hl_oracle,
        oracle::PipeType::Full,
        oracle::TileInput::F32(tile),
        to_oracle_roi(rin),
    )
    .expect("oracle chain runs");
    let tag = format!("chain segments {set} {label}");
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

/// The chain with the segmentation method: four true tiles times six
/// rebuild sets, both sides with white balance published (so segments
/// reads live coefficients, unlike the zero-coefficient single-module
/// runs). Two tiles carry the artificial overexposed block.
#[test]
fn chain_segments_matches_oracle_on_four_tiles_times_six_rebuild_sets() {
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
    let raw = image.raw.expect("raw facts");
    let as_shot = default_coeffs(&raw);
    let (tp_params, tp_oracle) = as_shot_case(as_shot);
    let rp_params = Map::new();
    let rp_oracle = oracle::rawprepare_defaults(&facts.base).expect("oracle defaults");
    let sets = segments_chain_sets();
    let white = f32::from(u16::try_from(raw.white).expect("white fits u16"));
    for (label, x, y) in tile_regions(&sample) {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let mut tile = frame.as_slice().to_vec();
        if label == "brightest" || label == "darkest" {
            let edge = usize::try_from(TILE).expect("tile edge");
            for r in 100..108 {
                for c in 100..108 {
                    tile[r * edge + c] = 2.0 * white;
                }
            }
        }
        let w = i32::try_from(TILE).expect("tile fits");
        let rin = Roi::new(0, 0, w, w, 1.0);
        let kind = PipeKind::Full;
        for (set, case) in &sets {
            assert_segments_chain_gate(
                &rawprepare,
                &temperature,
                &highlights,
                &rp_params,
                &rp_oracle,
                &tp_params,
                &tp_oracle,
                &image,
                &facts,
                &tile,
                rin,
                kind,
                set,
                case,
                label,
            );
        }
    }
}
