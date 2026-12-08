// SPDX-License-Identifier: GPL-3.0-or-later
//! `ca-demo` end to end through the built binary: fixed-crop render on the
//! CC0 Z8 NEF (the auto-select winner `2760,256,256,256`, pinned), five
//! PNGs with exact dimensions, `score(both) < score(baseline)`, and a
//! second run bitwise-identical to the first. The sample lives in the CC0
//! corpus; absent, the test reports and passes.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// CC0 sample directory (read-only).
fn sample_dir() -> PathBuf {
    let home = std::env::var("HOME").expect("HOME unset");
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Lightamer")
        .join("TestRAW")
}

fn run_ca_demo(out: &Path, sample: &Path) -> std::process::Output {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"));
    Command::new(binary)
        .arg("ca-demo")
        .arg("--input")
        .arg(sample)
        .arg("--out")
        .arg(out)
        .arg("--crop")
        .arg("2760,256,256,256")
        .output()
        .expect("ca-demo failed to spawn")
}

/// PNG dimensions from the IHDR chunk (signature + length + `IHDR` +
/// width + height, all big-endian).
fn png_dims(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).expect("png readable");
    assert!(bytes.len() > 24, "png too short: {}", path.display());
    assert_eq!(
        &bytes[0..8],
        &[137, 80, 78, 71, 13, 10, 26, 10],
        "png signature"
    );
    assert_eq!(&bytes[12..16], b"IHDR", "IHDR first");
    let width = u32::from_be_bytes(bytes[16..20].try_into().expect("width"));
    let height = u32::from_be_bytes(bytes[20..24].try_into().expect("height"));
    (width, height)
}

/// Score of variant `v` from the printed table.
fn score_of(log: &str, v: u8) -> f32 {
    let needle = format!("ca-demo: variant {v}: score=");
    let line = log.lines().find(|line| line.contains(&needle));
    assert!(line.is_some(), "missing variant {v} in:\n{log}");
    let line = line.expect("checked above");
    line[needle.len()..]
        .split_whitespace()
        .next()
        .expect("score token")
        .parse::<f32>()
        .expect("score parses")
}

#[ignore = "fixed-crop x5 debug renders take ~3 min; run on demand for ca-demo changes: cargo test -p lightamer-cli --test ca_demo -- --ignored --nocapture"]
#[test]
fn ca_demo_fixed_crop_writes_five_pngs_and_improves() {
    let sample = sample_dir().join("Nikon_Z8_raw_14_bit_lossless_compression.NEF");
    if !sample.exists() {
        eprintln!("skipped (corpus): missing {}", sample.display());
        return;
    }
    let stamp = std::process::id();
    let dir1 = std::env::temp_dir().join(format!("lightamer-ca-demo-test-{stamp}-1"));
    let dir2 = std::env::temp_dir().join(format!("lightamer-ca-demo-test-{stamp}-2"));
    let output = run_ca_demo(&dir1, &sample);
    let log = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "ca-demo failed: {log}");
    assert!(
        log.contains("ca-demo: crop=2760,256,256,256"),
        "crop in:\n{log}"
    );
    let singles = [
        "ca0_baseline.png",
        "ca1_cacorrect.png",
        "ca2_cacorrectrgb.png",
        "ca3_both.png",
    ];
    for name in singles {
        assert_eq!(png_dims(&dir1.join(name)), (256, 256), "{name} dims");
    }
    assert_eq!(
        png_dims(&dir1.join("ca_strip.png")),
        (1024, 256),
        "strip dims"
    );
    let base = score_of(&log, 0);
    let both = score_of(&log, 3);
    assert!(both < base, "both-on {both} must beat baseline {base}");
    // A second run is byte-identical (no timestamps, no metadata).
    let output2 = run_ca_demo(&dir2, &sample);
    assert!(
        output2.status.success(),
        "rerun failed: {}",
        String::from_utf8_lossy(&output2.stdout)
    );
    for name in singles.into_iter().chain(["ca_strip.png"]) {
        let first = std::fs::read(dir1.join(name)).expect("first readable");
        let second = std::fs::read(dir2.join(name)).expect("second readable");
        assert_eq!(first, second, "{name} drifted between runs");
    }
    std::fs::remove_dir_all(&dir1).expect("cleanup dir1");
    std::fs::remove_dir_all(&dir2).expect("cleanup dir2");
}
