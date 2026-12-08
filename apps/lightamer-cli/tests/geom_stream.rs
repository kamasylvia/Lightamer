// SPDX-License-Identifier: GPL-3.0-or-later
//! Streaming admission over the real geometry legs (B9-2 Q2 + B10-2):
//! transposing flips, all crops, and growing `ashift` warps refuse as
//! typed errors (named), non-transposing flips on even frames and a
//! neutral `ashift` plan through. Pure planning, no pixels, no oracle.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState};
use lightamer_pipeline::{
    NodeGeometry, PipeNode, RenderError, STREAM_BYTES_PER_PIXEL, StreamRefusal,
};
use serde_json::json;

const GIB: u64 = 1024 * 1024 * 1024;

fn lookup() -> HashMap<String, lightamer_iop_traits::SharedModule> {
    HashMap::from([
        (
            "flip".to_owned(),
            lightamer_iop_geom::lookup_implemented("flip").expect("flip"),
        ),
        (
            "crop".to_owned(),
            lightamer_iop_geom::lookup_implemented("crop").expect("crop"),
        ),
        (
            "ashift".to_owned(),
            lightamer_iop_geom::lookup_implemented("ashift").expect("ashift"),
        ),
    ])
}

fn image() -> ImageInfo {
    ImageInfo::new(64, 48, ColorSpace::Rgb)
}

fn flip_node(orientation: u32) -> PipeNode {
    PipeNode {
        id: "flip".to_owned(),
        multi: 0,
        params: json!({"orientation": {"type": "int", "value": orientation}})
            .as_object()
            .expect("obj")
            .clone(),
        blend: None,
    }
}

/// A rotation-only `ashift` node; every other cell takes the commit
/// default, so `rotation == 0.0` is the neutral identity.
fn ashift_node(rotation: f32) -> PipeNode {
    PipeNode {
        id: "ashift".to_owned(),
        multi: 0,
        params: json!({"rotation": {"type": "float", "value": rotation}})
            .as_object()
            .expect("obj")
            .clone(),
        blend: None,
    }
}

fn crop_node() -> PipeNode {
    PipeNode {
        id: "crop".to_owned(),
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
        blend: None,
    }
}

fn plan(nodes: &[PipeNode]) -> Result<Vec<NodeGeometry>, RenderError> {
    plan_kind(nodes, PipeKind::Full)
}

fn plan_kind(nodes: &[PipeNode], kind: PipeKind) -> Result<Vec<NodeGeometry>, RenderError> {
    let lookup = lookup();
    let image = image();
    let base = GeomRoi::new(0, 0, 64, 48, 1.0).expect("base");
    let final_out = lightamer_pipeline::final_frame_for(&lookup, nodes, &image, kind, &base)
        .expect("final frame");
    let mut state = PipeState::from_image(&image);
    let chain = lightamer_pipeline::build_chain(&lookup, nodes, &image, &mut state, kind)
        .expect("chain builds");
    let dims = lightamer_pipeline::dimensions(&chain, &base).expect("row walks");
    let geos = lightamer_pipeline::forward(&chain, &final_out, &dims).expect("forward threads");
    lightamer_pipeline::plan_stream(
        &chain,
        &geos,
        &dims,
        GIB,
        &final_out,
        STREAM_BYTES_PER_PIXEL,
    )?;
    Ok(geos)
}

fn assert_refused_as_geometry_change(err: RenderError, id: &str) {
    assert!(
        matches!(
            err,
            RenderError::StreamRefused {
                reason: StreamRefusal::GeometryChange { .. },
                ..
            }
        ),
        "expected a geometry refusal for {id}, got {err:?}"
    );
    if let RenderError::StreamRefused { id: got, .. } = err {
        assert_eq!(got, id, "refusal attribution");
    }
}

#[test]
fn swap_flip_refuses_streaming_as_geometry_change() {
    let err = plan(&[flip_node(5)]).unwrap_err();
    assert_refused_as_geometry_change(err, "flip");
}

#[test]
fn non_swap_flip_admits_streaming_on_even_frames() {
    // Orientation 1 reads the height axis, 2 the width axis; both are
    // even here, so both plan through.
    for orientation in [1, 2] {
        let geos = plan(&[flip_node(orientation)]).expect("mirror plans");
        assert_eq!(geos.len(), 1);
    }
}

#[test]
fn crop_refuses_streaming_as_geometry_change() {
    let err = plan(&[crop_node()]).unwrap_err();
    assert_refused_as_geometry_change(err, "crop");
}

#[test]
fn swap_flip_attributes_before_crop() {
    // Chain order decides attribution: flip (16.0) refuses first.
    let err = plan(&[flip_node(5), crop_node()]).unwrap_err();
    assert_refused_as_geometry_change(err, "flip");
}

#[test]
fn growing_ashift_refuses_streaming_for_preview_and_thumbnail() {
    // A nonzero rotation grows the frame: the admit growth/contains arms
    // refuse it. `plan_stream` is kind-independent (kind only reaches
    // `build_chain`/commit), so both kinds must give the same typed result.
    for kind in [PipeKind::Preview, PipeKind::Thumbnail] {
        let err = plan_kind(&[ashift_node(4.0)], kind).unwrap_err();
        assert_refused_as_geometry_change(err, "ashift");
    }
}

#[test]
fn neutral_ashift_admits_preview_streaming() {
    // Pure lens shifts scale in place and may or may not pass the admit
    // overlap rules; the neutral identity always does.
    let geos = plan_kind(&[ashift_node(0.0)], PipeKind::Preview).expect("neutral plans");
    assert_eq!(geos.len(), 1);
}
