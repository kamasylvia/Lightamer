// SPDX-License-Identifier: GPL-3.0-or-later
//! The B9-1 geometry chain gate: a swap(5) + quarter-box two-node chain
//! through the product `Pipe::render()` (scale 1.0), full-frame and
//! sub-window, against the verbatim two-module oracle chain. Bitwise.
//!
//! Module ids come from the crates' own descriptor tables (naming an id
//! literal here would trip `check-no-iop-names`).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss)] // Small exact extents below.

use std::collections::HashMap;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_geom as geom;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;

/// Implemented geom module id at raw order `want`.
fn geom_id_at(want: f32) -> String {
    geom::MODULES
        .iter()
        .find(|desc| {
            (desc.order.raw.priority - want).abs() < f32::EPSILON
                && geom::lookup_implemented(desc.id).is_some()
        })
        .expect("implemented geom module at order")
        .id
        .to_owned()
}

fn nodes() -> Vec<PipeNode> {
    vec![
        PipeNode {
            id: geom_id_at(16.0),
            multi: 0,
            params: json!({"orientation": {"type": "int", "value": 5}})
                .as_object()
                .expect("obj")
                .clone(),
        },
        PipeNode {
            id: geom_id_at(24.5),
            multi: 0,
            params: json!({
                "cx": {"type": "float", "value": 0.25},
                "cy": {"type": "float", "value": 0.25},
                "cw": {"type": "float", "value": 0.75},
                "ch": {"type": "float", "value": 0.75},
                "ratio_n": {"type": "int", "value": -1},
                "ratio_d": {"type": "int", "value": -1},
            })
            .as_object()
            .expect("obj")
            .clone(),
        },
    ]
}

fn lookup() -> HashMap<String, lightamer_iop_traits::SharedModule> {
    let swap = geom_id_at(16.0);
    let crop = geom_id_at(24.5);
    HashMap::from([
        (
            swap.clone(),
            geom::lookup_implemented(&swap).expect("implemented"),
        ),
        (
            crop.clone(),
            geom::lookup_implemented(&crop).expect("implemented"),
        ),
    ])
}

/// Unique-lane RGBA pattern, 64x48.
fn pattern() -> Vec<f32> {
    let mut buf = vec![0.0f32; 64 * 48 * 4];
    for (i, slot) in buf.iter_mut().enumerate() {
        let lane = (i % 251) as f32 * 0.004 + (i / 251) as f32 * 0.0001;
        *slot = lane;
    }
    buf
}

fn oracle_full(input: &[f32]) -> Vec<f32> {
    use lightamer_oracle::{BufferType, CropParams, Facts, FlipParams, PipeType};
    let facts = Facts {
        width: 64,
        height: 48,
        p_width: 64,
        p_height: 48,
        crop: [0, 0, 0, 0],
        black: [0, 0, 0, 0],
        white: 16383,
        filters: 0,
        xtrans: [0; 36],
        flags: 0,
        buf_channels: 4,
        buf_datatype: BufferType::Float,
        id: 1,
    };
    let rin = lightamer_oracle::Roi {
        x: 0,
        y: 0,
        width: 64,
        height: 48,
        scale: 1.0,
    };
    // The 16.0 leg swaps to 48x64; the 24.5 leg quarters to (12,16,24,32).
    let rout = lightamer_oracle::Roi {
        x: 12,
        y: 16,
        width: 24,
        height: 32,
        scale: 1.0,
    };
    let (pixels, _) = lightamer_oracle::run_flip_crop(
        &facts,
        &FlipParams { orientation: 5 },
        &CropParams {
            cx: 0.25,
            cy: 0.25,
            cw: 0.75,
            ch: 0.75,
            ratio_n: -1,
            ratio_d: -1,
        },
        PipeType::Full,
        input,
        rin,
        rout,
    )
    .expect("oracle chain runs");
    pixels
}

fn assert_bitwise(got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len(), "lane count");
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "lane {i}");
    }
}

#[test]
fn swap_crop_chain_matches_oracle_full_and_sub() {
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let nodes = nodes();
    let lookup = lookup();
    let buf = pattern();
    let input = Frame::from_parts(
        buf.clone(),
        FrameExtent::new(0, 0, 64, 48),
        PixelFormat::RgbaF32Premul,
    )
    .expect("frame");
    let oracle = oracle_full(&buf);
    assert_eq!(oracle.len(), 24 * 32 * 4);
    // Full-frame final: the whole 24x32 box, bitwise. The final region
    // starts at the output-buffer origin (upstream's recursion requests
    // (0,0,w,h) of the last piece; the (12,16) origin in the dims row is
    // input-relative bookkeeping, not render coordinates).
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
    let no_cancel = || false;
    let full_out = GeomRoi::new(0, 0, 24, 32, 1.0).unwrap();
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: full_out,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request).expect("full chain renders");
    assert_eq!(out.frame().extent(), FrameExtent::new(0, 0, 24, 32));
    assert_bitwise(out.frame().as_slice(), &oracle);
    // Sub-window final: the base crop walks and the pixels match the
    // oracle's corresponding rect.
    let sub = GeomRoi::new(4, 8, 12, 16, 1.0).unwrap();
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: sub,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request).expect("sub chain renders");
    assert_eq!(out.frame().extent(), FrameExtent::new(4, 8, 12, 16));
    let mut want = Vec::with_capacity(12 * 16 * 4);
    for r in 0..16 {
        let src_row = (r + 8) * 24 * 4 + 4 * 4;
        want.extend_from_slice(&oracle[src_row..src_row + 12 * 4]);
    }
    assert_bitwise(out.frame().as_slice(), &want);
    for node in pipe.last_trace() {
        assert!(
            node.notices.is_empty(),
            "node {} bypassed: {:?}",
            node.id,
            node.notices
        );
    }
}
