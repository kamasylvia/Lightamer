// SPDX-License-Identifier: GPL-3.0-or-later
//! The B10-2 oracle gate: `develop-probe --ashift` against the self-built
//! `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin, plus the ROI
//! log gate, the session-store round trip, and the engine-path check.
//!
//! `#[ignore]` on the rendering gates: each variant renders a 22 MP frame
//! on both sides. Run explicitly (prefer `--release`, one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test ashift_gate \
//!   -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Every rendering test exports `org.darktable` preferences before the
//! first and after the last `darktable-cli` run and requires the pair
//! byte-identical; baseline runs are isolated (`--configdir/--cachedir/
//! --tmpdir` plus an empty `XDG_DATA_HOME`).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::similar_names, clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::roi_log::{Roi5, parse_roi_lines};
use lightamer_cli::bench;
use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::raw_input::RawFileSource;
use lightamer_cli::xmp::{self, AshiftParams, FlipParams};
use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::{Map, Value, json};

/// One gate sample: file name under the CC0 corpus plus its decoded size.
struct Sample {
    file: &'static str,
    width: u32,
    height: u32,
}

const DNG22: Sample = Sample {
    file: "5G4A9394-compressed-lossless.DNG",
    width: 5760,
    height: 3840,
};

const A7R5: Sample = Sample {
    file: "7RM5-LosslessCompressedLarge.ARW",
    width: 9568,
    height: 6376,
};

/// A7R IV portrait capture, EXIF orientation 8 (the sample file name is
/// `ColorChecker.ARW`; the body is ILCE-7RM4).
const CHECKER: Sample = Sample {
    file: "ColorChecker.ARW",
    width: 9568,
    height: 6376,
};

/// One pixel variant: the manual ashift cells both sides share.
#[derive(Clone, Copy)]
struct Variant {
    name: &'static str,
    ashift: AshiftParams,
    /// Explicit flip bits, written to both the probe and the baseline XMP.
    flip: Option<u32>,
}

#[allow(clippy::too_many_arguments)] // Mirrors the C params table.
const fn ashift_cells(
    rotation: f32,
    lensshift_v: f32,
    lensshift_h: f32,
    shear: f32,
    f_length: f32,
    crop_factor: f32,
    orthocorr: f32,
    aspect: f32,
    mode: i32,
    cl: f32,
    cr: f32,
    ct: f32,
    cb: f32,
) -> AshiftParams {
    AshiftParams {
        rotation,
        lensshift_v,
        lensshift_h,
        shear,
        f_length,
        crop_factor,
        orthocorr,
        aspect,
        mode,
        cl,
        cr,
        ct,
        cb,
    }
}

fn variants_22mp() -> [Variant; 6] {
    [
        Variant {
            name: "rot3",
            ashift: ashift_cells(
                3.0, 0.0, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0,
            ),
            flip: None,
        },
        Variant {
            name: "vshift",
            ashift: ashift_cells(
                0.0, 0.2, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0,
            ),
            flip: None,
        },
        Variant {
            name: "both-shift",
            ashift: ashift_cells(
                0.0, 0.15, -0.2, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0,
            ),
            flip: None,
        },
        Variant {
            name: "shear",
            ashift: ashift_cells(
                0.0, 0.0, 0.0, 0.1, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0,
            ),
            flip: None,
        },
        Variant {
            name: "specific-box",
            ashift: ashift_cells(
                0.0, 0.0, 0.0, 0.0, 50.0, 1.5, 80.0, 1.25, 1, 0.05, 0.95, 0.1, 0.9,
            ),
            flip: None,
        },
        Variant {
            name: "near-soft",
            ashift: ashift_cells(
                15.0, 1.0, -0.8, 0.4, 24.0, 1.6, 60.0, 1.4, 1, 0.0, 1.0, 0.0, 1.0,
            ),
            flip: None,
        },
    ]
}

/// The 61 MP compound variant: 2-degree rotation plus the vertical shift,
/// generic mode (the same cells as the 22 MP rot3/vshift variants combined).
fn rotation_and_shift(flip: Option<u32>, name: &'static str) -> Variant {
    Variant {
        name,
        ashift: ashift_cells(
            2.0, 0.2, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0,
        ),
        flip,
    }
}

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
        "lightamer-ashift-gate-{tag}-{}-{nanos}",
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
    assert!(
        status.success(),
        "defaults export org.darktable failed ({status}); refusing to run darktable"
    );
}

/// Writes one variant's XMP beside the work dir: the ashift entry plus an
/// explicit flip entry when the variant uses one (no reliance on the
/// baseline's EXIF auto-orientation while an ashift XMP is present).
fn write_variant_xmp(sample: &Sample, variant: &Variant, work: &Path) -> PathBuf {
    let flip = variant.flip.map(FlipParams::from_bits);
    let mut entries: Vec<&dyn xmp::DtParamsEncoder> = vec![&variant.ashift];
    if let Some(flip) = flip.as_ref() {
        entries.push(flip);
    }
    let doc = xmp::emit_xmp(sample.file, &entries);
    let path = work.join(format!("{}-{}.xmp", sample.file, variant.name));
    std::fs::write(&path, &doc).expect("write variant xmp");
    path
}

/// Runs the baseline, capturing both streams; `pipe_log` adds `-d pipe`
/// right after `--threads 1` (the export log gate). Returns
/// `(stdout, stderr)`.
fn run_baseline_capture(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
    pipe_log: bool,
) -> (String, String) {
    let stem = out.file_stem().expect("stem").to_string_lossy();
    let config = work.join(format!("cfg-{stem}"));
    let cache = work.join(format!("cache-{stem}"));
    let tmp = work.join(format!("tmp-{stem}"));
    let xdg = work.join(format!("xdg-{stem}"));
    for dir in [&config, &cache, &tmp, &xdg] {
        std::fs::create_dir_all(dir).expect("isolation dir");
    }
    let mut cmd = Command::new(binary);
    cmd.arg(sample);
    if let Some(xmp) = xmp {
        cmd.arg(xmp);
    }
    cmd.arg(out)
        .args(["--out-ext", "png", "--core", "--threads", "1"]);
    if pipe_log {
        cmd.args(["-d", "pipe"]);
    }
    cmd.arg("--configdir")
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
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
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
    (stdout, stderr)
}

fn run_baseline(binary: &Path, sample: &Path, xmp: Option<&Path>, out: &Path, work: &Path) {
    let (stdout, _stderr) = run_baseline_capture(binary, sample, xmp, out, work, false);
    // The export log is off here; a silent `-d` switch must not hide.
    let _ = stdout;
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

// ---------------------------------------------------------------------------
// Shifted comparison (geometry allows a one-pixel search; radius fixed at 1).
// ---------------------------------------------------------------------------

/// One offset's residual statistics over the overlap rectangle.
#[derive(Debug, Clone)]
struct Residual {
    dx: i32,
    dy: i32,
    samples: u64,
    mean_lsb: f64,
    max_lsb: u16,
    p50: u16,
    p95: u16,
    p99: u16,
    in_tol_frac: f64,
    mean_ch_a: [f64; 3],
    mean_ch_b: [f64; 3],
}

/// The tolerance in 16-bit LSB, derived from the comparator's normalized
/// default so the two can never drift apart (currently 257 LSB16).
fn tol_lsb() -> f64 {
    f64::from(u16::MAX) * cmp::DEFAULT_TOL
}

/// Compares `ours(x,y)` against `theirs(x+dx, y+dy)` over their overlap
/// rectangle; `None` when the offset leaves no overlap.
fn residual(ours: &cmp::Image, theirs: &cmp::Image, dx: i32, dy: i32) -> Option<Residual> {
    let x0 = i64::from(-dx).max(0);
    let x1 = (i64::from(ours.width)).min(i64::from(theirs.width) - i64::from(dx));
    let y0 = i64::from(-dy).max(0);
    let y1 = (i64::from(ours.height)).min(i64::from(theirs.height) - i64::from(dy));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut hist = vec![0u64; 65536];
    let mut sum = 0u128;
    let mut count = 0u64;
    let mut pixels = 0u64;
    let mut ch_a = [0u128; 3];
    let mut ch_b = [0u128; 3];
    for y in y0..y1 {
        for x in x0..x1 {
            let a_row = usize::try_from(y).ok()? * ours.width as usize;
            let b_row = usize::try_from(y + i64::from(dy)).ok()? * theirs.width as usize;
            let a_at = (a_row + usize::try_from(x).ok()?) * 3;
            let b_at = (b_row + usize::try_from(x + i64::from(dx)).ok()?) * 3;
            pixels += 1;
            for channel in 0..3 {
                let av = ours.samples[a_at + channel];
                let bv = theirs.samples[b_at + channel];
                let diff = av.abs_diff(bv);
                hist[diff as usize] += 1;
                sum += u128::from(diff);
                count += 1;
                ch_a[channel] += u128::from(av);
                ch_b[channel] += u128::from(bv);
            }
        }
    }
    if count == 0 {
        return None;
    }
    let quantile = |fraction: f64| -> u16 {
        let target = (fraction * count as f64).ceil() as u64;
        let mut seen = 0u64;
        for (value, bin) in hist.iter().enumerate() {
            seen += bin;
            if seen >= target {
                return u16::try_from(value).unwrap_or(u16::MAX);
            }
        }
        u16::MAX
    };
    let tol_bin = tol_lsb().ceil() as usize;
    let in_tol = hist[..=tol_bin].iter().sum::<u64>();
    let scale = count as f64;
    Some(Residual {
        dx,
        dy,
        samples: count,
        mean_lsb: sum as f64 / scale,
        max_lsb: quantile(1.0),
        p50: quantile(0.50),
        p95: quantile(0.95),
        p99: quantile(0.99),
        in_tol_frac: in_tol as f64 / scale,
        mean_ch_a: ch_a.map(|value| value as f64 / (pixels as f64 * 65535.0)),
        mean_ch_b: ch_b.map(|value| value as f64 / (pixels as f64 * 65535.0)),
    })
}

/// Searches the nine `-1/0/+1` offsets; best = lowest mean, then smallest
/// shift. Returns the best and every offset's statistics.
fn best_alignment(ours: &cmp::Image, theirs: &cmp::Image) -> (Residual, Vec<Residual>) {
    let mut all = Vec::new();
    for dy in -1..=1 {
        for dx in -1..=1 {
            if let Some(stats) = residual(ours, theirs, dx, dy) {
                all.push(stats);
            }
        }
    }
    assert!(!all.is_empty(), "no offset leaves an overlap");
    let mut best = all[0].clone();
    for stats in &all[1..] {
        let rank = (stats.mean_lsb, stats.dx.abs() + stats.dy.abs());
        let best_rank = (best.mean_lsb, best.dx.abs() + best.dy.abs());
        if rank < best_rank {
            best = stats.clone();
        }
    }
    (best, all)
}

fn coverage(ours: &cmp::Image, theirs: &cmp::Image, stats: &Residual) -> f64 {
    let x0 = i64::from(-stats.dx).max(0);
    let x1 = (i64::from(ours.width)).min(i64::from(theirs.width) - i64::from(stats.dx));
    let y0 = i64::from(-stats.dy).max(0);
    let y1 = (i64::from(ours.height)).min(i64::from(theirs.height) - i64::from(stats.dy));
    let overlap = (x1 - x0).max(0) * (y1 - y0).max(0);
    let smaller = (i64::from(ours.width) * i64::from(ours.height))
        .min(i64::from(theirs.width) * i64::from(theirs.height));
    overlap as f64 / smaller as f64
}

/// The four hard gates at the best offset.
fn assert_four_gates(ours: &cmp::Image, theirs: &cmp::Image, best: &Residual, label: &str) {
    assert_eq!(ours.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(theirs.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(ours.channels, 3, "{label}: hard gate 1: RGB channels");
    assert_eq!(theirs.channels, 3, "{label}: hard gate 1: RGB channels");
    assert!(
        ours.width.abs_diff(theirs.width) <= 1 && ours.height.abs_diff(theirs.height) <= 1,
        "{label}: hard gate 1: sizes {}x{} vs {}x{} differ by more than one pixel",
        ours.width,
        ours.height,
        theirs.width,
        theirs.height
    );
    assert!(
        best.mean_lsb < 1.0,
        "{label}: hard gate 2: mean_lsb {}",
        best.mean_lsb
    );
    assert!(
        best.in_tol_frac > 0.9999,
        "{label}: hard gate 3: in_tol {}",
        best.in_tol_frac
    );
    for (channel, (a, b)) in best.mean_ch_a.iter().zip(&best.mean_ch_b).enumerate() {
        let delta = (a - b).abs();
        assert!(
            delta < 1.0 / 255.0,
            "{label}: hard gate 4: channel {channel} mean delta {delta} >= 1/255"
        );
    }
}

/// Prints one variant's statistics (the report copies these lines).
fn print_residual(label: &str, best: &Residual, all: &[Residual], cover: f64) {
    for stats in all {
        eprintln!(
            "ashift-gate: {label} offset ({},{}): n={} mean={:.6} in_tol={:.9} max={} p99={} p95={} p50={}",
            stats.dx,
            stats.dy,
            stats.samples,
            stats.mean_lsb,
            stats.in_tol_frac,
            stats.max_lsb,
            stats.p99,
            stats.p95,
            stats.p50
        );
    }
    eprintln!(
        "ashift-gate: {label} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} coverage={:.6} ch_delta=[{:.3e},{:.3e},{:.3e}]",
        best.dx,
        best.dy,
        best.mean_lsb,
        best.max_lsb,
        best.p99,
        best.p95,
        best.p50,
        best.in_tol_frac,
        cover,
        (best.mean_ch_a[0] - best.mean_ch_b[0]).abs(),
        (best.mean_ch_a[1] - best.mean_ch_b[1]).abs(),
        (best.mean_ch_a[2] - best.mean_ch_b[2]).abs()
    );
    if (best.dx, best.dy) != (0, 0) {
        eprintln!(
            "ashift-gate: {label} WARNING non-zero best offset ({},{}); recorded (pass rule: listed in the report)",
            best.dx, best.dy
        );
    }
}

// ---------------------------------------------------------------------------
// Pixel gate.
// ---------------------------------------------------------------------------

/// One variant end to end: probe, size-first, baseline, shifted gates.
fn run_pixel_variant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) -> Residual {
    let ours = work.join(format!("ours-{}.png", variant.name));
    let theirs = work.join(format!("dt-{}.png", variant.name));
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours.clone(),
        with_gamma: false,
        with_lens: false,
        flip: variant.flip,
        crop: None,
        ashift: Some(variant.ashift),
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{}: product {id} rendered with notices: {notices:?}",
            variant.name
        );
    }
    let ashift_calls = report
        .nodes
        .iter()
        .find(|(id, _, _)| id == "ashift")
        .map(|(_, calls, _)| *calls)
        .expect("ashift ran");
    assert_eq!(ashift_calls, 1, "{}: whole-frame ashift", variant.name);
    let xmp = write_variant_xmp(sample, variant, work);
    run_baseline(binary, sample_file, Some(&xmp), &theirs, work);
    let ours_image = cmp::read_png(&ours).expect("read ours");
    let theirs_image = cmp::read_png(&theirs).expect("read theirs");
    assert_eq!(
        (ours_image.width, ours_image.height),
        (report.width, report.height),
        "{}: probe size matches its PNG",
        variant.name
    );
    eprintln!(
        "ashift-gate: {} sizes ours={}x{} dt={}x{}",
        variant.name, ours_image.width, ours_image.height, theirs_image.width, theirs_image.height
    );
    let (best, all) = best_alignment(&ours_image, &theirs_image);
    let cover = coverage(&ours_image, &theirs_image, &best);
    assert!(
        cover >= 0.99,
        "{}: overlap coverage {cover} below 0.99",
        variant.name
    );
    print_residual(variant.name, &best, &all, cover);
    assert_four_gates(&ours_image, &theirs_image, &best, variant.name);
    best
}

/// Mean LSB over the centered window both images share (cross discriminant;
/// the two frames have different sizes, so only the centre is comparable).
fn central_mean_lsb(a: &cmp::Image, b: &cmp::Image) -> f64 {
    let width = a.width.min(b.width);
    let height = a.height.min(b.height);
    let ax = (a.width - width) / 2;
    let ay = (a.height - height) / 2;
    let bx = (b.width - width) / 2;
    let by = (b.height - height) / 2;
    let mut sum = 0u128;
    let mut count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a_at = (((ay + y) * a.width + ax + x) * 3) as usize;
            let b_at = (((by + y) * b.width + bx + x) * 3) as usize;
            for channel in 0..3 {
                sum += u128::from(a.samples[a_at + channel].abs_diff(b.samples[b_at + channel]));
                count += 1;
            }
        }
    }
    sum as f64 / count as f64
}

/// The cross discriminant: both sides move pixels with ashift, same order.
fn assert_cross_discriminant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) {
    let ours_on = work.join(format!("cross-ours-on-{}.png", variant.name));
    let ours_off = work.join("cross-ours-off.png");
    develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours_on.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: Some(variant.ashift),
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe with ashift");
    develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours_off.clone(),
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
    .expect("probe without ashift");
    let dt_on = work.join(format!("cross-dt-on-{}.png", variant.name));
    let dt_off = work.join("cross-dt-off.png");
    let xmp = write_variant_xmp(sample, variant, work);
    run_baseline(binary, sample_file, Some(&xmp), &dt_on, work);
    run_baseline(binary, sample_file, None, &dt_off, work);
    let ours = central_mean_lsb(
        &cmp::read_png(&ours_on).expect("ours on"),
        &cmp::read_png(&ours_off).expect("ours off"),
    );
    let theirs = central_mean_lsb(
        &cmp::read_png(&dt_on).expect("dt on"),
        &cmp::read_png(&dt_off).expect("dt off"),
    );
    eprintln!(
        "ashift-gate: cross {} ours={ours:.3} dt={theirs:.3} ratio={:.3}",
        variant.name,
        ours / theirs
    );
    assert!(
        ours > 1000.0 && theirs > 1000.0,
        "{}: cross discriminant means are too small ({ours:.3}, {theirs:.3})",
        variant.name
    );
    let ratio = ours / theirs;
    assert!(
        (0.25..=4.0).contains(&ratio),
        "{}: cross discriminant ratio {ratio} outside [0.25, 4]",
        variant.name
    );
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn ashift_22mp_matches_baseline() {
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "22mp");
    let work = temp_dir("22mp");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variants = variants_22mp();
    for variant in &variants {
        let _ = run_pixel_variant(&binary, &sample, &DNG22, variant, &work);
    }
    assert_cross_discriminant(&binary, &sample, &DNG22, &variants[0], &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// ROI log gate: baseline `-d pipe` lines vs our forward geometry.
// ---------------------------------------------------------------------------

fn geometry_lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_geom::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

/// The probe chain rebuilt for geometry: only ashift has params; every
/// other leg rides its identity defaults. Mirrors `develop_probe::chain`.
fn probe_mirror_nodes(variant: &Variant) -> Vec<PipeNode> {
    fn node(id: &str, params: Map<String, Value>) -> PipeNode {
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params,
            blend: None,
        }
    }
    vec![
        node(
            "rawprepare",
            Map::from_iter(
                ["left", "top", "right", "bottom"]
                    .map(|side| (side.to_owned(), json!({"type": "int", "value": 0}))),
            ),
        ),
        node("temperature", Map::new()),
        node("highlights", Map::new()),
        node("demosaic", Map::new()),
        node("ashift", develop_probe::ashift_params(&variant.ashift)),
        node("colorin", Map::new()),
        node("colorout", Map::new()),
    ]
}

/// Our forward geometry for `variant`: per-module `(output, input)`.
fn our_forward(image: &ImageInfo, variant: &Variant) -> BTreeMap<String, (Roi5, Roi5)> {
    let nodes = probe_mirror_nodes(variant);
    let base = GeomRoi::new(
        0,
        0,
        i32::try_from(image.width).expect("width"),
        i32::try_from(image.height).expect("height"),
        1.0,
    )
    .expect("base");
    let final_out = lightamer_pipeline::final_frame_for(
        &geometry_lookup,
        &nodes,
        image,
        PipeKind::Export,
        &base,
    )
    .expect("final frame");
    let mut state = PipeState::from_image(image);
    let chain = lightamer_pipeline::build_chain(
        &geometry_lookup,
        &nodes,
        image,
        &mut state,
        PipeKind::Export,
    )
    .expect("chain builds");
    let dims = lightamer_pipeline::dimensions(&chain, &base).expect("dimensions row walks");
    let geos = lightamer_pipeline::forward(&chain, &final_out, &dims).expect("forward threads");
    let mut map = BTreeMap::new();
    for (node, geo) in chain.iter().zip(geos.iter()) {
        let shape = |roi: &lightamer_geom::Roi| (roi.x, roi.y, roi.width, roi.height, roi.scale);
        map.insert(node.id.clone(), (shape(&geo.output), shape(&geo.input)));
    }
    map
}

fn assert_roi_five(ours: Roi5, theirs: Roi5, what: &str) {
    assert_eq!(
        (ours.0, ours.1, ours.2, ours.3, ours.4.to_bits()),
        (theirs.0, theirs.1, theirs.2, theirs.3, theirs.4.to_bits()),
        "{what}"
    );
}

/// One ROI variant: baseline `-d pipe` stdout vs our forward geometry.
fn run_roi_variant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) {
    let decoded = lightamer_decode::decode_file(sample_file).expect("decode facts");
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (_input, image) = decoded.pipe_input(extent).expect("pipe input");
    let ours = our_forward(&image, variant);
    let ours_png = work.join(format!("ours-roi-{}.png", variant.name));
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours_png.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: Some(variant.ashift),
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe");
    let theirs_png = work.join(format!("dt-roi-{}.png", variant.name));
    let xmp = write_variant_xmp(sample, variant, work);
    let (stdout, _stderr) =
        run_baseline_capture(binary, sample_file, Some(&xmp), &theirs_png, work, true);
    let lines = parse_roi_lines(&stdout).expect("parse roi log");
    // Closed world: the parsed op set is exactly this variant's set.
    let mut ops: Vec<&str> = lines.iter().map(|line| line.op.as_str()).collect();
    ops.sort_unstable();
    assert_eq!(
        ops,
        [
            "ashift",
            "demosaic",
            "finalscale",
            "highlights",
            "rawprepare"
        ],
        "{}: roi op set",
        variant.name
    );
    let ours_geo = ours.get("ashift").expect("our ashift node");
    let theirs_line = lines
        .iter()
        .find(|line| line.op == "ashift")
        .expect("baseline ashift line");
    assert_roi_five(
        ours_geo.0,
        theirs_line.output,
        &format!("{}: ashift output", variant.name),
    );
    assert_roi_five(
        ours_geo.1,
        theirs_line.input,
        &format!("{}: ashift input", variant.name),
    );
    eprintln!(
        "ashift-gate: roi {} ashift out={:?} in={:?} (ours == baseline)",
        variant.name, theirs_line.output, theirs_line.input
    );
    // Terminal three-way: helper final frame == our PNG == baseline PNG.
    let ours_image = cmp::read_png(&ours_png).expect("read ours png");
    let theirs_image = cmp::read_png(&theirs_png).expect("read theirs png");
    assert_eq!(
        (ours_image.width, ours_image.height),
        (report.width, report.height),
        "{}: our PNG matches the helper frame",
        variant.name
    );
    assert_eq!(
        (theirs_image.width, theirs_image.height),
        (report.width, report.height),
        "{}: baseline PNG matches the helper frame",
        variant.name
    );
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of -d pipe rendering"]
fn ashift_roi_log_matches_forward() {
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "roi");
    let work = temp_dir("roi");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    for variant in &variants_22mp() {
        run_roi_variant(&binary, &sample, &DNG22, variant, &work);
    }
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// 61 MP main variant (run only when the memory line allows; never auto-skip).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs the pinned binary, the CC0 A7R5 sample, and the runner's 61 MP line (available memory >= 4.5 GiB, swap used < 8.5 GB)"]
fn ashift_61mp_matches_baseline() {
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
    assert_sample_meta(&sample, &A7R5, 1, "61mp");
    let work = temp_dir("61mp");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let _ = run_pixel_variant(&binary, &sample, &A7R5, &variants_22mp()[0], &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// 61 MP compound gates (the runner's line: available memory >= 4.5 GiB,
// swap used < 8.5 GB).
// ---------------------------------------------------------------------------

/// The A7R5 frame with rotation and vertical shift, both sides.
#[test]
#[ignore = "needs the pinned binary, the CC0 A7R5 sample, the runner's 61 MP line (available memory >= 4.5 GiB, swap used < 8.5 GB), and minutes of rendering"]
fn ashift_61mp_chain_matches_baseline() {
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
    assert_sample_meta(&sample, &A7R5, 1, "61mp-chain");
    let work = temp_dir("61mp-chain");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variant = rotation_and_shift(None, "rot2-shift");
    let _ = run_pixel_variant(&binary, &sample, &A7R5, &variant, &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// The A7R IV portrait frame (EXIF 8) with the default flip plus ashift:
/// ours takes the explicit direction, the baseline autodetects it.
#[test]
#[ignore = "needs the pinned binary, the CC0 ColorChecker sample, the runner's 61 MP line (available memory >= 4.5 GiB, swap used < 8.5 GB), and minutes of rendering"]
fn ashift_61mp_flip_matches_baseline() {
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
    assert_sample_meta(&sample, &CHECKER, 8, "61mp-flip");
    let work = temp_dir("61mp-flip");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    // EXIF 8 resolves to dt orientation bits 6 (see flip_crop_gate); the
    // gate writes the same explicit entry to both sides.
    let variant = rotation_and_shift(Some(6), "flip8-rot2-shift");
    let _ = run_pixel_variant(&binary, &sample, &CHECKER, &variant, &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// Engine path: the settings instance through the engine vs the probe chain.
// ---------------------------------------------------------------------------

fn registry_source() -> SharedModuleSource {
    Arc::new(|id: &str| lightamer_registry::lookup_implemented(id))
}

/// One Export render through the engine over a real file, written with the
/// probe's own 16-bit writer so the two files compare byte for byte.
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
    let (width, height) = (image.width, image.height);
    let frame = lightamer_raster::Frame::from_parts(
        image.to_vec(),
        FrameExtent::new(0, 0, width, height),
        PixelFormat::RgbaF32Premul,
    )
    .expect("reframe");
    develop_probe::write_rgb16_png(out, &frame).expect("write png");
    (width, height)
}

/// The settings instance through the engine and the probe chain, same 13
/// cells, on the 22 MP DNG: sizes and file bytes must agree.
#[test]
#[ignore = "needs the CC0 22 MP DNG and two 22 MP renders (engine + probe)"]
fn ashift_engine_export_matches_probe() {
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "engine");
    let work = temp_dir("engine");
    let ours = work.join("ours-engine.png");
    let probed = work.join("probe-engine.png");
    let variant = rotation_and_shift(None, "engine");
    let patch = develop_probe::ashift_params(&variant.ashift);
    let photo = sample.to_string_lossy().into_owned();
    let (width, height) = run_engine_export(
        &sample,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [photo], "module": "ashift", "multi": 0,
                             "patch": patch}),
                )
                .expect("set ashift");
        },
        &ours,
    );
    let report = develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: probed.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: Some(variant.ashift),
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe");
    assert_eq!(
        (width, height),
        (report.width, report.height),
        "engine and probe sizes"
    );
    assert_eq!(
        std::fs::read(&ours).expect("read engine png"),
        std::fs::read(&probed).expect("read probe png"),
        "engine export and probe are not byte-identical"
    );
    eprintln!("ashift-gate: engine == probe at {width}x{height}");
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// 61 MP engine path: the settings instance through the engine vs the probe.
// These two gates never invoke `defaults` or `darktable-cli` (engine vs
// probe only), so the preference-export rule above applies to the baseline
// gates, not to them.
// ---------------------------------------------------------------------------

/// The 61 MP memory line: available memory >= 5.0 GiB and swap used < 8.5 GB.
///
/// The tower measured this gate's peak RSS with `/usr/bin/time -l` on
/// 2026-12-14: 5.67 GiB for `ashift_engine_export_61mp_chain_matches_probe`
/// and 6.10 GiB for `ashift_engine_export_61mp_matches_probe`; the 2026-12-10
/// reading was 5091 MB. The line is 5.0 GiB because the user's ruling is that
/// the gates must open on a machine at its lowest footprint (the measured
/// available-memory floor is 5.04-5.30 GiB); the ~1.1 GiB between the line and
/// the peak is left to compression and swap, with `GATE_SWAP_USED_MB_MAX` and
/// the runner's own 9 GiB live sample as the backstop. Starting these two
/// gates at that floor has not been measured yet.
///
/// It replaces `memory_pressure`'s free percentage, which is not a line: after
/// any heavy run the compressed pages do not come back, so the percentage
/// stays low (one 3.8 GiB 22 MP gate took it from 64% to 41-50% on 2026-12-14)
/// while available memory does not move (5.0-5.2 GiB before and after). The
/// percentage remains only the `Scripts/machine-guard.sh` G2 floor.
const GATE_AVAIL_GIB_MIN: f64 = 5.0;
const GATE_SWAP_USED_MB_MAX: f64 = 8_500.0;

/// The 61 MP memory line, sampled live: available memory in GiB (`vm_stat`'s
/// free + inactive + speculative pages, the reading `AGENTS.md` fixed as the
/// machine line on 2026-12-14) and `vm.swapusage`'s used megabytes (decimals
/// kept).
fn memory_reading() -> (Option<f64>, Option<f64>) {
    let avail_gib = Command::new("vm_stat")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| {
            let mut pages = 0_u64;
            for key in ["Pages free:", "Pages inactive:", "Pages speculative:"] {
                let line = text
                    .lines()
                    .find(|line| line.trim_start().starts_with(key))?;
                let digits: String = line.chars().filter(char::is_ascii_digit).collect();
                pages += digits.parse::<u64>().ok()?;
            }
            Some(pages as f64 * 16384.0 / 1_073_741_824.0)
        });
    let swap_used_mb = Command::new("sysctl")
        .args(["-n", "vm.swapusage"])
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| {
            let words: Vec<&str> = text.split_whitespace().collect();
            let used = words.iter().position(|word| *word == "used")? + 2;
            words.get(used)?.trim_end_matches('M').parse().ok()
        });
    (avail_gib, swap_used_mb)
}

/// One memory-line sample rendered for `eprintln!`.
fn describe_memory(avail: Option<f64>, swap_used: Option<f64>) -> String {
    let avail = avail.map_or_else(
        || "unreadable".to_owned(),
        |value| format!("{value:.2} GiB"),
    );
    let swap = swap_used.map_or_else(
        || "unreadable".to_owned(),
        |value| format!("{value:.2} MiB"),
    );
    format!("avail={avail} swap_used={swap}")
}

/// A missing reading closes the line too: never run a 61 MP render blind.
fn memory_line_open(avail: Option<f64>, swap_used: Option<f64>) -> bool {
    avail.is_some_and(|value| value >= GATE_AVAIL_GIB_MIN)
        && swap_used.is_some_and(|value| value < GATE_SWAP_USED_MB_MAX)
}

/// The engine's default retention cap (`EngineConfig::default().kept_bytes_limit`)
/// is 1 GiB. The rotated 61 MP frames here, 1,086,414,336 B and 1,129,180,304 B,
/// exceed it, so their delivered export is evicted before `rendered_image` can
/// hand it back; the unrotated 61 MP frame (976,089,088 B) does not. This gate
/// raises the cap to four planes — the exported frame is the subject here, not
/// the retention policy. Raising it here does not mean those frames are
/// retrievable under the default cap: they are not (finding logged in the ASH61
/// report, "product finding").
const GATE_KEPT_BYTES_LIMIT: u64 = 4 * 1024 * 1024 * 1024;

/// One Export render through the engine over a real file with the retention
/// cap raised for a 61 MP frame, written with the probe's own 16-bit writer
/// so the two files compare byte for byte. `run_engine_export` cannot be
/// reused here: it builds its engine with the default cap.
fn run_engine_export_retained(
    sample: &Path,
    setup: impl FnOnce(&mut Engine),
    out: &Path,
) -> (u32, u32) {
    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    engine.set_module_source(registry_source());
    engine.set_render_config(lightamer_engine::EngineConfig {
        kept_bytes_limit: GATE_KEPT_BYTES_LIMIT,
        ..lightamer_engine::EngineConfig::default()
    });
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
    let status = engine
        .job(job)
        .map_or_else(|| "unknown".to_owned(), |info| format!("{:?}", info.status));
    let image = engine
        .rendered_image(&photo, RenderKind::Export)
        .unwrap_or_else(|| panic!("engine render produced no pixels (job status {status})"));
    let (width, height) = (image.width, image.height);
    let frame = lightamer_raster::Frame::from_parts(
        image.to_vec(),
        FrameExtent::new(0, 0, width, height),
        PixelFormat::RgbaF32Premul,
    )
    .expect("reframe");
    develop_probe::write_rgb16_png(out, &frame).expect("write png");
    (width, height)
}

/// One 61 MP engine-path gate: sample the memory line, render the settings
/// instance through the engine, render the probe chain over the same cells,
/// then require equal sizes and byte-identical PNGs. The engine-side cells
/// are a parameter so a reverse control can perturb them alone; timing is
/// printed, never asserted.
fn run_engine_61mp_gate(tag: &str, variant: &Variant, engine_ashift: AshiftParams) {
    let sample = sample_path(&A7R5);
    assert!(sample.is_some(), "missing CC0 sample {}", A7R5.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &A7R5, 1, tag);
    let (avail, swap_used) = memory_reading();
    eprintln!(
        "ashift-gate: {tag} memory line before ({})",
        describe_memory(avail, swap_used)
    );
    if !memory_line_open(avail, swap_used) {
        eprintln!(
            "ashift-gate: SKIPPED below memory line ({})",
            describe_memory(avail, swap_used)
        );
        return;
    }
    let work = temp_dir(tag);
    let ours = work.join("our-engine.png");
    let probed = work.join("probe-chain.png");
    let photo = sample.to_string_lossy().into_owned();
    let cells = develop_probe::ashift_params(&engine_ashift);
    let start = Instant::now();
    let (width, height) = run_engine_export_retained(
        &sample,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [photo], "module": "ashift", "multi": 0,
                             "patch": cells}),
                )
                .expect("set ashift");
        },
        &ours,
    );
    let engine_secs = start.elapsed().as_secs_f64();
    let report = develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: probed.clone(),
        with_gamma: false,
        with_lens: false,
        flip: variant.flip,
        crop: None,
        ashift: Some(variant.ashift),
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    })
    .expect("probe");
    let probe_secs = report.total_ms / 1000.0;
    for (id, calls, _) in &report.nodes {
        if id == "demosaic" || id == "ashift" {
            eprintln!("ashift-gate: {tag} probe {id} whole-frame calls = {calls}");
        }
    }
    eprintln!(
        "ashift-gate: {tag} engine export took {engine_secs:.1} s, probe took {probe_secs:.1} s (total {:.1} s)",
        engine_secs + probe_secs
    );
    let (avail, swap_used) = memory_reading();
    eprintln!(
        "ashift-gate: {tag} memory line after ({})",
        describe_memory(avail, swap_used)
    );
    assert_eq!(
        (width, height),
        (report.width, report.height),
        "{tag}: engine and probe sizes"
    );
    assert_eq!(
        std::fs::read(&ours).expect("read engine png"),
        std::fs::read(&probed).expect("read probe png"),
        "{tag}: engine export and probe are not byte-identical"
    );
    eprintln!("ashift-gate: {tag} engine == probe at {width}x{height}");
    std::fs::remove_dir_all(&work).ok();
}

/// The 61 MP main variant through the engine settings instance and the
/// probe chain, same 13 cells: sizes and file bytes must agree.
#[test]
#[ignore = "needs the CC0 A7R5 sample, the 61 MP memory line (available memory >= 5.0 GiB, swap used < 8.5 GB), and two 61 MP renders (engine + probe)"]
fn ashift_engine_export_61mp_matches_probe() {
    let variant = variants_22mp()[0];
    run_engine_61mp_gate("61mp-engine", &variant, variant.ashift);
}

/// The 61 MP rotation + vertical shift chain through the engine settings
/// instance and the probe chain: sizes and file bytes must agree.
#[test]
#[ignore = "needs the CC0 A7R5 sample, the 61 MP memory line (available memory >= 5.0 GiB, swap used < 8.5 GB), and two 61 MP chain renders (engine + probe)"]
fn ashift_engine_export_61mp_chain_matches_probe() {
    let variant = rotation_and_shift(None, "rot2-shift");
    run_engine_61mp_gate("61mp-chain-engine", &variant, variant.ashift);
}

// ---------------------------------------------------------------------------
// Session-store round trip (fast: synthetic frame, no baseline binary).
// ---------------------------------------------------------------------------

/// Renders one `[ashift]` chain from a params object and returns the PNG
/// bytes (deterministic writer, so bytes compare end to end).
fn render_ashift_png(params: &Map<String, Value>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 48;
    let image = ImageInfo::new(WIDTH, HEIGHT, ColorSpace::Rgb);
    let lookup = |id: &str| lightamer_iop_geom::lookup_implemented(id);
    let nodes = [PipeNode {
        id: "ashift".to_owned(),
        multi: 0,
        params: params.clone(),
        blend: None,
    }];
    let base = GeomRoi::new(0, 0, 64, 48, 1.0)?;
    let final_out =
        lightamer_pipeline::final_frame_for(&lookup, &nodes, &image, PipeKind::Full, &base)?;
    let pixels: Vec<f32> = (0..WIDTH as usize * HEIGHT as usize * 4)
        .map(|index| (index % 251) as f32 * 0.004 + (index / 251) as f32 * 0.0001)
        .collect();
    let input = Frame::from_parts(
        pixels,
        FrameExtent::new(0, 0, WIDTH, HEIGHT),
        PixelFormat::RgbaF32Premul,
    )?;
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
    let no_cancel = || false;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request)?;
    let dir = lightamer_cli::util::make_temp_dir("lightamer-ashift-render")?;
    let path = dir.join("frame.png");
    develop_probe::write_rgb16_png(&path, out.frame())?;
    let bytes = std::fs::read(&path)?;
    std::fs::remove_dir_all(&dir).ok();
    Ok(bytes)
}

/// The real `ashift` description for the engine's parameter validation.
fn ashift_desc(id: &str) -> Option<lightamer_iop_traits::ParamsDesc> {
    if id == "ashift" {
        lightamer_iop_geom::lookup_implemented(id).map(|module| module.desc().params)
    } else {
        Some(lightamer_iop_traits::ParamsDesc::unset())
    }
}

#[test]
fn ashift_settings_round_trip_through_the_session_store() -> Result<(), Box<dyn std::error::Error>>
{
    let parent = lightamer_cli::util::make_temp_dir("lightamer-ashift-session")?;
    let setup = bench::bench_setup(&parent, "Ashift", 1)?;
    let params = variants_22mp()[4].ashift;
    let cells = develop_probe::ashift_params(&params);
    let root = setup.root.to_string_lossy().into_owned();

    let mut engine = Engine::new();
    engine.set_param_lookup(ashift_desc);
    engine.execute("session.open", &json!({"path": &root}))?;
    let id = engine
        .photo_ids()
        .first()
        .cloned()
        .ok_or("session holds no photo")?;
    engine.execute(
        "develop.set",
        &json!({"ids": [&id], "module": "ashift", "multi": 0, "patch": Value::Object(cells.clone())}),
    )?;
    let before = engine
        .photo_settings(&id)
        .ok_or("no settings after set")?
        .canonical_json()?;
    engine.execute("session.close", &json!({}))?;

    let mut engine = Engine::new();
    engine.set_param_lookup(ashift_desc);
    engine.execute("session.open", &json!({"path": &root}))?;
    let after = engine
        .photo_settings(&id)
        .ok_or("no settings after reopen")?
        .canonical_json()?;
    assert_eq!(before, after, "canonical settings must survive the store");
    // Values, not text: f32 inputs widen to f64 exactly, and the canonical
    // decimal text round-trips those f64 values.
    let settings: Value = serde_json::from_str(&after)?;
    let instance = settings["instances"]
        .as_array()
        .ok_or("instances is not an array")?
        .iter()
        .find(|instance| instance["module"] == "ashift")
        .ok_or("ashift instance missing")?;
    let read_back = instance["params"]
        .as_object()
        .ok_or("ashift params missing")?;
    assert_eq!(
        Value::Object(read_back.clone()),
        Value::Object(cells.clone())
    );
    let original = render_ashift_png(&cells)?;
    let restored = render_ashift_png(read_back)?;
    assert_eq!(original, restored, "read-back params render identical PNG");
    engine.execute("session.close", &json!({}))?;
    std::fs::remove_dir_all(&parent).ok();
    Ok(())
}
