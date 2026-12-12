// SPDX-License-Identifier: GPL-3.0-or-later
//! B14-1a oracle gates for drawn masks: does the pinned baseline accept an
//! XMP `masks_history` group, does it blend `with form`, and does our
//! rasterizer land inside the four hard gates.
//!
//! Step 1 (the probe, `mask_probe_baseline_reads_the_group`) answers the
//! design questions before any implementation: acceptance, the `-d pipe`
//! blend line, and the two-sided positive control (a masked render must
//! differ from both the unblended and the module-less render, and must agree
//! with each in the right region). The pixel gates compare our probe chain
//! against the baseline with a circle and with a gradient.
//!
//! `#[ignore]`: the probe renders four 22 MP baseline exports (empty,
//! unblended, circle, gradient), the shape gate two baseline plus two probe
//! renders, and the engine gate one baseline, two probe, and one engine
//! render. Run explicitly (prefer `--release`, one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test mask_gate \
//!   -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Every rendering test exports `org.darktable` preferences before the first
//! and after the last `darktable-cli` run and requires the pair
//! byte-identical; baseline runs are isolated (`--configdir/--cachedir/
//! --tmpdir` plus an empty `XDG_DATA_HOME`).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::similar_names, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::develop_probe;
use lightamer_cli::xmp::{
    self, BlendColorspace, BlendEntry, BlendParams, CircleMask, EllipseMask, ExposureParams,
    GradientMask, MaskGroup, MaskMember, MaskShape, ParametricMask, ToneCurveParams,
};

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

/// Zero crop (`crop 0/0/0/0`): the identity space's regression sample.
const RW2: Sample = Sample {
    file: "Panasonic_DC-S9_ISO200_3_2.RW2",
    width: 6016,
    height: 4016,
};

/// Cropped side borders (uncropped 9728x6656): the fast `fill_facts` guard.
const A7R5: Sample = Sample {
    file: "7RM5-LosslessCompressedLarge.ARW",
    width: 9568,
    height: 6376,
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
        "lightamer-mask-gate-{tag}-{}-{nanos}",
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

/// One baseline render; returns its stdout (the `-d pipe` log rides there).
fn run_baseline(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
    pipe_log: bool,
) -> String {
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

/// A circle at the frame center, radius 0.25, border 0.05 (input-normalized).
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

/// A sigmoidal gradient: center pivot, no rotation, soft falloff downward.
fn center_gradient() -> MaskGroup {
    MaskGroup {
        formid: 1,
        members: vec![MaskMember {
            formid: 2,
            name: "gradient",
            shape: MaskShape::Gradient(GradientMask {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                // Narrow enough that the top and bottom of the frame sit at
                // the clamped ends of the sigmoid (0.1: erf(2.7) ~ 1).
                compression: 0.1,
                steepness: 1.0,
                curvature: 0.0,
                linear: false,
            }),
            opacity: 1.0,
            invert: false,
        }],
        ..MaskGroup::default()
    }
}

/// The exposure +1 EV entry, unshaped (the "module, no blend" reference).
fn exposure_entry() -> ExposureParams {
    ExposureParams::manual_plus_1ev()
}

/// The masked exposure entry: the same module plus a shaped blend blob.
fn masked_entries(encoder: &ExposureParams, group: &MaskGroup) -> String {
    xmp::emit_xmp_with_masks(
        DNG22.file,
        &[BlendEntry {
            encoder,
            blend: Some(BlendParams::shaped(
                BlendColorspace::RgbDisplay,
                100.0,
                group.formid,
            )),
        }],
        group,
    )
}

/// Mean absolute difference of two decoded 16-bit RGB images, 0..65535.
fn mean_abs_diff(a: &cmp::Image, b: &cmp::Image) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height), "sizes");
    let total: u64 = a
        .samples
        .iter()
        .zip(&b.samples)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    total as f64 / a.samples.len() as f64
}

/// One pixel's absolute channel difference (x, y in image pixels).
fn pixel_diff(a: &cmp::Image, b: &cmp::Image, x: u32, y: u32) -> u32 {
    let at = (y as usize * a.width as usize + x as usize) * 3;
    (0..3)
        .map(|channel| u32::from(a.samples[at + channel].abs_diff(b.samples[at + channel])))
        .max()
        .unwrap_or(0)
}

/// The `-d pipe` blend line for the exposure module, if any.
fn blend_line(stdout: &str) -> Option<&str> {
    stdout
        .lines()
        .find(|line| line.contains("blend with form") || line.contains("blend without form"))
}

/// `fill_facts` must take the uncropped size from the metadata, not rebuild
/// it from the active area: the A7R5 sensor is 9728x6656 with a 9568x6376
/// active area (borders cropped, no left/top offset), so the two can only
/// agree by accident. Metadata-only probe: no pixels decoded.
#[test]
fn decode_facts_carry_the_uncropped_sensor_size() {
    let Some(sample) = sample_path(&A7R5) else {
        return;
    };
    let mut image = lightamer_decode::RawImage::open(&sample).expect("open the ARW");
    let meta = image.probe_metadata().expect("metadata probe");
    let facts = lightamer_decode::pipe::pipe_image(&meta).expect("pipe facts");
    let raw = facts.raw.expect("RAW facts");
    assert_eq!((raw.p_width, raw.p_height), (9568, 6376), "active area");
    assert_eq!(
        (raw.uncropped_width, raw.uncropped_height),
        (9728, 6656),
        "uncropped sensor"
    );
    assert_eq!((raw.crop_x, raw.crop_y), (0, 0), "no top/left crop");
}

/// The two new sensor facts take part in `RawFacts`' bitwise equality and
/// hash (the engine/probe drift checks compare whole `ImageInfo`s).
#[test]
fn raw_facts_compare_and_hash_the_uncropped_size() {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let base = lightamer_iop_traits::RawFacts {
        black: [0; 4],
        white: 1,
        wb: [1.0; 4],
        xyz_to_cam_d65: None,
        cam_to_xyz_d65: None,
        cfa: lightamer_iop_traits::CfaPattern::Bayer([
            lightamer_iop_traits::CfaColor::Red,
            lightamer_iop_traits::CfaColor::Green,
            lightamer_iop_traits::CfaColor::Green,
            lightamer_iop_traits::CfaColor::Blue,
        ]),
        crop_x: 0,
        crop_y: 0,
        p_width: 160,
        p_height: 90,
        uncropped_width: 200,
        uncropped_height: 100,
        linear_response_limit: 1.0,
        iso: 0.0,
        hdr: false,
        four_bayer: false,
        s_raw: false,
        monochrome: false,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    };
    let hash = |facts: &lightamer_iop_traits::RawFacts| {
        let mut hasher = DefaultHasher::new();
        facts.hash(&mut hasher);
        hasher.finish()
    };
    let mut width = base;
    width.uncropped_width = 201;
    let mut height = base;
    height.uncropped_height = 101;
    for flipped in [width, height] {
        assert_ne!(
            base, flipped,
            "a changed uncropped size must compare unequal"
        );
        assert_ne!(hash(&base), hash(&flipped), "and must hash apart");
    }
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (four baseline renders)"]
fn mask_probe_baseline_reads_the_group() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("probe");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    let encoder = exposure_entry();
    // Base image (no module at all): the "masked region must stay like this
    // outside the shape" reference.
    let empty = work.join("empty.png");
    run_baseline(&binary, &sample, None, &empty, &work, false);
    // Exposure +1 EV without blending: the "inside the shape" reference.
    let noblend_xmp = work.join("noblend.xmp");
    std::fs::write(&noblend_xmp, xmp::emit_xmp(DNG22.file, &[&encoder])).expect("write noblend");
    let noblend = work.join("noblend.png");
    run_baseline(&binary, &sample, Some(&noblend_xmp), &noblend, &work, false);
    let empty_img = cmp::read_png(&empty).expect("empty png");
    let noblend_img = cmp::read_png(&noblend).expect("noblend png");

    for (tag, group) in [("circle", center_circle()), ("gradient", center_gradient())] {
        let xmp_path = work.join(format!("{tag}.xmp"));
        std::fs::write(&xmp_path, masked_entries(&encoder, &group)).expect("write masked xmp");
        let out = work.join(format!("{tag}.png"));
        let stdout = run_baseline(&binary, &sample, Some(&xmp_path), &out, &work, true);
        eprintln!("--- {tag} blend lines ---");
        for line in stdout
            .lines()
            .filter(|line| line.contains("blend") || line.contains("exposure"))
        {
            eprintln!("{tag}: {line}");
        }
        let line = blend_line(&stdout).unwrap_or_else(|| {
            panic!("no blend line in -d pipe for {tag}: baseline did not blend")
        });
        assert!(
            line.contains("blend with form"),
            "{tag}: baseline blended without the drawn form ({line})"
        );
        assert!(
            line.contains("IOP_CS_RGB, BLEND_CS_RGB_DISPLAY"),
            "{tag}: blend ran outside display RGB ({line})"
        );
        assert!(
            !stdout.contains("BLEND_CS_NONE"),
            "{tag}: baseline skipped blending"
        );
        let masked = cmp::read_png(&out).expect("masked png");
        let vs_noblend = mean_abs_diff(&masked, &noblend_img);
        let vs_empty = mean_abs_diff(&masked, &empty_img);
        eprintln!(
            "{tag}: mean |masked-noblend| = {vs_noblend:.3} mean |masked-empty| = {vs_empty:.3}"
        );
        // Positive control: the mask must actually carve the frame, so the
        // masked render differs from both references in the mean.
        assert!(
            vs_noblend > 100.0 && vs_empty > 100.0,
            "{tag}: the masked render equals a reference (blend off or module off)"
        );
        // Region controls: where the shape is opaque the masked render must
        // equal the unblended one; where it is empty, the module-less one.
        // The circle is opaque at the center and empty in the corner; the
        // gradient runs from opaque at the top edge to empty at the bottom.
        let ((on_x, on_y), (off_x, off_y)) = match tag {
            "circle" => (
                (DNG22.width / 2, DNG22.height / 2),
                (DNG22.width / 20, DNG22.height / 20),
            ),
            _ => (
                (DNG22.width / 2, DNG22.height / 100),
                (DNG22.width / 2, DNG22.height - DNG22.height / 100),
            ),
        };
        let inside = pixel_diff(&masked, &noblend_img, on_x, on_y);
        let outside = pixel_diff(&masked, &empty_img, off_x, off_y);
        let inside_off = pixel_diff(&masked, &empty_img, on_x, on_y);
        let outside_on = pixel_diff(&masked, &noblend_img, off_x, off_y);
        eprintln!(
            "{tag}: opaque point masked-vs-noblend={inside} masked-vs-empty={inside_off}; empty point masked-vs-empty={outside} masked-vs-noblend={outside_on}"
        );
        assert!(
            inside <= 2 && outside <= 2,
            "{tag}: region control failed (opaque {inside}, empty {outside})"
        );
        assert!(
            inside_off > 100 && outside_on > 100,
            "{tag}: the shape is not where the blend is (center {inside_off}, corner {outside_on})"
        );
    }

    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// Full-chain gates: our probe chain against the baseline for a masked
// exposure, plus the engine path.
// ---------------------------------------------------------------------------

use lightamer_cli::develop_probe::ProbeRequest;

/// The two shape variants: the spec our rasterizer consumes and the XMP
/// form rows the baseline reads, built from the same numbers.
struct MaskVariant {
    name: &'static str,
    spec: lightamer_blend::MaskSpec,
    group: MaskGroup,
}

fn circle_variant() -> MaskVariant {
    let circle = CircleMask {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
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
    MaskVariant {
        name: "circle",
        spec,
        group,
    }
}

fn gradient_variant() -> MaskVariant {
    let gradient = GradientMask {
        anchor: [0.5, 0.5],
        rotation: 0.0,
        compression: 0.1,
        steepness: 1.0,
        curvature: 0.0,
        linear: false,
    };
    let spec = lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Gradient(lightamer_blend::mask::GradientShape {
            anchor: gradient.anchor,
            rotation: gradient.rotation,
            compression: gradient.compression,
            steepness: gradient.steepness,
            curvature: gradient.curvature,
            linear: gradient.linear,
        }),
        opacity: 1.0,
        invert: false,
    }]);
    let group = MaskGroup {
        formid: 1,
        members: vec![MaskMember {
            formid: 2,
            name: "gradient",
            shape: MaskShape::Gradient(gradient),
            opacity: 1.0,
            invert: false,
        }],
        ..MaskGroup::default()
    };
    MaskVariant {
        name: "gradient",
        spec,
        group,
    }
}

/// One probe request: exposure +1 EV, one uniform blend at 100 carrying the
/// drawn mask.
fn masked_probe_request(
    sample: &Path,
    out: &Path,
    spec: &lightamer_blend::MaskSpec,
) -> ProbeRequest {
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
        exposure: Some(1.0),
        blends: vec![(
            "exposure".to_owned(),
            100.0,
            lightamer_blend::BlendMode::Normal2,
        )],
        mask: Some(spec.clone()),
    }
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

/// One masked variant end to end: probe with the drawn mask, baseline with
/// the same group in `masks_history`, the four hard gates at the best offset.
fn run_masked_variant(
    binary: &Path,
    sample: &Sample,
    variant: &MaskVariant,
    work: &Path,
) -> Residual {
    let sample_file = sample_path(sample).expect("missing CC0 sample");
    let ours_path = work.join(format!("ours-{}.png", variant.name));
    let theirs_path = work.join(format!("dt-{}.png", variant.name));
    let report = develop_probe::run(&masked_probe_request(
        &sample_file,
        &ours_path,
        &variant.spec,
    ))
    .expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{}: product {id} rendered with notices: {notices:?}",
            variant.name
        );
    }
    let unit = ExposureParams::manual_plus_1ev();
    let doc = xmp::emit_xmp_with_masks(
        sample.file,
        &[BlendEntry {
            encoder: &unit,
            blend: Some(BlendParams::shaped(
                BlendColorspace::RgbDisplay,
                100.0,
                variant.group.formid,
            )),
        }],
        &variant.group,
    );
    let xmp_path = work.join(format!("{}-{}.xmp", sample.file, variant.name));
    std::fs::write(&xmp_path, &doc).expect("write masked xmp");
    let stdout = run_baseline(
        binary,
        &sample_file,
        Some(&xmp_path),
        &theirs_path,
        work,
        true,
    );
    let line = blend_line(&stdout)
        .unwrap_or_else(|| panic!("{}: baseline logged no blend line", variant.name));
    assert!(
        line.contains("blend with form"),
        "{}: baseline blended without the drawn form ({line})",
        variant.name
    );
    assert!(
        line.contains("IOP_CS_RGB, BLEND_CS_RGB_DISPLAY"),
        "{}: blend ran outside display RGB ({line})",
        variant.name
    );
    let ours = cmp::read_png(&ours_path).expect("read ours");
    let theirs = cmp::read_png(&theirs_path).expect("read theirs");
    assert_eq!(
        (ours.width, ours.height),
        (report.width, report.height),
        "{}: probe size matches its PNG",
        variant.name
    );
    let best = best_alignment(&ours, &theirs);
    eprintln!(
        "mask-gate: {} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} ch_delta=[{:.3e},{:.3e},{:.3e}]",
        variant.name,
        best.dx,
        best.dy,
        best.mean_lsb,
        best.max_lsb,
        best.p99,
        best.p95,
        best.p50,
        best.in_tol_frac,
        (best.mean_ch_a[0] - best.mean_ch_b[0]).abs(),
        (best.mean_ch_a[1] - best.mean_ch_b[1]).abs(),
        (best.mean_ch_a[2] - best.mean_ch_b[2]).abs()
    );
    assert_four_gates(&ours, &theirs, &best, variant.name);
    best
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two baseline + two probe renders)"]
fn mask_shapes_match_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let work = temp_dir("shapes");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    run_masked_variant(&binary, &DNG22, &circle_variant(), &work);
    run_masked_variant(&binary, &DNG22, &gradient_variant(), &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// `develop.set` with a drawn mask through the engine, byte-identical to the
/// probe PNG (22 MP, circle).
#[test]
#[ignore = "needs the baseline binary, the CC0 22 MP DNG and four renders (baseline + two probes + engine)"]
fn mask_engine_export_matches_probe() {
    use lightamer_cli::raw_input::RawFileSource;
    use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("engine");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let ours = work.join("ours-engine.png");
    let probed = work.join("probe-engine.png");
    let variant = circle_variant();
    let _ = run_masked_variant(
        &baseline_binary().expect("baseline"),
        &DNG22,
        &variant,
        &work,
    );

    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    let source: SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    engine
        .execute(
            "develop.set",
            &json!({
                "ids": [photo.clone()],
                "module": "exposure",
                "multi": 0,
                "patch": develop_probe::exposure_params(1.0),
                "blend": {"opacity": 100.0},
                "mask": {
                    "shapes": [{
                        "kind": "circle",
                        "center": [0.5, 0.5],
                        "radius": 0.25,
                        "border": 0.05
                    }]
                }
            }),
        )
        .expect("set exposure with a drawn mask");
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
    develop_probe::write_rgb16_png(&ours, &frame).expect("write png");

    let report =
        develop_probe::run(&masked_probe_request(&sample, &probed, &variant.spec)).expect("probe");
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
    eprintln!("mask-gate: engine == probe at {width}x{height}");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// One ellipse variant: the spec our rasterizer consumes and the XMP form
/// row the baseline reads, built from the same numbers.
fn ellipse_variant(
    name: &'static str,
    radius: [f32; 2],
    rotation: f32,
    border: f32,
    proportional: bool,
) -> MaskVariant {
    let ellipse = EllipseMask {
        center: [0.5, 0.5],
        radius,
        rotation,
        border,
        proportional,
    };
    let spec = lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Ellipse(lightamer_blend::mask::EllipseShape {
            center: ellipse.center,
            radius: ellipse.radius,
            rotation: ellipse.rotation,
            border: ellipse.border,
            proportional: ellipse.proportional,
        }),
        opacity: 1.0,
        invert: false,
    }]);
    let group = MaskGroup {
        formid: 1,
        members: vec![MaskMember {
            formid: 2,
            name: "ellipse",
            shape: MaskShape::Ellipse(ellipse),
            opacity: 1.0,
            invert: false,
        }],
        ..MaskGroup::default()
    };
    MaskVariant { name, spec, group }
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two reference + four masked renders)"]
fn ellipse_matches_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("ellipse");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // The two references: no module at all, and exposure +1 without blending.
    let empty = work.join("empty.png");
    run_baseline(&binary, &sample, None, &empty, &work, false);
    let encoder = exposure_entry();
    let noblend_xmp = work.join("noblend.xmp");
    std::fs::write(&noblend_xmp, xmp::emit_xmp(DNG22.file, &[&encoder])).expect("write noblend");
    let noblend = work.join("noblend.png");
    run_baseline(&binary, &sample, Some(&noblend_xmp), &noblend, &work, false);
    let empty_img = cmp::read_png(&empty).expect("empty png");
    let noblend_img = cmp::read_png(&noblend).expect("noblend png");

    // The ellipse normalizes against the uncropped 5920x3950 frame and the
    // loader crop (140, 96) shifts it into the 5760x3840 output: the center
    // lands at (2820, 1879), not at the active-area center.
    let center = (2820u32, 1879u32);
    // Far outside both ellipses' outer edges (max 1382.5 px from the center).
    let blank = (100u32, 100u32);
    for variant in [
        ellipse_variant("ellipse-equidistant", [0.30, 0.18], 30.0, 0.05, false),
        ellipse_variant("ellipse-proportional", [0.18, 0.30], -20.0, 0.05, true),
    ] {
        run_masked_variant(&binary, &DNG22, &variant, &work);
        // Region controls read the baseline's masked plane, not our probe:
        // a cross-implementation 2 LSB residual would make >100 a false pass.
        let masked =
            cmp::read_png(&work.join(format!("dt-{}.png", variant.name))).expect("masked png");
        let inside = pixel_diff(&masked, &noblend_img, center.0, center.1);
        let outside = pixel_diff(&masked, &empty_img, blank.0, blank.1);
        let inside_off = pixel_diff(&masked, &empty_img, center.0, center.1);
        let outside_on = pixel_diff(&masked, &noblend_img, blank.0, blank.1);
        let vs_noblend = mean_abs_diff(&masked, &noblend_img);
        let vs_empty = mean_abs_diff(&masked, &empty_img);
        eprintln!(
            "mask-gate: {} opaque {inside}/{inside_off} blank {outside}/{outside_on} mean {vs_noblend:.3}/{vs_empty:.3}",
            variant.name
        );
        assert!(
            inside <= 2 && outside <= 2,
            "{}: region control failed (opaque {inside}, blank {outside})",
            variant.name
        );
        assert!(
            inside_off > 100 && outside_on > 100,
            "{}: the ellipse is not where the blend is (center {inside_off}, blank {outside_on})",
            variant.name
        );
        assert!(
            vs_noblend > 100.0 && vs_empty > 100.0,
            "{}: the masked render equals a reference (blend off or module off)",
            variant.name
        );
    }

    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// `develop.set` with an ellipse mask through the engine, byte-identical to
/// the probe PNG (22 MP, (E1)).
#[test]
#[ignore = "22 MP engine + probe renders (memory line; no baseline binary)"]
fn mask_engine_ellipse_export_matches_probe() {
    use lightamer_cli::raw_input::RawFileSource;
    use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("engine-ellipse");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variant = ellipse_variant("ellipse-equidistant", [0.30, 0.18], 30.0, 0.05, false);
    let ours = work.join("ours-engine-ellipse.png");
    let probed = work.join("probe-engine-ellipse.png");

    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    let source: SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    engine
        .execute(
            "develop.set",
            &json!({
                "ids": [photo.clone()],
                "module": "exposure",
                "multi": 0,
                "patch": develop_probe::exposure_params(1.0),
                "blend": {"opacity": 100.0},
                "mask": {
                    "shapes": [{
                        "kind": "ellipse",
                        "center": [0.5, 0.5],
                        "radius": [0.30, 0.18],
                        "rotation": 30.0,
                        "border": 0.05,
                        "proportional": false
                    }]
                }
            }),
        )
        .expect("set exposure with an ellipse mask");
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
    develop_probe::write_rgb16_png(&ours, &frame).expect("write png");

    let report =
        develop_probe::run(&masked_probe_request(&sample, &probed, &variant.spec)).expect("probe");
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
    eprintln!("mask-gate: engine == probe at {width}x{height} (ellipse)");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// Zero-crop regression: the same two shapes on a sample whose uncropped size
/// equals its active area (identity space, unchanged readings).
#[test]
#[ignore = "needs the baseline binary and the CC0 RW2 sample (two baseline + two probe renders)"]
fn mask_zero_crop_sample_matches_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let work = temp_dir("zero-crop");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    run_masked_variant(&binary, &RW2, &circle_variant(), &work);
    run_masked_variant(&binary, &RW2, &gradient_variant(), &work);
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}
// ---------------------------------------------------------------------------
// Path gates: the same nodes feed our rasterizer and the XMP form rows.
// The small builders below mirror the pipeline oracle's fixtures
// (`crates/lightamer-pipeline/tests/path_oracle.rs`).
// ---------------------------------------------------------------------------

/// One sharp node: controls on the corner, no feather, NORMAL state.
fn path_sharp(corner: [f32; 2]) -> lightamer_blend::path::PathNode {
    lightamer_blend::path::PathNode {
        corner,
        ctrl1: corner,
        ctrl2: corner,
        border: [0.0, 0.0],
        state: 1,
    }
}

/// Control points from `_path_catmull_to_bezier`, the same f32 expression order.
fn path_catmull_to_bezier(
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    p4: [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let b1 = [
        (-p1[0] + 6.0 * p2[0] + p3[0]) / 6.0,
        (-p1[1] + 6.0 * p2[1] + p3[1]) / 6.0,
    ];
    let b2 = [
        (p2[0] + 6.0 * p3[0] - p4[0]) / 6.0,
        (p2[1] + 6.0 * p3[1] - p4[1]) / 6.0,
    ];
    (b1, b2)
}

/// A corner loop smoothed the way `_path_init_ctrl_points` does.
fn path_smooth_loop(corners: &[[f32; 2]]) -> Vec<lightamer_blend::path::PathNode> {
    let n = corners.len();
    let mut nodes: Vec<lightamer_blend::path::PathNode> = corners
        .iter()
        .map(|&corner| lightamer_blend::path::PathNode {
            corner,
            ctrl1: corner,
            ctrl2: corner,
            border: [0.0, 0.0],
            state: 1,
        })
        .collect();
    for i in 0..n {
        let p1 = corners[(i + n - 1) % n];
        let p2 = corners[i];
        let p3 = corners[(i + 1) % n];
        let p4 = corners[(i + 2) % n];
        let (b1, b2) = path_catmull_to_bezier(p1, p2, p3, p4);
        nodes[i].ctrl2 = b1;
        nodes[(i + 1) % n].ctrl1 = b2;
    }
    nodes
}

/// Sharp corners in order, no feather.
fn path_square(corners: &[[f32; 2]]) -> Vec<lightamer_blend::path::PathNode> {
    corners.iter().map(|&corner| path_sharp(corner)).collect()
}

/// A ring of corners around the frame center.
fn path_loop_corners(count: usize, radius: f32) -> Vec<[f32; 2]> {
    (0..count)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / count as f32;
            [0.5 + radius * angle.cos(), 0.5 + radius * angle.sin()]
        })
        .collect()
}

/// One feather radius per node, incoming and outgoing alike.
fn path_with_border(
    mut nodes: Vec<lightamer_blend::path::PathNode>,
    border: f32,
) -> Vec<lightamer_blend::path::PathNode> {
    for node in &mut nodes {
        node.border = [border, border];
    }
    nodes
}

/// One path variant: the same nodes feed our rasterizer and the XMP form.
fn path_variant(name: &'static str, nodes: &[lightamer_blend::path::PathNode]) -> MaskVariant {
    let spec = lightamer_blend::MaskSpec::new(vec![lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Path(lightamer_blend::mask::PathShape {
            nodes: nodes.to_vec(),
        }),
        opacity: 1.0,
        invert: false,
    }]);
    let group = xmp::MaskGroup {
        formid: 1,
        members: vec![xmp::MaskMember {
            formid: 2,
            name: "path",
            shape: xmp::MaskShape::Path(xmp::PathMask {
                points: nodes
                    .iter()
                    .map(|node| xmp::PathPoint {
                        corner: node.corner,
                        ctrl1: node.ctrl1,
                        ctrl2: node.ctrl2,
                        border: node.border,
                        state: node.state,
                    })
                    .collect(),
            }),
            opacity: 1.0,
            invert: false,
        }],
        ..xmp::MaskGroup::default()
    };
    MaskVariant { name, spec, group }
}

/// A smooth closed blob inside the frame: eight Catmull nodes around the
/// center, feathered 0.02. Covers the ordinary interior branch.
fn path_blob_nodes() -> Vec<lightamer_blend::path::PathNode> {
    path_with_border(path_smooth_loop(&path_loop_corners(8, 0.15)), 0.02)
}

/// A quad over the right ~40% of the frame, past the right/top/bottom
/// edges, sharp nodes, feathered 0.02. Covers the clip-to-ROI branch.
fn path_beyond_nodes() -> Vec<lightamer_blend::path::PathNode> {
    path_with_border(
        path_square(&[[0.6, -0.2], [1.2, -0.2], [1.2, 1.2], [0.6, 1.2]]),
        0.02,
    )
}

/// A quad around the whole frame, every node outside, no feather. The ROI
/// sits fully inside the path, so the mask reads 1 everywhere.
fn path_encloses_nodes() -> Vec<lightamer_blend::path::PathNode> {
    path_square(&[[-0.5, -0.5], [1.5, -0.5], [1.5, 1.5], [-0.5, 1.5]])
}

/// Region controls for a two-sided fixture, read off the baseline render:
/// `inside` must match the unblended render, `outside` the empty one, and
/// the crossed reads plus both whole-frame means must stay far away.
fn path_two_sided_controls(
    variant: &str,
    masked: &cmp::Image,
    noblend: &cmp::Image,
    empty: &cmp::Image,
    inside: (u32, u32),
    outside: (u32, u32),
) {
    let hit = pixel_diff(masked, noblend, inside.0, inside.1);
    let miss = pixel_diff(masked, empty, outside.0, outside.1);
    let hit_off = pixel_diff(masked, empty, inside.0, inside.1);
    let miss_on = pixel_diff(masked, noblend, outside.0, outside.1);
    let vs_noblend = mean_abs_diff(masked, noblend);
    let vs_empty = mean_abs_diff(masked, empty);
    eprintln!(
        "mask-gate: {variant} opaque {hit}/{miss} crossed {hit_off}/{miss_on} mean {vs_noblend:.3}/{vs_empty:.3}"
    );
    assert!(
        hit <= 2 && miss <= 2,
        "{variant}: region control failed (opaque {hit}, blank {miss})"
    );
    assert!(
        hit_off > 100 && miss_on > 100,
        "{variant}: the path is not where the blend is (center {hit_off}, blank {miss_on})"
    );
    assert!(
        vs_noblend > 100.0 && vs_empty > 100.0,
        "{variant}: the masked render equals a reference (blend off or module off)"
    );
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two reference + six masked renders)"]
fn path_matches_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("path");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // The two references: no module at all, and exposure +1 without blending.
    let empty = work.join("empty.png");
    run_baseline(&binary, &sample, None, &empty, &work, false);
    let encoder = exposure_entry();
    let noblend_xmp = work.join("noblend.xmp");
    std::fs::write(&noblend_xmp, xmp::emit_xmp(DNG22.file, &[&encoder])).expect("write noblend");
    let noblend = work.join("noblend.png");
    run_baseline(&binary, &sample, Some(&noblend_xmp), &noblend, &work, false);
    let empty_img = cmp::read_png(&empty).expect("empty png");
    let noblend_img = cmp::read_png(&noblend).expect("noblend png");

    // The blob centers on (0.5, 0.5) of the untrimmed 5920x3950 frame and the
    // loader shift (140, 96) moves it to (2820, 1879) in the output; the
    // feather (0.02 of the short side) never reaches (100, 100).
    let blob = path_variant("path-blob", &path_blob_nodes());
    run_masked_variant(&binary, &DNG22, &blob, &work);
    let masked = cmp::read_png(&work.join("dt-path-blob.png")).expect("masked png");
    path_two_sided_controls(
        blob.name,
        &masked,
        &noblend_img,
        &empty_img,
        (2820, 1879),
        (100, 100),
    );

    // The quad spans untrimmed x 0.6..1.2: x 0.8 lands at output
    // (4596, 1879), deep inside past the feather, while x 0.19 lands at
    // (1000, 1879), clear of the left edge at 0.6.
    let beyond = path_variant("path-beyond", &path_beyond_nodes());
    run_masked_variant(&binary, &DNG22, &beyond, &work);
    let masked = cmp::read_png(&work.join("dt-path-beyond.png")).expect("masked png");
    path_two_sided_controls(
        beyond.name,
        &masked,
        &noblend_img,
        &empty_img,
        (4596, 1879),
        (1000, 1879),
    );

    // The frame sits fully inside the path at zero feather, so the mask is 1
    // everywhere: the masked render must match the unblended one and sit far
    // from the empty one.
    let enclosed = path_variant("path-encloses", &path_encloses_nodes());
    run_masked_variant(&binary, &DNG22, &enclosed, &work);
    let masked = cmp::read_png(&work.join("dt-path-encloses.png")).expect("masked png");
    let vs_noblend = mean_abs_diff(&masked, &noblend_img);
    let vs_empty = mean_abs_diff(&masked, &empty_img);
    eprintln!("mask-gate: path-encloses mean {vs_noblend:.3}/{vs_empty:.3}");
    assert!(
        vs_noblend < 2.0,
        "path-encloses: full-frame mask drifts from the unblended render ({vs_noblend})"
    );
    assert!(
        vs_empty > 100.0,
        "path-encloses: the masked render equals the empty one"
    );

    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// `develop.set` with a path mask through the engine, byte-identical to the
/// probe PNG (22 MP, path-blob).
#[test]
#[ignore = "22 MP engine + probe renders (memory line; no baseline binary)"]
fn mask_engine_path_export_matches_probe() {
    use lightamer_cli::raw_input::RawFileSource;
    use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("engine-path");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variant = path_variant("path-blob", &path_blob_nodes());
    let ours = work.join("ours-engine-path.png");
    let probed = work.join("probe-engine-path.png");

    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    let source: SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    let nodes = match &variant.spec.shapes[0].shape {
        lightamer_blend::mask::Shape::Path(shape) => {
            serde_json::to_value(&shape.nodes).expect("nodes serialize")
        }
        _ => panic!("path variant carries a path"),
    };
    engine
        .execute(
            "develop.set",
            &json!({
                "ids": [photo.clone()],
                "module": "exposure",
                "multi": 0,
                "patch": develop_probe::exposure_params(1.0),
                "blend": {"opacity": 100.0},
                "mask": {"shapes": [{"kind": "path", "nodes": nodes}]}
            }),
        )
        .expect("set exposure with a path mask");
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
    develop_probe::write_rgb16_png(&ours, &frame).expect("write png");

    let report =
        develop_probe::run(&masked_probe_request(&sample, &probed, &variant.spec)).expect("probe");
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
    eprintln!("mask-gate: engine == probe at {width}x{height} (path-blob)");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// Operator gates: two partially overlapping feathered shapes folded with each
// flexi operator. Maximum, minimum, product and difference fold through the
// baseline's extent path (`_fold_extent`, `group.c:818-888`), which only
// touches the drawn rectangle; screen, sum and exclusion take the full-buffer
// combine. Both must agree with our whole-plane fold bit for bit, and the
// baseline's masked plane must land in the region each operator predicts.
// ---------------------------------------------------------------------------

/// One group's fold settings, mirrored into the XMP marker and the spec.
#[derive(Clone, Copy)]
struct GroupSettings {
    operator: lightamer_blend::mask::MaskOperator,
    invert_output: bool,
    group_opacity: f32,
}

/// The fixture's circle: center (0.44, 0.5), hard radius 0.12 of the shorter
/// input side (474 px of 3950), feathered 0.04 (158 px).
fn operator_circle() -> CircleMask {
    CircleMask {
        center: [0.44, 0.5],
        radius: 0.12,
        border: 0.04,
    }
}

/// The fixture's ellipse: center (0.56, 0.5), axes 0.12 x 0.08 of the shorter
/// side (474 x 316 px), rotated 20 degrees, feathered 0.04 in both axes
/// (equidistant, not proportional). Neither centre lies inside the other
/// shape: the centres are 0.12 of the width (710 px) apart, past the circle's
/// feathered edge (632 px), and the circle's centre is far outside the
/// ellipse. The two still intersect: at the fixture row the circle's hard
/// right edge is at x 3078.8 and the ellipse's at 2872.5, a 206 px band.
fn operator_ellipse() -> EllipseMask {
    EllipseMask {
        center: [0.56, 0.5],
        radius: [0.12, 0.08],
        rotation: 20.0,
        border: 0.04,
        proportional: false,
    }
}

/// One operator variant: the same two shapes feed our spec and the XMP rows,
/// and the group settings ride both models.
fn operator_variant(name: &'static str, settings: GroupSettings) -> MaskVariant {
    let circle = operator_circle();
    let ellipse = operator_ellipse();
    let mut spec = lightamer_blend::MaskSpec::new(vec![
        lightamer_blend::MaskShapeSettings {
            shape: lightamer_blend::mask::Shape::Circle(lightamer_blend::mask::CircleShape {
                center: circle.center,
                radius: circle.radius,
                border: circle.border,
            }),
            opacity: 1.0,
            invert: false,
        },
        lightamer_blend::MaskShapeSettings {
            shape: lightamer_blend::mask::Shape::Ellipse(lightamer_blend::mask::EllipseShape {
                center: ellipse.center,
                radius: ellipse.radius,
                rotation: ellipse.rotation,
                border: ellipse.border,
                proportional: ellipse.proportional,
            }),
            opacity: 1.0,
            invert: false,
        },
    ]);
    spec.operator = settings.operator;
    spec.invert_output = settings.invert_output;
    spec.group_opacity = settings.group_opacity;
    let group = MaskGroup {
        formid: 1,
        members: vec![
            MaskMember {
                formid: 2,
                name: "circle",
                shape: MaskShape::Circle(circle),
                opacity: 1.0,
                invert: false,
            },
            MaskMember {
                formid: 3,
                name: "ellipse",
                shape: MaskShape::Ellipse(ellipse),
                opacity: 1.0,
                invert: false,
            },
        ],
        operator: settings.operator,
        invert_output: settings.invert_output,
        group_opacity: settings.group_opacity,
    };
    MaskVariant { name, spec, group }
}

/// What the baseline's masked plane must show at one interior point.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Region {
    /// Matches the unblended render, not the module-less one.
    Mixed,
    /// Matches the module-less render, not the unblended one.
    Clear,
    /// A partial mask: strictly between the two references, at gain 0.6.
    Between,
}

/// The three interior points, output pixels. The circle covers (2265, 1879)
/// and not (288, 192); both shapes overlap at (2820, 1879). Each site keeps
/// at least 87 px clear of the nearest hard edge (circle hard radius 474 px,
/// rotated ellipse hard axes 474 x 316, feather 158 px), and the feather lies
/// outside the hard radius, so the mask is exactly 1 or 0 there even though
/// the overlap point is under one feather width from either edge. Both
/// references also differ by more than 100 LSB at every site (the
/// circle/gradient probe gate pinned (288, 192) as a cleared point of the
/// same sample).
const OPERATOR_POINTS: [(u32, u32); 3] = [(2265, 1879), (2820, 1879), (288, 192)];
const OPERATOR_POINT_NAMES: [&str; 3] = ["only A", "A+B", "outside"];

/// One region control on the baseline's masked plane:
/// `Mixed` = the full mask, `Clear` = none, `Between` = a partial mask at
/// the group's 0.6 gain. The references are the empty and unblended renders;
/// a `Between` check first proves the two differ enough to judge.
fn assert_region(
    label: &str,
    site: &str,
    region: Region,
    masked: &cmp::Image,
    noblend: &cmp::Image,
    empty: &cmp::Image,
    point: (u32, u32),
) {
    let (px, py) = point;
    let at = (py as usize * masked.width as usize + px as usize) * 3;
    let d_mixed = pixel_diff(masked, noblend, px, py);
    let d_clear = pixel_diff(masked, empty, px, py);
    match region {
        Region::Mixed => {
            eprintln!(
                "mask-gate: {label} at {site}: mixed (vs unblended {d_mixed}, vs empty {d_clear})"
            );
            assert!(
                d_mixed <= 2,
                "{label} at {site}: expected the full mask, differs from the unblended render by {d_mixed}"
            );
            assert!(
                d_clear > 100,
                "{label} at {site}: the blend does not reach this point (vs empty {d_clear})"
            );
        }
        Region::Clear => {
            eprintln!(
                "mask-gate: {label} at {site}: clear (vs empty {d_clear}, vs unblended {d_mixed})"
            );
            assert!(
                d_clear <= 2,
                "{label} at {site}: expected no mask, differs from the module-less render by {d_clear}"
            );
            assert!(
                d_mixed > 100,
                "{label} at {site}: the blend reaches this point (vs unblended {d_mixed})"
            );
        }
        Region::Between => {
            // Judge on the channel where the references differ most: the
            // other channels can be nearly flat and would only add jitter.
            let mut widest = 0usize;
            let mut spread = 0u32;
            for channel in 0..3 {
                let diff =
                    u32::from(noblend.samples[at + channel].abs_diff(empty.samples[at + channel]));
                if diff > spread {
                    spread = diff;
                    widest = channel;
                }
            }
            let full = f64::from(noblend.samples[at + widest]);
            let bare = f64::from(empty.samples[at + widest]);
            let partial = f64::from(masked.samples[at + widest]);
            eprintln!(
                "mask-gate: {label} at {site}: between (empty {bare}, masked {partial}, unblended {full}, spread {spread})"
            );
            // Self-calibrating gate: the pair must be far enough apart for a
            // partial mask to be distinguishable at all.
            assert!(
                spread > 40,
                "{label} at {site}: the references differ by only {spread} LSB, too little to judge a partial mask"
            );
            assert!(
                (partial - bare).abs() > 2.0 && (partial - full).abs() > 2.0,
                "{label} at {site}: the masked value equals a reference (empty {bare}, unblended {full}, masked {partial})"
            );
            assert!(
                partial > full.min(bare) && partial < full.max(bare),
                "{label} at {site}: the masked value is not between the references (empty {bare}, unblended {full}, masked {partial})"
            );
            let gain = (partial - bare) / (full - bare);
            assert!(
                (0.5..=0.7).contains(&gain),
                "{label} at {site}: the mask gain is {gain:.3}, not the group's 0.6"
            );
            // The channels outside the widest one must not leave the pair
            // either (no inversion, no clamp beyond the references).
            for channel in 0..3 {
                let full = f64::from(noblend.samples[at + channel]);
                let bare = f64::from(empty.samples[at + channel]);
                let partial = f64::from(masked.samples[at + channel]);
                assert!(
                    partial >= full.min(bare) - 2.0 && partial <= full.max(bare) + 2.0,
                    "{label} at {site}: channel {channel} leaves the reference pair (empty {bare}, unblended {full}, masked {partial})"
                );
            }
        }
    }
}

/// The eight variants and the region each operator predicts at the three
/// interior points, derived from the folds in `group.c:1001-1199`: fold the
/// members' values (A, B) in list order, then the marker's invert and opacity
/// steps. Membership cases only: maximum = max(A, B), screen = A + B - AB and
/// sum = min(1, A + B) are 1 wherever any member is; minimum = min(A, B) and
/// product = A * B need both, so only A+B is mixed; difference = A without B
/// and exclusion cancel the overlap; the output invert turns the union's
/// outside into the mixed region; the 0.6 group opacity turns the covered
/// region into a partial mask.
fn operator_cases() -> [(&'static str, GroupSettings, [Region; 3]); 8] {
    use lightamer_blend::mask::MaskOperator as Op;
    let plain = |operator| GroupSettings {
        operator,
        invert_output: false,
        group_opacity: 1.0,
    };
    [
        (
            "op-minimum",
            plain(Op::Minimum),
            [Region::Clear, Region::Mixed, Region::Clear],
        ),
        (
            "op-screen",
            plain(Op::Screen),
            [Region::Mixed, Region::Mixed, Region::Clear],
        ),
        (
            "op-product",
            plain(Op::Product),
            [Region::Clear, Region::Mixed, Region::Clear],
        ),
        (
            "op-sum",
            plain(Op::Sum),
            [Region::Mixed, Region::Mixed, Region::Clear],
        ),
        (
            "op-difference",
            plain(Op::Difference),
            [Region::Mixed, Region::Clear, Region::Clear],
        ),
        (
            "op-exclusion",
            plain(Op::Exclusion),
            [Region::Mixed, Region::Clear, Region::Clear],
        ),
        (
            "group-invert",
            GroupSettings {
                operator: Op::Maximum,
                invert_output: true,
                group_opacity: 1.0,
            },
            [Region::Clear, Region::Clear, Region::Mixed],
        ),
        (
            "group-opacity",
            GroupSettings {
                operator: Op::Maximum,
                invert_output: false,
                group_opacity: 0.6,
            },
            [Region::Between, Region::Between, Region::Clear],
        ),
    ]
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two reference + sixteen masked renders)"]
fn operators_match_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("operators");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // The two references: no module at all, and exposure +1 without blending.
    let empty = work.join("empty.png");
    run_baseline(&binary, &sample, None, &empty, &work, false);
    let encoder = exposure_entry();
    let noblend_xmp = work.join("noblend.xmp");
    std::fs::write(&noblend_xmp, xmp::emit_xmp(DNG22.file, &[&encoder])).expect("write noblend");
    let noblend = work.join("noblend.png");
    run_baseline(&binary, &sample, Some(&noblend_xmp), &noblend, &work, false);
    let empty_img = cmp::read_png(&empty).expect("empty png");
    let noblend_img = cmp::read_png(&noblend).expect("noblend png");

    // Iteration aid: LIGHTAMER_MASK_OP_ONLY=op-sum narrows the run to one
    // variant while a failure is being located. Unset (the recorded run)
    // covers all eight. A misspelt name must fail loudly: silently running no
    // variant would make this gate pass with zero renders.
    let only = std::env::var("LIGHTAMER_MASK_OP_ONLY").ok();
    if let Some(only) = &only {
        assert!(
            operator_cases().iter().any(|(name, _, _)| name == only),
            "LIGHTAMER_MASK_OP_ONLY={only} names no operator case"
        );
    }
    let mut ran = 0usize;
    for (name, settings, regions) in operator_cases() {
        if only.as_deref().is_some_and(|only| only != name) {
            eprintln!("mask-gate: {name} skipped (LIGHTAMER_MASK_OP_ONLY)");
            continue;
        }
        ran += 1;
        let variant = operator_variant(name, settings);
        run_masked_variant(&binary, &DNG22, &variant, &work);
        // Region controls read the baseline's masked plane, not our probe: a
        // cross-implementation 2 LSB residual would make >100 a false pass.
        let masked = cmp::read_png(&work.join(format!("dt-{name}.png"))).expect("masked png");
        for ((region, point), site) in regions
            .iter()
            .zip(OPERATOR_POINTS)
            .zip(OPERATOR_POINT_NAMES)
        {
            assert_region(
                name,
                site,
                *region,
                &masked,
                &noblend_img,
                &empty_img,
                point,
            );
        }
        let vs_noblend = mean_abs_diff(&masked, &noblend_img);
        let vs_empty = mean_abs_diff(&masked, &empty_img);
        eprintln!("mask-gate: {name} mean {vs_noblend:.3}/{vs_empty:.3}");
    }

    assert!(ran > 0, "the operator gate ran no variant");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// One operator variant's engine export, byte-compared with its probe. Two
/// 22 MP renders stay in one process, so each engine gate covers one variant
/// (the existing engine gates' memory line).
fn engine_operator_matches_probe(name: &'static str, settings: GroupSettings) {
    use lightamer_cli::raw_input::RawFileSource;
    use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir(&format!("engine-{name}"));
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variant = operator_variant(name, settings);
    let ours = work.join("ours-engine.png");
    let probed = work.join("probe-engine.png");

    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    let source: SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    // The spec's own JSON: `develop.set` reads a `MaskSpec` verbatim, so the
    // gate cannot drift from the probe's numbers.
    let mask = serde_json::to_value(&variant.spec).expect("mask spec serializes");
    engine
        .execute(
            "develop.set",
            &json!({
                "ids": [photo.clone()],
                "module": "exposure",
                "multi": 0,
                "patch": develop_probe::exposure_params(1.0),
                "blend": {"opacity": 100.0},
                "mask": mask
            }),
        )
        .expect("set exposure with an operator mask");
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
    develop_probe::write_rgb16_png(&ours, &frame).expect("write png");

    let report =
        develop_probe::run(&masked_probe_request(&sample, &probed, &variant.spec)).expect("probe");
    assert_eq!(
        (width, height),
        (report.width, report.height),
        "engine and probe sizes"
    );
    assert_eq!(
        std::fs::read(&ours).expect("read engine png"),
        std::fs::read(&probed).expect("read probe png"),
        "engine export and probe are not byte-identical ({name})"
    );
    eprintln!("mask-gate: engine == probe at {width}x{height} ({name})");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

#[test]
#[ignore = "22 MP engine + probe renders (memory line; no baseline binary)"]
fn mask_engine_difference_export_matches_probe() {
    engine_operator_matches_probe(
        "op-difference",
        GroupSettings {
            operator: lightamer_blend::mask::MaskOperator::Difference,
            invert_output: false,
            group_opacity: 1.0,
        },
    );
}

#[test]
#[ignore = "22 MP engine + probe renders (memory line; no baseline binary)"]
fn mask_engine_group_invert_export_matches_probe() {
    engine_operator_matches_probe(
        "group-invert",
        GroupSettings {
            operator: lightamer_blend::mask::MaskOperator::Maximum,
            invert_output: true,
            group_opacity: 1.0,
        },
    );
}

// ---------------------------------------------------------------------------
// Parametric gates (B14-1c-c-2): a Lab L parametric member inside the
// tonecurve blend, against the baseline binary, plus the engine export.
// ---------------------------------------------------------------------------

/// The tonecurve every variant uses: the B11-3 "typical" curve (L
/// `(0,0) (0.35,0.28) (0.7,0.72) (1,1)`, a/b identity, monotone Hermite,
/// RGB-linked, unbound a/b, average preservation). The probe and the engine
/// share it, and `tonecurve_gate.rs` pinned the same values against the
/// baseline.
fn tonecurve_typical() -> ToneCurveParams {
    fn set_tone_nodes(params: &mut ToneCurveParams, channels: [&[(f32, f32)]; 3]) {
        for (ch, group) in channels.iter().enumerate() {
            for (k, &(x, y)) in group.iter().enumerate() {
                params.nodes[ch][k] = [x, y];
            }
            params.num[ch] = group.len() as i32;
        }
    }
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

/// The 64 range floats: every channel at the module default `{0, 0, 1, 1}`,
/// with the Lab L input / output pairs overwritten (slots 0 and 4).
fn parametric_parameters(input: [f32; 4], output: [f32; 4]) -> [f32; 64] {
    let mut parameters = [0.0f32; 64];
    for channel in parameters.as_chunks_mut::<4>().0 {
        *channel = [0.0, 0.0, 1.0, 1.0];
    }
    parameters[0..4].copy_from_slice(&input);
    parameters[16..20].copy_from_slice(&output);
    parameters
}

/// The XMP member row for a Lab L input range (bit 0): boost zero,
/// colorspace 2, channel 0. `in_out` stays 0 (GUI-only upstream).
fn parametric_row(input: [f32; 4]) -> ParametricMask {
    ParametricMask {
        blendif: 1,
        parameters: parametric_parameters(input, [0.0, 0.0, 1.0, 1.0]),
        boost: [0.0; 16],
        colorspace: 2,
        channel: 0,
        in_out: 0,
        disabled: 0,
    }
}

fn parametric_spec_member(input: [f32; 4]) -> lightamer_blend::MaskShapeSettings {
    lightamer_blend::MaskShapeSettings {
        shape: lightamer_blend::mask::Shape::Parametric(lightamer_blend::mask::ParametricShape {
            blendif: 1,
            parameters: parametric_parameters(input, [0.0, 0.0, 1.0, 1.0]),
            boost: [0.0; 16],
            colorspace: lightamer_blend::mask::ParametricColorspace::Lab,
            channel: 0,
            in_out: 0,
            disabled: 0,
        }),
        opacity: 1.0,
        invert: false,
    }
}

/// Which region control a variant asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ParametricCheck {
    /// Near-noblend pixels are the brighter class.
    Highlight,
    /// Near-noblend pixels are the darker class.
    Shadow,
    /// Circle ∩ highlight: inside the circle the parametric factor varies,
    /// outside the circle the mask is zero.
    CircleHighlight,
}

struct ParametricVariant {
    name: &'static str,
    tonecurve: ToneCurveParams,
    spec: lightamer_blend::MaskSpec,
    group: MaskGroup,
    check: ParametricCheck,
}

/// One parametric variant. The circle is the canonical `center_circle()`
/// shape: center (0.5, 0.5), hard radius 0.25 of the shorter side
/// (960 px of 3840), feather 0.05 (192 px). The DNG22 frame has no loader
/// crop, so the analytic circle sits at (2880, 1920) and the operator gate's
/// overlap point (2820, 1879) is inside it.
fn parametric_variant(
    name: &'static str,
    input_range: [f32; 4],
    with_circle: bool,
    check: ParametricCheck,
) -> ParametricVariant {
    use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
    let circle = CircleMask {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
    };
    let mut shapes = Vec::new();
    let mut members = Vec::new();
    if with_circle {
        shapes.push(MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: circle.center,
                radius: circle.radius,
                border: circle.border,
            }),
            opacity: 1.0,
            invert: false,
        });
        members.push(MaskMember {
            formid: 2,
            name: "circle",
            shape: MaskShape::Circle(circle),
            opacity: 1.0,
            invert: false,
        });
    }
    shapes.push(parametric_spec_member(input_range));
    members.push(MaskMember {
        formid: if with_circle { 3 } else { 2 },
        name: "parametric",
        shape: MaskShape::Parametric(parametric_row(input_range)),
        opacity: 1.0,
        invert: false,
    });
    let mut spec = lightamer_blend::MaskSpec::new(shapes);
    if with_circle {
        spec.operator = lightamer_blend::mask::MaskOperator::Minimum;
    }
    let group = MaskGroup {
        formid: 1,
        members,
        operator: spec.operator,
        invert_output: false,
        group_opacity: 1.0,
    };
    ParametricVariant {
        name,
        tonecurve: tonecurve_typical(),
        spec,
        group,
        check,
    }
}

fn parametric_probe_request(
    sample: &Path,
    out: &Path,
    variant: &ParametricVariant,
) -> ProbeRequest {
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
        tonecurve: Some(variant.tonecurve),
        exposure: None,
        blends: vec![(
            "tonecurve".to_owned(),
            100.0,
            lightamer_blend::BlendMode::Normal2,
        )],
        mask: Some(variant.spec.clone()),
    }
}

/// How the baseline's masked frame splits against the two references.
///
/// The classes are mutually exclusive: a pixel whose tonecurve curve has
/// not moved it can sit within 2 LSB of both references, and counting it
/// on both sides would prove nothing. Luma runs 0..255.
struct ProximityClasses {
    near_noblend: f64,
    near_empty: f64,
    both: f64,
    neither: f64,
    luma_noblend: f64,
    luma_empty: f64,
}

fn luma_at(image: &cmp::Image, x: u32, y: u32) -> f64 {
    let at = (y as usize * image.width as usize + x as usize) * 3;
    let sum: u32 = image.samples[at..at + 3]
        .iter()
        .map(|value| u32::from(*value))
        .sum();
    f64::from(sum) / 3.0 / f64::from(u16::MAX) * 255.0
}

fn proximity_classes(
    masked: &cmp::Image,
    noblend: &cmp::Image,
    empty: &cmp::Image,
) -> ProximityClasses {
    assert_eq!((masked.width, masked.height), (empty.width, empty.height));
    let mut near_noblend = 0u64;
    let mut near_empty = 0u64;
    let mut both = 0u64;
    let mut neither = 0u64;
    let mut luma_n = 0.0f64;
    let mut luma_e = 0.0f64;
    for y in 0..masked.height {
        for x in 0..masked.width {
            let d_n = pixel_diff(masked, noblend, x, y);
            let d_e = pixel_diff(masked, empty, x, y);
            let luma = luma_at(masked, x, y);
            match (d_n <= 2, d_e <= 2) {
                (true, false) => {
                    near_noblend += 1;
                    luma_n += luma;
                }
                (false, true) => {
                    near_empty += 1;
                    luma_e += luma;
                }
                (true, true) => both += 1,
                (false, false) => neither += 1,
            }
        }
    }
    let total = f64::from(masked.width * masked.height);
    let mean = |sum: f64, count: u64| {
        if count == 0 {
            f64::NAN
        } else {
            sum / count as f64
        }
    };
    ProximityClasses {
        near_noblend: near_noblend as f64 / total,
        near_empty: near_empty as f64 / total,
        both: both as f64 / total,
        neither: neither as f64 / total,
        luma_noblend: mean(luma_n, near_noblend),
        luma_empty: mean(luma_e, near_empty),
    }
}

/// The circle's interior (hard radius) and exterior (past the feather),
/// as shares of the pixels in each band.
fn circle_classes(
    masked: &cmp::Image,
    noblend: &cmp::Image,
    empty: &cmp::Image,
) -> (f64, f64, f64, u64, u64) {
    let center = (
        f64::from(masked.width) * 0.5,
        f64::from(masked.height) * 0.5,
    );
    let hard = 0.25 * f64::from(masked.width.min(masked.height));
    let feather = hard + 0.05 * f64::from(masked.width.min(masked.height));
    let mut inside_total = 0u64;
    let mut inside_near_noblend = 0u64;
    let mut inside_near_empty = 0u64;
    let mut outside_total = 0u64;
    let mut outside_near_empty = 0u64;
    for y in 0..masked.height {
        for x in 0..masked.width {
            let dx = f64::from(x) - center.0;
            let dy = f64::from(y) - center.1;
            let distance = (dx * dx + dy * dy).sqrt();
            let d_n = pixel_diff(masked, noblend, x, y);
            let d_e = pixel_diff(masked, empty, x, y);
            if distance <= hard {
                inside_total += 1;
                if d_n <= 2 && d_e > 2 {
                    inside_near_noblend += 1;
                } else if d_e <= 2 && d_n > 2 {
                    inside_near_empty += 1;
                }
            } else if distance > feather {
                outside_total += 1;
                if d_e <= 2 {
                    outside_near_empty += 1;
                }
            }
        }
    }
    let share = |count: u64, total: u64| {
        if total == 0 {
            f64::NAN
        } else {
            count as f64 / total as f64
        }
    };
    (
        share(inside_near_noblend, inside_total),
        share(inside_near_empty, inside_total),
        share(outside_near_empty, outside_total),
        inside_total,
        outside_total,
    )
}

/// One parametric variant end to end: probe with the member, baseline with
/// the same group in `masks_history` and a Lab blend blob, the four hard
/// gates at the best offset, and the region proportions read off the
/// baseline's masked frame.
fn run_parametric_variant(
    binary: &Path,
    sample: &Sample,
    variant: &ParametricVariant,
    work: &Path,
    empty: &cmp::Image,
    noblend: &cmp::Image,
) -> Residual {
    let sample_file = sample_path(sample).expect("missing CC0 sample");
    let ours_path = work.join(format!("ours-{}.png", variant.name));
    let theirs_path = work.join(format!("dt-{}.png", variant.name));
    let report = develop_probe::run(&parametric_probe_request(&sample_file, &ours_path, variant))
        .expect("probe");
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "{}: product {id} rendered with notices: {notices:?}",
            variant.name
        );
    }
    let doc = xmp::emit_xmp_with_masks(
        sample.file,
        &[BlendEntry {
            encoder: &variant.tonecurve,
            blend: Some(BlendParams::shaped(
                BlendColorspace::Lab,
                100.0,
                variant.group.formid,
            )),
        }],
        &variant.group,
    );
    let xmp_path = work.join(format!("{}-{}.xmp", sample.file, variant.name));
    std::fs::write(&xmp_path, &doc).expect("write masked xmp");
    let stdout = run_baseline(
        binary,
        &sample_file,
        Some(&xmp_path),
        &theirs_path,
        work,
        true,
    );
    let line = blend_line(&stdout).unwrap_or_else(|| {
        panic!(
            "{}: baseline logged no blend line (the parametric form was not folded)",
            variant.name
        )
    });
    assert!(
        line.contains("blend with form"),
        "{}: baseline blended without the form ({line})",
        variant.name
    );
    assert!(
        line.contains("IOP_CS_LAB, BLEND_CS_LAB"),
        "{}: blend ran outside Lab ({line})",
        variant.name
    );
    let ours = cmp::read_png(&ours_path).expect("read ours");
    let theirs = cmp::read_png(&theirs_path).expect("read theirs");
    assert_eq!(
        (ours.width, ours.height),
        (report.width, report.height),
        "{}: probe size matches its PNG",
        variant.name
    );
    let best = best_alignment(&ours, &theirs);
    eprintln!(
        "mask-gate: {} best=({},{}) mean={:.6} max={} p99={} p95={} p50={} in_tol={:.9} ch_delta=[{:.3e},{:.3e},{:.3e}]",
        variant.name,
        best.dx,
        best.dy,
        best.mean_lsb,
        best.max_lsb,
        best.p99,
        best.p95,
        best.p50,
        best.in_tol_frac,
        (best.mean_ch_a[0] - best.mean_ch_b[0]).abs(),
        (best.mean_ch_a[1] - best.mean_ch_b[1]).abs(),
        (best.mean_ch_a[2] - best.mean_ch_b[2]).abs()
    );
    assert_four_gates(&ours, &theirs, &best, variant.name);

    let classes = proximity_classes(&theirs, noblend, empty);
    eprintln!(
        "mask-gate: {} near-noblend {:.4} luma {:.2} | near-empty {:.4} luma {:.2} | both {:.4} neither {:.4}",
        variant.name,
        classes.near_noblend,
        classes.luma_noblend,
        classes.near_empty,
        classes.luma_empty,
        classes.both,
        classes.neither
    );
    match variant.check {
        ParametricCheck::Highlight => {
            assert!(
                classes.near_noblend >= 0.05 && classes.near_empty >= 0.05,
                "{}: the mask must carve both classes (noblend {:.4}, empty {:.4})",
                variant.name,
                classes.near_noblend,
                classes.near_empty
            );
            assert!(
                classes.luma_noblend - classes.luma_empty >= 10.0,
                "{}: the selected band must be brighter by 10/255 (noblend {:.2}, empty {:.2})",
                variant.name,
                classes.luma_noblend,
                classes.luma_empty
            );
        }
        ParametricCheck::Shadow => {
            assert!(
                classes.near_noblend >= 0.05 && classes.near_empty >= 0.05,
                "{}: the mask must carve both classes (noblend {:.4}, empty {:.4})",
                variant.name,
                classes.near_noblend,
                classes.near_empty
            );
            assert!(
                classes.luma_empty - classes.luma_noblend >= 10.0,
                "{}: the selected band must be darker by 10/255 (noblend {:.2}, empty {:.2})",
                variant.name,
                classes.luma_noblend,
                classes.luma_empty
            );
        }
        ParametricCheck::CircleHighlight => {
            let (inside_n, inside_e, outside_e, inside_total, outside_total) =
                circle_classes(&theirs, noblend, empty);
            eprintln!(
                "mask-gate: {} circle inside {inside_total}px: near-noblend {inside_n:.4}, near-empty {inside_e:.4}; outside {outside_total}px: near-empty {outside_e:.4}",
                variant.name
            );
            assert!(
                inside_n >= 0.05 && inside_e >= 0.05,
                "{}: the parametric factor must vary inside the circle (noblend {inside_n:.4}, empty {inside_e:.4})",
                variant.name
            );
            assert!(
                outside_e >= 0.99,
                "{}: the circle must clear everything outside it (near-empty {outside_e:.4})",
                variant.name
            );
        }
    }
    best
}

/// Three parametric variants against the pinned baseline: highlight, shadow
/// (the open low end), and a circle ∩ highlight minimum fold.
///
/// Measured band on the CC0 DNG22 (2026-12-12): highlight near-noblend
/// 7.15% / near-empty 67.13%, shadow 67.14% / 7.15%, circle inside
/// 14.88% / 46.27% and outside 99.63%; the thresholds are 5% / 5% and
/// 99%, so a drifting sample or curve trips the gate rather than the mask.
#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary and the CC0 22 MP DNG (two reference + six masked renders)"]
fn parametric_matches_baseline() {
    let binary = baseline_binary().expect("Scripts/oracle-baseline.lock names a binary");
    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("parametric");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // The two references: no module at all, and the same tonecurve with no
    // blend at all.
    let empty = work.join("empty.png");
    run_baseline(&binary, &sample, None, &empty, &work, false);
    let tonecurve = tonecurve_typical();
    let noblend_xmp = work.join("noblend.xmp");
    std::fs::write(&noblend_xmp, xmp::emit_xmp(DNG22.file, &[&tonecurve])).expect("write noblend");
    let noblend = work.join("noblend.png");
    run_baseline(&binary, &sample, Some(&noblend_xmp), &noblend, &work, false);
    let empty_img = cmp::read_png(&empty).expect("empty png");
    let noblend_img = cmp::read_png(&noblend).expect("noblend png");

    for variant in [
        parametric_variant(
            "parametric-highlight",
            [0.4, 0.6, 1.0, 1.0],
            false,
            ParametricCheck::Highlight,
        ),
        parametric_variant(
            "parametric-shadow",
            [0.0, 0.0, 0.4, 0.6],
            false,
            ParametricCheck::Shadow,
        ),
        parametric_variant(
            "parametric-circle-highlight",
            [0.4, 0.6, 1.0, 1.0],
            true,
            ParametricCheck::CircleHighlight,
        ),
    ] {
        run_parametric_variant(&binary, &DNG22, &variant, &work, &empty_img, &noblend_img);
    }

    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

/// `develop.set` with the highlight parametric member through the engine,
/// byte-identical to the probe PNG (22 MP).
#[test]
#[ignore = "needs the CC0 22 MP DNG and two 22 MP renders (engine + probe)"]
fn mask_engine_parametric_export_matches_probe() {
    use lightamer_cli::raw_input::RawFileSource;
    use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    let sample = sample_path(&DNG22).expect("missing CC0 sample");
    let work = temp_dir("engine-parametric");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    let variant = parametric_variant(
        "parametric-highlight",
        [0.4, 0.6, 1.0, 1.0],
        false,
        ParametricCheck::Highlight,
    );
    let ours = work.join("ours-engine-parametric.png");
    let probed = work.join("probe-engine-parametric.png");

    let photo = sample.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    let source: SharedModuleSource =
        Arc::new(|id: &str| lightamer_registry::lookup_implemented(id));
    engine.set_module_source(source);
    let mask = serde_json::to_value(&variant.spec).expect("mask spec serializes");
    engine
        .execute(
            "develop.set",
            &json!({
                "ids": [photo.clone()],
                "module": "tonecurve",
                "multi": 0,
                "patch": develop_probe::tonecurve_params(&variant.tonecurve),
                "blend": {"opacity": 100.0},
                "mask": mask
            }),
        )
        .expect("set tonecurve with a parametric mask");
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
    develop_probe::write_rgb16_png(&ours, &frame).expect("write png");

    let report =
        develop_probe::run(&parametric_probe_request(&sample, &probed, &variant)).expect("probe");
    assert_eq!(
        (width, height),
        (report.width, report.height),
        "engine and probe sizes"
    );
    assert_eq!(
        std::fs::read(&ours).expect("read engine png"),
        std::fs::read(&probed).expect("read probe png"),
        "engine export and probe are not byte-identical (parametric)"
    );
    eprintln!("mask-gate: engine == probe at {width}x{height} (parametric)");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("prefs before"),
        std::fs::read(&prefs_after).expect("prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}
