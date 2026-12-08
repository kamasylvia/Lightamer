// SPDX-License-Identifier: GPL-3.0-or-later
//! The B10-1 geometry chain gate: `ashift` (manual perspective) into `crop`
//! through the product `Pipe::render()` (scale 1.0).
//!
//! Two references, both verbatim:
//! 1. crop identity: the whole chain runs as one full-frame tile, so the
//!    oracle mini-pipe (`run_ashift_crop`) is compared bitwise.
//! 2. crop box 0.25: the product renders the final region as its own tile,
//!    so the reference is upstream's own tiled path (`ashift_process` with
//!    the `modify_roi_in` region, then crop's copy). Upstream's full-frame
//!    and tiled paths themselves differ at resampling-region edges (measured
//!    in this gate's design), so the pipeline must match the tiled one.
//!
//! Module ids are literals here: CLI tests sit outside
//! `check-no-iop-names` (the B9-2 precedent).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss, clippy::panic)] // Small exact extents; test-only panics.

use std::collections::HashMap;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_geom as geom;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind};
use lightamer_oracle::{AshiftParams, BufferType, CropParams, Facts, PipeType};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;

const WIDTH: i32 = 64;
const HEIGHT: i32 = 48;

fn ashift_params() -> AshiftParams {
    AshiftParams {
        rotation: 4.0,
        lensshift_v: 0.2,
        lensshift_h: 0.0,
        shear: 0.0,
        f_length: 28.0,
        crop_factor: 1.0,
        orthocorr: 100.0,
        aspect: 1.0,
        mode: 0,
        cl: 0.0,
        cr: 1.0,
        ct: 0.0,
        cb: 1.0,
    }
}

fn crop_identity() -> CropParams {
    CropParams {
        cx: 0.0,
        cy: 0.0,
        cw: 1.0,
        ch: 1.0,
        ratio_n: -1,
        ratio_d: -1,
    }
}

fn crop_quarter() -> CropParams {
    CropParams {
        cx: 0.25,
        cy: 0.25,
        cw: 0.75,
        ch: 0.75,
        ratio_n: -1,
        ratio_d: -1,
    }
}

fn nodes(crop: &CropParams) -> Vec<PipeNode> {
    nodes_with(crop, &ashift_params())
}

fn nodes_with(crop: &CropParams, a: &AshiftParams) -> Vec<PipeNode> {
    vec![
        PipeNode {
            id: "ashift".to_owned(),
            multi: 0,
            params: json!({
                "rotation": {"type": "float", "value": a.rotation},
                "lensshift_v": {"type": "float", "value": a.lensshift_v},
                "lensshift_h": {"type": "float", "value": a.lensshift_h},
                "shear": {"type": "float", "value": a.shear},
                "f_length": {"type": "float", "value": a.f_length},
                "crop_factor": {"type": "float", "value": a.crop_factor},
                "orthocorr": {"type": "float", "value": a.orthocorr},
                "aspect": {"type": "float", "value": a.aspect},
                "mode": {"type": "int", "value": a.mode},
                "cl": {"type": "float", "value": a.cl},
                "cr": {"type": "float", "value": a.cr},
                "ct": {"type": "float", "value": a.ct},
                "cb": {"type": "float", "value": a.cb},
            })
            .as_object()
            .expect("obj")
            .clone(),
            blend: None,
        },
        PipeNode {
            id: "crop".to_owned(),
            multi: 0,
            params: json!({
                "cx": {"type": "float", "value": crop.cx},
                "cy": {"type": "float", "value": crop.cy},
                "cw": {"type": "float", "value": crop.cw},
                "ch": {"type": "float", "value": crop.ch},
                "ratio_n": {"type": "int", "value": crop.ratio_n},
                "ratio_d": {"type": "int", "value": crop.ratio_d},
            })
            .as_object()
            .expect("obj")
            .clone(),
            blend: None,
        },
    ]
}

fn lookup() -> HashMap<String, lightamer_iop_traits::SharedModule> {
    HashMap::from([
        (
            "ashift".to_owned(),
            geom::lookup_implemented("ashift").expect("implemented"),
        ),
        (
            "crop".to_owned(),
            geom::lookup_implemented("crop").expect("implemented"),
        ),
    ])
}

/// Unique-lane RGBA pattern, 64x48.
fn pattern() -> Vec<f32> {
    let mut buf = vec![0.0f32; WIDTH as usize * HEIGHT as usize * 4];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = (i % 251) as f32 * 0.004 + (i / 251) as f32 * 0.0001;
    }
    buf
}

fn facts() -> Facts {
    Facts {
        width: WIDTH,
        height: HEIGHT,
        p_width: WIDTH,
        p_height: HEIGHT,
        crop: [0, 0, 0, 0],
        black: [0, 0, 0, 0],
        white: 16383,
        filters: 0,
        xtrans: [0; 36],
        flags: 0,
        buf_channels: 4,
        buf_datatype: BufferType::Float,
        id: 1,
    }
}

fn full_roi() -> lightamer_oracle::Roi {
    lightamer_oracle::Roi {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
        scale: 1.0,
    }
}

/// The oracle sizing chain: ashift, then crop. Returns the absolute regions.
fn oracle_regions(crop: &CropParams) -> (lightamer_oracle::Roi, lightamer_oracle::Roi) {
    let full = full_roi();
    let (ashift_out, enabled) =
        lightamer_oracle::ashift_roi_map(&ashift_params(), full, full, true, full)
            .expect("oracle ashift roi_out");
    assert!(enabled, "the test params keep the module enabled");
    let crop_out = lightamer_oracle::crop_roi_map(
        &crop_params(crop),
        PipeType::Full,
        WIDTH,
        HEIGHT,
        ashift_out,
        ashift_out,
        true,
        ashift_out,
    )
    .expect("oracle crop roi_out");
    (ashift_out, crop_out)
}

fn crop_params(crop: &CropParams) -> CropParams {
    *crop
}

fn assert_bitwise(got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len(), "lane count");
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "lane {i}");
    }
}

fn render(buf: &[f32], crop: &CropParams, final_out: GeomRoi) -> Vec<f32> {
    render_with(buf, &nodes(crop), final_out)
}

fn render_with(buf: &[f32], nodes: &[PipeNode], final_out: GeomRoi) -> Vec<f32> {
    let image = ImageInfo::new(WIDTH as u32, HEIGHT as u32, ColorSpace::Rgb);
    let lookup = lookup();
    let input = Frame::from_parts(
        buf.to_vec(),
        FrameExtent::new(0, 0, WIDTH as u32, HEIGHT as u32),
        PixelFormat::RgbaF32Premul,
    )
    .expect("frame");
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
    let no_cancel = || false;
    let request = RenderRequest {
        nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 11,
        process: 1,
        final_out,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request).expect("chain renders");
    for node in pipe.last_trace() {
        assert!(
            node.notices.is_empty(),
            "node {} bypassed: {:?}",
            node.id,
            node.notices
        );
    }
    out.frame().as_slice().to_vec()
}

#[test]
fn identity_crop_chain_matches_oracle_full() {
    let buf = pattern();
    let crop = crop_identity();
    let (ashift_out, crop_out) = oracle_regions(&crop);
    let (want, _) = lightamer_oracle::run_ashift_crop(
        &facts(),
        &ashift_params(),
        &crop,
        &buf,
        full_roi(),
        crop_out,
    )
    .expect("oracle chain runs");
    assert_eq!(
        want.len(),
        crop_out.width as usize * crop_out.height as usize * 4
    );
    let final_out = GeomRoi::new(0, 0, ashift_out.width, ashift_out.height, 1.0).expect("final");
    let got = render(&buf, &crop, final_out);
    assert_eq!(
        got.len(),
        ashift_out.width as usize * ashift_out.height as usize * 4
    );
    assert_bitwise(&got, &want);
}

/// Upstream's tiled reference for a final region `region` (absolute in the
/// crop output's coordinates): ashift over its `modify_roi_in` region, then
/// crop's 1:1 copy (which leaves the buffer unchanged).
fn oracle_tiled(buf: &[f32], crop: &CropParams, region: lightamer_oracle::Roi) -> Vec<f32> {
    let full = full_roi();
    let (ashift_out, _) = oracle_regions(crop);
    let (rin, _) =
        lightamer_oracle::ashift_roi_map(&ashift_params(), full, ashift_out, false, region)
            .expect("oracle roi_in");
    let mut sub = vec![0.0f32; rin.width as usize * rin.height as usize * 4];
    for y in 0..rin.height as usize {
        let src = ((rin.y as usize + y) * WIDTH as usize + rin.x as usize) * 4;
        let dst = y * rin.width as usize * 4;
        sub[dst..dst + rin.width as usize * 4]
            .copy_from_slice(&buf[src..src + rin.width as usize * 4]);
    }
    lightamer_oracle::ashift_process(&ashift_params(), full, ashift_out, rin, region, &sub)
        .expect("oracle tiled ashift")
}

#[test]
fn quarter_crop_chain_matches_oracle_tiled_regions() {
    let buf = pattern();
    let crop = crop_quarter();
    let (_, crop_out) = oracle_regions(&crop);
    // Full local output: the whole crop region as one tile.
    let want = oracle_tiled(&buf, &crop, crop_out);
    let final_out = GeomRoi::new(0, 0, crop_out.width, crop_out.height, 1.0).expect("final");
    let got = render(&buf, &crop, final_out);
    assert_eq!(got.len(), want.len());
    assert_bitwise(&got, &want);

    // Interior sub-window: the local rect maps to an absolute crop region.
    let local = GeomRoi::new(4, 6, 16, 12, 1.0).expect("sub");
    let absolute = lightamer_oracle::Roi {
        x: crop_out.x + local.x,
        y: crop_out.y + local.y,
        width: local.width,
        height: local.height,
        scale: 1.0,
    };
    let want = oracle_tiled(&buf, &crop, absolute);
    let got = render(&buf, &crop, local);
    assert_eq!(got.len(), 16 * 12 * 4);
    assert_bitwise(&got, &want);
}

fn neutral_ashift() -> AshiftParams {
    AshiftParams {
        rotation: 0.0,
        lensshift_v: 0.0,
        lensshift_h: 0.0,
        shear: 0.0,
        f_length: 28.0,
        crop_factor: 1.0,
        orthocorr: 100.0,
        aspect: 1.0,
        mode: 0,
        cl: 0.0,
        cr: 1.0,
        ct: 0.0,
        cb: 1.0,
    }
}

#[test]
fn streaming_probe_refuses_non_neutral_and_admits_neutral() {
    use lightamer_pipeline::{RenderError, StreamRefusal};
    let buf = pattern();
    let image = ImageInfo::new(WIDTH as u32, HEIGHT as u32, ColorSpace::Rgb);
    let input = Frame::from_parts(
        buf.clone(),
        FrameExtent::new(0, 0, WIDTH as u32, HEIGHT as u32),
        PixelFormat::RgbaF32Premul,
    )
    .expect("frame");
    let crop = crop_quarter();
    let (ashift_out, _) = oracle_regions(&crop);
    let final_out = GeomRoi::new(0, 0, ashift_out.width, ashift_out.height, 1.0).expect("final");
    let no_cancel = || false;

    let run = |nodes: &[PipeNode], final_out: GeomRoi| {
        let lookup = lookup();
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
        let request = RenderRequest {
            nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 12,
            process: 1,
            final_out,
            cancel: &no_cancel,
        };
        pipe.render_stream(&request, |_| Ok(()))
    };

    let non_neutral = nodes_with(&crop, &ashift_params());
    match run(&non_neutral, final_out) {
        Err(RenderError::StreamRefused { id, reason }) => {
            assert_eq!(id, "ashift");
            assert!(
                matches!(reason, StreamRefusal::GeometryChange { .. }),
                "expected a geometry refusal, got {reason:?}"
            );
        }
        other => panic!("non-neutral ashift must refuse streaming, got {other:?}"),
    }
    // Neutral parameters make the probe an identity, so the stream admits.
    let all = nodes_with(&crop, &neutral_ashift());
    let just_ashift = &all[..1];
    let identity_out = GeomRoi::new(0, 0, WIDTH, HEIGHT, 1.0).expect("identity");
    run(just_ashift, identity_out).expect("neutral ashift streams");
}
