// SPDX-License-Identifier: GPL-3.0-or-later
//! Laplacian through the pipe's tiled and streaming entries: the first
//! spatial RAW module, so the first live check of overlap margins. Whole
//! frame, small-budget tiled, and streamed runs compare; where the declared
//! overlap falls short, an oracle-per-tile emulation shows the same seams
//! from upstream itself, proving the transcription faithful and the seam
//! the algorithm's own (not a widened margin to game the gate).
//!
//! Lives here because the pipe plus the display crate meet only above L2:
//! testkit sits at L5 and may depend on both.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (small exact extents, share ratios).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind as TraitsKind, PipeState,
    PixelFormat as WireFormat, RawFacts, Roi as WireRoi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_pipeline::{
    Pipe, PipeNode, RenderRequest, STREAM_BYTES_PER_PIXEL, StreamPiece, TilingDecision,
    build_chain, decide, dimensions, forward, plan_stream,
};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, compare_planes};
use serde_json::json;

const WIDE: u32 = 1024;
const BUDGET: u64 = 24 * 1024 * 1024;
const FLOOR: u64 = 1024 * 1024;

fn lookup(id: &str) -> Option<SharedModule> {
    lightamer_iop_display::lookup_implemented(id)
}

fn synth_image(edge: u32) -> ImageInfo {
    ImageInfo::new(edge, edge, ColorSpace::Raw)
        .with_format(WireFormat::MonoF32)
        .with_raw(RawFacts {
            black: [0, 0, 0, 0],
            white: 65535,
            wb: [2.5273, 1.0, 1.7344, 0.0],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
            crop_x: 0,
            crop_y: 0,
            p_width: i32::try_from(edge).expect("edge fits"),
            p_height: i32::try_from(edge).expect("edge fits"),
            uncropped_width: i32::try_from(edge).expect("edge fits"),
            uncropped_height: i32::try_from(edge).expect("edge fits"),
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

fn synth_frame(edge: u32) -> Frame {
    let mut frame = Frame::alloc(FrameExtent::new(0, 0, edge, edge), PixelFormat::MonoF32)
        .expect("frame allocates");
    let pitch = usize::try_from(edge).expect("edge fits");
    let pixels = frame.as_mut_slice();
    for slot in pixels.iter_mut() {
        *slot = 0.5;
    }
    let quarter = pitch / 4;
    for r in quarter..quarter * 2 {
        for c in quarter..quarter * 2 {
            pixels[r * pitch + c] = 5.0;
        }
    }
    frame
}

fn laplacian_node() -> PipeNode {
    let params = json!({
        "mode": {"type": "int", "value": 3},
        "clip": {"type": "float", "value": 1.0},
        "noise_level": {"type": "float", "value": 0.0},
        "iterations": {"type": "int", "value": 5},
        "scales": {"type": "int", "value": 6},
        "solid_color": {"type": "float", "value": 0.0},
    });
    PipeNode {
        id: "highlights".to_owned(),
        multi: 0,
        params: params.as_object().cloned().expect("object literal"),
        blend: None,
    }
}

fn laplacian_oracle_params() -> oracle::HlParams {
    oracle::HlParams {
        mode: 3,
        strength: 0.0,
        clip: 1.0,
        noise_level: 0.0,
        iterations: 5,
        scales: 6,
        candidating: 0.4,
        combine: 2.0,
        recovery: 0,
        solid_color: 0.0,
    }
}

/// Oracle facts for one emulation tile: RGGB Bayer at the tile's own size.
fn tile_facts(width: i32, height: i32) -> oracle::Facts {
    // RGGB dcraw word: R=0 G=1 G=1 B=2 over the 2x2 block, repeated.
    let low = 1u32 << 2 | 1 << 4 | 2 << 6;
    oracle::Facts {
        width,
        height,
        p_width: width,
        p_height: height,
        crop: [0, 0, 0, 0],
        black: [0, 0, 0, 0],
        white: 65535,
        filters: low | low << 8 | low << 16 | low << 24,
        xtrans: [0; 36],
        flags: oracle::DT_IMAGE_RAW,
        buf_channels: 1,
        buf_datatype: oracle::BufferType::Float,
        id: 1,
    }
}

/// Runs the oracle over one grown tile as its own image and copies its good
/// part into `stitched`: upstream tiled the same grid this pipe cut.
#[allow(clippy::too_many_arguments)]
fn emulate_tile(
    input: &[f32],
    frame_edge: usize,
    grown: &GeomRoi,
    good: &GeomRoi,
    stitched: &mut [f32],
    params: &oracle::HlParams,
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
    let facts = tile_facts(grown.width, grown.height);
    let roi = oracle::Roi {
        x: grown.x,
        y: grown.y,
        width: grown.width,
        height: grown.height,
        scale: 1.0,
    };
    let (out, _) = oracle::run_highlights(&facts, params, oracle::PipeType::Full, &tile, roi, roi)
        .expect("oracle tile runs");
    let ox = usize::try_from(good.x - grown.x).expect("good x");
    let oy = usize::try_from(good.y - grown.y).expect("good y");
    let ow = usize::try_from(good.width).expect("good width");
    let oh = usize::try_from(good.height).expect("good height");
    let bx = usize::try_from(good.x).expect("base x");
    let by = usize::try_from(good.y).expect("base y");
    for r in 0..oh {
        let from = &out[(oy + r) * gw + ox..(oy + r) * gw + ox + ow];
        let base = (by + r) * frame_edge + bx;
        stitched[base..base + ow].copy_from_slice(from);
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
            let (row, col) = (idx / edge, idx % edge);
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

/// Tiled laplacian vs whole frame: bitwise where the declared overlap
/// covers, else the oracle-per-tile emulation must match our tiles (same
/// seams from upstream itself) while differing from whole frame.
#[test]
fn laplacian_tiled_matches_whole_frame_or_matches_upstream_seams() {
    let image = synth_image(WIDE);
    let input = synth_frame(WIDE);
    let nodes = vec![laplacian_node()];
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
    let mut whole_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let whole = whole_pipe.render(&req).expect("whole-frame renders");
    assert_eq!(whole_pipe.last_trace().len(), 1, "one node traced");
    assert_eq!(
        whole_pipe.last_trace()[0].process_calls,
        1,
        "whole ran untiled"
    );
    let want = whole.frame().as_slice().to_vec();

    let mut tiled_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    let tiled = tiled_pipe.render(&req).expect("tiled renders");
    let calls = tiled_pipe.last_trace()[0].process_calls;
    assert!(calls > 1, "small budget tiled into {calls} pieces");
    let got = tiled.frame().as_slice().to_vec();
    let edge = usize::try_from(WIDE).expect("edge fits");

    if got == want {
        eprintln!("tiled laplacian matches whole frame bitwise over {calls} tiles");
        return;
    }
    seam_report("tiled-vs-whole", &got, &want, edge);

    // Reproduce the planner's grid and emulate it tile by tile upstream.
    let module = lookup("highlights").expect("implemented");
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
    let frame_bytes = u64::from(WIDE) * u64::from(WIDE) * 4;
    let decision = decide(&treq, &frame, &frame, frame_bytes, BUDGET, FLOOR);
    let TilingDecision::Tiled(grid) = decision else {
        unreachable!("planner tiled the render but not the replay");
    };
    assert_eq!(
        grid.tiles.len() as u32,
        calls,
        "replay grid matches the run"
    );
    let params = laplacian_oracle_params();
    let mut stitched = vec![0.0f32; edge * edge];
    for tile in &grid.tiles {
        emulate_tile(
            input.as_slice(),
            edge,
            &tile.input,
            &tile.output,
            &mut stitched,
            &params,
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
        "upstream tiles seamlessly but ours does not: tiling bug"
    );
    seam_report("upstream-tiled-vs-whole", &stitched, &want, edge);
}

/// Streamed laplacian vs whole frame: same structure over the stream's
/// block layout (planned purely, then emulated tile by tile upstream).
#[test]
fn laplacian_stream_matches_whole_frame_or_matches_upstream_seams() {
    let image = synth_image(WIDE);
    let input = synth_frame(WIDE);
    let nodes = vec![laplacian_node()];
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
    let mut whole_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let whole = whole_pipe.render(&req).expect("whole-frame renders");
    let want = whole.frame().as_slice().to_vec();

    let mut stream_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    let edge = usize::try_from(WIDE).expect("edge fits");
    let mut streamed = vec![0.0f32; edge * edge];
    let summary = stream_pipe
        .render_stream(&req, |piece: StreamPiece| {
            let src = piece.plane.frame.as_slice();
            let pw = usize::try_from(piece.extent.width).expect("piece width");
            let ph = usize::try_from(piece.extent.height).expect("piece height");
            let ox = usize::try_from(piece.extent.x).expect("piece x");
            let oy = usize::try_from(piece.extent.y).expect("piece y");
            for r in 0..ph {
                let from = &src[r * pw..(r + 1) * pw];
                let base = (oy + r) * edge + ox;
                streamed[base..base + pw].copy_from_slice(from);
            }
            Ok(())
        })
        .expect("laplacian streams");
    assert!(summary.pieces > 1, "ran as several pieces");

    if streamed == want {
        eprintln!(
            "streamed laplacian matches whole frame bitwise over {} pieces",
            summary.pieces
        );
        return;
    }
    seam_report("stream-vs-whole", &streamed, &want, edge);

    // Reproduce the stream layout purely and emulate it piece by piece.
    let mut commit_state = PipeState::from_image(&image);
    let chain = build_chain(&lookup, &nodes, &image, &mut commit_state, TraitsKind::Full)
        .expect("chain builds");
    let dims = dimensions(&chain, &frame).expect("row walks");
    let geos = forward(&chain, &frame, &dims).expect("geometry threads");
    let plan = plan_stream(&chain, &geos, &dims, BUDGET, &frame, STREAM_BYTES_PER_PIXEL)
        .expect("plan lays out");
    assert_eq!(
        plan.piece_count(),
        u64::from(summary.pieces),
        "replay layout matches the run"
    );
    let params = laplacian_oracle_params();
    let mut stitched = vec![0.0f32; edge * edge];
    for piece in plan.pieces() {
        let piece = piece.expect("piece plans");
        emulate_tile(
            input.as_slice(),
            edge,
            &piece.input,
            &piece.output,
            &mut stitched,
            &params,
            "stream-piece",
        );
    }
    assert_gate("stream-vs-upstream-streamed", &streamed, &stitched);
    let identical = stitched
        .iter()
        .zip(want.iter())
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count();
    assert!(
        identical < stitched.len(),
        "upstream streams seamlessly but ours does not: streaming bug"
    );
    seam_report("upstream-streamed-vs-whole", &stitched, &want, edge);
}
