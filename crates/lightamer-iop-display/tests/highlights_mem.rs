// SPDX-License-Identifier: GPL-3.0-or-later
//! Memory footprint probes (ignored by default): the opposed leg over a
//! ~15 MP true-tile region and the laplacian/segments legs over a 2048px
//! square each, each treated as its own image, so `/usr/bin/time -l` can
//! read peak RSS against the declared tiling factors.
//!
//! Run alone and serially:
//! `/usr/bin/time -l cargo test -p lightamer-iop-display --test
//! highlights_mem -- --exact <name> --ignored --nocapture`.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation)]

use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_raster::FrameExtent;
use lightamer_testkit::{RawSample, skip};
use serde_json::json;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
// ~15 MP region (5000x3000).
const REGION_W: u32 = 5000;
const REGION_H: u32 = 3000;

#[test]
#[ignore = "15 MP serial memory probe; run alone under /usr/bin/time -l"]
fn opposed_15mp_probe() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let (width, height) = sample.size();
    assert!(
        width >= REGION_W && height >= REGION_H,
        "sample holds the 15 MP region"
    );
    let extent = FrameExtent::new(
        i32::try_from((width - REGION_W) / 2).expect("center x"),
        i32::try_from((height - REGION_H) / 2).expect("center y"),
        REGION_W,
        REGION_H,
    );
    let (frame, _) = sample.region(extent).expect("region converts");
    let tile = frame.as_slice().to_vec();
    // Tile-sized facts: the region runs as its own image.
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(REGION_W).expect("width fits");
    raw.p_height = i32::try_from(REGION_H).expect("height fits");
    let image = ImageInfo::new(REGION_W, REGION_H, ColorSpace::Raw).with_raw(raw);
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let params = json!({
        "mode": {"type": "int", "value": 5},
        "clip": {"type": "float", "value": 1.0},
    });
    let params = params.as_object().cloned().expect("object literal");
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let w = i32::try_from(REGION_W).expect("width fits");
    let h = i32::try_from(REGION_H).expect("height fits");
    let rin = Roi::new(0, 0, w, h, 1.0);
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; tile.len()];
    let input_plane = Plane::from_slice_channels(
        &tile,
        REGION_W,
        REGION_H,
        usize::try_from(REGION_W).expect("stride"),
        1,
    )
    .expect("input plane");
    let mut output_plane = PlaneMut::from_slice_channels(
        &mut output,
        REGION_W,
        REGION_H,
        usize::try_from(REGION_W).expect("stride"),
        1,
    )
    .expect("output plane");
    let mut state = PipeState::from_image(&image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("opposed runs over 15 MP");
    // Touch the output so the run cannot be optimized away; print a
    // checksum for the report.
    let mut acc = 0.0f64;
    for v in output.iter().step_by(997) {
        acc += f64::from(*v);
    }
    eprintln!(
        "opposed 15 MP probe: sampled sum={acc:.6e} pixels={}",
        output.len()
    );
}
#[test]
#[ignore = "4 MP serial memory probe; run alone under /usr/bin/time -l"]
fn laplacian_2048_probe() {
    const EDGE: u32 = 2048;
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let (width, height) = sample.size();
    assert!(
        width >= EDGE && height >= EDGE,
        "sample holds a 2048px square"
    );
    let extent = FrameExtent::new(
        i32::try_from((width - EDGE) / 2).expect("center x"),
        i32::try_from((height - EDGE) / 2).expect("center y"),
        EDGE,
        EDGE,
    );
    let (frame, _) = sample.region(extent).expect("region converts");
    let tile = frame.as_slice().to_vec();
    // Tile-sized facts: the region runs as its own image.
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(EDGE).expect("width fits");
    raw.p_height = i32::try_from(EDGE).expect("height fits");
    let image = ImageInfo::new(EDGE, EDGE, ColorSpace::Raw).with_raw(raw);
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    // Default laplacian tuning (30 iterations, diameter 6, no noise).
    let params = json!({
        "mode": {"type": "int", "value": 3},
        "clip": {"type": "float", "value": 1.0},
        "noise_level": {"type": "float", "value": 0.0},
        "iterations": {"type": "int", "value": 30},
        "scales": {"type": "int", "value": 6},
        "solid_color": {"type": "float", "value": 0.0},
    });
    let params = params.as_object().cloned().expect("object literal");
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let edge = i32::try_from(EDGE).expect("edge fits");
    let rin = Roi::new(0, 0, edge, edge, 1.0);
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; tile.len()];
    let stride = usize::try_from(EDGE).expect("stride");
    let input_plane =
        Plane::from_slice_channels(&tile, EDGE, EDGE, stride, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, EDGE, EDGE, stride, 1).expect("output plane");
    let mut state = PipeState::from_image(&image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("laplacian runs over 2048px");
    // Touch the output so the run cannot be optimized away; print a
    // checksum for the report.
    let mut acc = 0.0f64;
    for v in output.iter().step_by(997) {
        acc += f64::from(*v);
    }
    eprintln!(
        "laplacian 2048 probe: sampled sum={acc:.6e} pixels={}",
        output.len()
    );
}

/// Segments over a 2048px true-tile square at default params (no rebuild:
/// strength 0), as its own image. Run alone under `/usr/bin/time -l`.
#[test]
#[ignore = "4 MP serial memory probe; run alone under /usr/bin/time -l"]
fn segments_2048_probe() {
    const EDGE: u32 = 2048;
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let (width, height) = sample.size();
    assert!(
        width >= EDGE && height >= EDGE,
        "sample holds a 2048px square"
    );
    let extent = FrameExtent::new(
        i32::try_from((width - EDGE) / 2).expect("center x"),
        i32::try_from((height - EDGE) / 2).expect("center y"),
        EDGE,
        EDGE,
    );
    let (frame, _) = sample.region(extent).expect("region converts");
    let tile = frame.as_slice().to_vec();
    // Tile-sized facts: the region runs as its own image.
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(EDGE).expect("width fits");
    raw.p_height = i32::try_from(EDGE).expect("height fits");
    let image = ImageInfo::new(EDGE, EDGE, ColorSpace::Raw).with_raw(raw);
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    // Default segmentation (rebuild off at strength 0).
    let params = json!({
        "mode": {"type": "int", "value": 4},
        "clip": {"type": "float", "value": 1.0},
        "strength": {"type": "float", "value": 0.0},
        "noise_level": {"type": "float", "value": 0.0},
        "candidating": {"type": "float", "value": 0.4},
        "combine": {"type": "float", "value": 2.0},
        "recovery": {"type": "int", "value": 0},
    });
    let params = params.as_object().cloned().expect("object literal");
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let edge = i32::try_from(EDGE).expect("edge fits");
    let rin = Roi::new(0, 0, edge, edge, 1.0);
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; tile.len()];
    let stride = usize::try_from(EDGE).expect("stride");
    let input_plane =
        Plane::from_slice_channels(&tile, EDGE, EDGE, stride, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, EDGE, EDGE, stride, 1).expect("output plane");
    let mut state = PipeState::from_image(&image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("segments runs over 2048px");
    // Touch the output so the run cannot be optimized away; print a
    // checksum for the report.
    let mut acc = 0.0f64;
    for v in output.iter().step_by(997) {
        acc += f64::from(*v);
    }
    eprintln!(
        "segments 2048 probe: sampled sum={acc:.6e} pixels={}",
        output.len()
    );
}
