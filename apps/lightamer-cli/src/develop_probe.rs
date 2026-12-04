// SPDX-License-Identifier: GPL-3.0-or-later
//! `develop-probe`: the six-module export chain (rawprepare -> temperature
//! -> highlights -> demosaic -> colorin -> RGB/Lab -> colorout, optionally
//! `gamma`), rendered from a real RAW and written as a 16-bit RGB PNG.
//!
//! Developer tool for the oracle tolerance gate: the same decode the pipe
//! gets, the same quantization upstream's imageio uses
//! (`src/imageio/imageio.c:1446`), and a deterministic file (no timestamp,
//! no metadata), so two runs compare byte for byte.

use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use lightamer_decode::decode_file;
use lightamer_iop_traits::{ImageInfo, PipeKind};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::Frame;
use serde_json::{Map, Value};

use crate::util::{self, Error};

/// `map_err` hands the encoder error by value; it is only formatted.
#[expect(clippy::needless_pass_by_value)]
fn png_error(err: png::EncodingError) -> Error {
    Error(format!("develop-probe: png: {err}"))
}

/// One `develop-probe` request.
pub struct ProbeRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination 16-bit RGB PNG.
    pub out: PathBuf,
    /// Append the `gamma` stage after `colorout`.
    pub with_gamma: bool,
}

/// What one probe printed, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct ProbeReport {
    /// Output width.
    pub width: u32,
    /// Output height.
    pub height: u32,
    /// Total wall time in milliseconds.
    pub total_ms: f64,
    /// Per-node `(id, process_calls, millis)` in chain order.
    pub nodes: Vec<(String, u32, f64)>,
}

fn lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

/// Upstream's `dt_iop_temperature` defaults for a RAW: the module's own
/// per-image defaults hook, first (and only) instance. Non-RAW captures
/// read empty params.
pub(crate) fn temperature_params(image: &ImageInfo) -> Map<String, Value> {
    let module = lightamer_iop_color::modules::temperature::create();
    lightamer_iop_traits::IopModule::image_defaults(module.as_ref(), image, true).params
}

fn node(id: &str, params: Map<String, Value>) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params,
    }
}

/// The forced export chain: rawprepare, temperature, highlights, demosaic,
/// colorin, colorout (+ gamma). Defaults carry upstream's chain defaults
/// (highlights opposed, demosaic RCD, colorin enhanced matrix / linear
/// Rec2020, colorout sRGB); temperature gets the as-shot coefficients.
fn chain(image: &ImageInfo, with_gamma: bool) -> Vec<PipeNode> {
    let mut nodes = vec![
        node("rawprepare", Map::new()),
        node("temperature", temperature_params(image)),
        node("highlights", Map::new()),
        node("demosaic", Map::new()),
        node("colorin", Map::new()),
        node("colorout", Map::new()),
    ];
    if with_gamma {
        nodes.push(node("gamma", Map::new()));
    }
    nodes
}

/// Upstream's 16-bit export quantization (`src/imageio/imageio.c:1446`):
/// `(v * 65535).clamp(0, 65535).round()`. NaN lands on 0 through the
/// saturating cast.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
// The clamp bounds the value to 0..=65535 and rounding makes it integral,
// so the saturating cast is exact (NaN lands on 0).
pub fn quantize(v: f32) -> u16 {
    (v * 65535.0_f32).clamp(0.0, 65535.0).round() as u16
}

/// Writes the first three channels of `frame` as a 16-bit RGB PNG.
///
/// # Errors
///
/// The filesystem or PNG encoder error.
pub fn write_rgb16_png(path: &Path, frame: &Frame) -> Result<(), Error> {
    let extent = frame.extent();
    let file = std::fs::File::create(path).map_err(|err| util::io_error(path, err))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, extent.width, extent.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Sixteen);
    // No timestamp/metadata chunks: the bytes depend on pixels alone.
    let mut png = encoder.write_header().map_err(png_error)?;
    // Three 16-bit samples per pixel: len / 4 pixels, 6 bytes each.
    let mut raw = Vec::with_capacity(frame.as_slice().len() / 4 * 6);
    for pixel in frame.as_slice().as_chunks::<4>().0 {
        for sample in pixel.iter().take(3) {
            raw.extend_from_slice(&quantize(*sample).to_be_bytes());
        }
    }
    png.write_image_data(&raw).map_err(png_error)?;
    png.finish().map_err(png_error)?;
    writer.flush().map_err(|err| util::io_error(path, err))?;
    Ok(())
}

/// Runs the probe and prints its one-line-per-fact summary.
///
/// # Errors
///
/// Decode, chain-commit, render, or PNG-write failures.
pub fn run(req: &ProbeRequest) -> Result<ProbeReport, Error> {
    let started = Instant::now();
    let decoded = decode_file(&req.input)
        .map_err(|err| Error(format!("develop-probe: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("develop-probe: pipe input failed: {err}")))?;
    let nodes = chain(&image, req.with_gamma);
    let mut pipe = Pipe::new(PipeKind::Export)
        .map_err(|err| Error(format!("develop-probe: cannot size the export pipe: {err}")))?;
    let cancel = || false;
    let final_out = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("develop-probe: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("develop-probe: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("develop-probe: bad output region: {err}")))?;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let rendered = pipe
        .render(&request)
        .map_err(|err| Error(format!("develop-probe: render failed: {err}")))?;
    write_rgb16_png(&req.out, rendered.frame())?;
    let report = ProbeReport {
        width: rendered.frame().extent().width,
        height: rendered.frame().extent().height,
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        nodes: pipe
            .last_trace()
            .iter()
            .map(|node| (node.id.clone(), node.process_calls, node.millis))
            .collect(),
    };
    println!(
        "develop-probe: out={} {}x{} 16-bit rgb",
        req.out.display(),
        report.width,
        report.height
    );
    for (id, calls, millis) in &report.nodes {
        println!("develop-probe: node {id}: {}x, {:.1} ms", calls, millis);
    }
    println!("develop-probe: total {:.1} ms", report.total_ms);
    Ok(report)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{quantize, write_rgb16_png};
    use lightamer_raster::{Frame, FrameExtent, PixelFormat};

    #[test]
    fn quantization_pins_the_upstream_formula() {
        assert_eq!(quantize(-1.0), 0);
        assert_eq!(quantize(0.0), 0);
        assert_eq!(quantize(0.5), 32768);
        assert_eq!(quantize(1.0), 65535);
        assert_eq!(quantize(2.0), 65535);
        assert_eq!(quantize(f32::NAN), 0);
        assert_eq!(quantize(0.25), 16384);
    }

    #[test]
    fn png_round_trip_is_16_bit_rgb_and_deterministic() {
        let pixels = [
            0.0f32,
            0.5,
            1.0,
            1.0, //
            0.25,
            f32::NAN,
            -1.0,
            0.0,
        ];
        let frame = Frame::from_parts(
            pixels.to_vec(),
            FrameExtent::new(0, 0, 2, 1),
            PixelFormat::RgbaF32Premul,
        )
        .expect("frame");
        let dir = crate::util::make_temp_dir("lightamer-cli-develop-probe").expect("temp dir");
        let a = dir.join("a.png");
        let b = dir.join("b.png");
        write_rgb16_png(&a, &frame).expect("write a");
        write_rgb16_png(&b, &frame).expect("write b");
        let bytes_a = std::fs::read(&a).expect("read a");
        let bytes_b = std::fs::read(&b).expect("read b");
        assert_eq!(bytes_a, bytes_b, "two runs write identical bytes");
        let image = crate::cmp::read_png(&a).expect("read png");
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.bit_depth, 16);
        assert_eq!(image.channels, 3);
        assert_eq!(image.samples, vec![0, 32768, 65535, 16384, 0, 0]);
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn temperature_params_match_the_hook_formula() {
        use lightamer_iop_traits::{CfaColor, CfaPattern, ColorSpace, ImageInfo, RawFacts};
        use serde_json::{Map, Value};
        let facts = RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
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
            p_height: 64,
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
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        // Pre-move inline formula, kept as the move oracle: any drift in
        // the hook body's arithmetic fails here before the pixels move.
        let coeffs = lightamer_iop_color::modules::temperature::default_coeffs(&facts);
        let normed = [
            coeffs[0] / coeffs[1],
            1.0,
            coeffs[2] / coeffs[1],
            coeffs[3] / coeffs[1],
        ];
        let fourth = if normed[3].is_finite() {
            normed[3]
        } else {
            1.0
        };
        let mut expected = Map::new();
        for (name, value) in [
            ("red", normed[0]),
            ("green", 1.0),
            ("blue", normed[2]),
            ("various", fourth),
        ] {
            #[expect(clippy::cast_possible_truncation)]
            let cell: Value = serde_json::json!({"type": "float", "value": value as f32});
            expected.insert(name.to_owned(), cell);
        }
        expected.insert(
            "preset".to_owned(),
            serde_json::json!({"type": "int", "value": 0}),
        );
        expected.insert(
            "late_correction".to_owned(),
            serde_json::json!({"type": "bool", "value": false}),
        );
        assert_eq!(super::temperature_params(&image), expected);
        let rgb = ImageInfo::new(8, 8, ColorSpace::Rgb);
        assert!(super::temperature_params(&rgb).is_empty());
    }
}
