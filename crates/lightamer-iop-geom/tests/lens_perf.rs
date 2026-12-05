// SPDX-License-Identifier: GPL-3.0-or-later
//! Lens full-frame timing probe (ignored by default).
//!
//! Run on a quiet machine with a release build:
//! `LIGHTAMER_PERF_PROBE=1 cargo test --release -p lightamer-iop-geom \
//!   --test lens_perf -- --ignored --nocapture`
//!
//! Times one whole-frame `process` over a full-resolution X-T5-shaped RGBA
//! frame through the calibrated XF18 pair (real grids, not the bypass).
//! Peak RSS comes from wrapping the run in `/usr/bin/time -l` (the test
//! reports the buffers it holds).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
#![allow(clippy::cast_possible_wrap)] // Full-frame extents stay far below 2^31.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use lightamer_iop_geom::modules::lens::LensCommit;
use lightamer_iop_traits::{
    ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo, PipeKind, PipeState, Plane,
    PlaneMut, Roi,
};
use lightamer_lensfun::LensfunDb;
use serde_json::json;

const RUNS: usize = 3;

fn gated() -> bool {
    if std::env::var("LIGHTAMER_PERF_PROBE").ok().as_deref() != Some("1") {
        eprintln!("perf: set LIGHTAMER_PERF_PROBE=1 to run");
        return false;
    }
    true
}

#[test]
#[ignore = "perf probe: release build, LIGHTAMER_PERF_PROBE=1"]
fn lens_full_frame_timing() {
    if !gated() {
        return;
    }
    let dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    let mut seat = LensfunDb::open().expect("seat db opens");
    seat.load_dir(&dir).expect("nail data loads");
    let module = lightamer_iop_geom::modules::lens::LensModule::with_db(Arc::new(seat));
    // X-T5 frame facts; the nail data calibrates this pair end to end.
    let (width, height) = (7728u32, 5152u32);
    let image = ImageInfo::new(width, height, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new("FUJIFILM"),
        model: ExifStr::new("X-T5"),
        lens: ExifStr::new("XF18mmF2 R"),
        focal_length: 18.0,
        aperture: 4.0,
        focus_distance: 0.0,
        crop: 1.5,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
        orientation: 0,
    });
    let params = json!({
        "method": {"type": "int", "value": 1},
        "modify_flags": {"type": "int", "value": 7},
        "inverse": {"type": "int", "value": 0},
        "scale": {"type": "float", "value": 1.0},
        "crop": {"type": "float", "value": 1.534},
        "focal": {"type": "float", "value": 18.0},
        "aperture": {"type": "float", "value": 4.0},
        "distance": {"type": "float", "value": 10.0},
        "target_geom": {"type": "int", "value": 1},
        "camera": {"type": "text", "value": "X-T5"},
        "lens": {"type": "text", "value": "XF18mmF2 R"},
        "tca_override": {"type": "bool", "value": false},
        "tca_r": {"type": "float", "value": 1.0},
        "tca_b": {"type": "float", "value": 1.0},
        "has_been_set": {"type": "bool", "value": true},
        "v_strength": {"type": "float", "value": 0.0},
        "v_radius": {"type": "float", "value": 0.5},
        "v_steepness": {"type": "float", "value": 0.5},
    });
    let params = params.as_object().cloned().expect("object");
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let armed = data
        .downcast_ref::<LensCommit>()
        .expect("lens commit")
        .mods_done;
    assert_ne!(armed, 0, "the probe must correct, not bypass");
    let input: Vec<f32> = (0..width as usize * height as usize * 4)
        .map(|i| (i % 251) as f32 / 251.0)
        .collect();
    let rin = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let mut times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let mut output = vec![0.0f32; input.len()];
        let input_plane = Plane::from_slice(&input, width, height, width as usize * 4).expect("in");
        let mut output_plane =
            PlaneMut::from_slice(&mut output, width, height, width as usize * 4).expect("out");
        let mut state = PipeState::from_image(&image);
        let start = Instant::now();
        module
            .process(&data, &input_plane, &mut output_plane, rin, rin, &mut state)
            .expect("process");
        times.push(start.elapsed());
        std::hint::black_box(output);
    }
    times.sort();
    let median = times[times.len() / 2];
    let megapixels = f64::from(width) * f64::from(height) / 1.0e6;
    eprintln!(
        "perf: lens {width}x{height} ({megapixels:.1} MP) median {:.1} ms = {:.3} ms/MP, threads {}",
        median.as_secs_f64() * 1e3,
        median.as_secs_f64() * 1e3 / megapixels,
        rayon::current_num_threads()
    );
}
