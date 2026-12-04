// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/develop/tiling.c @ 0217b5f1d5
// (Copyright (C) 2011-2026 darktable developers).
// Modified for Lightamer: 2026-12-05 transcribed the roi-variant tiling
// path (fit + Nelder-Mead simplex + roi grid) next to the existing ptp port.
// The simplex is Michael F. Hutt's nmsimplex.c; its notice is reproduced
// above `simplex` and in NOTICE / docs/LICENSE-AUDIT.md.
//! Tiling decision: whole frame or a tile grid.
//!
//! Ports both CPU tiling paths: pixel-to-pixel
//! (`_default_process_tiling_ptp`, `src/develop/tiling.c:582-833`) and the
//! roi variant (`_default_process_tiling_roi`, `:839-1170`) with its
//! iterative fit (`:538-578`) and Nelder-Mead fallback (`:105-531`).
//! [`decide`] is the ptp-only entry (shape-equal regions); [`decide_roi`]
//! is the roi entry the render dispatches to when the regions differ or the
//! module carries `TILING_FULL_ROI` (`tiling.c:1187`).
//!
//! ptp byte math is `u64`/checked with `f64` shrink ratios (upstream
//! `float`; the hand-computed tests use exact-binary values). The roi path
//! keeps upstream's `f32` arithmetic for every budget/shrink/count formula,
//! because its tile counts and overlap feed a pixel gate against the
//! verbatim oracle.

// The roi port reproduces upstream's C conversions (f32/i32/i64/f64 mix)
// one for one; every cast here is a pinned transcription, not an accident.
#![allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{Roi as WireRoi, TilingReq};

/// darktable's give-up: past this many tiles it processes untiled
/// (`src/develop/tiling.c:81-84`; the `unrestricted` resource level, which
/// raises this to `2^30`, has no counterpart here).
pub const MAX_TILES: u64 = 10_000;

/// Below this factor tiling buys nothing (`src/develop/tiling.c:599-610`).
const NO_GAIN_FACTOR: f64 = 2.2;

/// Shrink-branch threshold: upstream's `0.333f` literal bit for bit
/// (`tiling.c:634,638`), widened to `f64` like the ratios it compares.
const SHRINK_BRANCH: f64 = 0.333f32 as f64;

/// Which upstream algorithm produced a [`TileGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileMode {
    /// `_default_process_tiling_ptp` (shape-equal, overlap on both sides).
    Ptp,
    /// `_default_process_tiling_roi` (arbitrary rois, no end-tile skip).
    Roi,
}

/// A tile: the good output it contributes, the full output `process` sees,
/// and the input it reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// Horizontal grid index.
    pub tx: u32,
    /// Vertical grid index.
    pub ty: u32,
    /// Good part in output coordinates. ptp trims the leading overlap;
    /// roi keeps the whole block (`oroi_good`, `tiling.c:1004-1010`).
    pub output: GeomRoi,
    /// Input region requested for the good part (`iroi_good`; ptp uses the
    /// full input tile). Plan output, not read by execution.
    pub good_input: GeomRoi,
    /// Full input region `process` reads (ptp: tile plus overlap; roi:
    /// `iroi_full`), frame-clamped.
    pub input: GeomRoi,
    /// Full output region `process` writes (ptp: the whole `wd x ht` tile;
    /// roi: `oroi_full`). The good part is a sub-rect at
    /// `output - process_output`.
    pub process_output: GeomRoi,
}

/// A tile grid: darktable's tile counts plus the executable tiles.
#[derive(Debug, Clone, PartialEq)]
pub struct TileGrid {
    /// Horizontal tile count (positions, skipped end-tiles included).
    pub tiles_x: u32,
    /// Vertical tile count.
    pub tiles_y: u32,
    /// Tiles to process; ptp end-tiles narrower than the overlap on both
    /// sides are left out, as upstream `continue`s past them (`tiling.c:733`).
    pub tiles: Vec<Tile>,
    /// Which tiling algorithm built the grid.
    pub mode: TileMode,
}

/// Tiling verdict for one module at one region pair.
#[derive(Debug, Clone, PartialEq)]
pub enum TilingDecision {
    /// Process the whole frame: it fits, tiling buys nothing, regions
    /// differ, or the grid gave up (upstream falls back to untiled
    /// processing in all these cases).
    NoTiling,
    /// Process per tile.
    Tiled(TileGrid),
}

/// Decides whole-frame vs tiled for the ptp path.
///
/// `frame_bytes` is one full frame (`width * height * bytes-per-pixel`);
/// `budget_bytes` is this pipe's memory budget;
/// `singlebuffer_floor` is this pipe's single-tile floor in bytes (see
/// [`crate::kinds::singlebuffer_floor`]). Both regions must be the
/// ptp shape (bitwise equal, `tiling.c:1187`); anything else answers
/// [`TilingDecision::NoTiling`] — callers dispatch the roi variant through
/// [`decide_roi`] instead (see module docs).
#[must_use]
pub fn decide(
    req: &TilingReq,
    roi_in: &GeomRoi,
    roi_out: &GeomRoi,
    frame_bytes: u64,
    budget_bytes: u64,
    singlebuffer_floor: u64,
) -> TilingDecision {
    if roi_in.is_empty() || roi_out.is_empty() {
        return TilingDecision::NoTiling;
    }
    // Ptp-only entry: the renderer routes bitwise-different regions and
    // `TILING_FULL_ROI` modules to [`decide_roi`] (upstream dispatch at
    // `tiling.c:1187`).
    let same_shape = roi_in.x == roi_out.x
        && roi_in.y == roi_out.y
        && roi_in.width == roi_out.width
        && roi_in.height == roi_out.height
        && roi_in.scale.to_bits() == roi_out.scale.to_bits();
    if !same_shape {
        return TilingDecision::NoTiling;
    }
    let factor = f64::from(req.factor.max(1.0));
    let maxbuf = f64::from(req.maxbuf.max(1.0));
    let frame = bytes_f64(frame_bytes);
    let budget = bytes_f64(budget_bytes);

    // Fit check (dt_tiling_piece_fits_host_memory, tiling.c:1923-1933).
    if factor * frame + bytes_f64(req.overhead) <= budget {
        return TilingDecision::NoTiling;
    }
    // No-gain gate (tiling.c:599-610).
    if factor < NO_GAIN_FACTOR && bytes_f64(req.overhead) < 0.2 * frame {
        return TilingDecision::NoTiling;
    }

    // Resident frames plus overhead come off the budget first
    // (tiling.c:613-615); the floor is zero.
    let resident = frame_bytes.saturating_mul(2).saturating_add(req.overhead);
    let available = bytes_f64(budget_bytes.saturating_sub(resident));
    // Upstream floors this at dt_get_singlebuffer_mem() (tiling.c:613-620);
    // the caller passes its kind's floor (a zero floor keeps the quotient).
    let singlebuffer = (available / factor).max(bytes_f64(singlebuffer_floor));

    let full_w = i64::from(roi_in.width);
    let full_h = i64::from(roi_in.height);
    let overlap = i64::from(req.overlap);
    let align = i64::from(req.align.max(1));
    let (width, height) =
        settle_tile_size(full_w, full_h, frame, maxbuf, singlebuffer, overlap, align);
    // Overlap rounds up to the alignment (tiling.c:674-675).
    let overlap_eff = if overlap % align == 0 {
        overlap
    } else {
        (overlap / align + 1) * align
    };

    // Good-part stride per tile, at least one pixel (tiling.c:678-679).
    let tile_wd = if width - 2 * overlap_eff > 0 {
        width - 2 * overlap_eff
    } else {
        1
    };
    let tile_ht = if height - 2 * overlap_eff > 0 {
        height - 2 * overlap_eff
    } else {
        1
    };

    // Tile counts (tiling.c:682-683).
    let tiles_x = if width < full_w {
        ceil_div(nonneg_u64(full_w), nonneg_u64(tile_wd))
    } else {
        1
    };
    let tiles_y = if height < full_h {
        ceil_div(nonneg_u64(full_h), nonneg_u64(tile_ht))
    } else {
        1
    };
    if tiles_x.saturating_mul(tiles_y) > MAX_TILES {
        return TilingDecision::NoTiling;
    }
    let plan = GridPlan {
        full_w,
        full_h,
        width,
        height,
        tile_wd,
        tile_ht,
        overlap: overlap_eff,
        tiles_x,
        tiles_y,
    };
    build_grid(roi_in, roi_out, &plan).map_or(TilingDecision::NoTiling, |tiles| {
        let (Ok(tiles_x), Ok(tiles_y)) = (u32::try_from(plan.tiles_x), u32::try_from(plan.tiles_y))
        else {
            return TilingDecision::NoTiling;
        };
        TilingDecision::Tiled(TileGrid {
            tiles_x,
            tiles_y,
            tiles,
            mode: TileMode::Ptp,
        })
    })
}

/// Shrinks the full frame to one tile: single-buffer shrink, overlap
/// squaring, then alignment rounding (`tiling.c:629-675`).
fn settle_tile_size(
    full_w: i64,
    full_h: i64,
    frame: f64,
    maxbuf: f64,
    singlebuffer: f64,
    overlap: i64,
    align: i64,
) -> (i64, i64) {
    let mut width = full_w;
    let mut height = full_h;
    // Shrink the tile while it exceeds the single buffer (tiling.c:629-646).
    if frame * maxbuf > singlebuffer {
        let scale = singlebuffer / (frame * maxbuf);
        if width < height && scale >= SHRINK_BRANCH {
            height = floor_i64(px_f64(height) * scale);
        } else if height <= width && scale >= SHRINK_BRANCH {
            width = floor_i64(px_f64(width) * scale);
        } else {
            let root = scale.sqrt();
            width = floor_i64(px_f64(width) * root);
            height = floor_i64(px_f64(height) * root);
        }
    }
    // Overlap-dominated tiles go square (tiling.c:652-658; the ptp path
    // applies no alignment here).
    if 3 * overlap > width || 3 * overlap > height {
        let side = floor_i64(px_f64(width.max(0) * height.max(0)).sqrt());
        width = side;
        height = side;
    }
    // Tile sizes round down to the alignment, but only when actually split
    // (tiling.c:670-671).
    if width < full_w {
        width = (width / align) * align;
    }
    if height < full_h {
        height = (height / align) * align;
    }
    (width, height)
}

/// Settled tile geometry handed to the grid builder.
struct GridPlan {
    full_w: i64,
    full_h: i64,
    width: i64,
    height: i64,
    tile_wd: i64,
    tile_ht: i64,
    overlap: i64,
    tiles_x: u64,
    tiles_y: u64,
}

/// Integer ceiling division; `b` is always positive here.
fn ceil_div(a: u64, b: u64) -> u64 {
    a.saturating_add(b.saturating_sub(1)) / b.max(1)
}

/// Non-negative pixel value to `u64`. Callers only pass values the shrink
/// and align steps keep at zero or above; the fallback degrades a truly
/// unexpected negative to an empty span.
fn nonneg_u64(px: i64) -> u64 {
    u64::try_from(px).unwrap_or(0)
}

/// Bytes to ratio math. Counts below 2^53 convert exactly; anything larger
/// (petabytes) loses low bits, harmless for a shrink ratio.
fn bytes_f64(bytes: u64) -> f64 {
    bytes as f64
}

/// Pixel dims and areas (bounded by 2^62) to ratio math; see [`bytes_f64`].
fn px_f64(px: i64) -> f64 {
    px as f64
}

/// Floored pixel value back to `i64`. Out-of-range or non-finite input
/// degrades to 0, which the give-up below turns into
/// [`TilingDecision::NoTiling`]; in-range values convert exactly.
fn floor_i64(value: f64) -> i64 {
    const LIMIT: f64 = 4_294_967_296.0;
    if !value.is_finite() || value < 0.0 || value >= LIMIT {
        return 0;
    }
    value.floor() as i64
}

/// Per-tile rects; [`None`] when a coordinate leaves `i32` (defensive: only
/// pathological rois near the `i32` edge hit this, and they degrade to
/// [`TilingDecision::NoTiling`]).
fn build_grid(roi_in: &GeomRoi, roi_out: &GeomRoi, plan: &GridPlan) -> Option<Vec<Tile>> {
    // Bounded by the give-up check before the plan was built.
    let nx = i64::try_from(plan.tiles_x).unwrap_or(0);
    let ny = i64::try_from(plan.tiles_y).unwrap_or(0);
    let mut tiles = Vec::new();
    for tx in 0..nx {
        // Last-column width clamps to the frame (tiling.c:727; the row leg is :730).
        let wd = if tx * plan.tile_wd + plan.width > plan.full_w {
            plan.full_w - tx * plan.tile_wd
        } else {
            plan.width
        };
        for ty in 0..ny {
            let ht = if ty * plan.tile_ht + plan.height > plan.full_h {
                plan.full_h - ty * plan.tile_ht
            } else {
                plan.height
            };
            // End-tiles narrower than the two-sided overlap are skipped
            // (tiling.c:733).
            if (wd <= 2 * plan.overlap && tx > 0) || (ht <= 2 * plan.overlap && ty > 0) {
                continue;
            }
            // Good part trims the leading overlap only; trailing margins
            // are overwritten by the next tile (tiling.c:780-790).
            let ox = if tx > 0 { plan.overlap } else { 0 };
            let oy = if ty > 0 { plan.overlap } else { 0 };
            let in_x = i64::from(roi_in.x) + tx * plan.tile_wd;
            let in_y = i64::from(roi_in.y) + ty * plan.tile_ht;
            let out_x = i64::from(roi_out.x) + tx * plan.tile_wd + ox;
            let out_y = i64::from(roi_out.y) + ty * plan.tile_ht + oy;
            let full_out_x = i64::from(roi_out.x) + tx * plan.tile_wd;
            let full_out_y = i64::from(roi_out.y) + ty * plan.tile_ht;
            let input = GeomRoi::new(
                i32::try_from(in_x).ok()?,
                i32::try_from(in_y).ok()?,
                i32::try_from(wd).ok()?,
                i32::try_from(ht).ok()?,
                roi_in.scale,
            )
            .ok()?;
            let output = GeomRoi::new(
                i32::try_from(out_x).ok()?,
                i32::try_from(out_y).ok()?,
                i32::try_from(wd - ox).ok()?,
                i32::try_from(ht - oy).ok()?,
                roi_out.scale,
            )
            .ok()?;
            let process_output = GeomRoi::new(
                i32::try_from(full_out_x).ok()?,
                i32::try_from(full_out_y).ok()?,
                i32::try_from(wd).ok()?,
                i32::try_from(ht).ok()?,
                roi_out.scale,
            )
            .ok()?;
            tiles.push(Tile {
                tx: u32::try_from(tx).ok()?,
                ty: u32::try_from(ty).ok()?,
                output,
                good_input: input,
                input,
                process_output,
            });
        }
    }
    Some(tiles)
}

/// Decides whole-frame vs tiled for the roi path
/// (`_default_process_tiling_roi`, `tiling.c:839-1170`).
///
/// `budget_bytes` is the pipe's available memory (upstream
/// `dt_get_available_pipe_mem`), `in_bytes`/`out_bytes` the two full planes'
/// byte counts, and `input_w`/`input_h` the pipe input buffer dimensions
/// (`pipe->iwidth/iheight`, the Nelder-Mead normalizer). `roi_in_for` is the
/// module's `modify_roi_in`; it may see and return negative sizes while the
/// simplex explores, exactly like the C callback. Any give-up (fit failure,
/// tile-count ceiling, malformed roi) answers [`TilingDecision::NoTiling`],
/// which the renderer executes as one whole-frame `process` call — the same
/// fallback upstream takes.
#[must_use]
pub fn decide_roi<F>(
    req: &TilingReq,
    roi_in: &GeomRoi,
    roi_out: &GeomRoi,
    in_bytes: u64,
    out_bytes: u64,
    budget_bytes: u64,
    singlebuffer_floor: u64,
    input_w: i32,
    input_h: i32,
    roi_in_for: F,
) -> TilingDecision
where
    F: Fn(WireRoi) -> WireRoi,
{
    if roi_in.is_empty() || roi_out.is_empty() || input_w <= 0 || input_h <= 0 {
        return TilingDecision::NoTiling;
    }
    let rin = wire_of(roi_in);
    let rout = wire_of(roi_out);
    let Some((tiles_x, tiles_y, tiles)) = try_decide_roi(
        req,
        rin,
        rout,
        in_bytes,
        out_bytes,
        budget_bytes,
        singlebuffer_floor,
        input_w,
        input_h,
        &roi_in_for,
    ) else {
        return TilingDecision::NoTiling;
    };
    let (Ok(tiles_x), Ok(tiles_y)) = (u32::try_from(tiles_x), u32::try_from(tiles_y)) else {
        return TilingDecision::NoTiling;
    };
    TilingDecision::Tiled(TileGrid {
        tiles_x,
        tiles_y,
        tiles,
        mode: TileMode::Roi,
    })
}

fn wire_of(roi: &GeomRoi) -> WireRoi {
    WireRoi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

fn geom_of(roi: &WireRoi) -> Option<GeomRoi> {
    GeomRoi::new(roi.x, roi.y, roi.width, roi.height, roi.scale).ok()
}

fn area_u64(roi: &WireRoi) -> Option<u64> {
    let width = u64::try_from(roi.width).ok()?;
    let height = u64::try_from(roi.height).ok()?;
    width.checked_mul(height)
}

#[expect(clippy::too_many_lines)] // one port of `_default_process_tiling_roi`; splitting would scatter its give-up branches
fn try_decide_roi<F>(
    req: &TilingReq,
    rin: WireRoi,
    rout: WireRoi,
    in_bytes: u64,
    out_bytes: u64,
    budget_bytes: u64,
    singlebuffer_floor: u64,
    input_w: i32,
    input_h: i32,
    roi_in_for: &F,
) -> Option<(i64, i64, Vec<Tile>)>
where
    F: Fn(WireRoi) -> WireRoi,
{
    let in_area = area_u64(&rin)?;
    let out_area = area_u64(&rout)?;
    let in_bpp = in_bytes / in_area.max(1);
    let out_bpp = out_bytes / out_area.max(1);
    let max_bpp = in_bpp.max(out_bpp);

    // Bounding-box fit check from `pixelpipe_hb.c:1851-1859`: tiling only
    // when the largest plane cannot fit.
    let m_w = u64::try_from(rin.width.max(rout.width)).ok()?;
    let m_h = u64::try_from(rin.height.max(rout.height)).ok()?;
    let total = req.factor * (m_w as f32) * (m_h as f32) * (max_bpp as f32) + (req.overhead as f32);
    if !total.is_finite() || total < 0.0 || total as u64 <= budget_bytes {
        return None;
    }

    // No-gain gate (`tiling.c:876-882`), left-associative like the C
    // expression `0.2f * width * height * max_bpp`.
    let max_bpp_f = max_bpp as f32;
    if req.factor < 2.2f32
        && (req.overhead as f32) < 0.2f32 * (rin.width as f32) * (rin.height as f32) * max_bpp_f
    {
        return None;
    }

    // available = pipe memory - both resident planes - overhead, floored at
    // zero (`tiling.c:886-893`). The subtraction order is upstream's.
    let out_plane = (rout.width as f32) * (rout.height as f32) * (out_bpp as f32);
    let in_plane = (rin.width as f32) * (rin.height as f32) * (in_bpp as f32);
    let available = ((budget_bytes as f32) - out_plane - in_plane - (req.overhead as f32)).max(0.0);
    let factor = req.factor.max(1.0);
    let maxbuf = req.maxbuf.max(1.0);
    let singlebuffer = (available / factor).max(singlebuffer_floor as f32);

    let area_ratio =
        ((rin.width as f32) * (rin.height as f32)) / ((rout.width as f32) * (rout.height as f32));
    let fullscale = (rin.scale / rout.scale).max(area_ratio.sqrt());
    if !fullscale.is_finite() || fullscale <= 0.0 {
        return None;
    }
    let delta = ceil_i64(fullscale.ceil())?;
    let inacc = 5 * delta;
    let align = i64::from(req.align.max(1));
    let overlap_req = i64::from(req.overlap);

    let mut width = i64::from(rin.width.max(rout.width));
    let mut height = i64::from(rin.height.max(rout.height));
    let body = (width as f32) * (height as f32) * max_bpp_f * maxbuf;
    if body > singlebuffer {
        let scale = singlebuffer / body;
        let scaled_h = (height as f32) * scale;
        let scaled_w = (width as f32) * scale;
        if width < height && scale >= SHRINK_BRANCH as f32 {
            height = align_down(floor_i64_checked(scaled_h)?, align);
        } else if height <= width && scale >= SHRINK_BRANCH as f32 {
            width = align_down(floor_i64_checked(scaled_w)?, align);
        } else {
            let shrink_root = scale.sqrt();
            let root_w = (width as f32) * shrink_root;
            let root_h = (height as f32) * shrink_root;
            width = align_down(floor_i64_checked(root_w)?, align);
            height = align_down(floor_i64_checked(root_h)?, align);
        }
    }
    // Overlap-dominated tiles go square (`tiling.c:936-942`).
    if 3 * overlap_req > width || 3 * overlap_req > height {
        let side_f = ((width as f32) * (height as f32)).sqrt();
        let side = align_down(floor_i64_checked(side_f)?, align);
        width = side;
        height = side;
    }

    // overlap_in needs alignment; `_align_up` adds `a` even when already
    // aligned, which is why overlap 4 / align 1 becomes 5 upstream.
    let overlap_in = align_up(overlap_req, align);
    let overlap_out = ceil_i64((overlap_in as f32) / fullscale)?;

    let ceil_div = |larger: i32, denom: i64| -> Option<i64> {
        ceil_i64((larger as f32) / (denom.max(1) as f32))
    };
    let tiles_x = if rin.width > rout.width {
        if width < i64::from(rin.width) {
            ceil_div(rin.width, width - 2 * overlap_in - inacc)?
        } else {
            1
        }
    } else if width < i64::from(rout.width) {
        ceil_div(rout.width, width - 2 * overlap_out)?
    } else {
        1
    };
    let tiles_y = if rin.height > rout.height {
        if height < i64::from(rin.height) {
            ceil_div(rin.height, height - 2 * overlap_in - inacc)?
        } else {
            1
        }
    } else if height < i64::from(rout.height) {
        ceil_div(rout.height, height - 2 * overlap_out)?
    } else {
        1
    };
    if tiles_x.saturating_mul(tiles_y) > i64::try_from(MAX_TILES).ok()? {
        return None;
    }

    let tile_wd = align_up(div_ceil(i64::from(rout.width), tiles_x), align);
    let tile_ht = align_up(div_ceil(i64::from(rout.height), tiles_y), align);
    let mut tiles = Vec::new();
    for tx in 0..tiles_x {
        let wd = if (tx + 1) * tile_wd > i64::from(rout.width) {
            i64::from(rout.width) - tx * tile_wd
        } else {
            tile_wd
        };
        if wd <= 0 {
            return None;
        }
        for ty in 0..tiles_y {
            let ht = if (ty + 1) * tile_ht > i64::from(rout.height) {
                i64::from(rout.height) - ty * tile_ht
            } else {
                tile_ht
            };
            if ht <= 0 {
                return None;
            }
            let og_x = i64::from(rout.x) + tx * tile_wd;
            let og_y = i64::from(rout.y) + ty * tile_ht;
            let og = WireRoi::new(
                i32::try_from(og_x).ok()?,
                i32::try_from(og_y).ok()?,
                i32::try_from(wd).ok()?,
                i32::try_from(ht).ok()?,
                rout.scale,
            );
            let mut ig = roi_in_for(og);
            // Clamp iroi_good to roi_in (`tiling.c:1016-1019`).
            let ix = i64::from(ig.x).max(i64::from(rin.x));
            let iy = i64::from(ig.y).max(i64::from(rin.y));
            let iw = i64::from(ig.width).min(i64::from(rin.x) + i64::from(rin.width) - ix);
            let ih = i64::from(ig.height).min(i64::from(rin.y) + i64::from(rin.height) - iy);
            if iw <= 0 || ih <= 0 {
                return None;
            }
            ig = WireRoi::new(
                i32::try_from(ix).ok()?,
                i32::try_from(iy).ok()?,
                i32::try_from(iw).ok()?,
                i32::try_from(ih).ok()?,
                ig.scale,
            );
            // First estimate of iroi_full (`tiling.c:1025-1043`).
            let new_x =
                align_close(i64::from(ig.x) - overlap_in - delta, align).max(i64::from(rin.x));
            let new_y =
                align_close(i64::from(ig.y) - overlap_in - delta, align).max(i64::from(rin.y));
            let new_w = align_up(
                i64::from(ig.width) + overlap_in + delta + (i64::from(ig.x) - new_x),
                align,
            )
            .min(i64::from(rin.x) + i64::from(rin.width) - new_x);
            let new_h = align_up(
                i64::from(ig.height) + overlap_in + delta + (i64::from(ig.y) - new_y),
                align,
            )
            .min(i64::from(rin.y) + i64::from(rin.height) - new_y);
            if new_w <= 0 || new_h <= 0 {
                return None;
            }
            let iroi_full = WireRoi::new(
                i32::try_from(new_x).ok()?,
                i32::try_from(new_y).ok()?,
                i32::try_from(new_w).ok()?,
                i32::try_from(new_h).ok()?,
                ig.scale,
            );
            let fitted =
                fit_output_to_input_roi(iroi_full, og, delta, input_w, input_h, roi_in_for)?;
            // Cover oroi_good, then clamp to roi_out (`tiling.c:1067-1089`).
            let ox = i64::from(fitted.x).min(i64::from(og.x));
            let oy = i64::from(fitted.y).min(i64::from(og.y));
            let ow = i64::from(fitted.width).max(i64::from(og.x) + i64::from(og.width) - ox);
            let oh = i64::from(fitted.height).max(i64::from(og.y) + i64::from(og.height) - oy);
            let ox = ox.max(i64::from(rout.x));
            let oy = oy.max(i64::from(rout.y));
            let ow = ow.min(i64::from(rout.x) + i64::from(rout.width) - ox);
            let oh = oh.min(i64::from(rout.y) + i64::from(rout.height) - oy);
            if ow <= 0 || oh <= 0 {
                return None;
            }
            let oroi_full = WireRoi::new(
                i32::try_from(ox).ok()?,
                i32::try_from(oy).ok()?,
                i32::try_from(ow).ok()?,
                i32::try_from(oh).ok()?,
                rout.scale,
            );
            // Final iroi_full = modify_roi_in(oroi_full), clamped.
            let final_in = roi_in_for(oroi_full);
            let fx = i64::from(final_in.x).max(i64::from(rin.x));
            let fy = i64::from(final_in.y).max(i64::from(rin.y));
            let fw = i64::from(final_in.width).min(i64::from(rin.x) + i64::from(rin.width) - fx);
            let fh = i64::from(final_in.height).min(i64::from(rin.y) + i64::from(rin.height) - fy);
            if fw <= 0 || fh <= 0 {
                return None;
            }
            let input = geom_of(&WireRoi::new(
                i32::try_from(fx).ok()?,
                i32::try_from(fy).ok()?,
                i32::try_from(fw).ok()?,
                i32::try_from(fh).ok()?,
                final_in.scale,
            ))?;
            let good_input = geom_of(&ig)?;
            let output = geom_of(&og)?;
            let process_output = geom_of(&oroi_full)?;
            tiles.push(Tile {
                tx: u32::try_from(tx).ok()?,
                ty: u32::try_from(ty).ok()?,
                output,
                good_input,
                input,
                process_output,
            });
        }
    }
    Some((tiles_x, tiles_y, tiles))
}

/// `_fit_output_to_input_roi` (`tiling.c:538-578`): ten corrective probes,
/// then the simplex fallback.
fn fit_output_to_input_roi<F>(
    iroi: WireRoi,
    mut oroi: WireRoi,
    delta: i64,
    input_w: i32,
    input_h: i32,
    roi_in_for: &F,
) -> Option<WireRoi>
where
    F: Fn(WireRoi) -> WireRoi,
{
    let saved = oroi;
    let mut probe = roi_in_for(oroi);
    let mut iter = 10;
    while differs(&probe, &iroi, delta) && iter > 0 {
        let scale = oroi.scale / iroi.scale;
        oroi.x =
            float_to_i32(oroi.x as f32 + (i64::from(iroi.x) - i64::from(probe.x)) as f32 * scale);
        oroi.y =
            float_to_i32(oroi.y as f32 + (i64::from(iroi.y) - i64::from(probe.y)) as f32 * scale);
        oroi.width = float_to_i32(
            oroi.width as f32 + (i64::from(iroi.width) - i64::from(probe.width)) as f32 * scale,
        );
        oroi.height = float_to_i32(
            oroi.height as f32 + (i64::from(iroi.height) - i64::from(probe.height)) as f32 * scale,
        );
        probe = roi_in_for(oroi);
        iter -= 1;
    }
    if iter > 0 {
        return Some(oroi);
    }
    // Upstream restores the pre-iteration roi before the simplex; without
    // this the simplex would start from the last failed correction.
    oroi = saved;
    nm_fit(iroi, &mut oroi, delta, input_w, input_h, roi_in_for)
}

fn differs(a: &WireRoi, b: &WireRoi, delta: i64) -> bool {
    (i64::from(a.x) - i64::from(b.x)).abs() > delta
        || (i64::from(a.y) - i64::from(b.y)).abs() > delta
        || (i64::from(a.width) - i64::from(b.width)).abs() > delta
        || (i64::from(a.height) - i64::from(b.height)).abs() > delta
}

/// `_nm_fit_output_to_input_roi` (`tiling.c:507-531`).
///
/// Upstream writes the simplex's best vertex back into `start` only under
/// `DT_TILING_DEBUG`; production builds leave `start` untouched and then
/// quantize the original `oroi` through the float/double round trip. This
/// port keeps that observable behavior; the simplex still runs because its
/// iteration count decides success (`1001 > maxiter` = give up).
fn nm_fit<F>(
    iroi: WireRoi,
    oroi: &mut WireRoi,
    delta: i64,
    input_w: i32,
    input_h: i32,
    roi_in_for: &F,
) -> Option<WireRoi>
where
    F: Fn(WireRoi) -> WireRoi,
{
    let iw = input_w.max(1);
    let ih = input_h.max(1);
    let start = [
        (oroi.x as f32 / iw as f32) as f64,
        (oroi.y as f32 / ih as f32) as f64,
        (oroi.width as f32 / iw as f32) as f64,
        (oroi.height as f32 / ih as f32) as f64,
    ];
    let epsilon = delta as f64 / f64::from(iw.min(ih));
    // Upstream's probe starts from `*oroi`, so its scale is the output roi's
    // scale, not the wanted input roi's.
    let oroi_scale = oroi.scale;
    let objective = |x: [f64; 4]| nm_fitness(x, iroi, oroi_scale, iw, ih, roi_in_for);
    let iter = simplex(&start, epsilon, 1000, objective);
    oroi.x = double_to_i32(start[0] * f64::from(iw));
    oroi.y = double_to_i32(start[1] * f64::from(ih));
    oroi.width = double_to_i32(start[2] * f64::from(iw));
    oroi.height = double_to_i32(start[3] * f64::from(ih));
    if iter <= 1000 { Some(*oroi) } else { None }
}

/// `_nm_fitness` (`tiling.c:105-134`): squared differences of the probed
/// input roi from the wanted one.
fn nm_fitness<F>(
    x: [f64; 4],
    iroi: WireRoi,
    oroi_scale: f32,
    iw: i32,
    ih: i32,
    roi_in_for: &F,
) -> f64
where
    F: Fn(WireRoi) -> WireRoi,
{
    let test = WireRoi::new(
        double_to_i32(x[0] * f64::from(iw)),
        double_to_i32(x[1] * f64::from(ih)),
        double_to_i32(x[2] * f64::from(iw)),
        double_to_i32(x[3] * f64::from(ih)),
        oroi_scale,
    );
    let probe = roi_in_for(test);
    let mut fitness = 0.0;
    for (a, b) in [
        (probe.x, iroi.x),
        (probe.y, iroi.y),
        (probe.width, iroi.width),
        (probe.height, iroi.height),
    ] {
        let d = (i64::from(a) - i64::from(b)) as f64;
        fitness += d * d;
    }
    fitness
}

// We use a Nelder-Mead simplex algorithm based on an implementation of
// Michael F. Hutt. It is covered by the following copyright notice:
//
// Program: nmsimplex.c
// Author : Michael F. Hutt
// http://www.mikehutt.com
// 11/3/97
//
// An implementation of the Nelder-Mead simplex method.
//
// Copyright (c) 1997-2011 <Michael F. Hutt>
//
// Permission is hereby granted, free of charge, to any person obtaining
// a copy of this software and associated documentation files (the
// "Software"), to deal in the Software without restriction, including
// without limitation the rights to use, copy, modify, merge, publish,
// distribute, sublicense, and/or sell copies of the Software, and to
// permit persons to whom the Software is furnished to do so, subject to
// the following conditions:
//
// The above copyright notice and this permission notice shall be
// included in all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
// EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
// MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
// NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
// LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
// OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
// WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
//
// `_simplex` (`tiling.c:140-504`), transcribed with the same iteration
// accounting: a break returns the converged iteration, a run to the end
// returns `maxiter + 1` (1001), which [`nm_fit`] treats as failure.
#[expect(
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::needless_range_loop,
    clippy::too_many_lines
)] // fixed 4-simplex, every index is a literal or loop bound
fn simplex<O: Fn([f64; 4]) -> f64>(
    start: &[f64; 4],
    epsilon: f64,
    maxiter: usize,
    objective: O,
) -> usize {
    const N: usize = 4;
    const ALPHA: f64 = 1.0;
    const BETA: f64 = 0.5;
    const GAMMA: f64 = 2.0;
    let mut v = [[0.0f64; N]; N + 1];
    let mut f = [0.0f64; N + 1];
    let n = N as f64;
    let pn = (n + 1.0).sqrt() - 1.0 + n;
    let pn = pn / (n * 2.0f64.sqrt());
    let qn = ((n + 1.0).sqrt() - 1.0) / (n * 2.0f64.sqrt());
    v[0] = *start;
    for i in 1..=N {
        for j in 0..N {
            v[i][j] = start[j] + if i - 1 == j { pn } else { qn };
        }
    }
    for j in 0..=N {
        f[j] = objective(v[j]);
    }
    let mut itr = 1;
    while itr <= maxiter {
        let mut vg = 0;
        for j in 0..=N {
            if f[j] > f[vg] {
                vg = j;
            }
        }
        let mut vs = 0;
        for j in 0..=N {
            if f[j] < f[vs] {
                vs = j;
            }
        }
        let mut vh = vs;
        for j in 0..=N {
            if f[j] > f[vh] && f[j] < f[vg] {
                vh = j;
            }
        }
        let mut vm = [0.0f64; N];
        for j in 0..N {
            let mut cent = 0.0;
            for m in 0..=N {
                if m != vg {
                    cent += v[m][j];
                }
            }
            vm[j] = cent / n;
        }
        let mut vr = [0.0f64; N];
        for j in 0..N {
            vr[j] = vm[j] + ALPHA * (vm[j] - v[vg][j]);
        }
        let fr = objective(vr);
        if fr < f[vh] && fr >= f[vs] {
            v[vg] = vr;
            f[vg] = fr;
        }
        if fr < f[vs] {
            let mut ve = [0.0f64; N];
            for j in 0..N {
                ve[j] = vm[j] + GAMMA * (vr[j] - vm[j]);
            }
            let fe = objective(ve);
            if fe < fr {
                v[vg] = ve;
                f[vg] = fe;
            } else {
                v[vg] = vr;
                f[vg] = fr;
            }
        }
        if fr >= f[vh] {
            let mut vc = [0.0f64; N];
            if fr < f[vg] && fr >= f[vh] {
                for j in 0..N {
                    vc[j] = vm[j] + BETA * (vr[j] - vm[j]);
                }
            } else {
                for j in 0..N {
                    vc[j] = vm[j] - BETA * (vm[j] - v[vg][j]);
                }
            }
            let fc = objective(vc);
            if fc < f[vg] {
                v[vg] = vc;
                f[vg] = fc;
            } else {
                for row in 0..=N {
                    if row != vs {
                        for j in 0..N {
                            v[row][j] = v[vs][j] + (v[row][j] - v[vs][j]) / 2.0;
                        }
                    }
                }
                f[vg] = objective(v[vg]);
                f[vh] = objective(v[vh]);
            }
        }
        let mut fsum = 0.0;
        for value in &f {
            fsum += value;
        }
        let favg = fsum / (n + 1.0);
        let mut s = 0.0;
        for value in &f {
            let d = value - favg;
            s += d * d / n;
        }
        if s.sqrt() < epsilon {
            break;
        }
        itr += 1;
    }
    itr
}

fn float_to_i32(value: f32) -> i32 {
    if value.is_finite() { value as i32 } else { 0 }
}

fn double_to_i32(value: f64) -> i32 {
    if value.is_finite() { value as i32 } else { 0 }
}

fn floor_i64_checked(value: f32) -> Option<i64> {
    if !value.is_finite() || value < 0.0 || value > 9_007_199_254_740_992.0 {
        return None;
    }
    Some(value.floor() as i64)
}

fn ceil_i64(value: f32) -> Option<i64> {
    if !value.is_finite() || value < 0.0 || value > 9_007_199_254_740_992.0 {
        return None;
    }
    Some(value.ceil() as i64)
}

fn align_up(n: i64, a: i64) -> i64 {
    n + a - (n % a)
}

fn align_down(n: i64, a: i64) -> i64 {
    n - (n % a)
}

fn align_close(n: i64, a: i64) -> i64 {
    let off = n % a;
    let shift = if off > a / 2 { a - off } else { -off };
    n + shift
}

fn div_ceil(a: i64, b: i64) -> i64 {
    if a % b == 0 { a / b } else { a / b + 1 }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{ModuleFlags, Roi as WireRoi, TilingReq};

    use super::{MAX_TILES, SHRINK_BRANCH, TileMode, TilingDecision, decide, decide_roi};

    /// 16 bytes per float32 RGBA pixel.
    const BPP: u64 = 16;

    fn geom(x: i32, y: i32, w: i32, h: i32) -> GeomRoi {
        GeomRoi::new(x, y, w, h, 1.0).unwrap()
    }

    fn req(factor: f32, overlap: u32, align: u32) -> TilingReq {
        TilingReq {
            factor,
            maxbuf: 1.0,
            overhead: 0,
            overlap,
            align,
        }
    }

    /// Unwraps a tiled verdict for tests (owned: temporaries cannot lend).
    fn tiled(decision: TilingDecision) -> Option<super::TileGrid> {
        match decision {
            TilingDecision::Tiled(grid) => Some(grid),
            TilingDecision::NoTiling => None,
        }
    }

    #[test]
    fn shrink_branch_matches_upstream_literal() {
        // Upstream compares against the `0.333f` literal (tiling.c:634,638),
        // which is not 1/3: pin the widened value and its distance below it.
        const { assert!(SHRINK_BRANCH < 1.0 / 3.0) };
        assert_eq!(SHRINK_BRANCH, f64::from(0.333f32));
    }

    #[test]
    fn fitting_frame_and_default_request_stay_untiled() {
        let roi = geom(0, 0, 100, 100);
        let frame = 100 * 100 * BPP;
        // Default request: factor 1 + 100*100/100*100 = 2.
        let wire = WireRoi::new(0, 0, 100, 100, 1.0);
        let default = TilingReq::default_for(&wire, &wire, ModuleFlags::empty());
        assert_eq!(default.factor, 2.0);
        // Fits: 2 * 160_000 = 320_000 <= 1_000_000.
        assert_eq!(
            decide(&default, &roi, &roi, frame, 1_000_000, 0),
            TilingDecision::NoTiling
        );
        // Even past the fit check the no-gain gate (factor 2 < 2.2) keeps
        // default requests untiled: 320_000 > 200_000 yet NoTiling.
        assert_eq!(
            decide(&default, &roi, &roi, frame, 200_000, 0),
            TilingDecision::NoTiling
        );
    }

    #[test]
    fn wide_frame_splits_into_two_x_tiles() {
        // Frame 1000x100, one frame = 1_600_000 bytes, factor 5.
        // Fits? 5 * 1_600_000 = 8_000_000 > 7_200_000: no.
        // Gate? factor 5 >= 2.2: tiling proceeds.
        // available = 7_200_000 - 2 * 1_600_000 = 4_000_000.
        // singlebuffer = 4_000_000 / 5 = 800_000.
        // scale = 800_000 / 1_600_000 = 0.5 (>= 0.333, height <= width):
        // width = floor(1000 * 0.5) = 500, height stays 100.
        // align 1: unchanged. overlap 0: tile stride 500x100.
        // tiles_x = ceil(1000 / 500) = 2, tiles_y = 1.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(&req(5.0, 0, 1), &roi, &roi, frame, 7_200_000, 0)).unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (2, 1));
        assert_eq!(grid.tiles.len(), 2);
        assert_eq!(grid.tiles[0].output, geom(0, 0, 500, 100));
        assert_eq!(grid.tiles[0].input, geom(0, 0, 500, 100));
        assert_eq!(grid.tiles[1].output, geom(500, 0, 500, 100));
        assert_eq!(grid.tiles[1].input, geom(500, 0, 500, 100));
    }

    #[test]
    fn square_frame_splits_both_ways() {
        // Frame 1000x1000, one frame = 16_000_000 bytes, factor 5.
        // Fits? 5 * 16_000_000 = 80_000_000 > 52_000_000: no.
        // available = 52_000_000 - 32_000_000 = 20_000_000.
        // singlebuffer = 20_000_000 / 5 = 4_000_000.
        // scale = 4_000_000 / 16_000_000 = 0.25 (< 0.333): both shrink by
        // sqrt(0.25) = 0.5: 500x500. tiles 2x2.
        let roi = geom(0, 0, 1000, 1000);
        let frame = 1000 * 1000 * BPP;
        let grid = tiled(decide(&req(5.0, 0, 1), &roi, &roi, frame, 52_000_000, 0)).unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (2, 2));
        assert_eq!(grid.tiles.len(), 4);
        assert_eq!(grid.tiles[0].output, geom(0, 0, 500, 500));
        assert_eq!(grid.tiles[1].output, geom(0, 500, 500, 500));
        assert_eq!(grid.tiles[2].output, geom(500, 0, 500, 500));
        assert_eq!(grid.tiles[3].output, geom(500, 500, 500, 500));
        for tile in &grid.tiles {
            assert_eq!(tile.input, tile.output);
        }
    }

    #[test]
    fn aligned_tiles_land_on_the_grid() {
        // Same budget as the two-tile case, but align 16: width 500 rounds
        // down to (500 / 16) * 16 = 496. tiles_x = ceil(1000 / 496) = 3:
        // widths min(496, 1000 - tx * 496): 496, 496, 8.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(&req(5.0, 0, 16), &roi, &roi, frame, 7_200_000, 0)).unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (3, 1));
        assert_eq!(grid.tiles.len(), 3);
        for tile in &grid.tiles {
            assert_eq!(tile.input.x % 16, 0, "tile at {}", tile.input.x);
        }
        assert_eq!(grid.tiles[0].input, geom(0, 0, 496, 100));
        assert_eq!(grid.tiles[1].input, geom(496, 0, 496, 100));
        assert_eq!(grid.tiles[2].input, geom(992, 0, 8, 100));
    }

    #[test]
    fn overlap_widens_input_and_trims_leading_good_part() {
        // Same budget, overlap 8: tile width 500, stride 500 - 16 = 484.
        // tiles_x = ceil(1000 / 484) = 3.
        // tx0: input (0, 500), good (0, 500) — no leading trim.
        // tx1: input (484, 500), good (492, 492) — leading 8 trimmed.
        // tx2: input (968, 32), good (976, 24). 32 > 2 * 8: processed.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(&req(5.0, 8, 1), &roi, &roi, frame, 7_200_000, 0)).unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (3, 1));
        assert_eq!(grid.tiles.len(), 3);
        assert_eq!(grid.tiles[0].input, geom(0, 0, 500, 100));
        assert_eq!(grid.tiles[0].output, geom(0, 0, 500, 100));
        assert_eq!(grid.tiles[1].input, geom(484, 0, 500, 100));
        assert_eq!(grid.tiles[1].output, geom(492, 0, 492, 100));
        assert_eq!(grid.tiles[2].input, geom(968, 0, 32, 100));
        assert_eq!(grid.tiles[2].output, geom(976, 0, 24, 100));
    }

    #[test]
    fn narrow_end_tiles_are_skipped() {
        // Frame 100x100, one frame = 160_000 bytes, factor 5, overlap 8.
        // Budget 370_000: fits? 800_000 > 370_000: no.
        // available = 370_000 - 320_000 = 50_000; singlebuffer = 10_000.
        // scale = 10_000 / 160_000 = 0.0625 (< 0.333): both shrink by
        // sqrt(0.0625) = 0.25: 25x25. Square check: 3 * 8 = 24 < 25: kept.
        // Stride 25 - 16 = 9; counts ceil(100 / 9) = 12 per side.
        // Columns/rows 10..12 are 10 and 1 wide (<= 16 past the first):
        // skipped. 10x10 = 100 tiles stay; row/col 9 clamps to 19 wide
        // (100 - 9 * 9), the rest are full 25.
        let roi = geom(0, 0, 100, 100);
        let frame = 100 * 100 * BPP;
        let grid = tiled(decide(&req(5.0, 8, 1), &roi, &roi, frame, 370_000, 0)).unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (12, 12));
        assert_eq!(grid.tiles.len(), 100);
        for tile in &grid.tiles {
            assert!(tile.tx < 10 && tile.ty < 10);
            let expect_wd = if tile.tx < 9 { 25 } else { 19 };
            let expect_ht = if tile.ty < 9 { 25 } else { 19 };
            assert_eq!(
                (tile.input.width, tile.input.height),
                (expect_wd, expect_ht)
            );
        }
        assert_eq!(grid.tiles[0].input, geom(0, 0, 25, 25));
        assert_eq!(grid.tiles[0].output, geom(0, 0, 25, 25));
    }

    #[test]
    fn tiny_budget_gives_up_to_untiled() {
        // available hits zero, tiles shrink to 1px, 1000x100 positions top
        // MAX_TILES: upstream falls back to untiled processing, so do we.
        const { assert!(MAX_TILES == 10_000) };
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        assert_eq!(
            decide(&req(5.0, 0, 1), &roi, &roi, frame, 1_000, 0),
            TilingDecision::NoTiling
        );
    }

    #[test]
    fn mismatched_or_empty_regions_stay_untiled() {
        let roi = geom(0, 0, 100, 100);
        let frame = 100 * 100 * BPP;
        // Shape mismatch: `decide` is ptp-only; the renderer routes it to
        // `decide_roi` (`tiling.c:1187`).
        let other = geom(0, 0, 50, 50);
        assert_eq!(
            decide(&req(5.0, 0, 1), &roi, &other, frame, 1_000, 0),
            TilingDecision::NoTiling
        );
        // Scale mismatch counts too (bitwise dispatch, tiling.c:1187).
        let rescaled = GeomRoi::new(0, 0, 100, 100, 0.5).unwrap();
        assert_eq!(
            decide(&req(5.0, 0, 1), &roi, &rescaled, frame, 1_000, 0),
            TilingDecision::NoTiling
        );
        // Empty regions have nothing to split.
        let empty = geom(0, 0, 0, 0);
        assert_eq!(
            decide(&req(5.0, 0, 1), &empty, &empty, 0, 1_000, 0),
            TilingDecision::NoTiling
        );
    }

    #[test]
    fn floor_below_quotient_changes_nothing() {
        // Same hand-computed case as `wide_frame_splits_into_two_x_tiles`
        // (singlebuffer 800_000): a 700_000 floor loses to the quotient.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(
            &req(5.0, 0, 1),
            &roi,
            &roi,
            frame,
            7_200_000,
            700_000,
        ))
        .unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (2, 1));
        assert_eq!(grid.tiles.len(), 2);
    }

    #[test]
    fn floor_above_quotient_grows_the_tile() {
        // Same case, but the floor (1_200_000) beats the quotient (800_000):
        // scale = 1_200_000 / 1_600_000 = 0.75, width = floor(1000 * 0.75)
        // = 750, stride 750, tiles_x = ceil(1000 / 750) = 2 with the last
        // tile clamped to 250.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(
            &req(5.0, 0, 1),
            &roi,
            &roi,
            frame,
            7_200_000,
            1_200_000,
        ))
        .unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (2, 1));
        assert_eq!(grid.tiles.len(), 2);
        assert_eq!(grid.tiles[0].input, geom(0, 0, 750, 100));
        assert_eq!(grid.tiles[1].input, geom(750, 0, 250, 100));
    }

    #[test]
    fn floor_covering_the_frame_yields_one_tile() {
        // A floor at the full frame size (1_600_000): scale = 1.0, no
        // shrink, one tile covering the frame.
        let roi = geom(0, 0, 1000, 100);
        let frame = 1000 * 100 * BPP;
        let grid = tiled(decide(
            &req(5.0, 0, 1),
            &roi,
            &roi,
            frame,
            7_200_000,
            1_600_000,
        ))
        .unwrap();
        assert_eq!((grid.tiles_x, grid.tiles_y), (1, 1));
        assert_eq!(grid.tiles.len(), 1);
        assert_eq!(grid.tiles[0].input, geom(0, 0, 1000, 100));
    }

    fn roi_req() -> TilingReq {
        req(8.0, 4, 1)
    }

    fn identity(rout: WireRoi) -> WireRoi {
        rout
    }

    #[test]
    fn roi_grid_keeps_full_good_blocks_and_processes_full_outputs() {
        // 64x48, factor 8, 100 KB budget, 20 KB single-buffer floor: the
        // oracle-vs-product gate pins the exact fields; here we pin the ROI
        // shape rules — no leading trim, no end-tile skip, and a process
        // output at least as large as the good part.
        let rin = geom(0, 0, 64, 48);
        let rout = geom(0, 0, 64, 48);
        let in_bytes = 64 * 48 * BPP;
        let decision = decide_roi(
            &roi_req(),
            &rin,
            &rout,
            in_bytes,
            in_bytes,
            100_000,
            20_000,
            64,
            48,
            identity,
        );
        let grid = tiled(decision).expect("tiles");
        assert_eq!(grid.mode, TileMode::Roi);
        assert_ne!(grid.tiles.len(), 0);
        for tile in &grid.tiles {
            assert!(tile.output.width > 0 && tile.output.height > 0);
            assert!(tile.process_output.width >= tile.output.width);
            assert!(tile.process_output.height >= tile.output.height);
            assert!(tile.input.width >= tile.good_input.width);
            assert!(tile.input.height >= tile.good_input.height);
        }
    }

    #[test]
    fn roi_no_gain_default_request_falls_back_like_upstream() {
        // The default callback factor for an identity roi is 2.0 (<2.2), so
        // the roi function gives up even with a tiny budget.
        let roi = geom(0, 0, 64, 48);
        let wire = WireRoi::new(0, 0, 64, 48, 1.0);
        let default = TilingReq::default_for(&wire, &wire, ModuleFlags::TILING_FULL_ROI);
        let bytes = 64 * 48 * BPP;
        assert_eq!(
            decide_roi(
                &default, &roi, &roi, bytes, bytes, 1_000, 0, 64, 48, identity
            ),
            TilingDecision::NoTiling
        );
    }

    #[test]
    fn roi_tile_ceiling_gives_up() {
        // 128x96 with zero available memory asks for 128*96 one-pixel
        // positions > MAX_TILES; upstream and the product fall back.
        let roi = geom(0, 0, 128, 96);
        let bytes = 128 * 96 * BPP;
        assert_eq!(
            decide_roi(
                &roi_req(),
                &roi,
                &roi,
                bytes,
                bytes,
                1_000,
                0,
                128,
                96,
                identity
            ),
            TilingDecision::NoTiling
        );
    }

    #[test]
    fn roi_alignment_helpers_keep_upstream_quirks() {
        // `_align_up(n, a) = n + a - (n % a)`: an already aligned n still
        // gains a whole `a`. This is why overlap 4 / align 1 becomes 5.
        assert_eq!(super::align_up(8, 8), 16);
        assert_eq!(super::align_up(4, 1), 5);
        assert_eq!(super::align_down(13, 8), 8);
        assert_eq!(super::align_close(13, 8), 16);
        assert_eq!(super::align_close(12, 8), 8);
    }

    #[test]
    fn roi_nm_path_quantizes_the_starting_oroi() {
        // A callback that ignores its argument keeps the simple loop from
        // converging; the simplex runs, then upstream's production behavior
        // (no debug-only best-vertex writeback) quantizes the original oroi.
        let fixed = WireRoi::new(1, 2, 3, 4, 1.0);
        let rin = geom(0, 0, 64, 48);
        let rout = geom(0, 0, 64, 48);
        let bytes = 64 * 48 * BPP;
        let callback = move |_rout: WireRoi| fixed;
        let decision = decide_roi(
            &roi_req(),
            &rin,
            &rout,
            bytes,
            bytes,
            100_000,
            20_000,
            64,
            48,
            callback,
        );
        // The fixed roi clamps to a 3x4 input; whatever the fit decides, the
        // grid either falls back or yields tiles whose input is that clamp.
        if let TilingDecision::Tiled(grid) = decision {
            for tile in &grid.tiles {
                assert!(tile.input.width <= 3 && tile.input.height <= 4);
            }
        }
    }
}
