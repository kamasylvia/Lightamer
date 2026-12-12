// SPDX-License-Identifier: GPL-3.0-or-later
//! The B14-0b oracle gate: uniform blend opacity against the self-built
//! `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin, over the CC0
//! 22 MP DNG.
//!
//! Six pixel variants: `exposure` (+1 EV) and `tonecurve` (RGB-linked L, the
//! Lab scaling round-trip leg) each at opacity {0, 50, 100}. The XMP
//! carries the entry's own v15 bare blob (`BlendParams::uniform`); the
//! probe hangs the same opacity on the node via `--blend`. A baseline-side
//! discriminant pairs opacity 0 against an entry-less XMP and opacity 100
//! against the same entry without blend (both directions must pass the
//! four hard gates, catching a blend stuck off or stuck on). An engine
//! test exports exposure @ 50 through `Engine` and requires byte-identity
//! with the probe PNG. Single pass per variant; determinism is recorded
//! per-PNG sha256 (`print_png_shas`), reruns compare against those hashes.
//! `#[ignore]` on the rendering gates: twelve renders (six variants, ours
//! plus baseline each) plus the discriminant and engine pairs. Run explicitly
//! (prefer `--release`, one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test blend_gate \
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

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest, exposure_params};
use lightamer_cli::raw_input::RawFileSource;
use lightamer_cli::xmp::{
    self, BlendColorspace, BlendEntry, BlendParams, ExposureParams, ToneCurveParams,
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

/// The blended stage: exposure (+1 EV, the RGB leg) or tonecurve
/// (RGB-linked L, the Lab scaling round-trip leg).
// Six variants total; boxing the 520-byte params to silence the size lint
// would trade a heap allocation for nothing.
#[derive(Clone, Copy)]
#[expect(clippy::large_enum_variant)]
enum Stage {
    Exposure,
    Tonecurve(ToneCurveParams),
}

/// One pixel variant: the stage both sides share plus the opacity percent.
#[derive(Clone, Copy)]
struct Variant {
    name: &'static str,
    stage: Stage,
    opacity: f64,
}
fn tone_rgb_linked() -> ToneCurveParams {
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

fn variants_22mp() -> [Variant; 6] {
    let tone = tone_rgb_linked();
    [
        Variant {
            name: "exposure-0",
            stage: Stage::Exposure,
            opacity: 0.0,
        },
        Variant {
            name: "exposure-50",
            stage: Stage::Exposure,
            opacity: 50.0,
        },
        Variant {
            name: "exposure-100",
            stage: Stage::Exposure,
            opacity: 100.0,
        },
        Variant {
            name: "tonecurve-0",
            stage: Stage::Tonecurve(tone),
            opacity: 0.0,
        },
        Variant {
            name: "tonecurve-50",
            stage: Stage::Tonecurve(tone),
            opacity: 50.0,
        },
        Variant {
            name: "tonecurve-100",
            stage: Stage::Tonecurve(tone),
            opacity: 100.0,
        },
    ]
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
        "lightamer-blend-gate-{tag}-{}-{nanos}",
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

/// The expected chain order for a stage.
fn expected_order(stage: &Stage) -> [&'static str; 7] {
    match stage {
        Stage::Exposure => [
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "exposure",
            "colorin",
            "colorout",
        ],
        Stage::Tonecurve(_) => [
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

/// Writes one variant's XMP beside the work dir: the single stage entry
/// with its own v15 blend blob, plus an explicit file path (no reliance
/// on sidecar pickup).
fn write_variant_xmp(
    sample: &Sample,
    name: &str,
    stage: &Stage,
    opacity: f64,
    work: &Path,
) -> PathBuf {
    let unit = ExposureParams::manual_plus_1ev();
    let doc = match stage {
        Stage::Exposure => xmp::emit_xmp_with_blends(
            sample.file,
            &[BlendEntry {
                encoder: &unit,
                blend: Some(BlendParams::uniform(
                    BlendColorspace::RgbDisplay,
                    opacity as f32,
                )),
            }],
        ),
        Stage::Tonecurve(tone) => xmp::emit_xmp_with_blends(
            sample.file,
            &[BlendEntry {
                encoder: tone,
                blend: Some(BlendParams::uniform(BlendColorspace::Lab, opacity as f32)),
            }],
        ),
    };
    let path = work.join(format!("{}-{name}.xmp", sample.file));
    std::fs::write(&path, &doc).expect("write variant xmp");
    path
}

/// Writes a discriminant XMP: the stage entry without any blend (the
/// legacy v10 default blob = blending disabled).
fn write_noblend_xmp(sample: &Sample, name: &str, stage: &Stage, work: &Path) -> PathBuf {
    let unit = ExposureParams::manual_plus_1ev();
    let doc = match stage {
        Stage::Exposure => xmp::emit_xmp(sample.file, &[&unit]),
        Stage::Tonecurve(tone) => xmp::emit_xmp(sample.file, &[tone]),
    };
    let path = work.join(format!("{}-{name}.xmp", sample.file));
    std::fs::write(&path, &doc).expect("write noblend xmp");
    path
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
// Shifted comparison (blending keeps geometry; the nine-offset search still
// runs so a non-zero best offset would show, with the same pass rule).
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
/// every caller renders geometry-preserving stages (the call sites already
/// assert `==` first; the predicate keeps the strict form so a future
/// caller cannot silently admit a 1 px drift).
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
            "blend-gate: {label} offset ({},{}): n={} mean={:.6} in_tol={:.9} max={} p99={} p95={} p50={}",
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
        "blend-gate: {label} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} coverage={:.6} ch_delta=[{:.3e},{:.3e},{:.3e}]",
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
            "blend-gate: {label} WARNING non-zero best offset ({},{}); recorded (pass rule: listed in the report)",
            best.dx, best.dy
        );
    }
}

/// One probe request for a variant: the stage plus its blend on the node.
fn probe_request(sample: &Path, out: &Path, variant: &Variant) -> ProbeRequest {
    let (exposure, tonecurve) = match variant.stage {
        Stage::Exposure => (Some(1.0), None),
        Stage::Tonecurve(tone) => (None, Some(tone)),
    };
    let module = match variant.stage {
        Stage::Exposure => "exposure",
        Stage::Tonecurve(_) => "tonecurve",
    };
    ProbeRequest {
        input: sample.to_path_buf(),
        out: out.to_path_buf(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve,
        exposure,
        blends: vec![(
            module.to_owned(),
            variant.opacity,
            lightamer_blend::BlendMode::Normal2,
        )],
        mask: None,
    }
}

// ---------------------------------------------------------------------------
// Pixel gate.
// ---------------------------------------------------------------------------

/// One variant end to end: probe, chain-order check, baseline, shifted gates.
fn run_pixel_variant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) -> Residual {
    let ours = work.join(format!("ours-{}.png", variant.name));
    let theirs = work.join(format!("dt-{}.png", variant.name));
    let report = develop_probe::run(&probe_request(sample_file, &ours, variant)).expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{}: product {id} rendered with notices: {notices:?}",
            variant.name
        );
    }
    let ids: Vec<&str> = report.nodes.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(
        ids,
        expected_order(&variant.stage),
        "{}: chain order",
        variant.name
    );
    let module = match variant.stage {
        Stage::Exposure => "exposure",
        Stage::Tonecurve(_) => "tonecurve",
    };
    let calls = report
        .nodes
        .iter()
        .find(|(id, _, _)| id == module)
        .map_or(0, |(_, calls, _)| *calls);
    assert_eq!(calls, 1, "{}: whole-frame {module}", variant.name);
    let xmp = write_variant_xmp(sample, variant.name, &variant.stage, variant.opacity, work);
    run_baseline(binary, sample_file, Some(&xmp), &theirs, work);
    let ours_image = cmp::read_png(&ours).expect("read ours");
    let theirs_image = cmp::read_png(&theirs).expect("read theirs");
    assert_eq!(
        (ours_image.width, ours_image.height),
        (report.width, report.height),
        "{}: probe size matches its PNG",
        variant.name
    );
    assert_eq!(
        (ours_image.width, ours_image.height),
        (theirs_image.width, theirs_image.height),
        "{}: geometry-preserving stage keeps the frame size",
        variant.name
    );
    eprintln!(
        "blend-gate: {} sizes ours={}x{} dt={}x{}",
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

/// The two-sided discriminant, baseline side only: opacity 0 must render
/// like the chain without the stage, opacity 100 like the same stage
/// without blend. Either blend stuck on or stuck off fails one side.
fn run_discriminant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    stage: &Stage,
    tag: &str,
    work: &Path,
) {
    let at0_png = work.join(format!("disc-{tag}-at0.png"));
    let xmp0 = write_variant_xmp(sample, &format!("disc-{tag}-at0"), stage, 0.0, work);
    run_baseline(binary, sample_file, Some(&xmp0), &at0_png, work);
    let empty_png = work.join(format!("disc-{tag}-empty.png"));
    run_baseline(binary, sample_file, None, &empty_png, work);
    let full_png = work.join(format!("disc-{tag}-full.png"));
    let xmp_full = write_variant_xmp(sample, &format!("disc-{tag}-at100"), stage, 100.0, work);
    run_baseline(binary, sample_file, Some(&xmp_full), &full_png, work);
    let nobl_png = work.join(format!("disc-{tag}-nobl.png"));
    let xmp_noblend = write_noblend_xmp(sample, &format!("disc-{tag}-nobl"), stage, work);
    run_baseline(binary, sample_file, Some(&xmp_noblend), &nobl_png, work);
    for (label, a_path, b_path) in [
        ("at0-vs-empty", &at0_png, &empty_png),
        ("full-vs-noblend", &full_png, &nobl_png),
    ] {
        let a = cmp::read_png(a_path).expect("read disc a");
        let b = cmp::read_png(b_path).expect("read disc b");
        assert_eq!(
            (a.width, a.height),
            (b.width, b.height),
            "disc {label}: sizes"
        );
        let stats = residual(&a, &b, 0, 0).expect("full overlap");
        print_residual(
            &format!("disc-{tag}-{label}"),
            &stats,
            std::slice::from_ref(&stats),
            1.0,
        );
        assert_four_gates(&a, &b, &stats, &format!("disc-{tag}-{label}"));
    }
}

/// Prints every PNG in the work dir with its sha256: the determinism
/// record reruns compare against (the curves-chain-gate precedent).
fn print_png_shas(work: &Path) {
    let mut pngs: Vec<PathBuf> = std::fs::read_dir(work)
        .expect("list work dir")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    pngs.sort();
    assert!(!pngs.is_empty(), "no PNGs to hash in {}", work.display());
    for png in &pngs {
        let output = Command::new("shasum")
            .args(["-a", "256"])
            .arg(png)
            .output()
            .expect("shasum runs");
        assert!(
            output.status.success(),
            "shasum failed on {}",
            png.display()
        );
        eprintln!(
            "blend-gate: sha {}",
            String::from_utf8_lossy(&output.stdout).trim()
        );
    }
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn blend_22mp_matches_baseline() {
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
    run_discriminant(
        &binary,
        &sample,
        &DNG22,
        &Stage::Exposure,
        "exposure",
        &work,
    );
    run_discriminant(
        &binary,
        &sample,
        &DNG22,
        &Stage::Tonecurve(tone_rgb_linked()),
        "tonecurve",
        &work,
    );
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
// Engine path: the exposure instance with blend through the engine vs the
// probe chain (byte-identical PNG).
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

/// Exposure +1 EV at 50% through the engine and the probe chain, same
/// cells, on the 22 MP DNG: sizes and file bytes must agree.
#[test]
#[ignore = "needs the CC0 22 MP DNG and two 22 MP renders (engine + probe)"]
fn blend_engine_export_matches_probe() {
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "engine");
    let work = temp_dir("engine");
    let ours = work.join("ours-engine.png");
    let probed = work.join("probe-engine.png");
    let patch = exposure_params(1.0);
    let (width, height) = run_engine_export(
        &sample,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [sample.to_string_lossy()], "module": "exposure", "multi": 0,
                             "patch": patch, "blend": {"opacity": 50.0}}),
                )
                .expect("set exposure with blend");
        },
        &ours,
    );
    let variant = Variant {
        name: "exposure-50",
        stage: Stage::Exposure,
        opacity: 50.0,
    };
    let report = develop_probe::run(&probe_request(&sample, &probed, &variant)).expect("probe");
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
    eprintln!("blend-gate: engine == probe at {width}x{height}");
    std::fs::remove_dir_all(&work).ok();
}
