// SPDX-License-Identifier: GPL-3.0-or-later
//! The B5-2 oracle gate: `lightamer-cli develop-probe` against the
//! self-built `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin,
//! over the CC0 A7R5 sample.
//!
//! `#[ignore]` on purpose: it renders a 61 MP RAW twice (ours + darktable),
//! needs the pinned binary and the CC0 corpus, and takes minutes. Run it
//! explicitly (prefer `--release`, the debug chain is far slower):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test develop_gate -- --ignored --nocapture
//! ```
//!
//! It also exports `org.darktable` preferences before and after the
//! `darktable-cli` run and requires them byte-identical; it never writes
//! the real preference domain.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
/// Hard gate 1: the CC0 A7R5 frame.
const WIDTH: u32 = 9568;
const HEIGHT: u32 = 6376;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
        .to_path_buf()
}

fn sample_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Lightamer")
        .join("TestRAW")
        .join(SAMPLE);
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
        "lightamer-develop-gate-{tag}-{}-{nanos}",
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

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 A7R5 sample, and minutes of 61 MP rendering"]
#[allow(clippy::too_many_lines)] // one end-to-end gate: probe, dt-cli, prefs guard, comparison
fn develop_probe_matches_dt_whole_chain() {
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample = sample_path();
    assert!(
        sample.is_some(),
        "missing CC0 sample {SAMPLE} under ~/Library/Application Support/Lightamer/TestRAW"
    );
    let Some(sample) = sample else {
        return;
    };
    let work = temp_dir("gate");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    let ours_default = work.join("ours.png");
    let ours_again = work.join("ours-again.png");
    let ours_gamma = work.join("ours-gamma.png");
    let theirs = work.join("dt.png");
    let request = ProbeRequest {
        input: sample.clone(),
        out: ours_default.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    };
    let report = develop_probe::run(&request).expect("first probe");
    assert_eq!(
        (report.width, report.height),
        (WIDTH, HEIGHT),
        "probe output size"
    );
    // Double-run determinism, then the --with-gamma run (gamma only forces
    // the alpha lane, and the PNG writes RGB, so the files must match).
    develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: ours_again.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("second probe");
    develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: ours_gamma.clone(),
        with_gamma: true,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("gamma probe");
    let bytes = |path: &Path| std::fs::read(path).expect("read png");
    assert_eq!(
        bytes(&ours_default),
        bytes(&ours_again),
        "two probe runs must be byte-identical"
    );
    assert_eq!(
        bytes(&ours_default),
        bytes(&ours_gamma),
        "--with-gamma changes no RGB sample"
    );

    let config = work.join("cfg");
    let cache = work.join("cache");
    let tmp = work.join("tmp");
    std::fs::create_dir_all(&config).expect("config dir");
    std::fs::create_dir_all(&cache).expect("cache dir");
    std::fs::create_dir_all(&tmp).expect("tmp dir");
    let status = Command::new(&binary)
        .arg(&sample)
        .arg(&theirs)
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
        .status()
        .expect("run darktable-cli");
    assert!(status.success(), "darktable-cli failed ({status})");

    export_prefs(&prefs_after);
    let before = std::fs::read(&prefs_before).expect("read prefs before");
    let after = std::fs::read(&prefs_after).expect("read prefs after");
    assert_eq!(before, after, "org.darktable preferences changed");

    // Hard gates: 16-bit 9568x6376, mean_lsb < 1.0, in_tol > 0.9999, and the
    // per-channel mean difference < 1/255.
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: Some(1.0),
        min_in_tol: Some(0.9999),
        mirror_x_b: false,
    };
    let comparison = cmp::compare(&ours_default, &theirs, &options).expect("compare pngs");
    eprintln!("{}", cmp::format_stats(&comparison, "ours", "dt"));
    assert_eq!(comparison.bit_depth, 16, "hard gate 1: bit depth");
    assert_eq!(
        (comparison.width, comparison.height),
        (WIDTH, HEIGHT),
        "hard gate 1: size"
    );
    assert_eq!(comparison.channels, 3, "hard gate 1: RGB channels");
    assert!(
        comparison.mean_lsb < 1.0,
        "hard gate 2: mean_lsb {}",
        comparison.mean_lsb
    );
    assert!(
        comparison.in_tol_frac > 0.9999,
        "hard gate 2: in_tol {}",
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
            "hard gate 3: channel {channel} mean delta {delta} >= 1/255"
        );
    }
    assert!(
        cmp::check_gates(&comparison, &options).is_empty(),
        "{:?}",
        cmp::check_gates(&comparison, &options)
    );
    std::fs::remove_dir_all(&work).ok();
}
