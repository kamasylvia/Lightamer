// SPDX-License-Identifier: GPL-3.0-or-later
//! `blend-demo`: B14-0b uniform-opacity evidence on a CC0 RAW.
//!
//! Renders the develop-probe export chain with `exposure` (+1 EV) at three
//! opacities (0/50/100), the multiply and screen operators at 50% (the
//! before/after pair against `blend_50` = normal @50), plus a passthrough
//! pair: the engine exporting with the exposure instance disabled, and the
//! probe chain without the exposure node. The pair must be byte-identical
//! (disabled == absent: upstream's DISABLED short-circuit, our
//! `sort_chain_for` skip). Each variant prints one numeric summary line
//! (dimensions, 8-bit luminance mean, and the mean absolute difference
//! against the 0% frame; the mode frames also against the 50% frame): the
//! numbers are the review surface, no image is ever read.

use std::path::PathBuf;
use std::sync::Arc;

use crate::develop_probe::{self};
use crate::raw_input::RawFileSource;
use crate::util::Error;

/// One `blend-demo` request.
pub struct BlendRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the seven PNGs (created).
    pub out_dir: PathBuf,
    /// Optional directory for the 8-bit evidence PNGs (created).
    pub evidence_dir: Option<PathBuf>,
}

/// What one run wrote, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct BlendReport {
    /// Per-variant `(name, width, height)` in render order.
    pub variants: Vec<(String, u32, u32)>,
    /// Written full frames in the same order.
    pub files: Vec<PathBuf>,
    /// Written evidence files (empty without `evidence_dir`).
    pub evidence: Vec<PathBuf>,
}

/// 8-bit quantization for evidence files: the same rounded scale as the
/// 16-bit writer, one byte per channel.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
// The clamp bounds the value to 0..=255 and rounding makes it integral.
fn quant8(v: f32) -> u8 {
    (v * 255.0_f32).clamp(0.0, 255.0).round() as u8
}

/// Writes an 8-bit RGB PNG (evidence only).
fn write_rgb8_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgb: &[u8],
) -> Result<(), Error> {
    let file = std::fs::File::create(path).map_err(|err| crate::util::io_error(path, err))?;
    let mut writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder
        .write_header()
        .map_err(|err| Error(format!("blend-demo: png: {err}")))?;
    png.write_image_data(rgb)
        .map_err(|err| Error(format!("blend-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("blend-demo: png: {err}")))?;
    Ok(())
}

/// Long edge of the evidence thumbnails: 800 px keeps five 22 MP frames
/// under the 5 MB evidence budget (the curve-demo precedent).
const THUMB_EDGE: u32 = 800;

/// Box-filter downsample of decoded 16-bit RGB samples to a `<= max_edge`
/// long side, 8-bit RGB. The integer factor keeps it deterministic.
#[expect(clippy::cast_possible_truncation)]
// Evidence-only downsampling: f64 box means narrowed to f32 lose ~1e-7
// relative, far below the 1/255 evidence-quantizer step, so the rounding is
// unobservable downstream.
fn thumbnail_rgb8(width: u32, height: u32, samples: &[u16], max_edge: u32) -> (u32, u32, Vec<u8>) {
    let step = width.max(height).div_ceil(max_edge).max(1);
    let (ow, oh) = (width / step, height / step);
    let pixels = samples.as_chunks::<3>().0;
    let stride = width as usize;
    let mut rgb = Vec::with_capacity((ow * oh * 3) as usize);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0.0f64; 3];
            let mut count = 0.0f64;
            for dy in 0..step {
                for dx in 0..step {
                    let index = (oy * step + dy) as usize * stride + (ox * step + dx) as usize;
                    if let Some(pixel) = pixels.get(index) {
                        let [r, g, b] = *pixel;
                        sum[0] += f64::from(r);
                        sum[1] += f64::from(g);
                        sum[2] += f64::from(b);
                        count += 1.0;
                    }
                }
            }
            let count = count.max(1.0);
            for &channel in &sum {
                rgb.push(quant8((channel / count / 65535.0) as f32));
            }
        }
    }
    (ow, oh, rgb)
}

/// 8-bit per-pixel luminance from a decoded 16-bit PNG: the RGB mean through
/// the evidence quantizer.
#[expect(clippy::cast_possible_truncation)]
// Evidence-only summary: the f64 mean narrowed to f32 loses ~1e-7 relative,
// far below the 1/255 quantizer step.
fn luminance8(samples: &[u16]) -> Vec<u8> {
    samples
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| {
            let [r, g, b] = *pixel;
            quant8(((f64::from(r) + f64::from(g) + f64::from(b)) / 3.0 / 65535.0) as f32)
        })
        .collect()
}

/// Reads one just-written demo PNG back for its summary numbers and
/// evidence thumbnail (the demo renders through `develop_probe::run`, which
/// owns its frames; the PNG is the shared contract).
fn summarize_written(
    report: &mut BlendReport,
    evidence_dir: Option<&PathBuf>,
    name: &str,
    path: &std::path::Path,
    baseline: &mut Option<Vec<u8>>,
    half: &mut Option<Vec<u8>>,
    mode_label: Option<&str>,
) -> Result<(), Error> {
    let image = crate::cmp::read_png(path)
        .map_err(|err| Error(format!("blend-demo: read back failed: {err}")))?;
    let lum = luminance8(&image.samples);
    let mut mean = 0.0f64;
    let mut count = 0.0f64;
    for &value in &lum {
        mean += f64::from(value);
        count += 1.0;
    }
    mean /= count.max(1.0);
    let mad = baseline.as_ref().map_or(0.0, |base: &Vec<u8>| {
        lum.iter()
            .zip(base.iter())
            .map(|(&v, &r)| f64::from(v.abs_diff(r)))
            .sum::<f64>()
            / count.max(1.0)
    });
    match mode_label {
        Some(label) => {
            let mad_half = half.as_ref().map_or(0.0, |base: &Vec<u8>| {
                lum.iter()
                    .zip(base.iter())
                    .map(|(&v, &r)| f64::from(v.abs_diff(r)))
                    .sum::<f64>()
                    / count.max(1.0)
            });
            println!(
                "blend-demo: mode {label} {}x{} mean={mean:.2} mad_vs_0={mad:.3} mad_vs_50={mad_half:.3}",
                image.width, image.height,
            );
        }
        None => println!(
            "blend-demo: variant {name} {}x{} mean={mean:.2} mad_vs_0={mad:.3}",
            image.width, image.height,
        ),
    }
    if name == "0" {
        *baseline = Some(lum);
    } else if name == "50" {
        *half = Some(lum);
    }
    if let Some(dir) = evidence_dir {
        let (tw, th, thumb) = thumbnail_rgb8(image.width, image.height, &image.samples, THUMB_EDGE);
        let thumb_path = dir.join(format!("blend_{name}_thumb.png"));
        write_rgb8_png(&thumb_path, tw, th, &thumb)?;
        report.evidence.push(thumb_path);
    }
    report
        .variants
        .push((name.to_owned(), image.width, image.height));
    report.files.push(path.to_path_buf());
    Ok(())
}

/// One probe leg through the shared `run()` entry: the exposure stage with
/// this blend list (`None` exposure renders the chain without the node).
fn render_probe(
    req: &BlendRequest,
    name: &str,
    exposure: Option<f32>,
    blends: Vec<(String, f64, lightamer_blend::BlendMode)>,
) -> Result<PathBuf, Error> {
    let path = req.out_dir.join(format!("blend_{name}.png"));
    develop_probe::run(&develop_probe::ProbeRequest {
        input: req.input.clone(),
        out: path.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure,
        blends,
        mask: None,
    })?;
    Ok(path)
}

/// The engine exporting with the exposure instance disabled (the
/// passthrough side of the pair). The instance still carries uniform blend
/// settings, so the passthrough shows `sort_chain_for` skipping a disabled
/// node rather than an absent one.
fn render_engine_disabled(input: &std::path::Path) -> Result<lightamer_raster::Frame, Error> {
    use lightamer_engine::Engine;
    let photo = input.to_string_lossy().into_owned();
    let mut engine = Engine::open_draft([photo.clone()]);
    engine.set_input_source(Arc::new(RawFileSource::new()));
    engine.set_module_source(Arc::new(|id: &str| {
        lightamer_registry::lookup_implemented(id)
    }));
    let patch = develop_probe::exposure_params(1.0);
    engine
        .execute(
            "develop.set",
            &serde_json::json!({"ids": [photo], "module": "exposure", "multi": 0,
                                 "enabled": false, "blend": {"opacity": 50.0},
                                 "patch": patch}),
        )
        .map_err(|err| Error(format!("blend-demo: engine set failed: {err}")))?;
    let ret = engine
        .execute(
            "render.request",
            &serde_json::json!({"photo": photo, "kind": "export"}),
        )
        .map_err(|err| Error(format!("blend-demo: engine request failed: {err}")))?;
    let job = ret
        .get("job")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| Error("blend-demo: engine returned no job".to_owned()))?;
    loop {
        engine.collect();
        if engine
            .job(job)
            .is_some_and(|info| info.status.is_terminal())
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let image = engine
        .rendered_image(&photo, lightamer_engine::RenderKind::Export)
        .ok_or_else(|| Error("blend-demo: engine rendered no pixels".to_owned()))?;
    let (width, height) = (image.width, image.height);
    lightamer_raster::Frame::from_parts(
        image.to_vec(),
        lightamer_raster::FrameExtent::new(0, 0, width, height),
        lightamer_raster::PixelFormat::RgbaF32Premul,
    )
    .map_err(|err| Error(format!("blend-demo: reframe failed: {err}")))
}

/// Runs the demo: three opacity frames, two mode frames, plus the passthrough
/// pair, each printed with its numeric summary.
///
/// # Errors
///
/// Decode, chain-commit, render, PNG-write, evidence, or engine failures.
pub fn run(req: &BlendRequest) -> Result<BlendReport, Error> {
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("blend-demo: cannot create out dir: {err}")))?;
    if let Some(dir) = &req.evidence_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| Error(format!("blend-demo: cannot create evidence dir: {err}")))?;
    }
    let mut report = BlendReport {
        variants: Vec::with_capacity(7),
        files: Vec::with_capacity(7),
        evidence: Vec::new(),
    };
    let mut baseline: Option<Vec<u8>> = None;
    let mut half: Option<Vec<u8>> = None;
    // The three opacity legs all ride the shared `run()` entry: the demo
    // only names the module and opacity per leg, never assembles nodes.
    for (name, opacity) in [("0", 0.0), ("50", 50.0), ("100", 100.0)] {
        let path = render_probe(
            req,
            name,
            Some(1.0),
            vec![(
                "exposure".to_owned(),
                opacity,
                lightamer_blend::BlendMode::Normal2,
            )],
        )?;
        summarize_written(
            &mut report,
            req.evidence_dir.as_ref(),
            name,
            &path,
            &mut baseline,
            &mut half,
            None,
        )?;
    }
    // The before/after pair: the same exposure stage at 50% through the
    // multiply and screen operators, printed against `blend_50` (normal @50).
    for (label, mode) in [
        ("multiply", lightamer_blend::BlendMode::Multiply),
        ("screen", lightamer_blend::BlendMode::Screen),
    ] {
        let name = format!("mode_{label}");
        let path = render_probe(
            req,
            &name,
            Some(1.0),
            vec![("exposure".to_owned(), 50.0, mode)],
        )?;
        summarize_written(
            &mut report,
            req.evidence_dir.as_ref(),
            &name,
            &path,
            &mut baseline,
            &mut half,
            Some(label),
        )?;
    }
    let absent_path = render_probe(req, "passthrough_absent", None, Vec::new())?;
    summarize_written(
        &mut report,
        req.evidence_dir.as_ref(),
        "passthrough_absent",
        &absent_path,
        &mut baseline,
        &mut half,
        None,
    )?;
    let disabled = render_engine_disabled(&req.input)?;
    let disabled_path = req.out_dir.join("blend_passthrough_disabled.png");
    develop_probe::write_rgb16_png(&disabled_path, &disabled)?;
    if let Some(dir) = &req.evidence_dir {
        let image = crate::cmp::read_png(&disabled_path)
            .map_err(|err| Error(format!("blend-demo: read back failed: {err}")))?;
        let (tw, th, thumb) = thumbnail_rgb8(image.width, image.height, &image.samples, THUMB_EDGE);
        let thumb_path = dir.join("blend_passthrough_disabled_thumb.png");
        write_rgb8_png(&thumb_path, tw, th, &thumb)?;
        report.evidence.push(thumb_path);
    }
    report.variants.push((
        "passthrough_disabled".to_owned(),
        disabled.extent().width,
        disabled.extent().height,
    ));
    report.files.push(disabled_path.clone());
    if std::fs::read(&disabled_path)
        .map_err(|err| Error(format!("blend-demo: read failed: {err}")))?
        != std::fs::read(&absent_path)
            .map_err(|err| Error(format!("blend-demo: read failed: {err}")))?
    {
        return Err(Error(
            "blend-demo: passthrough pair differs (disabled != absent)".to_owned(),
        ));
    }
    println!("blend-demo: passthrough disabled == absent (byte-identical)");
    Ok(report)
}
