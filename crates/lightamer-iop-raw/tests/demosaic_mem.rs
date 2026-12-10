// SPDX-License-Identifier: GPL-3.0-or-later
//! Demosaic timing and memory probes (ignored by default): RCD over the
//! full A7R5 frame (61 MP) at default params, multi-threaded and
//! single-threaded, so the report can read wall time against the 250 ms
//! reference line (10 threads, whole run; 2026-12-10 user ruling, A-30
//! follow-up note 3; reference only, never a gate) and `/usr/bin/time -l`
//! can read peak RSS against the declared tiling factor.
//!
//! Run alone and serially on a quiet machine:
//! `/usr/bin/time -l cargo test --release -p lightamer-iop-raw --test
//! demosaic_mem -- --exact <name> --ignored --nocapture`.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
use lightamer_iop_traits::{ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule};
use lightamer_testkit::{load_raw_sample, skip};
use serde_json::Map;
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

fn run_rcd(
    module: &SharedModule,
    image: &ImageInfo,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let params = Map::new();
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(&params, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let rin = Roi::new(
        0,
        0,
        i32::try_from(width).expect("width fits"),
        i32::try_from(height).expect("height fits"),
        1.0,
    );
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; input.len() * 4];
    let input_plane =
        Plane::from_slice_channels(input, width, height, width as usize, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, width, height, width as usize * 4, 4)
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

fn report(output: &[f32], pixels: u64, wall: std::time::Duration, threads: usize, label: &str) {
    let mut acc = 0.0f64;
    for v in output.iter().step_by(10007) {
        acc += f64::from(*v);
    }
    let ms = wall.as_secs_f64() * 1000.0;
    let mp = pixels as f64 / 1_000_000.0;
    eprintln!(
        "{label}: wall={ms:.1}ms pixels={pixels} ({mp:.2} MP) threads={threads} ms_per_mp={:.2} checksum={acc:.6e}",
        ms / mp,
    );
}

#[test]
#[ignore = "61 MP serial timing probe; run alone with --release"]
fn rcd_full_frame_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let threads = rayon::current_num_threads();
    let start = Instant::now();
    let output = run_rcd(&module, &image, &input, width, height);
    let wall = start.elapsed();
    report(&output, pixels, wall, threads, "rcd-full-frame");
}

#[test]
#[ignore = "61 MP serial single-thread timing probe; run alone with --release"]
fn rcd_full_frame_single_thread_probe() {
    let Some((input, image, width, height)) = full_frame() else {
        skip!(Corpus, "no full-frame pipe input for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("single-thread pool builds");
    let start = Instant::now();
    let output = pool.install(|| run_rcd(&module, &image, &input, width, height));
    let wall = start.elapsed();
    report(&output, pixels, wall, 1, "rcd-full-frame-single");
}
