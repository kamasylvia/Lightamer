// SPDX-License-Identifier: GPL-3.0-or-later
//! highlights through the pipe's streaming entry: opposed and segments
//! refuse typed (whole-frame need) before anything allocates, while clip
//! and LCH stream strip/block by strip/block and match the whole-frame
//! render bitwise.
//!
//! Lives here because the pipe plus the display crate meet only above L2:
//! testkit sits at L5 and may depend on both.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (small exact extents).
#![allow(clippy::cast_possible_truncation)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind as TraitsKind, PixelFormat as WireFormat,
    RawFacts, SharedModule,
};
use lightamer_pipeline::{Pipe, PipeNode, RenderError, RenderRequest, StreamPiece, StreamRefusal};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;

const EDGE: u32 = 256;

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

fn node_for(mode: i32) -> PipeNode {
    let params = json!({
        "mode": {"type": "int", "value": mode},
        "clip": {"type": "float", "value": 1.0},
    });
    PipeNode {
        id: "highlights".to_owned(),
        multi: 0,
        params: params.as_object().cloned().expect("object literal"),
        blend: None,
    }
}

/// Opposed refuses streaming with its whole-frame growth, before any
/// allocation: the budget and the trace sit exactly as found.
#[test]
fn opposed_refuses_streaming_before_any_allocation() {
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let image = synth_image(EDGE);
    let input = synth_frame(EDGE);
    let nodes = vec![node_for(5)];
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: GeomRoi::new(0, 0, 256, 256, 1.0).expect("frame roi"),
        cancel: &cancel,
    };
    let cap = pipe.budget().cap();
    assert_eq!(pipe.budget().remaining(), cap, "budget starts full");
    let err = pipe
        .render_stream(&req, |_piece: StreamPiece| Ok(()))
        .expect_err("opposed refuses streaming");
    assert!(
        matches!(
            &err,
            RenderError::StreamRefused { id, reason }
                if id == "highlights"
                    && matches!(reason, StreamRefusal::GeometryChange { .. })
        ),
        "whole-frame growth refuses as geometry change, got {err:?}"
    );
    assert_eq!(pipe.budget().remaining(), cap, "nothing allocated");
    assert!(pipe.last_trace().is_empty(), "no piece ran");
}

/// Segments refuse streaming with their whole-frame growth, before any
/// allocation (same gate as opposed): the budget and the trace sit exactly
/// as found.
#[test]
fn segments_refuses_streaming_before_any_allocation() {
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let image = synth_image(EDGE);
    let input = synth_frame(EDGE);
    let nodes = vec![node_for(4)];
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: GeomRoi::new(0, 0, 256, 256, 1.0).expect("frame roi"),
        cancel: &cancel,
    };
    let cap = pipe.budget().cap();
    assert_eq!(pipe.budget().remaining(), cap, "budget starts full");
    let err = pipe
        .render_stream(&req, |_piece: StreamPiece| Ok(()))
        .expect_err("segments refuses streaming");
    assert!(
        matches!(
            &err,
            RenderError::StreamRefused { id, reason }
                if id == "highlights"
                    && matches!(reason, StreamRefusal::GeometryChange { .. })
        ),
        "whole-frame growth refuses as geometry change, got {err:?}"
    );
    assert_eq!(pipe.budget().remaining(), cap, "nothing allocated");
    assert!(pipe.last_trace().is_empty(), "no piece ran");
}

/// Clip streams in strips and matches the whole-frame render bitwise.
#[test]
fn clip_streams_bitwise_equal_to_whole_frame() {
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let image = synth_image(EDGE);
    let input = synth_frame(EDGE);
    let nodes = vec![node_for(0)];
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: GeomRoi::new(0, 0, 256, 256, 1.0).expect("frame roi"),
        cancel: &cancel,
    };
    let whole = pipe.render(&req).expect("whole-frame renders");
    let want = whole.frame().as_slice().to_vec();
    let edge = usize::try_from(EDGE).expect("edge fits");
    let mut streamed = vec![0.0f32; edge * edge];
    let summary = pipe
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
        .expect("clip streams");
    assert!(summary.pieces > 1, "ran as several pieces");
    assert_eq!(streamed, want, "stream matches whole frame bitwise");
}

/// LCH streams in margin blocks (overlap 1 on Bayer) and matches the
/// whole-frame render bitwise. Blocks need a frame past the 512px minimum
/// side, so this runs 1024px under a 220MB budget (four ~605px pieces).
#[test]
fn lch_streams_bitwise_equal_to_whole_frame() {
    const WIDE: u32 = 1024;
    const BUDGET: u64 = 220 * 1024 * 1024;
    let mut pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, 1024 * 1024);
    let image = synth_image(WIDE);
    let input = synth_frame(WIDE);
    let nodes = vec![node_for(1)];
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: GeomRoi::new(0, 0, 1024, 1024, 1.0).expect("frame roi"),
        cancel: &cancel,
    };
    let whole = pipe.render(&req).expect("whole-frame renders");
    let want = whole.frame().as_slice().to_vec();
    let edge = usize::try_from(WIDE).expect("edge fits");
    let mut streamed = vec![0.0f32; edge * edge];
    let summary = pipe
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
        .expect("lch streams");
    assert!(summary.pieces > 1, "ran as several pieces");
    assert_eq!(streamed, want, "stream matches whole frame bitwise");
}
