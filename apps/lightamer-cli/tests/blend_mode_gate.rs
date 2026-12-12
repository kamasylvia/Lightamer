// SPDX-License-Identifier: GPL-3.0-or-later
//! The B14-2c oracle gate: the twelve blend modes end to end against the
//! self-built `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin, over
//! the CC0 22 MP DNG.
//!
//! Two stage legs, because the blend operator runs in the module's own
//! space: a display-RGB leg (`rgbcurve`, an S curve crossing the diagonal)
//! and a Lab leg (`tonecurve`, the RGB-linked L curve). Each leg renders the
//! twelve `BlendMode::ALL` modes uniformly at 50% opacity, plus two drawn
//! circle-mask variants on the module the mask machinery was proven on:
//! `exposure` +1 EV for RGB (multiply and the normal2 reference) and
//! `tonecurve` for Lab (softlight and normal2). The XMP carries the entry's
//! own v15 blob (`BlendParams::uniform/shaped(...).with_blend_mode`); the
//! probe hangs the same mode on the node via `--blend`. Per variant: exact
//! chain order, one whole-frame call, nine-offset alignment, the four hard
//! gates, and a PNG sha256 record.
//!
//! Why the RGB leg is not `exposure` (the discriminant design): at 50%
//! `lighten = a(1-m) + max(a,b)m`, `darken = a(1-m) + min(a,b)m` and
//! `difference2 = a(1-m) + |a-b|m`. `exposure` +1 EV makes the module output
//! never darker than its input (b >= a), so `lighten` collapses onto normal2
//! and `darken` onto `difference2` pixel for pixel: a lighten wired as normal
//! would still pass, and no pure exposure stage can separate darken from
//! difference2. The S curve crosses the diagonal (b < a in the shadows,
//! b > a in the midtones and again near white), so the twelve separate.
//! The baseline side is required to show the mode took effect: every
//! non-normal2 variant compares the baseline's `mode@50` against the
//! baseline's `normal2@50` (grid mean >= 1 LSB16), and the cross cells
//! `ours(normal2)` vs `dt(mode)` / `ours(mode)` vs `dt(normal2)` must fail
//! too. `bounded` is report-only: it differs from normal2 only where the
//! lerp leaves [0, 1], and the export clamps anyway. The RGB leg additionally
//! pins `ours(darken)` vs `dt(difference2)` and the mirror cell.
//!
//! Discriminant comparisons use a sparse stride-8 grid (raw u16 channels,
//! ~2 MB per image) kept beside the full renders, so the twenty-eight 22 MP
//! PNGs never accumulate in memory; the full-frame four-gate pass reads one
//! pair at a time.
//!
//! `#[ignore]` on the rendering gates. Run explicitly (prefer `--release`,
//! one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test blend_mode_gate \
//!   -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `LIGHTAMER_BLEND_MODE_GATE_VARIANT=<name>` runs one pixel variant (the
//! reverse-control hook); without it every variant and the discriminant
//! matrix run. Names: `rgbcurve-<mode>`, `rgbcurve-masked-<mode>`,
//! `tonecurve-<mode>`, `tonecurve-masked-<mode>` (serde names), and the
//! engine pairs `engine-exposure-multiply` / `engine-tonecurve-softlight`.
//!
//! Every rendering test exports `org.darktable` preferences before the
//! first and after the last `darktable-cli` run and requires the pair
//! byte-identical; baseline runs are isolated (`--configdir/--cachedir/
//! --tmpdir` plus an empty `XDG_DATA_HOME`).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::similar_names, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_blend::BlendMode;
use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest, exposure_params};
use lightamer_cli::raw_input::RawFileSource;
use lightamer_cli::xmp::{
    self, BlendColorspace, BlendEntry, BlendParams, CircleMask, ExposureParams, MaskGroup,
    MaskMember, MaskShape, RgbCurveParams, ToneCurveParams,
};
use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
use serde_json::json;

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

/// Blend opacity every variant uses. 50 is where the operators separate
/// widest (at 0 every mode reads as the input, at 100 as the module output).
const OPACITY: f64 = 50.0;

/// Sparse-discriminant grid stride in pixels (both axes).
const GRID_STRIDE: usize = 8;

/// The stage a variant renders through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    /// `rgbcurve`, linked S curve, display-RGB blend.
    Rgb,
    /// `tonecurve`, RGB-linked L, Lab blend.
    Lab,
    /// `exposure` +1 EV, uniform display-RGB blend (the engine pair's probe
    /// side; the uniform exposure stage is where lighten/darken collapse).
    Exposure,
    /// `exposure` +1 EV carrying a drawn circle, display-RGB blend.
    MaskedRgb,
    /// `tonecurve` carrying a drawn circle, Lab blend.
    MaskedLab,
}

impl Leg {
    fn module(self) -> &'static str {
        match self {
            Leg::Rgb => "rgbcurve",
            Leg::Exposure | Leg::MaskedRgb => "exposure",
            Leg::Lab | Leg::MaskedLab => "tonecurve",
        }
    }

    fn expected_order(self) -> [&'static str; 7] {
        match self {
            Leg::Rgb => [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "rgbcurve",
                "colorout",
            ],
            Leg::Exposure | Leg::MaskedRgb => [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "exposure",
                "colorin",
                "colorout",
            ],
            Leg::Lab | Leg::MaskedLab => [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "tonecurve",
                "colorout",
            ],
        }
    }
}

/// One pixel variant: the stage shape plus the blend operator.
#[derive(Debug, Clone, Copy)]
struct Variant {
    leg: Leg,
    mode: BlendMode,
}

impl Variant {
    fn name(self) -> String {
        let stem = match self.leg {
            Leg::Rgb => "rgbcurve",
            Leg::Exposure => "exposure",
            Leg::MaskedRgb => "exposure-masked",
            Leg::Lab => "tonecurve",
            Leg::MaskedLab => "tonecurve-masked",
        };
        format!("{stem}-{}", wire_name(self.mode))
    }
}

/// The serde wire name of a mode (the one blend name table).
fn wire_name(mode: BlendMode) -> String {
    match serde_json::to_value(mode) {
        Ok(serde_json::Value::String(name)) => name,
        other => panic!("blend mode {mode:?} has no serde name: {other:?}"),
    }
}

/// The RGB leg's shoulder curve, a linked S with two diagonal crossings.
/// The task's first fixture ((0,0) (0.4,0.3) (0.7,0.75) (1,1), the
/// rgbcurve gate's) put both crossings outside this sample's histogram:
/// the 22 MP DNG's curve inputs sit in ~0.15-0.45, where that fixture is
/// below the diagonal everywhere, so darken collapsed onto normal2
/// (measured discriminant mean 0.165 LSB16 < 1). These nodes put the
/// above-diagonal band (0-0.28, 0.48-0.6) and the below-diagonal band
/// (0.28-0.48) both inside the measured range.
fn rgb_curve() -> RgbCurveParams {
    let mut params = RgbCurveParams::defaults();
    let s = [
        (0.0f32, 0.0f32),
        (0.15, 0.25),
        (0.35, 0.3),
        (0.6, 0.65),
        (1.0, 1.0),
    ];
    for channel in &mut params.nodes {
        for (slot, &(x, y)) in channel.iter_mut().zip(s.iter()) {
            *slot = [x, y];
        }
    }
    params.num = [5, 5, 5];
    params.types = [2, 2, 2];
    params.autoscale = 0;
    params.compensate = 0;
    params.preserve = 1;
    params
}

/// The Lab leg's curve: `blend_gate::tone_rgb_linked`, the same fixture the
/// uniform-opacity gate proved against the baseline.
fn lab_curve() -> ToneCurveParams {
    let mut tonecurve = ToneCurveParams::defaults();
    let l: &[(f32, f32)] = &[(0.0, 0.0), (0.35, 0.28), (0.7, 0.72), (1.0, 1.0)];
    let id: &[(f32, f32)] = &[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)];
    for (ch, group) in [l, id, id].iter().enumerate() {
        for (k, &(x, y)) in group.iter().enumerate() {
            tonecurve.nodes[ch][k] = [x, y];
        }
        tonecurve.num[ch] = group.len() as i32;
    }
    tonecurve.types = [2, 2, 2];
    tonecurve.autoscale = 3;
    tonecurve.unbound = 1;
    tonecurve.preserve = 3;
    tonecurve
}

/// A circle at the frame center, radius 0.25, border 0.05
/// (`mask_gate::center_circle`).
fn center_circle() -> MaskGroup {
    MaskGroup {
        formid: 1,
        members: vec![MaskMember {
            formid: 2,
            name: "circle",
            shape: MaskShape::Circle(CircleMask {
                center: [0.5, 0.5],
                radius: 0.25,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        }],
        ..MaskGroup::default()
    }
}

/// The same circle as the probe's `MaskSpec` (`mask_gate::circle_variant`).
fn circle_spec() -> lightamer_blend::MaskSpec {
    lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Circle(lightamer_blend::mask::CircleShape {
            center: [0.5, 0.5],
            radius: 0.25,
            border: 0.05,
        }),
        opacity: 1.0,
        invert: false,
    }])
}

/// Every RGB-leg variant: twelve uniform modes plus the two masked cells.
fn rgb_variants() -> Vec<Variant> {
    let mut variants: Vec<Variant> = BlendMode::ALL
        .into_iter()
        .map(|mode| Variant {
            leg: Leg::Rgb,
            mode,
        })
        .collect();
    variants.extend([
        Variant {
            leg: Leg::MaskedRgb,
            mode: BlendMode::Multiply,
        },
        Variant {
            leg: Leg::MaskedRgb,
            mode: BlendMode::Normal2,
        },
    ]);
    variants
}

/// Every Lab-leg variant: twelve uniform modes plus the two masked cells.
fn lab_variants() -> Vec<Variant> {
    let mut variants: Vec<Variant> = BlendMode::ALL
        .into_iter()
        .map(|mode| Variant {
            leg: Leg::Lab,
            mode,
        })
        .collect();
    variants.extend([
        Variant {
            leg: Leg::MaskedLab,
            mode: BlendMode::SoftLight,
        },
        Variant {
            leg: Leg::MaskedLab,
            mode: BlendMode::Normal2,
        },
    ]);
    variants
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
        .join("Library/Application Support/Lightamer/TestRAW")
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
        "lightamer-blend-mode-gate-{tag}-{}-{nanos}",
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

fn run_baseline(binary: &Path, sample: &Path, xmp: Option<&Path>, out: &Path, work: &Path) {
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
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "darktable-cli failed ({}): {stderr}",
        output.status
    );
    assert!(
        !stderr.contains("can't open XMP"),
        "baseline refused the XMP: {stderr}"
    );
    assert!(
        !stderr.contains("stored blend params rejected"),
        "baseline rejected the blend blob: {stderr}"
    );
    assert!(
        !stderr.contains("bytes of points"),
        "baseline dropped a mask form with a wrong point blob: {stderr}"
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

// ---------------------------------------------------------------------------
// Shifted comparison (the template's four gates over the nine offsets).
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

/// The four hard gates at the best offset. Sizes are strictly equal here:
/// every caller renders geometry-preserving stages.
fn assert_four_gates(ours: &cmp::Image, theirs: &cmp::Image, best: &Residual, label: &str) {
    assert_eq!(ours.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(theirs.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(ours.channels, 3, "{label}: hard gate 1: RGB channels");
    assert_eq!(theirs.channels, 3, "{label}: hard gate 1: RGB channels");
    assert_eq!(
        (ours.width, ours.height),
        (theirs.width, theirs.height),
        "{label}: hard gate 1: sizes differ",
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

/// Prints one comparison's statistics (the report copies these lines).
fn print_residual(label: &str, best: &Residual, all: &[Residual], cover: f64) {
    for stats in all {
        eprintln!(
            "blend-mode-gate: {label} offset ({},{}): n={} mean={:.6} in_tol={:.9} max={} p99={} p95={} p50={}",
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
        "blend-mode-gate: {label} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} coverage={:.6} ch_delta=[{:.3e},{:.3e},{:.3e}]",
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
            "blend-mode-gate: {label} WARNING non-zero best offset ({},{}); recorded (pass rule: listed in the report)",
            best.dx, best.dy
        );
    }
}

// ---------------------------------------------------------------------------
// Sparse grids for the discriminant matrix (full frames never accumulate).
// ---------------------------------------------------------------------------

/// A stride-8 copy of one render: raw u16 channels, ~2 MB per 22 MP image.
struct Grid {
    width: usize,
    height: usize,
    samples: Vec<u16>,
}

impl Grid {
    /// Grid of a decoded image, sampling every `GRID_STRIDE`-th pixel.
    fn of(image: &cmp::Image) -> Self {
        let width = image.width as usize / GRID_STRIDE;
        let height = image.height as usize / GRID_STRIDE;
        let mut samples = Vec::with_capacity(width * height * 3);
        for gy in 0..height {
            let y = gy * GRID_STRIDE;
            for gx in 0..width {
                let x = gx * GRID_STRIDE;
                let at = (y * image.width as usize + x) * 3;
                samples.extend_from_slice(&image.samples[at..at + 3]);
            }
        }
        Self {
            width,
            height,
            samples,
        }
    }
}

/// One discriminant cell: mean absolute difference over the grid in 16-bit
/// LSB, plus the tail the report quotes.
struct Disc {
    mean: f64,
    max: u16,
    frac_ge1: f64,
}

fn disc(ours: &Grid, theirs: &Grid, label: &str, exempt: bool) -> Disc {
    assert_eq!(
        (ours.width, ours.height),
        (theirs.width, theirs.height),
        "{label}: grid sizes"
    );
    let mut sum = 0u64;
    let mut max = 0u16;
    let mut ge1 = 0u64;
    for (a, b) in ours.samples.iter().zip(&theirs.samples) {
        let delta = a.abs_diff(*b);
        sum += u64::from(delta);
        max = max.max(delta);
        if delta >= 1 {
            ge1 += 1;
        }
    }
    let count = ours.samples.len() as f64;
    let stats = Disc {
        mean: sum as f64 / count,
        max,
        frac_ge1: ge1 as f64 / count,
    };
    eprintln!(
        "blend-mode-gate: disc {label} mean={:.6} max={} frac_ge1={:.6}{}",
        stats.mean,
        stats.max,
        stats.frac_ge1,
        if exempt { " (report-only)" } else { "" }
    );
    if !exempt {
        assert!(
            stats.mean >= 1.0,
            "disc {label}: grid mean {:.6} < 1 LSB16",
            stats.mean
        );
    }
    stats
}

/// The grid keys of one variant: `ours:<name>` and `dt:<name>`.
fn key(side: &str, variant: Variant) -> String {
    format!("{side}:{}", variant.name())
}

// ---------------------------------------------------------------------------
// Variant rendering.
// ---------------------------------------------------------------------------

/// One probe request for a variant: the stage plus its blend (and mask).
fn probe_request(sample: &Path, out: &Path, variant: Variant) -> ProbeRequest {
    let (rgbcurve, tonecurve, exposure) = match variant.leg {
        Leg::Rgb => (Some(rgb_curve()), None, None),
        Leg::Lab | Leg::MaskedLab => (None, Some(lab_curve()), None),
        Leg::Exposure | Leg::MaskedRgb => (None, None, Some(1.0)),
    };
    let mask = match variant.leg {
        Leg::MaskedRgb | Leg::MaskedLab => Some(circle_spec()),
        Leg::Rgb | Leg::Exposure | Leg::Lab => None,
    };
    ProbeRequest {
        input: sample.to_path_buf(),
        out: out.to_path_buf(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve,
        rgblevels: None,
        tonecurve,
        exposure,
        blends: vec![(variant.leg.module().to_owned(), OPACITY, variant.mode)],
        mask,
    }
}

/// Writes one variant's XMP: the single stage entry with its own v15 blob,
/// plus (for the masked legs) the circle group under `masks_history`.
fn write_xmp(sample: &Sample, variant: Variant, work: &Path) -> PathBuf {
    let doc = match variant.leg {
        Leg::Rgb => {
            let curve = rgb_curve();
            xmp::emit_xmp_with_blends(
                sample.file,
                &[BlendEntry {
                    encoder: &curve,
                    blend: Some(
                        BlendParams::uniform(BlendColorspace::RgbDisplay, OPACITY as f32)
                            .with_blend_mode(variant.mode),
                    ),
                }],
            )
        }
        Leg::Lab => {
            let curve = lab_curve();
            xmp::emit_xmp_with_blends(
                sample.file,
                &[BlendEntry {
                    encoder: &curve,
                    blend: Some(
                        BlendParams::uniform(BlendColorspace::Lab, OPACITY as f32)
                            .with_blend_mode(variant.mode),
                    ),
                }],
            )
        }
        Leg::MaskedRgb => {
            let unit = ExposureParams::manual_plus_1ev();
            let group = center_circle();
            xmp::emit_xmp_with_masks(
                sample.file,
                &[BlendEntry {
                    encoder: &unit,
                    blend: Some(
                        BlendParams::shaped(
                            BlendColorspace::RgbDisplay,
                            OPACITY as f32,
                            group.formid,
                        )
                        .with_blend_mode(variant.mode),
                    ),
                }],
                &group,
            )
        }
        Leg::MaskedLab => {
            let curve = lab_curve();
            let group = center_circle();
            xmp::emit_xmp_with_masks(
                sample.file,
                &[BlendEntry {
                    encoder: &curve,
                    blend: Some(
                        BlendParams::shaped(BlendColorspace::Lab, OPACITY as f32, group.formid)
                            .with_blend_mode(variant.mode),
                    ),
                }],
                &group,
            )
        }
        // The engine pair's probe side renders the plain exposure chain; it
        // never writes an XMP (the engine owns that side).
        Leg::Exposure => panic!("exposure has no XMP fixture"),
    };
    let path = work.join(format!("{}-{}.xmp", sample.file, variant.name()));
    std::fs::write(&path, &doc).expect("write variant xmp");
    path
}

/// Prints one PNG's sha256: the determinism record reruns compare against.
fn print_png_sha(path: &Path) {
    let output = Command::new("shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .expect("shasum runs");
    assert!(
        output.status.success(),
        "shasum failed on {}",
        path.display()
    );
    eprintln!(
        "blend-mode-gate: sha {}",
        String::from_utf8_lossy(&output.stdout).trim()
    );
}

/// One variant end to end: probe, chain-order check, baseline, shifted gates,
/// then the two sparse grids. The full PNGs stay on disk for the sha record;
/// the caller drops the images after the grids are taken.
fn run_variant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: Variant,
    work: &Path,
) -> (Grid, Grid) {
    let name = variant.name();
    let ours = work.join(format!("ours-{name}.png"));
    let theirs = work.join(format!("dt-{name}.png"));
    let report = develop_probe::run(&probe_request(sample_file, &ours, variant)).expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{name}: product {id} rendered with notices: {notices:?}"
        );
    }
    let ids: Vec<&str> = report.nodes.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(ids, variant.leg.expected_order(), "{name}: chain order");
    let calls = report
        .nodes
        .iter()
        .find(|(id, _, _)| id == variant.leg.module())
        .map_or(0, |(_, calls, _)| *calls);
    assert_eq!(calls, 1, "{name}: whole-frame {}", variant.leg.module());
    let xmp = write_xmp(sample, variant, work);
    run_baseline(binary, sample_file, Some(&xmp), &theirs, work);
    let ours_image = cmp::read_png(&ours).expect("read ours");
    let theirs_image = cmp::read_png(&theirs).expect("read theirs");
    assert_eq!(
        (ours_image.width, ours_image.height),
        (report.width, report.height),
        "{name}: probe size matches its PNG"
    );
    assert_eq!(
        (ours_image.width, ours_image.height),
        (theirs_image.width, theirs_image.height),
        "{name}: geometry-preserving stage keeps the frame size"
    );
    eprintln!(
        "blend-mode-gate: {name} sizes ours={}x{} dt={}x{}",
        ours_image.width, ours_image.height, theirs_image.width, theirs_image.height
    );
    let (best, all) = best_alignment(&ours_image, &theirs_image);
    // The grid comparison samples both images at the same coordinates, so a
    // non-zero best offset would silently inflate every discriminant mean.
    // These stages preserve geometry and every precedent read (0, 0).
    assert_eq!(
        (best.dx, best.dy),
        (0, 0),
        "{name}: best offset is not (0,0)"
    );
    let cover = coverage(&ours_image, &theirs_image, &best);
    assert!(cover >= 0.99, "{name}: overlap coverage {cover} below 0.99");
    print_residual(&name, &best, &all, cover);
    assert_four_gates(&ours_image, &theirs_image, &best, &name);
    let ours_grid = Grid::of(&ours_image);
    let theirs_grid = Grid::of(&theirs_image);
    (ours_grid, theirs_grid)
}

/// One discriminant group: the baseline's mode must differ from its own
/// normal2, and both cross cells must fail as well.
fn run_group(
    grids: &BTreeMap<String, Grid>,
    reference: Variant,
    variants: &[Variant],
    stage: &str,
) {
    let reference_dt = key("dt", reference);
    let reference_ours = key("ours", reference);
    for variant in variants {
        if variant.mode == BlendMode::Normal2 {
            continue;
        }
        // bounded differs from normal2 only outside [0, 1], and the export
        // clamps: report whatever it measures, do not fail on it.
        let exempt = variant.mode == BlendMode::Bounded;
        let name = variant.name();
        let dt = key("dt", *variant);
        let ours = key("ours", *variant);
        disc(
            grids.get(&dt).expect("dt grid"),
            grids.get(&reference_dt).expect("dt normal2 grid"),
            &format!("{stage} baseline {name} vs normal2"),
            exempt,
        );
        disc(
            grids.get(&reference_ours).expect("ours normal2 grid"),
            grids.get(&dt).expect("dt grid"),
            &format!("{stage} cross ours(normal2) vs dt({name})"),
            exempt,
        );
        disc(
            grids.get(&ours).expect("ours grid"),
            grids.get(&reference_dt).expect("dt normal2 grid"),
            &format!("{stage} cross ours({name}) vs dt(normal2)"),
            exempt,
        );
    }
}

/// The variant filter (the reverse-control hook).
fn filter() -> Option<String> {
    std::env::var("LIGHTAMER_BLEND_MODE_GATE_VARIANT").ok()
}

/// The two engine pairs: `(filter name, stage, mode)`.
const ENGINE_PAIRS: [(&str, Leg, BlendMode); 2] = [
    (
        "engine-exposure-multiply",
        Leg::Exposure,
        BlendMode::Multiply,
    ),
    ("engine-tonecurve-softlight", Leg::Lab, BlendMode::SoftLight),
];

/// Every name the filter may carry; a typo must fail, not render nothing.
fn assert_known_filter(filter: Option<&str>) {
    let Some(wanted) = filter else {
        return;
    };
    let mut names: Vec<String> = rgb_variants()
        .iter()
        .map(|variant| variant.name())
        .collect();
    names.extend(lab_variants().iter().map(|variant| variant.name()));
    names.extend(ENGINE_PAIRS.iter().map(|(name, _, _)| (*name).to_owned()));
    assert!(
        names.iter().any(|name| name == wanted),
        "LIGHTAMER_BLEND_MODE_GATE_VARIANT={wanted:?} names no variant"
    );
}

/// Selects the variants of one leg the filter asks for.
fn selected(variants: Vec<Variant>, filter: Option<&str>) -> Vec<Variant> {
    variants
        .into_iter()
        .filter(|variant| filter.is_none_or(|wanted| wanted == variant.name()))
        .collect()
}

// ---------------------------------------------------------------------------
// Pixel gates.
// ---------------------------------------------------------------------------

/// Renders, compares, and (when unfiltered) runs the discriminant matrix of
/// the two RGB-leg groups plus the darken/difference2 cross cells.
#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn blend_modes_rgb_match_baseline() {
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
    assert_sample_meta(&sample, &DNG22, 1, "rgb");
    let filter = filter();
    assert_known_filter(filter.as_deref());
    let all = rgb_variants();
    let variants = selected(all.clone(), filter.as_deref());
    if variants.is_empty() {
        eprintln!("blend-mode-gate: no rgb variant matches {filter:?}; skipping");
        return;
    }
    let work = temp_dir("rgb");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let mut grids = BTreeMap::new();
    for variant in &variants {
        let (ours, theirs) = run_variant(&binary, &sample, &DNG22, *variant, &work);
        grids.insert(key("ours", *variant), ours);
        grids.insert(key("dt", *variant), theirs);
    }
    if filter.is_none() {
        let uniform: Vec<Variant> = all
            .iter()
            .copied()
            .filter(|variant| variant.leg == Leg::Rgb)
            .collect();
        let masked: Vec<Variant> = all
            .iter()
            .copied()
            .filter(|variant| variant.leg == Leg::MaskedRgb)
            .collect();
        run_group(
            &grids,
            Variant {
                leg: Leg::Rgb,
                mode: BlendMode::Normal2,
            },
            &uniform,
            "rgb-uniform",
        );
        run_group(
            &grids,
            Variant {
                leg: Leg::MaskedRgb,
                mode: BlendMode::Normal2,
            },
            &masked,
            "rgb-masked",
        );
        // The exposure-collapse pair: on the S curve darken and difference2
        // must stay apart (the reason the RGB leg is not exposure).
        disc(
            grids.get("ours:rgbcurve-darken").expect("ours darken grid"),
            grids
                .get("dt:rgbcurve-difference2")
                .expect("dt difference2 grid"),
            "rgb cross ours(darken) vs dt(difference2)",
            false,
        );
        disc(
            grids
                .get("ours:rgbcurve-difference2")
                .expect("ours difference2 grid"),
            grids.get("dt:rgbcurve-darken").expect("dt darken grid"),
            "rgb cross ours(difference2) vs dt(darken)",
            false,
        );
    }
    print_png_shas(&work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// Renders, compares, and (when unfiltered) runs the discriminant matrix of
/// the two Lab-leg groups.
#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn blend_modes_lab_match_baseline() {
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
    assert_sample_meta(&sample, &DNG22, 1, "lab");
    let filter = filter();
    assert_known_filter(filter.as_deref());
    let all = lab_variants();
    let variants = selected(all.clone(), filter.as_deref());
    if variants.is_empty() {
        eprintln!("blend-mode-gate: no lab variant matches {filter:?}; skipping");
        return;
    }
    let work = temp_dir("lab");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let mut grids = BTreeMap::new();
    for variant in &variants {
        let (ours, theirs) = run_variant(&binary, &sample, &DNG22, *variant, &work);
        grids.insert(key("ours", *variant), ours);
        grids.insert(key("dt", *variant), theirs);
    }
    if filter.is_none() {
        let uniform: Vec<Variant> = all
            .iter()
            .copied()
            .filter(|variant| variant.leg == Leg::Lab)
            .collect();
        let masked: Vec<Variant> = all
            .iter()
            .copied()
            .filter(|variant| variant.leg == Leg::MaskedLab)
            .collect();
        run_group(
            &grids,
            Variant {
                leg: Leg::Lab,
                mode: BlendMode::Normal2,
            },
            &uniform,
            "lab-uniform",
        );
        run_group(
            &grids,
            Variant {
                leg: Leg::MaskedLab,
                mode: BlendMode::Normal2,
            },
            &masked,
            "lab-masked",
        );
    }
    print_png_shas(&work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// Engine path: two blend patches through the engine vs the probe chain
// (byte-identical PNG).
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
        lightamer_raster::FrameExtent::new(0, 0, width, height),
        lightamer_raster::PixelFormat::RgbaF32Premul,
    )
    .expect("reframe");
    develop_probe::write_rgb16_png(out, &frame).expect("write png");
    (width, height)
}

/// One engine pair: `develop.set` with the mode patch, exported through the
/// engine, byte-identical to the probe chain at the same stage and mode.
fn run_engine_pair(sample_file: &Path, variant: Variant, work: &Path) {
    let name = variant.name();
    let ours = work.join(format!("engine-{name}.png"));
    let probed = work.join(format!("probe-{name}.png"));
    let patch = match variant.leg {
        Leg::Exposure => exposure_params(1.0),
        Leg::Lab => develop_probe::tonecurve_params(&lab_curve()),
        other => panic!("no engine pair for {other:?}"),
    };
    let (width, height) = run_engine_export(
        sample_file,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({
                        "ids": [sample_file.to_string_lossy()],
                        "module": variant.leg.module(),
                        "multi": 0,
                        "patch": patch,
                        "blend": {"opacity": OPACITY, "mode": wire_name(variant.mode)},
                    }),
                )
                .expect("set blend with mode");
        },
        &ours,
    );
    let report = develop_probe::run(&probe_request(sample_file, &probed, variant)).expect("probe");
    assert_eq!(
        (width, height),
        (report.width, report.height),
        "{name}: engine and probe sizes"
    );
    let engine_bytes = std::fs::read(&ours).expect("read engine png");
    let probe_bytes = std::fs::read(&probed).expect("read probe png");
    // `assert!` (not `assert_eq!`): a mismatch must not dump two 132 MB
    // byte vectors into the log (the reverse-control run did exactly that).
    assert!(
        engine_bytes == probe_bytes,
        "{name}: engine export and probe are not byte-identical ({} vs {} bytes)",
        engine_bytes.len(),
        probe_bytes.len()
    );
    print_png_sha(&ours);
    print_png_sha(&probed);
    eprintln!("blend-mode-gate: engine {name} == probe at {width}x{height}");
}

/// The two engine pairs: exposure +1 EV multiply (the RGB stage the mode has
/// to survive, even though it cannot discriminate) and tonecurve softlight.
#[test]
#[ignore = "needs the CC0 22 MP DNG and four 22 MP renders (engine + probe each)"]
fn blend_mode_engine_export_matches_probe() {
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "engine");
    let filter = filter();
    assert_known_filter(filter.as_deref());
    let selected: Vec<Variant> = ENGINE_PAIRS
        .iter()
        .filter(|(name, _, _)| filter.as_ref().is_none_or(|wanted| wanted == name))
        .map(|(_, leg, mode)| Variant {
            leg: *leg,
            mode: *mode,
        })
        .collect();
    if selected.is_empty() {
        eprintln!("blend-mode-gate: no engine pair matches {filter:?}; skipping");
        return;
    }
    let work = temp_dir("engine");
    for variant in &selected {
        run_engine_pair(&sample, *variant, &work);
    }
    std::fs::remove_dir_all(&work).ok();
}

/// Prints every PNG in the work dir with its sha256: the determinism record
/// reruns compare against (the template's record).
fn print_png_shas(work: &Path) {
    let mut pngs: Vec<PathBuf> = std::fs::read_dir(work)
        .expect("list work dir")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    pngs.sort();
    assert!(!pngs.is_empty(), "no PNGs to hash in {}", work.display());
    for png in &pngs {
        print_png_sha(png);
    }
}
