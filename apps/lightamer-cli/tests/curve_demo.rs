// SPDX-License-Identifier: GPL-3.0-or-later
//! `curve-demo` end to end through the built binary: five fixed variants on
//! the smallest decodable CC0 sample (the 22 MP DNG; the smaller CR3 has no
//! decoder), exact dimensions, corrected variants different from `original`
//! with positive mean absolute difference, a second run bitwise-identical,
//! and five evidence thumbnails within budget. The sample lives in the CC0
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

/// The smallest decodable CC0 sample (`IMG_4276.CR3` is smaller on disk but
/// has no decoder): 5760x3840, 22 MP.
const SAMPLE: &str = "5G4A9394-compressed-lossless.DNG";
const WIDTH: u32 = 5760;
const HEIGHT: u32 = 3840;

/// The five variants in render order.
const VARIANTS: [&str; 5] = ["original", "rgbcurve", "rgblevels", "tonecurve", "chain"];

fn run_curve_demo(out: &Path, evidence: &Path, sample: &Path) -> std::process::Output {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"));
    Command::new(binary)
        .arg("curve-demo")
        .arg("--input")
        .arg(sample)
        .arg("--out")
        .arg(out)
        .arg("--evidence")
        .arg(evidence)
        .output()
        .expect("curve-demo failed to spawn")
}

/// PNG dimensions from the IHDR chunk (signature + length + `IHDR` +
/// width + height, all big-endian).
fn png_dims(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).expect("png readable");
    assert!(bytes.len() > 24, "png too short: {}", path.display());
    assert_eq!(
        &bytes[0..8],
        &[137, 80, 78, 71, 13, 10, 26, 10],
        "png signature: {}",
        path.display()
    );
    assert_eq!(&bytes[12..16], b"IHDR", "IHDR first");
    let width = u32::from_be_bytes(bytes[16..20].try_into().expect("width"));
    let height = u32::from_be_bytes(bytes[20..24].try_into().expect("height"));
    (width, height)
}

/// The printed `mad_vs_original` for one variant.
fn mad_of(log: &str, variant: &str) -> f64 {
    let needle = format!("variant {variant} ");
    let line = log.lines().find(|line| line.contains(needle.as_str()));
    assert!(line.is_some(), "no summary line for {variant}");
    let line = line.expect("checked above");
    let (_, value) = line.split_once("mad_vs_original=").expect("mad label");
    value
        .split_whitespace()
        .next()
        .expect("mad value")
        .parse::<f64>()
        .expect("mad parses")
}

#[ignore = "22 MP x 10 debug renders take ~7 min; run on demand for harvest-demo changes: cargo test -p lightamer-cli --test curve_demo -- --ignored --nocapture"]
#[test]
fn curve_demo_writes_five_variants_and_repeats_bitwise() {
    let sample = sample_dir().join(SAMPLE);
    if !sample.exists() {
        eprintln!("skipped (corpus): missing {}", sample.display());
        return;
    }
    let stamp = std::process::id();
    let dir1 = std::env::temp_dir().join(format!("lightamer-curve-demo-test-{stamp}-1"));
    let dir2 = std::env::temp_dir().join(format!("lightamer-curve-demo-test-{stamp}-2"));
    let ev1 = std::env::temp_dir().join(format!("lightamer-curve-demo-ev-{stamp}-1"));
    let ev2 = std::env::temp_dir().join(format!("lightamer-curve-demo-ev-{stamp}-2"));
    let output = run_curve_demo(&dir1, &ev1, &sample);
    let log = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "curve-demo failed: {log}");
    for name in VARIANTS {
        assert_eq!(
            png_dims(&dir1.join(format!("curve_{name}.png"))),
            (WIDTH, HEIGHT),
            "{name} dims"
        );
    }
    for name in VARIANTS.iter().skip(1) {
        let original = std::fs::read(dir1.join("curve_original.png")).expect("original readable");
        let variant =
            std::fs::read(dir1.join(format!("curve_{name}.png"))).expect("variant readable");
        assert_ne!(original, variant, "{name} identical to original");
        assert!(mad_of(&log, name) > 0.0, "{name} mad must be positive");
    }
    assert_eq!(mad_of(&log, "original"), 0.0, "original mad");
    // A second run is byte-identical (no timestamps, no metadata).
    let output2 = run_curve_demo(&dir2, &ev2, &sample);
    assert!(
        output2.status.success(),
        "rerun failed: {}",
        String::from_utf8_lossy(&output2.stdout)
    );
    for name in VARIANTS {
        let first = std::fs::read(dir1.join(format!("curve_{name}.png"))).expect("first readable");
        let second =
            std::fs::read(dir2.join(format!("curve_{name}.png"))).expect("second readable");
        assert_eq!(first, second, "{name} drifted between runs");
        let first_ev =
            std::fs::read(ev1.join(format!("curve_{name}_thumb.png"))).expect("thumb readable");
        let second_ev =
            std::fs::read(ev2.join(format!("curve_{name}_thumb.png"))).expect("thumb readable");
        assert_eq!(first_ev, second_ev, "{name} thumb drifted between runs");
    }
    // Evidence: five thumbnails, 800 px long edge, within the 5 MB budget.
    let mut total = 0u64;
    for name in VARIANTS {
        let path = ev1.join(format!("curve_{name}_thumb.png"));
        let (width, height) = png_dims(&path);
        assert!(
            width.max(height) <= 800,
            "{name} thumb {width}x{height} exceeds 800 px"
        );
        total += std::fs::metadata(&path).expect("thumb metadata").len();
    }
    assert!(
        total <= 5 * 1024 * 1024,
        "evidence {total} bytes exceeds 5 MB"
    );
    std::fs::remove_dir_all(&dir1).expect("cleanup dir1");
    std::fs::remove_dir_all(&dir2).expect("cleanup dir2");
    std::fs::remove_dir_all(&ev1).expect("cleanup ev1");
    std::fs::remove_dir_all(&ev2).expect("cleanup ev2");
}
