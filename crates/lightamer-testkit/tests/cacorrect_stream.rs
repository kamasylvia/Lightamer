// SPDX-License-Identifier: GPL-3.0-or-later
//! cacorrect through the pipe's streaming entry: the whole-frame `roi_in`
//! refuses typed before anything allocates (the budget and the trace sit
//! exactly as found).
//!
//! Lives here because the pipe plus the geom crate meet only above L2:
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
    lightamer_iop_geom::lookup_implemented(id)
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
    for slot in frame.as_mut_slice().iter_mut() {
        *slot = 0.5;
    }
    frame
}

fn node_for() -> PipeNode {
    let params = json!({
        "avoidshift": {"type": "bool", "value": false},
        "iterations": {"type": "enum", "value": "twice"},
    });
    PipeNode {
        id: "cacorrect".to_owned(),
        multi: 0,
        params: params.as_object().cloned().expect("object literal"),
        blend: None,
    }
}

/// Cacorrect refuses streaming with its whole-frame growth, before any
/// allocation: the budget and the trace sit exactly as found.
#[test]
fn cacorrect_refuses_streaming_before_any_allocation() {
    let mut pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let image = synth_image(EDGE);
    let input = synth_frame(EDGE);
    let nodes = vec![node_for()];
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
        .expect_err("cacorrect refuses streaming");
    assert!(
        matches!(
            &err,
            RenderError::StreamRefused { id, reason }
                if id == "cacorrect"
                    && matches!(reason, StreamRefusal::GeometryChange { .. })
        ),
        "whole-frame growth refuses as geometry change, got {err:?}"
    );
    assert_eq!(pipe.budget().remaining(), cap, "nothing allocated");
    assert!(pipe.last_trace().is_empty(), "no piece ran");
}
