// SPDX-License-Identifier: GPL-3.0-or-later
//! `blend-demo`: B14-0b uniform-opacity evidence on a CC0 RAW.
//!
//! Renders the develop-probe export chain with `exposure` (+1 EV) at three
//! opacities (0/50/100) plus a passthrough pair: the engine exporting with
//! the exposure instance disabled, and the probe chain without the exposure
//! node. The pair must be byte-identical (disabled == absent: upstream's
//! DISABLED short-circuit, our `sort_chain_for` skip). Each variant prints
//! one numeric summary line (dimensions, 8-bit luminance mean, and the mean
//! absolute difference against the 0% frame): the numbers are the review
//! surface, no image is ever read.

use std::path::PathBuf;
use std::sync::Arc;

use lightamer_decode::decode_file;
use lightamer_pipeline::PipeKind;

use crate::develop_probe::{self, render_chain};
use crate::raw_input::RawFileSource;
use crate::util::Error;

/// One `blend-demo` request.
pub struct BlendRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the five PNGs (created).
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

/// Box-filter downsample to a `<= max_edge` long side, 8-bit RGB.
#[expect(clippy::cast_possible_truncation)]
// The box mean is f64 over 0..=1 channels; narrowing it back to f32 loses
// ~1e-7 relative, far below the 1/255 evidence-quantizer step.
fn thumbnail_rgb8(frame: &lightamer_raster::Frame, max_edge: u32) -> (u32, u32, Vec<u8>) {
    let extent = frame.extent();
    let (width, height) = (extent.width, extent.height);
    let step = width.max(height).div_ceil(max_edge).max(1);
    let (ow, oh) = (width / step, height / step);
    let pixels = frame.as_slice().as_chunks::<4>().0;
    let stride = width as usize;
    let mut rgb = Vec::with_capacity((ow * oh * 3) as usize);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0.0f64; 3];
            let mut count = 0u32;
            for dy in 0..step {
                for dx in 0..step {
                    let index = (oy * step + dy) as usize * stride + (ox * step + dx) as usize;
                    if let Some(pixel) = pixels.get(index) {
                        let [r, g, b, _] = *pixel;
                        sum[0] += f64::from(r);
                        sum[1] += f64::from(g);
                        sum[2] += f64::from(b);
                        count += 1;
                    }
                }
            }
            let count = f64::from(count.max(1));
            for &channel in &sum {
                rgb.push(quant8((channel / count) as f32));
            }
        }
    }
    (ow, oh, rgb)
}

/// 8-bit per-pixel luminance: the RGB mean through the evidence quantizer.
fn luminance8(frame: &lightamer_raster::Frame) -> Vec<u8> {
    frame
        .as_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            let [r, g, b, _] = *pixel;
            quant8((r + g + b) / 3.0)
        })
        .collect()
}

/// Renders one probe frame: the exposure stage at this opacity (`None`
/// renders the chain without the exposure node at all).
fn render_probe(
    image: &lightamer_iop_traits::ImageInfo,
    input: &lightamer_raster::Frame,
    base: lightamer_geom::Roi,
    opacity: Option<f64>,
) -> Result<lightamer_raster::Frame, Error> {
    let mut nodes = develop_probe::chain(
        image,
        false,
        false,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(1.0),
    );
    match opacity {
        Some(opacity) => {
            develop_probe::apply_blends(&mut nodes, &[("exposure".to_owned(), opacity)])?;
        }
        None => nodes.retain(|node| node.id != "exposure"),
    }
    let final_out = lightamer_pipeline::final_frame_for(
        &develop_probe::lookup,
        &nodes,
        image,
        PipeKind::Export,
        &base,
    )
    .map_err(|err| Error(format!("blend-demo: final frame failed: {err}")))?;
    Ok(render_chain(image, input, &nodes, final_out, "blend-demo")?.frame)
}

/// The engine exporting with the exposure instance disabled (the
/// passthrough side of the pair).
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
                                 "enabled": false, "patch": patch}),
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

/// Runs the demo: three opacity frames plus the passthrough pair, each
/// printed with its numeric summary.
///
/// # Errors
///
/// Decode, chain-commit, render, PNG-write, evidence, or engine failures.
pub fn run(req: &BlendRequest) -> Result<BlendReport, Error> {
    let decoded = decode_file(&req.input)
        .map_err(|err| Error(format!("blend-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("blend-demo: pipe input failed: {err}")))?;
    let base = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("blend-demo: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("blend-demo: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("blend-demo: bad output region: {err}")))?;
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("blend-demo: cannot create out dir: {err}")))?;
    if let Some(dir) = &req.evidence_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| Error(format!("blend-demo: cannot create evidence dir: {err}")))?;
    }
    let mut report = BlendReport {
        variants: Vec::with_capacity(5),
        files: Vec::with_capacity(5),
        evidence: Vec::new(),
    };
    let mut write_frame = |name: &str, frame: &lightamer_raster::Frame| -> Result<(), Error> {
        let path = req.out_dir.join(format!("blend_{name}.png"));
        develop_probe::write_rgb16_png(&path, frame)?;
        if let Some(dir) = &req.evidence_dir {
            let (tw, th, thumb) = thumbnail_rgb8(frame, THUMB_EDGE);
            let thumb_path = dir.join(format!("blend_{name}_thumb.png"));
            write_rgb8_png(&thumb_path, tw, th, &thumb)?;
            report.evidence.push(thumb_path);
        }
        let extent = frame.extent();
        report
            .variants
            .push((name.to_owned(), extent.width, extent.height));
        report.files.push(path);
        Ok(())
    };
    let mut zero_lum: Option<Vec<u8>> = None;
    for (name, opacity) in [("0", 0.0), ("50", 50.0), ("100", 100.0)] {
        let frame = render_probe(&image, &input, base, Some(opacity))?;
        let lum = luminance8(&frame);
        let mut mean = 0.0f64;
        let mut count = 0.0f64;
        for &value in &lum {
            mean += f64::from(value);
            count += 1.0;
        }
        mean /= count.max(1.0);
        let mad = zero_lum.as_ref().map_or(0.0, |base: &Vec<u8>| {
            lum.iter()
                .zip(base.iter())
                .map(|(&v, &r)| f64::from(v.abs_diff(r)))
                .sum::<f64>()
                / count.max(1.0)
        });
        println!(
            "blend-demo: variant {name} {}x{} mean={mean:.2} mad_vs_0={mad:.3}",
            frame.extent().width,
            frame.extent().height,
        );
        if name == "0" {
            zero_lum = Some(lum);
        }
        write_frame(name, &frame)?;
    }
    let disabled = render_engine_disabled(&req.input)?;
    let absent = render_probe(&image, &input, base, None)?;
    write_frame("passthrough_disabled", &disabled)?;
    write_frame("passthrough_absent", &absent)?;
    let disabled_path = req.out_dir.join("blend_passthrough_disabled.png");
    let absent_path = req.out_dir.join("blend_passthrough_absent.png");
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
