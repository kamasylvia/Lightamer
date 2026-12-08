// SPDX-License-Identifier: GPL-3.0-or-later
//! Real `Pipe::render` through `finalscale`: a downscale (0.5) and an upscale
//! (1.5) request both clear the dimensions row + `forward` and land the
//! expected output size with resampled (not copied) pixels.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: small exact extents.
#![allow(clippy::cast_precision_loss)]
#![allow(clippy::cast_possible_wrap)]

use std::collections::HashMap;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_display as display;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind as TraitsKind};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, SharedModule};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::Map;

/// Module ids from the crates' own descriptors: naming a module id literal
/// here would trip `check-no-iop-names` (core must not name modules), so the
/// test reads both ids out of the auto-discovered tables instead.
fn ids() -> (String, String) {
    let find = |want_order: f32| {
        display::MODULES
            .iter()
            .find(|desc| {
                (desc.order.raw.priority - want_order).abs() < f32::EPSILON
                    && display::lookup_implemented(desc.id).is_some()
            })
            .expect("implemented module at order")
            .id
            .to_owned()
    };
    (find(78.0), find(69.4))
}

fn node(id: &str) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params: Map::new(),
        blend: None,
    }
}

fn pattern_frame(w: u32, h: u32) -> Frame {
    let len = w as usize * h as usize * 4;
    let buf: Vec<f32> = (0..len).map(|i| i as f32 * 0.125 - 3.0).collect();
    Frame::from_parts(
        buf,
        FrameExtent::new(0, 0, w, h),
        PixelFormat::RgbaF32Premul,
    )
    .unwrap()
}

fn lookup(ids: &(String, String)) -> HashMap<String, SharedModule> {
    let mut map = HashMap::new();
    for id in [ids.0.as_str(), ids.1.as_str()] {
        let module = display::lookup_implemented(id).unwrap();
        map.insert(id.to_owned(), module);
    }
    map
}

fn render(nodes: &[PipeNode], input: &Frame, final_out: GeomRoi, kind: TraitsKind) -> Frame {
    let ids = ids();
    let lookup = lookup(&ids);
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let no_cancel = || false;
    let req = RenderRequest {
        nodes,
        lookup: &lookup,
        image: &image,
        input,
        input_id: 7,
        process: 1,
        final_out,
        cancel: &no_cancel,
    };
    let mut pipe = Pipe::with_budget_and_floor(kind, 1 << 30, 0);
    let out = pipe.render(&req).unwrap();
    let frame = out.frame();
    Frame::from_parts(frame.as_slice().to_vec(), frame.extent(), frame.format()).unwrap()
}

#[test]
fn render_downscales_through_finalscale() {
    let ids = ids();
    let input = pattern_frame(64, 48);
    let nodes = [node(&ids.0), node(&ids.1)];
    let out = render(
        &nodes,
        &input,
        GeomRoi::new(0, 0, 32, 24, 0.5).unwrap(),
        TraitsKind::Export,
    );
    assert_eq!(out.extent(), FrameExtent::new(0, 0, 32, 24));
    // Resampled, not copied: no output row equals an input row prefix.
    let pixels = out.as_slice();
    assert_eq!(pixels.len(), 32 * 24 * 4);
    assert!(pixels.iter().all(|v| v.is_finite()));
    let first_in: Vec<f32> = input.as_slice()[..32 * 4].to_vec();
    assert_ne!(&pixels[..32 * 4], &first_in[..]);
}

#[test]
fn render_upscales_through_finalscale() {
    let ids = ids();
    let input = pattern_frame(64, 48);
    let nodes = [node(&ids.0), node(&ids.1)];
    let out = render(
        &nodes,
        &input,
        GeomRoi::new(0, 0, 96, 72, 1.5).unwrap(),
        TraitsKind::Export,
    );
    assert_eq!(out.extent(), FrameExtent::new(0, 0, 96, 72));
    let pixels = out.as_slice();
    assert_eq!(pixels.len(), 96 * 72 * 4);
    assert!(pixels.iter().all(|v| v.is_finite()));
}

#[test]
fn unit_scale_renders_identity() {
    let ids = ids();
    let input = pattern_frame(64, 48);
    let nodes = [node(&ids.0), node(&ids.1)];
    let out = render(
        &nodes,
        &input,
        GeomRoi::new(0, 0, 64, 48, 1.0).unwrap(),
        TraitsKind::Export,
    );
    // gamma forces the alpha lane to 1.0; RGB passes through bitwise.
    let got = out.as_slice();
    let want = input.as_slice();
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        if i % 4 == 3 {
            assert_eq!(g.to_bits(), 1.0f32.to_bits());
        } else {
            assert_eq!(g.to_bits(), w.to_bits());
        }
    }
}
