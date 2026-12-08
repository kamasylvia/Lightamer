// SPDX-License-Identifier: GPL-3.0-or-later
//! The B11-4 engine gate: the three curve modules together through the
//! engine vs the probe chain (byte-identical PNG), plus the session-store
//! round trip for all three modules' settings.
//!
//! The export test is `#[ignore]` (two 22 MP renders); the session round
//! trip is a fast unit-style test over synthetic frames. Run explicitly:
//!
//! ```text
//! cargo test --release -p lightamer-cli --test curves_engine_gate \
//!   -- --ignored --nocapture --test-threads=1 curves_engine_export_matches_probe
//! ```

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::similar_names, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_cli::bench;
use lightamer_cli::develop_probe::{self, ProbeRequest};
use lightamer_cli::raw_input::RawFileSource;
use lightamer_cli::xmp::{RgbCurveParams, RgbLevelsParams, ToneCurveParams};
use lightamer_engine::{Engine, RenderKind, SharedModuleSource};
use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind};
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

/// The chain under test: the same values as `curves_chain_gate.rs`
/// `variant_typical` (independent rgbcurve, linked rgblevels with
/// preservation, default RGB-linked tonecurve). Test targets cannot share
/// code, so the values are copied; keep the two in sync.
#[derive(Clone, Copy)]
struct Variant {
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

fn variant_typical() -> Variant {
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
    let rgblevels = RgbLevelsParams {
        autoscale: 0,
        preserve: 1,
        levels: [[0.05, 0.45, 0.95], [0.05, 0.45, 0.95], [0.05, 0.45, 0.95]],
    };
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
    Variant {
        rgbcurve,
        rgblevels,
        tonecurve,
    }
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

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "lightamer-curves-engine-gate-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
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
// Engine path: the settings instances through the engine vs the probe chain.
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

/// The three settings instances through the engine and the probe chain, same
/// cells, on the 22 MP DNG: sizes and file bytes must agree.
#[test]
#[ignore = "needs the CC0 22 MP DNG and two 22 MP renders (engine + probe)"]
fn curves_engine_export_matches_probe() {
    let sample = sample_path(&DNG22);
    assert!(sample.is_some(), "missing CC0 sample {}", DNG22.file);
    let Some(sample) = sample else {
        return;
    };
    assert_sample_meta(&sample, &DNG22, 1, "engine");
    let work = temp_dir("engine");
    let ours = work.join("ours-engine.png");
    let probed = work.join("probe-engine.png");
    let variant = variant_typical();
    let curve_patch = develop_probe::rgbcurve_params(&variant.rgbcurve);
    let levels_patch = develop_probe::rgblevels_params(&variant.rgblevels);
    let tone_patch = develop_probe::tonecurve_params(&variant.tonecurve);
    let photo = sample.to_string_lossy().into_owned();
    let (width, height) = run_engine_export(
        &sample,
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [photo], "module": "rgbcurve", "multi": 0,
                             "patch": curve_patch}),
                )
                .expect("set rgbcurve");
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [photo], "module": "rgblevels", "multi": 0,
                             "patch": levels_patch}),
                )
                .expect("set rgblevels");
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": [photo], "module": "tonecurve", "multi": 0,
                             "patch": tone_patch}),
                )
                .expect("set tonecurve");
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
        ashift: None,
        rgbcurve: Some(variant.rgbcurve),
        rgblevels: Some(variant.rgblevels),
        tonecurve: Some(variant.tonecurve),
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
    eprintln!("curves-gate: engine == probe at {width}x{height}");
    std::fs::remove_dir_all(&work).ok();
}

// ---------------------------------------------------------------------------
// Session-store round trip (fast: synthetic frames, no baseline binary).
// ---------------------------------------------------------------------------

/// Renders one single-module chain from a params object and returns the PNG
/// bytes (deterministic writer, so bytes compare end to end). Each module
/// renders alone in its own colorspace (no mixed-color chain).
fn render_display_png(
    module: &str,
    params: &Map<String, Value>,
    colorspace: ColorSpace,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 48;
    let image = ImageInfo::new(WIDTH, HEIGHT, colorspace);
    let lookup = |id: &str| lightamer_iop_display::lookup_implemented(id);
    let nodes = [PipeNode {
        id: module.to_owned(),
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
    let dir = lightamer_cli::util::make_temp_dir("lightamer-curves-render")?;
    let path = dir.join("frame.png");
    develop_probe::write_rgb16_png(&path, out.frame())?;
    let bytes = std::fs::read(&path)?;
    std::fs::remove_dir_all(&dir).ok();
    Ok(bytes)
}

/// The real display descriptions for the engine's parameter validation.
fn curves_desc(id: &str) -> Option<lightamer_iop_traits::ParamsDesc> {
    if matches!(id, "rgbcurve" | "rgblevels" | "tonecurve") {
        lightamer_iop_display::lookup_implemented(id).map(|module| module.desc().params)
    } else {
        Some(lightamer_iop_traits::ParamsDesc::unset())
    }
}

#[test]
fn curves_settings_round_trip_through_the_session_store() -> Result<(), Box<dyn std::error::Error>>
{
    let parent = lightamer_cli::util::make_temp_dir("lightamer-curves-session")?;
    let setup = bench::bench_setup(&parent, "Curves", 1)?;
    let variant = variant_typical();
    let cells = [
        (
            "rgbcurve",
            develop_probe::rgbcurve_params(&variant.rgbcurve),
            ColorSpace::Rgb,
        ),
        (
            "rgblevels",
            develop_probe::rgblevels_params(&variant.rgblevels),
            ColorSpace::Rgb,
        ),
        (
            "tonecurve",
            develop_probe::tonecurve_params(&variant.tonecurve),
            ColorSpace::Lab,
        ),
    ];
    let root = setup.root.to_string_lossy().into_owned();

    let mut engine = Engine::new();
    engine.set_param_lookup(curves_desc);
    engine.execute("session.open", &json!({"path": &root}))?;
    let id = engine
        .photo_ids()
        .first()
        .cloned()
        .ok_or("session holds no photo")?;
    for (module, patch, _) in &cells {
        engine.execute(
            "develop.set",
            &json!({"ids": [&id], "module": module, "multi": 0, "patch": Value::Object(patch.clone())}),
        )?;
    }
    let before = engine
        .photo_settings(&id)
        .ok_or("no settings after set")?
        .canonical_json()?;
    engine.execute("session.close", &json!({}))?;

    let mut engine = Engine::new();
    engine.set_param_lookup(curves_desc);
    engine.execute("session.open", &json!({"path": &root}))?;
    let after = engine
        .photo_settings(&id)
        .ok_or("no settings after reopen")?
        .canonical_json()?;
    assert_eq!(before, after, "canonical settings must survive the store");
    // Values, not text: f32 inputs widen to f64 exactly, and the canonical
    // decimal text round-trips those f64 values.
    let settings: Value = serde_json::from_str(&after)?;
    for (module, patch, colorspace) in &cells {
        let instance = settings["instances"]
            .as_array()
            .ok_or("instances is not an array")?
            .iter()
            .find(|instance| instance["module"] == *module)
            .ok_or("curve instance missing")?;
        let read_back = instance["params"]
            .as_object()
            .ok_or("curve params missing")?;
        assert_eq!(
            Value::Object(read_back.clone()),
            Value::Object(patch.clone())
        );
        let original = render_display_png(module, patch, *colorspace)?;
        let restored = render_display_png(module, read_back, *colorspace)?;
        assert_eq!(
            original, restored,
            "{module}: read-back params render identical PNG"
        );
    }
    engine.execute("session.close", &json!({}))?;
    std::fs::remove_dir_all(&parent).ok();
    Ok(())
}
