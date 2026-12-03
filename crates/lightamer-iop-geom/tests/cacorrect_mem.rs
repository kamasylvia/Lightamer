// SPDX-License-Identifier: GPL-3.0-or-later
//! Cacorrect timing and memory probes (ignored by default): the full A7R5
//! frame (61 MP) at default params (twice, no avoidshift), with avoidshift,
//! and at five iterations, multi-threaded and single-threaded, so the
//! report can read wall time against the 300 ms plan gate and
//! `/usr/bin/time -l` can read peak RSS.
//!
//! Run alone and serially on a quiet machine:
//! `/usr/bin/time -l cargo test --release -p lightamer-iop-geom --test
//! cacorrect_mem -- --exact <name> --ignored --nocapture`.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
use lightamer_iop_traits::{ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule};
use lightamer_testkit::{load_raw_sample, skip};
use serde_json::{Map, Value, json};
use std::time::Instant;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";

fn full_frame() -> Option<(Vec<f32>, ImageInfo, u32, u32)> {
    let (frame, image) = load_raw_sample(SAMPLE)?;
    let extent = frame.extent();
    Some((
        frame.as_slice().to_vec(),
        image,
        extent.width,
        extent.height,
    ))
}

fn run_once(
    module: &SharedModule,
    params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let rin = Roi::new(
        0,
        0,
        i32::try_from(width).expect("width fits"),
        i32::try_from(height).expect("height fits"),
        1.0,
    );
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; input.len()];
    let input_plane =
        Plane::from_slice_channels(input, width, height, width as usize, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, width, height, width as usize, 1)
            .expect("output plane");
    let mut state = PipeState::from_image(image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("process");
    output
}

fn report(output: &[f32], pixels: u64, walls: &[std::time::Duration], threads: usize, label: &str) {
    let mut acc = 0.0f64;
    for v in output.iter().step_by(10007) {
        acc += f64::from(*v);
    }
    let mut ms: Vec<f64> = walls.iter().map(|w| w.as_secs_f64() * 1000.0).collect();
    ms.sort_by(f64::total_cmp);
    let min = ms.first().copied().unwrap_or(f64::NAN);
    let median = ms.get(ms.len() / 2).copied().unwrap_or(f64::NAN);
    let mp = pixels as f64 / 1_000_000.0;
    eprintln!(
        "{label}: min={min:.1}ms median={median:.1}ms pixels={pixels} ({mp:.2} MP) threads={threads} checksum={acc:.6e}"
    );
}

fn timed_runs(
    module: &SharedModule,
    params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    width: u32,
    height: u32,
    repeats: usize,
) -> (Vec<f32>, Vec<std::time::Duration>) {
    let _ = run_once(module, params, image, input, width, height);
    let mut walls = Vec::with_capacity(repeats);
    let mut output = Vec::new();
    for _ in 0..repeats {
        let start = Instant::now();
        output = run_once(module, params, image, input, width, height);
        walls.push(start.elapsed());
    }
    (output, walls)
}

fn params_for(iter: &str, avoidshift: bool) -> Map<String, Value> {
    json!({
        "avoidshift": {"type": "bool", "value": avoidshift},
        "iterations": {"type": "enum", "value": iter},
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

#[test]
#[ignore = "61 MP serial timing probe; run alone with --release"]
fn cacorrect_full_frame_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let threads = rayon::current_num_threads();
    let params = params_for("twice", false);
    let (output, walls) = timed_runs(&module, &params, &image, &input, width, height, 5);
    report(&output, pixels, &walls, threads, "cacorrect-full-frame");
}

#[test]
#[ignore = "61 MP serial avoidshift timing probe; run alone with --release"]
fn cacorrect_full_frame_avoidshift_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let threads = rayon::current_num_threads();
    let params = params_for("twice", true);
    let (output, walls) = timed_runs(&module, &params, &image, &input, width, height, 5);
    report(
        &output,
        pixels,
        &walls,
        threads,
        "cacorrect-full-frame-avoidshift",
    );
}

#[test]
#[ignore = "61 MP serial five-iteration timing probe; run alone with --release"]
fn cacorrect_full_frame_five_iter_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let threads = rayon::current_num_threads();
    let params = params_for("five times", false);
    let (output, walls) = timed_runs(&module, &params, &image, &input, width, height, 5);
    report(
        &output,
        pixels,
        &walls,
        threads,
        "cacorrect-full-frame-five-iter",
    );
}

#[test]
#[ignore = "61 MP serial single-thread timing probe; run alone with --release"]
fn cacorrect_full_frame_single_thread_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("single-thread pool builds");
    let params = params_for("twice", false);
    let _ = pool.install(|| run_once(&module, &params, &image, &input, width, height));
    let mut walls = Vec::with_capacity(5);
    let mut output = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        output = pool.install(|| run_once(&module, &params, &image, &input, width, height));
        walls.push(start.elapsed());
    }
    report(&output, pixels, &walls, 1, "cacorrect-full-frame-single");
}
