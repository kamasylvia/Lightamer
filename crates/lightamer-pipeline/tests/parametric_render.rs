// SPDX-License-Identifier: GPL-3.0-or-later
//! B14-1c-c-2: the parametric mask member reaches the blend step's guide
//! images.
//!
//! Two behavioural tests through the public render entry, with synthetic
//! frames (no 22 MP corpus):
//!
//! - a parametric member on a non-Lab blend is a typed refusal;
//! - on a Lab blend the member reads the module's input / output faces, so
//!   the mask follows the input L (never the image coordinates): a low-L
//!   column keeps the module input, a high-L column keeps the module output,
//!   and the feather between them is strictly partial.
//!
//! The head module of a one-node chain receives the caller's colorspace as
//! is (`negotiate` inserts conversions only *between* nodes), which is what
//! lets a `Lab` image feed a `Lab` module directly; the display-module gates
//! in `curves_engine_gate.rs` rely on the same convention.
//!
//! Module ids are read from the display crate's descriptor table (the
//! `check-no-iop-names` rule forbids naming modules under this crate), so the
//! tests find them by their order priority.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: small exact extents, and panics are asserts.
#![allow(clippy::cast_precision_loss, clippy::panic)]

use std::collections::HashMap;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind};
use lightamer_pipeline::{Pipe, PipeNode, RenderError, RenderRequest, SharedModule};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;
use serde_json::{Map, Value};

/// The implemented display module at this order priority.
fn display_module(priority: f32) -> String {
    lightamer_iop_display::MODULES
        .iter()
        .find(|desc| {
            (desc.order.raw.priority - priority).abs() < f32::EPSILON
                && lightamer_iop_display::lookup_implemented(desc.id).is_some()
        })
        .expect("implemented module at order")
        .id
        .to_owned()
}

fn node(
    id: &str,
    params: Map<String, Value>,
    blend: Option<lightamer_blend::BlendSettings>,
) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params,
        blend,
    }
}

fn lookup(ids: &[&str]) -> HashMap<String, SharedModule> {
    let mut map = HashMap::new();
    for id in ids {
        map.insert(
            (*id).to_owned(),
            lightamer_iop_display::lookup_implemented(id).expect("implemented module"),
        );
    }
    map
}

fn render(
    nodes: &[PipeNode],
    lookup: &HashMap<String, SharedModule>,
    input: &Frame,
    image: &ImageInfo,
) -> Result<Frame, RenderError> {
    let width = i32::try_from(image.width).expect("small frame");
    let height = i32::try_from(image.height).expect("small frame");
    let final_out = GeomRoi::new(0, 0, width, height, 1.0).unwrap();
    let no_cancel = || false;
    let request = RenderRequest {
        nodes,
        lookup,
        image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &no_cancel,
    };
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 1 << 30, 0);
    let out = pipe.render(&request)?;
    let frame = out.frame();
    Ok(Frame::from_parts(frame.as_slice().to_vec(), frame.extent(), frame.format()).unwrap())
}

/// One parametric member: `blendif` bit 0 (Lab L input), the given input
/// range, every other channel at the module default `{0, 0, 1, 1}`.
fn parametric_member(input_range: [f32; 4]) -> lightamer_blend::MaskShapeSettings {
    let mut parameters = [0.0f32; 64];
    for channel in parameters.as_chunks_mut::<4>().0 {
        *channel = [0.0, 0.0, 1.0, 1.0];
    }
    parameters[0..4].copy_from_slice(&input_range);
    lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Parametric(lightamer_blend::mask::ParametricShape {
            blendif: 1,
            parameters,
            boost: [0.0; 16],
            colorspace: lightamer_blend::mask::ParametricColorspace::Lab,
            channel: 0,
            in_out: 0,
            disabled: 0,
        }),
        opacity: 1.0,
        invert: false,
    }
}

fn circle_member() -> lightamer_blend::MaskShapeSettings {
    lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Circle(lightamer_blend::mask::CircleShape {
            center: [0.5, 0.5],
            radius: 0.3,
            border: 0.1,
        }),
        opacity: 1.0,
        invert: false,
    }
}

/// The strong test curve: L `(0,0) (0.35,0.1) (0.7,0.35) (1,1)`, a/b
/// identity, monotone Hermite, RGB-linked, average preservation. Unlike the
/// gate curve it moves the upper midtones by tens of L units, so a mask that
/// silently vanished cannot pass the equality checks below.
fn tonecurve_params() -> Map<String, Value> {
    fn curve(nodes: &[[f64; 2]]) -> Value {
        let flat: Vec<Value> = nodes
            .iter()
            .flat_map(|pair| [Value::from(pair[0]), Value::from(pair[1])])
            .collect();
        json!({"type": "floats", "value": flat})
    }
    Map::from_iter([
        (
            "curve_nodes_l".to_owned(),
            curve(&[[0.0, 0.0], [0.35, 0.1], [0.7, 0.35], [1.0, 1.0]]),
        ),
        (
            "curve_nodes_a".to_owned(),
            curve(&[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]),
        ),
        (
            "curve_nodes_b".to_owned(),
            curve(&[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]),
        ),
        (
            "curve_type_l".to_owned(),
            json!({"type": "int", "value": 2}),
        ),
        (
            "curve_type_a".to_owned(),
            json!({"type": "int", "value": 2}),
        ),
        (
            "curve_type_b".to_owned(),
            json!({"type": "int", "value": 2}),
        ),
        (
            "tonecurve_autoscale".to_owned(),
            json!({"type": "int", "value": 3}),
        ),
        ("unbound_ab".to_owned(), json!({"type": "int", "value": 1})),
        (
            "preserve_colors".to_owned(),
            json!({"type": "int", "value": 3}),
        ),
    ])
}

/// A 16x8 Lab frame whose L runs with x (`L = (x + 0.5) * 100 / 16`), a/b
/// neutral, alpha one.
fn lab_gradient() -> (Vec<f32>, Frame) {
    let (width, height) = (16u32, 8u32);
    let mut pixels = vec![0.0f32; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            pixels[at] = (x as f32 + 0.5) * 100.0 / width as f32;
            pixels[at + 3] = 1.0;
        }
    }
    let frame = Frame::from_parts(
        pixels.clone(),
        FrameExtent::new(0, 0, width, height),
        PixelFormat::RgbaF32Premul,
    )
    .unwrap();
    (pixels, frame)
}

#[test]
fn parametric_member_refuses_a_non_lab_blend() {
    let rgb = display_module(21.0);
    let image = ImageInfo::new(16, 8, ColorSpace::Rgb);
    let input = Frame::from_parts(
        vec![0.25f32; 16 * 8 * 4],
        FrameExtent::new(0, 0, 16, 8),
        PixelFormat::RgbaF32Premul,
    )
    .unwrap();
    let lookup = lookup(&[&rgb]);
    let spec = lightamer_blend::MaskSpec::new(vec![parametric_member([0.2, 0.4, 0.6, 0.8])]);
    let masked = node(
        &rgb,
        Map::new(),
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        }),
    );
    let err = render(&[masked], &lookup, &input, &image).unwrap_err();
    match err {
        RenderError::Frame { detail } => {
            assert!(
                detail.contains(&rgb) && detail.contains("parametric") && detail.contains("Lab"),
                "refusal names the node and the reason: {detail}"
            );
        }
        other => panic!("expected a typed frame refusal, got {other:?}"),
    }

    // Positive control: the same chain with a drawn member renders.
    let spec = lightamer_blend::MaskSpec::new(vec![circle_member()]);
    let shaped = node(
        &rgb,
        Map::new(),
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        }),
    );
    let out = render(&[shaped], &lookup, &input, &image).expect("drawn member renders");
    assert_eq!(out.extent(), FrameExtent::new(0, 0, 16, 8));
}

#[test]
fn parametric_member_blends_through_the_lab_guides() {
    let lab = display_module(48.0);
    let image = ImageInfo::new(16, 8, ColorSpace::Lab);
    let (input_pixels, input) = lab_gradient();
    let lookup = lookup(&[&lab]);
    let spec = lightamer_blend::MaskSpec::new(vec![parametric_member([0.4, 0.6, 1.0, 1.0])]);
    let params = tonecurve_params();
    let masked = node(
        &lab,
        params.clone(),
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        }),
    );
    let unblended = node(&lab, params, None);
    let masked = render(&[masked], &lookup, &input, &image).expect("masked render");
    let unblended = render(&[unblended], &lookup, &input, &image).expect("unblended render");

    let at = |x: usize| x * 4; // row 0, four lanes per pixel
    let lane = |frame: &Frame, x: usize, channel: usize| frame.as_slice()[at(x) + channel];
    // The blend row overwrites alpha with the mask value: a direct read of
    // the parametric plane, no colour arithmetic in the way. Upstream does
    // the same (`src/develop/blends/blendif_lab.c:392` writes
    // `local_opacity` into the fourth lane; `mix_lab_pixel` transcribes it).
    for x in 0..16 {
        let mask = lane(&masked, x, 3);
        if x <= 5 {
            assert_eq!(mask.to_bits(), 0.0f32.to_bits(), "column {x}: clear");
        } else if x >= 10 {
            assert_eq!(mask.to_bits(), 1.0f32.to_bits(), "column {x}: full");
        } else {
            assert!(
                mask > 0.0 && mask < 1.0,
                "column {x}: the feather must be partial, got {mask}"
            );
        }
    }
    // Clear columns keep the module input; full columns keep the module
    // output. The Lab blend round-trips both faces through its 1/100 scale,
    // so the comparison is near-bitwise, not exact.
    for x in 0..16 {
        for channel in 0..3 {
            let input_value = input_pixels[at(x) + channel];
            let output_value = lane(&unblended, x, channel);
            let got = lane(&masked, x, channel);
            if x <= 5 {
                assert!(
                    (got - input_value).abs() < 0.01,
                    "column {x} channel {channel}: want the module input {input_value}, got {got}"
                );
            } else if x >= 10 {
                assert!(
                    (got - output_value).abs() < 0.01,
                    "column {x} channel {channel}: want the module output {output_value}, got {got}"
                );
            }
        }
    }
    // The mask is what makes the difference: without it the curve moves both
    // bands, and the masked band that keeps the input would move too.
    for x in [0usize, 5, 10, 15] {
        let moved = (lane(&unblended, x, 0) - input_pixels[at(x)]).abs();
        assert!(
            moved > 1.0,
            "column {x}: the curve must move L for the mask to matter, moved {moved}"
        );
    }
}

#[test]
fn mixed_group_refuses_a_non_lab_blend() {
    let rgb = display_module(21.0);
    let image = ImageInfo::new(16, 8, ColorSpace::Rgb);
    let input = Frame::from_parts(
        vec![0.25f32; 16 * 8 * 4],
        FrameExtent::new(0, 0, 16, 8),
        PixelFormat::RgbaF32Premul,
    )
    .unwrap();
    let lookup = lookup(&[&rgb]);
    let spec = lightamer_blend::MaskSpec::new(vec![
        circle_member(),
        parametric_member([0.2, 0.4, 0.6, 0.8]),
    ]);
    let masked = node(
        &rgb,
        Map::new(),
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        }),
    );
    let err = render(&[masked], &lookup, &input, &image).unwrap_err();
    match err {
        RenderError::Frame { detail } => {
            assert!(
                detail.contains(&rgb) && detail.contains("parametric") && detail.contains("Lab"),
                "refusal names the node and the reason: {detail}"
            );
        }
        other => panic!("expected a typed frame refusal, got {other:?}"),
    }

    // Positive control: the same node with only the drawn member renders.
    let spec = lightamer_blend::MaskSpec::new(vec![circle_member()]);
    let shaped = node(
        &rgb,
        Map::new(),
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        }),
    );
    let out = render(&[shaped], &lookup, &input, &image).expect("drawn member renders");
    assert_eq!(out.extent(), FrameExtent::new(0, 0, 16, 8));
}

#[test]
fn mixed_group_blends_through_the_lab_guides() {
    use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
    let lab = display_module(48.0);
    let image = ImageInfo::new(16, 8, ColorSpace::Lab);
    let (_input_pixels, input) = lab_gradient();
    let lookup = lookup(&[&lab]);
    let params = tonecurve_params();
    // A circle whose center sits at row 24 of an 8-row frame: entirely
    // clear, so a maximum fold leaves the parametric plane untouched.
    let offscreen = || MaskShapeSettings {
        shape: Shape::Circle(CircleShape {
            center: [0.5, 3.0],
            radius: 0.2,
            border: 0.05,
        }),
        opacity: 1.0,
        invert: false,
    };
    let blend = |spec: lightamer_blend::MaskSpec| {
        Some(lightamer_blend::BlendSettings {
            opacity: 100.0,
            mode: lightamer_blend::BlendMode::Normal2,
            mask: Some(spec),
        })
    };
    // The circle alone must be clear across the whole frame, or the fold
    // below would not prove the guides reach the parametric member.
    let circle_only = node(
        &lab,
        params.clone(),
        blend(lightamer_blend::MaskSpec::new(vec![offscreen()])),
    );
    let circle_out = render(&[circle_only], &lookup, &input, &image).expect("circle render");
    for alpha in circle_out.as_slice().iter().skip(3).step_by(4) {
        assert_eq!(
            alpha.to_bits(),
            0.0f32.to_bits(),
            "the circle is off the frame"
        );
    }
    let range = [0.4, 0.6, 1.0, 1.0];
    let mixed = node(
        &lab,
        params.clone(),
        blend(lightamer_blend::MaskSpec::new(vec![
            offscreen(),
            parametric_member(range),
        ])),
    );
    let mixed_out = render(&[mixed], &lookup, &input, &image).expect("mixed render");
    let pure = node(
        &lab,
        params,
        blend(lightamer_blend::MaskSpec::new(vec![parametric_member(
            range,
        )])),
    );
    let pure_out = render(&[pure], &lookup, &input, &image).expect("parametric render");
    // The maximum fold of a clear circle and the parametric plane is the
    // parametric plane itself.
    for (mixed, pure) in mixed_out.as_slice().iter().zip(pure_out.as_slice()) {
        assert_eq!(mixed.to_bits(), pure.to_bits());
    }
    let lane = |frame: &Frame, x: usize| frame.as_slice()[x * 4 + 3];
    for x in 0..16 {
        let mask = lane(&mixed_out, x);
        if x <= 5 {
            assert_eq!(mask.to_bits(), 0.0f32.to_bits(), "column {x}: clear");
        } else if x >= 10 {
            assert_eq!(mask.to_bits(), 1.0f32.to_bits(), "column {x}: full");
        } else {
            assert!(
                mask > 0.0 && mask < 1.0,
                "column {x}: the feather must be partial, got {mask}"
            );
        }
    }
}
