// SPDX-License-Identifier: GPL-3.0-or-later
//! `curve-demo`: B11-5 curve before/after evidence on a CC0 RAW.
//!
//! Renders the develop-probe export chain (gamma on, so display-encoded)
//! plus the three curve modules in five fixed variants — the untouched
//! frame, one curve module on each, and all three at once — and writes
//! five 16-bit RGB PNGs. Two runs are byte-identical (no timestamps, no
//! metadata). The evidence PNGs (one 800 px thumbnail per variant) are
//! 8-bit so the wave evidence stays small; the full frames never leave
//! the output directory.
//!
//! Each variant prints one numeric summary line (dimensions, 8-bit
//! luminance mean and quantiles, near-black/near-white ratios, and the
//! mean absolute difference against `original`): the numbers are the
//! review surface, no image is ever read.

use std::path::PathBuf;

use lightamer_decode::decode_file;
use lightamer_pipeline::PipeKind;

use crate::develop_probe::{self, render_chain};
use crate::util::Error;
use crate::xmp::{RgbCurveParams, RgbLevelsParams, ToneCurveParams};

/// One `curve-demo` request.
pub struct CurveRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the five PNGs (created).
    pub out_dir: PathBuf,
    /// Optional directory for the 8-bit evidence PNGs (created).
    pub evidence_dir: Option<PathBuf>,
}

/// What one run wrote, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct CurveReport {
    /// Per-variant `(name, width, height)` in render order.
    pub variants: Vec<(String, u32, u32)>,
    /// Written full frames in the same order.
    pub files: Vec<PathBuf>,
    /// Written evidence files (empty without `evidence_dir`).
    pub evidence: Vec<PathBuf>,
}

/// One variant: `(stem, rgbcurve, rgblevels, tonecurve)`.
struct Variant {
    name: &'static str,
    rgbcurve: Option<RgbCurveParams>,
    rgblevels: Option<RgbLevelsParams>,
    tonecurve: Option<ToneCurveParams>,
}

/// `tonecurve` with a visible L-curve, RGB-linked, default preservation,
/// a/b identity (the `curves_chain_gate` RGB-linked arm, verbatim values).
fn tonecurve_l() -> ToneCurveParams {
    let mut params = ToneCurveParams::defaults();
    params.nodes[0][0] = [0.0, 0.0];
    params.nodes[0][1] = [0.35, 0.28];
    params.nodes[0][2] = [0.7, 0.72];
    params.nodes[0][3] = [1.0, 1.0];
    params.num[0] = 4;
    params.types = [2, 2, 2];
    params.autoscale = 3;
    params.unbound = 1;
    params.preserve = 3;
    params
}

/// The five fixed variants: untouched, one curve module each, all three.
fn variants() -> [Variant; 5] {
    [
        Variant {
            name: "original",
            rgbcurve: None,
            rgblevels: None,
            tonecurve: None,
        },
        Variant {
            name: "rgbcurve",
            rgbcurve: Some(RgbCurveParams::s_curve_sample()),
            rgblevels: None,
            tonecurve: None,
        },
        Variant {
            name: "rgblevels",
            rgbcurve: None,
            rgblevels: Some(RgbLevelsParams {
                autoscale: 0,
                preserve: 1,
                levels: [[0.0, 0.47, 0.998], [0.0, 0.47, 0.998], [0.0, 0.47, 0.998]],
            }),
            tonecurve: None,
        },
        Variant {
            name: "tonecurve",
            rgbcurve: None,
            rgblevels: None,
            tonecurve: Some(tonecurve_l()),
        },
        Variant {
            name: "chain",
            rgbcurve: Some(RgbCurveParams::s_curve_sample()),
            rgblevels: Some(RgbLevelsParams {
                autoscale: 0,
                preserve: 1,
                levels: [[0.0, 0.47, 0.998], [0.0, 0.47, 0.998], [0.0, 0.47, 0.998]],
            }),
            tonecurve: Some(tonecurve_l()),
        },
    ]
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
        .map_err(|err| Error(format!("curve-demo: png: {err}")))?;
    png.write_image_data(rgb)
        .map_err(|err| Error(format!("curve-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("curve-demo: png: {err}")))?;
    Ok(())
}

/// Box-filter downsample to a `<= max_edge` long side, 8-bit RGB. The
/// integer factor keeps it dependency-free and deterministic.
#[expect(clippy::cast_possible_truncation)]
// The box mean is f64 over 0..=1 channels; narrowing it back to f32 loses
// ~1e-7 relative, far below the 1/255 evidence-quantizer step quant8 applies
// next, so the rounding is unobservable downstream.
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

/// Quantile bins (percent) printed per variant, in order.
const QUANTILES: [u64; 7] = [1, 5, 25, 50, 75, 95, 99];

/// First bin whose cumulative count reaches `ceil(percent * n / 100)`.
fn quantile_of(hist: &[u64; 256], percent: u64, n: u64) -> u8 {
    let need = percent.saturating_mul(n).div_ceil(100).max(1);
    let mut cumulative = 0u64;
    for (bin, &count) in hist.iter().enumerate() {
        cumulative = cumulative.saturating_add(count);
        if cumulative >= need {
            return u8::try_from(bin).unwrap_or(0xff);
        }
    }
    0xff
}

/// The printed per-variant numbers: 8-bit luminance mean, quantiles,
/// near-black/near-white ratios, and the mean absolute difference against
/// the `original` luminance plane (8-bit units; zero for `original`).
struct Summary {
    width: u32,
    height: u32,
    mean: f64,
    quantiles: [u8; 7],
    near_black: f64,
    near_white: f64,
    mad: f64,
}

fn summarize(frame: &lightamer_raster::Frame, baseline: Option<&[u8]>) -> Summary {
    let lum = luminance8(frame);
    let extent = frame.extent();
    let mut hist = [0u64; 256];
    let mut sum = 0.0f64;
    let mut count = 0.0f64;
    let mut black = 0.0f64;
    let mut white = 0.0f64;
    for &value in &lum {
        if let Some(slot) = hist.get_mut(usize::from(value)) {
            *slot = slot.saturating_add(1);
        }
        sum += f64::from(value);
        count += 1.0;
        if value == 0 {
            black += 1.0;
        }
        if value == 0xff {
            white += 1.0;
        }
    }
    let n = lum.len() as u64;
    let mut quantiles = [0u8; 7];
    for (slot, &percent) in quantiles.iter_mut().zip(QUANTILES.iter()) {
        *slot = quantile_of(&hist, percent, n);
    }
    let mad = baseline.map_or(0.0, |base: &[u8]| {
        let mut total = 0.0f64;
        for (&value, &reference) in lum.iter().zip(base.iter()) {
            total += f64::from(value.abs_diff(reference));
        }
        total / count.max(1.0)
    });
    Summary {
        width: extent.width,
        height: extent.height,
        mean: sum / count.max(1.0),
        quantiles,
        near_black: black / count.max(1.0),
        near_white: white / count.max(1.0),
        mad,
    }
}

/// Writes one variant's evidence thumbnail (8-bit, `<= THUMB_EDGE` long edge).
fn write_evidence(
    dir: &std::path::Path,
    name: &str,
    frame: &lightamer_raster::Frame,
    written: &mut Vec<PathBuf>,
) -> Result<(), Error> {
    let (tw, th, thumb) = thumbnail_rgb8(frame, THUMB_EDGE);
    let thumb_path = dir.join(format!("curve_{name}_thumb.png"));
    write_rgb8_png(&thumb_path, tw, th, &thumb)?;
    written.push(thumb_path);
    Ok(())
}

/// Long edge of the evidence thumbnails: 800 px keeps five noisy 22 MP
/// frames under the 5 MB evidence budget (1600 px would cost ~8 MB alone).
const THUMB_EDGE: u32 = 800;

/// Runs the demo and prints its one-line-per-variant summary.
///
/// # Errors
///
/// Decode, chain-commit, render, PNG-write, or evidence-crop failures.
pub fn run(req: &CurveRequest) -> Result<CurveReport, Error> {
    let decoded = decode_file(&req.input)
        .map_err(|err| Error(format!("curve-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("curve-demo: pipe input failed: {err}")))?;
    let base = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("curve-demo: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("curve-demo: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("curve-demo: bad output region: {err}")))?;
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("curve-demo: cannot create out dir: {err}")))?;
    if let Some(dir) = &req.evidence_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| Error(format!("curve-demo: cannot create evidence dir: {err}")))?;
    }
    let mut report = CurveReport {
        variants: Vec::with_capacity(5),
        files: Vec::with_capacity(5),
        evidence: Vec::new(),
    };
    let mut baseline: Option<Vec<u8>> = None;
    for variant in variants() {
        let nodes = develop_probe::chain(
            &image,
            false,
            true,
            None,
            None,
            None,
            variant.rgbcurve.as_ref(),
            variant.rgblevels.as_ref(),
            variant.tonecurve.as_ref(),
            None,
        );
        let final_out = lightamer_pipeline::final_frame_for(
            &develop_probe::lookup,
            &nodes,
            &image,
            PipeKind::Export,
            &base,
        )
        .map_err(|err| Error(format!("curve-demo: final frame failed: {err}")))?;
        let out = render_chain(&image, &input, &nodes, final_out, "curve-demo")?;
        let path = req.out_dir.join(format!("curve_{}.png", variant.name));
        develop_probe::write_rgb16_png(&path, &out.frame)?;
        let summary = summarize(&out.frame, baseline.as_deref());
        let [p1, p5, p25, p50, p75, p95, p99] = summary.quantiles;
        println!(
            "curve-demo: variant {} {}x{} mean={:.2} p1={p1} p5={p5} p25={p25} p50={p50} p75={p75} p95={p95} p99={p99} near0={:.6} near255={:.6} mad_vs_original={:.3}",
            variant.name,
            summary.width,
            summary.height,
            summary.mean,
            summary.near_black,
            summary.near_white,
            summary.mad,
        );
        if variant.name == "original" {
            baseline = Some(luminance8(&out.frame));
        }
        if let Some(dir) = &req.evidence_dir {
            write_evidence(dir, variant.name, &out.frame, &mut report.evidence)?;
        }
        report
            .variants
            .push((variant.name.to_owned(), summary.width, summary.height));
        report.files.push(path);
    }
    Ok(report)
}
