// SPDX-License-Identifier: GPL-3.0-or-later
//! The B8-4c oracle gate: `develop-probe --with-lens` against the self-built
//! `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin, with the `lens`
//! module on the history on both sides (unset leg: Lensfun auto-resolve).
//!
//! `#[ignore]` on purpose: the sample renders four full frames (ours +/-
//! lens, darktable +/- XMP) and takes minutes. Run it explicitly (prefer
//! `--release` and one thread — each render holds a full 100 MP frame):
//!
//! ```text
//! Scripts/machine-guard.sh
//! LIGHTAMER_LENSFUN_DB=$PWD/external/lensfun/data/db \
//!   cargo test --release -p lightamer-cli --test lens_gate \
//!     -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The test also sets `LIGHTAMER_LENSFUN_DB` itself (first line: this binary
//! is the only `lens` consumer in the process); the script-level export
//! above is belt and braces. It exports `org.darktable` preferences before
//! the first and after the last `darktable-cli` run and requires the pair
//! byte-identical (one pair covers both baseline runs; contamination is
//! monotonic, so an exact-restore blind spot is negligible); it never
//! writes the real preference domain. The baseline runs isolated
//! (`--configdir/--cachedir/--tmpdir` plus an empty `XDG_DATA_HOME`, so it
//! reads Homebrew's baked lensfun data, the same pin the product uses).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(unsafe_code)] // Single env pin below; see the SAFETY comment.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::xmp::{self, LensParams};

/// One gate sample: file name under the CC0 corpus plus its decoded size.
struct Sample {
    file: &'static str,
    width: u32,
    height: u32,
}

const GFX100S: Sample = Sample {
    file: "Fujifilm-GFX100S-14bits-uncompress-4_3.RAF",
    width: 11648,
    height: 8736,
};

// X-T5 (`DSCF0021.RAF`, 7728x5152) is not a gate sample: the product
// demosaic has no X-Trans arm, so the chain falls back to passthrough
// monochrome (with a notice) while the baseline renders Markesteijn color
// — a pre-existing transcribe gap, not a lens gap (B84c-REPORT §偏差).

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
        "lightamer-lens-gate-{tag}-{}-{nanos}",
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
    // A missing domain exports an empty plist; either way the before/after
    // comparison below is the gate.
    assert!(
        status.success(),
        "defaults export org.darktable failed ({status}); refusing to run darktable"
    );
}

/// Writes the one-entry `lens` XMP (unset leg) beside the work dir.
fn write_lens_xmp(sample: &Sample, work: &Path) -> PathBuf {
    let lens = LensParams::auto_lensfun();
    let doc = xmp::emit_xmp(sample.file, &[&lens]);
    let path = work.join(format!("{}.xmp", sample.file));
    std::fs::write(&path, &doc).expect("write lens xmp");
    path
}

/// Runs the baseline over `sample` (with or without the explicit XMP) into
/// `out`; returns stderr. Isolated dirs plus an empty `XDG_DATA_HOME`.
fn run_baseline(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
) -> String {
    let config = work.join(format!(
        "cfg-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let cache = work.join(format!(
        "cache-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let tmp = work.join(format!(
        "tmp-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
    let xdg = work.join(format!(
        "xdg-{}",
        out.file_stem().expect("stem").to_string_lossy()
    ));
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
    stderr
}

/// The four hard gates (the `develop_gate`口径) over one PNG pair.
#[allow(clippy::too_many_lines)]
fn assert_four_gates(ours: &Path, theirs: &Path, sample: &Sample, label: &str) {
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: Some(1.0),
        min_in_tol: Some(0.9999),
        mirror_x_b: false,
    };
    let comparison = cmp::compare(ours, theirs, &options).expect("compare pngs");
    eprintln!("{}", cmp::format_stats(&comparison, "ours", "dt"));
    assert_eq!(comparison.bit_depth, 16, "{label}: hard gate 1: bit depth");
    assert_eq!(
        (comparison.width, comparison.height),
        (sample.width, sample.height),
        "{label}: hard gate 1: size"
    );
    assert_eq!(comparison.channels, 3, "{label}: hard gate 1: RGB channels");
    assert!(
        comparison.mean_lsb < 1.0,
        "{label}: hard gate 2: mean_lsb {}",
        comparison.mean_lsb
    );
    assert!(
        comparison.in_tol_frac > 0.9999,
        "{label}: hard gate 2: in_tol {}",
        comparison.in_tol_frac
    );
    for (channel, (a, b)) in comparison
        .mean_ch_a
        .iter()
        .zip(&comparison.mean_ch_b)
        .enumerate()
    {
        let delta = (a - b).abs();
        eprintln!("{label}: channel {channel}: mean_ours={a:.9} mean_dt={b:.9} delta={delta:.3e}");
        assert!(
            delta < 1.0 / 255.0,
            "{label}: hard gate 3: channel {channel} mean delta {delta} >= 1/255"
        );
    }
    assert!(
        cmp::check_gates(&comparison, &options).is_empty(),
        "{label}: {:?}",
        cmp::check_gates(&comparison, &options)
    );
}

/// Mean LSB between two renders (the cross discriminant has no gates, only
/// the statistic).
fn mean_lsb(a: &Path, b: &Path, label: &str) -> f64 {
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: None,
        min_in_tol: None,
        mirror_x_b: false,
    };
    let comparison = cmp::compare(a, b, &options).expect("compare pngs");
    eprintln!("{}", cmp::format_stats(&comparison, "with", "without"));
    eprintln!("{label}: mean_lsb={:.4}", comparison.mean_lsb);
    comparison.mean_lsb
}

/// First line of every gate: the product database handle resolves once per
/// process, so the pin must be in place before any `lens` commit.
fn pin_lensfun_db() {
    let db = repo_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    assert!(db.is_dir(), "nail db missing: {}", db.display());
    // SAFETY: this test binary is the only `lens` consumer in its process;
    // both gate tests pin the same value.
    unsafe {
        std::env::set_var("LIGHTAMER_LENSFUN_DB", &db);
    }
}

#[allow(clippy::too_many_lines)]
fn gate_one_sample(sample: &Sample, tag: &str) {
    pin_lensfun_db();
    let binary = baseline_binary();
    assert!(
        binary.is_some(),
        "Scripts/oracle-baseline.lock names no existing binary"
    );
    let Some(binary) = binary else {
        return;
    };
    let sample_file = sample_path(sample);
    assert!(
        sample_file.is_some(),
        "missing CC0 sample {} under ~/Library/Application Support/Lightamer/TestRAW",
        sample.file
    );
    let Some(sample_file) = sample_file else {
        return;
    };
    let work = temp_dir(tag);
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);

    // Ours, with and without `lens`, plus the determinism rerun.
    let ours_plus = work.join("ours-plus.png");
    let ours_minus = work.join("ours-minus.png");
    let ours_again = work.join("ours-again.png");
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_plus.clone(),
        with_gamma: false,
        with_lens: true,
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
    .expect("probe with lens");
    assert_eq!(
        (report.width, report.height),
        (sample.width, sample.height),
        "probe output size"
    );
    for (id, notices) in &report.notices {
        assert!(
            notices.is_empty(),
            "product {id} rendered with notices: {notices:?} (a bypassed lens would compare identities)"
        );
    }
    develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_minus.clone(),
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
    .expect("probe without lens");
    develop_probe::run(&ProbeRequest {
        input: sample_file.clone(),
        out: ours_again.clone(),
        with_gamma: false,
        with_lens: true,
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
    .expect("probe rerun");
    let bytes = |path: &Path| std::fs::read(path).expect("read png");
    assert_eq!(
        bytes(&ours_plus),
        bytes(&ours_again),
        "two with-lens runs must be byte-identical"
    );

    // Baseline, with and without the explicit XMP.
    let xmp = write_lens_xmp(sample, &work);
    let dt_plus = work.join("dt-plus.png");
    let dt_minus = work.join("dt-minus.png");
    let stderr_plus = run_baseline(&binary, &sample_file, Some(&xmp), &dt_plus, &work);
    eprintln!(
        "baseline with-XMP stderr tail: {}",
        stderr_tail(&stderr_plus)
    );
    let stderr_minus = run_baseline(&binary, &sample_file, None, &dt_minus, &work);
    eprintln!(
        "baseline default stderr tail: {}",
        stderr_tail(&stderr_minus)
    );

    export_prefs(&prefs_after);
    let before = std::fs::read(&prefs_before).expect("read prefs before");
    let after = std::fs::read(&prefs_after).expect("read prefs after");
    assert_eq!(before, after, "org.darktable preferences changed");

    // The four hard gates on the with/with pair, plus the no-lens control
    // pair (the develop_gate口径 over the same sample).
    assert_four_gates(&ours_plus, &dt_plus, sample, "with/with");
    assert_four_gates(&ours_minus, &dt_minus, sample, "control");

    // Cross discriminant: both sides moved pixels, by comparable amounts.
    let ours_moved = mean_lsb(&ours_plus, &ours_minus, "product");
    let dt_moved = mean_lsb(&dt_plus, &dt_minus, "baseline");
    assert!(
        ours_moved >= 1.0,
        "product with/without lens differ by {ours_moved} LSB < 1.0"
    );
    assert!(
        dt_moved >= 1.0,
        "baseline with/without XMP differ by {dt_moved} LSB < 1.0"
    );
    let ratio = ours_moved / dt_moved;
    eprintln!("cross ratio (ours/baseline) = {ratio:.3}");
    assert!(
        (0.1..=10.0).contains(&ratio),
        "cross ratio {ratio} outside [0.1, 10]"
    );

    std::fs::remove_dir_all(&work).ok();
}

/// Last non-empty stderr line (the gate asserts on refusal above; this is
/// the log tail for the report).
fn stderr_tail(stderr: &str) -> &str {
    stderr
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("(silent)")
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 GFX100S sample, and minutes of 100 MP rendering"]
fn lens_gate_gfx100s() {
    gate_one_sample(&GFX100S, "gfx100s");
}

/// Small-frame proof that a geometric `lens` leg rides one `Pipe::render`:
/// explicit GF45 pair on a 64x48 pattern (nail DB hit required, notices must
/// stay empty). A sub-box output grows its head input outward, so the render
/// must crop its base; the output lands on the sub-box, moved.
/// Explicit GF45 pair + GFX100S facts on the 64x48 gate frame (the nail DB
/// calibrates this pair end to end).
fn gf45_frame() -> lightamer_iop_traits::ImageInfo {
    use lightamer_iop_traits::{ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo};
    ImageInfo::new(64, 48, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new("FUJIFILM"),
        model: ExifStr::new("GFX100S"),
        lens: ExifStr::new("GF45mmF2.8 R WR"),
        focal_length: 45.0,
        aperture: 4.0,
        focus_distance: 0.0,
        crop: 0.79,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
        orientation: 0,
    })
}

/// The `lens_demo` GF45 explicit set, verbatim values.
fn gf45_params() -> serde_json::Map<String, serde_json::Value> {
    let cell = |ty: &str, value: serde_json::Value| serde_json::json!({"type": ty, "value": value});
    serde_json::Map::from_iter([
        ("method".to_owned(), cell("int", 1.into())),
        ("modify_flags".to_owned(), cell("int", 7.into())),
        ("inverse".to_owned(), cell("int", 0.into())),
        ("scale".to_owned(), cell("float", 1.0.into())),
        ("crop".to_owned(), cell("float", 0.79.into())),
        ("focal".to_owned(), cell("float", 45.0.into())),
        ("aperture".to_owned(), cell("float", 4.0.into())),
        ("distance".to_owned(), cell("float", 10.0.into())),
        ("target_geom".to_owned(), cell("int", 1.into())),
        ("camera".to_owned(), cell("text", "GFX100S".into())),
        ("lens".to_owned(), cell("text", "GF45mmF2.8 R WR".into())),
        ("tca_override".to_owned(), cell("bool", false.into())),
        ("tca_r".to_owned(), cell("float", 1.0.into())),
        ("tca_b".to_owned(), cell("float", 1.0.into())),
        ("has_been_set".to_owned(), cell("bool", true.into())),
        ("v_strength".to_owned(), cell("float", 0.0.into())),
        ("v_radius".to_owned(), cell("float", 0.5.into())),
        ("v_steepness".to_owned(), cell("float", 0.5.into())),
    ])
}

#[test]
fn lens_geometric_leg_renders_single_chain_through_render() {
    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{PipeKind, PipeState};
    use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
    use lightamer_raster::{Frame, FrameExtent, PixelFormat};

    pin_lensfun_db();
    let module = lightamer_iop_geom::lookup_implemented("lens").expect("implemented");
    let image = gf45_frame();
    let params = gf45_params();
    let nodes = vec![PipeNode {
        id: "lens".to_owned(),
        multi: 0,
        params,
        blend: None,
    }];
    let lookup = HashMap::from([("lens".to_owned(), module)]);
    // The head input for a sub-box output grows outward (the oracle pins the
    // same growth): the render below must crop its base, not demand a fit.
    let mut commit_state = PipeState::from_image(&image);
    let chain =
        lightamer_pipeline::build_chain(&lookup, &nodes, &image, &mut commit_state, PipeKind::Full)
            .expect("chain builds");
    let full = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let dims = lightamer_pipeline::dimensions(&chain, &full).expect("row walks");
    let sub = GeomRoi::new(16, 12, 32, 24, 1.0).unwrap();
    let geos = lightamer_pipeline::forward(&chain, &sub, &dims).expect("geometry threads");
    assert_eq!(geos.len(), 1);
    let head = geos[0].input;
    // Hand-pinned growth for the GF45 explicit pair (the RF50 oracle gate
    // pins the same code path against C at this size).
    assert_eq!(
        (head.x, head.y, head.width, head.height),
        (13, 9, 36, 28),
        "sub-box head growth"
    );
    // One render over a pattern frame: sub-box out, pixels moved, no
    // bypass notices (a missed calibration would compare identities).
    #[expect(clippy::cast_precision_loss)] // 0..12288 lanes; the conversion is exact
    let buf: Vec<f32> = (0..64 * 48 * 4).map(|i| i as f32 * 0.125 - 3.0).collect();
    let input = Frame::from_parts(
        buf,
        FrameExtent::new(0, 0, 64, 48),
        PixelFormat::RgbaF32Premul,
    )
    .expect("frame");
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
    let no_cancel = || false;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: sub,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request).expect("single-chain lens render");
    assert_eq!(out.frame().extent(), FrameExtent::new(16, 12, 32, 24));
    for node in pipe.last_trace() {
        assert!(
            node.notices.is_empty(),
            "node {} bypassed: {:?}",
            node.id,
            node.notices
        );
    }
    let src = input.as_slice();
    let mut moved = 0;
    for y in 0..24 {
        for x in 0..32 {
            for c in 0..4 {
                let a = out.frame().as_slice()[(y * 32 + x) * 4 + c];
                let b = src[((y + 12) * 64 + (x + 16)) * 4 + c];
                moved += usize::from(a.to_bits() != b.to_bits());
            }
        }
    }
    assert!(moved > 0, "lens moved no pixels");
}

/// 64x48 mosaic frame with GF45 EXIF: raw facts for highlights/demosaic,
/// EXIF for the lens leg.
fn mosaic_gf45_frame() -> lightamer_iop_traits::ImageInfo {
    use lightamer_iop_traits::{CfaColor, CfaPattern, ColorSpace, ImageInfo, RawFacts};
    ImageInfo::new(64, 48, ColorSpace::Raw)
        .with_raw(RawFacts {
            black: [0, 0, 0, 0],
            white: 65535,
            wb: [2.5273, 1.0, 1.7344, 0.0],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
            crop_x: 0,
            crop_y: 0,
            p_width: 64,
            p_height: 48,
            uncropped_width: 64,
            uncropped_height: 48,
            linear_response_limit: 1.0,
            iso: 0.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        })
        .with_exif(lightamer_iop_traits::ExifFacts {
            maker: lightamer_iop_traits::ExifStr::new("FUJIFILM"),
            model: lightamer_iop_traits::ExifStr::new("GFX100S"),
            lens: lightamer_iop_traits::ExifStr::new("GF45mmF2.8 R WR"),
            focal_length: 45.0,
            aperture: 4.0,
            focus_distance: 0.0,
            crop: 0.79,
            baseline_exposure: 0.0,
            exposure_bias: lightamer_iop_traits::EXPOSURE_BIAS_UNSET,
            highlight_preservation: 0.0,
            orientation: 0,
        })
}
/// Windowed `highlights` inside one `Pipe::render`: highlights -> demosaic ->
/// lens over a 64x48 mosaic, sub-box out. The lens head growth pinned above
/// ((16,12,32,24) -> (13,9,36,28)) threads back through the identity demosaic,
/// so highlights renders full-frame-in/window-out on the product path (the
/// 100 MP `lens_gate` runs this same shape at full size).
#[test]
fn highlights_window_rides_single_chain_through_render() {
    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{PipeKind, PipeState};
    use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
    use lightamer_raster::{Frame, FrameExtent, PixelFormat};
    let image = mosaic_gf45_frame();

    pin_lensfun_db();
    let highlights = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let demosaic = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let lens = lightamer_iop_geom::lookup_implemented("lens").expect("implemented");
    let nodes = vec![
        PipeNode {
            id: "highlights".to_owned(),
            multi: 0,
            params: serde_json::Map::new(),
            blend: None,
        },
        PipeNode {
            id: "demosaic".to_owned(),
            multi: 0,
            params: serde_json::Map::new(),
            blend: None,
        },
        PipeNode {
            id: "lens".to_owned(),
            multi: 0,
            params: gf45_params(),
            blend: None,
        },
    ];
    let lookup = HashMap::from([
        ("highlights".to_owned(), highlights),
        ("demosaic".to_owned(), demosaic),
        ("lens".to_owned(), lens),
    ]);
    let mut commit_state = PipeState::from_image(&image);
    let chain =
        lightamer_pipeline::build_chain(&lookup, &nodes, &image, &mut commit_state, PipeKind::Full)
            .expect("chain builds");
    let full = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let dims = lightamer_pipeline::dimensions(&chain, &full).expect("row walks");
    let sub = GeomRoi::new(16, 12, 32, 24, 1.0).unwrap();
    let geos = lightamer_pipeline::forward(&chain, &sub, &dims).expect("geometry threads");
    assert_eq!(geos.len(), 3);
    // highlights takes the whole frame and hands the lens-head window down.
    let head_in = geos[0].input;
    let head_out = geos[0].output;
    assert_eq!(
        (head_in.x, head_in.y, head_in.width, head_in.height),
        (0, 0, 64, 48),
        "highlights head input"
    );
    assert_eq!(
        (head_out.x, head_out.y, head_out.width, head_out.height),
        (13, 9, 36, 28),
        "highlights window output"
    );
    // Mosaic pattern with one clipped block, so opposed engages.
    let mut buf = vec![0.5f32; 64 * 48];
    for (i, slot) in buf.iter_mut().enumerate() {
        #[expect(clippy::cast_precision_loss)] // i < 2^24; the conversion is exact
        let lane = (i % 13) as f32 * 0.01;
        *slot += lane;
    }
    for r in 20..28 {
        for c in 16..24 {
            buf[r * 64 + c] = 5.0;
        }
    }
    let input = Frame::from_parts(buf, FrameExtent::new(0, 0, 64, 48), PixelFormat::MonoF32)
        .expect("frame");
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 64 * 1024 * 1024, 64 * 1024);
    let no_cancel = || false;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: sub,
        cancel: &no_cancel,
    };
    let out = pipe.render(&request).expect("windowed chain renders");
    assert_eq!(out.frame().extent(), FrameExtent::new(16, 12, 32, 24));
    for node in pipe.last_trace() {
        assert!(
            node.notices.is_empty(),
            "node {} bypassed: {:?}",
            node.id,
            node.notices
        );
    }
    let pixels = out.frame().as_slice();
    assert!(pixels.iter().all(|v| v.is_finite()), "output finite");
    let min = pixels.iter().fold(f32::INFINITY, |a, v| a.min(*v));
    let max = pixels.iter().fold(f32::NEG_INFINITY, |a, v| a.max(*v));
    assert!(max > min, "output varies");
}
