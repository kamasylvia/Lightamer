// SPDX-License-Identifier: GPL-3.0-or-later
//! Demosaic through the pipe's whole-frame and streaming entries: demosaic
//! carries no `TILING` flag (upstream `demosaic.c` has no
//! `IOP_FLAGS_ALLOW_TILING`), so even a small budget renders it whole-frame
//! with one `process` call; streamed runs must agree bitwise on the good
//! area. Where they would not, an oracle-per-tile emulation shows the same
//! seams from upstream itself, proving the transcription faithful and the
//! seam the algorithm's own (not a widened margin to game the gate).
//!
//! Lives here because the pipe plus the raw crate meet only above L2:
//! testkit sits at L5 and may depend on both. True 1024px center regions
//! from the ARW exercise real CFA data; each region compares as its own
//! image at origin zero.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (small exact extents, share ratios).
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{ImageInfo, PipeKind as TraitsKind, PixelFormat as WireFormat};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, SharedModule, StreamPiece};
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
        blend: None,
    }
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

/// Demosaic never tiles (no `TILING` flag): a small budget still renders
/// whole-frame with one `process` call, bitwise equal to the full-budget run.
#[test]
fn demosaic_small_budget_stays_whole_frame_bitwise() {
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

    let mut small_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    let small = small_pipe.render(&req).expect("small budget renders");
    let small_calls = small_pipe.last_trace()[0].process_calls;
    assert_eq!(
        small_calls, 1,
        "demosaic without TILING stays whole-frame, got {small_calls} calls"
    );
    let got = small.frame().as_slice().to_vec();
    assert_eq!(got, want, "small budget matches whole frame bitwise");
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
