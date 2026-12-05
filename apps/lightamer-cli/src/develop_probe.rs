// SPDX-License-Identifier: GPL-3.0-or-later
//! `develop-probe`: the six-module export chain (rawprepare -> temperature
//! -> highlights -> demosaic -> colorin -> RGB/Lab -> colorout, optionally
//! `gamma`, optionally `lens` between demosaic and colorin), rendered from
//! a real RAW and written as a 16-bit RGB PNG.
//!
//! Developer tool for the oracle tolerance gate: the same decode the pipe
//! gets, the same quantization upstream's imageio uses
//! (`src/imageio/imageio.c:1446`), and a deterministic file (no timestamp,
//! no metadata), so two runs compare byte for byte.

use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use lightamer_decode::decode_file;
use lightamer_iop_traits::{ImageInfo, PipeKind, PipeState, RenderNotice, Roi};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::{Frame, FrameExtent};
use serde_json::{Map, Value, json};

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
    /// Insert the `lens` stage between `demosaic` and `colorin`
    /// (unset leg: Lensfun auto-resolve from the decoded EXIF).
    pub with_lens: bool,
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
    /// Per-node `(id, notices)` in chain order (empty when every node
    /// rendered without substitutions).
    pub notices: Vec<(String, Vec<RenderNotice>)>,
}

pub(crate) fn lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_geom::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

/// Upstream's `dt_iop_temperature` defaults for a RAW: the module's own
/// per-image defaults hook, first (and only) instance. Non-RAW captures
/// read empty params.
pub(crate) fn temperature_params(image: &ImageInfo) -> Map<String, Value> {
    let module = lightamer_iop_color::modules::temperature::create();
    lightamer_iop_traits::IopModule::image_defaults(module.as_ref(), image, true).params
}

/// Zero-crop `rawprepare` params: the decoder hands the pipe a mosaic
/// already cropped to the active area, so the loader crop (which
/// `resolve_crop` would otherwise reread from `crop_x`/`crop_y`) is
/// already applied. Without this the plan asks for margin pixels outside
/// the mosaic on every cropped capture (all RAFs). Levels still resolve
/// from sensor facts; uncropped captures read the same zeros by default.
pub(crate) fn rawprepare_params() -> Map<String, Value> {
    Map::from_iter(
        ["left", "top", "right", "bottom"]
            .map(|side| (side.to_owned(), json!({"type": "int", "value": 0}))),
    )
}

/// Export pipe sized for the frame: the 16%-of-RAM quota fits 61 MP but
/// not 100 MP whole-frame nodes (demosaic in+out+scratch, lens in+out+tmp),
/// so the budget grows to four RGBA f32 planes when the quota falls short.
/// A cap, not an allocation; the gate's memory precheck still guards the run.
pub(crate) fn export_pipe(width: u32, height: u32) -> Result<Pipe, Error> {
    let total = lightamer_pipeline::kinds::system_physical_memory()
        .map_err(|err| Error(format!("develop-probe: cannot read memory: {err}")))?;
    let quota = lightamer_pipeline::kinds::quota_for(PipeKind::Export, total).memory_budget;
    let frame = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(16);
    let budget = quota.max(frame.saturating_mul(4));
    let floor = lightamer_pipeline::kinds::singlebuffer_floor(PipeKind::Export, total);
    Ok(Pipe::with_budget_and_floor(PipeKind::Export, budget, floor))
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
/// The `lens` leg never rides this single chain (it splits; see [`run`]).
pub(crate) fn chain(image: &ImageInfo, with_gamma: bool) -> Vec<PipeNode> {
    let mut nodes = run1_nodes(image);
    nodes.extend([
        node("demosaic", Map::new()),
        node("colorin", Map::new()),
        node("colorout", Map::new()),
    ]);
    if with_gamma {
        nodes.push(node("gamma", Map::new()));
    }
    nodes
}

/// Split run 1: rawprepare through highlights (mosaic in and out).
pub(crate) fn run1_nodes(image: &ImageInfo) -> Vec<PipeNode> {
    vec![
        node("rawprepare", rawprepare_params()),
        node("temperature", temperature_params(image)),
        node("highlights", Map::new()),
    ]
}

/// Split run 2: demosaic through colorout, with the unset `lens` leg between
/// demosaic and colorin (plus `gamma` when asked).
pub(crate) fn run2_nodes(with_gamma: bool) -> Vec<PipeNode> {
    let mut nodes = vec![
        node("demosaic", Map::new()),
        node("lens", lens_params()),
        node("colorin", Map::new()),
        node("colorout", Map::new()),
    ];
    if with_gamma {
        nodes.push(node("gamma", Map::new()));
    }
    nodes
}

/// Unset-leg `lens` params: Lensfun auto-resolve. The commit's unset leg
/// reads exactly these two cells; every other key falls back harmlessly.
pub(crate) fn lens_params() -> Map<String, Value> {
    Map::from_iter([
        ("method".to_owned(), json!({"type": "int", "value": 1})),
        (
            "has_been_set".to_owned(),
            json!({"type": "bool", "value": false}),
        ),
    ])
}

/// One rendered node's trace row (owned: the pipe drops with the run).
#[derive(Debug, Clone)]
pub(crate) struct ChainTrace {
    /// Module id.
    pub id: String,
    /// Whole-frame process calls.
    pub calls: u32,
    /// Milliseconds in process.
    pub millis: f64,
    /// Typed remarks this commit rendered with.
    pub notices: Vec<RenderNotice>,
}

/// One chain render: the frame plus the per-node trace.
pub(crate) struct ChainOutput {
    /// Rendered frame.
    pub frame: Frame,
    /// Per-node trace in chain order.
    pub trace: Vec<ChainTrace>,
    /// Chain state the render left (split chains carry it across).
    pub end: Option<PipeState>,
}

/// Renders `nodes` over `input` into `final_out` through a frame-sized
/// export pipe. `checked` keeps the geometry round-trip check (product
/// behavior); unchecked skips it for shrinking legs (see
/// [`Pipe::render_unchecked`]). `initial` carries the previous split run's
/// end state on unchecked runs ([`None`] starts pristine); checked runs
/// always start pristine.
///
/// # Errors
///
/// Pipe sizing, render, or (impossible here) cancel failures.
pub(crate) fn render_chain(
    image: &ImageInfo,
    input: &Frame,
    nodes: &[PipeNode],
    final_out: lightamer_geom::Roi,
    checked: bool,
    initial: Option<PipeState>,
    tag: &str,
) -> Result<ChainOutput, Error> {
    let mut pipe = export_pipe(image.width, image.height)?;
    let cancel = || false;
    let request = RenderRequest {
        nodes,
        lookup: &lookup,
        image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let rendered = if checked {
        pipe.render(&request)
    } else {
        pipe.render_unchecked(&request, initial)
    }
    .map_err(|err| Error(format!("{tag}: render failed: {err}")))?;
    let trace = pipe
        .last_trace()
        .iter()
        .map(|node| ChainTrace {
            id: node.id.clone(),
            calls: node.process_calls,
            millis: node.millis,
            notices: node.notices.clone(),
        })
        .collect();
    Ok(ChainOutput {
        frame: rendered.frame().clone(),
        trace,
        end: pipe.last_state().cloned(),
    })
}

/// Crops `src` to `rect` (exact subset, no resampling).
///
/// # Errors
///
/// The rect leaves the frame, or its arithmetic overflows.
pub(crate) fn crop_frame(src: &Frame, rect: FrameExtent) -> Result<Frame, Error> {
    let se = src.extent();
    if !se.contains(rect) {
        return Err(Error(format!("crop {rect:?} leaves frame {se:?}")));
    }
    let err = |what: &str| Error(format!("crop {what} overflows"));
    let ch = usize::try_from(src.format().channel_count()).map_err(|_| err("channels"))?;
    let sw = usize::try_from(se.width).map_err(|_| err("width"))?;
    let w = usize::try_from(rect.width).map_err(|_| err("width"))?;
    let h = usize::try_from(rect.height).map_err(|_| err("height"))?;
    let ox = usize::try_from(rect.x - se.x).map_err(|_| err("x"))?;
    let oy = usize::try_from(rect.y - se.y).map_err(|_| err("y"))?;
    let row_floats = sw.checked_mul(ch).ok_or_else(|| err("row"))?;
    let take_floats = w.checked_mul(ch).ok_or_else(|| err("take"))?;
    let skip_floats = ox.checked_mul(ch).ok_or_else(|| err("skip"))?;
    let mut buf = Vec::with_capacity(take_floats.checked_mul(h).ok_or_else(|| err("size"))?);
    for row in src.as_slice().chunks_exact(row_floats).skip(oy).take(h) {
        buf.extend(row.iter().skip(skip_floats).take(take_floats).copied());
    }
    Frame::from_parts(buf, rect, src.format())
        .map_err(|err| Error(format!("crop frame failed: {err}")))
}

/// The shrunk input the real `lens` leg needs for `full` (unset params):
/// commit the leg and map the frame through its `roi_in`.
///
/// # Errors
///
/// Undiscovered module, commit refusal, or a malformed region.
pub(crate) fn lens_shrunk_roi(
    image: &ImageInfo,
    full: lightamer_geom::Roi,
) -> Result<lightamer_geom::Roi, Error> {
    let module = lookup("lens").ok_or_else(|| Error("no lens module".into()))?;
    let mut state = PipeState::from_image(image);
    let data = module
        .commit(&lens_params(), image, &mut state, PipeKind::Export)
        .map_err(|err| Error(format!("lens commit failed: {err}")))?;
    let wire = Roi::new(full.x, full.y, full.width, full.height, full.scale);
    let shrunk = module.roi_in(&data, wire);
    lightamer_geom::Roi::new(
        shrunk.x,
        shrunk.y,
        shrunk.width,
        shrunk.height,
        shrunk.scale,
    )
    .map_err(|err| Error(format!("bad shrunk roi: {err}")))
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
    let final_out = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("develop-probe: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("develop-probe: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("develop-probe: bad output region: {err}")))?;
    // The lens leg splits the chain like the baseline runs it: run 1 covers
    // rawprepare through highlights full-frame (checked), then an exact
    // crop feeds run 2 (demosaic through colorout, unchecked for the
    // shrinker). Run 1's end state carries across (temperature applies, so
    // its published pair and scaled maxima ride along; cfa shift is
    // identity under the zero crop; work profiles stay inside run 2).
    let (frame, trace): (Frame, Vec<ChainTrace>) = if req.with_lens {
        let run1 = run1_nodes(&image);
        let out1 = render_chain(
            &image,
            &input,
            &run1,
            final_out,
            true,
            None,
            "develop-probe",
        )?;
        let shrunk = lens_shrunk_roi(&image, final_out)?;
        let sub = FrameExtent::new(
            shrunk.x,
            shrunk.y,
            u32::try_from(shrunk.width).map_err(|_| Error("develop-probe: roi width".into()))?,
            u32::try_from(shrunk.height).map_err(|_| Error("develop-probe: roi height".into()))?,
        );
        let input2 = crop_frame(&out1.frame, sub)?;
        let run2 = run2_nodes(req.with_gamma);
        let out2 = render_chain(
            &image,
            &input2,
            &run2,
            final_out,
            false,
            out1.end,
            "develop-probe",
        )?;
        let mut trace = out1.trace;
        trace.extend(out2.trace);
        (out2.frame, trace)
    } else {
        let nodes = chain(&image, req.with_gamma);
        let out = render_chain(
            &image,
            &input,
            &nodes,
            final_out,
            true,
            None,
            "develop-probe",
        )?;
        (out.frame, out.trace)
    };
    write_rgb16_png(&req.out, &frame)?;
    let report = ProbeReport {
        width: frame.extent().width,
        height: frame.extent().height,
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        nodes: trace
            .iter()
            .map(|node| (node.id.clone(), node.calls, node.millis))
            .collect(),
        notices: trace
            .iter()
            .map(|node| (node.id.clone(), node.notices.clone()))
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
    for (id, notices) in &report.notices {
        for notice in notices {
            println!("develop-probe: node {id}: notice {notice:?}");
        }
    }
    println!("develop-probe: total {:.1} ms", report.total_ms);
    Ok(report)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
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

    fn ids(nodes: &[lightamer_pipeline::PipeNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn split_node_tables_carry_lens_between_demosaic_and_colorin() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo};
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        assert_eq!(
            ids(&super::run1_nodes(&image)),
            ["rawprepare", "temperature", "highlights"]
        );
        assert_eq!(
            ids(&super::run2_nodes(false)),
            ["demosaic", "lens", "colorin", "colorout"]
        );
        assert_eq!(
            ids(&super::run2_nodes(true)),
            ["demosaic", "lens", "colorin", "colorout", "gamma"]
        );
        assert_eq!(
            ids(&super::chain(&image, true)),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "colorout",
                "gamma"
            ]
        );
    }

    #[test]
    fn crop_frame_copies_exact_rect() {
        let mut src =
            Frame::alloc(FrameExtent::new(0, 0, 4, 4), PixelFormat::RgbaF32Premul).unwrap();
        for (i, slot) in src.as_mut_slice().iter_mut().enumerate() {
            *slot = i as f32;
        }
        let out = super::crop_frame(&src, FrameExtent::new(1, 1, 2, 2)).unwrap();
        assert_eq!(out.extent(), FrameExtent::new(1, 1, 2, 2));
        assert_eq!(out.format(), PixelFormat::RgbaF32Premul);
        // Rows 1..3, cols 1..3 of the 4x4 RGBA pattern.
        let mut want = Vec::new();
        for r in 1..3 {
            for c in 1..3 {
                for k in 0..4 {
                    want.push((r * 16 + c * 4 + k) as f32);
                }
            }
        }
        assert_eq!(out.as_slice(), want.as_slice());
        assert!(super::crop_frame(&src, FrameExtent::new(3, 3, 2, 2)).is_err());
    }

    #[test]
    fn split_matches_single_with_state_carry() {
        use lightamer_iop_traits::{CfaColor, CfaPattern, ColorSpace, ImageInfo, RawFacts};
        // Bayer capture with non-unity white balance: temperature applies
        // and scales the maxima, so a dropped carry changes demosaic output.
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
            wb: [2.0, 1.0, 1.6, 1.0],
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
            iso: 100.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        });
        let mut input = Frame::alloc(FrameExtent::new(0, 0, 64, 64), PixelFormat::MonoF32).unwrap();
        for (i, slot) in input.as_mut_slice().iter_mut().enumerate() {
            let r = i / 64;
            let c = i % 64;
            let stripe = if (r + c) % 8 < 4 { 0.2 } else { 0.8 };
            *slot = stripe + (r as f32 / 64.0) * 0.1;
        }
        let full = lightamer_geom::Roi::new(0, 0, 64, 64, 1.0).unwrap();
        let temp = super::node("temperature", super::temperature_params(&image));
        let demo = super::node("demosaic", serde_json::Map::new());
        let single = super::render_chain(
            &image,
            &input,
            &[temp.clone(), demo.clone()],
            full,
            true,
            None,
            "test",
        )
        .unwrap();
        let run1 = super::render_chain(&image, &input, &[temp], full, true, None, "test").unwrap();
        let run2 = super::render_chain(&image, &run1.frame, &[demo], full, false, run1.end, "test")
            .unwrap();
        assert_eq!(single.frame.as_slice().len(), run2.frame.as_slice().len());
        for (i, (a, b)) in single
            .frame
            .as_slice()
            .iter()
            .zip(run2.frame.as_slice().iter())
            .enumerate()
        {
            assert_eq!(a.to_bits(), b.to_bits(), "lane {i}");
        }
        assert_eq!(single.end, run2.end);
    }
}
