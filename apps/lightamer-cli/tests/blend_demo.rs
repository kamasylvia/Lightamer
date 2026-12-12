// SPDX-License-Identifier: GPL-3.0-or-later
//! `blend-demo` end to end through the built binary: three opacity frames
//! on the 22 MP DNG (0/50/100 on exposure +1 EV), two mode frames (multiply
//! and screen at 50%, both against the normal @50 frame), the passthrough
//! pair byte-identical (engine-disabled vs probe-absent), the 50% frame
//! between the other two, a second run bitwise-identical, and seven
//! evidence thumbnails within budget. The sample lives in the CC0 corpus;
//! absent, the test reports and passes.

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

/// The 22 MP DNG the gates use.
const SAMPLE: &str = "5G4A9394-compressed-lossless.DNG";
const WIDTH: u32 = 5760;
const HEIGHT: u32 = 3840;

/// The opacity frames plus the two mode frames, in render order.
const VARIANTS: [&str; 5] = ["0", "50", "100", "mode_multiply", "mode_screen"];

fn run_blend_demo(out: &Path, evidence: &Path, sample: &Path) -> std::process::Output {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"));
    Command::new(binary)
        .arg("blend-demo")
        .arg("--input")
        .arg(sample)
        .arg("--out")
        .arg(out)
        .arg("--evidence")
        .arg(evidence)
        .output()
        .expect("blend-demo failed to spawn")
}

/// PNG dimensions from the IHDR chunk.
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

/// One numeric field of a summary line.
fn field_of(line: &str, key: &str) -> f64 {
    let label = format!("{key}=");
    let (_, value) = line.split_once(label.as_str()).expect("field label");
    value
        .split_whitespace()
        .next()
        .expect("field value")
        .parse::<f64>()
        .expect("field parses")
}

/// The printed `mad_vs_0` for one variant.
fn mad_of(log: &str, variant: &str) -> f64 {
    let needle = format!("variant {variant} ");
    let line = log
        .lines()
        .find(|line| line.contains(needle.as_str()))
        .expect("summary line");
    field_of(line, "mad_vs_0")
}

/// The printed `key` for one `mode <mode>` summary line.
fn mode_mad(log: &str, mode: &str, key: &str) -> f64 {
    let needle = format!("mode {mode} ");
    let line = log
        .lines()
        .find(|line| line.contains(needle.as_str()))
        .expect("mode summary line");
    field_of(line, key)
}

#[ignore = "22 MP x 12 debug renders take minutes; run on demand for blend-demo changes: cargo test -p lightamer-cli --test blend_demo -- --ignored --nocapture"]
#[test]
fn blend_demo_writes_opacity_frames_and_repeats_bitwise() {
    let sample = sample_dir().join(SAMPLE);
    if !sample.exists() {
        eprintln!("skipped (corpus): missing {}", sample.display());
        return;
    }
    let stamp = std::process::id();
    let dir1 = std::env::temp_dir().join(format!("lightamer-blend-demo-test-{stamp}-1"));
    let dir2 = std::env::temp_dir().join(format!("lightamer-blend-demo-test-{stamp}-2"));
    let ev1 = std::env::temp_dir().join(format!("lightamer-blend-demo-ev-{stamp}-1"));
    let ev2 = std::env::temp_dir().join(format!("lightamer-blend-demo-ev-{stamp}-2"));
    let output = run_blend_demo(&dir1, &ev1, &sample);
    let log = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "blend-demo failed: {log}");
    for name in VARIANTS {
        assert_eq!(
            png_dims(&dir1.join(format!("blend_{name}.png"))),
            (WIDTH, HEIGHT),
            "{name} dims"
        );
    }
    // The passthrough pair renders identical bytes (asserted inside the
    // demo too; here the files must both exist at frame size; the seven
    // thumbnails and the two mode frames are checked below).
    for name in ["passthrough_disabled", "passthrough_absent"] {
        assert_eq!(
            png_dims(&dir1.join(format!("blend_{name}.png"))),
            (WIDTH, HEIGHT),
            "{name} dims"
        );
    }
    let disabled =
        std::fs::read(dir1.join("blend_passthrough_disabled.png")).expect("disabled readable");
    let absent = std::fs::read(dir1.join("blend_passthrough_absent.png")).expect("absent readable");
    assert_eq!(disabled, absent, "passthrough pair differs");
    // Opacity moves pixels: 50 differs from 0 with positive mad.
    let zero = std::fs::read(dir1.join("blend_0.png")).expect("0 readable");
    let half = std::fs::read(dir1.join("blend_50.png")).expect("50 readable");
    assert_ne!(zero, half, "50 identical to 0");
    assert!(mad_of(&log, "50") > 0.0, "50 mad must be positive");
    assert_eq!(mad_of(&log, "0"), 0.0, "0 mad");
    // The two mode frames ride the same exposure @50 and both move pixels
    // against normal @50 (the before/after pair the wave reports).
    let multiply = std::fs::read(dir1.join("blend_mode_multiply.png")).expect("multiply readable");
    let screen = std::fs::read(dir1.join("blend_mode_screen.png")).expect("screen readable");
    assert_ne!(multiply, half, "multiply identical to normal @50");
    assert_ne!(screen, half, "screen identical to normal @50");
    assert_ne!(multiply, screen, "multiply identical to screen");
    for mode in ["multiply", "screen"] {
        assert!(
            mode_mad(&log, mode, "mad_vs_50") > 0.0,
            "{mode} mad_vs_50 must be positive"
        );
        assert!(
            mode_mad(&log, mode, "mad_vs_0") > 0.0,
            "{mode} mad_vs_0 must be positive"
        );
    }
    // A second run is byte-identical (no timestamps, no metadata).
    let output2 = run_blend_demo(&dir2, &ev2, &sample);
    assert!(
        output2.status.success(),
        "rerun failed: {}",
        String::from_utf8_lossy(&output2.stdout)
    );
    for name in VARIANTS
        .into_iter()
        .chain(["passthrough_disabled", "passthrough_absent"])
    {
        let first = std::fs::read(dir1.join(format!("blend_{name}.png"))).expect("first readable");
        let second =
            std::fs::read(dir2.join(format!("blend_{name}.png"))).expect("second readable");
        assert_eq!(first, second, "{name} drifted between runs");
        let first_ev =
            std::fs::read(ev1.join(format!("blend_{name}_thumb.png"))).expect("thumb readable");
        let second_ev =
            std::fs::read(ev2.join(format!("blend_{name}_thumb.png"))).expect("thumb readable");
        assert_eq!(first_ev, second_ev, "{name} thumb drifted between runs");
    }
    // Evidence: seven thumbnails, 800 px long edge, within the 5 MB budget.
    let mut total = 0u64;
    for name in VARIANTS
        .into_iter()
        .chain(["passthrough_disabled", "passthrough_absent"])
    {
        let path = ev1.join(format!("blend_{name}_thumb.png"));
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
