// SPDX-License-Identifier: GPL-3.0-or-later
//! `ashift-demo`: B10 perspective evidence on the 24 MP Panasonic RW2.
//!
//! Renders the develop-probe export chain plus one `ashift` node in four
//! fixed variants — the untouched frame, a two-degree rotation, a vertical
//! lens shift deep enough to see, and that shift with a crop that trims the
//! black border — and writes four 16-bit RGB PNGs. Two runs are
//! byte-identical (no timestamps, no metadata). Expected sizes are derived
//! by hand from `_homography` + `modify_roi_out` (`Scripts/rust-b10-ashift-demo.sh`
//! asserts them). The evidence PNGs (<=1600 px thumbnails and 800 px
//! original-resolution crop pairs) are 8-bit so the wave evidence stays
//! small; the full frames never leave the script's temp directory.
//!
//! Sample provenance (also in the script header): raw.pixls.us entry 7702,
//! CC0, sha256 pinned there.

use std::path::PathBuf;

use lightamer_decode::decode_file;
use lightamer_pipeline::PipeKind;

use crate::develop_probe::{self, render_chain};
use crate::util::Error;
use crate::xmp::{AshiftParams, CropParams};

/// One `ashift-demo` request.
pub struct AshiftRequest {
    /// RAW input file (the 24 MP Panasonic RW2).
    pub input: PathBuf,
    /// Destination directory for the four PNGs (created).
    pub out_dir: PathBuf,
    /// Optional directory for the 8-bit evidence PNGs (created).
    pub evidence_dir: Option<PathBuf>,
}

/// What one run wrote, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct AshiftReport {
    /// Per-variant `(name, width, height)` in render order.
    pub variants: Vec<(String, u32, u32)>,
    /// Written full frames in the same order.
    pub files: Vec<PathBuf>,
    /// Written evidence files (empty without `evidence_dir`).
    pub evidence: Vec<PathBuf>,
}

/// One crop pair: `(label, source rect, corrected rect)`.
type CropPair = (&'static str, (u32, u32), (u32, u32));

/// The three crop boxes in source/output pixels of the 6016x4016 frame:
/// 800 px squares on the left building, the centre, and the right brick
/// corner. Each corrected rect is the top-left of the source rect's
/// corner-image bounding box (same 800 px edge); the shift moves content by
/// a few dozen pixels, so the arrow is an anchor, not a corner-to-corner
/// map.
const CROP_PAIRS: [CropPair; 3] = [
    ("left", (600, 1100), (811, 1266)),
    ("mid", (2700, 1400), (2993, 1587)),
    ("right", (4900, 2000), (5110, 2200)),
];

/// Edge length of the original-resolution crop pairs.
const CROP_EDGE: u32 = 800;

/// Long edge of the evidence thumbnails.
const THUMB_EDGE: u32 = 1600;

/// Generic-mode `ashift` cells with the upstream struct defaults
/// (focal 28, full box); generic mode zeroes the focal/ortho/aspect cells
/// in the commit, so only rotation and the two shifts matter here.
const fn cells(rotation: f32, lensshift_v: f32) -> AshiftParams {
    AshiftParams {
        rotation,
        lensshift_v,
        lensshift_h: 0.0,
        shear: 0.0,
        f_length: 28.0,
        crop_factor: 1.0,
        orthocorr: 100.0,
        aspect: 1.0,
        mode: 0,
        cl: 0.0,
        cr: 1.0,
        ct: 0.0,
        cb: 1.0,
    }
}

/// The vertical shift that visibly straightens the sample's near-vertical
/// lines (soft GUI range is 2.0, so 0.2 sits well inside it).
const VSHIFT: f32 = 0.2;

/// Crop box that trims the black border after the vertical shift: 9% off
/// every edge leaves `floor(6615 * 0.82) x floor(4016 * 0.82)` and samples
/// no pixel whose inverse lands outside the source frame (checked on a
/// 6 px grid; see the report).
fn trim_box() -> CropParams {
    CropParams {
        cx: 0.09,
        cy: 0.09,
        cw: 0.91,
        ch: 0.91,
        ratio_n: -1,
        ratio_d: -1,
    }
}

/// The four fixed variants: `(file stem, ashift, crop)`.
fn variants() -> [(&'static str, Option<AshiftParams>, Option<CropParams>); 4] {
    [
        ("original", None, None),
        ("rot2", Some(cells(2.0, 0.0)), None),
        ("vshift", Some(cells(0.0, VSHIFT)), None),
        ("vshift_crop", Some(cells(0.0, VSHIFT)), Some(trim_box())),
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
        .map_err(|err| Error(format!("ashift-demo: png: {err}")))?;
    png.write_image_data(rgb)
        .map_err(|err| Error(format!("ashift-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("ashift-demo: png: {err}")))?;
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

/// One square crop at original resolution, 8-bit RGB.
fn crop_rgb8(
    frame: &lightamer_raster::Frame,
    rect: (u32, u32),
    edge: u32,
) -> Result<(u32, u32, Vec<u8>), Error> {
    let extent = frame.extent();
    let (rx, ry) = rect;
    if rx + edge > extent.width || ry + edge > extent.height {
        return Err(Error(format!(
            "ashift-demo: crop {rx},{ry} {edge}px leaves {}x{}",
            extent.width, extent.height
        )));
    }
    let pixels = frame.as_slice().as_chunks::<4>().0;
    let stride = extent.width as usize;
    let mut rgb = Vec::with_capacity((edge * edge * 3) as usize);
    for y in ry..ry + edge {
        for x in rx..rx + edge {
            let index = y as usize * stride + x as usize;
            let pixel = pixels.get(index).ok_or_else(|| {
                Error(format!("ashift-demo: crop pixel {x},{y} outside the frame"))
            })?;
            let [r, g, b, _] = *pixel;
            rgb.extend_from_slice(&[quant8(r), quant8(g), quant8(b)]);
        }
    }
    Ok((edge, edge, rgb))
}

/// Writes one variant's evidence: its thumbnail, plus crop pairs for the
/// untouched and vertically shifted frames.
fn write_evidence(
    dir: &std::path::Path,
    name: &str,
    frame: &lightamer_raster::Frame,
    written: &mut Vec<PathBuf>,
) -> Result<(), Error> {
    let (tw, th, thumb) = thumbnail_rgb8(frame, THUMB_EDGE);
    let thumb_path = dir.join(format!("ashift_{name}_thumb.png"));
    write_rgb8_png(&thumb_path, tw, th, &thumb)?;
    written.push(thumb_path);
    let source_column = match name {
        "original" => Some(0),
        "vshift" => Some(1),
        _ => None,
    };
    if let Some(column) = source_column {
        for (label, before, after) in CROP_PAIRS {
            let rect = if column == 0 { before } else { after };
            let (cw, ch, crop) = crop_rgb8(frame, rect, CROP_EDGE)?;
            let suffix = if column == 0 { "before" } else { "after" };
            let path = dir.join(format!("ashift_{label}_{suffix}.png"));
            write_rgb8_png(&path, cw, ch, &crop)?;
            written.push(path);
        }
    }
    Ok(())
}

/// Runs the demo and prints its one-line-per-variant summary.
///
/// # Errors
///
/// Decode, chain-commit, render, PNG-write, or evidence-crop failures.
pub fn run(req: &AshiftRequest) -> Result<AshiftReport, Error> {
    let decoded = decode_file(&req.input)
        .map_err(|err| Error(format!("ashift-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("ashift-demo: pipe input failed: {err}")))?;
    let base = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("ashift-demo: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("ashift-demo: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("ashift-demo: bad output region: {err}")))?;
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("ashift-demo: cannot create out dir: {err}")))?;
    if let Some(dir) = &req.evidence_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| Error(format!("ashift-demo: cannot create evidence dir: {err}")))?;
    }
    let mut report = AshiftReport {
        variants: Vec::with_capacity(4),
        files: Vec::with_capacity(4),
        evidence: Vec::new(),
    };
    for (name, ashift, crop) in variants() {
        let nodes = develop_probe::chain(
            &image, false, false, None, crop, ashift, None, None, None, None,
        );
        let final_out = lightamer_pipeline::final_frame_for(
            &develop_probe::lookup,
            &nodes,
            &image,
            PipeKind::Export,
            &base,
        )
        .map_err(|err| Error(format!("ashift-demo: final frame failed: {err}")))?;
        let out = render_chain(&image, &input, &nodes, final_out, "ashift-demo")?;
        let path = req.out_dir.join(format!("ashift_{name}.png"));
        develop_probe::write_rgb16_png(&path, &out.frame)?;
        let size = out.frame.extent();
        println!("ashift-demo: variant {name} {}x{}", size.width, size.height);
        if let Some(dir) = &req.evidence_dir {
            write_evidence(dir, name, &out.frame, &mut report.evidence)?;
        }
        report
            .variants
            .push((name.to_owned(), size.width, size.height));
        report.files.push(path);
    }
    Ok(report)
}
