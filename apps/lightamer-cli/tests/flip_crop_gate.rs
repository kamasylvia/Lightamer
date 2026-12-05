// SPDX-License-Identifier: GPL-3.0-or-later
//! The B9-2 oracle gate: `develop-probe --flip/--crop` against the
//! self-built `darktable-cli` at `Scripts/oracle-baseline.lock`'s pin.
//!
//! `#[ignore]` on purpose: the 22 MP DNG renders whole frames on both
//! sides and the 61 MP ARW renders take minutes. Run explicitly (prefer
//! `--release` and one thread):
//!
//! ```text
//! Scripts/machine-guard.sh
//! cargo test --release -p lightamer-cli --test flip_crop_gate \
//!   -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Each test exports `org.darktable` preferences before the first and
//! after the last `darktable-cli` run and requires the pair
//! byte-identical; it never writes the real preference domain. Baseline
//! runs are isolated (`--configdir/--cachedir/--tmpdir` plus an empty
//! `XDG_DATA_HOME`).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(unsafe_code)] // Single env pin below; see the SAFETY comment.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use lightamer_cli::cmp;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::xmp::{self, CropParams, FlipParams, LensParams};
use lightamer_iop_traits::ImageInfo;
use serde_json::{Map, Value};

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

const CHECKER: Sample = Sample {
    file: "ColorChecker.ARW",
    width: 9568,
    height: 6376,
};

/// The freehand quarter box both sides share (default ratio: the aligner
/// never trims it).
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

/// One pixel variant: probe flags plus the expected output size.
struct Variant {
    name: &'static str,
    flip: Option<u32>,
    crop: Option<CropParams>,
    lens: bool,
    width: u32,
    height: u32,
}

fn variants_22mp() -> [Variant; 5] {
    let box_params = free_box();
    [
        Variant {
            name: "flip1",
            flip: Some(1),
            crop: None,
            lens: false,
            width: 5760,
            height: 3840,
        },
        Variant {
            name: "flip5",
            flip: Some(5),
            crop: None,
            lens: false,
            width: 3840,
            height: 5760,
        },
        Variant {
            name: "crop",
            flip: None,
            crop: Some(box_params),
            lens: false,
            width: 2880,
            height: 1920,
        },
        Variant {
            name: "flip5-crop",
            flip: Some(5),
            crop: Some(box_params),
            lens: false,
            width: 1920,
            height: 2880,
        },
        Variant {
            name: "flip5-crop-lens",
            flip: Some(5),
            crop: Some(box_params),
            lens: true,
            width: 1920,
            height: 2880,
        },
    ]
}

fn variants_61mp() -> [Variant; 4] {
    let box_params = free_box();
    [
        Variant {
            name: "flip5",
            flip: Some(5),
            crop: None,
            lens: false,
            width: 6376,
            height: 9568,
        },
        Variant {
            name: "crop",
            flip: None,
            crop: Some(box_params),
            lens: false,
            width: 4784,
            height: 3188,
        },
        Variant {
            name: "flip5-crop",
            flip: Some(5),
            crop: Some(box_params),
            lens: false,
            width: 3188,
            height: 4784,
        },
        Variant {
            name: "flip5-crop-lens",
            flip: Some(5),
            crop: Some(box_params),
            lens: true,
            width: 3188,
            height: 4784,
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
        "lightamer-flip-crop-gate-{tag}-{}-{nanos}",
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

/// Writes one variant's XMP beside the work dir (flip/crop entries only;
/// the lens variant adds the unset-leg lens entry).
fn write_variant_xmp(sample: &Sample, variant: &Variant, work: &Path) -> PathBuf {
    let flip = variant.flip.map(FlipParams::from_bits);
    let lens = variant.lens.then(LensParams::auto_lensfun);
    let mut entries: Vec<&dyn xmp::DtParamsEncoder> = Vec::new();
    if let Some(entry) = flip.as_ref() {
        entries.push(entry);
    }
    if let Some(entry) = variant.crop.as_ref() {
        entries.push(entry);
    }
    if let Some(entry) = lens.as_ref() {
        entries.push(entry);
    }
    let doc = xmp::emit_xmp(sample.file, &entries);
    let path = work.join(format!("{}-{}.xmp", sample.file, variant.name));
    std::fs::write(&path, &doc).expect("write variant xmp");
    path
}

/// Runs the baseline over `sample` (explicit XMP or none) into `out`;
/// returns stderr. Isolated dirs plus an empty `XDG_DATA_HOME`.
fn run_baseline(
    binary: &Path,
    sample: &Path,
    xmp: Option<&Path>,
    out: &Path,
    work: &Path,
) -> String {
    let (stdout, stderr) = run_baseline_capture(binary, sample, xmp, out, work, false);
    let _ = stdout;
    stderr
}

/// Runs the baseline, capturing both streams; `pipe_log` adds `-d pipe`
/// for the ROI gate. Returns `(stdout, stderr)`.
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

/// The four hard gates over one PNG pair at the variant's expected size.
#[allow(clippy::too_many_lines)]
fn assert_four_gates(ours: &Path, theirs: &Path, width: u32, height: u32, label: &str) {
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
        (width, height),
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
        eprintln!("channel {channel}: mean_ours={a:.9} mean_dt={b:.9} delta={delta:.3e}");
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

/// First line of every gate that renders `lens`: the product database
/// handle resolves once per process, so the pin must be in place before
/// any `lens` commit.
fn pin_lensfun_db() {
    let db = repo_root()
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db");
    assert!(db.is_dir(), "nail db missing: {}", db.display());
    // SAFETY: this test binary is the only `lens` consumer in its process;
    // every gate pins the same value.
    unsafe {
        std::env::set_var("LIGHTAMER_LENSFUN_DB", &db);
    }
}

/// One pixel variant end to end: probe, size-first, baseline, four gates.
fn run_pixel_variant(
    binary: &Path,
    sample_file: &Path,
    sample: &Sample,
    variant: &Variant,
    work: &Path,
) {
    let ours = work.join(format!("ours-{}.png", variant.name));
    let theirs = work.join(format!("dt-{}.png", variant.name));
    let report = develop_probe::run(&ProbeRequest {
        input: sample_file.to_path_buf(),
        out: ours.clone(),
        with_gamma: false,
        with_lens: variant.lens,
        flip: variant.flip,
        crop: variant.crop,
    })
    .expect("probe");
    assert_eq!(
        (report.width, report.height),
        (variant.width, variant.height),
        "{}: probe output size",
        variant.name
    );
    if variant.lens {
        for (id, notices) in &report.notices {
            assert!(
                notices.is_empty(),
                "{}: product {id} rendered with notices: {notices:?} (a bypassed lens would compare identities)",
                variant.name
            );
        }
    }
    let xmp = write_variant_xmp(sample, variant, work);
    run_baseline(binary, sample_file, Some(&xmp), &theirs, work);
    // Size first: a dimension mismatch must fail here, never as pixels.
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: None,
        min_in_tol: None,
        mirror_x_b: false,
    };
    let sizes = cmp::compare(&ours, &theirs, &options).expect("compare sizes");
    assert_eq!(
        (sizes.width, sizes.height),
        (variant.width, variant.height),
        "{}: baseline output size",
        variant.name
    );
    assert_four_gates(&ours, &theirs, variant.width, variant.height, variant.name);
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of rendering"]
fn flip_crop_22mp_matches_baseline() {
    pin_lensfun_db();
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
    for variant in variants_22mp() {
        run_pixel_variant(&binary, &sample, &DNG22, &variant, &work);
    }
    // The lens variant renders twice: geometry legs must be deterministic.
    let again = work.join("ours-flip5-crop-lens-again.png");
    let first = work.join("ours-flip5-crop-lens.png");
    develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: again.clone(),
        with_gamma: false,
        with_lens: true,
        flip: Some(5),
        crop: Some(free_box()),
    })
    .expect("lens rerun");
    assert_eq!(
        std::fs::read(&first).expect("read first"),
        std::fs::read(&again).expect("read again"),
        "two lens runs must be byte-identical"
    );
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

/// One region as five numbers `(x, y, w, h, scale)`.
type Roi5 = (i32, i32, i32, i32, f32);

/// One parsed `modified/identical roi IN` line.
#[derive(Debug, Clone, PartialEq)]
struct RoiLine {
    /// Module operation name (`flip`, `crop`, ...).
    op: String,
    /// The module's wanted output `(x, y, w, h, scale)`.
    output: Roi5,
    /// The module's needed input `(x, y, w, h, scale)`.
    input: Roi5,
}

/// Parses `(x/y)` + `WxH` + `sc=S` triples out of `tokens` at `pos`.
fn parse_roi_triple(tokens: &[&str], pos: usize, line: &str) -> Result<(Roi5, usize), String> {
    if tokens.len() < pos + 3 {
        return Err(format!("roi triple truncated in {line:?}"));
    }
    let origin = tokens[pos]
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| format!("bad roi origin in {line:?}"))?;
    let (x, y) = origin
        .split_once('/')
        .ok_or_else(|| format!("bad roi origin in {line:?}"))?;
    let (w, h) = tokens[pos + 1]
        .split_once('x')
        .ok_or_else(|| format!("bad roi size in {line:?}"))?;
    // The output triple's scale ends the token; the input triple's ends
    // with `;` (upstream's `roo` format) — both parse the same.
    let scale = tokens[pos + 2]
        .strip_prefix("sc=")
        .map(|rest| rest.trim_end_matches(';'))
        .ok_or_else(|| format!("bad roi scale in {line:?}"))?;
    let bad = |what: &str| format!("bad roi {what} in {line:?}");
    let triple = (
        x.parse::<i32>().map_err(|_| bad("x"))?,
        y.parse::<i32>().map_err(|_| bad("y"))?,
        w.parse::<i32>().map_err(|_| bad("w"))?,
        h.parse::<i32>().map_err(|_| bad("h"))?,
        scale.parse::<f32>().map_err(|_| bad("scale"))?,
    );
    Ok((triple, pos + 3))
}

/// Parses baseline `-d pipe` stdout into per-module ROI lines. Any line
/// that names `modified/identical roi IN` but does not parse fails: there
/// is no skip branch.
fn parse_roi_lines(stdout: &str) -> Result<Vec<RoiLine>, String> {
    let mut lines = Vec::new();
    for line in stdout.lines() {
        let anchor = if line.contains("modified roi IN") {
            "modified roi IN"
        } else if line.contains("identical roi IN") {
            "identical roi IN"
        } else {
            continue;
        };
        let rest = line.split_once(anchor).expect("anchor present").1;
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        // The `[`-led token anchors the pipe name (the device token is
        // absent for CPU runs); the `(`-led token anchors the roi triple
        // (names left of it may carry spaces). Anything unshaped fails.
        let pname = tokens
            .iter()
            .position(|token| token.starts_with('['))
            .ok_or_else(|| format!("no pipe name in {line:?}"))?;
        if tokens[pname].contains('T') {
            return Err(format!(
                "tiled pipe in {line:?}: per-module lines repeat per tile"
            ));
        }
        let triple = tokens
            .iter()
            .position(|token| token.starts_with('('))
            .ok_or_else(|| format!("no roi triple in {line:?}"))?;
        if triple < pname + 3 {
            return Err(format!("short header in {line:?}"));
        }
        let order_at = triple - 1;
        let op_end = if tokens[order_at - 1] == "NEG" {
            order_at - 1
        } else {
            order_at
        };
        let op = tokens[pname + 1..op_end].join(" ");
        if op.is_empty() {
            return Err(format!("no module in {line:?}"));
        }
        let (output, pos) = parse_roi_triple(&tokens, triple, line)?;
        let input = match tokens.get(pos) {
            Some(token) if *token == "-->" => {
                let (input, _) = parse_roi_triple(&tokens, pos + 1, line)?;
                input
            }
            Some(token) if token.ends_with("same;") => output,
            other => return Err(format!("no input roi in {line:?} (at {other:?})")),
        };
        lines.push(RoiLine { op, output, input });
    }
    if lines.is_empty() {
        return Err("no roi lines parsed (is -d pipe on?)".to_owned());
    }
    Ok(lines)
}

/// The probe chain rebuilt for geometry: only geometry-bearing params
/// are set (identity legs read empty maps, like the probe; `rawprepare`
/// reads the same zero crop). Mirrors `develop_probe::chain` — change
/// both together.
fn probe_mirror_nodes(variant: &Variant) -> Vec<lightamer_pipeline::PipeNode> {
    use lightamer_pipeline::PipeNode;
    fn node(id: &str, params: Map<String, Value>) -> PipeNode {
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params,
        }
    }
    let mut nodes = vec![
        node(
            "rawprepare",
            Map::from_iter(["left", "top", "right", "bottom"].map(|side| {
                (
                    side.to_owned(),
                    serde_json::json!({"type": "int", "value": 0}),
                )
            })),
        ),
        node("temperature", Map::new()),
        node("highlights", Map::new()),
        node("demosaic", Map::new()),
    ];
    if variant.lens {
        nodes.push(node(
            "lens",
            Map::from_iter([
                (
                    "method".to_owned(),
                    serde_json::json!({"type": "int", "value": 1}),
                ),
                (
                    "has_been_set".to_owned(),
                    serde_json::json!({"type": "bool", "value": false}),
                ),
            ]),
        ));
    }
    if let Some(orientation) = variant.flip {
        nodes.push(node(
            "flip",
            Map::from_iter([(
                "orientation".to_owned(),
                serde_json::json!({"type": "int", "value": orientation}),
            )]),
        ));
    }
    if let Some(box_params) = variant.crop {
        let edges = [
            ("cx", box_params.cx),
            ("cy", box_params.cy),
            ("cw", box_params.cw),
            ("ch", box_params.ch),
        ]
        .map(|(name, edge)| {
            (
                name.to_owned(),
                serde_json::json!({"type": "float", "value": edge}),
            )
        });
        let ratios = [
            ("ratio_n", box_params.ratio_n),
            ("ratio_d", box_params.ratio_d),
        ]
        .map(|(name, ratio)| {
            (
                name.to_owned(),
                serde_json::json!({"type": "int", "value": ratio}),
            )
        });
        nodes.push(node(
            "crop",
            Map::from_iter(edges.into_iter().chain(ratios)),
        ));
    }
    nodes.extend([node("colorin", Map::new()), node("colorout", Map::new())]);
    nodes
}

fn geometry_lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_geom::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

/// Our forward geometry for `variant`: per-module `(output, input)`.
fn our_forward(image: &ImageInfo, variant: &Variant) -> BTreeMap<String, (Roi5, Roi5)> {
    use lightamer_pipeline::PipeKind;
    let nodes = probe_mirror_nodes(variant);
    let base = lightamer_geom::Roi::new(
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
    let mut state = lightamer_iop_traits::PipeState::from_image(image);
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
        with_lens: variant.lens,
        flip: variant.flip,
        crop: variant.crop,
    })
    .expect("probe");
    assert_eq!(
        (report.width, report.height),
        (variant.width, variant.height),
        "{}: probe output size",
        variant.name
    );
    let theirs_png = work.join(format!("dt-roi-{}.png", variant.name));
    let xmp = write_variant_xmp(sample, variant, work);
    let (stdout, _stderr) =
        run_baseline_capture(binary, sample_file, Some(&xmp), &theirs_png, work, true);
    let lines = parse_roi_lines(&stdout).expect("parse roi log");
    // Closed world: the parsed op set is exactly this variant's set.
    let mut expected = vec!["rawprepare", "highlights", "demosaic", "finalscale"];
    if variant.flip.is_some() {
        expected.push("flip");
    }
    if variant.crop.is_some() {
        expected.push("crop");
    }
    if variant.lens {
        expected.push("lens");
    }
    expected.sort_unstable();
    let mut ops: Vec<&str> = lines.iter().map(|line| line.op.as_str()).collect();
    ops.sort_unstable();
    assert_eq!(ops, expected, "{}: roi op set", variant.name);
    // Anchor first, then the comparison domain (strict, no fallback).
    let anchor = if variant.flip.is_some() {
        "flip"
    } else {
        "crop"
    };
    let ours_anchor = ours.get(anchor).expect("our anchor node");
    let theirs_anchor = lines
        .iter()
        .find(|line| line.op == anchor)
        .expect("baseline anchor line");
    assert_roi_five(
        ours_anchor.0,
        theirs_anchor.output,
        &format!("{}: {anchor} output anchor", variant.name),
    );
    for op in ["flip", "crop"].iter().filter(|op| {
        (**op == "flip" && variant.flip.is_some()) || (**op == "crop" && variant.crop.is_some())
    }) {
        let ours_geo = ours.get(*op).expect("our node");
        let theirs_line = lines
            .iter()
            .find(|line| &line.op == op)
            .expect("their line");
        assert_roi_five(
            ours_geo.0,
            theirs_line.output,
            &format!("{}: {op} output", variant.name),
        );
        assert_roi_five(
            ours_geo.1,
            theirs_line.input,
            &format!("{}: {op} input", variant.name),
        );
    }
    if variant.lens {
        assert!(
            lines.iter().any(|line| line.op == "lens"),
            "{}: lens line present",
            variant.name
        );
    }
    // Terminal three-way: our PNG vs the baseline PNG.
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: None,
        min_in_tol: None,
        mirror_x_b: false,
    };
    let sizes = cmp::compare(&ours_png, &theirs_png, &options).expect("compare sizes");
    assert_eq!(
        (sizes.width, sizes.height),
        (variant.width, variant.height),
        "{}: baseline output size",
        variant.name
    );
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 22 MP DNG, and minutes of -d pipe rendering"]
fn flip_crop_roi_log_matches_forward() {
    pin_lensfun_db();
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
    for variant in variants_22mp()
        .into_iter()
        .filter(|variant| variant.flip.is_some() || variant.crop.is_some())
    {
        run_roi_variant(&binary, &sample, &DNG22, &variant, &work);
    }
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 A7R5 sample, and minutes of 61 MP rendering"]
fn flip_crop_61mp_matches_baseline() {
    pin_lensfun_db();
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
    for variant in variants_61mp() {
        run_pixel_variant(&binary, &sample, &A7R5, &variant, &work);
    }
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

#[test]
#[ignore = "needs the pinned dt-0217b5f1d5 binary, the CC0 ColorChecker sample, and one 61 MP render each side"]
fn flip_direction_renders_transposed() {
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
    // EXIF 8 (rotate CCW) is the only non-trivial sample orientation.
    assert_sample_meta(&sample, &CHECKER, 8, "direction");
    let work = temp_dir("direction");
    let prefs_before = work.join("prefs-before.plist");
    let prefs_after = work.join("prefs-after.plist");
    export_prefs(&prefs_before);
    // Ours takes the explicit direction; the baseline takes none and
    // autodetects it (NULL params read the image). Both transpose.
    let ours = work.join("ours-direction.png");
    let theirs = work.join("dt-direction.png");
    let report = develop_probe::run(&ProbeRequest {
        input: sample.clone(),
        out: ours.clone(),
        with_gamma: false,
        with_lens: false,
        flip: Some(6),
        crop: None,
    })
    .expect("probe");
    assert_eq!(
        (report.width, report.height),
        (6376, 9568),
        "direction: probe output size"
    );
    run_baseline(&binary, &sample, None, &theirs, &work);
    assert_four_gates(&ours, &theirs, 6376, 9568, "direction");
    export_prefs(&prefs_after);
    assert_eq!(
        std::fs::read(&prefs_before).expect("read prefs before"),
        std::fs::read(&prefs_after).expect("read prefs after"),
        "org.darktable preferences changed"
    );
    std::fs::remove_dir_all(&work).ok();
}

#[test]
fn roi_parser_reads_modified_and_identical_lines() {
    let stdout = "\
     12.3456 modified roi IN          [export]             flip                 16 (16/24)     48x64      sc=1.0000 --> (24/16)     64x48      sc=1.0000;  ID=1\n\
     12.3467 identical roi IN         [export]             demosaic             12 (0/0)       64x48      sc=1.0000 same;  ID=1\n";
    let lines = parse_roi_lines(stdout).expect("parse sample log");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].op, "flip");
    assert_eq!(lines[0].output, (16, 24, 48, 64, 1.0));
    assert_eq!(lines[0].input, (24, 16, 64, 48, 1.0));
    assert_eq!(lines[1].op, "demosaic");
    assert_eq!(lines[1].output, (0, 0, 64, 48, 1.0));
    assert_eq!(lines[1].input, (0, 0, 64, 48, 1.0));
}

#[test]
fn roi_parser_rejects_tiled_and_empty_logs() {
    let tiled = "      1.0000 modified roi IN         [Texport]            flip                 16 (0/0)       64x48      sc=1.0000 same;  ID=1\n";
    assert!(
        parse_roi_lines(tiled).is_err(),
        "tiled pipe must fail, not skip"
    );
    assert!(
        parse_roi_lines("no roi here\n").is_err(),
        "empty log must fail, not skip"
    );
}
