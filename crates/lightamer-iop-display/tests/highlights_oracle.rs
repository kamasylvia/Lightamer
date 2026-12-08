// SPDX-License-Identifier: GPL-3.0-or-later
//! highlights against the verbatim upstream oracle: single-module runs over
//! true ARW tiles plus synthetic tiles run both sides and compare pixels
//! plus chain state.
//!
//! One decode per binary: the true-tile tests hold a single `RawSample`
//! and slice regions out of it; synthetic tests allocate kilobytes. The
//! three-module chain test lives in testkit (layering: this crate cannot
//! depend on its siblings `lightamer-iop-raw` and `lightamer-iop-color`).
//!
//! Every tile compares as its own image (tile-sized facts): opposed refuses
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile origins, oracle scalars, share ratios):
// values are small and exact, so the casts below cannot lose anything.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, RawFacts,
    Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const TILE: u32 = 256;
/// Synthetic segments tile edge (whole-frame gate: the tile is its image).
const SEG_EDGE: usize = 48;

/// Test-side params: the ten settings both sides take.
#[allow(clippy::too_many_arguments)]
struct CaseParams {
    mode: i32,
    strength: f32,
    clip: f32,
    noise_level: f32,
    iterations: i32,
    scales: i32,
    candidating: f32,
    combine: f32,
    recovery: i32,
    solid_color: f32,
}

impl CaseParams {
    fn new(mode: i32, clip: f32) -> Self {
        Self {
            mode,
            strength: 0.0,
            clip,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        }
    }

    fn json(&self) -> Map<String, Value> {
        json!({
            "mode": {"type": "int", "value": self.mode},
            "strength": {"type": "float", "value": self.strength},
            "clip": {"type": "float", "value": self.clip},
            "noise_level": {"type": "float", "value": self.noise_level},
            "iterations": {"type": "int", "value": self.iterations},
            "scales": {"type": "int", "value": self.scales},
            "candidating": {"type": "float", "value": self.candidating},
            "combine": {"type": "float", "value": self.combine},
            "recovery": {"type": "int", "value": self.recovery},
            "solid_color": {"type": "float", "value": self.solid_color},
        })
        .as_object()
        .cloned()
        .expect("object literal")
    }

    fn oracle(&self) -> oracle::HlParams {
        oracle::HlParams {
            mode: self.mode,
            strength: self.strength,
            clip: self.clip,
            noise_level: self.noise_level,
            iterations: self.iterations,
            scales: self.scales,
            candidating: self.candidating,
            combine: self.combine,
            recovery: self.recovery,
            solid_color: self.solid_color,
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

/// Maps decoded facts to oracle facts. Loader right/bottom have no source
/// (`RawFacts` carries only the applied box's origin), so they read 0.
fn facts_for_oracle(image: &ImageInfo) -> oracle::Facts {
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
                    CfaColor::Cyan => 3,
                    CfaColor::Magenta => 4,
                    CfaColor::Yellow => 5,
                    CfaColor::White => 6,
                    CfaColor::FujiGreen => 7,
                    CfaColor::Unknown => 255,
                };
            }
            (9, table)
        }
        CfaPattern::None => (0, [0; 36]),
    };
    let mut flags = oracle::DT_IMAGE_RAW;
    if raw.hdr {
        flags |= oracle::DT_IMAGE_HDR;
    }
    if raw.four_bayer {
        flags |= oracle::DT_IMAGE_4BAYER;
    }
    if raw.s_raw {
        flags |= oracle::DT_IMAGE_S_RAW;
    }
    if raw.monochrome {
        flags |= oracle::DT_IMAGE_MONOCHROME;
    }
    if raw.monochrome_bayer {
        flags |= oracle::DT_IMAGE_MONOCHROME_BAYER;
    }
    oracle::Facts {
        width: i32::try_from(image.width).expect("width fits"),
        height: i32::try_from(image.height).expect("height fits"),
        p_width: raw.p_width,
        p_height: raw.p_height,
        crop: [raw.crop_x, raw.crop_y, 0, 0],
        black,
        white: raw.white,
        filters,
        xtrans,
        flags,
        buf_channels: 1,
        // Value is dead here (no highlights fragment reads the buffer
        // descriptor); the chain test sets it honestly for rawprepare.
        buf_datatype: oracle::BufferType::Float,
        id: 1,
    }
}

/// Runs our module over one tile: commit, roi, process.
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
    let pixels = usize::try_from(
        u64::from(u32::try_from(rout.width).expect("rout width"))
            * u64::from(u32::try_from(rout.height).expect("rout height")),
    )
    .expect("rout area");
    let mut output = vec![0.0; pixels];
    let stride = usize::try_from(rin.width).expect("rin stride");
    let input_plane = Plane::from_slice_channels(
        input,
        u32::try_from(rin.width).expect("rin width"),
        u32::try_from(rin.height).expect("rin height"),
        stride,
        1,
    )
    .expect("input plane");
    let out_stride = usize::try_from(rout.width).expect("rout stride");
    let mut output_plane = PlaneMut::from_slice_channels(
        &mut output,
        u32::try_from(rout.width).expect("rout width"),
        u32::try_from(rout.height).expect("rout height"),
        out_stride,
        1,
    )
    .expect("output plane");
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

/// Runs the oracle over one tile; returns pixels and state (highlights is
/// roi-identity on these modes, so the caller passes `rin` as its own `rout`).
fn run_oracle(
    facts: &oracle::Facts,
    params: &oracle::HlParams,
    input: &[f32],
    rin: oracle::Roi,
    kind: oracle::PipeType,
) -> (Vec<f32>, oracle::StateOut) {
    oracle::run_highlights(facts, params, kind, input, rin, rin).expect("oracle run")
}

/// Asserts the gate triple and prints the numbers for the report, including
/// the bitwise share (LCH and opposed call through `sqrt`/`cbrt`, where Rust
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

/// Clip additionally asserts bitwise equality (pure comparisons and copies).
fn assert_gate_bitwise(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_gate(label, ours, theirs);
    let diff = compare_planes(ours, theirs);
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

fn rggb() -> CfaPattern {
    CfaPattern::Bayer([
        CfaColor::Red,
        CfaColor::Green,
        CfaColor::Green,
        CfaColor::Blue,
    ])
}

fn xtrans_cells() -> [CfaColor; 36] {
    // Deterministic 6x6 in R/G/B with full 3x3 coverage: every toroidal 3x3
    // window holds all three colors (verified by brute force), so the LCH
    // means never divide 0/0. Validity as a true X-Trans table is
    // irrelevant: both sides read the same table, and upstream indexes
    // 3-lane arrays by it, so non-RGB entries would be out of bounds
    // upstream too.
    use CfaColor::{Blue as B, Green as G, Red as R};
    [
        B, R, B, G, G, G, //
        G, G, R, G, B, R, //
        G, R, G, B, G, G, //
        G, B, G, B, B, G, //
        R, G, G, R, G, G, //
        G, G, G, R, R, B, //
    ]
}

/// Synthetic capture facts: `edge`-sized frame, zero loader crop, unit
/// sensor ceiling.
fn synth_image(cfa: CfaPattern, edge: u32) -> ImageInfo {
    let edge_i = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, ColorSpace::Raw).with_raw(RawFacts {
        black: [0, 0, 0, 0],
        white: 65535,
        wb: [2.5273, 1.0, 1.7344, 0.0],
        xyz_to_cam_d65: None,
        cam_to_xyz_d65: None,
        cfa,
        crop_x: 0,
        crop_y: 0,
        p_width: edge_i,
        p_height: edge_i,
        uncropped_width: edge_i,
        uncropped_height: edge_i,
        linear_response_limit: 1.0,
        iso: 0.0,
        hdr: false,
        four_bayer: false,
        s_raw: false,
        monochrome: false,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    })
}

/// Tile-sized facts over a real capture: same levels and CFA, frame box
/// shrunk to the tile (each tile compares as its own image).
fn tile_image(full: &ImageInfo, edge: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(edge).expect("edge fits");
    raw.p_height = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, ColorSpace::Raw).with_raw(raw)
}

/// Shifts a Bayer pattern by a tile origin (same phase map the
/// transcription applies at process time).
fn shift_bayer_cells(cells: [CfaColor; 4], ox: usize, oy: usize) -> [CfaColor; 4] {
    let [a, b, c, d] = cells;
    match (ox & 1, oy & 1) {
        (0, 0) => cells,
        (1, 0) => [b, a, d, c],
        (0, 1) => [c, d, a, b],
        _ => [d, c, b, a],
    }
}

/// Rotates an X-Trans table by a tile origin (same phase map the
/// transcription applies at process time).
fn shift_xtrans_cells(cells: [CfaColor; 36], ox: usize, oy: usize) -> [CfaColor; 36] {
    std::array::from_fn(|k| {
        let (j, i) = (k / 6, k % 6);
        cells[((j + oy) % 6) * 6 + (i + ox) % 6]
    })
}

/// Paints an overexposed block into a flat tile: `lanes` selects which
/// sensel colors (0=R, 1=G, 2=B) inside the block exceed the clip line.
fn paint_block(
    tile: &mut [f32],
    edge: usize,
    at: (usize, usize),
    size: usize,
    level: f32,
    lanes: &[usize],
    color_of: &dyn Fn(usize, usize) -> usize,
) {
    for r in at.0..(at.0 + size).min(edge) {
        for c in at.1..(at.1 + size).min(edge) {
            if lanes.contains(&color_of(r, c)) {
                tile[r * edge + c] = level;
            }
        }
    }
}

fn bayer_lane_of(cells: [CfaColor; 4], ox: usize, oy: usize) -> impl Fn(usize, usize) -> usize {
    move |r: usize, c: usize| {
        let cell = cells[((r + oy) % 2) * 2 + (c + ox) % 2];
        match cell {
            CfaColor::Red => 0,
            CfaColor::Blue => 2,
            _ => 1,
        }
    }
}

#[test]
fn highlights_is_discovered_and_implemented() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    assert_eq!(module.id(), "highlights");
    assert!(
        lightamer_iop_display::MODULES
            .iter()
            .any(|desc| desc.id == "highlights"),
        "described"
    );
    assert!(
        lightamer_iop_display::IMPLEMENTED
            .iter()
            .any(|entry| entry.0 == "highlights"),
        "registered"
    );
}

/// Clip over synthetic Bayer/X-Trans tiles: single-channel, two-channel,
/// and full overexposure plus unclipped passthrough, at several origins.
/// Pure comparisons and copies, so every gate asserts bitwise equality.
#[test]
fn clip_synth_patterns_match_oracle_bitwise() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let case = CaseParams::new(0, 1.0);
    let ours_params = case.json();
    let oracle_params = case.oracle();
    // (cells, xtrans?, origins)
    let bayer = rggb();
    let xtrans = CfaPattern::XTrans(xtrans_cells());
    let layouts: Vec<(CfaPattern, Vec<(i32, i32)>)> = vec![
        (bayer, vec![(0, 0), (1, 0), (0, 1), (1, 1)]),
        (xtrans, vec![(0, 0), (1, 3)]),
    ];
    for (cfa, origins) in &layouts {
        let name = match cfa {
            CfaPattern::Bayer(_) => "bayer",
            _ => "xtrans",
        };
        for (ox, oy) in origins {
            let edge = 32u32;
            let image = synth_image(*cfa, edge);
            let facts = facts_for_oracle(&image);
            let eux = usize::try_from(*ox).expect("ox");
            let euy = usize::try_from(*oy).expect("oy");
            let color_of: Box<dyn Fn(usize, usize) -> usize> = match cfa {
                CfaPattern::Bayer(cells) => {
                    let lane = bayer_lane_of(*cells, eux, euy);
                    Box::new(lane)
                }
                CfaPattern::XTrans(cells) => {
                    let table = *cells;
                    Box::new(move |r, c| {
                        let cell = table[((r + euy) % 6) * 6 + (c + eux) % 6];
                        match cell {
                            CfaColor::Red => 0,
                            CfaColor::Blue => 2,
                            _ => 1,
                        }
                    })
                }
                CfaPattern::None => unreachable!("synth layouts are mosaic"),
            };
            let patterns: Vec<(&str, Vec<usize>, f32)> = vec![
                ("single-r", vec![0], 5.0),
                ("two-rb", vec![0, 2], 5.0),
                ("full", vec![0, 1, 2], 5.0),
                ("unclipped", vec![], 0.5),
            ];
            for (pattern, lanes, level) in &patterns {
                let mut tile = vec![0.5f32; 32 * 32];
                if pattern != &"unclipped" {
                    paint_block(&mut tile, 32, (8, 8), 8, *level, lanes, &color_of);
                }
                let rin = Roi::new(*ox, *oy, 32, 32, 1.0);
                let (ours, our_state, _) =
                    run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
                let (theirs, their_state) = run_oracle(
                    &facts,
                    &oracle_params,
                    &tile,
                    to_oracle_roi(rin),
                    oracle::PipeType::Full,
                );
                let label = format!("clip {name} ({ox},{oy}) {pattern}");
                assert_gate_bitwise(&label, &ours, &theirs);
                if *pattern == "unclipped" {
                    assert_eq!(ours, tile, "{label}: pixels pass through bitwise");
                }
                assert_eq!(
                    our_state.processed_maximum, their_state.processed_maximum,
                    "{label}: maxima"
                );
            }
        }
    }
}

/// LCH over synthetic Bayer/X-Trans tiles: same overexposure matrix. The
/// `sqrt` leg need not agree on the last bit, so gates stay non-bitwise
/// and the report carries `max_abs` plus the bitwise share.
#[test]
fn lch_synth_patterns_match_oracle() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let case = CaseParams::new(1, 1.0);
    let ours_params = case.json();
    let oracle_params = case.oracle();
    let bayer = rggb();
    let xtrans = CfaPattern::XTrans(xtrans_cells());
    let layouts: Vec<(CfaPattern, Vec<(i32, i32)>)> = vec![
        (bayer, vec![(0, 0), (1, 1)]),
        (xtrans, vec![(0, 0), (1, 3)]),
    ];
    for (cfa, origins) in &layouts {
        let name = match cfa {
            CfaPattern::Bayer(_) => "bayer",
            _ => "xtrans",
        };
        for (ox, oy) in origins {
            let image = synth_image(*cfa, 32);
            let facts = facts_for_oracle(&image);
            let eux = usize::try_from(*ox).expect("ox");
            let euy = usize::try_from(*oy).expect("oy");
            let color_of: Box<dyn Fn(usize, usize) -> usize> = match cfa {
                CfaPattern::Bayer(cells) => {
                    let lane = bayer_lane_of(*cells, eux, euy);
                    Box::new(lane)
                }
                CfaPattern::XTrans(cells) => {
                    let table = *cells;
                    Box::new(move |r, c| {
                        let cell = table[((r + euy) % 6) * 6 + (c + eux) % 6];
                        match cell {
                            CfaColor::Red => 0,
                            CfaColor::Blue => 2,
                            _ => 1,
                        }
                    })
                }
                CfaPattern::None => unreachable!("synth layouts are mosaic"),
            };
            let patterns: Vec<(&str, Vec<usize>, f32)> = vec![
                ("single-r", vec![0], 5.0),
                ("two-rb", vec![0, 2], 5.0),
                ("full", vec![0, 1, 2], 5.0),
                ("unclipped", vec![], 0.5),
            ];
            for (pattern, lanes, level) in &patterns {
                let mut tile = vec![0.5f32; 32 * 32];
                if pattern != &"unclipped" {
                    paint_block(&mut tile, 32, (8, 8), 8, *level, lanes, &color_of);
                }
                let rin = Roi::new(*ox, *oy, 32, 32, 1.0);
                let (ours, our_state, _) =
                    run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
                let (theirs, their_state) = run_oracle(
                    &facts,
                    &oracle_params,
                    &tile,
                    to_oracle_roi(rin),
                    oracle::PipeType::Full,
                );
                let label = format!("lch {name} ({ox},{oy}) {pattern}");
                assert_gate(&label, &ours, &theirs);
                if *pattern == "unclipped" {
                    assert_eq!(ours, tile, "{label}: pixels pass through bitwise");
                }
                assert_eq!(
                    our_state.processed_maximum, their_state.processed_maximum,
                    "{label}: maxima"
                );
            }
        }
    }
}

/// Opposed over synthetic Bayer/X-Trans tiles, both `solid_color` settings
/// (ignored by this leg on both sides). Runs sit at the origin (the
/// whole-frame gate requires it); CFA phases arrive as pre-shifted patterns
/// instead, which both sides read identically.
#[test]
fn opposed_synth_patterns_match_oracle() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let bayer = rggb();
    let xtrans = CfaPattern::XTrans(xtrans_cells());
    // (pattern, phase label, shifted pattern)
    let mut layouts: Vec<(&str, String, CfaPattern)> = Vec::new();
    for (ox, oy) in [(0usize, 0usize), (1, 0), (0, 1), (1, 1)] {
        let CfaPattern::Bayer(cells) = bayer else {
            unreachable!("bayer layout");
        };
        layouts.push((
            "bayer",
            format!("({ox},{oy})"),
            CfaPattern::Bayer(shift_bayer_cells(cells, ox, oy)),
        ));
    }
    for (ox, oy) in [(0usize, 0usize), (1, 3)] {
        let CfaPattern::XTrans(cells) = xtrans else {
            unreachable!("xtrans layout");
        };
        layouts.push((
            "xtrans",
            format!("({ox},{oy})"),
            CfaPattern::XTrans(shift_xtrans_cells(cells, ox, oy)),
        ));
    }
    for solid in [0.0f32, 0.7] {
        let mut case = CaseParams::new(5, 1.0);
        case.solid_color = solid;
        let ours_params = case.json();
        let oracle_params = case.oracle();
        for (name, phase, cfa) in &layouts {
            let image = synth_image(*cfa, 32);
            let facts = facts_for_oracle(&image);
            let color_of: Box<dyn Fn(usize, usize) -> usize> = match cfa {
                CfaPattern::Bayer(cells) => {
                    let lane = bayer_lane_of(*cells, 0, 0);
                    Box::new(lane)
                }
                CfaPattern::XTrans(cells) => {
                    let table = *cells;
                    Box::new(move |r, c| {
                        let cell = table[(r % 6) * 6 + c % 6];
                        match cell {
                            CfaColor::Red => 0,
                            CfaColor::Blue => 2,
                            _ => 1,
                        }
                    })
                }
                CfaPattern::None => unreachable!("synth layouts are mosaic"),
            };
            let patterns: Vec<(&str, Vec<usize>, f32)> = vec![
                ("single-r", vec![0], 5.0),
                ("two-rb", vec![0, 2], 5.0),
                ("full", vec![0, 1, 2], 5.0),
                ("unclipped", vec![], 0.5),
            ];
            for (pattern, lanes, level) in &patterns {
                let mut tile = vec![0.5f32; 32 * 32];
                if pattern != &"unclipped" {
                    paint_block(&mut tile, 32, (8, 8), 8, *level, lanes, &color_of);
                }
                let rin = Roi::new(0, 0, 32, 32, 1.0);
                let (ours, our_state, _) =
                    run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
                let (theirs, their_state) = run_oracle(
                    &facts,
                    &oracle_params,
                    &tile,
                    to_oracle_roi(rin),
                    oracle::PipeType::Full,
                );
                let label = format!("opposed {name} {phase} {pattern} solid={solid}");
                assert_gate(&label, &ours, &theirs);
                if *pattern == "unclipped" {
                    assert_eq!(ours, tile, "{label}: pixels pass through bitwise");
                }
                // Opposed keeps the signal scene-referred: maxima stay 1.
                assert_eq!(our_state.processed_maximum, [1.0; 4], "{label}: ours stay");
                assert_eq!(
                    our_state.processed_maximum, their_state.processed_maximum,
                    "{label}: maxima"
                );
            }
        }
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

/// Clip and LCH over four true ARW tiles at default params. Raw sensor
/// words ride both sides unnormalized (single-module runs skip rawprepare);
/// the comparison proves the legs, the sweep over thresholds lives in the
/// chain test.
#[test]
fn true_tiles_clip_and_lch_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    for (mode, name) in [(0, "clip"), (1, "lch")] {
        let case = CaseParams::new(mode, 1.0);
        let ours_params = case.json();
        let oracle_params = case.oracle();
        for (label, x, y) in tile_regions(&sample) {
            let extent = FrameExtent::new(
                i32::try_from(x).expect("tile x"),
                i32::try_from(y).expect("tile y"),
                TILE,
                TILE,
            );
            let (frame, _) = sample.region(extent).expect("region converts");
            let tile = frame.as_slice().to_vec();
            let w = i32::try_from(TILE).expect("tile fits");
            let rin = Roi::new(extent.x, extent.y, w, w, 1.0);
            let (ours, our_state, our_rout) =
                run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
            let (theirs, their_state) = run_oracle(
                &facts,
                &oracle_params,
                &tile,
                to_oracle_roi(rin),
                oracle::PipeType::Full,
            );
            let tag = format!("single true {name} {label}");
            assert_eq!((our_rout.width, our_rout.height), (w, w), "{tag}: roi");
            if mode == 0 {
                assert_gate_bitwise(&tag, &ours, &theirs);
            } else {
                assert_gate(&tag, &ours, &theirs);
            }
            assert_eq!(
                our_state.processed_maximum, their_state.processed_maximum,
                "{tag}: maxima"
            );
            // Single-module runs publish no white balance on either side.
            assert!(!their_state.temp_enabled, "{tag}: oracle unpublished");
            assert!(!our_state.temperature.enabled, "{tag}: ours unpublished");
        }
    }
}

/// Opposed over four true ARW tiles at default params, each tile as its own
/// image at the origin (the whole-frame gate needs the fact box to match
/// the tile box, at zero). Maxima stay untouched on both sides.
#[test]
fn true_tiles_opposed_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let case = CaseParams::new(5, 1.0);
    let ours_params = case.json();
    let oracle_params = case.oracle();
    for (label, x, y) in tile_regions(&sample) {
        let extent = FrameExtent::new(
            i32::try_from(x).expect("tile x"),
            i32::try_from(y).expect("tile y"),
            TILE,
            TILE,
        );
        let (frame, _) = sample.region(extent).expect("region converts");
        let tile = frame.as_slice().to_vec();
        let w = i32::try_from(TILE).expect("tile fits");
        let rin = Roi::new(0, 0, w, w, 1.0);
        let (ours, our_state, our_rout) =
            run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
        let (theirs, their_state) = run_oracle(
            &facts,
            &oracle_params,
            &tile,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        let tag = format!("single true opposed {label}");
        assert_eq!((our_rout.width, our_rout.height), (w, w), "{tag}: roi");
        assert_gate(&tag, &ours, &theirs);
        assert_eq!(our_state.processed_maximum, [1.0; 4], "{tag}: ours stay");
        assert_eq!(
            our_state.processed_maximum, their_state.processed_maximum,
            "{tag}: maxima"
        );
    }
}
/// Laplacian over synthetic Bayer tiles: overexposure plus unclipped
/// passthrough at two origins, sweeping wavelet diameters (1 to 4 computed
/// scales), iterations, noise levels, and thresholds. The noise leg runs
/// deterministically on both sides (per-pixel fixed seeds), and the
/// `pow`/`exp`/`log` legs need not agree on the last bit, so gates stay
/// non-bitwise and the report carries `max_abs` plus the bitwise share.
/// X-Trans refuses typed (see the commit unit test), so only Bayer runs.
#[test]
fn laplacian_synth_sweep_matches_oracle() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let bayer = rggb();
    for (ox, oy) in [(0i32, 0i32), (1, 1)] {
        let edge = 32u32;
        let image = synth_image(bayer, edge);
        let facts = facts_for_oracle(&image);
        let eux = usize::try_from(ox).expect("ox");
        let euy = usize::try_from(oy).expect("oy");
        let CfaPattern::Bayer(cells) = bayer else {
            unreachable!("bayer layout");
        };
        let lane = bayer_lane_of(cells, eux, euy);
        let color_of: Box<dyn Fn(usize, usize) -> usize> = Box::new(lane);
        let patterns: Vec<(&str, Vec<usize>, f32)> =
            vec![("full", vec![0, 1, 2], 5.0), ("unclipped", vec![], 0.5)];
        for (pattern, lanes, level) in &patterns {
            let mut tile = vec![0.5f32; 32 * 32];
            if pattern != &"unclipped" {
                paint_block(&mut tile, 32, (8, 8), 8, *level, lanes, &color_of);
            }
            let rin = Roi::new(ox, oy, 32, 32, 1.0);
            for scales in [0, 4, 5, 6] {
                for iterations in [1, 5, 30] {
                    for noise_level in [0.0f32, 0.1] {
                        for clip in [0.5f32, 1.0] {
                            for solid in [0.0f32, 0.5] {
                                // The solid-color (heat first-order) leg only
                                // varies on one origin/pattern; elsewhere it
                                // rides the default.
                                if solid > 0.0 && (ox, oy, *pattern) != (0, 0, "full") {
                                    continue;
                                }
                                let mut case = CaseParams::new(3, clip);
                                case.scales = scales;
                                case.iterations = iterations;
                                case.noise_level = noise_level;
                                case.solid_color = solid;
                                let ours_params = case.json();
                                let oracle_params = case.oracle();
                                let (ours, our_state, _) = run_ours(
                                    &module,
                                    &ours_params,
                                    &image,
                                    &tile,
                                    rin,
                                    PipeKind::Full,
                                );
                                let (theirs, their_state) = run_oracle(
                                    &facts,
                                    &oracle_params,
                                    &tile,
                                    to_oracle_roi(rin),
                                    oracle::PipeType::Full,
                                );
                                let label = format!(
                                    "laplacian ({ox},{oy}) {pattern} s{scales} i{iterations} n{noise_level} c{clip} f{solid}"
                                );
                                assert_gate(&label, &ours, &theirs);
                                // At clip 1.0 the flat background sits below
                                // the line and passes through bitwise; at
                                // clip 0.5 it clips (0.5 > 0.4975), so only
                                // the gate above applies there.
                                if *pattern == "unclipped" && clip.to_bits() == 1.0f32.to_bits() {
                                    assert_eq!(ours, tile, "{label}: pixels pass through bitwise");
                                }
                                assert_eq!(
                                    our_state.processed_maximum, [1.0; 4],
                                    "{label}: ours stay"
                                );
                                assert_eq!(
                                    our_state.processed_maximum, their_state.processed_maximum,
                                    "{label}: maxima"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Laplacian over four true ARW tiles: two carry an artificial overexposed
/// block (twice the white point). Raw sensor words ride both sides
/// unnormalized (single-module runs skip rawprepare), so every sensel sits
/// past the threshold and the full reconstruction runs everywhere — a
/// stress sweep over iterations, noise, thresholds, and two diameters.
#[test]
fn true_tiles_laplacian_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let white =
        f32::from(u16::try_from(full.raw.expect("mosaic facts").white).expect("white fits u16"));
    // (iterations, noise, clip, scales).
    let mut sets: Vec<(i32, f32, f32, i32)> = Vec::new();
    for iterations in [1, 5, 30] {
        for noise in [0.0f32, 0.1] {
            for clip in [0.5f32, 1.0] {
                sets.push((iterations, noise, clip, 6));
            }
        }
    }
    sets.push((5, 0.1, 0.5, 4));
    sets.push((5, 0.1, 0.5, 5));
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
        let rin = Roi::new(extent.x, extent.y, w, w, 1.0);
        for (iterations, noise, clip, scales) in &sets {
            let mut case = CaseParams::new(3, *clip);
            case.iterations = *iterations;
            case.noise_level = *noise;
            case.scales = *scales;
            let ours_params = case.json();
            let oracle_params = case.oracle();
            let (ours, our_state, our_rout) =
                run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
            let (theirs, their_state) = run_oracle(
                &facts,
                &oracle_params,
                &tile,
                to_oracle_roi(rin),
                oracle::PipeType::Full,
            );
            let tag =
                format!("single true laplacian {label} i{iterations} n{noise} c{clip} s{scales}");
            assert_eq!((our_rout.width, our_rout.height), (w, w), "{tag}: roi");
            assert_gate(&tag, &ours, &theirs);
            assert_eq!(our_state.processed_maximum, [1.0; 4], "{tag}: ours stay");
            assert_eq!(
                our_state.processed_maximum, their_state.processed_maximum,
                "{tag}: maxima"
            );
            assert!(!their_state.temp_enabled, "{tag}: oracle unpublished");
            assert!(!our_state.temperature.enabled, "{tag}: ours unpublished");
        }
    }
}

/// Inpaint over synthetic Bayer/X-Trans tiles: single-channel, two-channel,
/// and full overexposure plus unclipped passthrough, at four Bayer phases,
/// two X-Trans origins, and two thresholds. Only `+`/`-`/`*`/`/` run here
/// (IEEE-exact on both sides), so every gate asserts bitwise equality. The
/// flat base sits below the effective line at each threshold (0.5 under
/// 0.987, 0.2 under 0.4935), so the ratio legs see unclipped sensels.
#[test]
fn inpaint_synth_patterns_match_oracle_bitwise() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let bayer = rggb();
    let xtrans = CfaPattern::XTrans(xtrans_cells());
    let layouts: Vec<(CfaPattern, Vec<(i32, i32)>)> = vec![
        (bayer, vec![(0, 0), (1, 0), (0, 1), (1, 1)]),
        (xtrans, vec![(0, 0), (1, 3)]),
    ];
    for (clip, base) in [(0.5f32, 0.2f32), (1.0, 0.5)] {
        let case = CaseParams::new(2, clip);
        let ours_params = case.json();
        let oracle_params = case.oracle();
        for (cfa, origins) in &layouts {
            let name = match cfa {
                CfaPattern::Bayer(_) => "bayer",
                _ => "xtrans",
            };
            for (ox, oy) in origins {
                let edge = 32u32;
                let image = synth_image(*cfa, edge);
                let facts = facts_for_oracle(&image);
                let eux = usize::try_from(*ox).expect("ox");
                let euy = usize::try_from(*oy).expect("oy");
                let color_of: Box<dyn Fn(usize, usize) -> usize> = match cfa {
                    CfaPattern::Bayer(cells) => {
                        let lane = bayer_lane_of(*cells, eux, euy);
                        Box::new(lane)
                    }
                    CfaPattern::XTrans(cells) => {
                        let table = *cells;
                        Box::new(move |r, c| {
                            let cell = table[((r + euy) % 6) * 6 + (c + eux) % 6];
                            match cell {
                                CfaColor::Red => 0,
                                CfaColor::Blue => 2,
                                _ => 1,
                            }
                        })
                    }
                    CfaPattern::None => unreachable!("synth layouts are mosaic"),
                };
                let patterns: Vec<(&str, Vec<usize>)> = vec![
                    ("single-r", vec![0]),
                    ("two-rb", vec![0, 2]),
                    ("full", vec![0, 1, 2]),
                    ("unclipped", vec![]),
                ];
                for (pattern, lanes) in &patterns {
                    let mut tile = vec![base; 32 * 32];
                    if pattern != &"unclipped" {
                        paint_block(&mut tile, 32, (8, 8), 8, 5.0, lanes, &color_of);
                    }
                    let rin = Roi::new(*ox, *oy, 32, 32, 1.0);
                    let (ours, our_state, _) =
                        run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
                    let (theirs, their_state) = run_oracle(
                        &facts,
                        &oracle_params,
                        &tile,
                        to_oracle_roi(rin),
                        oracle::PipeType::Full,
                    );
                    let label = format!("inpaint {name} ({ox},{oy}) {pattern} c{clip}");
                    assert_gate_bitwise(&label, &ours, &theirs);
                    if *pattern == "unclipped" {
                        assert_eq!(ours, tile, "{label}: pixels pass through bitwise");
                    }
                    assert_eq!(
                        our_state.processed_maximum, their_state.processed_maximum,
                        "{label}: maxima"
                    );
                }
            }
        }
    }
}

/// Inpaint over four true ARW tiles at two thresholds, two carrying an
/// artificial overexposed block (twice the white point). Raw sensor words
/// ride both sides unnormalized (single-module runs skip rawprepare), so
/// every sensel sits past the threshold and the full rebuild runs
/// everywhere. Maxima update on both sides but unit maxima stay unit.
#[test]
fn true_tiles_inpaint_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let white =
        f32::from(u16::try_from(full.raw.expect("mosaic facts").white).expect("white fits u16"));
    for clip in [0.5f32, 1.0] {
        let case = CaseParams::new(2, clip);
        let ours_params = case.json();
        let oracle_params = case.oracle();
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
            let rin = Roi::new(extent.x, extent.y, w, w, 1.0);
            let (ours, our_state, our_rout) =
                run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
            let (theirs, their_state) = run_oracle(
                &facts,
                &oracle_params,
                &tile,
                to_oracle_roi(rin),
                oracle::PipeType::Full,
            );
            let tag = format!("single true inpaint {label} c{clip}");
            assert_eq!((our_rout.width, our_rout.height), (w, w), "{tag}: roi");
            assert_gate_bitwise(&tag, &ours, &theirs);
            assert_eq!(our_state.processed_maximum, [1.0; 4], "{tag}: ours stay");
            assert_eq!(
                our_state.processed_maximum, their_state.processed_maximum,
                "{tag}: maxima"
            );
            assert!(!their_state.temp_enabled, "{tag}: oracle unpublished");
            assert!(!our_state.temperature.enabled, "{tag}: ours unpublished");
        }
    }
}

/// Preshifted CFA layouts for the whole-frame sweeps (the gate needs the
/// tile at the origin, so phases arrive via shifted patterns, like the
/// opposed sweep).
fn segments_layouts() -> Vec<(&'static str, String, CfaPattern)> {
    let bayer = rggb();
    let xtrans = CfaPattern::XTrans(xtrans_cells());
    let mut layouts: Vec<(&str, String, CfaPattern)> = Vec::new();
    for (ox, oy) in [(0usize, 0usize), (1, 0), (0, 1), (1, 1)] {
        let CfaPattern::Bayer(cells) = bayer else {
            unreachable!("bayer layout");
        };
        layouts.push((
            "bayer",
            format!("({ox},{oy})"),
            CfaPattern::Bayer(shift_bayer_cells(cells, ox, oy)),
        ));
    }
    for (ox, oy) in [(0usize, 0usize), (1, 3)] {
        let CfaPattern::XTrans(cells) = xtrans else {
            unreachable!("xtrans layout");
        };
        layouts.push((
            "xtrans",
            format!("({ox},{oy})"),
            CfaPattern::XTrans(shift_xtrans_cells(cells, ox, oy)),
        ));
    }
    layouts
}

/// Lane lookup over a preshifted layout (tile coordinates, origin zero).
fn segments_color_of(cfa: &CfaPattern) -> Box<dyn Fn(usize, usize) -> usize> {
    match cfa {
        CfaPattern::Bayer(cells) => {
            let lane = bayer_lane_of(*cells, 0, 0);
            Box::new(lane)
        }
        CfaPattern::XTrans(cells) => {
            let table = *cells;
            Box::new(move |r, c| {
                let cell = table[(r % 6) * 6 + c % 6];
                match cell {
                    CfaColor::Red => 0,
                    CfaColor::Blue => 2,
                    _ => 1,
                }
            })
        }
        CfaPattern::None => unreachable!("synth layouts are mosaic"),
    }
}

/// Paints one segments sweep pattern into a flat tile.
fn paint_segments_pattern(
    tile: &mut [f32],
    pattern: &str,
    color_of: &dyn Fn(usize, usize) -> usize,
) {
    match pattern {
        "single-r" => paint_block(tile, SEG_EDGE, (16, 16), 8, 5.0, &[0], color_of),
        "two-rb" => paint_block(tile, SEG_EDGE, (16, 16), 8, 5.0, &[0, 2], color_of),
        "full" => paint_block(tile, SEG_EDGE, (16, 16), 8, 5.0, &[0, 1, 2], color_of),
        "scattered" => {
            for at in [(10, 10), (30, 10), (10, 30), (30, 30)] {
                paint_block(tile, SEG_EDGE, at, 6, 5.0, &[0, 1, 2], color_of);
            }
        }
        "big" => paint_block(tile, SEG_EDGE, (14, 14), 20, 5.0, &[0, 1, 2], color_of),
        _ => {}
    }
}

/// Runs one segments gate both sides and asserts pixels plus chain state.
#[allow(clippy::too_many_arguments)]
fn assert_segments_gate(
    module: &SharedModule,
    ours_params: &Map<String, Value>,
    oracle_params: &oracle::HlParams,
    image: &ImageInfo,
    facts: &oracle::Facts,
    tile: &[f32],
    label: &str,
) {
    let edge_i = i32::try_from(SEG_EDGE).expect("edge fits");
    let rin = Roi::new(0, 0, edge_i, edge_i, 1.0);
    let (ours, our_state, _) = run_ours(module, ours_params, image, tile, rin, PipeKind::Full);
    let (theirs, their_state) = run_oracle(
        facts,
        oracle_params,
        tile,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_gate(label, &ours, &theirs);
    assert_eq!(our_state.processed_maximum, [1.0; 4], "{label}: ours stay");
    assert_eq!(
        our_state.processed_maximum, their_state.processed_maximum,
        "{label}: maxima"
    );
    assert!(!their_state.temp_enabled, "{label}: oracle unpublished");
    assert!(!our_state.temperature.enabled, "{label}: ours unpublished");
}

/// Segments over synthetic tiles: single/two/three-lane overexposure plus
/// scattered small and one big connected block, at two thresholds, all
/// seven rebuild modes, and two candidating/combine sets each. Tiles run
/// at the origin as their own image (the whole-frame gate), phases via
/// preshifted patterns like the opposed sweep. Recovery legs need a live
/// strength, so rebuild modes run at strength 0.5 plus noise 0.1; the off
/// mode stays at the defaults. Gates stay non-bitwise (`pow`/`exp`/`log`/
/// `cbrt`/`hypot` legs need not agree on the last bit); the report carries
/// `max_abs` plus the bitwise share.
#[test]
fn segments_synth_sweep_matches_oracle() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let layouts = segments_layouts();
    for clip in [0.5f32, 1.0] {
        for recovery in 0..=6 {
            for candidating in [0.4f32, 0.9] {
                for combine in [2.0f32, 7.0] {
                    let mut case = CaseParams::new(4, clip);
                    case.recovery = recovery;
                    case.candidating = candidating;
                    case.combine = combine;
                    if recovery != 0 {
                        case.strength = 0.5;
                        case.noise_level = 0.1;
                    }
                    let ours_params = case.json();
                    let oracle_params = case.oracle();
                    for (name, phase, cfa) in &layouts {
                        let edge = u32::try_from(SEG_EDGE).expect("edge fits");
                        let image = synth_image(*cfa, edge);
                        let facts = facts_for_oracle(&image);
                        let color_of = segments_color_of(cfa);
                        for pattern in ["single-r", "two-rb", "full", "scattered", "big", "flat"] {
                            let mut tile = vec![0.5f32; SEG_EDGE * SEG_EDGE];
                            paint_segments_pattern(&mut tile, pattern, &color_of);
                            let label = format!(
                                "segments {name} {phase} {pattern} c{clip} r{recovery} cand{candidating} comb{combine}"
                            );
                            assert_segments_gate(
                                &module,
                                &ours_params,
                                &oracle_params,
                                &image,
                                &facts,
                                &tile,
                                &label,
                            );
                        }
                    }
                }
            }
        }
    }
    // Strength/noise grid on one layout: mode set but strength zero skips
    // the rebuild, noise on/off exercises the Poisson tail.
    let bayer = rggb();
    let edge = u32::try_from(SEG_EDGE).expect("edge fits");
    let image = synth_image(bayer, edge);
    let facts = facts_for_oracle(&image);
    let CfaPattern::Bayer(cells) = bayer else {
        unreachable!("bayer layout");
    };
    let color_of = bayer_lane_of(cells, 0, 0);
    for recovery in [0, 1, 5] {
        for strength in [0.0f32, 0.5] {
            for noise_level in [0.0f32, 0.1] {
                let mut case = CaseParams::new(4, 1.0);
                case.recovery = recovery;
                case.strength = strength;
                case.noise_level = noise_level;
                let ours_params = case.json();
                let oracle_params = case.oracle();
                let mut tile = vec![0.5f32; SEG_EDGE * SEG_EDGE];
                paint_block(&mut tile, SEG_EDGE, (16, 16), 8, 5.0, &[0, 1, 2], &color_of);
                let label = format!("segments grid r{recovery} s{strength} n{noise_level}");
                assert_segments_gate(
                    &module,
                    &ours_params,
                    &oracle_params,
                    &image,
                    &facts,
                    &tile,
                    &label,
                );
            }
        }
    }
}

/// Segments over four true ARW tiles at two thresholds and three rebuild
/// modes, two tiles carrying an artificial overexposed block (twice the
/// white point). Each tile runs as its own image at the origin. Raw sensor
/// words ride both sides unnormalized (single-module runs skip rawprepare),
/// and unpublished white balance reads zero coefficients on both sides, so
/// every sensel sits past the clip line and the full rebuild runs
/// everywhere. Recovery gates run the oracle twice: the rebuild reads a
/// plane row upstream leaves to the allocator, so the double run guards
/// each gate's determinism (see the B3-2e report).
#[test]
fn true_tiles_segments_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    assert!(sample.stored_is_u16(), "ARW mosaic is u16 words");
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = tile_image(&full, TILE);
    let facts = facts_for_oracle(&image);
    let white =
        f32::from(u16::try_from(full.raw.expect("mosaic facts").white).expect("white fits u16"));
    for clip in [0.5f32, 1.0] {
        for recovery in [0, 2, 6] {
            let mut case = CaseParams::new(4, clip);
            case.recovery = recovery;
            if recovery != 0 {
                case.strength = 0.5;
                case.noise_level = 0.1;
            }
            let ours_params = case.json();
            let oracle_params = case.oracle();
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
                let (ours, our_state, our_rout) =
                    run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
                let (theirs, their_state) = run_oracle(
                    &facts,
                    &oracle_params,
                    &tile,
                    to_oracle_roi(rin),
                    oracle::PipeType::Full,
                );
                let tag = format!("single true segments {label} c{clip} r{recovery}");
                assert_eq!((our_rout.width, our_rout.height), (w, w), "{tag}: roi");
                assert_gate(&tag, &ours, &theirs);
                if recovery != 0 {
                    let (again, _) = run_oracle(
                        &facts,
                        &oracle_params,
                        &tile,
                        to_oracle_roi(rin),
                        oracle::PipeType::Full,
                    );
                    assert_eq!(theirs, again, "{tag}: oracle deterministic");
                }
                assert_eq!(our_state.processed_maximum, [1.0; 4], "{tag}: ours stay");
                assert_eq!(
                    our_state.processed_maximum, their_state.processed_maximum,
                    "{tag}: maxima"
                );
                assert!(!their_state.temp_enabled, "{tag}: oracle unpublished");
                assert!(!our_state.temperature.enabled, "{tag}: ours unpublished");
            }
        }
    }
}

#[test]
fn opposed_ragged_edge_matches_oracle() {
    // `5254c02ef4` + `8dc85d38b1`: the initial mask covers the full map
    // (bounds-checked 3x3) and `_raw_to_cmap` clamps, so clipping on the
    // ragged edge (32 = 3*10 + 2: rows/cols 30-31 sit past the last full
    // cell) marks and dilates instead of falling off the map.
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let CfaPattern::Bayer(cells) = rggb() else {
        unreachable!("bayer layout");
    };
    let cfa = CfaPattern::Bayer(cells);
    let color_of = bayer_lane_of(cells, 0, 0);
    let case = CaseParams::new(5, 1.0);
    let ours_params = case.json();
    let oracle_params = case.oracle();
    let image = synth_image(cfa, 32);
    let facts = facts_for_oracle(&image);
    // Block straddling the map edge plus single clipped sensels in three
    // corners (all three lanes over the line).
    let mut tile = vec![0.5f32; 32 * 32];
    paint_block(&mut tile, 32, (26, 26), 6, 5.0, &[0, 1, 2], &color_of);
    paint_block(&mut tile, 32, (0, 31), 1, 5.0, &[0, 1, 2], &color_of);
    paint_block(&mut tile, 32, (31, 0), 1, 5.0, &[0, 1, 2], &color_of);
    paint_block(&mut tile, 32, (31, 31), 1, 5.0, &[0, 1, 2], &color_of);
    let rin = Roi::new(0, 0, 32, 32, 1.0);
    let (ours, our_state, _) = run_ours(&module, &ours_params, &image, &tile, rin, PipeKind::Full);
    let (theirs, their_state) = run_oracle(
        &facts,
        &oracle_params,
        &tile,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_gate("opposed ragged edge", &ours, &theirs);
    assert_eq!(our_state.processed_maximum, [1.0; 4], "ours stay");
    assert_eq!(
        our_state.processed_maximum, their_state.processed_maximum,
        "maxima"
    );
}

#[test]
fn four_bayer_falls_back_to_clip_on_both_sides() {
    // `2e1ea7c6d7`: commit forces clip on 4Bayer captures. An opposed
    // request renders exactly like an explicit clip request here, and
    // both sides agree bitwise.
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let CfaPattern::Bayer(cells) = rggb() else {
        unreachable!("bayer layout");
    };
    let mut image = synth_image(CfaPattern::Bayer(cells), 32);
    image.raw.as_mut().expect("raw facts").four_bayer = true;
    let facts = facts_for_oracle(&image);
    assert_ne!(
        facts.flags & oracle::DT_IMAGE_4BAYER,
        0,
        "flag reaches the oracle"
    );
    let color_of = bayer_lane_of(cells, 0, 0);
    let mut tile = vec![0.5f32; 32 * 32];
    paint_block(&mut tile, 32, (8, 8), 8, 5.0, &[0, 1, 2], &color_of);
    let rin = Roi::new(0, 0, 32, 32, 1.0);
    let opposed = CaseParams::new(5, 1.0);
    let (ours, our_state, _) =
        run_ours(&module, &opposed.json(), &image, &tile, rin, PipeKind::Full);
    let (theirs, their_state) = run_oracle(
        &facts,
        &opposed.oracle(),
        &tile,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_gate("4bayer opposed-request", &ours, &theirs);
    let clip = CaseParams::new(0, 1.0);
    let (as_clip, _, _) = run_ours(&module, &clip.json(), &image, &tile, rin, PipeKind::Full);
    assert_eq!(ours, as_clip, "opposed request renders as clip");
    assert_eq!(
        our_state.processed_maximum, their_state.processed_maximum,
        "maxima"
    );
}
