// SPDX-License-Identifier: GPL-3.0-or-later
//! Dimensions row against the verbatim upstream row walk: the 16.0 module
//! swaps the frame, the 24.5 module truncates it, and the 24.5 -> 69.4
//! chain threads a scaled `final_out` back through both `roi_in` legs.
//!
//! Module ids come from the crates' own descriptor tables (naming an id
//! literal here would trip `check-no-iop-names`); the oracle stages ride
//! the literal-free `DimsStage` enum.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use lightamer_iop_display as display;
use lightamer_iop_geom as geom;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState};
use lightamer_oracle as oracle;
use oracle::{CropParams, DimsStage, FlipParams, PipeType};
use serde_json::json;

type GeomRoi = lightamer_geom::Roi;

/// Implemented geom module id at raw order `want` (16.0 swaps, 24.5 crops).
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

/// Implemented display module id at raw order `want` (69.4 rescales).
fn display_id_at(want: f32) -> String {
    display::MODULES
        .iter()
        .find(|desc| {
            (desc.order.raw.priority - want).abs() < f32::EPSILON
                && display::lookup_implemented(desc.id).is_some()
        })
        .expect("implemented display module at order")
        .id
        .to_owned()
}

/// Our pipe nodes for a swap(5) + quarter-box chain.
fn swap_crop_nodes() -> Vec<lightamer_pipeline::PipeNode> {
    vec![
        lightamer_pipeline::PipeNode {
            id: geom_id_at(16.0),
            multi: 0,
            params: json!({"orientation": {"type": "int", "value": 5}})
                .as_object()
                .expect("obj")
                .clone(),
        },
        lightamer_pipeline::PipeNode {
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
    let scale = display_id_at(69.4);
    HashMap::from([
        (
            swap.clone(),
            geom::lookup_implemented(&swap).expect("implemented"),
        ),
        (
            crop.clone(),
            geom::lookup_implemented(&crop).expect("implemented"),
        ),
        (
            scale.clone(),
            display::lookup_implemented(&scale).expect("implemented"),
        ),
    ])
}

fn image() -> ImageInfo {
    ImageInfo::new(64, 48, ColorSpace::Rgb)
}

fn oracle_roi_of(r: &GeomRoi) -> oracle::Roi {
    oracle::Roi {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
    }
}

fn assert_roi_eq(ours: &GeomRoi, theirs: &oracle::Roi, what: &str) {
    assert_eq!(
        (
            ours.x,
            ours.y,
            ours.width,
            ours.height,
            ours.scale.to_bits()
        ),
        (
            theirs.x,
            theirs.y,
            theirs.width,
            theirs.height,
            theirs.scale.to_bits()
        ),
        "{what}"
    );
}

#[test]
fn dimensions_match_oracle_swap_truncates() {
    let lookup = lookup();
    let image = image();
    let mut state = PipeState::from_image(&image);
    let chain = lightamer_pipeline::build_chain(
        &lookup,
        &swap_crop_nodes(),
        &image,
        &mut state,
        PipeKind::Full,
    )
    .expect("chain builds");
    let base = GeomRoi::new(0, 0, 64, 48, 1.0).expect("base");
    let dims = lightamer_pipeline::dimensions(&chain, &base).expect("row walks");
    assert_eq!(dims.len(), 2);
    // The 16.0 module swaps the 64x48 frame; the 24.5 module quarters it.
    assert_eq!((dims[0].buf_out.width, dims[0].buf_out.height), (48, 64));
    assert_eq!((dims[1].buf_in.width, dims[1].buf_in.height), (48, 64));
    assert_eq!(
        (
            dims[1].buf_out.x,
            dims[1].buf_out.y,
            dims[1].buf_out.width,
            dims[1].buf_out.height
        ),
        (12, 16, 24, 32)
    );
    let swap = FlipParams { orientation: 5 };
    let crop = CropParams {
        cx: 0.25,
        cy: 0.25,
        cw: 0.75,
        ch: 0.75,
        ratio_n: -1,
        ratio_d: -1,
    };
    let (rows, end) = oracle::dimensions(
        &[DimsStage::Flip(&swap), DimsStage::Crop(&crop)],
        PipeType::Full,
        0,
        64,
        48,
        64,
        48,
    )
    .expect("oracle walks");
    assert_eq!(rows.len(), 2);
    for (i, (ours, theirs)) in dims.iter().zip(rows.iter()).enumerate() {
        assert_roi_eq(&ours.buf_in, &theirs.buf_in, &format!("node {i} buf_in"));
        assert_roi_eq(&ours.buf_out, &theirs.buf_out, &format!("node {i} buf_out"));
    }
    let last = dims.last().expect("non-empty");
    assert_eq!((last.buf_out.width, last.buf_out.height), end);
}

#[test]
fn forward_threads_scaled_final_out_through_crop_and_rescale() {
    // The 24.5 -> 69.4 chain at scale 0.5 (thumbnail-shaped final): the
    // forward walk must read the truncated frame, not the decode size.
    let lookup = lookup();
    let image = image();
    let mut state = PipeState::from_image(&image);
    let nodes = vec![
        lightamer_pipeline::PipeNode {
            id: geom_id_at(24.5),
            multi: 0,
            params: json!({
                "cx": {"type": "float", "value": 0.0},
                "cy": {"type": "float", "value": 0.0},
                "cw": {"type": "float", "value": 0.5},
                "ch": {"type": "float", "value": 1.0},
                "ratio_n": {"type": "int", "value": -1},
                "ratio_d": {"type": "int", "value": -1},
            })
            .as_object()
            .expect("obj")
            .clone(),
        },
        lightamer_pipeline::PipeNode {
            id: display_id_at(69.4),
            multi: 0,
            params: serde_json::Map::new(),
        },
    ];
    let chain =
        lightamer_pipeline::build_chain(&lookup, &nodes, &image, &mut state, PipeKind::Full)
            .expect("chain builds");
    let base = GeomRoi::new(0, 0, 64, 48, 1.0).expect("base");
    let dims = lightamer_pipeline::dimensions(&chain, &base).expect("row walks");
    assert_eq!((dims[0].buf_out.width, dims[0].buf_out.height), (32, 48));
    assert_eq!((dims[1].buf_in.width, dims[1].buf_in.height), (32, 48));
    let final_out = GeomRoi::new(0, 0, 32, 48, 0.5).expect("scaled final");
    let geos = lightamer_pipeline::forward(&chain, &final_out, &dims).expect("forward threads");
    assert_eq!(geos.len(), 2);
    // Oracle side, node by node from the tail: the rescale leg's verbatim
    // `roi_in` over the truncated buf, then the crop leg's verbatim `roi_in`.
    let crop = CropParams {
        cx: 0.0,
        cy: 0.0,
        cw: 0.5,
        ch: 1.0,
        ratio_n: -1,
        ratio_d: -1,
    };
    let o_final = oracle_roi_of(&final_out);
    let o_mid = oracle::finalscale_roi_in(o_final, 32, 48, PipeType::Full, true).expect("fs maps");
    let o_first = oracle::crop_roi_map(
        &crop,
        PipeType::Full,
        64,
        48,
        oracle_roi_of(&dims[0].buf_in),
        oracle_roi_of(&dims[0].buf_out),
        false,
        o_mid,
    )
    .expect("crop maps");
    assert_roi_eq(&geos[1].output, &o_final, "rescale output");
    assert_roi_eq(&geos[1].input, &o_mid, "rescale input");
    assert_roi_eq(&geos[0].output, &o_mid, "crop output");
    assert_roi_eq(&geos[0].input, &o_first, "crop input");
}
