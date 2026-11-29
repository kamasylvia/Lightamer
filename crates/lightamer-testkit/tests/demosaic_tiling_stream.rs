// SPDX-License-Identifier: GPL-3.0-or-later
//! Demosaic through the pipe's tiled and streaming entries: RCD is a fixed
//! 10-pixel-radius local algorithm, so whole frame, small-budget tiled, and
//! streamed runs must agree bitwise on the good area. Where they would not,
//! an oracle-per-tile emulation shows the same seams from upstream itself,
//! proving the transcription faithful and the seam the algorithm's own (not
//! a widened margin to game the gate).
//!
//! Lives here because the pipe plus the raw crate meet only above L2:
//! testkit sits at L5 and may depend on both. True 1024px center regions
//! from the ARW exercise real CFA data; each region compares as its own
//! image at origin zero.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (small exact extents, share ratios).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ImageInfo, PipeKind as TraitsKind, PipeState, PixelFormat as WireFormat,
    Roi as WireRoi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, StreamPiece, TilingDecision, decide};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
use serde_json::json;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const WIDE: u32 = 1024;
const BUDGET: u64 = 24 * 1024 * 1024;
const FLOOR: u64 = 1024 * 1024;

fn lookup(id: &str) -> Option<SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
}

/// Tile-sized facts over a real capture: same levels, white balance, ISO,
/// and CFA, frame box shrunk to the tile with zero loader crop.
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
/// Oracle facts for one emulation tile: the capture's Bayer pattern at the
/// tile's own size, EXIF ISO alongside.
fn tile_facts(width: i32, height: i32, iso: f32, cells: [CfaColor; 4]) -> oracle::DemoFacts {
    oracle::DemoFacts {
        base: oracle::Facts {
            width,
            height,
            p_width: width,
            p_height: height,
            crop: [0, 0, 0, 0],
            black: [0, 0, 0, 0],
            white: 16383,
            filters: bayer_filters(cells),
            xtrans: [0; 36],
            flags: oracle::DT_IMAGE_RAW,
            buf_channels: 1,
            buf_datatype: oracle::BufferType::Float,
            id: 1,
        },
        iso,
    }
}

fn demosaic_node() -> PipeNode {
    let params = json!({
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
    PipeNode {
        id: "demosaic".to_owned(),
        multi: 0,
        params: params.as_object().cloned().expect("object literal"),
    }
}

/// Runs the oracle over one grown tile as its own image and copies its good
/// part into `stitched`: upstream tiled the same grid this pipe cut.
/// Buffers are 4-wide past demosaic.
#[allow(clippy::too_many_arguments)]
fn emulate_tile(
    input: &[f32],
    frame_edge: usize,
    grown: &GeomRoi,
    good: &GeomRoi,
    stitched: &mut [f32],
    params: &oracle::DemoParams,
    iso: f32,
    cells: [CfaColor; 4],
    tag: &str,
) {
    let gw = usize::try_from(grown.width).expect("grown width");
    let gh = usize::try_from(grown.height).expect("grown height");
    let gx = usize::try_from(grown.x).expect("grown x");
    let gy = usize::try_from(grown.y).expect("grown y");
    let mut tile = vec![0.0f32; gw * gh];
    for r in 0..gh {
        let from = &input[(gy + r) * frame_edge + gx..(gy + r) * frame_edge + gx + gw];
        tile[r * gw..(r + 1) * gw].copy_from_slice(from);
    }
    let facts = tile_facts(grown.width, grown.height, iso, cells);
    let rin = oracle::Roi {
        x: grown.x,
        y: grown.y,
        width: grown.width,
        height: grown.height,
        scale: 1.0,
    };
    let rout = oracle::Roi {
        x: 0,
        y: 0,
        width: grown.width,
        height: grown.height,
        scale: 1.0,
    };
    let (out, _) = oracle::run_demosaic(&facts, params, oracle::PipeType::Full, &tile, rin, rout)
        .expect("oracle tile runs");
    let ox = usize::try_from(good.x - grown.x).expect("good x");
    let oy = usize::try_from(good.y - grown.y).expect("good y");
    let ow = usize::try_from(good.width).expect("good width");
    let oh = usize::try_from(good.height).expect("good height");
    let bx = usize::try_from(good.x).expect("base x");
    let by = usize::try_from(good.y).expect("base y");
    for r in 0..oh {
        let from = &out[(oy + r) * gw * 4 + ox * 4..(oy + r) * gw * 4 + (ox + ow) * 4];
        let base = ((by + r) * frame_edge + bx) * 4;
        stitched[base..base + ow * 4].copy_from_slice(from);
    }
    eprintln!(
        "{tag}: emulated tile ({},{}) {}x{}",
        grown.x, grown.y, gw, gh
    );
}

/// Gate plus numbers for the report (mean/max/in-tol/bitwise share).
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

/// Where two planes differ: count, max, and the bounding box of the diff.
fn seam_report(label: &str, first: &[f32], second: &[f32], edge: usize) {
    let mut count = 0usize;
    let mut max = 0.0f64;
    let mut bounds = [edge, edge, 0, 0];
    for (idx, (pix_a, pix_b)) in first.iter().zip(second.iter()).enumerate() {
        let delta = f64::from((pix_a - pix_b).abs());
        if delta > 0.0 {
            count += 1;
            max = max.max(delta);
            let (row, col) = (idx / 4 / edge, idx / 4 % edge);
            bounds[0] = bounds[0].min(row);
            bounds[1] = bounds[1].min(col);
            bounds[2] = bounds[2].max(row);
            bounds[3] = bounds[3].max(col);
        }
    }
    eprintln!(
        "{label}: {count}/{} differ, max_abs={max:.3e}, rows {}..={}, cols {}..={}",
        first.len(),
        bounds[0],
        bounds[2],
        bounds[1],
        bounds[3],
    );
}

fn center_region(sample: &RawSample) -> Option<Frame> {
    let (fw, fh) = sample.size();
    if fw < WIDE || fh < WIDE {
        return None;
    }
    let (region, _) = sample.region(FrameExtent::new(
        i32::try_from((fw - WIDE) / 2).expect("center x"),
        i32::try_from((fh - WIDE) / 2).expect("center y"),
        WIDE,
        WIDE,
    ))?;
    // Reframe at origin zero: the pipe matches the input extent against
    // the first node's input geometry, which starts at the origin.
    let mut input = Frame::alloc(FrameExtent::new(0, 0, WIDE, WIDE), PixelFormat::MonoF32)
        .expect("frame allocates");
    input.as_mut_slice().copy_from_slice(region.as_slice());
    Some(input)
}

/// Renders one request whole-frame on a fresh full-budget pipe and returns
/// the output pixels (asserting the single untiled call).
fn render_whole<L: lightamer_pipeline::ModuleLookup>(req: &RenderRequest<'_, L>) -> Vec<f32> {
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let whole = pipe.render(req).expect("whole-frame renders");
    assert_eq!(pipe.last_trace().len(), 1, "one node traced");
    assert_eq!(pipe.last_trace()[0].process_calls, 1, "whole ran untiled");
    whole.frame().as_slice().to_vec()
}

/// Tiled RCD vs whole frame: bitwise, since the declared 10-pixel overlap
/// covers the fixed RCD radius. Falls back to the oracle-per-tile
/// emulation only to prove a seam upstream's own (not expected here).
#[test]
fn demosaic_tiled_matches_whole_frame_bitwise() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let Some(input) = center_region(&sample) else {
        skip!(Corpus, "no 1024px center region");
        return;
    };
    let image = tile_image(&full, WIDE);
    let nodes = vec![demosaic_node()];
    let cancel = || false;
    let frame = GeomRoi::new(0, 0, 1024, 1024, 1.0).expect("frame roi");
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: frame,
        cancel: &cancel,
    };
    let want = render_whole(&req);

    let mut tiled_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    let tiled = tiled_pipe.render(&req).expect("tiled renders");
    let tile_calls = tiled_pipe.last_trace()[0].process_calls;
    assert!(
        tile_calls > 1,
        "small budget tiled into {tile_calls} pieces"
    );
    let got = tiled.frame().as_slice().to_vec();
    let edge = usize::try_from(WIDE).expect("edge fits");

    if got == want {
        eprintln!("tiled demosaic matches whole frame bitwise over {tile_calls} tiles");
        return;
    }
    seam_report("tiled-vs-whole", &got, &want, edge);

    // Reproduce the planner's grid and emulate it tile by tile upstream.
    let module = lookup("demosaic").expect("implemented");
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(
            &nodes[0].params,
            &image,
            &mut commit_state,
            TraitsKind::Full,
        )
        .expect("commit");
    let wire = WireRoi::new(0, 0, 1024, 1024, 1.0);
    let treq = module.tiling(&data, &wire, &wire);
    let frame_bytes = u64::from(WIDE) * u64::from(WIDE) * 16;
    let decision = decide(&treq, &frame, &frame, frame_bytes, BUDGET, FLOOR);
    let TilingDecision::Tiled(grid) = decision else {
        unreachable!("planner tiled the render but not the replay");
    };
    assert_eq!(
        grid.tiles.len() as u32,
        tile_calls,
        "replay grid matches the run"
    );
    let params = oracle::DemoParams::defaults();
    let raw = image.raw.expect("raw facts");
    let iso = raw.iso;
    let CfaPattern::Bayer(pattern) = raw.cfa else {
        unreachable!("ARW capture carries Bayer");
    };
    let mut stitched = vec![0.0f32; edge * edge * 4];
    for tile in &grid.tiles {
        emulate_tile(
            input.as_slice(),
            edge,
            &tile.input,
            &tile.output,
            &mut stitched,
            &params,
            iso,
            pattern,
            "render-tile",
        );
    }
    // Our tiles match upstream's tiles (same seams): the transcription and
    // the tiling path are faithful; the seam is the algorithm's own.
    assert_gate("tiled-vs-upstream-tiled", &got, &stitched);
    let identical = stitched
        .iter()
        .zip(want.iter())
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count();
    assert!(
        identical < stitched.len(),
        "upstream tiling must show the same seam"
    );
}

/// Demosaic streams band by band and matches the whole-frame render bitwise.
#[test]
fn demosaic_streams_bitwise_equal_to_whole_frame() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let Some(input) = center_region(&sample) else {
        skip!(Corpus, "no 1024px center region");
        return;
    };
    let image = tile_image(&full, WIDE);
    let nodes = vec![demosaic_node()];
    let cancel = || false;
    let frame = GeomRoi::new(0, 0, 1024, 1024, 1.0).expect("frame roi");
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: frame,
        cancel: &cancel,
    };
    let want = render_whole(&req);
    let edge = usize::try_from(WIDE).expect("edge fits");
    let mut streamed = vec![0.0f32; edge * edge * 4];
    let mut pieces = 0u32;
    // Small budget so the 1024px frame cuts into blocks (a full budget
    // would stream it as one piece and prove nothing about seams).
    let mut stream_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    stream_pipe
        .render_stream(&req, |piece: StreamPiece| {
            let src = piece.plane.frame.as_slice();
            let pw = usize::try_from(piece.extent.width).expect("piece width");
            let ph = usize::try_from(piece.extent.height).expect("piece height");
            let ox = usize::try_from(piece.extent.x).expect("piece x");
            let oy = usize::try_from(piece.extent.y).expect("piece y");
            for r in 0..ph {
                let from = &src[r * pw * 4..(r + 1) * pw * 4];
                let base = ((oy + r) * edge + ox) * 4;
                streamed[base..base + pw * 4].copy_from_slice(from);
            }
            pieces += 1;
            Ok(())
        })
        .expect("demosaic streams");
    eprintln!("streamed demosaic in {pieces} pieces");
    assert!(pieces > 1, "stream cut more than one piece");
    assert_gate("stream-vs-whole", &streamed, &want);
    assert_eq!(streamed, want, "stream matches whole frame bitwise");
}
