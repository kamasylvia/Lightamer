// SPDX-License-Identifier: GPL-3.0-or-later
//! Exposure full-frame timing probes (ignored by default).
//!
//! Run on a quiet machine with a release build:
//! `LIGHTAMER_PERF_PROBE=1 cargo test --release -p lightamer-iop-display \
//!   --test exposure_perf -- --ignored --nocapture`
//!
//! Manual times the pointwise process over one 61 MP RGBA frame; deflicker
//! times the whole-mosaic histogram prep plus the process. Peak RSS comes
//! from wrapping the run in `/usr/bin/time -l` (the test reports the
//! buffers it holds).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::time::Instant;

use lightamer_iop_traits::{PipeKind, PipeState, Plane, PlaneMut, Roi, SensorLevels};
use lightamer_raster::FrameExtent;
use lightamer_testkit::RawSample;
use serde_json::json;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const RUNS: usize = 3;

fn gated() -> bool {
    if std::env::var("LIGHTAMER_PERF_PROBE").ok().as_deref() != Some("1") {
        eprintln!("perf: set LIGHTAMER_PERF_PROBE=1 to run");
        return false;
    }
    true
}

fn params(cells: &serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    cells.as_object().expect("object").clone()
}

fn report(name: &str, width: u32, height: u32, times: &mut [std::time::Duration]) {
    times.sort();
    let median = times[times.len() / 2];
    let megapixels = f64::from(width) * f64::from(height) / 1.0e6;
    eprintln!(
        "perf: {name} {width}x{height} ({megapixels:.1} MP) median {:.1} ms = {:.3} ms/MP, threads {}",
        median.as_secs_f64() * 1e3,
        median.as_secs_f64() * 1e3 / megapixels,
        rayon::current_num_threads()
    );
}

#[test]
#[ignore = "perf probe: release build, LIGHTAMER_PERF_PROBE=1"]
fn exposure_manual_full_frame_timing() {
    if !gated() {
        return;
    }
    let Some(sample) = RawSample::open(SAMPLE) else {
        eprintln!("perf: missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        eprintln!("perf: no pipe facts for {SAMPLE}");
        return;
    };
    let (width, height) = sample.size();
    let extent = FrameExtent::new(0, 0, width, height);
    let (frame, _) = sample.region(extent).expect("full-frame region");
    let mono = frame.as_slice();
    let pixels = mono.len();
    let mut input = Vec::with_capacity(pixels * 4);
    for &v in mono {
        input.extend_from_slice(&[v, v * 0.9, v * 0.8, 1.0]);
    }
    drop(frame);
    let mut output = vec![0.0f32; pixels * 4];
    let module = lightamer_iop_display::lookup_implemented("exposure").expect("implemented");
    let ours = params(&json!({
        "mode": {"type": "enum", "value": "manual"},
        "black": {"type": "float", "value": 0.0},
        "exposure": {"type": "float", "value": 0.7},
    }));
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&ours, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let w = i32::try_from(width).expect("width");
    let h = i32::try_from(height).expect("height");
    let roi = Roi::new(0, 0, w, h, 1.0);
    let stride = usize::try_from(width).expect("width") * 4;
    let mut times = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let plane = Plane::from_slice(&input, width, height, stride).expect("input");
        let mut out_plane =
            PlaneMut::from_slice(&mut output, width, height, stride).expect("output");
        let mut state = PipeState::from_image(&image);
        let started = Instant::now();
        module
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        let elapsed = started.elapsed();
        times.push(elapsed);
        eprintln!(
            "perf: manual run {run}: {:.1} ms",
            elapsed.as_secs_f64() * 1e3
        );
    }
    report("manual", width, height, &mut times);
    eprintln!(
        "perf: buffers input {:.1} MB + output {:.1} MB",
        (input.len() * 4) as f64 / 1.0e6,
        (output.len() * 4) as f64 / 1.0e6
    );
    assert!(output.iter().all(|v| v.is_finite()));
}

#[test]
#[ignore = "perf probe: release build, LIGHTAMER_PERF_PROBE=1"]
fn exposure_deflicker_full_frame_timing() {
    if !gated() {
        return;
    }
    let Some(sample) = RawSample::open(SAMPLE) else {
        eprintln!("perf: missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        eprintln!("perf: no pipe facts for {SAMPLE}");
        return;
    };
    let raw = image.raw.expect("mosaic facts");
    let (width, height) = sample.size();
    let extent = FrameExtent::new(0, 0, width, height);
    let (frame, _) = sample.region(extent).expect("full-frame region");
    let mono = frame.as_slice();
    let pixels = mono.len();
    let mut input = Vec::with_capacity(pixels * 4);
    for &v in mono {
        input.extend_from_slice(&[v, v * 0.9, v * 0.8, 1.0]);
    }
    let mut output = vec![0.0f32; pixels * 4];
    let module = lightamer_iop_display::lookup_implemented("exposure").expect("implemented");
    let ours = params(&json!({
        "mode": {"type": "enum", "value": "automatic"},
        "deflicker_percentile": {"type": "float", "value": 50.0},
        "deflicker_target_level": {"type": "float", "value": -4.0},
    }));
    let w = i32::try_from(width).expect("width");
    let h = i32::try_from(height).expect("height");
    let roi = Roi::new(0, 0, w, h, 1.0);
    let stride = usize::try_from(width).expect("width") * 4;
    let mono_stride = usize::try_from(width).expect("width");
    let mut prep_times = Vec::with_capacity(RUNS);
    let mut total_times = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let mut commit_state = PipeState::from_image(&image);
        let data = module
            .commit(&ours, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let mut state = PipeState::from_image(&image);
        let blacks = raw.black;
        let mean = (((blacks[0] + blacks[1] + blacks[2] + blacks[3]) + 2) / 4) as u16;
        state.sensor_levels = Some(SensorLevels {
            black: mean,
            white: raw.white as u16,
        });
        let full = Plane::from_slice_channels(mono, width, height, mono_stride, 1).expect("stats");
        let prep_started = Instant::now();
        module
            .prepare_full_stats(&data, &full, &image, &state)
            .expect("prepare");
        let prep = prep_started.elapsed();
        let plane = Plane::from_slice(&input, width, height, stride).expect("input");
        let mut out_plane =
            PlaneMut::from_slice(&mut output, width, height, stride).expect("output");
        module
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        let total = prep_started.elapsed();
        prep_times.push(prep);
        total_times.push(total);
        eprintln!(
            "perf: deflicker run {run}: prep {:.1} ms + process {:.1} ms",
            prep.as_secs_f64() * 1e3,
            total.saturating_sub(prep).as_secs_f64() * 1e3
        );
    }
    report("deflicker-prep", width, height, &mut prep_times);
    report("deflicker-total", width, height, &mut total_times);
    eprintln!(
        "perf: buffers mosaic {:.1} MB + input {:.1} MB + output {:.1} MB",
        (mono.len() * 4) as f64 / 1.0e6,
        (input.len() * 4) as f64 / 1.0e6,
        (output.len() * 4) as f64 / 1.0e6
    );
    assert!(output.iter().all(|v| v.is_finite()));
}
