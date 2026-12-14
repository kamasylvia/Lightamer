// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawn-mask point transform chain through real geometry modules
//! (B14-3a-1): a hand-walked chain arithmetic pin, a crop pair whose output
//! must match the uncropped render, a flip pair whose output must match a
//! mirrored replay, and one identity-space control per pair that proves the
//! chain is what the render sees.
//!
//! Every compare is bitwise (`to_bits`); the crop pair's task bound of 1e-5
//! measures exactly 0 because a 4-aligned crop origin puts the masked
//! lattice on the same input samples as the uncropped render.

#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use std::sync::Arc;

use lightamer_blend::mask::{
    CircleShape, IdentitySpace, MaskShapeSettings, MaskSpace, MaskSpec, RoiGeometry, Shape,
    rasterize,
};
use lightamer_blend::{BlendMode, BlendSettings, blend_masked_rgb_mode};
use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_display::modules::exposure::ExposureModule;
use lightamer_iop_geom::modules::crop::CropModule;
use lightamer_iop_geom::modules::flip::FlipModule;
use lightamer_iop_traits::{ColorSpace, ImageInfo, IopModule, PipeKind, PipeState};
use lightamer_pipeline::chain::{ModuleLookup, PipeNode, build_chain, dimensions};
use lightamer_pipeline::{ChainSpace, Pipe, RenderRequest, SharedModule};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::{Map, json};

const WIDTH: u32 = 64;
const HEIGHT: u32 = 48;
const GIB: u64 = 1024 * 1024 * 1024;
/// `crop` origin at 0.25 of the frame: (16, 12) on 64x48, four-aligned.
const CROP_X: i32 = 16;
const CROP_Y: i32 = 12;
const CROP_W: i32 = 32;
const CROP_H: i32 = 24;

fn image() -> ImageInfo {
    ImageInfo::new(WIDTH, HEIGHT, ColorSpace::Rgb)
}

fn geom(x: i32, y: i32, w: i32, h: i32) -> GeomRoi {
    GeomRoi::new(x, y, w, h, 1.0).unwrap()
}

fn frame() -> GeomRoi {
    geom(0, 0, WIDTH.cast_signed(), HEIGHT.cast_signed())
}

fn pattern_frame() -> Frame {
    let len = (WIDTH * HEIGHT * 4) as usize;
    let buf: Vec<f32> = (0..len).map(|i| i as f32 * 0.125 - 3.0).collect();
    Frame::from_parts(
        buf,
        FrameExtent::new(0, 0, WIDTH, HEIGHT),
        PixelFormat::RgbaF32Premul,
    )
    .unwrap()
}

fn lookup() -> impl ModuleLookup {
    let exposure: SharedModule = Arc::new(ExposureModule);
    let crop: SharedModule = Arc::new(CropModule);
    let flip: SharedModule = Arc::new(FlipModule);
    // Ids come from the descriptors: the static name check treats a bare
    // module-name literal in this crate as an IOP-name leak.
    let exposure_id = exposure.desc().id;
    let crop_id = crop.desc().id;
    let flip_id = flip.desc().id;
    move |id: &str| {
        if id == exposure_id {
            Some(Arc::clone(&exposure))
        } else if id == crop_id {
            Some(Arc::clone(&crop))
        } else if id == flip_id {
            Some(Arc::clone(&flip))
        } else {
            None
        }
    }
}

fn crop_node(cx: f64, cy: f64, cw: f64, ch: f64) -> PipeNode {
    let mut params = Map::new();
    params.insert("cx".to_owned(), json!({"type": "float", "value": cx}));
    params.insert("cy".to_owned(), json!({"type": "float", "value": cy}));
    params.insert("cw".to_owned(), json!({"type": "float", "value": cw}));
    params.insert("ch".to_owned(), json!({"type": "float", "value": ch}));
    params.insert("ratio_n".to_owned(), json!({"type": "int", "value": 0}));
    params.insert("ratio_d".to_owned(), json!({"type": "int", "value": 1}));
    PipeNode {
        id: CropModule.desc().id.to_owned(),
        multi: 0,
        params,
        blend: None,
    }
}

fn flip_node(orientation: i64) -> PipeNode {
    let mut params = Map::new();
    params.insert(
        "orientation".to_owned(),
        json!({"type": "int", "value": orientation}),
    );
    PipeNode {
        id: FlipModule.desc().id.to_owned(),
        multi: 0,
        params,
        blend: None,
    }
}

fn circle_spec(center: [f32; 2], radius: f32, border: f32) -> MaskSpec {
    MaskSpec::new(vec![MaskShapeSettings {
        shape: Shape::Circle(CircleShape {
            center,
            radius,
            border,
        }),
        opacity: 1.0,
        invert: false,
    }])
}

/// The module's own gain cell name: the third descriptor field (`mode`,
/// `black`, then the gain). A bare literal would read as a module-name leak
/// to `check-no-iop-names`.
fn gain_param_name() -> String {
    ExposureModule
        .desc()
        .params
        .fields
        .and_then(|fields| fields.get(2))
        .expect("exposure declares its gain cell third")
        .name
        .to_owned()
}

/// The masked node: exposure at +2 EV, manual mode (no deflicker), with the
/// given drawn mask. Exposure is pointwise, so its output commutes with the
/// flips and translations the chain applies around it.
fn exposure_node(mask: Option<MaskSpec>) -> PipeNode {
    let mut params = Map::new();
    params.insert(
        "mode".to_owned(),
        json!({"type": "enum", "value": "manual"}),
    );
    params.insert(gain_param_name(), json!({"type": "float", "value": 2.0}));
    let blend = mask.map(|mask| {
        let mut blend = BlendSettings::checked(100.0).unwrap();
        blend.mask = Some(mask);
        blend
    });
    PipeNode {
        id: ExposureModule.desc().id.to_owned(),
        multi: 0,
        params,
        blend,
    }
}

fn render(
    nodes: &[PipeNode],
    input: &Frame,
    final_out: GeomRoi,
    budget: u64,
) -> (Vec<f32>, FrameExtent) {
    let lookup = lookup();
    let image = image();
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, budget, 0);
    let cancel = || false;
    let request = RenderRequest {
        nodes,
        lookup: &lookup,
        image: &image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let out = pipe.render(&request).unwrap();
    let extent = out.frame().extent();
    (out.frame().as_slice().to_vec(), extent)
}

/// The hand-derived flip space at full resolution: `x -> (width - 1) - x`
/// (the mirror axis `_mirror` places at `buf_in.width - 1` when
/// `scale == 1.0`, `flip.c:258-260`). The test owns this expectation; the
/// render under test builds its own chain space.
struct MirrorX {
    width: f32,
}

impl MaskSpace for MirrorX {
    fn roi_to_input(&self, point: [f32; 2]) -> [f32; 2] {
        [self.width - 1.0 - point[0], point[1]]
    }

    fn input_to_roi(&self, point: [f32; 2]) -> [f32; 2] {
        [self.width - 1.0 - point[0], point[1]]
    }
}

/// Mirrors a whole RGBA plane horizontally (`x -> width - 1 - x`, the
/// mirrored read of `_gather`, `flip.c:264-290`).
fn mirror_plane(plane: &[f32]) -> Vec<f32> {
    let width = WIDTH as usize;
    let mut out = vec![0.0f32; plane.len()];
    for y in 0..HEIGHT as usize {
        for x in 0..width {
            let src = (y * width + width - 1 - x) * 4;
            let dst = (y * width + x) * 4;
            out[dst..dst + 4].copy_from_slice(&plane[src..src + 4]);
        }
    }
    out
}

/// Chain arithmetic: the masked node's backtransform runs first, the chain
/// head last, so [flip, crop] gives `(WIDTH - 1) - (x + CROP_X)` while the
/// forward walk is its exact inverse.
#[test]
fn chain_space_arithmetic_through_flip_and_crop() {
    let lookup = lookup();
    let image = image();
    let nodes = [
        flip_node(2),
        crop_node(0.25, 0.25, 0.75, 0.75),
        exposure_node(None),
    ];
    let chain = build_chain(
        &lookup,
        &nodes,
        &image,
        &mut PipeState::from_image(&image),
        PipeKind::Full,
    )
    .unwrap();
    let dims = dimensions(&chain, &frame()).unwrap();
    assert_eq!(dims.len(), 3);
    let space = ChainSpace::new(&chain, &dims, 0, 0);
    for (x, y) in [
        (0.0f32, 0.0f32),
        (7.0, 5.0),
        (31.0, 23.0),
        (63.0, 47.0),
        (16.5, 12.25),
    ] {
        let there = space.roi_to_input([x, y]);
        assert_eq!(there, [47.0 - x, y + 12.0], "backtransform ({x}, {y})");
        assert_eq!(space.input_to_roi(there), [x, y], "round trip ({x}, {y})");
    }
}

/// A crop ahead of the masked node: the cropped render must match the
/// uncropped render's same window, and the identity-space control must
/// differ loudly (otherwise the test could not see a broken chain).
#[test]
fn drawn_mask_tracks_a_crop() {
    let input = pattern_frame();
    let spec = circle_spec([0.5, 0.5], 0.15, 0.05);
    let (r0, r0_extent) = render(&[exposure_node(Some(spec.clone()))], &input, frame(), GIB);
    let (r1, r1_extent) = render(
        &[
            crop_node(0.25, 0.25, 0.75, 0.75),
            exposure_node(Some(spec.clone())),
        ],
        &input,
        geom(0, 0, CROP_W, CROP_H),
        GIB,
    );
    assert_eq!(
        (r1_extent.x, r1_extent.y, r1_extent.width, r1_extent.height),
        (0, 0, CROP_W as u32, CROP_H as u32)
    );
    assert_eq!((r0_extent.width, r0_extent.height), (WIDTH, HEIGHT));
    let mut max = 0.0f32;
    for y in 0..CROP_H as usize {
        for x in 0..CROP_W as usize {
            for channel in 0..4 {
                let a = r0[((y + CROP_Y as usize) * WIDTH as usize + (x + CROP_X as usize)) * 4
                    + channel];
                let b = r1[(y * CROP_W as usize + x) * 4 + channel];
                max = max.max((a - b).abs());
            }
        }
    }
    // The 4-aligned crop origin puts every masked lattice point on the same
    // input sample as the uncropped render, so the pair measures exactly 0;
    // 1e-5 is the task's bound, asserted as the measured bitwise 0.
    assert_eq!(
        max.to_bits(),
        0.0f32.to_bits(),
        "crop pair differs by {max}"
    );

    // Control: the same crop with the identity mask space leaves the mask at
    // region coordinates, where the circle's center never lands. A chain
    // that forgot its transform would match this, not R0.
    let (plain, _) = render(
        &[crop_node(0.25, 0.25, 0.75, 0.75), exposure_node(None)],
        &input,
        geom(0, 0, CROP_W, CROP_H),
        GIB,
    );
    let (face_in, _) = render(
        &[crop_node(0.25, 0.25, 0.75, 0.75)],
        &input,
        geom(0, 0, CROP_W, CROP_H),
        GIB,
    );
    let mut mask = vec![0.0f32; (CROP_W * CROP_H) as usize];
    let roi = RoiGeometry {
        x: 0,
        y: 0,
        width: CROP_W,
        height: CROP_H,
        scale: 1.0,
        image_width: WIDTH,
        image_height: HEIGHT,
    };
    rasterize(&spec, &roi, &IdentitySpace, &mut mask).unwrap();
    let mut control = plain;
    blend_masked_rgb_mode(&face_in, &mut control, 100.0, &mask, BlendMode::Normal2).unwrap();
    let mut control_max = 0.0f32;
    for y in 0..CROP_H as usize {
        for x in 0..CROP_W as usize {
            for channel in 0..4 {
                let a = r0[((y + CROP_Y as usize) * WIDTH as usize + (x + CROP_X as usize)) * 4
                    + channel];
                let b = control[(y * CROP_W as usize + x) * 4 + channel];
                control_max = control_max.max((a - b).abs());
            }
        }
    }
    assert!(
        control_max >= 0.05,
        "the identity control must differ; got {control_max}"
    );
}

/// A flip ahead of the masked node: the output must equal the mirrored
/// uncropped render, with the mask sampled at `(WIDTH - 1) - x` (the flip
/// hook's own coordinate). The replay is built from the test's mirror space,
/// so a render that dropped the chain would miss it.
#[test]
fn drawn_mask_follows_a_flip() {
    let input = pattern_frame();
    // Off the mirror axis (`WIDTH / 2`): a centered circle is mirror
    // symmetric, and then an identity-space render would match too.
    let spec = circle_spec([0.3, 0.5], 0.15, 0.05);
    let (r0, _) = render(&[exposure_node(Some(spec.clone()))], &input, frame(), GIB);
    let (r1, _) = render(
        &[flip_node(2), exposure_node(Some(spec.clone()))],
        &input,
        frame(),
        GIB,
    );
    let (r0_out, _) = render(&[exposure_node(None)], &input, frame(), GIB);
    let mut expected = mirror_plane(&r0_out);
    let mirrored_in = mirror_plane(input.as_slice());
    let mut mask = vec![0.0f32; (WIDTH * HEIGHT) as usize];
    let roi = RoiGeometry {
        x: 0,
        y: 0,
        width: WIDTH.cast_signed(),
        height: HEIGHT.cast_signed(),
        scale: 1.0,
        image_width: WIDTH,
        image_height: HEIGHT,
    };
    rasterize(
        &spec,
        &roi,
        &MirrorX {
            width: WIDTH as f32,
        },
        &mut mask,
    )
    .unwrap();
    blend_masked_rgb_mode(
        &mirrored_in,
        &mut expected,
        100.0,
        &mask,
        BlendMode::Normal2,
    )
    .unwrap();
    assert_eq!(r1.len(), expected.len());
    assert_eq!(r0.len(), expected.len());
    for (index, (a, b)) in r1.iter().zip(expected.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "flip pair differs at {index}");
    }

    // Control: the same flipped faces under an identity mask space sample
    // the shape at region coordinates instead of `WIDTH - x`. With the
    // circle off the mirror axis the two masks barely overlap, so a render
    // that dropped the chain would land here.
    let mut control = mirror_plane(&r0_out);
    let mut identity_mask = vec![0.0f32; (WIDTH * HEIGHT) as usize];
    rasterize(&spec, &roi, &IdentitySpace, &mut identity_mask).unwrap();
    blend_masked_rgb_mode(
        &mirrored_in,
        &mut control,
        100.0,
        &identity_mask,
        BlendMode::Normal2,
    )
    .unwrap();
    let mut control_max = 0.0f32;
    for (a, b) in r1.iter().zip(control.iter()) {
        control_max = control_max.max((a - b).abs());
    }
    assert!(
        control_max >= 0.05,
        "the flip identity control must differ; got {control_max}"
    );
}
