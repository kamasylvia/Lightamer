// SPDX-License-Identifier: GPL-3.0-or-later
//! The two-module RAW-head chain (`rawprepare` -> `cacorrect`, upstream
//! order) against the verbatim upstream oracle: four true ARW tiles run
//! both sides and compare pixels plus chain state bitwise.
//!
//! Lives here (not in any module crate) because the module crates sit on
//! layer L1 and same-layer edges are forbidden: testkit sits at L5 and may
//! depend on all of them. One decode for the binary.
//!
//! Every tile compares as its own image (tile-sized facts, origin zero):
//! cacorrect refuses sub-frame calls, so the fact box always matches the
//! tile box. Rawprepare runs defaults on both sides; cacorrect runs
//! iterations {twice, five times} x avoidshift {off, on}.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const TILE: u32 = 512;

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2).
fn bayer_number(cell: CfaColor) -> u32 {
    match cell {
        CfaColor::Red => 0,
        CfaColor::Blue => 2,
        CfaColor::Green
        | CfaColor::Cyan
        | CfaColor::Magenta
        | CfaColor::Yellow
        | CfaColor::White
        | CfaColor::FujiGreen
        | CfaColor::Unknown => 1,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated).
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let low = bayer_number(cells[0])
        | bayer_number(cells[1]) << 2
        | bayer_number(cells[2]) << 4
        | bayer_number(cells[3]) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Maps decoded facts to oracle facts (Bayer only).
fn facts_for_oracle(image: &ImageInfo) -> oracle::Facts {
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
    oracle::Facts {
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
    }
}

/// Tile-sized facts over a real capture: same levels and CFA, frame box
/// shrunk to the tile with zero loader crop (each tile compares as its own
/// image).
fn tile_image(full: &ImageInfo, edge: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(edge).expect("edge fits");
    raw.p_height = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, full.input_space).with_raw(raw)
}

/// Cacorrect params both sides take.
fn ca_case(iter: &str, avoidshift: bool) -> (Map<String, Value>, oracle::CaParams) {
    let json = json!({
        "avoidshift": {"type": "bool", "value": avoidshift},
        "iterations": {"type": "enum", "value": iter},
    });
    let iterations = ["once", "twice", "three times", "four times", "five times"]
        .iter()
        .position(|name| *name == iter)
        .map(|i| i32::try_from(i).expect("five names fit") + 1)
        .expect("known iteration name");
    (
        json.as_object().cloned().expect("object literal"),
        oracle::CaParams {
            avoidshift,
            iterations,
        },
    )
}

/// Runs our two-module chain over one tile: two commits in order, then two
/// processes with the state evolving. Returns the output, the middle
/// (rawprepare-only) plane for the engagement check, the end state, and
/// the final roi.
#[allow(clippy::too_many_arguments)]
fn run_ours_chain(
    rawprepare: &SharedModule,
    cacorrect: &SharedModule,
    rp_params: &Map<String, Value>,
    ca_params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    rin: Roi,
    kind: PipeKind,
) -> (Vec<f32>, Vec<f32>, PipeState, Roi) {
    let mut commit_state = PipeState::from_image(image);
    let rp_data = rawprepare
        .commit(rp_params, image, &mut commit_state, kind)
        .expect("rawprepare commit");
    let mid = rawprepare.roi_out(&rp_data, rin);
    let ca_data = cacorrect
        .commit(ca_params, image, &mut commit_state, kind)
        .expect("cacorrect commit");
    let rout = cacorrect.roi_out(&ca_data, mid);
    let (mid_w, mid_h) = (
        u32::try_from(mid.width).expect("mid width"),
        u32::try_from(mid.height).expect("mid height"),
    );
    let mid_stride = usize::try_from(mid.width).expect("mid stride");
    let mut middle = vec![0.0; mid_stride * usize::try_from(mid_h).expect("mid rows")];
    let out_w = u32::try_from(rout.width).expect("out width");
    let out_h = u32::try_from(rout.height).expect("out height");
    let out_stride = usize::try_from(rout.width).expect("out stride");
    let mut output = vec![0.0; out_stride * usize::try_from(out_h).expect("out rows")];
    let mut state = PipeState::from_image(image);
    let in_w = u32::try_from(rin.width).expect("in width");
    let in_h = u32::try_from(rin.height).expect("in height");
    let in_stride = usize::try_from(rin.width).expect("in stride");
    let input_plane =
        Plane::from_slice_channels(input, in_w, in_h, in_stride, 1).expect("input plane");
    let mut middle_plane =
        PlaneMut::from_slice_channels(&mut middle, mid_w, mid_h, mid_stride, 1).expect("mid plane");
    rawprepare
        .process(
            &rp_data,
            &input_plane,
            &mut middle_plane,
            rin,
            mid,
            &mut state,
        )
        .expect("rawprepare");
    let middle_plane =
        Plane::from_slice_channels(&middle, mid_w, mid_h, mid_stride, 1).expect("mid plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, out_w, out_h, out_stride, 1).expect("out plane");
    cacorrect
        .process(
            &ca_data,
            &middle_plane,
            &mut output_plane,
            mid,
            rout,
            &mut state,
        )
        .expect("cacorrect");
    (output, middle, state, rout)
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

/// Four tile regions: top-left, center, brightest, darkest 512px blocks.
fn tile_regions(sample: &RawSample) -> [(&'static str, u32, u32); 4] {
    let (width, height) = sample.size();
    assert!(width > TILE && height > TILE, "sample holds 512px tiles");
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
fn two_module_chain_matches_oracle_on_four_true_tiles() {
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
    let cacorrect = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let rp_params = Map::new();
    let rp_oracle = oracle::rawprepare_defaults(&facts).expect("oracle defaults");
    let mut worst = 0.0f32;
    let mut groups = 0u32;
    let mut engaged = 0u32;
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
        for iter in ["twice", "five times"] {
            for avoidshift in [false, true] {
                let (ca_params, ca_oracle) = ca_case(iter, avoidshift);
                let (ours, middle, our_state, our_rout) = run_ours_chain(
                    &rawprepare,
                    &cacorrect,
                    &rp_params,
                    &ca_params,
                    &image,
                    &tile,
                    rin,
                    PipeKind::Full,
                );
                let (theirs, their_state, their_rout) = oracle::run_rawprepare_cacorrect(
                    &facts,
                    &rp_oracle,
                    &ca_oracle,
                    oracle::PipeType::Full,
                    oracle::TileInput::F32(&tile),
                    to_oracle_roi(rin),
                )
                .expect("oracle chain runs");
                let tag = format!("chain2 {label} {iter} avoid={avoidshift}");
                assert_eq!(
                    (our_rout.width, our_rout.height),
                    (their_rout.width, their_rout.height),
                    "{tag}: roi widths agree"
                );
                assert_eq!(ours.len(), theirs.len(), "{tag}: same pixel count");
                let diff = compare_planes(&ours, &theirs);
                if diff.max_abs > worst {
                    worst = diff.max_abs;
                }
                for (i, (a, b)) in ours.iter().zip(theirs.iter()).enumerate() {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "{tag}: pixel {i} differs ({a} vs {b})"
                    );
                }
                assert!(their_state.enabled, "{tag}: oracle stays enabled");
                assert_eq!(
                    our_state.processed_maximum, their_state.processed_maximum,
                    "{tag}: maxima"
                );
                if ours
                    .iter()
                    .zip(middle.iter())
                    .any(|(a, b)| a.to_bits() != b.to_bits())
                {
                    engaged += 1;
                }
                groups += 1;
            }
        }
    }
    eprintln!("chain2: {groups} groups, worst max_abs = {worst}, engaged = {engaged}");
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
    // Engagement pin (review M4): 12 of 16 true-tile cells correct (the
    // smooth dark-region cells skip). Drift policy as the oracle grid pins.
    assert_eq!(engaged, 12, "engagement drift");
}
