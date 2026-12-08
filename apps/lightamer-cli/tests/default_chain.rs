// SPDX-License-Identifier: GPL-3.0-or-later
//! B9-3 default-chain composition: empty settings through the engine with
//! the real registry render the per-image default chain (RAW six, Full
//! seven, raster two), settings override it, and a rotated capture's
//! default instance resolves its orientation. Small synthetic frames only;
//! the 61 MP gates live in `default_gate.rs`.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use lightamer_engine::{
    Engine, InputError, InputSource, RenderInput, RenderKind, SharedModuleSource,
};
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ExifFacts, ImageInfo, PipeKind, RawFacts,
};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::json;

/// Synthetic Bayer RAW: a flat mid mosaic plus sensor facts.
struct RawSynth {
    width: u32,
    height: u32,
}

impl RawSynth {
    fn facts(&self) -> ImageInfo {
        #[expect(clippy::cast_possible_wrap)]
        // synthetic sizes are small; the conversion is exact
        let (w, h) = (self.width as i32, self.height as i32);
        ImageInfo::new(self.width, self.height, ColorSpace::Raw)
            .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
            .with_raw(RawFacts {
                black: [512; 4],
                white: 15360,
                wb: [2.0, 1.0, 1.5, 1.0],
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
                p_width: w,
                p_height: h,
                uncropped_width: w,
                uncropped_height: h,
                linear_response_limit: 1.0,
                iso: 100.0,
                hdr: false,
                four_bayer: false,
                s_raw: false,
                monochrome: false,
                monochrome_bayer: false,
                load_ok: true,
                camera_missing_sample: false,
            })
    }
}

impl InputSource for RawSynth {
    fn fetch(&self, _photo: &str) -> Result<RenderInput, InputError> {
        let area = (self.width * self.height) as usize;
        let frame = Frame::from_parts(
            vec![8000.0f32; area],
            FrameExtent::new(0, 0, self.width, self.height),
            PixelFormat::MonoF32,
        )
        .map_err(|err| InputError::new(err.to_string()))?;
        Ok(RenderInput {
            frame,
            image: self.facts(),
            input_id: 7,
        })
    }
}

/// Synthetic raster: an RGBA gradient plus an orientation tag.
struct RgbSynth {
    width: u32,
    height: u32,
    orientation: i32,
}

impl InputSource for RgbSynth {
    fn fetch(&self, _photo: &str) -> Result<RenderInput, InputError> {
        let mut buf = Vec::with_capacity((self.width * self.height * 4) as usize);
        for y in 0..self.height {
            for x in 0..self.width {
                let (x, y) = (x as f32, y as f32);
                buf.extend_from_slice(&[x, y, 0.5, 1.0]);
            }
        }
        let frame = Frame::from_parts(
            buf,
            FrameExtent::new(0, 0, self.width, self.height),
            PixelFormat::RgbaF32Premul,
        )
        .map_err(|err| InputError::new(err.to_string()))?;
        let mut exif = ExifFacts::empty();
        exif.orientation = self.orientation;
        let image = ImageInfo::new(self.width, self.height, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
            .with_exif(exif);
        Ok(RenderInput {
            frame,
            image,
            input_id: 9,
        })
    }
}

fn registry_source() -> SharedModuleSource {
    Arc::new(|id: &str| lightamer_registry::lookup_implemented(id))
}

fn drive(
    input: impl InputSource + 'static,
    photo: &str,
    kind: &str,
    setup: impl FnOnce(&mut Engine),
) -> Engine {
    let mut engine = Engine::open_draft([photo]);
    engine.set_input_source(Arc::new(input));
    engine.set_module_source(registry_source());
    setup(&mut engine);
    let out = engine
        .execute("render.request", &json!({"photo": photo, "kind": kind}))
        .expect("request");
    let job = out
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
            return engine;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "render timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn node_ids(engine: &Engine, photo: &str, kind: RenderKind) -> Vec<String> {
    engine
        .last_render_record(photo, kind)
        .expect("record")
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect()
}

#[test]
fn empty_raw_photo_renders_the_six_module_export_chain() {
    let mut engine = drive(
        RawSynth {
            width: 64,
            height: 48,
        },
        "raw",
        "export",
        |_| {},
    );
    assert_eq!(
        node_ids(&engine, "raw", RenderKind::Export),
        [
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "colorin",
            "colorout"
        ],
    );
    let image = engine
        .rendered_image("raw", RenderKind::Export)
        .expect("pixels");
    assert_eq!((image.width, image.height), (64, 48));
}

#[test]
fn full_adds_the_display_terminator_after_colorout() {
    let engine = drive(
        RawSynth {
            width: 64,
            height: 48,
        },
        "raw",
        "full",
        |_| {},
    );
    assert_eq!(
        node_ids(&engine, "raw", RenderKind::Full),
        [
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "colorin",
            "colorout",
            "gamma",
        ],
    );
}

#[test]
fn empty_raster_photo_renders_colorin_and_colorout() {
    let engine = drive(
        RgbSynth {
            width: 64,
            height: 48,
            orientation: -1,
        },
        "rgb",
        "export",
        |_| {},
    );
    assert_eq!(
        node_ids(&engine, "rgb", RenderKind::Export),
        ["colorin", "colorout"],
    );
    let engine = drive(
        RgbSynth {
            width: 64,
            height: 48,
            orientation: -1,
        },
        "rgb",
        "full",
        |_| {},
    );
    assert_eq!(
        node_ids(&engine, "rgb", RenderKind::Full),
        ["colorin", "colorout", "gamma"],
    );
}

#[test]
fn disabled_settings_stay_off_with_real_modules() {
    let engine = drive(
        RawSynth {
            width: 64,
            height: 48,
        },
        "raw",
        "export",
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": ["raw"], "module": "temperature", "multi": 0, "enabled": false, "patch": {}}),
                )
                .expect("set");
        },
    );
    // The temperature default does not revive the switched-off instance.
    assert_eq!(
        node_ids(&engine, "raw", RenderKind::Export),
        [
            "rawprepare",
            "highlights",
            "demosaic",
            "colorin",
            "colorout"
        ],
    );
}

#[test]
fn rotated_raster_resolves_its_default_flip_and_transposes() {
    let mut engine = drive(
        RgbSynth {
            width: 64,
            height: 48,
            orientation: 6,
        },
        "rgb",
        "export",
        |_| {},
    );
    assert_eq!(
        node_ids(&engine, "rgb", RenderKind::Export),
        ["colorin", "flip", "colorout"],
    );
    let image = engine
        .rendered_image("rgb", RenderKind::Export)
        .expect("pixels");
    assert_eq!((image.width, image.height), (48, 64));
}

#[test]
fn settings_override_beats_the_default() {
    let engine = drive(
        RawSynth {
            width: 64,
            height: 48,
        },
        "raw",
        "export",
        |engine| {
            engine
                .execute(
                    "develop.set",
                    &json!({"ids": ["raw"], "module": "exposure", "multi": 0, "patch": {}}),
                )
                .expect("set");
        },
    );
    assert_eq!(
        node_ids(&engine, "raw", RenderKind::Export),
        [
            "rawprepare",
            "temperature",
            "highlights",
            "demosaic",
            "exposure",
            "colorin",
            "colorout",
        ],
    );
}

#[test]
fn full_registry_ask_all_counts_answers() {
    // m3: one ask-all round over every implemented module, RAW + raster ×
    // Full + Export. Counts pin the hook table; the elapsed line (read
    // with `--nocapture`) prices the per-render cost.
    let raw = RawSynth {
        width: 64,
        height: 48,
    }
    .facts();
    let mut exif = ExifFacts::empty();
    exif.orientation = -1;
    let raster = ImageInfo::new(64, 48, ColorSpace::Rgb)
        .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
        .with_exif(exif);
    let mut asked = 0;
    let start = Instant::now();
    let mut counts = Vec::new();
    for (name, image) in [("raw", raw), ("raster", raster)] {
        for kind in [PipeKind::Full, PipeKind::Export] {
            let mut on = 0;
            for desc in lightamer_registry::raw_chain() {
                let Some(module) = lightamer_registry::lookup_implemented(desc.id) else {
                    continue;
                };
                asked += 1;
                if module.image_defaults(&image, true, kind).enabled {
                    on += 1;
                }
            }
            counts.push((name, kind, on));
        }
    }
    eprintln!("ask-all: {asked} asks in {:?}", start.elapsed());
    // 21 resolvable modules since B11-3 transcribed tonecurve (disabled by
    // default, so the on-counts below do not move).
    assert_eq!(asked, 21 * 4);
    assert_eq!(
        counts,
        [
            ("raw", PipeKind::Full, 7),
            ("raw", PipeKind::Export, 6),
            ("raster", PipeKind::Full, 3),
            ("raster", PipeKind::Export, 2),
        ],
    );
}
