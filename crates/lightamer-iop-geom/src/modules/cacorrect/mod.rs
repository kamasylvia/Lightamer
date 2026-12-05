// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/cacorrect.c @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers; the raw-therapee CA
// correction by Emil Martinec, speedups/iterated correction/avoidshift by
// Ingo Weyrich).
// Modified for Lightamer: 2026-12-03 transcribed to Rust (params, commit,
// the roi pair, and the CPU `process`: edge search, per-tile fit,
// correction, avoidshift; the OpenCL path, `legacy_params`, presets, and
// the GUI are not transcribed).
//! `cacorrect`: raw-domain chromatic aberration correction for Bayer CFA.
//!
//! Upstream anchors (`src/iop/cacorrect.c` @ `0217b5f1d5`): params `:49-53`,
//! `flags()` `:102-105`, `_LinEqSolve` `:170-253`, `process` `:257-1222`,
//! `modify_roi_out` `:1692-1700`, `modify_roi_in` `:1701-1712`,
//! `reload_defaults` `:1724-1732`, `commit_params` `:1735-1745`,
//! `median9f` (`src/common/math.h:349-382`), `FC` and
//! `dt_iop_get_processed_maximum` (`src/develop/imageop_math.h:162-180`).
//!
//! Three structural notes for readers:
//!
//! * The green plane (`Gtmp`) is written by overlapping tiles with values
//!   that differ near image edges (border-filled tile buffers), so upstream
//!   races there under OpenMP and resolves last-tile-wins single-threaded.
//!   Each diagnostic tile returns its patch; one ordered pass applies them,
//!   which is exactly the single-threaded result the oracle computes.
//! * The per-tile reduction (`blockave`/`blocksqave`/`blockdenom`) folds in
//!   tile order, again matching single-threaded upstream (whose `critical`
//!   section is order-free across threads but ordered with one).
//! * The correction pass writes disjoint non-green pixels per tile, so each
//!   tile returns its patch and the merge lands straight in the output
//!   buffer; upstream's `RawDataTmp` middleman holds the same values. The
//!   merge waits for every tile (upstream's barrier plus copy-back):
//!   tiles scatter from the pre-correction buffer.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::doc_markdown
)]
// Pixel math narrows to the f32 C fields (dims and block ids stay far below
// 2^24, so the i32->f32 casts are exact), per-pixel loops index by the C
// subscripts, float equality tests are the upstream predicates, and the
// terse buffer names mirror the C locals; every site mirrors a C assignment.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule,
};
use lightamer_raster::gaussian::{GaussianBlur, GaussianOrder};
use serde_json::{Map, Value};

/// Tile edge (`ts`).
const TS: i32 = 128;
/// Tile edge as a buffer stride.
const TS_USIZE: usize = 128;
/// Half-tile rows (`tsh`): one float per two tile pixels.
const HALF_USIZE: usize = 64;
/// Full tile floats (`tilebuf_size`).
const TILE_FLOATS: usize = TS_USIZE * TS_USIZE;
/// Half-buffer floats (`tilebuf_half_size`).
const HALF_FLOATS: usize = TS_USIZE * HALF_USIZE;
/// Vertical strides (`v1`..`v4`: 1, 2, 3, 4 rows in tile units).
const V1: i32 = 128;
const V2: i32 = 256;
const V3: i32 = 384;
const V4: i32 = 512;
/// Tile overlap (`border`, `border2`, `borderh`).
const BORDER: i32 = 8;
const BORDER2: i32 = 16;
const BORDERH: i32 = 4;
/// Tile step (`ts - border2`).
const STEP: i32 = 112;
/// Fit gate (`caautostrength`): blocks past half this many deviations skip.
const CA_AUTO_STRENGTH: f32 = 4.0;
/// Zero guards (`eps`, `eps2`).
const EPS: f32 = 1e-5;
const EPS2: f32 = 1e-10;
/// Max correction shift (`bslim`).
const BSLIM: f32 = 3.99;
/// Smallest edge this module renders: the corner fills read rows/cols
/// `9..=16` (`:500-545`), so anything below 17 reads past the frame
/// upstream. Smaller frames refuse typed instead of computing garbage.
const MIN_EDGE: i32 = 17;
/// Tiles per parallel chunk: each diagnostic tile returns a ~60KB green
/// patch, so one chunk peaks near 4MB while the ordered merge stays cheap.
const CHUNK_TILES: usize = 64;

/// Settings: the avoidshift switch plus the iteration count
/// (`cacorrect.c:49-53`; names are upstream's `$DESCRIPTION`s).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "avoidshift",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "iterations",
        ty: ParamType::Enum,
    },
];

/// Module descriptor: id + orders from the A3 stub, everything else filled
/// from upstream (`default_group()` `:97-100` is `CORRECT | TECHNICAL`,
/// first tab wins; `flags()` `:102-105` is `ONE_INSTANCE` only, which the
/// history record below carries — never `TILING`; RAW on both sides).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "cacorrect",
    display_key: None,
    group: Some(ModuleGroup::Correction),
    order: OrderKeys {
        raw: OrderKey {
            priority: 5.0,
            tie: 5,
        },
        jpg: OrderKey {
            priority: 5.0,
            tie: 5,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::NONE),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Raw,
        input: ColorSpace::Raw,
        output: ColorSpace::Raw,
    }),
    panel: None,
    history: Some(HistoryKeys {
        aliases: &[],
        multi_instance: false,
        doc_level: false,
    }),
};

/// Builds the module behind a shared pointer (auto-discovery entry).
#[must_use]
pub fn create() -> SharedModule {
    Arc::new(CacorrectModule)
}

/// The cacorrect module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct CacorrectModule;

/// Sealed commit product: resolved passes, gates, CFA word, and frame.
/// Fixed-size stack data; the [`CommitData`] `Arc` is its only heap.
#[derive(Debug, Clone, Copy)]
struct CacorrectCommit {
    /// Iteration runs, 1..=5.
    iterations: u32,
    /// Colorshift avoidance still armed after the pipe gate.
    avoidshift: bool,
    /// Fast pipe: scaled roundtrip, no correction.
    run_fast: bool,
    /// Dcraw filter word at the frame origin (whole-frame calls only).
    filters: u32,
    /// Decoded frame width/height (the `roi_in` leg promises them).
    /// Commit-sealed (B9-1 keeps it: this module orders 5.0, ahead of
    /// flip 16.0 / crop 24.5; upstream reads `piece->buf_in` instead,
    /// `cacorrect.c:1709-1710`).
    frame_width: i32,
    frame_height: i32,
    /// Bayer RAW input (upstream's `commit_params` gate).
    applies: bool,
}

/// Bayer color at `(row, col)`: `filters` nibble select, verbatim `FC`
/// (`imageop_math.h:162-165`).
fn fc(row: u32, col: u32, filters: u32) -> u32 {
    (filters >> ((((row << 1) & 0xE) + (col & 0x1)) << 1)) & 0x3
}

/// Square, verbatim `sqrf` (`math.h:138-141`).
fn sqrf(a: f32) -> f32 {
    a * a
}

/// Mix, verbatim `mixf` (`math.h:143-150`): the endpoint early exits make
/// `a == 0`/`a == 1` bit-exact, everything else is one fused multiply-add.
fn mixf(x: f32, y: f32, a: f32) -> f32 {
    if a == 0.0 {
        return x;
    }
    if a == 1.0 {
        return y;
    }
    a.mul_add(y - x, x)
}

/// Clamp, verbatim `CLAMPF` (`math.h:83`): NaN reads false and lands on `min`.
fn clampf(v: f32, min: f32, max: f32) -> f32 {
    if v >= min {
        if v <= max { v } else { max }
    } else {
        min
    }
}

/// Half-sum, verbatim `0.5f * (a + b)` (`cacorrect.c:1100`): not
/// `f32::midpoint` (different rounding on the same inputs).
#[expect(clippy::manual_midpoint)]
// Upstream pins the evaluation order; midpoint would round differently.
fn half_sum(a: f32, b: f32) -> f32 {
    0.5 * (a + b)
}

/// Glib `MIN` over floats (`((a) < (b) ? (a) : (b))`): NaN in `b` stays NaN,
/// which `f32::min` would not reproduce.
fn gmin(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Glib `MAX` over floats: NaN in `b` stays NaN, unlike `f32::max`.
fn gmax(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Median of nine, verbatim `median9f` (`math.h:349-382`): the same
/// compare-exchange ladder over the caller's nine values.
fn median9(p: &[f32; 9]) -> f32 {
    let mut p1 = gmin(p[1], p[2]);
    let mut p2 = gmax(p[1], p[2]);
    let mut p4 = gmin(p[4], p[5]);
    let mut p5 = gmax(p[4], p[5]);
    let mut p7 = gmin(p[7], p[8]);
    let mut p8 = gmax(p[7], p[8]);
    let p0 = gmin(p[0], p1);
    let p1a = gmax(p[0], p1);
    let mut p3 = gmin(p[3], p4);
    let mut p4a = gmax(p[3], p4);
    let mut p6 = gmin(p[6], p7);
    let mut p7a = gmax(p[6], p7);
    p1 = gmin(p1a, p2);
    p2 = gmax(p1a, p2);
    p4 = gmin(p4a, p5);
    p5 = gmax(p4a, p5);
    p7 = gmin(p7a, p8);
    p8 = gmax(p7a, p8);
    p3 = gmax(p0, p3);
    p5 = gmin(p5, p8);
    p7a = gmax(p4, p7);
    p4 = gmin(p4, p7);
    p6 = gmax(p3, p6);
    p4 = gmax(p1, p4);
    p2 = gmin(p2, p5);
    p4a = gmin(p4, p7a);
    p4 = gmin(p4a, p2);
    p2 = gmax(p4a, p2);
    p4 = gmax(p6, p4);
    gmin(p2, p4)
}

/// Processed maximum, verbatim `dt_iop_get_processed_maximum`
/// (`imageop_math.h:172-175`): `fmaxf(1.0, max3f(...))` in that order.
fn processed_maximum(max: [f32; 4]) -> f32 {
    1.0f32.max(max[0].max(max[1]).max(max[2]))
}

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2); anything else
/// reads green (sibling copy of demosaic's `bayer_filters` helper:
/// same-layer crates cannot share code).
fn bayer_number(color: CfaColor) -> u32 {
    match color {
        CfaColor::Red => 0,
        CfaColor::Blue => 2,
        CfaColor::Green
        | CfaColor::Cyan
        | CfaColor::Magenta
        | CfaColor::Yellow
        | CfaColor::White
        | CfaColor::FujiGreen
        | CfaColor::Unknown => 1,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated),
/// the `filters` word upstream's `FC` reads. Origins stay zero: every call
/// here renders the whole frame at the origin.
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let byte =
        bayer_number(cells[0]) | bayer_number(cells[1]) << 2 | bayer_number(cells[2]) << 4 | bayer_number(cells[3]) << 6;
    byte | byte << 8 | byte << 16 | byte << 24
}

/// Reads an optional tagged switch: strict shape when present, [`None`]
/// when the key is absent (the caller falls back to upstream's default).
fn get_opt_bool(params: &Map<String, Value>, name: &str) -> Result<Option<bool>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects bool, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("bool") {
        return Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects bool, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_bool) {
        Some(value) => Ok(Some(value)),
        None => Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects bool, found {cell}"
        ))),
    }
}

/// Reads an optional `{"type": "enum", "value": "<name>"}` cell: strict
/// shape when present, [`None`] when absent.
fn get_opt_enum(params: &Map<String, Value>, name: &str) -> Result<Option<String>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects enum, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("enum") {
        return Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects enum, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_str) {
        Some(value) => Ok(Some(value.to_owned())),
        None => Err(PipeError::InvalidParams(format!(
            "cacorrect '{name}' expects enum, found {cell}"
        ))),
    }
}

/// Parses the iteration count: one of upstream's five `$DESCRIPTION`s
/// (`cacorrect.c:42-46`), `"twice"` by default.
fn parse_iterations(params: &Map<String, Value>) -> Result<u32, PipeError> {
    let name = get_opt_enum(params, "iterations")?;
    let name = name.as_deref().unwrap_or("twice");
    match name {
        "once" => Ok(1),
        "twice" => Ok(2),
        "three times" => Ok(3),
        "four times" => Ok(4),
        "five times" => Ok(5),
        other => Err(PipeError::InvalidParams(format!(
            "cacorrect 'iterations' wants once/twice/three times/four times/five times, found '{other}'"
        ))),
    }
}

/// Resolves commit data: parses the two parameters, then applies the
/// commit-time gates (`commit_params`, `cacorrect.c:1735-1745`).
///
/// Upstream disables the piece for non-Bayer input
/// (`dt_image_is_bayerRGB`: RAW, not X-Trans, neither monochrome flag, not
/// 4Bayer); a patternless RAW also refuses here even though the C gate
/// would let it through with a degenerate all-red word — rendering that is
/// never what a caller wants (documented deviation).
///
/// Pipe mapping (upstream reads `pipe->type` per call): `Preview` is the
/// fast pipe (`run_fast`: scaled roundtrip) and the only kind where
/// `dt_pipe_is_preview` holds, so `avoidshift` drops there; `Thumbnail`
/// keeps it (the bit tests `PREVIEW` only — `pixelpipe_hb.h:389-392`).
/// `v1` history migrates in B12 (`legacy_params`, `:114-139`).
fn resolve_commit(
    params: &Map<String, Value>,
    image: &ImageInfo,
    state: &PipeState,
    kind: PipeKind,
) -> Result<CacorrectCommit, PipeError> {
    let avoidshift_param = get_opt_bool(params, "avoidshift")?.unwrap_or(false);
    let iterations = parse_iterations(params)?;
    let raw = image.raw;
    let bayer = image.is_raw()
        && !raw.is_some_and(|raw| raw.monochrome || raw.monochrome_bayer || raw.four_bayer)
        && matches!(state.cfa, CfaPattern::Bayer(_));
    let filters = match state.cfa {
        CfaPattern::Bayer(cells) => bayer_filters(cells),
        CfaPattern::None | CfaPattern::XTrans(_) => 0,
    };
    Ok(CacorrectCommit {
        iterations,
        avoidshift: avoidshift_param && !matches!(kind, PipeKind::Preview),
        run_fast: matches!(kind, PipeKind::Preview),
        filters,
        frame_width: image.width as i32,
        frame_height: image.height as i32,
        applies: bayer,
    })
}

/// Copies input to output unchanged: the disabled piece upstream skips.
/// State untouched, like the skipped piece.
fn passthrough(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<(), PipeError> {
    if rin.width != rout.width || rin.height != rout.height {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect passthrough needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if input.channels() != output.channels() {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect channels differ: {} vs {}",
            input.channels(),
            output.channels()
        )));
    }
    let rows = usize::try_from(rout.height.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrect height {} overflows", rout.height)))?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrect width {} overflows", rout.width)))?;
    let row_len = width
        .checked_mul(input.channels() as usize)
        .ok_or_else(|| PipeError::RoiMismatch("cacorrect row overflows".to_owned()))?;
    let src_stride = input.stride();
    let dst_stride = output.stride();
    let fits = |stride: usize, len: usize| -> bool {
        row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(src_stride, input.as_slice().len()) || !fits(dst_stride, output.as_mut_slice().len()) {
        return Err(PipeError::RoiMismatch(
            "cacorrect tile overruns its planes".to_owned(),
        ));
    }
    input
        .as_slice()
        .par_chunks(src_stride)
        .zip(output.as_mut_slice().par_chunks_mut(dst_stride))
        .take(rows)
        .for_each(|(src, dst)| dst[..row_len].copy_from_slice(&src[..row_len]));
    Ok(())
}

/// Checked process geometry: whole-frame sizes plus plane strides.
struct ProcessDims {
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
}

/// Checks the process call: single-channel mosaic planes, the whole frame
/// at the origin at scale 1 (upstream's `modify_roi_in` promises exactly
/// that, and per-tile math would render seams otherwise), and edges of at
/// least 17 (the corner fills read rows/cols `9..=16`).
fn process_dims(
    commit: &CacorrectCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if rin.x != 0
        || rin.y != 0
        || rin.width != commit.frame_width
        || rin.height != commit.frame_height
        || rin.scale != 1.0
    {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect needs the whole frame {}x{} at the origin at scale 1, got ({},{}) {}x{} at scale {}",
            commit.frame_width,
            commit.frame_height,
            rin.x,
            rin.y,
            rin.width,
            rin.height,
            rin.scale
        )));
    }
    if rin.width != rout.width || rin.height != rout.height {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect needs equal origins, got ({},{}) in and ({},{}) out",
            rin.x, rin.y, rout.x, rout.y
        )));
    }
    if input.channels() != output.channels() {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect channels differ: {} vs {}",
            input.channels(),
            output.channels()
        )));
    }
    if input.channels() != 1 {
        return Err(PipeError::UnsupportedFormat(format!(
            "cacorrect needs 1 channel, got {}",
            input.channels()
        )));
    }
    if rin.width < MIN_EDGE || rin.height < MIN_EDGE {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrect needs edges of at least {MIN_EDGE} (corner fills read rows/cols 9..=16), got {}x{}",
            rin.width, rin.height
        )));
    }
    let rows = usize::try_from(rout.height.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrect height {} overflows", rout.height)))?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrect width {} overflows", rout.width)))?;
    let src_stride = input.stride();
    let dst_stride = output.stride();
    let fits = |stride: usize, len: usize| -> bool {
        width <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(src_stride, input.as_slice().len()) || !fits(dst_stride, output.as_mut_slice().len()) {
        return Err(PipeError::RoiMismatch(
            "cacorrect tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims {
        rows,
        width,
        src_stride,
        dst_stride,
    })
}

impl IopModule for CacorrectModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(resolve_commit(params, image, state, kind)?))
    }

    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        let _ = data;
        // Identity, origin clamped non-negative (`modify_roi_out`, `:1692-1700`).
        Roi::new(rin.x.max(0), rin.y.max(0), rin.width, rin.height, rin.scale)
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        // Whole frame at the origin at scale 1 (`modify_roi_in`, `:1701-1712`).
        let Some(commit) = data.downcast_ref::<CacorrectCommit>() else {
            return rout;
        };
        Roi::new(0, 0, commit.frame_width, commit.frame_height, 1.0)
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<CacorrectCommit>() else {
            return Err(PipeError::Backend(
                "cacorrect opened a foreign commit".to_owned(),
            ));
        };
        if !commit.applies {
            return passthrough(input, output, rin, rout);
        }
        let dims = process_dims(commit, input, output, rin, rout)?;
        let scaler = processed_maximum(state.processed_maximum);
        render(commit, input, output, &dims, scaler)
        // Upstream writes no `dsc` here; state passes through untouched.
    }
}

/// Zeroed allocation with a typed out-of-memory error (upstream checks its
/// big buffers and skips with a log; skipping silently is not an option
/// here, so the run refuses instead).
fn alloc_zeroed(len: usize) -> Result<Vec<f32>, PipeError> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|_| PipeError::Backend("cacorrect out of memory".to_owned()))?;
    buf.resize(len, 0.0);
    Ok(buf)
}

/// Tile origins in upstream `collapse(2)` order (top outer, left inner),
/// the order the single-threaded reduction folds in.
fn tile_list(width: i32, height: i32) -> Vec<(i32, i32)> {
    let mut tiles = Vec::new();
    let mut top = -BORDER;
    while top < height {
        let mut left = -BORDER;
        while left < width {
            tiles.push((top, left));
            left += STEP;
        }
        top += STEP;
    }
    tiles
}

/// Block-grid extents (`vert_tiles`, `horiz_tiles`, `:354-357`), verbatim
/// `ceilf` over `f32`.
fn block_grid(width: i32, height: i32) -> (i32, i32) {
    let vz1 = i32::from((height + BORDER2) % STEP == 0);
    let hz1 = i32::from((width + BORDER2) % STEP == 0);
    let vert = ((height + BORDER2) as f32 / STEP as f32 + 2.0 + vz1 as f32).ceil() as i32;
    let horiz = ((width + BORDER2) as f32 / STEP as f32 + 2.0 + hz1 as f32).ceil() as i32;
    (vert, horiz)
}

/// One tile's derived geometry (`vblock`/`hblock` through `ccmax`, `:391-399`).
struct TileGeom {
    vblock: i32,
    hblock: i32,
    rr1: i32,
    cc1: i32,
    rrmin: i32,
    rrmax: i32,
    ccmin: i32,
    ccmax: i32,
}

/// Derives tile geometry from its origin, verbatim `:391-399`.
fn tile_geom(top: i32, left: i32, width: i32, height: i32) -> TileGeom {
    let bottom = (top + TS).min(height + BORDER);
    let right = (left + TS).min(width + BORDER);
    let rr1 = bottom - top;
    let cc1 = right - left;
    TileGeom {
        vblock: (top + BORDER) / STEP + 1,
        hblock: (left + BORDER) / STEP + 1,
        rr1,
        cc1,
        rrmin: if top < 0 { BORDER } else { 0 },
        rrmax: if bottom > height { height - top } else { rr1 },
        ccmin: if left < 0 { BORDER } else { 0 },
        ccmax: if right > width { width - left } else { cc1 },
    }
}

/// Linear-system solver, verbatim `_LinEqSolve` (`:170-253`): partial
/// pivoting with the upstream pivot-tracker quirk (the initial pick is
/// `fabs`, updates assign the raw signed entry — bug-compatible),
/// triangulation, back-substitution. `false` when a pivot vanishes.
fn lin_eq_solve(n: usize, matr: &mut [f64], vect: &mut [f64], sol: &mut [f64]) -> bool {
    for k in 0..n - 1 {
        let mut fmax = matr[k * n + k].abs();
        let mut m = k;
        for i in k + 1..n {
            if fmax < matr[i * n + k].abs() {
                fmax = matr[i * n + k];
                m = i;
            }
        }
        if m != k {
            for i in k..n {
                matr.swap(k * n + i, m * n + i);
            }
            vect.swap(k, m);
        }
        if matr[k * n + k] == 0.0 {
            return false;
        }
        for j in k + 1..n {
            let acc = -matr[j * n + k] / matr[k * n + k];
            for i in k..n {
                matr[j * n + i] += acc * matr[k * n + i];
            }
            vect[j] += acc * vect[k];
        }
    }
    for k in (0..n).rev() {
        sol[k] = vect[k];
        for i in k + 1..n {
            sol[k] -= matr[k * n + i] * sol[i];
        }
        sol[k] /= matr[k * n + k];
    }
    true
}

/// One diagnostic tile's product: its block entries, its reduction
/// partials, and its green-plane patch (applied later in tile order).
struct TileDiag {
    vblock: i32,
    hblock: i32,
    blockwt: f32,
    /// Per-block shifts `[c][dir]`, like `blockshifts`.
    shifts: [[f32; 2]; 2],
    /// Reduction partials `[dir][c]`, folded in tile order.
    ave: [[f32; 2]; 2],
    sqave: [[f32; 2]; 2],
    denom: [[f32; 2]; 2],
    /// Green patch origin and width; rows run contiguous from `row0`.
    patch_row0: usize,
    patch_col0: usize,
    patch_width: usize,
    patch: Vec<f32>,
}

/// Per-thread diagnostic scratch: the three tile planes plus the six
/// half-buffers, reused across tiles like upstream's per-thread `data`
/// (zeroed per tile, so no state leaks across tiles or thread counts).
struct DiagScratch {
    rgb: [Vec<f32>; 3],
    halves: [Vec<f32>; 6],
}

impl DiagScratch {
    fn new() -> Self {
        Self {
            rgb: [vec![0.0; TILE_FLOATS], vec![0.0; TILE_FLOATS], vec![0.0; TILE_FLOATS]],
            halves: [
                vec![0.0; HALF_FLOATS],
                vec![0.0; HALF_FLOATS],
                vec![0.0; HALF_FLOATS],
                vec![0.0; HALF_FLOATS],
                vec![0.0; HALF_FLOATS],
                vec![0.0; HALF_FLOATS],
            ],
        }
    }

    fn clear(&mut self) {
        for plane in self.rgb.iter_mut().chain(self.halves.iter_mut()) {
            plane.fill(0.0);
        }
    }
}

/// Per-thread correction scratch: the three tile planes plus the two
/// color-difference buffers, reused like the diagnostic scratch.
struct CorrScratch {
    rgb: [Vec<f32>; 3],
    diffs: [Vec<f32>; 2],
}

impl CorrScratch {
    fn new() -> Self {
        Self {
            rgb: [vec![0.0; TILE_FLOATS], vec![0.0; TILE_FLOATS], vec![0.0; TILE_FLOATS]],
            diffs: [vec![0.0; HALF_FLOATS], vec![0.0; HALF_FLOATS]],
        }
    }

    fn clear(&mut self) {
        for plane in self.rgb.iter_mut().chain(self.diffs.iter_mut()) {
            plane.fill(0.0);
        }
    }
}

thread_local! {
    static DIAG_SCRATCH: std::cell::RefCell<DiagScratch> =
        std::cell::RefCell::new(DiagScratch::new());
    static CORR_SCRATCH: std::cell::RefCell<CorrScratch> =
        std::cell::RefCell::new(CorrScratch::new());
}

/// Runs the diagnostic pass over one tile (`:390-677`): CFA scatter into
/// three planes, border fills, green interpolation (collecting the green
/// patch), the high/low-pass filters, and the per-tile quadratic fit that
/// yields this block's shifts and reduction partials.
fn diagnose_tile(
    image: &[f32],
    width: i32,
    height: i32,
    filters: u32,
    top: i32,
    left: i32,
) -> Result<TileDiag, PipeError> {
    // Buffers come from the calling thread's scratch (zeroed per tile);
    // the borrow below is the only live one (no reentrancy: the inner
    // pass never touches thread-locals itself).
    DIAG_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let scratch = &mut *guard;
        scratch.clear();
        Ok(diagnose_tile_inner(
            image, width, height, filters, top, left, scratch,
        ))
    })
}

/// Inner diagnostic pass over caller-provided scratch (see
/// [`diagnose_tile`]).
fn diagnose_tile_inner(
    image: &[f32],
    width: i32,
    height: i32,
    filters: u32,
    top: i32,
    left: i32,
    scratch: &mut DiagScratch,
) -> TileDiag {
    let w = width as usize;
    let g = tile_geom(top, left, width, height);
    let rgb = &mut scratch.rgb;
    let [rbhpfh, rbhpfv, rblpfh, rblpfv, grblpfh, grblpfv] = &mut scratch.halves;
    // Scatter the CFA tile into three planes (`:405-419`).
    for rr in g.rrmin..g.rrmax {
        let row = rr + top;
        let mut c = fc(rr as u32, g.ccmin as u32, filters);
        let c_diff = c ^ fc(rr as u32, (g.ccmin + 1) as u32, filters);
        for cc in g.ccmin..g.ccmax {
            let col = cc + left;
            let indx = (row as usize) * w + (col as usize);
            let indx1 = (rr as usize) * TS_USIZE + (cc as usize);
            rgb[c as usize][indx1] = image[indx];
            c ^= c_diff;
        }
    }
    // Border fills (`:420-500`): mirror where a neighbor tile owns the
    // pixels, edge-extend at the frame rim.
    if g.rrmin > 0 {
        for rr in 0..BORDER {
            for cc in g.ccmin..g.ccmax {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                rgb[c][(rr as usize) * TS_USIZE + (cc as usize)] =
                    rgb[c][((BORDER2 - rr) as usize) * TS_USIZE + (cc as usize)];
            }
        }
    }
    if g.rrmax < g.rr1 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in g.ccmin..g.ccmax {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((left + cc) as usize);
                rgb[c][((g.rrmax + rr) as usize) * TS_USIZE + (cc as usize)] = image[src];
            }
        }
    }
    if g.ccmin > 0 {
        for rr in g.rrmin..g.rrmax {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                rgb[c][(rr as usize) * TS_USIZE + (cc as usize)] =
                    rgb[c][(rr as usize) * TS_USIZE + ((BORDER2 - cc) as usize)];
            }
        }
    }
    if g.ccmax < g.cc1 {
        for rr in g.rrmin..g.rrmax {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((top + rr) as usize) * w + ((width - cc - 2) as usize);
                rgb[c][(rr as usize) * TS_USIZE + ((g.ccmax + cc) as usize)] = image[src];
            }
        }
    }
    if g.rrmin > 0 && g.ccmin > 0 {
        for rr in 0..BORDER {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((BORDER2 - rr) as usize) * w + ((BORDER2 - cc) as usize);
                rgb[c][(rr as usize) * TS_USIZE + (cc as usize)] = image[src];
            }
        }
    }
    if g.rrmax < g.rr1 && g.ccmax < g.cc1 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((width - cc - 2) as usize);
                rgb[c][((g.rrmax + rr) as usize) * TS_USIZE + ((g.ccmax + cc) as usize)] = image[src];
            }
        }
    }
    if g.rrmin > 0 && g.ccmax < g.cc1 {
        for rr in 0..BORDER {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((BORDER2 - rr) as usize) * w + ((width - cc - 2) as usize);
                rgb[c][(rr as usize) * TS_USIZE + ((g.ccmax + cc) as usize)] = image[src];
            }
        }
    }
    if g.rrmax < g.rr1 && g.ccmin > 0 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((BORDER2 - cc) as usize);
                rgb[c][((g.rrmax + rr) as usize) * TS_USIZE + (cc as usize)] = image[src];
            }
        }
    }
    // Green interpolation at R/B sites plus the green patch (`:501-543`).
    let patch_col0 = (left + 3).max(0);
    let patch_col1 = (g.cc1 + left - 3).min(width);
    let patch_width = (patch_col1 - patch_col0).max(0) as usize;
    let patch_rows = ((g.rr1 - 3).min(height - top) - 3.max(-top)).max(0) as usize;
    let mut patch = Vec::with_capacity(patch_rows * patch_width);
    let mut patch_row0 = 0usize;
    let mut patch_started = false;
    for rr in 3..g.rr1 - 3 {
        let row = rr + top;
        let mut cc = 3 + (fc(rr as u32, 3, filters) & 1) as i32;
        let mut indx = (rr as usize) * TS_USIZE + (cc as usize);
        let mut c = fc(rr as u32, cc as u32, filters);
        while cc < g.cc1 - 3 {
            let cu = c as usize;
            let wtu = 1.0
                / sqrf(
                    EPS + (rgb[1][indx + V1 as usize] - rgb[1][indx - V1 as usize]).abs()
                        + (rgb[cu][indx] - rgb[cu][indx - V2 as usize]).abs()
                        + (rgb[1][indx - V1 as usize] - rgb[1][indx - V3 as usize]).abs(),
                );
            let wtd = 1.0
                / sqrf(
                    EPS + (rgb[1][indx - V1 as usize] - rgb[1][indx + V1 as usize]).abs()
                        + (rgb[cu][indx] - rgb[cu][indx + V2 as usize]).abs()
                        + (rgb[1][indx + V1 as usize] - rgb[1][indx + V3 as usize]).abs(),
                );
            let wtl = 1.0
                / sqrf(
                    EPS + (rgb[1][indx + 1] - rgb[1][indx - 1]).abs()
                        + (rgb[cu][indx] - rgb[cu][indx - 2]).abs()
                        + (rgb[1][indx - 1] - rgb[1][indx - 3]).abs(),
                );
            let wtr = 1.0
                / sqrf(
                    EPS + (rgb[1][indx - 1] - rgb[1][indx + 1]).abs()
                        + (rgb[cu][indx] - rgb[cu][indx + 2]).abs()
                        + (rgb[1][indx + 1] - rgb[1][indx + 3]).abs(),
                );
            rgb[1][indx] = (wtu * rgb[1][indx - V1 as usize]
                + wtd * rgb[1][indx + V1 as usize]
                + wtl * rgb[1][indx - 1]
                + wtr * rgb[1][indx + 1])
                / (wtu + wtd + wtl + wtr);
            cc += 2;
            indx += 2;
            c = fc(rr as u32, cc as u32, filters);
        }
        if row > -1 && row < height && patch_width > 0 {
            if !patch_started {
                patch_row0 = row as usize;
                patch_started = true;
            }
            let base = (rr as usize) * TS_USIZE + ((patch_col0 - left) as usize);
            patch.extend_from_slice(&rgb[1][base..base + patch_width]);
        }
    }
    // High/low-pass filters (`:544-577`).
    for rr in BORDERH..g.rr1 - BORDERH {
        let mut cc = BORDERH + (fc(rr as u32, 2, filters) & 1) as i32;
        let mut indx = (rr as usize) * TS_USIZE + (cc as usize);
        let mut c = fc(rr as u32, cc as u32, filters);
        while cc < g.cc1 - BORDERH {
            let cu = c as usize;
            let half = indx >> 1;
            let d0 = rgb[1][indx] - rgb[cu][indx];
            let dp4 = rgb[1][indx + V4 as usize] - rgb[cu][indx + V4 as usize];
            let dm4 = rgb[1][indx - V4 as usize] - rgb[cu][indx - V4 as usize];
            rbhpfv[half] = ((d0 - dp4).abs() + (dm4 - d0).abs() - (dm4 - dp4).abs()).abs();
            let dh4 = rgb[1][indx + 4] - rgb[cu][indx + 4];
            let dmh4 = rgb[1][indx - 4] - rgb[cu][indx - 4];
            rbhpfh[half] = ((d0 - dh4).abs() + (dmh4 - d0).abs() - (dmh4 - dh4).abs()).abs();
            let glpfv = 0.25 * (2.0 * rgb[1][indx] + rgb[1][indx + V2 as usize] + rgb[1][indx - V2 as usize]);
            let glpfh = 0.25 * (2.0 * rgb[1][indx] + rgb[1][indx + 2] + rgb[1][indx - 2]);
            rblpfv[half] = EPS
                + (glpfv - 0.25 * (2.0 * rgb[cu][indx] + rgb[cu][indx + V2 as usize] + rgb[cu][indx - V2 as usize]))
                    .abs();
            rblpfh[half] = EPS
                + (glpfh - 0.25 * (2.0 * rgb[cu][indx] + rgb[cu][indx + 2] + rgb[cu][indx - 2])).abs();
            grblpfv[half] =
                glpfv + 0.25 * (2.0 * rgb[cu][indx] + rgb[cu][indx + V2 as usize] + rgb[cu][indx - V2 as usize]);
            grblpfh[half] =
                glpfh + 0.25 * (2.0 * rgb[cu][indx] + rgb[cu][indx + 2] + rgb[cu][indx - 2]);
            cc += 2;
            indx += 2;
            c = fc(rr as u32, cc as u32, filters);
        }
    }
    // Per-tile quadratic fit (`:578-647`): gradient-weighted color
    // variances accumulate in loop order (the sums are order-sensitive).
    let mut coeff = [[[0.0f32; 2]; 3]; 2];
    for rr in BORDER..g.rr1 - BORDER {
        let mut cc = BORDER + (fc(rr as u32, 2, filters) & 1) as i32;
        let mut indx = (rr as usize) * TS_USIZE + (cc as usize);
        let mut c = fc(rr as u32, cc as u32, filters);
        while cc < g.cc1 - BORDER {
            let ci = (c >> 1) as usize;
            let cu = c as usize;
            let half = indx >> 1;
            let gdiff = 0.3125 * (rgb[1][indx + TS_USIZE] - rgb[1][indx - TS_USIZE])
                + 0.09375
                    * (rgb[1][indx + TS_USIZE + 1] - rgb[1][indx - TS_USIZE + 1] + rgb[1][indx + TS_USIZE - 1]
                        - rgb[1][indx - TS_USIZE - 1]);
            let deltgrb = rgb[cu][indx] - rgb[1][indx];
            let gradwt = (0.25 * rbhpfv[half] + 0.125 * (rbhpfv[half + 1] + rbhpfv[half - 1])).abs()
                * (grblpfv[half - V1 as usize] + grblpfv[half + V1 as usize])
                / (EPS
                    + 0.1 * (grblpfv[half - V1 as usize] + grblpfv[half + V1 as usize])
                    + rblpfv[half - V1 as usize]
                    + rblpfv[half + V1 as usize]);
            coeff[0][0][ci] += gradwt * deltgrb * deltgrb;
            coeff[0][1][ci] += gradwt * gdiff * deltgrb;
            coeff[0][2][ci] += gradwt * gdiff * gdiff;
            let gdiff = 0.3125 * (rgb[1][indx + 1] - rgb[1][indx - 1])
                + 0.09375
                    * (rgb[1][indx + 1 + TS_USIZE] - rgb[1][indx - 1 + TS_USIZE] + rgb[1][indx + 1 - TS_USIZE]
                        - rgb[1][indx - 1 - TS_USIZE]);
            let gradwt = (0.25 * rbhpfh[half] + 0.125 * (rbhpfh[half + V1 as usize] + rbhpfh[half - V1 as usize]))
                .abs()
                * (grblpfh[half - 1] + grblpfh[half + 1])
                / (EPS
                    + 0.1 * (grblpfh[half - 1] + grblpfh[half + 1])
                    + rblpfh[half - 1]
                    + rblpfh[half + 1]);
            coeff[1][0][ci] += gradwt * deltgrb * deltgrb;
            coeff[1][1][ci] += gradwt * gdiff * deltgrb;
            coeff[1][2][ci] += gradwt * gdiff * gdiff;
            cc += 2;
            indx += 2;
            c = fc(rr as u32, cc as u32, filters);
        }
    }
    // Block shifts plus this tile's reduction partials (`:649-677`): the
    // block weight assigns four times in order, last write wins.
    let mut cashift = [[0.0f32; 2]; 2];
    let mut blockwt = 0.0f32;
    let mut ave = [[0.0f32; 2]; 2];
    let mut sqave = [[0.0f32; 2]; 2];
    let mut denom = [[0.0f32; 2]; 2];
    let mut shifts = [[0.0f32; 2]; 2];
    for c in 0..2 {
        for dir in 0..2 {
            if coeff[dir][2][c] > EPS2 {
                cashift[dir][c] = coeff[dir][1][c] / coeff[dir][2][c];
                blockwt = coeff[dir][2][c] / (EPS + coeff[dir][0][c]);
            } else {
                cashift[dir][c] = 17.0;
                blockwt = 0.0;
            }
            if cashift[dir][c].abs() < 2.0 {
                ave[dir][c] += cashift[dir][c];
                sqave[dir][c] += sqrf(cashift[dir][c]);
                denom[dir][c] += 1.0;
            }
            shifts[c][dir] = cashift[dir][c];
        }
    }
    TileDiag {
        vblock: g.vblock,
        hblock: g.hblock,
        blockwt,
        shifts,
        ave,
        sqave,
        denom,
        patch_row0,
        patch_col0: patch_col0 as usize,
        patch_width,
        patch,
    }
}

/// One correction tile's product: the non-green pixels it owns, landed
/// straight in the output buffer by the merge (upstream's `RawDataTmp`
/// holds these same values; tiles partition the pixels disjointly). Values
/// pack flat in row order; `spans` holds each row's start column and count.
struct CorrPatch {
    row0: usize,
    spans: Vec<(usize, usize)>,
    values: Vec<f32>,
}

/// Runs the correction pass over one tile (`:823-1112`): CFA scatter with
/// green read back from the green plane, border fills, the fitted shifts
/// evaluated and clamped, the two interpolation sweeps, and the corrected
/// non-green pixels as a patch.
#[allow(clippy::too_many_arguments)]
fn correct_tile(
    image: &[f32],
    gtmp: &[f32],
    width: i32,
    height: i32,
    filters: u32,
    fitparams: &[[[f64; 16]; 2]; 2],
    polyord: usize,
    top: i32,
    left: i32,
) -> Result<CorrPatch, PipeError> {
    // Buffers come from the calling thread's scratch (zeroed per tile);
    // the borrow below is the only live one (no reentrancy).
    CORR_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let scratch = &mut *guard;
        scratch.clear();
        Ok(correct_tile_inner(
            image, gtmp, width, height, filters, fitparams, polyord, top, left, scratch,
        ))
    })
}

/// Inner correction pass over caller-provided scratch (see
/// [`correct_tile`]).
#[allow(clippy::too_many_arguments)]
fn correct_tile_inner(
    image: &[f32],
    gtmp: &[f32],
    width: i32,
    height: i32,
    filters: u32,
    fitparams: &[[[f64; 16]; 2]; 2],
    polyord: usize,
    top: i32,
    left: i32,
    scratch: &mut CorrScratch,
) -> CorrPatch {
    let w = width as usize;
    let g = tile_geom(top, left, width, height);
    let rgb = &mut scratch.rgb;
    let [grbdiff, gshift] = &mut scratch.diffs;
    // Scatter plus green read-back (`:839-858`).
    for rr in g.rrmin..g.rrmax {
        let row = rr + top;
        let mut c = fc(rr as u32, g.ccmin as u32, filters);
        let c_diff = c ^ fc(rr as u32, (g.ccmin + 1) as u32, filters);
        for cc in g.ccmin..g.ccmax {
            let col = cc + left;
            let indx = (row as usize) * w + (col as usize);
            let indx1 = (rr as usize) * TS_USIZE + (cc as usize);
            rgb[c as usize][indx1] = image[indx];
            if (c & 1) == 0 {
                rgb[1][indx1] = gtmp[indx];
            }
            c ^= c_diff;
        }
    }
    // Border fills, green mirrored alongside (`:860-940`).
    if g.rrmin > 0 {
        for rr in 0..BORDER {
            for cc in g.ccmin..g.ccmax {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let dst = (rr as usize) * TS_USIZE + (cc as usize);
                let src = ((BORDER2 - rr) as usize) * TS_USIZE + (cc as usize);
                rgb[c][dst] = rgb[c][src];
                rgb[1][dst] = rgb[1][src];
            }
        }
    }
    if g.rrmax < g.rr1 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in g.ccmin..g.ccmax {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((left + cc) as usize);
                let dst = ((g.rrmax + rr) as usize) * TS_USIZE + (cc as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    if g.ccmin > 0 {
        for rr in g.rrmin..g.rrmax {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let dst = (rr as usize) * TS_USIZE + (cc as usize);
                let src = (rr as usize) * TS_USIZE + ((BORDER2 - cc) as usize);
                rgb[c][dst] = rgb[c][src];
                rgb[1][dst] = rgb[1][src];
            }
        }
    }
    if g.ccmax < g.cc1 {
        for rr in g.rrmin..g.rrmax {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((top + rr) as usize) * w + ((width - cc - 2) as usize);
                let dst = (rr as usize) * TS_USIZE + ((g.ccmax + cc) as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    if g.rrmin > 0 && g.ccmin > 0 {
        for rr in 0..BORDER {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((BORDER2 - rr) as usize) * w + ((BORDER2 - cc) as usize);
                let dst = (rr as usize) * TS_USIZE + (cc as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    if g.rrmax < g.rr1 && g.ccmax < g.cc1 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((width - cc - 2) as usize);
                let dst = ((g.rrmax + rr) as usize) * TS_USIZE + ((g.ccmax + cc) as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    if g.rrmin > 0 && g.ccmax < g.cc1 {
        for rr in 0..BORDER {
            for cc in 0..BORDER.min(g.cc1 - g.ccmax) {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((BORDER2 - rr) as usize) * w + ((width - cc - 2) as usize);
                let dst = (rr as usize) * TS_USIZE + ((g.ccmax + cc) as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    if g.rrmax < g.rr1 && g.ccmin > 0 {
        for rr in 0..BORDER.min(g.rr1 - g.rrmax) {
            for cc in 0..BORDER {
                let c = fc(rr as u32, cc as u32, filters) as usize;
                let src = ((height - rr - 2) as usize) * w + ((BORDER2 - cc) as usize);
                let dst = ((g.rrmax + rr) as usize) * TS_USIZE + (cc as usize);
                rgb[c][dst] = image[src];
                rgb[1][dst] = gtmp[src];
            }
        }
    }
    // Fitted shifts evaluated and clamped (`:941-963`). The accumulation
    // is `float += double`, so each step rounds through `f64` once.
    let mut lbs = [[0.0f32; 2]; 2];
    let mut pow_v = 1.0f32;
    for i in 0..polyord {
        let mut pow_h = pow_v;
        for j in 0..polyord {
            let idx = polyord * i + j;
            lbs[0][0] = (f64::from(lbs[0][0]) + f64::from(pow_h) * fitparams[0][0][idx]) as f32;
            lbs[0][1] = (f64::from(lbs[0][1]) + f64::from(pow_h) * fitparams[0][1][idx]) as f32;
            lbs[1][0] = (f64::from(lbs[1][0]) + f64::from(pow_h) * fitparams[1][0][idx]) as f32;
            lbs[1][1] = (f64::from(lbs[1][1]) + f64::from(pow_h) * fitparams[1][1][idx]) as f32;
            pow_h *= g.hblock as f32;
        }
        pow_v *= g.vblock as f32;
    }
    lbs[0][0] = clampf(lbs[0][0], -BSLIM, BSLIM);
    lbs[0][1] = clampf(lbs[0][1], -BSLIM, BSLIM);
    lbs[1][0] = clampf(lbs[1][0], -BSLIM, BSLIM);
    lbs[1][1] = clampf(lbs[1][1], -BSLIM, BSLIM);
    // Bilinear parameters per color (`:965-991`); lane 1 stays unused.
    let mut shiftvfloor = [0i32; 3];
    let mut shiftvceil = [0i32; 3];
    let mut shifthfloor = [0i32; 3];
    let mut shifthceil = [0i32; 3];
    let mut shiftvfrac = [0.0f32; 3];
    let mut shifthfrac = [0.0f32; 3];
    let mut grbdir = [[0i32; 3]; 2];
    for c in (0..3).step_by(2) {
        let ci = c >> 1;
        shiftvfloor[c] = lbs[ci][0].floor() as i32;
        shiftvceil[c] = lbs[ci][0].ceil() as i32;
        if lbs[ci][0] < 0.0 {
            std::mem::swap(&mut shiftvfloor[c], &mut shiftvceil[c]);
        }
        shiftvfrac[c] = (lbs[ci][0] - shiftvfloor[c] as f32).abs();
        shifthfloor[c] = lbs[ci][1].floor() as i32;
        shifthceil[c] = lbs[ci][1].ceil() as i32;
        if lbs[ci][1] < 0.0 {
            std::mem::swap(&mut shifthfloor[c], &mut shifthceil[c]);
        }
        shifthfrac[c] = (lbs[ci][1] - shifthfloor[c] as f32).abs();
        grbdir[0][c] = if lbs[ci][0] > 0.0 { 2 } else { -2 };
        grbdir[1][c] = if lbs[ci][1] > 0.0 { 2 } else { -2 };
    }
    // Green sampled at the shift points (`:993-1012`).
    for rr in BORDERH..g.rr1 - BORDERH {
        let mut cc = BORDERH + (fc(rr as u32, 2, filters) & 1) as i32;
        while cc < g.cc1 - BORDERH {
            let cu = fc(rr as u32, cc as u32, filters) as usize;
            let indx = (rr as usize) * TS_USIZE + (cc as usize);
            let ginthfloor = mixf(
                rgb[1][((rr + shiftvfloor[cu]) as usize) * TS_USIZE + ((cc + shifthfloor[cu]) as usize)],
                rgb[1][((rr + shiftvfloor[cu]) as usize) * TS_USIZE + ((cc + shifthceil[cu]) as usize)],
                shifthfrac[cu],
            );
            let ginthceil = mixf(
                rgb[1][((rr + shiftvceil[cu]) as usize) * TS_USIZE + ((cc + shifthfloor[cu]) as usize)],
                rgb[1][((rr + shiftvceil[cu]) as usize) * TS_USIZE + ((cc + shifthceil[cu]) as usize)],
                shifthfrac[cu],
            );
            let gint = mixf(ginthfloor, ginthceil, shiftvfrac[cu]);
            let half = indx >> 1;
            grbdiff[half] = gint - rgb[cu][indx];
            gshift[half] = gint;
            cc += 2;
        }
    }
    shifthfrac[0] /= 2.0;
    shifthfrac[2] /= 2.0;
    shiftvfrac[0] /= 2.0;
    shiftvfrac[2] /= 2.0;
    // Color-difference interpolation back to the grid (`:1019-1101`).
    for rr in BORDER..g.rr1 - BORDER {
        let mut cc = BORDER + (fc(rr as u32, 2, filters) & 1) as i32;
        let mut indx = (rr as usize) * TS_USIZE + (cc as usize);
        while cc < g.cc1 - BORDER {
            let cu = fc(rr as u32, cc as u32, filters) as usize;
            let grbdiffold = rgb[1][indx] - rgb[cu][indx];
            let up_indx = ((rr - grbdir[0][cu]) as usize) * TS_USIZE + (cc as usize);
            let up_left_indx =
                ((rr - grbdir[0][cu]) as usize) * TS_USIZE + ((cc - grbdir[1][cu]) as usize);
            let grbdiffinthfloor = mixf(
                grbdiff[indx >> 1],
                grbdiff[((indx as i32 - grbdir[1][cu]) as usize) >> 1],
                shifthfrac[cu],
            );
            let grbdiffinthceil = mixf(
                grbdiff[up_indx >> 1],
                grbdiff[up_left_indx >> 1],
                shifthfrac[cu],
            );
            let mut grbdiffint = mixf(grbdiffinthfloor, grbdiffinthceil, shiftvfrac[cu]);
            let rbint = rgb[1][indx] - grbdiffint;
            if (rbint - rgb[cu][indx]).abs() < 0.25 * (rbint + rgb[cu][indx]) {
                if grbdiffold.abs() > grbdiffint.abs() {
                    rgb[cu][indx] = rbint;
                }
            } else {
                let p0 = 1.0 / (EPS + (rgb[1][indx] - gshift[indx >> 1]).abs());
                let p1 = 1.0 / (EPS + (rgb[1][indx] - gshift[((indx as i32 - grbdir[1][cu]) as usize) >> 1]).abs());
                let p2 = 1.0 / (EPS + (rgb[1][indx] - gshift[up_indx >> 1]).abs());
                let p3 = 1.0 / (EPS + (rgb[1][indx] - gshift[up_left_indx >> 1]).abs());
                grbdiffint = (p0 * grbdiff[indx >> 1]
                    + p1 * grbdiff[((indx as i32 - grbdir[1][cu]) as usize) >> 1]
                    + p2 * grbdiff[up_indx >> 1]
                    + p3 * grbdiff[up_left_indx >> 1])
                    / (p0 + p1 + p2 + p3);
                if grbdiffold.abs() > grbdiffint.abs() {
                    rgb[cu][indx] = rgb[1][indx] - grbdiffint;
                }
            }
            if grbdiffold * grbdiffint < 0.0 {
                rgb[cu][indx] = rgb[1][indx] - half_sum(grbdiffold, grbdiffint);
            }
            cc += 2;
            indx += 2;
        }
    }
    // Corrected pixels as a patch (`:1103-1112`).
    let row0 = (top + BORDER) as usize;
    let col_lo = (left + BORDER) as usize;
    let est_rows = (g.rr1 - BORDER2).max(0) as usize;
    let est_cols = ((g.cc1 - BORDER2).max(0) as usize / 2).saturating_add(1);
    let mut spans = Vec::with_capacity(est_rows);
    let mut values = Vec::with_capacity(est_rows * est_cols);
    for rr in BORDER..g.rr1 - BORDER {
        let c = fc(
            (rr + top) as u32,
            (left + BORDER + (fc((rr + top) as u32, 2, filters) & 1) as i32) as u32,
            filters,
        ) as usize;
        let offset = (fc(rr as u32, 2, filters) & 1) as usize;
        let mut count = 0usize;
        let mut cc = BORDER + offset as i32;
        while cc < g.cc1 - BORDER {
            values.push(rgb[c][(rr as usize) * TS_USIZE + (cc as usize)]);
            count += 1;
            cc += 2;
        }
        spans.push((col_lo + offset, count));
    }
    CorrPatch {
        row0,
        spans,
        values,
    }
}

/// Renders the module: scaled copy, the iteration loop (diagnose, fit,
/// correct), colorshift avoidance, and the scaled writeout — `process`
/// `:257-1222` minus the OpenCL half.
fn render(
    commit: &CacorrectCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    dims: &ProcessDims,
    scaler: f32,
) -> Result<(), PipeError> {
    let width = dims.width;
    let rows = dims.rows;
    let width_i32 = commit.frame_width;
    let height_i32 = commit.frame_height;
    let len = width.checked_mul(rows).ok_or_else(|| {
        PipeError::RoiMismatch("cacorrect frame overflows".to_owned())
    })?;
    // Scaled copy (`dt_iop_image_scaled_copy`, `:305`).
    let inv = 1.0 / scaler;
    let mut out = alloc_zeroed(len)?;
    input
        .as_slice()
        .par_chunks(dims.src_stride)
        .take(rows)
        .zip(out.par_chunks_mut(width))
        .for_each(|(src, dst)| {
            for (d, s) in dst.iter_mut().zip(src.iter()) {
                *d = inv * s;
            }
        });
    if commit.run_fast {
        writeout(&out, output, dims, scaler);
        return Ok(());
    }
    let hw = width.div_ceil(2);
    // Pre-correction values for the avoidance leg (`:331-344`).
    let oldraw = if commit.avoidshift {
        let mut oldraw = alloc_zeroed(rows * hw)?;
        oldraw
            .par_chunks_mut(hw)
            .take(rows)
            .enumerate()
            .for_each(|(r, dst)| {
                let src = &out[r * width..(r + 1) * width];
                let mut col = (fc(r as u32, 0, commit.filters) & 1) as usize;
                while col < width {
                    dst[col / 2] = src[col];
                    col += 2;
                }
            });
        Some(oldraw)
    } else {
        None
    };
    let mut gtmp = alloc_zeroed(len)?;
    let tiles = tile_list(width_i32, height_i32);
    let (vert, horiz) = block_grid(width_i32, height_i32);
    let blocks = (vert as usize)
        .checked_mul(horiz as usize)
        .ok_or_else(|| PipeError::RoiMismatch("cacorrect block grid overflows".to_owned()))?;
    let mut blockwt = alloc_zeroed(blocks)?;
    let mut blockshifts = vec![[0.0f32; 4]; blocks];
    let mut blockave = [[0.0f32; 2]; 2];
    let mut blocksqave = [[0.0f32; 2]; 2];
    let mut blockdenom = [[0.0f32; 2]; 2];
    let mut polyord = 4usize;
    let mut numpar = 16usize;
    let mut fitparams = [[[0.0f64; 16]; 2]; 2];
    let mut processpasstwo = true;
    for _ in 0..commit.iterations {
        if !processpasstwo {
            break;
        }
        // Diagnostic tiles in parallel; patches and partials merge in
        // tile order below, like single-threaded upstream.
        for chunk in tiles.chunks(CHUNK_TILES) {
            let diags: Vec<TileDiag> = chunk
                .par_iter()
                .map(|(top, left)| {
                    diagnose_tile(&out, width_i32, height_i32, commit.filters, *top, *left)
                })
                .collect::<Result<Vec<TileDiag>, PipeError>>()?;
            for diag in &diags {
                if diag.patch_width > 0 && !diag.patch.is_empty() {
                    let prow = diag.patch.len() / diag.patch_width;
                    for r in 0..prow {
                        let dst0 = (diag.patch_row0 + r) * width + diag.patch_col0;
                        gtmp[dst0..dst0 + diag.patch_width]
                            .copy_from_slice(&diag.patch[r * diag.patch_width..(r + 1) * diag.patch_width]);
                    }
                }
                let b = (diag.vblock as usize) * (horiz as usize) + (diag.hblock as usize);
                blockwt[b] = diag.blockwt;
                blockshifts[b] = [
                    diag.shifts[0][0],
                    diag.shifts[0][1],
                    diag.shifts[1][0],
                    diag.shifts[1][1],
                ];
                for dir in 0..2 {
                    for c in 0..2 {
                        blockave[dir][c] += diag.ave[dir][c];
                        blocksqave[dir][c] += diag.sqave[dir][c];
                        blockdenom[dir][c] += diag.denom[dir][c];
                    }
                }
            }
        }
        // Variance plus the border backfill and polynomial fit (`:690-821`).
        let mut blockvar = [[0.0f32; 2]; 2];
        for dir in 0..2 {
            for c in 0..2 {
                if blockdenom[dir][c] == 0.0 {
                    processpasstwo = false;
                    break;
                }
                blockvar[dir][c] = blocksqave[dir][c] / blockdenom[dir][c]
                    - sqrf(blockave[dir][c] / blockdenom[dir][c]);
            }
        }
        if processpasstwo {
            let h = horiz as usize;
            for v in 1..(vert as usize) - 1 {
                for c in 0..2 {
                    for i in 0..2 {
                        blockshifts[v * h][c * 2 + i] = blockshifts[v * h + 2][c * 2 + i];
                        blockshifts[v * h + h - 1][c * 2 + i] =
                            blockshifts[v * h + h - 3][c * 2 + i];
                    }
                }
            }
            for hh in 0..horiz as usize {
                for c in 0..2 {
                    for i in 0..2 {
                        blockshifts[hh][c * 2 + i] = blockshifts[2 * h + hh][c * 2 + i];
                        blockshifts[(vert as usize - 1) * h + hh][c * 2 + i] =
                            blockshifts[(vert as usize - 3) * h + hh][c * 2 + i];
                    }
                }
            }
            let mut polymat = [[[0.0f64; 256]; 2]; 2];
            let mut shiftmat = [[[0.0f64; 16]; 2]; 2];
            let mut numblox = [0i32; 2];
            for v in 1..vert - 1 {
                for hb in 1..horiz - 1 {
                    for c in 0..2 {
                        let mut bstemp = [0.0f32; 2];
                        for dir in 0..2 {
                            let p = [
                                blockshifts[((v - 1) * horiz + hb - 1) as usize][c * 2 + dir],
                                blockshifts[((v - 1) * horiz + hb) as usize][c * 2 + dir],
                                blockshifts[((v - 1) * horiz + hb + 1) as usize][c * 2 + dir],
                                blockshifts[(v * horiz + hb - 1) as usize][c * 2 + dir],
                                blockshifts[(v * horiz + hb) as usize][c * 2 + dir],
                                blockshifts[(v * horiz + hb + 1) as usize][c * 2 + dir],
                                blockshifts[((v + 1) * horiz + hb - 1) as usize][c * 2 + dir],
                                blockshifts[((v + 1) * horiz + hb) as usize][c * 2 + dir],
                                blockshifts[((v + 1) * horiz + hb + 1) as usize][c * 2 + dir],
                            ];
                            bstemp[dir] = median9(&p);
                        }
                        if sqrf(bstemp[0]) > CA_AUTO_STRENGTH * blockvar[0][c]
                            || sqrf(bstemp[1]) > CA_AUTO_STRENGTH * blockvar[1][c]
                        {
                            continue;
                        }
                        numblox[c] += 1;
                        let bw = f64::from(blockwt[(v * horiz + hb) as usize]);
                        let mut pow_v_init = 1.0f64;
                        for i in 0..polyord {
                            let mut pow_h_init = 1.0f64;
                            for j in 0..polyord {
                                let mut pow_v = pow_v_init;
                                for m in 0..polyord {
                                    let mut pow_h = pow_h_init;
                                    for n in 0..polyord {
                                        let inc = pow_v * pow_h * bw;
                                        let idx = numpar * (polyord * i + j) + (polyord * m + n);
                                        polymat[c][0][idx] += inc;
                                        polymat[c][1][idx] += inc;
                                        pow_h *= f64::from(hb);
                                    }
                                    pow_v *= f64::from(v);
                                }
                                let blkinc = pow_v_init * pow_h_init * bw;
                                shiftmat[c][0][polyord * i + j] += blkinc * f64::from(bstemp[0]);
                                shiftmat[c][1][polyord * i + j] += blkinc * f64::from(bstemp[1]);
                                pow_h_init *= f64::from(hb);
                            }
                            pow_v_init *= f64::from(v);
                        }
                    }
                }
            }
            numblox[1] = numblox[1].min(numblox[0]);
            if numblox[1] < 32 {
                polyord = 2;
                numpar = 4;
                if numblox[1] < 10 {
                    processpasstwo = false;
                }
            }
            if processpasstwo {
                for c in 0..2 {
                    for dir in 0..2 {
                        if !lin_eq_solve(
                            numpar,
                            &mut polymat[c][dir],
                            &mut shiftmat[c][dir],
                            &mut fitparams[c][dir],
                        ) {
                            processpasstwo = false;
                        }
                    }
                }
            }
            if processpasstwo {
                // Correction tiles in parallel; every patch lands only
                // after ALL tiles ran (upstream's barrier plus copy-back):
                // tiles read the pre-correction buffer, so merging one
                // chunk early would poison the next chunk's scatter.
                let mut all_patches = Vec::with_capacity(tiles.len());
                for chunk in tiles.chunks(CHUNK_TILES) {
                    let mut patches: Vec<CorrPatch> = chunk
                        .par_iter()
                        .map(|(top, left)| {
                            correct_tile(
                                &out,
                                &gtmp,
                                width_i32,
                                height_i32,
                                commit.filters,
                                &fitparams,
                                polyord,
                                *top,
                                *left,
                            )
                        })
                        .collect::<Result<Vec<CorrPatch>, PipeError>>()?;
                    all_patches.append(&mut patches);
                }
                for patch in &all_patches {
                    let mut vi = 0usize;
                    for (i, (col_start, count)) in patch.spans.iter().enumerate() {
                        let base = (patch.row0 + i) * width;
                        for k in 0..*count {
                            out[base + col_start + 2 * k] = patch.values[vi + k];
                        }
                        vi += count;
                    }
                }
            }
        }
    }
    if commit.avoidshift && processpasstwo {
        apply_avoidshift(oldraw.as_ref(), &mut out, width, rows, commit.filters)?;
    }
    writeout(&out, output, dims, scaler);
    Ok(())
}

/// Colorshift avoidance (`:1129-1192`): per-pixel red/blue ratios against
/// the pre-correction values, blurred, and multiplied back over the inner
/// frame. Factor rows parallelize (the two image rows sharing one factor
/// row always land on different planes — adjacent Bayer rows never share
/// their non-green color — and run in order within, so any word stays
/// deterministic).
fn apply_avoidshift(
    oldraw: Option<&Vec<f32>>,
    out: &mut [f32],
    width: usize,
    rows: usize,
    filters: u32,
) -> Result<(), PipeError> {
    let Some(oldraw) = oldraw else {
        return Err(PipeError::Backend(
            "cacorrect avoidshift without pre-correction values".to_owned(),
        ));
    };
    let hw = width.div_ceil(2);
    let hh = rows.div_ceil(2);
    let mut redfactor = alloc_zeroed(hh * hw)?;
    let mut bluefactor = alloc_zeroed(hh * hw)?;
    redfactor
        .par_chunks_mut(hw)
        .zip(bluefactor.par_chunks_mut(hw))
        .take(hh)
        .enumerate()
        .for_each(|(fr, (red_row, blue_row))| {
            for dr in 0..2 {
                let row = fr * 2 + dr;
                if row < rows {
                    let first_col = (fc(row as u32, 0, filters) & 1) as usize;
                    let color = fc(row as u32, first_col as u32, filters);
                    let plane: &mut [f32] = if color == 0 { &mut *red_row } else { &mut *blue_row };
                    let mut col = first_col;
                    while col < width {
                        let index = row * width + col;
                        let oindex = row * hw + col / 2;
                        plane[col / 2] = clampf(oldraw[oindex] / out[index], 0.5, 2.0);
                        col += 2;
                    }
                }
            }
        });
    if rows % 2 == 1 {
        for col in 0..hw {
            redfactor[(hh - 1) * hw + col] = redfactor[(hh - 2) * hw + col];
            bluefactor[(hh - 1) * hw + col] = bluefactor[(hh - 2) * hw + col];
        }
    }
    if width % 2 == 1 {
        let ng_row = 1 - (fc(0, 0, filters) & 1) as usize;
        let ng_col = (fc(ng_row as u32, 0, filters) & 1) as usize;
        let color = fc(ng_row as u32, ng_col as u32, filters);
        let plane = if color == 0 {
            &mut redfactor
        } else {
            &mut bluefactor
        };
        for r in 0..hh {
            plane[r * hw + hw - 1] = plane[r * hw + hw - 2];
        }
    }
    let max = [10.0f32];
    let min = [0.1f32];
    let mut red = GaussianBlur::new(hw as u32, hh as u32, 1, &max, &min, 30.0, GaussianOrder::Zero)
        .map_err(|err| PipeError::Backend(format!("cacorrect avoidshift blur: {err}")))?;
    let mut blue = GaussianBlur::new(hw as u32, hh as u32, 1, &max, &min, 30.0, GaussianOrder::Zero)
        .map_err(|err| PipeError::Backend(format!("cacorrect avoidshift blur: {err}")))?;
    red.blur_in_place(&mut redfactor)
        .map_err(|err| PipeError::Backend(format!("cacorrect avoidshift blur: {err}")))?;
    blue.blur_in_place(&mut bluefactor)
        .map_err(|err| PipeError::Backend(format!("cacorrect avoidshift blur: {err}")))?;
    if rows > 4 && width > 2 {
        out.par_chunks_mut(width)
            .take(rows)
            .enumerate()
            .skip(2)
            .take(rows - 4)
            .for_each(|(row, dst)| {
                let first_col = (fc(row as u32, 0, filters) & 1) as usize;
                let color = fc(row as u32, first_col as u32, filters);
                let plane = if color == 0 { &redfactor } else { &bluefactor };
                let mut col = first_col;
                while col < width - 2 {
                    dst[col] *= plane[(row / 2) * hw + col / 2];
                    col += 2;
                }
            });
    }
    Ok(())
}

/// Scaled writeout (`writeout`, `:1195-1212`): identity geometry here, so
/// every pixel maps one to one.
fn writeout(out: &[f32], output: &mut PlaneMut<'_>, dims: &ProcessDims, scaler: f32) {
    out.par_chunks(dims.width)
        .take(dims.rows)
        .zip(output.as_mut_slice().par_chunks_mut(dims.dst_stride))
        .for_each(|(src, dst)| {
            for (d, s) in dst.iter_mut().zip(src.iter()) {
                *d = s * scaler;
            }
        });
}
