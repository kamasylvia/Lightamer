// SPDX-License-Identifier: GPL-3.0-or-later
//! The B11-4 chain gate: all three curve modules (`rgbcurve` + `rgblevels` +
//! `tonecurve`) through `develop-probe` against the self-built `darktable-cli`
//! at `Scripts/oracle-baseline.lock`'s pin, plus the drop-one discriminant
//! (each baseline entry removed in turn must move the baseline frame).
//!
//! `#[ignore]` on the rendering gates: each variant renders a 22 MP frame
//! on both sides. Run explicitly (prefer `--release`, one thread, named test):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test curves_chain_gate \
//!   -- --ignored --nocapture --test-threads=1 curves_chain_22mp_matches_baseline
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

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::xmp::{self, RgbCurveParams, RgbLevelsParams, ToneCurveParams};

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

/// One chain variant: the typed params all three modules share on both sides.
#[derive(Clone, Copy)]
struct Variant {
    name: &'static str,
    rgbcurve: RgbCurveParams,
    rgblevels: RgbLevelsParams,
    tonecurve: ToneCurveParams,
}

fn set_curve_nodes(params: &mut RgbCurveParams, channels: [&[(f32, f32)]; 3]) {
    for (ch, group) in channels.iter().enumerate() {
        for (k, &(x, y)) in group.iter().enumerate() {
            params.nodes[ch][k] = [x, y];
        }
        params.num[ch] = group.len() as i32;
    }
}

fn set_tone_nodes(params: &mut ToneCurveParams, channels: [&[(f32, f32)]; 3]) {
    for (ch, group) in channels.iter().enumerate() {
        for (k, &(x, y)) in group.iter().enumerate() {
            params.nodes[ch][k] = [x, y];
        }
        params.num[ch] = group.len() as i32;
    }
}

fn rgbcurve_independent() -> RgbCurveParams {
    let mut rgbcurve = RgbCurveParams::defaults();
    set_curve_nodes(
        &mut rgbcurve,
        [
            &[(0.0, 0.0), (0.35, 0.28), (1.0, 1.0)],
            &[(0.05, 0.02), (0.5, 0.6), (0.95, 0.9)],
            &[(0.0, 0.0), (0.6, 0.45), (1.0, 1.0)],
        ],
    );
    rgbcurve.types = [0, 1, 2];
    rgbcurve.autoscale = 1;
    rgbcurve.compensate = 0;
    rgbcurve.preserve = 2;
    rgbcurve
}

fn rgbcurve_linked_luminance() -> RgbCurveParams {
    let mut rgbcurve = RgbCurveParams::defaults();
    let s = &[(0.0, 0.0), (0.4, 0.3), (0.7, 0.75), (1.0, 1.0)];
    set_curve_nodes(&mut rgbcurve, [s, s, s]);
    rgbcurve.types = [2, 2, 2];
    rgbcurve.autoscale = 0;
    rgbcurve.compensate = 0;
    rgbcurve.preserve = 1;
    rgbcurve
}

fn rgblevels_linked_luminance() -> RgbLevelsParams {
    RgbLevelsParams {
        autoscale: 0,
        preserve: 1,
        levels: [[0.05, 0.45, 0.95], [0.05, 0.45, 0.95], [0.05, 0.45, 0.95]],
    }
}

fn rgblevels_independent() -> RgbLevelsParams {
    RgbLevelsParams {
        autoscale: 1,
        preserve: 2,
        levels: [[0.0, 0.35, 0.9], [0.1, 0.55, 1.0], [0.05, 0.45, 0.85]],
    }
}

fn tonecurve_rgb_linked() -> ToneCurveParams {
    let mut tonecurve = ToneCurveParams::defaults();
    set_tone_nodes(
        &mut tonecurve,
        [
            &[(0.0, 0.0), (0.35, 0.28), (0.7, 0.72), (1.0, 1.0)],
            &[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)],
            &[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)],
        ],
    );
    tonecurve.types = [2, 2, 2];
    tonecurve.autoscale = 3;
    tonecurve.unbound = 1;
    tonecurve.preserve = 3;
    tonecurve
}

fn tonecurve_independent() -> ToneCurveParams {
    let mut tonecurve = ToneCurveParams::defaults();
    set_tone_nodes(
        &mut tonecurve,
        [
            &[(0.0, 0.0), (0.4, 0.3), (0.6, 0.7), (1.0, 1.0)],
            &[(0.0, 0.05), (0.5, 0.55), (1.0, 0.95)],
            &[(0.0, 0.1), (0.5, 0.5), (1.0, 0.9)],
        ],
    );
    tonecurve.types = [0, 1, 2];
    tonecurve.autoscale = 0;
    tonecurve.unbound = 1;
    tonecurve.preserve = 0;
    tonecurve
}

/// The typical mix: independent rgbcurve, linked rgblevels with preservation,
/// default RGB-linked tonecurve. None of the three rides identity.
fn variant_typical() -> Variant {
    Variant {
        name: "typical",
        rgbcurve: rgbcurve_independent(),
        rgblevels: rgblevels_linked_luminance(),
        tonecurve: tonecurve_rgb_linked(),
    }
}

/// The second mix: every module switches arms, none rides identity.
fn variant_mixed() -> Variant {
    Variant {
        name: "mixed",
        rgbcurve: rgbcurve_linked_luminance(),
        rgblevels: rgblevels_independent(),
        tonecurve: tonecurve_independent(),
    }
}

fn variants_22mp() -> [Variant; 2] {
    [variant_typical(), variant_mixed()]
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
        "lightamer-curves-gate-{tag}-{}-{nanos}",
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

/// Writes one variant's XMP beside the work dir: all three entries in pipe
/// order with an explicit file path (no reliance on sidecar pickup).
fn write_variant_xmp(sample: &Sample, variant: &Variant, work: &Path) -> PathBuf {
    let entries: Vec<&dyn xmp::DtParamsEncoder> =
        vec![&variant.rgbcurve, &variant.rgblevels, &variant.tonecurve];
    let doc = xmp::emit_xmp(sample.file, &entries);
    let path = work.join(format!("{}-{}.xmp", sample.file, variant.name));
    std::fs::write(&path, &doc).expect("write variant xmp");
    path
}

/// Writes a drop-one XMP: the full chain minus entry `drop` (0 = rgbcurve,
/// 1 = rgblevels, 2 = tonecurve) for the discriminant.
fn write_drop_xmp(sample: &Sample, variant: &Variant, drop: usize, work: &Path) -> PathBuf {
    let all: [&dyn xmp::DtParamsEncoder; 3] =
        [&variant.rgbcurve, &variant.rgblevels, &variant.tonecurve];
    let entries: Vec<&dyn xmp::DtParamsEncoder> = all
        .into_iter()
        .enumerate()
        .filter(|(index, _)| *index != drop)
        .map(|(_, entry)| entry)
        .collect();
    let doc = xmp::emit_xmp(sample.file, &entries);
    let path = work.join(format!("{}-{}-drop{drop}.xmp", sample.file, variant.name));
    std::fs::write(&path, &doc).expect("write drop xmp");
    path
}

fn run_baseline(binary: &Path, sample: &Path, xmp: &Path, out: &Path, work: &Path) {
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
        .arg(xmp)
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
// Shifted comparison (the chain keeps geometry; the nine-offset search still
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
            "curves-gate: {label} offset ({},{}): n={} mean={:.6} in_tol={:.9} max={} p99={} p95={} p50={}",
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
        "curves-gate: {label} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} coverage={:.6} ch_delta=[{:.3e},{:.3e},{:.3e}]",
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
            "curves-gate: {label} WARNING non-zero best offset ({},{}); recorded (pass rule: listed in the report)",
            best.dx, best.dy
        );
    }
}

/// Prints the sha256 of every PNG in the work dir (before its removal): the
/// determinism record across repeat runs.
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
            .expect("run shasum");
        assert!(
            output.status.success(),
            "shasum failed on {}",
            png.display()
        );
        let line = String::from_utf8_lossy(&output.stdout);
        let hash = line.split_whitespace().next().expect("hash field");
        eprintln!(
            "curves-gate: sha256 {} {}",
            png.file_name().expect("file name").to_string_lossy(),
            hash
        );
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
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: Some(variant.rgbcurve),
        rgblevels: Some(variant.rgblevels),
        tonecurve: Some(variant.tonecurve),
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
    // Chain position: the three curve modules render once each, in upstream
    // order, between colorin and colorout.
    // (A successful render additionally proves the negotiate plan put the
    // Lab<->RGB conversions around them: without them the pipe refuses the
    // chain with a color gap instead of rendering.)
    let ids: Vec<&str> = report.nodes.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "colorin",
            "rgbcurve",
            "rgblevels",
            "tonecurve",
            "colorout"
        ],
        "{}: chain order",
        variant.name
    );
    for module in ["rgbcurve", "rgblevels", "tonecurve"] {
        let calls = report
            .nodes
            .iter()
            .find(|(id, _, _)| id == module)
            .map_or(0, |(_, calls, _)| *calls);
        assert_eq!(calls, 1, "{}: whole-frame {module}", variant.name);
    }
    let xmp = write_variant_xmp(sample, variant, work);
    run_baseline(binary, sample_file, &xmp, &theirs, work);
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
        "{}: geometry-preserving modules keep the frame size",
        variant.name
    );
    eprintln!(
        "curves-gate: {} sizes ours={}x{} dt={}x{}",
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

/// The drop-one discriminant: the full three-entry baseline frame against
/// each two-entry baseline frame must fail the hard gates, proving every
/// baseline module moves pixels. Baseline side only.
fn run_discriminant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) {
    let full_png = work.join(format!("disc-{}-full.png", variant.name));
    let full_xmp = write_variant_xmp(sample, variant, work);
    run_baseline(binary, sample_file, &full_xmp, &full_png, work);
    let full = cmp::read_png(&full_png).expect("read disc full");
    for (drop, name) in [(0, "rgbcurve"), (1, "rgblevels"), (2, "tonecurve")] {
        let drop_png = work.join(format!("disc-{}-drop-{name}.png", variant.name));
        let drop_xmp = write_drop_xmp(sample, variant, drop, work);
        run_baseline(binary, sample_file, &drop_xmp, &drop_png, work);
        let dropped = cmp::read_png(&drop_png).expect("read disc drop");
        assert_eq!(
            (full.width, full.height),
            (dropped.width, dropped.height),
            "disc {name}: sizes"
        );
        let stats = residual(&full, &dropped, 0, 0).expect("full overlap");
        let pass_mean = stats.mean_lsb < 1.0;
        let pass_tol = stats.in_tol_frac > 0.9999;
        let pass_ch = stats
            .mean_ch_a
            .iter()
            .zip(&stats.mean_ch_b)
            .all(|(a, b)| (a - b).abs() < 1.0 / 255.0);
        eprintln!(
            "curves-gate: disc-{}-drop-{name} mean={:.6} in_tol={:.9} max={} ch_delta=[{:.3e},{:.3e},{:.3e}] gates2/3/4={}/{}/{}",
            variant.name,
            stats.mean_lsb,
            stats.in_tol_frac,
            stats.max_lsb,
            (stats.mean_ch_a[0] - stats.mean_ch_b[0]).abs(),
            (stats.mean_ch_a[1] - stats.mean_ch_b[1]).abs(),
            (stats.mean_ch_a[2] - stats.mean_ch_b[2]).abs(),
            u8::from(pass_mean),
            u8::from(pass_tol),
            u8::from(pass_ch),
        );
        assert!(
            !(pass_mean && pass_tol && pass_ch),
            "disc {name}: dropping the module still passes every hard gate; the variant is too weak"
        );
    }
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn curves_chain_22mp_matches_baseline() {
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
    run_discriminant(&binary, &sample, &DNG22, &variants[0], &work);
    print_png_shas(&work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the 61 MP ARW, and minutes of rendering; run only when the memory line allows"]
fn curves_chain_61mp_matches_baseline() {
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
    let variant = variant_typical();
    let _ = run_pixel_variant(&binary, &sample, &A7R5, &variant, &work);
    print_png_shas(&work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}
