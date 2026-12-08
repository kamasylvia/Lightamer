// SPDX-License-Identifier: GPL-3.0-or-later
//! B9-3 default gates: empty settings through the engine (Export) against
//! the self-built `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin,
//! over the CC0 A7R5 samples — plus the engine-geometry leg against
//! `develop-probe`.
//!
//! `#[ignore]` on purpose: each gate renders 61 MP twice and takes minutes.
//! Run explicitly (prefer `--release`; check the memory line first):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test default_gate -- --ignored --nocapture --test-threads=1
//! ```
//!
//! It also exports `org.darktable` preferences before and after each
//! `darktable-cli` run and requires them byte-identical; it never writes
//! the real preference domain.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::raw_input::RawFileSource;
use lightamer_cli::xmp::CropParams;
use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
use serde_json::json;

/// One gate sample: file name under the CC0 corpus plus its decoded size.
struct Sample {
    file: &'static str,
    width: u32,
    height: u32,
}

const A7R5: Sample = Sample {
    file: "7RM5-LosslessCompressedLarge.ARW",
    width: 9568,
    height: 6376,
};

const CHECKER: Sample = Sample {
    file: "ColorChecker.ARW",
    width: 9568,
    height: 6376,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn sample_path(sample: &Sample) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Lightamer")
        .join("TestRAW")
        .join(sample.file);
    path.is_file().then_some(path)
}

/// The `binary=` line of `Scripts/oracle-baseline.lock`.
fn baseline_binary() -> Option<PathBuf> {
    let text = std::fs::read_to_string(repo_root().join("Scripts/oracle-baseline.lock")).ok()?;
    text.lines()
        .filter_map(|line| line.strip_prefix("binary="))
        .map(PathBuf::from)
        .next_back()
        .filter(|path| path.is_file())
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "lightamer-default-gate-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn export_prefs(path: &Path) {
    let status = Command::new("defaults")
        .args(["export", "org.darktable"])
        .arg(path)
        .status()
        .expect("run defaults");
    // A missing domain exports an empty plist; either way the before/after
    // comparison below is the gate.
    assert!(
        status.success(),
        "defaults export org.darktable failed ({status}); refusing to run darktable"
    );
}

/// Runs the baseline with no sidecar over isolated dirs plus an empty
/// `XDG_DATA_HOME`. Returns stderr.
fn run_baseline(binary: &Path, sample: &Path, out: &Path, work: &Path) -> String {
    let stem = out.file_stem().expect("stem").to_string_lossy();
    let config = work.join(format!("cfg-{stem}"));
    let cache = work.join(format!("cache-{stem}"));
    let tmp = work.join(format!("tmp-{stem}"));
    let xdg = work.join(format!("xdg-{stem}"));
    for dir in [&config, &cache, &tmp, &xdg] {
        std::fs::create_dir_all(dir).expect("isolation dir");
    }
    let output = Command::new(binary)
        .arg(sample)
        .arg(out)
        .args(["--out-ext", "png", "--core", "--threads", "1"])
        .arg("--configdir")
        .arg(&config)
        .arg("--cachedir")
        .arg(&cache)
        .arg("--tmpdir")
        .arg(&tmp)
        .args(["--conf", "plugins/imageio/format/png/bpp=16"])
        .args(["--conf", "plugins/darkroom/workflow=none"])
        .args(["--conf", "plugins/darkroom/chromatic-adaptation=legacy"])
        .env("XDG_DATA_HOME", &xdg)
        .output()
        .expect("run darktable-cli");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "darktable-cli failed ({}): {stderr}",
        output.status
    );
    stderr
}

/// The four hard gates over one PNG pair at the expected size (the
/// `develop_gate` tolerances).
#[allow(clippy::too_many_lines)]
fn assert_four_gates(ours: &Path, theirs: &Path, width: u32, height: u32, label: &str) {
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: Some(1.0),
        min_in_tol: Some(0.9999),
        mirror_x_b: false,
    };
    let comparison = cmp::compare(ours, theirs, &options).expect("compare pngs");
    eprintln!("{}", cmp::format_stats(&comparison, "ours", "dt"));
    assert_eq!(comparison.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(
        (comparison.width, comparison.height),
        (width, height),
        "{label}: hard gate 1: size"
    );
    assert_eq!(comparison.channels, 3, "{label}: hard gate 1: RGB channels");
    assert!(
        comparison.mean_lsb < 1.0,
        "{label}: hard gate 2: mean_lsb {}",
        comparison.mean_lsb
    );
    assert!(
        comparison.in_tol_frac > 0.9999,
        "{label}: hard gate 2: in_tol {}",
        comparison.in_tol_frac
    );
    for (channel, (a, b)) in comparison
        .mean_ch_a
        .iter()
        .zip(&comparison.mean_ch_b)
        .enumerate()
    {
        let delta = (a - b).abs();
        eprintln!("channel {channel}: mean_ours={a:.9} mean_dt={b:.9} delta={delta:.3e}");
        assert!(
            delta < 1.0 / 255.0,
            "{label}: hard gate 3: channel {channel} mean delta {delta} >= 1/255"
        );
    }
    assert!(
        cmp::check_gates(&comparison, &options).is_empty(),
        "{label}: {:?}",
        cmp::check_gates(&comparison, &options)
    );
}

/// Asserts the sample's decoded size and EXIF orientation premise.
fn assert_sample_meta(sample_file: &Path, sample: &Sample, want: u16, label: &str) {
    let decoded = lightamer_decode::decode_file(sample_file).expect("decode meta");
    assert_eq!(
        (decoded.meta.width, decoded.meta.height),
        (sample.width, sample.height),
        "{label}: decoded size"
    );
    assert_eq!(
        decoded.meta.orientation,
        Some(want),
        "{label}: EXIF orientation premise"
    );
}

fn registry_source() -> SharedModuleSource {
    Arc::new(|id: &str| lightamer_registry::lookup_implemented(id))
}

/// One Export render through the engine over a real file: empty settings
/// plus the caller's `develop.set` calls, written as 16-bit RGB PNG
/// through the probe's own writer (same quantization, no second path).
/// Returns the output size.
fn run_engine_export(sample: &Path, setup: impl FnOnce(&mut Engine), out: &Path) -> (u32, u32) {
    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    engine.set_module_source(registry_source());
    setup(&mut engine);
    let ret = engine
        .execute("render.request", &json!({"photo": photo, "kind": "export"}))
        .expect("request");
    let job = ret
        .get("job")
        .and_then(serde_json::Value::as_u64)
        .expect("job");
    let start = Instant::now();
    loop {
        engine.collect();
        if engine
            .job(job)
            .is_some_and(|info| info.status.is_terminal())
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_mins(30),
            "render timed out"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let image = engine
        .rendered_image(&photo, RenderKind::Export)
        .expect("pixels");
    let record = engine
        .last_render_record(&photo, RenderKind::Export)
        .expect("record");
    eprintln!(
        "engine chain: {}",
        record
            .nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>()
            .join(" -> ")
    );
    let (width, height) = (image.width, image.height);
    // The engine hands floats; the file takes the probe's 16-bit path.
    let frame = lightamer_raster::Frame::from_parts(
        image.to_vec(),
        lightamer_raster::FrameExtent::new(0, 0, width, height),
        lightamer_raster::PixelFormat::RgbaF32Premul,
    )
    .expect("reframe");
    develop_probe::write_rgb16_png(out, &frame).expect("write png");
    (width, height)
}

/// Empty settings through the engine (Export) against the baseline's
/// sidecar-free default export, over the direction-1 A7R5 frame.
#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 A7R5 sample, and minutes of 61 MP rendering"]
fn engine_default_export_matches_baseline() {
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample = sample_path(&A7R5);
    assert!(sample.is_some(), "missing CC0 sample {}", A7R5.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &A7R5, 1, "default");
    let work = temp_dir("default");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let ours = work.join("ours-default.png");
    let theirs = work.join("dt-default.png");
    let (width, height) = run_engine_export(&sample, |_| {}, &ours);
    assert_eq!(
        (width, height),
        (A7R5.width, A7R5.height),
        "engine output size"
    );
    run_baseline(&binary, &sample, &theirs, &work);
    assert_four_gates(&ours, &theirs, A7R5.width, A7R5.height, "default");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// Empty settings through the engine (Export) against the baseline's
/// sidecar-free default export, over the EXIF-8 frame: the default flip
/// instance resolves the orientation and both sides transpose.
#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 ColorChecker sample, and minutes of 61 MP rendering"]
fn engine_default_export_transposes_for_exif8() {
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample = sample_path(&CHECKER);
    assert!(sample.is_some(), "missing CC0 sample {}", CHECKER.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &CHECKER, 8, "transposed");
    let work = temp_dir("transposed");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let ours = work.join("ours-transposed.png");
    let theirs = work.join("dt-transposed.png");
    let (width, height) = run_engine_export(&sample, |_| {}, &ours);
    assert_eq!(
        (width, height),
        (CHECKER.height, CHECKER.width),
        "engine output size transposes 9568x6376"
    );
    run_baseline(&binary, &sample, &theirs, &work);
    assert_four_gates(&ours, &theirs, CHECKER.height, CHECKER.width, "transposed");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// Engine Export with explicit geometry instances against the probe's
/// hand-built chain with the same geometry: the 9568x6376 frame turns to
/// 6376x9568 and the free quarter box lands 3188x4784 on both sides,
/// byte-identical.
#[test]
#[ignore = "needs the CC0 A7R5 sample and two 61 MP renders (engine + probe)"]
fn engine_geometry_export_matches_probe() {
    let sample = sample_path(&A7R5);
    assert!(sample.is_some(), "missing CC0 sample {}", A7R5.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &A7R5, 1, "geometry");
    let work = temp_dir("geometry");
    let ours = work.join("ours-geometry.png");
    let probed = work.join("probe-geometry.png");
    let (width, height) = run_engine_export(
        &sample,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [sample.to_string_lossy()], "module": "flip", "multi": 0,
                             "patch": {"orientation": {"type": "int", "value": 5}}}),
                )
                .expect("set flip");
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [sample.to_string_lossy()], "module": "crop", "multi": 0,
                             "patch": {"cx": {"type": "float", "value": 0.25},
                                       "cy": {"type": "float", "value": 0.25},
                                       "cw": {"type": "float", "value": 0.75},
                                       "ch": {"type": "float", "value": 0.75},
                                       "ratio_n": {"type": "int", "value": -1},
                                       "ratio_d": {"type": "int", "value": -1}}}),
                )
                .expect("set crop");
        },
        &ours,
    );
    assert_eq!((width, height), (3188, 4784), "engine output size");
    let report = develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: probed.clone(),
        with_gamma: false,
        with_lens: false,
        flip: Some(5),
        crop: Some(CropParams {
            cx: 0.25,
            cy: 0.25,
            cw: 0.75,
            ch: 0.75,
            ratio_n: -1,
            ratio_d: -1,
        }),
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe");
    assert_eq!(
        (report.width, report.height),
        (3188, 4784),
        "probe output size"
    );
    assert_eq!(
        std::fs::read(&ours).expect("read engine png"),
        std::fs::read(&probed).expect("read probe png"),
        "engine and probe geometry exports are byte-identical"
    );
    std::fs::remove_dir_all(&work).ok();
}
