// SPDX-License-Identifier: GPL-3.0-or-later
//! The B8-4c oracle gate: `develop-probe --with-lens` against the self-built
//! `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin, with the `lens`
//! module on the history on both sides (unset leg: Lensfun auto-resolve).
//!
//! `#[ignore]` on purpose: the sample renders four full frames (ours +/-
//! lens, darktable +/- XMP) and takes minutes. Run it explicitly (prefer
//! `--release` and one thread — each render holds a full 100 MP frame):
//!
//! ```text
//! Scripts/machine-guard.sh
//! LIGHTAMER_LENSFUN_DB=$PWD/external/lensfun/data/db \
//!   cargo test --release -p lightamer-cli --test lens_gate \
//!     -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The test also sets `LIGHTAMER_LENSFUN_DB` itself (first line: this binary
//! is the only `lens` consumer in the process); the script-level export
//! above is belt and braces. It exports `org.darktable` preferences before
//! the first and after the last `darktable-cli` run and requires the pair
//! byte-identical (one pair covers both baseline runs; contamination is
//! monotonic, so an exact-restore blind spot is negligible); it never
//! writes the real preference domain. The baseline runs isolated
//! (`--configdir/--cachedir/--tmpdir` plus an empty `XDG_DATA_HOME`, so it
//! reads Homebrew's baked lensfun data, the same pin the product uses).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(unsafe_code)] // Single env pin below; see the SAFETY comment.

use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::xmp::{self, LensParams};

/// One gate sample: file name under the CC0 corpus plus its decoded size.
struct Sample {
    file: &'static str,
    width: u32,
    height: u32,
}

const GFX100S: Sample = Sample {
    file: "Fujifilm-GFX100S-14bits-uncompress-4_3.RAF",
    width: 11648,
    height: 8736,
};

// X-T5 (`DSCF0021.RAF`, 7728x5152) is not a gate sample: the product
// demosaic has no X-Trans arm, so the chain falls back to passthrough
// monochrome (with a notice) while the baseline renders Markesteijn color
// — a pre-existing transcribe gap, not a lens gap (B84c-REPORT §偏差).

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
        "lightamer-lens-gate-{tag}-{}-{nanos}",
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

/// Writes the one-entry `lens` XMP (unset leg) beside the work dir.
fn write_lens_xmp(sample: &Sample, work: &Path) -> PathBuf {
    let lens = LensParams::auto_lensfun();
    let doc = xmp::emit_xmp(sample.file, &[&lens]);
    let path = work.join(format!("{}.xmp", sample.file));
    std::fs::write(&path, &doc).expect("write lens xmp");
    path
}

/// Runs the baseline over `sample` (with or without the explicit XMP) into
/// `out`; returns stderr. Isolated dirs plus an empty `XDG_DATA_HOME`.
fn run_baseline(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
) -> String {
    let config = work.join(format!(
        "cfg-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let cache = work.join(format!(
        "cache-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let tmp = work.join(format!(
        "tmp-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let xdg = work.join(format!(
        "xdg-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    for dir in [&config, &cache, &tmp, &xdg] {
        std::fs::create_dir_all(dir).expect("isolation dir");
    }
    let mut cmd = Command::new(binary);
    cmd.arg(sample);
    if let Some(xmp) = xmp {
        cmd.arg(xmp);
    }
    cmd.arg(out)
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
        .env("XDG_DATA_HOME", &xdg);
    let output = cmd.output().expect("run darktable-cli");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "darktable-cli failed ({}): {stderr}",
        output.status
    );
    assert!(
        !stderr.contains("can't open XMP"),
        "baseline refused the XMP: {stderr}"
    );
    stderr
}

/// The four hard gates (the `develop_gate`口径) over one PNG pair.
#[allow(clippy::too_many_lines)]
fn assert_four_gates(ours: &Path, theirs: &Path, sample: &Sample, label: &str) {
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
        (sample.width, sample.height),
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
        eprintln!("{label}: channel {channel}: mean_ours={a:.9} mean_dt={b:.9} delta={delta:.3e}");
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

/// Mean LSB between two renders (the cross discriminant has no gates, only
/// the statistic).
fn mean_lsb(a: &Path, b: &Path, label: &str) -> f64 {
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: None,
        min_in_tol: None,
        mirror_x_b: false,
    };
    let comparison = cmp::compare(a, b, &options).expect("compare pngs");
    eprintln!("{}", cmp::format_stats(&comparison, "with", "without"));
    eprintln!("{label}: mean_lsb={:.4}", comparison.mean_lsb);
    comparison.mean_lsb
}

/// First line of every gate: the product database handle resolves once per
/// process, so the pin must be in place before any `lens` commit.
fn pin_lensfun_db() {
    let db = repo_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    assert!(db.is_dir(), "nail db missing: {}", db.display());
    // SAFETY: this test binary is the only `lens` consumer in its process;
    // both gate tests pin the same value.
    unsafe {
        std::env::set_var("LIGHTAMER_LENSFUN_DB", &db);
    }
}

#[allow(clippy::too_many_lines)]
fn gate_one_sample(sample: &Sample, tag: &str) {
    pin_lensfun_db();
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample_file = sample_path(sample);
    assert!(
        sample_file.is_some(),
        "missing CC0 sample {} under ~/Library/Application Support/Lightamer/TestRAW",
        sample.file
    );
    let Some(sample_file) = sample_file else {
        return;
    };
    let work = temp_dir(tag);
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // Ours, with and without `lens`, plus the determinism rerun.
    let ours_plus = work.join("ours-plus.png");
    let ours_minus = work.join("ours-minus.png");
    let ours_again = work.join("ours-again.png");
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_plus.clone(),
        with_gamma: false,
        with_lens: true,
    })
    .expect("probe with lens");
    assert_eq!(
        (report.width, report.height),
        (sample.width, sample.height),
        "probe output size"
    );
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "product {id} rendered with notices: {notices:?} (a bypassed lens would compare identities)"
        );
    }
    develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_minus.clone(),
        with_gamma: false,
        with_lens: false,
    })
    .expect("probe without lens");
    develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_again.clone(),
        with_gamma: false,
        with_lens: true,
    })
    .expect("probe rerun");
    let bytes = |path: &Path| std::fs::read(path).expect("read png");
    assert_eq!(
        bytes(&ours_plus),
        bytes(&ours_again),
        "two with-lens runs must be byte-identical"
    );

    // Baseline, with and without the explicit XMP.
    let xmp = write_lens_xmp(sample, &work);
    let dt_plus = work.join("dt-plus.png");
    let dt_minus = work.join("dt-minus.png");
    let stderr_plus = run_baseline(&binary, &sample_file, Some(&xmp), &dt_plus, &work);
    eprintln!(
        "baseline with-XMP stderr tail: {}",
        stderr_tail(&stderr_plus)
    );
    let stderr_minus = run_baseline(&binary, &sample_file, None, &dt_minus, &work);
    eprintln!(
        "baseline default stderr tail: {}",
        stderr_tail(&stderr_minus)
    );

    export_prefs(&prefs_after);
    let before = std::fs::read(&prefs_before).expect("read prefs before");
    let after = std::fs::read(&prefs_after).expect("read prefs after");
    assert_eq!(before, after, "org.darktable preferences changed");

    // The four hard gates on the with/with pair, plus the no-lens control
    // pair (the develop_gate口径 over the same sample).
    assert_four_gates(&ours_plus, &dt_plus, sample, "with/with");
    assert_four_gates(&ours_minus, &dt_minus, sample, "control");

    // Cross discriminant: both sides moved pixels, by comparable amounts.
    let ours_moved = mean_lsb(&ours_plus, &ours_minus, "product");
    let dt_moved = mean_lsb(&dt_plus, &dt_minus, "baseline");
    assert!(
        ours_moved >= 1.0,
        "product with/without lens differ by {ours_moved} LSB < 1.0"
    );
    assert!(
        dt_moved >= 1.0,
        "baseline with/without XMP differ by {dt_moved} LSB < 1.0"
    );
    let ratio = ours_moved / dt_moved;
    eprintln!("cross ratio (ours/baseline) = {ratio:.3}");
    assert!(
        (0.1..=10.0).contains(&ratio),
        "cross ratio {ratio} outside [0.1, 10]"
    );

    std::fs::remove_dir_all(&work).ok();
}

/// Last non-empty stderr line (the gate asserts on refusal above; this is
/// the log tail for the report).
fn stderr_tail(stderr: &str) -> &str {
    stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("(silent)")
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 GFX100S sample, and minutes of 100 MP rendering"]
fn lens_gate_gfx100s() {
    gate_one_sample(&GFX100S, "gfx100s");
}
