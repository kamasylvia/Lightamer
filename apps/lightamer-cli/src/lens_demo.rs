// SPDX-License-Identifier: GPL-3.0-or-later
//! `lens-demo`: B8-4c wide-angle distortion before/after evidence.
//!
//! Two renders: (1) a synthetic grid through the `lens` module alone with
//! the calibrated `XF18mmF2 R` pair (explicit params, like `lens_link.rs`),
//! before = the grid itself; (2) one RAW through the export chain with and
//! without the `lens` stage (unset leg), cropped to the four corners.
//! Writes 8-bit RGB PNGs (deterministic: no timestamps, no metadata):
//! the grid pair + a side-by-side strip, four native 400x400 corner pairs,
//! and four nearest-4x corner strips (human views only; gates read native).
//! Two runs are byte-identical.
//!
//! Numbers: five-point displacement (four corners + center, from
//! `distort_transform`), grid before/after `mean_lsb`, and per-corner
//! before/after `mean_lsb` — all through `cmp`, the gate's own metric.

use std::path::{Path, PathBuf};

use lightamer_decode::decode_file;
use lightamer_iop_traits::{
    ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo, PipeKind, PipeState, Plane,
    PlaneMut, Roi,
};
use lightamer_raster::Frame;
use serde_json::{Map, Value};

use crate::ca_demo::{crop_of, write_rgb8_png};
use crate::cmp;
use crate::develop_probe::{
    chain, crop_frame, lens_shrunk_roi, render_chain, run1_nodes, run2_nodes,
};
use crate::util::{self, Error};

/// One `lens-demo` request.
pub struct LensRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the evidence PNGs (created).
    pub out_dir: PathBuf,
}

/// What one run wrote and measured, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct LensReport {
    /// Chain-frame width.
    pub width: u32,
    /// Chain-frame height.
    pub height: u32,
    /// Per-point `(dx, dy)` in pixels (corners, then center).
    pub displacements: Vec<(f32, f32)>,
    /// Grid before/after `mean_lsb` (8-bit PNGs through `cmp`).
    pub grid_mean_lsb: f64,
    /// Per-corner before/after `mean_lsb` (8-bit native crops).
    pub corner_mean_lsb: [f64; 4],
    /// Written files in write order.
    pub files: Vec<PathBuf>,
}

/// Synthetic grid size: the X-T5 frame at quarter scale.
const GRID_W: u32 = 1932;
const GRID_H: u32 = 1288;
/// Native corner crop edge.
const CORNER: u32 = 400;
/// Human-view upscale factor (nearest only).
const ZOOM: u32 = 4;

fn int_cell(value: i32) -> Value {
    serde_json::json!({"type": "int", "value": value})
}

fn float_cell(value: f32) -> Value {
    serde_json::json!({"type": "float", "value": value})
}

fn text_cell(value: &str) -> Value {
    serde_json::json!({"type": "text", "value": value})
}

fn bool_cell(value: bool) -> Value {
    serde_json::json!({"type": "bool", "value": value})
}

/// Explicit `XF18mmF2 R` correction params (the `lens_link.rs` set, verbatim
/// values: the nail data calibrates this pair end to end).
fn grid_lens_params() -> Map<String, Value> {
    Map::from_iter([
        ("method".to_owned(), int_cell(1)),
        ("modify_flags".to_owned(), int_cell(7)),
        ("inverse".to_owned(), int_cell(0)),
        ("scale".to_owned(), float_cell(1.0)),
        ("crop".to_owned(), float_cell(1.534)),
        ("focal".to_owned(), float_cell(18.0)),
        ("aperture".to_owned(), float_cell(4.0)),
        ("distance".to_owned(), float_cell(10.0)),
        ("target_geom".to_owned(), int_cell(1)),
        ("camera".to_owned(), text_cell("X-T5")),
        ("lens".to_owned(), text_cell("XF18mmF2 R")),
        ("tca_override".to_owned(), bool_cell(false)),
        ("tca_r".to_owned(), float_cell(1.0)),
        ("tca_b".to_owned(), float_cell(1.0)),
        ("has_been_set".to_owned(), bool_cell(true)),
        ("v_strength".to_owned(), float_cell(0.0)),
        ("v_radius".to_owned(), float_cell(0.5)),
        ("v_steepness".to_owned(), float_cell(0.5)),
    ])
}

/// Explicit `GF45mmF2.8 R WR` correction params (same shape as the grid set;
/// the nail data calibrates this pair end to end).
fn gfx_lens_params() -> Map<String, Value> {
    Map::from_iter([
        ("method".to_owned(), int_cell(1)),
        ("modify_flags".to_owned(), int_cell(7)),
        ("inverse".to_owned(), int_cell(0)),
        ("scale".to_owned(), float_cell(1.0)),
        ("crop".to_owned(), float_cell(0.79)),
        ("focal".to_owned(), float_cell(45.0)),
        ("aperture".to_owned(), float_cell(4.0)),
        ("distance".to_owned(), float_cell(10.0)),
        ("target_geom".to_owned(), int_cell(1)),
        ("camera".to_owned(), text_cell("GFX100S")),
        ("lens".to_owned(), text_cell("GF45mmF2.8 R WR")),
        ("tca_override".to_owned(), bool_cell(false)),
        ("tca_r".to_owned(), float_cell(1.0)),
        ("tca_b".to_owned(), float_cell(1.0)),
        ("has_been_set".to_owned(), bool_cell(true)),
        ("v_strength".to_owned(), float_cell(0.0)),
        ("v_radius".to_owned(), float_cell(0.5)),
        ("v_steepness".to_owned(), float_cell(0.5)),
    ])
}

/// GFX100S capture facts for module-direct renders (explicit params carry
/// the names; the image feeds the frame size and the mono flag).
fn gfx_facts(w: u32, h: u32) -> ImageInfo {
    ImageInfo::new(w, h, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new("FUJIFILM"),
        model: ExifStr::new("GFX100S"),
        lens: ExifStr::new("GF45mmF2.8 R WR"),
        focal_length: 45.0,
        aperture: 4.0,
        focus_distance: 0.0,
        crop: 0.79,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
    })
}

/// X-T5 capture facts for module-direct renders (explicit params carry the
/// names; the image feeds the frame size and the mono flag).
fn xt5_facts(w: u32, h: u32) -> ImageInfo {
    ImageInfo::new(w, h, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new("FUJIFILM"),
        model: ExifStr::new("X-T5"),
        lens: ExifStr::new("XF18mmF2 R"),
        focal_length: 18.0,
        aperture: 4.0,
        focus_distance: 0.0,
        crop: 1.5,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
    })
}

/// Renders one chain variant through the export pipe. The `lens` run splits
/// like the baseline runs it (see `develop_probe::run`): run 1 covers
/// rawprepare through highlights full-frame, then an exact crop feeds run 2
/// (demosaic through gamma, unchecked for the shrinker). Refuses when any
/// node reports notices on the `lens` run (a bypassed lens would ship an
/// identical "after").
fn render_variant(
    image: &ImageInfo,
    input: &Frame,
    width: u32,
    height: u32,
    with_lens: bool,
) -> Result<Frame, Error> {
    let overflow = |what: &str| Error(format!("lens-demo: {what} overflows"));
    let final_out = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(width).map_err(|_| overflow("width"))?,
        i32::try_from(height).map_err(|_| overflow("height"))?,
        1.0,
    )
    .map_err(|err| Error(format!("lens-demo: bad output region: {err}")))?;
    if !with_lens {
        let out = render_chain(
            image,
            input,
            &chain(image, true),
            final_out,
            true,
            None,
            "lens-demo",
        )?;
        return Ok(out.frame);
    }
    let run1 = run1_nodes(image);
    let out1 = render_chain(image, input, &run1, final_out, true, None, "lens-demo")?;
    let shrunk = lens_shrunk_roi(image, final_out)?;
    let sub = lightamer_raster::FrameExtent::new(
        shrunk.x,
        shrunk.y,
        u32::try_from(shrunk.width).map_err(|_| overflow("roi width"))?,
        u32::try_from(shrunk.height).map_err(|_| overflow("roi height"))?,
    );
    let input2 = crop_frame(&out1.frame, sub)?;
    let run2 = run2_nodes(true);
    let out2 = render_chain(
        image,
        &input2,
        &run2,
        final_out,
        false,
        out1.end,
        "lens-demo",
    )?;
    for node in &out2.trace {
        if !node.notices.is_empty() {
            return Err(Error(format!(
                "lens-demo: node {} bypassed ({:?}); refusing identical evidence",
                node.id, node.notices
            )));
        }
    }
    Ok(out2.frame)
}

/// Black grid on white: 2 px lines every 128 px (distortion reads best on
/// straight lines far from the center).
fn synth_grid(w: u32, h: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let line = x % 128 < 2 || y % 128 < 2;
            let v = if line { 0.0 } else { 1.0 };
            out.extend_from_slice(&[v, v, v, 1.0]);
        }
    }
    out
}

/// Runs the grid through the `lens` module alone (explicit pair).
fn render_grid(grid: &[f32]) -> Result<Vec<f32>, Error> {
    let module = lightamer_iop_geom::lookup_implemented("lens")
        .ok_or_else(|| Error("lens-demo: no lens module".into()))?;
    let image = xt5_facts(GRID_W, GRID_H);
    let params = grid_lens_params();
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut state, PipeKind::Full)
        .map_err(|err| Error(format!("lens-demo: grid commit failed: {err}")))?;
    if !module.notices(&data).is_empty() {
        return Err(Error(format!(
            "lens-demo: grid lens bypassed ({:?})",
            module.notices(&data)
        )));
    }
    let roi = Roi::new(
        0,
        0,
        i32::try_from(GRID_W).map_err(|_| Error("lens-demo: grid width overflows".into()))?,
        i32::try_from(GRID_H).map_err(|_| Error("lens-demo: grid height overflows".into()))?,
        1.0,
    );
    let input_plane = Plane::from_slice(grid, GRID_W, GRID_H, GRID_W as usize * 4)
        .map_err(|err| Error(format!("lens-demo: grid input failed: {err}")))?;
    let mut output = vec![0.0f32; grid.len()];
    let mut output_plane = PlaneMut::from_slice(&mut output, GRID_W, GRID_H, GRID_W as usize * 4)
        .map_err(|err| Error(format!("lens-demo: grid output failed: {err}")))?;
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
        .map_err(|err| Error(format!("lens-demo: grid render failed: {err}")))?;
    Ok(output)
}

/// Five-point displacement over a `w` x `h` frame (corners, then center):
/// each `(dx, dy)` in pixels, from `distort_transform` itself. Uses the
/// explicit GF45 pair (not the chain's unset resolution), so the numbers
/// describe the calibrated pair, approximately the shown evidence.
fn displacements(w: u32, h: u32) -> Result<Vec<(f32, f32)>, Error> {
    let module = lightamer_iop_geom::lookup_implemented("lens")
        .ok_or_else(|| Error("lens-demo: no lens module".into()))?;
    let image = gfx_facts(w, h);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&gfx_lens_params(), &image, &mut state, PipeKind::Full)
        .map_err(|err| Error(format!("lens-demo: displace commit failed: {err}")))?;
    // Frame extents stay far below 2^24, so the float conversion is exact.
    #[expect(clippy::cast_precision_loss)]
    let fw = w.saturating_sub(1) as f32;
    #[expect(clippy::cast_precision_loss)]
    let fh = h.saturating_sub(1) as f32;
    let mut pts = vec![0.0, 0.0, fw, 0.0, 0.0, fh, fw, fh, fw / 2.0, fh / 2.0];
    let before = pts.clone();
    if !module.distort_transform(&data, &mut pts) {
        return Err(Error("lens-demo: displace transform refused".into()));
    }
    Ok(pts
        .as_chunks::<2>()
        .0
        .iter()
        .zip(before.as_chunks::<2>().0.iter())
        .map(|(after, was)| {
            let &[ax, ay] = after;
            let &[bx, by] = was;
            (ax - bx, ay - by)
        })
        .collect())
}

/// Nearest-neighbor `factor` upscale of a tight RGBA crop (human view only).
fn zoom_nearest(crop: &[f32], w: u32, h: u32, factor: u32) -> Vec<f32> {
    let row = w as usize * 4;
    let times = factor as usize;
    let mut out = Vec::with_capacity(crop.len() * times * times);
    for src in crop.chunks_exact(row).take(h as usize) {
        for _ in 0..factor {
            for px in src.as_chunks::<4>().0 {
                for _ in 0..factor {
                    out.extend_from_slice(px);
                }
            }
        }
    }
    out
}

/// Side-by-side strip of equal RGBA buffers (row-major interleave).
fn strip(buffers: &[&[f32]], w: u32, h: u32) -> Vec<f32> {
    let row_len = w as usize * 4;
    let mut out = Vec::with_capacity(buffers.iter().map(|b| b.len()).sum());
    let mut rows: Vec<_> = buffers.iter().map(|b| b.chunks_exact(row_len)).collect();
    for _ in 0..h as usize {
        for row in &mut rows {
            out.extend_from_slice(row.next().unwrap_or(&[]));
        }
    }
    out
}

/// `mean_lsb` between two PNGs through the gate's own metric (no gates).
fn png_mean_lsb(a: &Path, b: &Path) -> Result<f64, Error> {
    let options = cmp::Options {
        tol: 1.0 / 255.0,
        max_mean_lsb: None,
        min_in_tol: None,
        mirror_x_b: false,
    };
    let comparison = cmp::compare(a, b, &options)
        .map_err(|err| Error(format!("lens-demo: cmp failed: {err}")))?;
    Ok(comparison.mean_lsb)
}

fn print_report(
    input: &Path,
    width: u32,
    height: u32,
    displacements: &[(f32, f32)],
    grid_mean_lsb: f64,
    corner_mean_lsb: &[f64; 4],
) {
    println!("lens-demo: input={} {width}x{height}", input.display());
    for (i, (dx, dy)) in displacements.iter().enumerate() {
        println!("lens-demo: displace {i}: dx={dx:.3} dy={dy:.3} px");
    }
    println!("lens-demo: grid mean_lsb={grid_mean_lsb:.4}");
    for (i, m) in corner_mean_lsb.iter().enumerate() {
        println!("lens-demo: corner {i} mean_lsb={m:.4}");
    }
}

/// Runs the demo: grid pair + strip, four corner pairs + zoom strips.
///
/// # Errors
///
/// Decode, render, lens-bypass, or PNG-write failures.
pub fn run(req: &LensRequest) -> Result<LensReport, Error> {
    std::fs::create_dir_all(&req.out_dir).map_err(|err| util::io_error(&req.out_dir, err))?;
    let mut files = Vec::new();

    // (1) Synthetic grid through the module alone.
    let grid = synth_grid(GRID_W, GRID_H);
    let grid_after = render_grid(&grid)?;
    let grid_before_path = req.out_dir.join("grid_before.png");
    let grid_after_path = req.out_dir.join("grid_after.png");
    write_rgb8_png(&grid_before_path, &grid, GRID_W, GRID_H)?;
    write_rgb8_png(&grid_after_path, &grid_after, GRID_W, GRID_H)?;
    let grid_strip = strip(&[&grid, &grid_after], GRID_W, GRID_H);
    let grid_strip_path = req.out_dir.join("grid_strip.png");
    write_rgb8_png(&grid_strip_path, &grid_strip, GRID_W * 2, GRID_H)?;
    files.extend([
        grid_before_path.clone(),
        grid_after_path.clone(),
        grid_strip_path,
    ]);
    let grid_mean_lsb = png_mean_lsb(&grid_before_path, &grid_after_path)?;

    // (2) Chain with/without lens over the RAW, cropped to corners.
    let decoded =
        decode_file(&req.input).map_err(|err| Error(format!("lens-demo: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("lens-demo: pipe input failed: {err}")))?;
    let (width, height) = (image.width, image.height);
    if width < CORNER || height < CORNER {
        return Err(Error(format!(
            "lens-demo: frame {width}x{height} smaller than the {CORNER} corner"
        )));
    }
    let frame_off = render_variant(&image, &input, width, height, false)?;
    let frame_on = render_variant(&image, &input, width, height, true)?;
    let corners = [
        ("tl", 0, 0),
        ("tr", width - CORNER, 0),
        ("bl", 0, height - CORNER),
        ("br", width - CORNER, height - CORNER),
    ];
    let mut corner_mean_lsb = [0.0f64; 4];
    for ((tag, cx, cy), slot) in corners.iter().zip(corner_mean_lsb.iter_mut()) {
        let before = crop_of(frame_off.as_slice(), width, *cx, *cy, CORNER, CORNER);
        let after = crop_of(frame_on.as_slice(), width, *cx, *cy, CORNER, CORNER);
        let before_path = req.out_dir.join(format!("chain_before_{tag}.png"));
        let after_path = req.out_dir.join(format!("chain_after_{tag}.png"));
        write_rgb8_png(&before_path, &before, CORNER, CORNER)?;
        write_rgb8_png(&after_path, &after, CORNER, CORNER)?;
        *slot = png_mean_lsb(&before_path, &after_path)?;
        let zoom_before = zoom_nearest(&before, CORNER, CORNER, ZOOM);
        let zoom_after = zoom_nearest(&after, CORNER, CORNER, ZOOM);
        let zoomed = strip(&[&zoom_before, &zoom_after], CORNER * ZOOM, CORNER * ZOOM);
        let zoom_path = req.out_dir.join(format!("chain_{tag}_zoom4.png"));
        write_rgb8_png(&zoom_path, &zoomed, CORNER * ZOOM * 2, CORNER * ZOOM)?;
        files.extend([before_path, after_path, zoom_path]);
    }
    drop(frame_off);
    drop(frame_on);

    let displacements = displacements(width, height)?;
    print_report(
        &req.input,
        width,
        height,
        &displacements,
        grid_mean_lsb,
        &corner_mean_lsb,
    );
    Ok(LensReport {
        width,
        height,
        displacements,
        grid_mean_lsb,
        corner_mean_lsb,
        files,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{CORNER, GRID_H, GRID_W, strip, synth_grid, zoom_nearest};

    #[test]
    fn grid_has_lines_and_field() {
        let grid = synth_grid(256, 128);
        assert_eq!(grid.len(), 256 * 128 * 4);
        // (0,0) is a line crossing; (64,64) is field.
        assert_eq!(&grid[0..4], &[0.0, 0.0, 0.0, 1.0]);
        let field = (64 * 256 + 64) * 4;
        assert_eq!(&grid[field..field + 4], &[1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn zoom_replicates_pixels() {
        let crop = vec![1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
        let zoomed = zoom_nearest(&crop, 2, 1, 2);
        assert_eq!(zoomed.len(), 2 * 4 * 4);
        assert_eq!(&zoomed[0..8], &[1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn strip_interleaves_rows() {
        let a = vec![1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0];
        let b = vec![3.0, 3.0, 3.0, 3.0, 4.0, 4.0, 4.0, 4.0];
        let out = strip(&[&a, &b], 1, 2);
        assert_eq!(
            out,
            vec![
                1.0, 1.0, 1.0, 1.0, 3.0, 3.0, 3.0, 3.0, 2.0, 2.0, 2.0, 2.0, 4.0, 4.0, 4.0, 4.0
            ]
        );
    }

    #[test]
    fn evidence_geometry_fits() {
        assert_eq!((GRID_W, GRID_H), (1932, 1288));
        assert_eq!(CORNER, 400);
    }
}
