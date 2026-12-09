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
    GradientMask, MaskGroup, MaskMember, MaskShape,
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
        blends: vec![("exposure".to_owned(), 100.0)],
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
#[ignore = "needs the baseline binary, the CC0 22 MP DNG and two renders (probe + engine)"]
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
