// SPDX-License-Identifier: GPL-3.0-or-later
//! `ca-demo`: B7 chromatic-aberration before/after evidence.
//!
//! Renders one RAW through the develop-probe export chain
//! (`rawprepare` -> `temperature` (as-shot) -> `highlights` -> `cacorrect`
//! -> `demosaic` -> `cacorrectrgb` -> `colorin` -> `colorout` -> `gamma`,
//! each CA module at its upstream order slot) in four variants — (0) both
//! off, (1) `cacorrect` only, (2) `cacorrectrgb` only, (3) both on — crops
//! one region in memory (both CA modules render whole-frame only), scores
//! it, and writes four 8-bit RGB PNGs plus a four-wide strip. Two runs are
//! byte-identical (no timestamps, no metadata).
//!
//! Chromatic score (the numeric acceptance): over the cropped float pixels
//! clamped to 0..1, `m = |R-G| + |B-G|` is the channel spread and `g` the
//! luminance-gradient magnitude (forward differences, Rec.709 luma, L1
//! norm); `score = Σ(m·g) / Σ(g)` weights fringes by edge strength so flat
//! tints cannot dominate. A zero gradient sum scores 0.
//!
//! Without `--crop`, the demo renders variants (0) and (3), scores sixteen
//! evenly spread candidate windows, and keeps the window whose score drops
//! most; the report lists the top five. When nothing drops anywhere, the
//! report says so and the evidence still writes (the `rust-b7-ca-demo.sh`
//! wrapper fails instead of shipping a no-drop card).

use std::path::{Path, PathBuf};

use lightamer_decode::decode_file;
use lightamer_iop_traits::{ImageInfo, PipeKind};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::Frame;
use serde_json::{Map, Value};

use crate::develop_probe::temperature_params;
use crate::util::{self, Error};

/// One `ca-demo` request.
pub struct CaRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the five PNGs (created).
    pub out_dir: PathBuf,
    /// Fixed crop `(x, y, w, h)` in full-frame pixels; [`None`] selects.
    pub crop: Option<(u32, u32, u32, u32)>,
    /// Candidate window edge for auto-select (default 400).
    pub size: u32,
}

/// What one run wrote and scored, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct CaReport {
    /// Full-frame width/height.
    pub width: u32,
    /// Full-frame height.
    pub height: u32,
    /// Winning `(x, y, w, h)` crop in full-frame pixels.
    pub crop: (u32, u32, u32, u32),
    /// Per-variant scores in 0/1/2/3 order.
    pub scores: [f32; 4],
    /// Top-five candidates `(x, y, baseline, both-on)` by score drop.
    pub top: Vec<(u32, u32, f32, f32)>,
    /// Written files: four singles, then the strip.
    pub files: [PathBuf; 5],
}

/// A crop window `(x, y, w, h)` in full-frame pixels.
type CropWin = (u32, u32, u32, u32);
/// A scored candidate `(x, y, baseline, both-on)`.
type ScoredWin = (u32, u32, f32, f32);

fn lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
        .or_else(|| lightamer_iop_geom::lookup_implemented(id))
}

fn node(id: &str, params: Map<String, Value>) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params,
        blend: None,
    }
}

/// The export chain with the two CA modules toggled: `cacorrect` between
/// `highlights` and `demosaic` (RAW order 5.0), `cacorrectrgb` between
/// `demosaic` and `colorin` (RAW order 13.5). Both run upstream defaults.
fn chain(image: &ImageInfo, ca: bool, rgb: bool) -> Vec<PipeNode> {
    let mut nodes = vec![
        node("rawprepare", Map::new()),
        node("temperature", temperature_params(image)),
        node("highlights", Map::new()),
    ];
    if ca {
        nodes.push(node("cacorrect", Map::new()));
    }
    nodes.push(node("demosaic", Map::new()));
    if rgb {
        nodes.push(node("cacorrectrgb", Map::new()));
    }
    nodes.push(node("colorin", Map::new()));
    nodes.push(node("colorout", Map::new()));
    nodes.push(node("gamma", Map::new()));
    nodes
}

/// Renders one variant whole-frame through the export pipe.
fn render_variant(
    image: &ImageInfo,
    input: &Frame,
    width: u32,
    height: u32,
    ca: bool,
    rgb: bool,
) -> Result<Frame, Error> {
    let nodes = chain(image, ca, rgb);
    let mut pipe = Pipe::new(PipeKind::Export)
        .map_err(|err| Error(format!("ca-demo: cannot size the export pipe: {err}")))?;
    let cancel = || false;
    let final_out = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(width).map_err(|_| Error("ca-demo: width overflows".into()))?,
        i32::try_from(height).map_err(|_| Error("ca-demo: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("ca-demo: bad output region: {err}")))?;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let rendered = pipe
        .render(&request)
        .map_err(|err| Error(format!("ca-demo: render failed: {err}")))?;
    Ok(rendered.frame().clone())
}

/// Copies the `(x, y, w, h)` window out of a tight RGBA frame. Empty
/// windows copy nothing (the caller validates geometry first).
pub(crate) fn crop_of(frame: &[f32], full_w: u32, x: u32, y: u32, w: u32, h: u32) -> Vec<f32> {
    let full_w = full_w as usize;
    if full_w == 0 {
        return Vec::new();
    }
    let pixels = frame.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for row in pixels
        .chunks_exact(full_w)
        .skip(y as usize)
        .take(h as usize)
    {
        for px in row.iter().skip(x as usize).take(w as usize) {
            out.extend_from_slice(px);
        }
    }
    out
}

/// Sixteen evenly spread `size` windows (4x4 over the frame interior). The
/// division-first step cannot overflow: `3 * (D / 3) <= D <= width`.
fn candidates(width: u32, height: u32, size: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(16);
    let step_x = (width - 2 * size - size) / 3;
    let step_y = (height - 2 * size - size) / 3;
    for gy in 0..4 {
        for gx in 0..4 {
            out.push((size + gx * step_x, size + gy * step_y));
        }
    }
    out
}

/// The chromatic score over one RGBA crop of row width `w` (tight): channel
/// spread weighted by forward-difference edge strength. Rows derive from
/// the buffer length, so no height travels here.
fn score(crop: &[f32], w: u32) -> f32 {
    let w = w as usize;
    if w == 0 {
        return 0.0;
    }
    let mut vals = Vec::with_capacity(crop.len() / 4);
    for px in crop.as_chunks::<4>().0 {
        let &[r, g, b, _] = px;
        let (r, g, b) = (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
        vals.push((
            f64::from(0.2126 * r + 0.7152 * g + 0.0722 * b),
            f64::from((r - g).abs() + (b - g).abs()),
        ));
    }
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for row in vals.chunks_exact(w) {
        for pair in row.windows(2) {
            if let [(lum0, m0), (lum1, _)] = pair {
                let g = (lum1 - lum0).abs();
                num += m0 * g;
                den += g;
            }
        }
    }
    for (row, below) in vals.chunks_exact(w).zip(vals.chunks_exact(w).skip(1)) {
        for (here, down) in row.iter().zip(below.iter()) {
            let g = (down.0 - here.0).abs();
            num += here.1 * g;
            den += g;
        }
    }
    if den == 0.0 {
        0.0
    } else {
        #[expect(clippy::cast_possible_truncation)]
        // Scores print at six decimals; f32 holds that with room to spare.
        let score = (num / den) as f32;
        score
    }
}

/// 8-bit export quantization: `(v * 255).clamp(0, 255).round()`. NaN lands
/// on 0 through the saturating cast.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
// The clamp bounds the value to 0..=255 and rounding makes it integral,
// so the saturating cast is exact (NaN lands on 0).
pub fn quantize8(v: f32) -> u8 {
    (v * 255.0_f32).clamp(0.0, 255.0).round() as u8
}

/// Writes RGBA floats as an 8-bit RGB PNG (deterministic: no
/// timestamp/metadata chunks, like the develop probe).
pub(crate) fn write_rgb8_png(
    path: &Path,
    pixels: &[f32],
    width: u32,
    height: u32,
) -> Result<(), Error> {
    use std::io::{BufWriter, Write as _};
    let file = std::fs::File::create(path).map_err(|err| util::io_error(path, err))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder
        .write_header()
        .map_err(|err| Error(format!("ca-demo: png: {err}")))?;
    let mut raw = Vec::with_capacity(pixels.len() / 4 * 3);
    for pixel in pixels.as_chunks::<4>().0 {
        for sample in pixel.iter().take(3) {
            raw.push(quantize8(*sample));
        }
    }
    png.write_image_data(&raw)
        .map_err(|err| Error(format!("ca-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("ca-demo: png: {err}")))?;
    writer.flush().map_err(|err| util::io_error(path, err))?;
    Ok(())
}

/// Validates the request geometry against the decoded frame.
fn validate_geometry(req: &CaRequest, width: u32, height: u32) -> Result<(), Error> {
    if let Some((x, y, w, h)) = req.crop {
        if w == 0
            || h == 0
            || x.checked_add(w).is_none_or(|r| r > width)
            || y.checked_add(h).is_none_or(|b| b > height)
        {
            return Err(Error(format!(
                "ca-demo: crop {x},{y},{w},{h} leaves the {width}x{height} frame"
            )));
        }
    } else if req.size == 0 || width / 3 < req.size || height / 3 < req.size {
        return Err(Error(format!(
            "ca-demo: frame {width}x{height} too small for size {}",
            req.size
        )));
    }
    Ok(())
}

/// Picks the winning crop: the fixed one, or the candidate whose
/// baseline-to-both score drops most.
fn select_crop(
    req: &CaRequest,
    frame0: &Frame,
    frame3: &Frame,
    width: u32,
    height: u32,
) -> Result<(CropWin, Vec<ScoredWin>), Error> {
    if let Some(fixed) = req.crop {
        return Ok((fixed, Vec::new()));
    }
    let mut scored: Vec<ScoredWin> = Vec::with_capacity(16);
    for (x, y) in candidates(width, height, req.size) {
        let c0 = crop_of(frame0.as_slice(), width, x, y, req.size, req.size);
        let c3 = crop_of(frame3.as_slice(), width, x, y, req.size, req.size);
        scored.push((x, y, score(&c0, req.size), score(&c3, req.size)));
    }
    scored.sort_by(|a, b| {
        (b.2 - b.3)
            .partial_cmp(&(a.2 - a.3))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let (wx, wy, _, _) = scored
        .first()
        .copied()
        .ok_or_else(|| Error("ca-demo: empty candidate list".into()))?;
    scored.truncate(5);
    Ok(((wx, wy, req.size, req.size), scored))
}

/// Writes the four singles plus the four-wide strip (fixed 0/1/2/3 order,
/// no labels).
fn write_set(out_dir: &Path, crops: &[Vec<f32>; 4], w: u32, h: u32) -> Result<[PathBuf; 5], Error> {
    let names = [
        "ca0_baseline.png",
        "ca1_cacorrect.png",
        "ca2_cacorrectrgb.png",
        "ca3_both.png",
    ];
    let mut files = Vec::with_capacity(5);
    for (name, crop) in names.into_iter().zip(crops) {
        let path = out_dir.join(name);
        write_rgb8_png(&path, crop, w, h)?;
        files.push(path);
    }
    // Row-major interleave: each strip row concatenates the four crop rows.
    // `w` is nonzero (validated), so the exact chunks below never panic.
    let row_len = w as usize * 4;
    let [c0, c1, c2, c3] = crops;
    let mut strip = Vec::with_capacity(c0.len() * 4);
    for (((r0, r1), r2), r3) in c0
        .chunks_exact(row_len)
        .zip(c1.chunks_exact(row_len))
        .zip(c2.chunks_exact(row_len))
        .zip(c3.chunks_exact(row_len))
    {
        strip.extend_from_slice(r0);
        strip.extend_from_slice(r1);
        strip.extend_from_slice(r2);
        strip.extend_from_slice(r3);
    }
    let strip_path = out_dir.join("ca_strip.png");
    write_rgb8_png(&strip_path, &strip, w * 4, h)?;
    files.push(strip_path);
    files
        .try_into()
        .map_err(|_| Error("ca-demo: file list drift".into()))
}

/// Prints the score table and the candidate list.
fn print_report(
    input: &Path,
    width: u32,
    height: u32,
    crop: (u32, u32, u32, u32),
    scores: [f32; 4],
    top: &[(u32, u32, f32, f32)],
) {
    let (cx, cy, cw, ch) = crop;
    let [base, ..] = scores;
    println!("ca-demo: input={} {width}x{height}", input.display());
    println!("ca-demo: crop={cx},{cy},{cw},{ch}");
    for (v, s) in scores.iter().enumerate() {
        let pct = if base == 0.0 {
            0.0
        } else {
            (s - base) / base * 100.0
        };
        println!("ca-demo: variant {v}: score={s:.6} ({pct:+.1}%)");
    }
    if top.is_empty() {
        println!("ca-demo: fixed crop (no selection)");
    } else {
        for (i, (x, y, s0, s3)) in top.iter().enumerate() {
            println!(
                "ca-demo: candidate {}: {x},{y} base={s0:.6} both={s3:.6}",
                i + 1
            );
        }
        if top.first().is_some_and(|(_, _, s0, s3)| s0 <= s3) {
            println!("ca-demo: no candidate improved (no visible CA found)");
        }
    }
}

/// Runs the demo: four renders, one crop, five PNGs, one score table.
///
/// # Errors
///
/// Decode, render, crop-geometry, or PNG-write failures.
pub fn run(req: &CaRequest) -> Result<CaReport, Error> {
    let decoded =
        decode_file(&req.input).map_err(|err| Error(format!("ca-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("ca-demo: pipe input failed: {err}")))?;
    let (width, height) = (image.width, image.height);
    std::fs::create_dir_all(&req.out_dir).map_err(|err| util::io_error(&req.out_dir, err))?;
    validate_geometry(req, width, height)?;
    // Four whole-frame renders; crops leave each frame before it drops, so
    // at most two full frames stay resident (during selection).
    let frame0 = render_variant(&image, &input, width, height, false, false)?;
    let frame3 = render_variant(&image, &input, width, height, true, true)?;
    let (crop, top) = select_crop(req, &frame0, &frame3, width, height)?;
    let (cx, cy, cw, ch) = crop;
    let c0 = crop_of(frame0.as_slice(), width, cx, cy, cw, ch);
    let c3 = crop_of(frame3.as_slice(), width, cx, cy, cw, ch);
    drop(frame0);
    drop(frame3);
    let frame1 = render_variant(&image, &input, width, height, true, false)?;
    let c1 = crop_of(frame1.as_slice(), width, cx, cy, cw, ch);
    drop(frame1);
    let frame2 = render_variant(&image, &input, width, height, false, true)?;
    let c2 = crop_of(frame2.as_slice(), width, cx, cy, cw, ch);
    drop(frame2);
    let scores = [
        score(&c0, cw),
        score(&c1, cw),
        score(&c2, cw),
        score(&c3, cw),
    ];
    let crops = [c0, c1, c2, c3];
    let files = write_set(&req.out_dir, &crops, cw, ch)?;
    print_report(&req.input, width, height, crop, scores, &top);
    Ok(CaReport {
        width,
        height,
        crop,
        scores,
        top,
        files,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{crop_of, quantize8, score};

    #[test]
    fn quantization_pins_the_8bit_formula() {
        assert_eq!(quantize8(-1.0), 0);
        assert_eq!(quantize8(0.0), 0);
        assert_eq!(quantize8(0.5), 128);
        assert_eq!(quantize8(1.0), 255);
        assert_eq!(quantize8(2.0), 255);
        assert_eq!(quantize8(f32::NAN), 0);
        assert_eq!(quantize8(0.25), 64);
    }

    #[test]
    fn score_weights_fringes_by_edges() {
        // Flat tint: spread without edges scores 0.
        let flat = [[0.8f32, 0.2, 0.2, 1.0]].repeat(16).concat();
        assert_eq!(score(&flat, 4), 0.0);
        // Step edge with fringes scores above the same edge gray.
        let mut fringe = Vec::new();
        let mut gray = Vec::new();
        for _ in 0..4 {
            for x in 0..4 {
                let bright = x >= 2;
                fringe.extend_from_slice(if bright {
                    &[1.0, 0.5, 0.5, 1.0]
                } else {
                    &[0.0, 0.5, 0.5, 1.0]
                });
                gray.extend_from_slice(if bright {
                    &[0.75, 0.75, 0.75, 1.0]
                } else {
                    &[0.25, 0.25, 0.25, 1.0]
                });
            }
        }
        assert!(score(&fringe, 4) > score(&gray, 4));
        assert_eq!(score(&gray, 4), 0.0);
    }

    #[test]
    fn crop_copies_rows() {
        let frame: Vec<f32> = (0..64u16).map(f32::from).collect();
        let got = crop_of(&frame, 4, 1, 1, 2, 2);
        let want: Vec<f32> = [20.0, 21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0]
            .into_iter()
            .chain([36.0, 37.0, 38.0, 39.0, 40.0, 41.0, 42.0, 43.0])
            .collect();
        assert_eq!(got, want);
    }
}
