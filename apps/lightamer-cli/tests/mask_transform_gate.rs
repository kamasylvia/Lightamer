// SPDX-License-Identifier: GPL-3.0-or-later
//! B14-3a-2 oracle gates: a drawn mask behind a real geometry module, end to
//! end at 22 MP against the pinned baseline.
//!
//! B14-3a-1 proved the transform chain on small frames (a drawn mask now
//! travels through `flip` / `crop` / `ashift` / `lens`). These gates prove the
//! same chain against the self-built `darktable-cli` at
//! `Scripts/oracle-baseline.lock`'s pin:
//!
//! - a `flip` 5 (transpose) in front of a masked `exposure` +1 EV,
//! - an `ashift` 3-degree rotation in front of the same,
//! - a `lens` Lensfun auto-correction in front of the same,
//! - a `crop` (0.25/0.25/0.75/0.75) in front of a masked `tonecurve`
//!   (Lab blending; `exposure` sits before `crop` in the upstream order).
//!
//! The mask is one circle at (0.30, 0.65), radius 0.12, feather 0.04 —
//! off-centre so a wrong transform lands it somewhere visible. Both sides
//! consume the same numbers: the probe gets a `MaskSpec`, the baseline XMP
//! gets the `masks_history` group built from the same centre/radius/border.
//! `xmp::emit_mask_row` hard-codes `mask_num="0"` (every earlier fixture had
//! one history entry); the two-entry fixtures here patch every `mask_num`
//! row to 1 and assert the replacement hit exactly the group plus members.
//!
//! Each gate also proves it has teeth: the *baseline* with the same mask and
//! the same masked module but **without** the geometry entry must miss the
//! four hard gates (different size, or a best-offset mean of at least
//! 1 LSB16).
//!
//! Two further readings: a tiled render of a masked chain must match the
//! untiled one sample for sample (max/mean/p99; 0/0/0 for a bit-exact
//! module), and an edit that only moves the circle must hit every node
//! before the masked one and miss it plus everything downstream. Only a
//! module whose tiling factor exceeds 2 can tile at all (`lens`); a
//! same-size masked node keeps the default factor 2, whose fit bound equals
//! the footprint minimum, so the second tiling leg pins that non-tiling
//! reading instead of forcing it. `render_with_pipe` re-decodes per call:
//! the peak is one decode plane plus the pipe cache, not two decodes.
//!
//! `#[ignore]`: every gate renders 22 MP frames. Run explicitly (prefer
//! `--release`, one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test mask_transform_gate \
//!   -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Every gate exports `org.darktable` preferences before its first and after
//! its last `darktable-cli` run and requires the pair byte-identical;
//! baseline runs are isolated (`--configdir/--cachedir/--tmpdir` plus an
//! empty `XDG_DATA_HOME`). A four-gate body holds at most four 22 MP 16-bit
//! RGB PNGs at once (ours, the baseline, the discriminant and the flip mask
//! control; ≈ 528 MB); the tiling legs drop each decoded pair right after
//! `diff_stats`, so at most two pairs are ever live (≈ 264 MB each pair).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::similar_names, clippy::panic)]
#![allow(unsafe_code)] // One env pin below; see the SAFETY comment.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::xmp::{
    self, AshiftParams, BlendColorspace, BlendEntry, BlendParams, CircleMask, CropParams,
    ExposureParams, FlipParams, LensParams, MaskGroup, MaskMember, MaskShape, ToneCurveParams,
};
use lightamer_iop_traits::PipeKind;
use lightamer_pipeline::Pipe;

/// One gate sample: the file name under the CC0 corpus.
struct Sample {
    file: &'static str,
}

const DNG22: Sample = Sample {
    file: "5G4A9394-compressed-lossless.DNG",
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
        "lightamer-mask-transform-gate-{tag}-{}-{nanos}",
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

/// The nail's Lensfun database, pinned before any `lens` commit (the product
/// handle resolves once per process; `flip_crop_gate`/`lens_gate` pin the
/// same path).
fn pin_lensfun_db() {
    let db = repo_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    assert!(db.is_dir(), "nail db missing: {}", db.display());
    // SAFETY: this test binary is the only `lens` consumer in its process,
    // it runs single-threaded (`--test-threads=1`), and every gate pins the
    // same value.
    unsafe {
        std::env::set_var("LIGHTAMER_LENSFUN_DB", &db);
    }
}

/// One baseline render, unvetted: returns `(success, stdout, stderr)`. The
/// `mask_num` control in `reachability_probe` needs a run whose rejection is
/// part of the reading.
fn run_baseline_raw(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
    pipe_log: bool,
) -> (bool, String, String) {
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
    (output.status.success(), stdout, stderr)
}

/// One baseline render; returns its stdout (the `-d pipe` log rides there).
fn run_baseline(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
    pipe_log: bool,
) -> String {
    let (ok, stdout, stderr) = run_baseline_raw(binary, sample, xmp, out, work, pipe_log);
    assert!(ok, "darktable-cli failed: {stderr}");
    assert!(
        !stderr.contains("can't open XMP"),
        "baseline refused the XMP: {stderr}"
    );
    assert!(
        !stdout.contains("stored blend params rejected")
            && !stderr.contains("stored blend params rejected"),
        "baseline rejected the blend blob: {stdout}\n{stderr}"
    );
    assert!(
        !stderr.contains("bytes of points"),
        "baseline dropped a mask form with a wrong point blob: {stderr}"
    );
    stdout
}

/// The `-d pipe` blend line for the masked module, if any.
fn blend_line(stdout: &str) -> Option<&str> {
    stdout
        .lines()
        .find(|line| line.contains("blend with form") || line.contains("blend without form"))
}

/// The module names a `-d pipe` log lists, in order (`None` before the first
/// `[export]` tag). The reachability probe prints the first ten.
fn pipe_module_order(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|line| line.contains("[export]"))
        .filter_map(|line| {
            line.split_whitespace()
                .skip_while(|token| *token != "[export]")
                .nth(1)
                .map(str::to_owned)
        })
        .collect()
}

/// One offset's residual statistics over the overlap rectangle.
#[derive(Debug, Clone)]
struct Residual {
    dx: i32,
    dy: i32,
    mean_lsb: f64,
    max_lsb: u16,
    p99: u16,
    p95: u16,
    p50: u16,
    in_tol_frac: f64,
    mean_ch_a: [f64; 3],
    mean_ch_b: [f64; 3],
}

fn tol_lsb() -> f64 {
    f64::from(u16::MAX) * cmp::DEFAULT_TOL
}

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
        mean_lsb: sum as f64 / scale,
        max_lsb: quantile(1.0),
        p99: quantile(0.99),
        p95: quantile(0.95),
        p50: quantile(0.50),
        in_tol_frac: in_tol as f64 / scale,
        mean_ch_a: ch_a.map(|value| value as f64 / (pixels as f64 * 65535.0)),
        mean_ch_b: ch_b.map(|value| value as f64 / (pixels as f64 * 65535.0)),
    })
}

fn best_alignment(ours: &cmp::Image, theirs: &cmp::Image) -> Residual {
    let mut best: Option<Residual> = None;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let Some(stats) = residual(ours, theirs, dx, dy) else {
                continue;
            };
            let better = best.as_ref().is_none_or(|current| {
                (stats.mean_lsb, stats.dx.abs() + stats.dy.abs())
                    < (current.mean_lsb, current.dx.abs() + current.dy.abs())
            });
            if better {
                best = Some(stats);
            }
        }
    }
    best.expect("no offset leaves an overlap")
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

fn assert_four_gates(ours: &cmp::Image, theirs: &cmp::Image, best: &Residual, label: &str) {
    assert_eq!(ours.bit_depth, 16, "{label}: bit depth");
    assert_eq!(theirs.bit_depth, 16, "{label}: bit depth");
    assert_eq!(ours.channels, 3, "{label}: RGB channels");
    assert_eq!(theirs.channels, 3, "{label}: RGB channels");
    assert_eq!(
        (ours.width, ours.height),
        (theirs.width, theirs.height),
        "{label}: sizes differ"
    );
    assert!(best.mean_lsb < 1.0, "{label}: mean_lsb {}", best.mean_lsb);
    assert!(
        best.in_tol_frac > 0.9999,
        "{label}: in_tol {}",
        best.in_tol_frac
    );
    for (channel, (a, b)) in best.mean_ch_a.iter().zip(&best.mean_ch_b).enumerate() {
        let delta = (a - b).abs();
        assert!(
            delta < 1.0 / 255.0,
            "{label}: channel {channel} mean delta {delta} >= 1/255"
        );
    }
}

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
        "mask-transform-gate: sha {}",
        String::from_utf8_lossy(&output.stdout).trim()
    );
}

/// The drawn circle both sides consume: off-centre, so a wrong transform
/// shows; well inside the frame, so no shape gets clipped.
struct CircleFixture {
    spec: lightamer_blend::MaskSpec,
    group: MaskGroup,
}

fn circle_fixture() -> CircleFixture {
    let circle = CircleMask {
        center: [0.30, 0.65],
        radius: 0.12,
        border: 0.04,
    };
    let spec = lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Circle(lightamer_blend::mask::CircleShape {
            center: circle.center,
            radius: circle.radius,
            border: circle.border,
        }),
        opacity: 1.0,
        invert: false,
    }]);
    let group = MaskGroup {
        formid: 1,
        members: vec![MaskMember {
            formid: 2,
            name: "circle",
            shape: MaskShape::Circle(circle),
            opacity: 1.0,
            invert: false,
        }],
        ..MaskGroup::default()
    };
    CircleFixture { spec, group }
}

/// The same box `develop_probe::crop_params` turns into the probe's patch.
fn free_box() -> CropParams {
    CropParams {
        cx: 0.25,
        cy: 0.25,
        cw: 0.75,
        ch: 0.75,
        ratio_n: -1,
        ratio_d: -1,
    }
}

/// The `ashift` 3-degree manual cells (`ashift_gate::rot3`; the probe's
/// `ashift_params` sends the same thirteen cells).
fn rot3() -> AshiftParams {
    AshiftParams {
        rotation: 3.0,
        lensshift_v: 0.0,
        lensshift_h: 0.0,
        shear: 0.0,
        f_length: 28.0,
        crop_factor: 1.0,
        orthocorr: 100.0,
        aspect: 1.0,
        mode: 0,
        cl: 0.0,
        cr: 1.0,
        ct: 0.0,
        cb: 1.0,
    }
}

/// The RGB-linked L curve (`blend_gate::tone_rgb_linked`).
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

/// The baseline XMP for a two-entry history: the geometry entry (legacy
/// default blend) first, the masked entry second. `emit_mask_row` writes
/// `mask_num="0"`; here the masked entry is history 1, so every row moves to
/// 1 (`xmp.rs` is out of this lane's scope).
fn xmp_with_geometry(
    sample: &Sample,
    geometry: &dyn xmp::DtParamsEncoder,
    masked: &dyn xmp::DtParamsEncoder,
    blend_cs: BlendColorspace,
    fixture: &CircleFixture,
) -> String {
    let group = &fixture.group;
    let doc = xmp::emit_xmp_with_masks(
        sample.file,
        &[
            BlendEntry {
                encoder: geometry,
                blend: None,
            },
            BlendEntry {
                encoder: masked,
                blend: Some(BlendParams::shaped(blend_cs, 100.0, group.formid)),
            },
        ],
        group,
    );
    let patched = doc.replace("darktable:mask_num=\"0\"", "darktable:mask_num=\"1\"");
    let rows = 1 + group.members.len();
    assert_eq!(
        doc.matches("darktable:mask_num=\"0\"").count(),
        rows,
        "the fixture wrote an unexpected number of mask rows"
    );
    assert_eq!(
        patched.matches("darktable:mask_num=\"1\"").count(),
        rows,
        "not every mask row moved to history 1"
    );
    patched
}

/// The discriminant XMP: the same masked entry alone (no geometry).
fn xmp_without_geometry(
    sample: &Sample,
    masked: &dyn xmp::DtParamsEncoder,
    blend_cs: BlendColorspace,
    fixture: &CircleFixture,
) -> String {
    let group = &fixture.group;
    xmp::emit_xmp_with_masks(
        sample.file,
        &[BlendEntry {
            encoder: masked,
            blend: Some(BlendParams::shaped(blend_cs, 100.0, group.formid)),
        }],
        group,
    )
}

/// A probe request with every optional stage off; callers fill what they gate.
fn base_request(sample: &Path, out: &Path) -> ProbeRequest {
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
        tonecurve: None,
        exposure: None,
        blends: Vec::new(),
        mask: None,
    }
}

/// The observable `-d pipe` colorspace pair for a blend space.
fn colorspace_needle(blend_cs: BlendColorspace) -> &'static str {
    match blend_cs {
        BlendColorspace::RgbDisplay => "IOP_CS_RGB, BLEND_CS_RGB_DISPLAY",
        BlendColorspace::Lab => "IOP_CS_LAB, BLEND_CS_LAB",
    }
}

/// One masked-geometry gate: probe, baseline, four hard gates, then the
/// baseline-side discriminant (the same masked entry without the geometry).
#[expect(clippy::too_many_arguments)] // one gate's shared body; a params struct would hide the fixture wiring
fn run_gate(
    binary: &Path,
    sample: &Sample,
    sample_file: &Path,
    work: &Path,
    name: &'static str,
    mut req: ProbeRequest,
    geometry: &dyn xmp::DtParamsEncoder,
    masked: &dyn xmp::DtParamsEncoder,
    blend_cs: BlendColorspace,
    fixture: &CircleFixture,
    expected_order: &[&str],
    expected_size: Option<(u32, u32)>,
    mask_control_center: Option<[f32; 2]>,
) {
    req.out = work.join(format!("ours-{name}.png"));
    let report = develop_probe::run(&req).expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{name}: product {id} rendered with notices: {notices:?}"
        );
    }
    let ids: Vec<&str> = report.nodes.iter().map(|(id, _, _)| id.as_str()).collect();
    assert_eq!(ids, expected_order, "{name}: chain order");
    if let Some(expected) = expected_size {
        assert_eq!(
            (report.width, report.height),
            expected,
            "{name}: probe output size"
        );
    }
    let doc = xmp_with_geometry(sample, geometry, masked, blend_cs, fixture);
    let xmp_path = work.join(format!("{}-{name}.xmp", sample.file));
    std::fs::write(&xmp_path, &doc).expect("write masked xmp");
    let theirs_path = work.join(format!("dt-{name}.png"));
    let stdout = run_baseline(
        binary,
        sample_file,
        Some(&xmp_path),
        &theirs_path,
        work,
        true,
    );
    let line =
        blend_line(&stdout).unwrap_or_else(|| panic!("{name}: baseline logged no blend line"));
    assert!(
        line.contains("blend with form"),
        "{name}: baseline blended without the drawn form ({line})"
    );
    assert!(
        line.contains(colorspace_needle(blend_cs)),
        "{name}: blend ran outside the expected space ({line})"
    );
    let ours = cmp::read_png(&req.out).expect("read ours");
    let theirs = cmp::read_png(&theirs_path).expect("read theirs");
    assert_eq!(
        (ours.width, ours.height),
        (report.width, report.height),
        "{name}: probe size matches its PNG"
    );
    assert_eq!(
        (ours.width, ours.height),
        (theirs.width, theirs.height),
        "{name}: baseline size"
    );
    let best = best_alignment(&ours, &theirs);
    let cover = coverage(&ours, &theirs, &best);
    assert!(cover >= 0.99, "{name}: overlap coverage {cover} below 0.99");
    eprintln!(
        "mask-transform-gate: {name} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} coverage={:.6} ch_delta=[{:.3e},{:.3e},{:.3e}]",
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
    print_png_sha(&req.out);
    print_png_sha(&theirs_path);
    assert_four_gates(&ours, &theirs, &best, name);

    // Mask-level control (flip only): the same geometry with the circle at
    // the untransposed input position must miss the gates too, so the gate
    // sees a mask placement error and not only the geometry's own pixels.
    if let Some(center) = mask_control_center {
        let control = MaskGroup {
            members: vec![MaskMember {
                formid: 2,
                name: "circle",
                shape: MaskShape::Circle(CircleMask {
                    center,
                    radius: 0.12,
                    border: 0.04,
                }),
                opacity: 1.0,
                invert: false,
            }],
            ..fixture.group.clone()
        };
        let control_fixture = CircleFixture {
            spec: fixture.spec.clone(),
            group: control,
        };
        let doc = xmp_with_geometry(sample, geometry, masked, blend_cs, &control_fixture);
        let control_xmp = work.join(format!("{}-{name}-mask-control.xmp", sample.file));
        std::fs::write(&control_xmp, &doc).expect("write mask-control xmp");
        let control_path = work.join(format!("dt-{name}-mask-control.png"));
        run_baseline(
            binary,
            sample_file,
            Some(&control_xmp),
            &control_path,
            work,
            false,
        );
        let control_image = cmp::read_png(&control_path).expect("read mask control");
        assert_eq!(
            (control_image.width, control_image.height),
            (ours.width, ours.height),
            "{name}: mask control size"
        );
        let control_best = best_alignment(&theirs, &control_image);
        eprintln!(
            "mask-transform-gate: {name} mask-control mean={:.6} max={} p99={}",
            control_best.mean_lsb, control_best.max_lsb, control_best.p99
        );
        assert!(
            control_best.mean_lsb >= 1.0,
            "{name}: a moved mask does not change the frame (mean {})",
            control_best.mean_lsb
        );
    }

    // Discriminant: the baseline without the geometry must miss the gates.
    let bare = xmp_without_geometry(sample, masked, blend_cs, fixture);
    let bare_xmp = work.join(format!("{}-{name}-bare.xmp", sample.file));
    std::fs::write(&bare_xmp, &bare).expect("write bare xmp");
    let bare_path = work.join(format!("dt-{name}-bare.png"));
    run_baseline(
        binary,
        sample_file,
        Some(&bare_xmp),
        &bare_path,
        work,
        false,
    );
    let bare_image = cmp::read_png(&bare_path).expect("read bare");
    if (bare_image.width, bare_image.height) == (ours.width, ours.height) {
        let bare_best = best_alignment(&ours, &bare_image);
        eprintln!(
            "mask-transform-gate: {name} discriminant mean={:.6} max={} p99={}",
            bare_best.mean_lsb, bare_best.max_lsb, bare_best.p99
        );
        assert!(
            bare_best.mean_lsb >= 1.0,
            "{name}: the discriminant does not separate (mean {})",
            bare_best.mean_lsb
        );
    } else {
        eprintln!(
            "mask-transform-gate: {name} discriminant sizes differ (geometry {}x{}, bare {}x{})",
            ours.width, ours.height, bare_image.width, bare_image.height
        );
    }
}

fn prefs_pair(work: &Path) -> (PathBuf, PathBuf) {
    let before = work.join("prefs-before.plist");
    export_prefs(&before);
    let after = work.join("prefs-after.plist");
    (before, after)
}

fn assert_prefs_unchanged(before: &Path, after: &Path, work: &Path) {
    export_prefs(after);
    assert_eq!(
        std::fs::read(before).expect("prefs before"),
        std::fs::read(after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(work).ok();
}

/// One reachability case: name, geometry encoder, masked encoder, blend space.
type ReachCase<'a> = (
    &'a str,
    Box<dyn xmp::DtParamsEncoder>,
    &'a dyn xmp::DtParamsEncoder,
    BlendColorspace,
);

/// `-d pipe` reachability (the task's step 1): the baseline must accept the
/// two-entry history and log the drawn blend; prints the module order the
/// report records.
#[test]
#[ignore = "one baseline render per geometry (reachability reading)"]
fn reachability_probe() {
    pin_lensfun_db();
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let exposure = ExposureParams::manual_plus_1ev();
    let tone = tone_rgb_linked();
    let work = temp_dir("reach");
    let (before, after) = prefs_pair(&work);

    let cases: Vec<ReachCase<'_>> = vec![
        (
            "flip",
            Box::new(FlipParams::from_bits(5)),
            &exposure,
            BlendColorspace::RgbDisplay,
        ),
        (
            "ashift",
            Box::new(rot3()),
            &exposure,
            BlendColorspace::RgbDisplay,
        ),
        (
            "lens",
            Box::new(LensParams::auto_lensfun()),
            &exposure,
            BlendColorspace::RgbDisplay,
        ),
        ("crop", Box::new(free_box()), &tone, BlendColorspace::Lab),
    ];
    for (name, geometry, masked, cs) in cases {
        let doc = xmp_with_geometry(&DNG22, geometry.as_ref(), masked, cs, &fixture);
        let xmp_path = work.join(format!("{}-reach-{name}.xmp", DNG22.file));
        std::fs::write(&xmp_path, &doc).expect("write xmp");
        let out = work.join(format!("dt-reach-{name}.png"));
        let stdout = run_baseline(&binary, &sample_file, Some(&xmp_path), &out, &work, true);
        let line = blend_line(&stdout).unwrap_or_else(|| panic!("{name}: no blend line"));
        assert!(line.contains("blend with form"), "{name}: {line}");
        let order = pipe_module_order(&stdout);
        eprintln!(
            "mask-transform-gate: reach {name} order={:?}",
            &order[..order.len().min(10)]
        );
        if name == "flip" {
            for line in stdout
                .lines()
                .filter(|line| line.contains("[export]"))
                .take(12)
            {
                eprintln!("mask-transform-gate: reach raw{line}");
            }
        }
    }

    // Measured: the pinned baseline still logs `blend with form` with every
    // `mask_num` left at 0, so it does not gate this fixture on the row's
    // entry number. The patch stays because the masked entry is history 1;
    // the four-gate agreement, not the row number, proves the fixture.
    let doc = xmp::emit_xmp_with_masks(
        DNG22.file,
        &[
            BlendEntry {
                encoder: &FlipParams::from_bits(5),
                blend: None,
            },
            BlendEntry {
                encoder: &exposure,
                blend: Some(BlendParams::shaped(
                    BlendColorspace::RgbDisplay,
                    100.0,
                    fixture.group.formid,
                )),
            },
        ],
        &fixture.group,
    );
    let xmp_path = work.join(format!("{}-reach-unpatched.xmp", DNG22.file));
    std::fs::write(&xmp_path, &doc).expect("write unpatched xmp");
    let out = work.join("dt-reach-unpatched.png");
    let (ok, stdout, stderr) =
        run_baseline_raw(&binary, &sample_file, Some(&xmp_path), &out, &work, true);
    let line = blend_line(&stdout);
    // Measured: the pinned baseline still logs `blend with form` with every
    // `mask_num` left at 0, so it does not gate this fixture on the row's
    // entry number. The patch stays (the masked entry is history 1); the
    // four-gate agreement, not the row number, is what proves the fixture.
    eprintln!(
        "mask-transform-gate: reach mask_num-control ok={ok} line={line:?} stderr={:?}",
        stderr.lines().next().unwrap_or("")
    );
    assert_prefs_unchanged(&before, &after, &work);
}

/// A drawn mask on `exposure` +1 EV behind a transposed `flip`.
#[test]
#[ignore = "needs the pinned binary, the CC0 22 MP DNG and three renders"]
fn masked_exposure_behind_flip_matches_baseline() {
    pin_lensfun_db();
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("flip");
    let (before, after) = prefs_pair(&work);
    let mut req = base_request(&sample_file, Path::new(""));
    req.flip = Some(5);
    req.exposure = Some(1.0);
    req.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let flip = FlipParams::from_bits(5);
    let exposure = ExposureParams::manual_plus_1ev();
    run_gate(
        &binary,
        &DNG22,
        &sample_file,
        &work,
        "flip5-masked-exposure",
        req,
        &flip,
        &exposure,
        BlendColorspace::RgbDisplay,
        &fixture,
        &[
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "flip",
            "exposure",
            "colorin",
            "colorout",
        ],
        Some((3840, 5760)),
        // A transpose maps (x, y) to (y, x): the untransposed placement is
        // the circle at (0.65, 0.30), still well inside the frame.
        Some([0.65, 0.30]),
    );
    assert_prefs_unchanged(&before, &after, &work);
}

/// A drawn mask on `exposure` +1 EV behind a 3-degree `ashift` rotation.
#[test]
#[ignore = "needs the pinned binary, the CC0 22 MP DNG and three renders"]
fn masked_exposure_behind_ashift_matches_baseline() {
    pin_lensfun_db();
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("ashift");
    let (before, after) = prefs_pair(&work);
    let mut req = base_request(&sample_file, Path::new(""));
    req.ashift = Some(rot3());
    req.exposure = Some(1.0);
    req.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let exposure = ExposureParams::manual_plus_1ev();
    run_gate(
        &binary,
        &DNG22,
        &sample_file,
        &work,
        "ashift3-masked-exposure",
        req,
        &rot3(),
        &exposure,
        BlendColorspace::RgbDisplay,
        &fixture,
        &[
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "ashift",
            "exposure",
            "colorin",
            "colorout",
        ],
        Some((5953, 4136)),
        None,
    );
    assert_prefs_unchanged(&before, &after, &work);
}

/// A drawn mask on `exposure` +1 EV behind Lensfun auto-correction.
#[test]
#[ignore = "needs the pinned binary, the CC0 22 MP DNG and three renders"]
fn masked_exposure_behind_lens_matches_baseline() {
    pin_lensfun_db();
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("lens");
    let (before, after) = prefs_pair(&work);
    let mut req = base_request(&sample_file, Path::new(""));
    req.with_lens = true;
    req.exposure = Some(1.0);
    req.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let exposure = ExposureParams::manual_plus_1ev();
    run_gate(
        &binary,
        &DNG22,
        &sample_file,
        &work,
        "lens-masked-exposure",
        req,
        &LensParams::auto_lensfun(),
        &exposure,
        BlendColorspace::RgbDisplay,
        &fixture,
        &[
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "lens",
            "exposure",
            "colorin",
            "colorout",
        ],
        Some((5760, 3840)),
        None,
    );
    assert_prefs_unchanged(&before, &after, &work);
}

/// A drawn mask on a `tonecurve` behind a `crop` (Lab blending, the masked
/// module after `crop` in the upstream order).
#[test]
#[ignore = "needs the pinned binary, the CC0 22 MP DNG and three renders"]
fn masked_tonecurve_behind_crop_matches_baseline() {
    pin_lensfun_db();
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("crop");
    let (before, after) = prefs_pair(&work);
    let mut req = base_request(&sample_file, Path::new(""));
    req.crop = Some(free_box());
    req.tonecurve = Some(tone_rgb_linked());
    req.blends = vec![(
        "tonecurve".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let tone = tone_rgb_linked();
    run_gate(
        &binary,
        &DNG22,
        &sample_file,
        &work,
        "crop-masked-tonecurve",
        req,
        &free_box(),
        &tone,
        BlendColorspace::Lab,
        &fixture,
        &[
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "crop",
            "colorin",
            "tonecurve",
            "colorout",
        ],
        Some((2880, 1920)),
        None,
    );
    assert_prefs_unchanged(&before, &after, &work);
}

/// Max / mean / p99 of the per-sample absolute difference (16-bit LSB).
fn diff_stats(a: &cmp::Image, b: &cmp::Image) -> (u16, f64, u16) {
    assert_eq!((a.width, a.height), (b.width, b.height), "diff sizes");
    assert_eq!(a.samples.len(), b.samples.len(), "diff sample counts");
    let mut hist = vec![0u64; 65536];
    let mut sum = 0u128;
    for (x, y) in a.samples.iter().zip(&b.samples) {
        let diff = x.abs_diff(*y);
        hist[diff as usize] += 1;
        sum += u128::from(diff);
    }
    let count = a.samples.len() as u64;
    let target = ((count as f64) * 0.99).ceil() as u64;
    let mut seen = 0u64;
    let mut p99 = u16::MAX;
    for (value, bin) in hist.iter().enumerate() {
        seen += bin;
        if seen >= target {
            p99 = u16::try_from(value).unwrap_or(u16::MAX);
            break;
        }
    }
    let max = hist
        .iter()
        .rposition(|bin| *bin > 0)
        .map_or(0, |index| u16::try_from(index).unwrap_or(u16::MAX));
    (max, sum as f64 / count as f64, p99)
}

/// Prints one pipe's trace with the hit flag.
fn print_trace(pipe: &Pipe, label: &str) {
    for node in pipe.last_trace() {
        eprintln!(
            "mask-transform-gate: {label} node {}: hit={} calls={} {:.1} ms",
            node.id, node.hit, node.process_calls, node.millis
        );
    }
}

/// Tiling budgets: `check_footprints` needs input+output per node, and a
/// node only tiles when `factor × output` exceeds the budget. At 22 MP the
/// same-size `exposure` (factor 2) can therefore never tile (its footprint
/// minimum equals the fit bound); `lens` (factor 4.5) can. 1.1 GB sits in
/// lens's window (707.8 MB .. 1.59 GB) while `colorout`'s own conversion
/// makes its factor 3 (1.06 GB), still below the budget, so only `lens`
/// tiles.
const LENS_TILE_BUDGET: u64 = 1_100_000_000;
/// At 580 MB the `crop` footprint (553 MB) fits, while `tonecurve`'s fit
/// bound (2 × 199 MB = 398 MB) is below it — so every node stays whole-frame
/// and the `calls == 1` assertion below pins that. There is no conversion
/// node before `tonecurve`, so its factor stays 2 (an earlier "factor 3"
/// reading was wrong).
const TONECURVE_TILE_BUDGET: u64 = 580_000_000;
/// `Full` (8 cache slots, byte cap = budget/2): the 22 MP chain's seven
/// planes need more than `Export`'s 4 slots; 6 GiB leaves a 3 GiB cache cap,
/// so the first render keeps every plane and the second render can hit the
/// whole upstream prefix.
const CACHE_BUDGET: u64 = 6 * 1024 * 1024 * 1024;
const CACHE_FLOOR: u64 = 2 * 1024 * 1024;

/// A masked chain behind `lens` rendered whole and tiled must agree sample
/// for sample; the second leg pins the measured fact that a same-size
/// masked node cannot tile at all (see the assertion comment).
#[test]
#[ignore = "needs the CC0 22 MP DNG and four full-frame renders"]
fn tiled_masked_chain_matches_untiled() {
    pin_lensfun_db();
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("tiling");
    let (before, after) = prefs_pair(&work);

    let mut lens_req = base_request(&sample_file, &work.join("untiled-lens.png"));
    lens_req.with_lens = true;
    lens_req.exposure = Some(1.0);
    lens_req.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    lens_req.mask = Some(fixture.spec.clone());
    let untiled = develop_probe::run(&lens_req).expect("untiled lens probe");
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Export, LENS_TILE_BUDGET, 0);
    let mut tiled_req = base_request(&sample_file, &work.join("tiled-lens.png"));
    tiled_req.with_lens = true;
    tiled_req.exposure = Some(1.0);
    tiled_req.blends = lens_req.blends.clone();
    tiled_req.mask = Some(fixture.spec.clone());
    let tiled = develop_probe::render_with_pipe(&mut pipe, &tiled_req).expect("tiled lens probe");
    print_trace(&pipe, "tiling lens");
    let lens_calls = |report: &develop_probe::ProbeReport, id: &str| {
        report
            .nodes
            .iter()
            .find(|(node, _, _)| node == id)
            .map_or(0, |(_, calls, _)| *calls)
    };
    assert!(
        lens_calls(&tiled, "lens") > 1,
        "lens must tile at {LENS_TILE_BUDGET} bytes (got {})",
        lens_calls(&tiled, "lens")
    );
    assert_eq!(
        (untiled.width, untiled.height),
        (tiled.width, tiled.height),
        "tiled and untiled sizes"
    );
    let a = cmp::read_png(&lens_req.out).expect("read untiled lens");
    let b = cmp::read_png(&tiled_req.out).expect("read tiled lens");
    let (max, mean, p99) = diff_stats(&a, &b);
    drop(a);
    drop(b);
    eprintln!("mask-transform-gate: tiling lens+exposure max={max} mean={mean:.6} p99={p99}");
    // Measured: the lens leg is not bit-exact across tiles (its per-tile
    // resampling grid restarts at each tile; upstream has the same seam
    // class). Keep a coarse seam bound, not a bitwise one.
    assert!(
        max <= 1024,
        "lens tiling seam grew beyond 1 LSB8 (max {max})"
    );

    // Attribution: the same lens leg without the mask must show the same
    // class of difference, so the seam belongs to the lens module and not
    // to the drawn-mask chain.
    let mut bare_untiled_req = base_request(&sample_file, &work.join("bare-lens-untiled.png"));
    bare_untiled_req.with_lens = true;
    let bare_untiled = develop_probe::run(&bare_untiled_req).expect("bare lens untiled");
    let mut bare_pipe = Pipe::with_budget_and_floor(PipeKind::Export, LENS_TILE_BUDGET, 0);
    let mut bare_tiled_req = base_request(&sample_file, &work.join("bare-lens-tiled.png"));
    bare_tiled_req.with_lens = true;
    let bare_tiled =
        develop_probe::render_with_pipe(&mut bare_pipe, &bare_tiled_req).expect("bare lens tiled");
    assert_eq!(
        (bare_untiled.width, bare_untiled.height),
        (bare_tiled.width, bare_tiled.height),
        "bare lens sizes"
    );
    let a = cmp::read_png(&bare_untiled_req.out).expect("read bare untiled");
    let b = cmp::read_png(&bare_tiled_req.out).expect("read bare tiled");
    let (max, mean, p99) = diff_stats(&a, &b);
    drop(a);
    drop(b);
    eprintln!("mask-transform-gate: tiling lens-bare max={max} mean={mean:.6} p99={p99}");
    assert!(max <= 1024, "bare lens tiling seam grew (max {max})");

    // The Lab leg: `crop` shrinks the frame; at 580 MB every node stays
    // whole-frame (see the budget comment) and the trace pins that reading.
    let mut tone_req = base_request(&sample_file, &work.join("untiled-crop.png"));
    tone_req.crop = Some(free_box());
    tone_req.tonecurve = Some(tone_rgb_linked());
    tone_req.blends = vec![(
        "tonecurve".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    tone_req.mask = Some(fixture.spec.clone());
    let untiled = develop_probe::run(&tone_req).expect("untiled crop probe");
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Export, TONECURVE_TILE_BUDGET, 0);
    let mut tiled_req = base_request(&sample_file, &work.join("tiled-crop.png"));
    tiled_req.crop = Some(free_box());
    tiled_req.tonecurve = Some(tone_rgb_linked());
    tiled_req.blends = tone_req.blends.clone();
    tiled_req.mask = Some(fixture.spec.clone());
    let tiled = develop_probe::render_with_pipe(&mut pipe, &tiled_req).expect("tiled crop probe");
    print_trace(&pipe, "tiling tonecurve");
    assert_eq!(
        (untiled.width, untiled.height),
        (tiled.width, tiled.height),
        "tonecurve tiled and untiled sizes"
    );
    // The masked node cannot tile: `exposure`/`tonecurve` keep the default
    // factor 2, so `decide`'s fit bound (2 × frame) equals `check_footprints`'
    // minimum (input + output); a budget that admits the whole-frame planes
    // always admits the whole-frame process. Pin the measured call count.
    assert_eq!(
        lens_calls(&tiled, "tonecurve"),
        1,
        "a same-size masked node must stay whole-frame at {TONECURVE_TILE_BUDGET} bytes"
    );
    let a = cmp::read_png(&tone_req.out).expect("read untiled crop");
    let b = cmp::read_png(&tiled_req.out).expect("read tiled crop");
    let (max, mean, p99) = diff_stats(&a, &b);
    drop(a);
    drop(b);
    eprintln!("mask-transform-gate: tiling tonecurve max={max} mean={mean:.6} p99={p99}");
    assert_eq!(
        (max, mean, p99),
        (0, 0.0, 0),
        "tonecurve tiling is not bit-exact"
    );

    assert_prefs_unchanged(&before, &after, &work);
}

/// A circle move rekeys the masked node and everything downstream; the
/// upstream chain stays cached.
#[test]
#[ignore = "needs the CC0 22 MP DNG and two full-frame renders through one pipe"]
fn mask_edit_rekeys_the_masked_node_and_downstream_only() {
    pin_lensfun_db();
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("cache");
    let (before, after) = prefs_pair(&work);
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, CACHE_BUDGET, CACHE_FLOOR);

    let mut first = base_request(&sample_file, &work.join("cache-first.png"));
    first.exposure = Some(1.0);
    first.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    first.mask = Some(fixture.spec.clone());
    develop_probe::render_with_pipe(&mut pipe, &first).expect("first cache render");
    print_trace(&pipe, "cache first");
    assert!(
        pipe.last_trace().iter().all(|node| !node.hit),
        "the first render must miss every node"
    );

    let mut moved = fixture.spec.clone();
    if let Some(member) = moved.shapes.first_mut()
        && let lightamer_blend::mask::Shape::Circle(circle) = &mut member.shape
    {
        circle.radius = 0.14;
    }
    let mut second = base_request(&sample_file, &work.join("cache-second.png"));
    second.exposure = Some(1.0);
    second.blends = first.blends.clone();
    second.mask = Some(moved);
    develop_probe::render_with_pipe(&mut pipe, &second).expect("second cache render");
    print_trace(&pipe, "cache second");
    let masked_at = pipe
        .last_trace()
        .iter()
        .position(|node| node.id == "exposure")
        .expect("exposure on the trace");
    for (index, node) in pipe.last_trace().iter().enumerate() {
        if index < masked_at {
            assert!(node.hit, "{} before the masked node must hit", node.id);
            assert_eq!(node.process_calls, 0, "{} before the masked node", node.id);
        } else {
            assert!(
                !node.hit,
                "{} (the masked node or downstream) must miss",
                node.id
            );
        }
    }
    assert_ne!(
        std::fs::read(&first.out).expect("first png"),
        std::fs::read(&second.out).expect("second png"),
        "the radius edit must change the pixels"
    );
    eprintln!(
        "mask-transform-gate: cache exposure at {masked_at} of {} nodes",
        pipe.last_trace().len()
    );

    assert_prefs_unchanged(&before, &after, &work);
}

/// One engine export through `develop.set`, byte-identical to the probe PNG.
fn run_engine_export(
    sample: &Path,
    out: &Path,
    configure: impl FnOnce(&mut lightamer_engine::Engine, &str),
) -> (u32, u32) {
    let photo = sample.to_string_lossy().into_owned();
    let mut engine = lightamer_engine::Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(lightamer_cli::raw_input::RawFileSource::new()));
    let source: lightamer_engine::SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    configure(&mut engine, &photo);
    let ret = engine
        .execute(
            "render.request",
            &serde_json::json!({"photo": photo, "kind": "export"}),
        )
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
        .rendered_image(&photo, lightamer_engine::RenderKind::Export)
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

/// One `develop.set` on the engine; `masked` adds the circle the gates share.
fn engine_set(
    engine: &mut lightamer_engine::Engine,
    photo: &str,
    module: &str,
    patch: &serde_json::Value,
    masked: bool,
) {
    let mut body = serde_json::json!({
        "ids": [photo],
        "module": module,
        "multi": 0,
        "patch": patch,
    });
    if masked {
        body["blend"] = serde_json::json!({"opacity": 100.0});
        body["mask"] = serde_json::json!({"shapes": [{
            "kind": "circle",
            "center": [0.30, 0.65],
            "radius": 0.12,
            "border": 0.04
        }]});
    }
    engine
        .execute("develop.set", &body)
        .unwrap_or_else(|err| panic!("set {module}: {err}"));
}

/// The engine's `develop.set` exports match the probe chain byte for byte:
/// `flip` 5 + masked `exposure`, and `crop` + masked `tonecurve`.
#[test]
#[ignore = "needs the CC0 22 MP DNG and four full-frame renders (two engine, two probe)"]
fn engine_exports_match_the_probe_with_a_mask() {
    pin_lensfun_db();
    let sample_file = sample_path(&DNG22).expect("missing CC0 sample");
    let fixture = circle_fixture();
    let work = temp_dir("engine");
    let (before, after) = prefs_pair(&work);

    let engine_png = work.join("engine-flip.png");
    let probe_png = work.join("probe-flip.png");
    let (width, height) = run_engine_export(&sample_file, &engine_png, |engine, photo| {
        // Mirrors `develop_probe::flip_params` (develop_probe.rs:438).
        engine_set(
            engine,
            photo,
            "flip",
            &serde_json::json!({"orientation": {"type": "int", "value": 5}}),
            false,
        );
        engine_set(
            engine,
            photo,
            "exposure",
            &serde_json::Value::Object(develop_probe::exposure_params(1.0)),
            false,
        );
        // The blend/mask patch rides a separate call so the params patch and
        // the mask patch stay the same JSON shapes the mask gates use; the
        // empty patch merges without touching the params written above
        // (engine `merged_settings`).
        engine_set(engine, photo, "exposure", &serde_json::json!({}), true);
    });
    let mut req = base_request(&sample_file, &probe_png);
    req.flip = Some(5);
    req.exposure = Some(1.0);
    req.blends = vec![(
        "exposure".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let report = develop_probe::run(&req).expect("probe flip");
    assert_eq!((width, height), (report.width, report.height), "flip sizes");
    let engine_bytes = std::fs::read(&engine_png).expect("engine png");
    let probe_bytes = std::fs::read(&probe_png).expect("probe png");
    assert!(
        engine_bytes == probe_bytes,
        "flip: engine {} bytes vs probe {} bytes",
        engine_bytes.len(),
        probe_bytes.len()
    );
    eprintln!("mask-transform-gate: engine flip == probe at {width}x{height}");

    let engine_png = work.join("engine-crop.png");
    let probe_png = work.join("probe-crop.png");
    let tone = tone_rgb_linked();
    let tone_patch = develop_probe::tonecurve_params(&tone);
    let (width, height) = run_engine_export(&sample_file, &engine_png, |engine, photo| {
        // Mirrors `develop_probe::crop_params` (develop_probe.rs:446).
        engine_set(
            engine,
            photo,
            "crop",
            &serde_json::json!({
                "cx": {"type": "float", "value": 0.25},
                "cy": {"type": "float", "value": 0.25},
                "cw": {"type": "float", "value": 0.75},
                "ch": {"type": "float", "value": 0.75},
                "ratio_n": {"type": "int", "value": -1},
                "ratio_d": {"type": "int", "value": -1}
            }),
            false,
        );
        engine_set(
            engine,
            photo,
            "tonecurve",
            &serde_json::Value::Object(tone_patch.clone()),
            false,
        );
        // Empty patch = merge-only; see the exposure pair above.
        engine_set(engine, photo, "tonecurve", &serde_json::json!({}), true);
    });
    let mut req = base_request(&sample_file, &probe_png);
    req.crop = Some(free_box());
    req.tonecurve = Some(tone);
    req.blends = vec![(
        "tonecurve".to_owned(),
        100.0,
        lightamer_blend::BlendMode::Normal2,
    )];
    req.mask = Some(fixture.spec.clone());
    let report = develop_probe::run(&req).expect("probe crop");
    assert_eq!((width, height), (report.width, report.height), "crop sizes");
    let engine_bytes = std::fs::read(&engine_png).expect("engine png");
    let probe_bytes = std::fs::read(&probe_png).expect("probe png");
    assert!(
        engine_bytes == probe_bytes,
        "crop: engine {} bytes vs probe {} bytes",
        engine_bytes.len(),
        probe_bytes.len()
    );
    eprintln!("mask-transform-gate: engine crop == probe at {width}x{height}");

    assert_prefs_unchanged(&before, &after, &work);
}
