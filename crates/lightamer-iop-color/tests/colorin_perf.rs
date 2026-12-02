// SPDX-License-Identifier: GPL-3.0-or-later
//! colorin full-frame timing probe (ignored by default).
//!
//! Run on a quiet machine with a release build:
//! `LIGHTAMER_PERF_PROBE=1 cargo test --release -p lightamer-iop-color \
//!   --test colorin_perf -- --ignored --nocapture`
//!
//! The pipe is pointwise, so one 61 MP frame is the honest measurement:
//! commit once, then process the whole frame three times. Peak RSS comes
//! from wrapping the run in `/usr/bin/time -l` (the test reports the
//! buffers it holds).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::time::Instant;

use lightamer_iop_traits::{PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_raster::FrameExtent;
use lightamer_testkit::RawSample;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const RUNS: usize = 3;

#[test]
#[ignore = "perf probe: release build, LIGHTAMER_PERF_PROBE=1"]
fn colorin_full_frame_timing() {
    if std::env::var("LIGHTAMER_PERF_PROBE").ok().as_deref() != Some("1") {
        eprintln!("perf: set LIGHTAMER_PERF_PROBE=1 to run");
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
    let module = lightamer_iop_color::lookup_implemented("colorin").expect("implemented");
    let params = serde_json::Map::new();
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let w = i32::try_from(width).expect("width");
    let h = i32::try_from(height).expect("height");
    let roi = Roi::new(0, 0, w, h, 1.0);
    let stride = usize::try_from(width).expect("width") * 4;
    let megapixels = f64::from(width) * f64::from(height) / 1.0e6;
    let threads = rayon::current_num_threads();
    let mut times = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let plane = Plane::from_slice_channels(&input, width, height, stride, 4).expect("input");
        let mut out_plane =
            PlaneMut::from_slice_channels(&mut output, width, height, stride, 4).expect("output");
        let mut state = PipeState::from_image(&image);
        let started = Instant::now();
        module
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        let elapsed = started.elapsed();
        times.push(elapsed);
        eprintln!(
            "perf: run {run}: {:.1} ms ({:.2} ms/MP)",
            elapsed.as_secs_f64() * 1e3,
            elapsed.as_secs_f64() * 1e3 / megapixels
        );
    }
    times.sort();
    let median = times[times.len() / 2];
    eprintln!(
        "perf: {width}x{height} ({megapixels:.1} MP) median {:.1} ms = {:.2} ms/MP, threads {threads}",
        median.as_secs_f64() * 1e3,
        median.as_secs_f64() * 1e3 / megapixels
    );
    eprintln!(
        "perf: buffers input {:.1} MB + output {:.1} MB + mosaic {:.1} MB",
        (input.len() * 4) as f64 / 1.0e6,
        (output.len() * 4) as f64 / 1.0e6,
        (pixels * 4) as f64 / 1.0e6
    );
    assert!(output.iter().all(|v| v.is_finite()));
}
