// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/highlights.c,
// src/iop/hlreconstruct/lch.c, src/iop/hlreconstruct/opposed.c,
// src/iop/hlreconstruct/laplacian.c, decompose_2D_Bspline et al from
// src/common/bspline.h, dwt_interleave_rows from src/common/dwt.h,
// interpolate_bilinear from src/common/fast_guided_filter.h, the poisson
// noise leg from src/develop/noise_generator.h, dt_box_mean from
// src/common/box_filters.cc, and _calc_refavg from
// src/iop/hlreconstruct/segbased.c @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers).
// Modified for Lightamer: 2026-11-28 transcribed to Rust (clip/LCH/opposed
// methods incl. commit, roi pair, tiling; inpaint/laplacian/segmentation
// refused, GUI/masks/OpenCL not transcribed).
// Modified for Lightamer: 2026-11-29 transcribed the guided-laplacian
// method (wavelet reconstruction with its bspline/dwt/bilinear/noise/
// box-mean dependencies; inpaint/segmentation still refused).
// Modified for Lightamer: 2026-11-29 transcribed color inpainting and the
// D65-late chroma legs (clip/opposed read temperature's published pair now;
// only segmentation still refuses).
// Modified for Lightamer: 2026-11-29 transcribed the segmentation-based
// method (segbased driver with its segmentation/distance/gaussian/poisson/
// box-mean dependencies; all six methods render now).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (params v5
// drops the blend weights, commit falls back to clip on 4Bayer, late legs
// read pipe->wb via the enabled gate; opposed/segmentation follow the
// reworked mask, double-sum, and candidate code).
//! Upstream anchors (`src/iop/highlights.c` @ `0217b5f1d5`): `process`
//! `:859-1049`, `process_clip` `:751-802`, `commit_params` `:1051-1099`,
//! `modify_roi_out` `:371-380`, `modify_roi_in` `:385-417`, `tiling_callback`
//! `:419-490`, `init_pipe`/`cleanup_pipe` `:1182-1191`. The LCH legs come
//! from `src/iop/hlreconstruct/lch.c`, the opposed leg from
//! `src/iop/hlreconstruct/opposed.c` (`_process_opposed`), the laplacian leg
//! from `src/iop/hlreconstruct/laplacian.c` (see `laplacian.rs` for its
//! header dependencies), the inpaint legs from
//! `src/iop/hlreconstruct/inpaint.c` (see `inpaint.rs`), the opposed
//! reference average from `src/iop/hlreconstruct/segbased.c:196-232`, and
//! the segmentation driver from `src/iop/hlreconstruct/segbased.c` plus
//! `segmentation.c` (see `segments.rs`/`segmentation.rs`). Opposed and
//! segments take the whole frame in and write only the `roi_out` window
//! (`opposed.c:432-459`, `segbased.c:715-764`); the other four legs are
//! roi-identity.
mod inpaint;
mod laplacian;
mod lch;
mod opposed;
mod segmentation;
mod segments;

use std::sync::Arc;

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo,
    IopModule, ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType,
    ParamsDesc, PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule, TilingReq,
    get_float, get_int,
};
use rayon::prelude::*;
use serde_json::{Map, Value};

/// Clip method (`DT_IOP_HIGHLIGHTS_CLIP`).
pub const MODE_CLIP: i32 = 0;
/// LCH reconstruction (`DT_IOP_HIGHLIGHTS_LCH`).
pub const MODE_LCH: i32 = 1;
/// Inpaint reconstruction (`DT_IOP_HIGHLIGHTS_INPAINT`), "reconstruct color".
pub const MODE_INPAINT: i32 = 2;
/// Guided laplacians (`DT_IOP_HIGHLIGHTS_LAPLACIAN`): Bayer only (upstream
/// falls back to opposed off Bayer, so X-Trans refuses typed here).
pub const MODE_LAPLACIAN: i32 = 3;
/// Segmentation based (`DT_IOP_HIGHLIGHTS_SEGMENTS`): whole-frame like
/// opposed (unclipped tiles pass the pre-pass through).
pub const MODE_SEGMENTS: i32 = 4;
/// Inpaint opposed (`DT_IOP_HIGHLIGHTS_OPPOSED`), the default.
pub const MODE_OPPOSED: i32 = 5;

/// Per-method clip scale (`highlights_clip_magics`, `highlights.c:55`):
/// some algorithms clip below the UI threshold. Indexed by method tag.
const CLIP_MAGICS: [f32; 6] = [1.0, 1.0, 0.987, 0.995, 0.987, 0.987];

/// Settings: the ten upstream parameters in struct order (`highlights.c:105-117`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "mode",
        ty: ParamType::Int,
    },
    ParamField {
        name: "strength",
        ty: ParamType::Float,
    },
    ParamField {
        name: "clip",
        ty: ParamType::Float,
    },
    ParamField {
        name: "noise_level",
        ty: ParamType::Float,
    },
    ParamField {
        name: "iterations",
        ty: ParamType::Int,
    },
    ParamField {
        name: "scales",
        ty: ParamType::Int,
    },
    ParamField {
        name: "candidating",
        ty: ParamType::Float,
    },
    ParamField {
        name: "combine",
        ty: ParamType::Float,
    },
    ParamField {
        name: "recovery",
        ty: ParamType::Int,
    },
    ParamField {
        name: "solid_color",
        ty: ParamType::Float,
    },
];

/// Module descriptor: id + orders from the A3 stub, everything else filled
/// from upstream (`default_group()` BASIC first, `flags()` blending +
/// tiling, single instance, RAW on both sides — the module refuses
/// non-mosaic input, so RGB never reaches it).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "highlights",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 4.0,
            tie: 4,
        },
        jpg: OrderKey {
            priority: 4.0,
            tie: 4,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::TILING.union(ModuleFlags::BLEND)),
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
    Arc::new(HighlightsModule)
}

/// The highlights module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct HighlightsModule;

/// Sealed commit product: the ten parameters plus the full-frame size
/// (the opposed `roi_in` leg needs it) and the mosaic kind (the LCH tiling
/// overlap needs it). Fixed-size stack data; the [`CommitData`] `Arc` is its
/// only heap.
#[allow(dead_code)]
// The stored-but-unread settings mirror upstream's `memcpy` of params into
// data; the segmentation-only settings wait for their method without a
// second commit shape.
#[derive(Debug, Clone, Copy)]
struct HighlightsCommit {
    mode: i32,
    strength: f32,
    clip: f32,
    noise_level: f32,
    iterations: i32,
    scales: i32,
    candidating: f32,
    combine: f32,
    recovery: i32,
    solid_color: f32,
    // Commit-sealed decode size (B9-1 keeps it: this module orders 4.0,
    // ahead of flip 16.0 / crop 24.5, so no geometry module can change
    // the frame before it; upstream reads `piece->buf_in` instead,
    // `highlights.c:414-415`).
    frame_width: i32,
    frame_height: i32,
    is_xtrans: bool,
}

/// Reads an optional tagged float: strict shape when present, [`None`] when
/// the key is absent (the caller falls back to the upstream default).
fn get_opt_float(params: &Map<String, Value>, name: &str) -> Result<Option<f64>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_float(params, name).map(Some)
}

/// Reads an optional tagged int: strict shape when present, [`None`] when
/// the key is absent.
fn get_opt_int(params: &Map<String, Value>, name: &str) -> Result<Option<i64>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_int(params, name).map(Some)
}

/// Checks one float parameter against its upstream `$MIN..=$MAX` domain.
/// A range check also rejects NaN and infinities, like the GUI sliders that
/// cannot produce them.
fn check_float(name: &str, value: f64, min: f64, max: f64) -> Result<f32, PipeError> {
    if !(min..=max).contains(&value) {
        return Err(PipeError::InvalidParams(format!(
            "highlights '{name}' wants {min}..={max}, found {value}"
        )));
    }
    #[expect(clippy::cast_possible_truncation)]
    // Narrowing a small finite double to float rounds once, like the C
    // params the GUI sliders produce.
    Ok(value as f32)
}

/// Checks one int parameter against its upstream domain.
fn check_int(name: &str, value: i64, min: i64, max: i64) -> Result<i32, PipeError> {
    if !(min..=max).contains(&value) {
        return Err(PipeError::InvalidParams(format!(
            "highlights '{name}' wants {min}..={max}, found {value}"
        )));
    }
    i32::try_from(value).map_err(|_| {
        PipeError::InvalidParams(format!("highlights '{name}' out of range: {value}"))
    })
}

/// Parses the method tag: one of the six upstream values, opposed by default.
///
/// # Errors
///
/// [`PipeError::InvalidParams`] for a mistyped or out-of-domain tag.
fn parse_mode(params: &Map<String, Value>) -> Result<i32, PipeError> {
    let Some(v) = get_opt_int(params, "mode")? else {
        return Ok(MODE_OPPOSED);
    };
    if !(0..=5).contains(&v) {
        return Err(PipeError::InvalidParams(format!(
            "highlights 'mode' wants 0..=5, found {v}"
        )));
    }
    i32::try_from(v)
        .map_err(|_| PipeError::InvalidParams(format!("highlights 'mode' out of range: {v}")))
}

/// The ten parsed parameters, before the commit-time gates.
struct ParsedParams {
    mode: i32,
    strength: f32,
    clip: f32,
    noise_level: f32,
    iterations: i32,
    scales: i32,
    candidating: f32,
    combine: f32,
    recovery: i32,
    solid_color: f32,
}

/// Parses and validates the ten parameters: strict shape, upstream
/// domains, absent keys read upstream defaults. Unknown keys (like the
/// retired v4 blend weights) are ignored, so old history still parses.
///
/// # Errors
///
/// [`PipeError::InvalidParams`] for malformed parameters.
fn parse_params(params: &Map<String, Value>, image: &ImageInfo) -> Result<ParsedParams, PipeError> {
    let mode = parse_mode(params)?;
    let strength = check_float(
        "strength",
        get_opt_float(params, "strength")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    // Default clip is the UI default clamped by the sensor ceiling
    // (`reload_defaults`, `highlights.c:1339`): glib-`MIN` semantics, kept
    // verbatim (a NaN ceiling yields NaN there, unlike `f32::min`).
    let limit = image.raw.map_or(1.0, |raw| raw.linear_response_limit);
    let default_clip = f64::from(if 1.0f32 < limit { 1.0 } else { limit });
    let clip = check_float(
        "clip",
        get_opt_float(params, "clip")?.unwrap_or(default_clip),
        0.0,
        2.0,
    )?;
    let noise_level = check_float(
        "noise_level",
        get_opt_float(params, "noise_level")?.unwrap_or(0.0),
        0.0,
        0.5,
    )?;
    let iterations = check_int(
        "iterations",
        get_opt_int(params, "iterations")?.unwrap_or(30),
        1,
        256,
    )?;
    let scales = check_int("scales", get_opt_int(params, "scales")?.unwrap_or(6), 0, 11)?;
    let candidating = check_float(
        "candidating",
        get_opt_float(params, "candidating")?.unwrap_or(0.4),
        0.0,
        1.0,
    )?;
    let combine = check_float(
        "combine",
        get_opt_float(params, "combine")?.unwrap_or(2.0),
        0.0,
        8.0,
    )?;
    let recovery = check_int(
        "recovery",
        get_opt_int(params, "recovery")?.unwrap_or(0),
        0,
        6,
    )?;
    let solid_color = check_float(
        "solid_color",
        get_opt_float(params, "solid_color")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    Ok(ParsedParams {
        mode,
        strength,
        clip,
        noise_level,
        iterations,
        scales,
        candidating,
        combine,
        recovery,
        solid_color,
    })
}

/// Resolves commit data: parses the ten parameters, then applies the
/// commit-time gates (`commit_params`, `highlights.c:1051-1099`).
///
/// Upstream copies the params verbatim (`memcpy`), forces clip mode for
/// non-RAW input, 4Bayer captures, and out-of-range stored modes
/// (`:1067-1070`), and marks the tiling/OpenCL readiness. Here the copy is
/// the struct literal below; the non-RAW leg is dead (the mosaic refusal
/// below fires first) but kept in upstream order; the stored-mode clamp is
/// dead too (`parse_mode` refuses those typed instead of coercing them to
/// clip); readiness has no channel in this pipe (tiling refusal for opposed
/// arrives via `roi_in` + `tiling` + the whole-frame `process` gate instead).
///
/// # Errors
///
/// [`PipeError::InvalidParams`] for malformed parameters;
/// [`PipeError::UnsupportedFormat`] for non-mosaic input;
/// [`PipeError::Backend`] for laplacian on X-Trans (upstream falls back to
/// opposed off Bayer, so this pipe refuses instead of silently switching
/// methods).
fn resolve_commit(
    params: &Map<String, Value>,
    image: &ImageInfo,
    state: &mut PipeState,
) -> Result<HighlightsCommit, PipeError> {
    let parsed = parse_params(params, image)?;
    let raw_prep = image.is_raw();
    let four_bayer = image.raw.is_some_and(|raw| raw.four_bayer);
    let mut mode = parsed.mode;
    // For non-RAWs and 4Bayer captures always use clip (`:1067-1070`): the
    // non-RAW leg is dead below the mosaic refusal (mosaic implies RAW
    // here), kept for upstream order.
    if !raw_prep || four_bayer {
        mode = MODE_CLIP;
    }
    if !matches!(state.cfa, CfaPattern::Bayer(_) | CfaPattern::XTrans(_)) {
        return Err(PipeError::UnsupportedFormat(
            "highlights needs mosaic input; plain and linear-RAW legs land with the RGB input wave"
                .to_owned(),
        ));
    }
    // All six methods transcribe now; the segmentation arm renders through
    // `segments::run` (B3-2e).
    // Laplacian runs Bayer only: upstream's GUI falls back to opposed off
    // Bayer (`gui_changed`, `highlights.c:1229-1237`) and the tiling arm
    // requires it (`:447`), so X-Trans refuses typed here instead of
    // silently rendering another method.
    if mode == MODE_LAPLACIAN && matches!(state.cfa, CfaPattern::XTrans(_)) {
        return Err(PipeError::Backend(
            "highlights laplacian needs Bayer input; X-Trans falls back to opposed upstream".to_owned(),
        ));
    }
    // No D65-late gate: the clip, opposed, and segmentation legs read
    // temperature's published `pipe->wb` at process time (per-leg conditions,
    // like upstream).
    let frame_width = i32::try_from(image.width).map_err(|_| {
        PipeError::InvalidParams(format!("highlights frame width {} overflows", image.width))
    })?;
    let frame_height = i32::try_from(image.height).map_err(|_| {
        PipeError::InvalidParams(format!("highlights frame height {} overflows", image.height))
    })?;
    Ok(HighlightsCommit {
        mode,
        strength: parsed.strength,
        clip: parsed.clip,
        noise_level: parsed.noise_level,
        iterations: parsed.iterations,
        scales: parsed.scales,
        candidating: parsed.candidating,
        combine: parsed.combine,
        recovery: parsed.recovery,
        solid_color: parsed.solid_color,
        frame_width,
        frame_height,
        is_xtrans: matches!(state.cfa, CfaPattern::XTrans(_)),
    })
}

/// Bayer color number of one cell (R=0, G=1, B=2); non-RGB cells read green
/// (upstream tables hold Bayer colors only).
fn bayer_number(cell: CfaColor) -> u32 {
    match cell {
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
/// the `filters` word upstream's `FC` reads.
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let [a, b, c, d] = cells;
    let low =
        bayer_number(a) | bayer_number(b) << 2 | bayer_number(c) << 4 | bayer_number(d) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Shifts a Bayer pattern by the tile origin: upstream derives
/// `piece->filters` per tile (`dt_dev_prepare_piece_cfa` shifts the word
/// by `roi.x`/`roi.y`), so tile-local `FC` reads the shifted pattern.
/// Sibling copy of rawprepare's `shift_bayer` (same-layer crates cannot
/// share code): parity match, exact for the uniform words `bayer_filters`
/// encodes.
fn shift_bayer_cells(cells: [CfaColor; 4], ox: usize, oy: usize) -> [CfaColor; 4] {
    let [a, b, c, d] = cells;
    match (ox & 1, oy & 1) {
        (0, 0) => cells,
        (1, 0) => [b, a, d, c],
        (0, 1) => [c, d, a, b],
        _ => [d, c, b, a],
    }
}

/// Bayer color at tile `(row, col)`: upstream `FC`
/// (`imageop_math.h:162-165`), same shift shape.
fn bayer_color(row: usize, col: usize, filters: u32) -> usize {
    // `0xE` is upstream's decimal `14`, same value (`FC` masks row parity).
    let shift = (((row << 1) & 0xE) + (col & 1)) << 1;
    usize::try_from((filters >> shift) & 3).unwrap_or(0)
}

/// Lane number of one X-Trans cell: R/G/B to 0/1/2 (upstream tables hold
/// those only; anything else reads green).
fn xtrans_lane(cell: CfaColor) -> u8 {
    match cell {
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

/// Tile-local CFA lookup: upstream `fcol` (`imageop_math.h:218-225`) over the
/// region-shifted table (`dt_dev_prepare_piece_cfa` derives it per tile, so
/// tile pixel `(r, c)` sees `cells[((r + oy) % 6, (c + ox) % 6)]`). Built
/// once per `process` call from the process-time pattern plus the tile origin.
#[derive(Debug, Clone, Copy)]
enum ShiftedCfa {
    Bayer(u32),
    XTrans([[u8; 6]; 6]),
}

impl ShiftedCfa {
    /// Derives the tile-local table from the process-time pattern and origin.
    fn derive(cfa: CfaPattern, ox: usize, oy: usize) -> Option<Self> {
        match cfa {
            CfaPattern::Bayer(cells) => {
                Some(Self::Bayer(bayer_filters(shift_bayer_cells(cells, ox, oy))))
            }
            CfaPattern::XTrans(cells) => {
                let mut table = [[1u8; 6]; 6];
                for (j, row) in table.iter_mut().enumerate() {
                    for (i, slot) in row.iter_mut().enumerate() {
                        if let Some(cell) = cells.get(((j + oy) % 6) * 6 + (i + ox) % 6) {
                            *slot = xtrans_lane(*cell);
                        }
                    }
                }
                Some(Self::XTrans(table))
            }
            CfaPattern::None => None,
        }
    }

    /// Color number at tile `(row, col)`: 0/1/2.
    fn color_at(self, row: usize, col: usize) -> usize {
        match self {
            Self::Bayer(filters) => bayer_color(row, col, filters),
            Self::XTrans(table) => table
                .get(row % 6)
                .and_then(|r| r.get(col % 6))
                .copied()
                .unwrap_or(1)
                .into(),
        }
    }
}

impl IopModule for HighlightsModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(resolve_commit(params, image, state)?))
    }

    fn image_defaults(&self, image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`highlights.c:1281-1341`): opposed mode +
        // `MIN(clip, linear_response_limit)` + rawprep-and-not-monochrome
        // enabled (`:1295`). Absent keys already land there — mode falls
        // back to opposed, clip to the clamped UI default, and commit
        // forces clip for non-RAW/4Bayer captures — so the hook reports
        // only the switch.
        ImageDefaults {
            params: Map::new(),
            enabled: image.raw.is_some_and(|raw| !raw.monochrome && !raw.monochrome_bayer),
        }
    }

    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        let _ = data;
        // Identity, clamped non-negative (`modify_roi_out`, `:371-380`).
        Roi::new(rin.x.max(0), rin.y.max(0), rin.width, rin.height, rin.scale)
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        // Identity except opposed and segments, which want the whole image
        // at scale 1 (`modify_roi_in`, `:385-417`); the linear-RAW branch
        // there is dead here (commit refuses non-mosaic input).
        let Some(commit) = data.downcast_ref::<HighlightsCommit>() else {
            return rout;
        };
        if commit.mode == MODE_OPPOSED || commit.mode == MODE_SEGMENTS {
            Roi::new(0, 0, commit.frame_width, commit.frame_height, 1.0)
        } else {
            rout
        }
    }

    fn tiling(&self, data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        // Base 2.0/1.0/zero (`tiling_callback`, `:419-490`): the raster-mask
        // leg has no counterpart (no blending in this pipe).
        let mut req = TilingReq {
            factor: 2.0,
            maxbuf: 1.0,
            overhead: 0,
            overlap: 0,
            align: 1,
        };
        let Some(commit) = data.downcast_ref::<HighlightsCommit>() else {
            return req;
        };
        if commit.mode == MODE_OPPOSED {
            req.factor = 2.5;
        } else if commit.mode == MODE_LCH {
            req.overlap = u32::from(commit.is_xtrans) + 1;
        } else if commit.mode == MODE_LAPLACIAN && !commit.is_xtrans {
            // Wavelet arm (`:447-468`): two full-res plus six quarter-res
            // planes, the per-thread decompose row, and the wavelet-radius
            // overlap. Commit already refused X-Trans, so the Bayer gate
            // below only defends direct `tiling` calls.
            req.factor = 2.0 + 2.0 * 4.0 + 6.0 * 4.0 / (4.0 * 4.0);
            req.maxbuf = laplacian::tiling_maxbuf(rin.height, rayon::current_num_threads());
            req.overlap = laplacian::tiling_overlap(commit.scales, rin.scale);
        } else if commit.mode == MODE_SEGMENTS {
            // Segments arm (`:470-477`): untilingable, but upstream still
            // declares a factor for the pipe's memory check. Its 3.0x
            // undercounts the measured 5.04x (B3-2e 2048px probe), so the
            // factor below covers the measured planes; the overhead keeps
            // the upstream segment-table allowance verbatim.
            req.factor = segments::tiling_factor();
            req.overhead = segments::tiling_overhead(rout.width, rout.height);
        }
        req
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
        let Some(commit) = data.downcast_ref::<HighlightsCommit>() else {
            return Err(PipeError::Backend(
                "highlights opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(commit, input, output, rin, rout, state.cfa)?;
        let cfa = ShiftedCfa::derive(state.cfa, dims.ox, dims.oy).ok_or_else(|| {
            PipeError::UnsupportedFormat("highlights needs mosaic input".to_owned())
        })?;
        // Effective clip line (`process` `:927`: `clipper = d->clip *
        // highlights_clip_magics[dmode]`): inpaint and opposed scale by 0.987
        // and laplacian by 0.995 below the UI threshold, clip and LCH pass
        // through (x1.0, exact).
        let magic = usize::try_from(commit.mode)
            .ok()
            .and_then(|m| CLIP_MAGICS.get(m))
            .copied()
            .unwrap_or(1.0);
        let clipper = commit.clip * magic;
        // Per-lane lines for the clip leg (`process_clip`, `:777-782`): under
        // late correction each lane scales by applied-coeffs/D65 (the double
        // ratio narrowed once, like upstream's float `*=`); else all lanes
        // read the clip value, and the fourth always does. The gate is the
        // `dt_dev_wb_late_correction` helper: enabled and flag together.
        let temp = state.temperature;
        let clip_lanes = if temp.enabled && temp.late_correction {
            let [c0, c1, c2, _] = temp.coeffs;
            let [d0, d1, d2, _] = temp.d65_coeffs;
            let scaled = |c: f32, d: f64| narrow(f64::from(clipper) * (f64::from(c) / d));
            [scaled(c0, d0), scaled(c1, d1), scaled(c2, d2), clipper]
        } else {
            [clipper; 4]
        };
        match commit.mode {
            MODE_CLIP => run_clip(
                clip_lanes,
                input.as_slice(),
                output.as_mut_slice(),
                dims.rows,
                dims.width,
                dims.src_stride,
                dims.dst_stride,
                cfa,
            ),
            MODE_LCH => match state.cfa {
                CfaPattern::XTrans(_) => lch::run_xtrans(
                    clipper,
                    input.as_slice(),
                    output.as_mut_slice(),
                    dims.rows,
                    dims.width,
                    dims.src_stride,
                    dims.dst_stride,
                    cfa,
                ),
                _ => lch::run_bayer(
                    clipper,
                    input.as_slice(),
                    output.as_mut_slice(),
                    dims.rows,
                    dims.width,
                    dims.src_stride,
                    dims.dst_stride,
                    cfa,
                ),
            },
            MODE_OPPOSED => opposed::run(
                clipper,
                input.as_slice(),
                output.as_mut_slice(),
                dims.in_rows,
                dims.in_width,
                dims.rows,
                dims.width,
                dims.src_stride,
                dims.dst_stride,
                dims.win_x,
                dims.win_y,
                cfa,
                state,
            )?,
            MODE_LAPLACIAN => run_laplacian_leg(commit, input, output, &dims, cfa, clipper, rin.scale, state)?,
            MODE_INPAINT => run_inpaint_leg(clipper, input, output, &dims, cfa, state),
            MODE_SEGMENTS => run_segments_leg(commit, input, output, &dims, cfa, clipper, rin.scale, state)?,
            _ => {
                return Err(PipeError::Backend(format!(
                    "highlights method {} is not transcribed",
                    commit.mode
                )));
            }
        }
        // The clip, LCH, and inpaint modes clip to scene white and say so
        // (`process` `:1041-1048`): opposed/laplacian/segments keep
        // the signal scene-referred and leave the maxima alone. `max3f` reads
        // the first three lanes; the fourth is untouched.
        if matches!(commit.mode, MODE_CLIP | MODE_LCH | MODE_INPAINT) {
            let [a, b, c, _] = state.processed_maximum;
            let peak = 1.0f32.max(a.max(b).max(c));
            for slot in state.processed_maximum.iter_mut().take(3) {
                *slot = peak;
            }
        }
        Ok(())
    }
}

/// Runs the laplacian leg: per-lane clip lines from the threshold times the
/// process-time maxima (`process` laplacian arm, `:1023-1025`, fourth lane
/// the threshold), then the wavelet reconstruction. Split out so `process`
/// stays under the line cap.
#[allow(clippy::too_many_arguments)]
// One method leg with its geometry, CFA, clip line, and state; splitting
// further would scatter the dispatch.
fn run_laplacian_leg(
    commit: &HighlightsCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    dims: &ProcessDims,
    cfa: ShiftedCfa,
    clipper: f32,
    tile_scale: f32,
    state: &PipeState,
) -> Result<(), PipeError> {
    let maxima = state.processed_maximum;
    let clips = [
        clipper * maxima.first().copied().unwrap_or(1.0),
        clipper * maxima.get(1).copied().unwrap_or(1.0),
        clipper * maxima.get(2).copied().unwrap_or(1.0),
        clipper,
    ];
    let tune = laplacian::LaplacianTune {
        scales: commit.scales,
        iterations: commit.iterations,
        noise_level: commit.noise_level,
        solid_color: commit.solid_color,
    };
    laplacian::run(
        clips,
        input.as_slice(),
        output.as_mut_slice(),
        dims.rows,
        dims.width,
        dims.src_stride,
        dims.dst_stride,
        cfa,
        tune,
        tile_scale,
        state,
    )
}

/// One rounding into `f32`: the C `float` lvalue stores round once
/// (temperature's `narrow` is the sibling copy; same-layer crates cannot
/// share code).
#[expect(clippy::cast_possible_truncation)]
fn narrow(value: f64) -> f32 {
    value as f32
}

/// Runs the inpaint leg: per-lane clip lines from the threshold times the
/// process-time maxima (`process` inpaint arm, `:955-957`, fourth lane 1.0),
/// then the directional interpolation. Split out so `process` stays under the
/// line cap.
fn run_inpaint_leg(
    clipper: f32,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    dims: &ProcessDims,
    cfa: ShiftedCfa,
    state: &PipeState,
) {
    let [m0, m1, m2, _] = state.processed_maximum;
    let lanes = [clipper * m0, clipper * m1, clipper * m2, 1.0];
    match state.cfa {
        CfaPattern::XTrans(_) => inpaint::run_xtrans(
            lanes,
            input.as_slice(),
            output.as_mut_slice(),
            dims.rows,
            dims.width,
            dims.src_stride,
            dims.dst_stride,
            cfa,
        ),
        _ => inpaint::run_bayer(
            lanes,
            input.as_slice(),
            output.as_mut_slice(),
            dims.rows,
            dims.width,
            dims.src_stride,
            dims.dst_stride,
            cfa,
        ),
    }
}

/// Runs the segments leg (`process` segments arm, `:1004-1013`): the opposed
/// pre-pass plus the segmentation driver. Split out so `process` stays
/// under the line cap.
#[allow(clippy::too_many_arguments)]
// One method leg with its geometry, CFA, clip line, and state; splitting
// further would scatter the dispatch (same shape as `run_laplacian_leg`).
fn run_segments_leg(
    commit: &HighlightsCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    dims: &ProcessDims,
    cfa: ShiftedCfa,
    clipper: f32,
    tile_scale: f32,
    state: &mut PipeState,
) -> Result<(), PipeError> {
    segments::run(
        clipper,
        commit.strength,
        commit.noise_level,
        commit.candidating,
        commit.combine,
        commit.recovery,
        input.as_slice(),
        output.as_mut_slice(),
        dims.in_rows,
        dims.in_width,
        dims.rows,
        dims.width,
        dims.src_stride,
        dims.dst_stride,
        dims.win_x,
        dims.win_y,
        cfa,
        commit.is_xtrans,
        tile_scale,
        state,
    )
}

/// Checked process geometry: input/output shapes, strides, CFA origin shift,
/// and the output window's origin in input coordinates (zero unless opposed
/// or segments renders a sub-window, like upstream's `roi_out->x/y`).
struct ProcessDims {
    rows: usize,
    width: usize,
    in_rows: usize,
    in_width: usize,
    src_stride: usize,
    dst_stride: usize,
    ox: usize,
    oy: usize,
    win_x: usize,
    win_y: usize,
}

/// Checks the process call: single-channel mosaic planes, identity geometry
/// for clip/LCH/laplacian/inpaint (all four legs index the input with the
/// output shape, like upstream), and the whole frame in with a window out
/// for opposed/segments (their `roi_in` legs promise the frame; upstream
/// writes only the `roi_out` window, `opposed.c:432-459`/`segbased.c:715-764`).
/// Whole-row bounds before a lane spawns (same discipline as temperature:
/// strided planes with a short tail refuse instead of leaving zeros there).
/// Each plane is checked against its own shape: the input must hold the full
/// frame, the output the window.
// The window bound arithmetic runs in i64: raw i32 edge sums can overflow.
// (The exact-1.0 scale gate lives in `check_whole_frame_input` below with
// its float-cmp allow.)
fn process_dims(
    commit: &HighlightsCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
    cfa: CfaPattern,
) -> Result<ProcessDims, PipeError> {
    if matches!(cfa, CfaPattern::None) {
        return Err(PipeError::UnsupportedFormat(
            "highlights needs mosaic input".to_owned(),
        ));
    }
    if commit.mode == MODE_OPPOSED || commit.mode == MODE_SEGMENTS {
        // Whole-frame input plus an inside window out (both typed below).
        check_whole_frame_input(commit, rin)?;
        // Window gate: the output must sit inside the input, like upstream's
        // output loops addressing `row + roi_out->y` against `roi_in`.
        if !rout_inside_rin(rout, rin) {
            return Err(PipeError::RoiMismatch(format!(
                "highlights method {} needs rout inside rin, got rout ({},{}) {}x{} outside rin ({},{}) {}x{}",
                commit.mode,
                rout.x,
                rout.y,
                rout.width,
                rout.height,
                rin.x,
                rin.y,
                rin.width,
                rin.height
            )));
        }
    } else {
        // Shapes match or the caller miswired. Origins match too: the CFA legs
        // map the tile origin onto the pattern, so a split origin would
        // silently read the wrong phase.
        if rin.width != rout.width || rin.height != rout.height {
            return Err(PipeError::RoiMismatch(format!(
                "highlights needs equal shapes, got {}x{} in and {}x{} out",
                rin.width, rin.height, rout.width, rout.height
            )));
        }
        if rin.x != rout.x || rin.y != rout.y {
            return Err(PipeError::RoiMismatch(format!(
                "highlights needs equal origins, got ({},{}) in and ({},{}) out",
                rin.x, rin.y, rout.x, rout.y
            )));
        }
    }
    if input.channels() != output.channels() {
        return Err(PipeError::RoiMismatch(format!(
            "highlights channels differ: {} vs {}",
            input.channels(),
            output.channels()
        )));
    }
    if input.channels() != 1 {
        return Err(PipeError::UnsupportedFormat(format!(
            "highlights needs 1 channel, got {}",
            input.channels()
        )));
    }
    let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("highlights height {} overflows", rout.height))
    })?;
    let width = usize::try_from(rout.width.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("highlights width {} overflows", rout.width))
    })?;
    let in_rows = usize::try_from(rin.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("highlights height {} overflows", rin.height))
    })?;
    let in_width = usize::try_from(rin.width.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("highlights width {} overflows", rin.width))
    })?;
    let src_stride = input.stride();
    let dst_stride = output.stride();
    let fits = |stride: usize, row_len: usize, count: usize, len: usize| -> bool {
        row_len <= stride && count.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(src_stride, in_width, in_rows, input.as_slice().len())
        || !fits(dst_stride, width, rows, output.as_mut_slice().len())
    {
        return Err(PipeError::RoiMismatch(
            "highlights tile overruns its planes".to_owned(),
        ));
    }
    // Tile-origin phase for the CFA lookup: 2 for Bayer, 6 for X-Trans.
    let period = match cfa {
        CfaPattern::Bayer(_) => 2,
        _ => 6,
    };
    let ox = usize::try_from(rin.x.rem_euclid(period)).unwrap_or(0);
    let oy = usize::try_from(rin.y.rem_euclid(period)).unwrap_or(0);
    // Window origin in input coordinates: non-negative by the gates above.
    let win_x = usize::try_from(i64::from(rout.x) - i64::from(rin.x)).unwrap_or(0);
    let win_y = usize::try_from(i64::from(rout.y) - i64::from(rin.y)).unwrap_or(0);
    Ok(ProcessDims {
        rows,
        width,
        in_rows,
        in_width,
        src_stride,
        dst_stride,
        ox,
        oy,
        win_x,
        win_y,
    })
}

/// Refuses anything but the whole frame at the origin at scale 1 (upstream's
/// `process_tiling_ready = FALSE` for opposed/segments, `commit_params`
/// `:1039-1040`): a tiled call refuses here, typed, instead of computing
/// per-tile chrominance/candidates and rendering seams. The origin must be
/// zero too: upstream's output loops address the input with absolute
/// `row + roi_out->y` coordinates (`opposed.c:432-459`, `segbased.c:715-764`),
/// which only match tile-local reads at the origin (in-pipe the `roi_in` leg
/// always yields exactly this frame). Scale must be 1: upstream pins
/// `roi_in->scale = 1.0` (`:370`) and the segments slot budget reads
/// `pipe->iscale` (`segbased.c:478`), so any other scale would silently
/// mis-budget here.
#[allow(clippy::float_cmp)]
// Exact 1.0 identity, like upstream's assignment (`roi_in->scale = 1.0f`):
// any other scale mis-budgets the segments slots.
fn check_whole_frame_input(commit: &HighlightsCommit, rin: Roi) -> Result<(), PipeError> {
    if rin.x != 0
        || rin.y != 0
        || rin.width != commit.frame_width
        || rin.height != commit.frame_height
        || rin.scale != 1.0
    {
        return Err(PipeError::RoiMismatch(format!(
            "highlights method {} needs the whole frame {}x{} at the origin at scale 1, got ({},{}) {}x{} at scale {}",
            commit.mode,
            commit.frame_width,
            commit.frame_height,
            rin.x,
            rin.y,
            rin.width,
            rin.height,
            rin.scale
        )));
    }
    Ok(())
}

/// Whether `rout` sits inside `rin` (the opposed/segments window gate):
/// non-negative size, origin at or below the input origin, far corner within
/// bounds. Edge sums run in i64: raw i32 sums can overflow.
fn rout_inside_rin(rout: Roi, rin: Roi) -> bool {
    rout.width >= 0
        && rout.height >= 0
        && rout.x >= rin.x
        && rout.y >= rin.y
        && i64::from(rout.x) + i64::from(rout.width)
            <= i64::from(rin.x) + i64::from(rin.width)
        && i64::from(rout.y) + i64::from(rout.height)
            <= i64::from(rin.y) + i64::from(rin.height)
}

/// Renders the clip leg row-parallel (rayon): per-sensel minimum against the
/// sensel's lane line (`process_clip`, `highlights.c:751-802`, mosaic arm).
/// Upstream reads the input with an out-of-region zero-fill, which is dead
/// under the identity geometry checked above, so pixels map one to one.
/// Rows are independent. `clips` is the caller-computed per-lane line (under
/// late correction each lane carries its applied-coeffs/D65 scale, `:777-782`).
#[allow(clippy::too_many_arguments)]
fn run_clip(
    clips: [f32; 4],
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    cfa: ShiftedCfa,
) {
    if rows == 0 || width == 0 {
        return; // empty loops upstream, plus a zero stride would panic below
    }
    let [c0, c1, c2, c3] = clips;
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, d_row)| {
            let s_row = src.get(r * src_stride..(r + 1) * src_stride).unwrap_or(&[]);
            for (c, slot) in d_row.iter_mut().take(width).enumerate() {
                let input = s_row.get(c).copied().unwrap_or(0.0);
                let cut = match cfa.color_at(r, c) {
                    0 => c0,
                    1 => c1,
                    2 => c2,
                    _ => c3,
                };
                *slot = input.min(cut);
            }
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_precision_loss)]
    use super::{
        HighlightsCommit, MODE_CLIP, MODE_INPAINT, MODE_LAPLACIAN, MODE_LCH, MODE_OPPOSED,
        MODE_SEGMENTS, create, resolve_commit,
    };
    use lightamer_iop_traits::{
        CfaColor, CfaPattern, ColorSpace, ImageInfo, ModuleGroup, PipeError, PipeKind, PipeState,
        Plane, PlaneMut, RawFacts, Roi, RoiCtx,
    };
    use serde_json::{Map, Value, json};

    fn raw_facts() -> RawFacts {
        RawFacts {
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
            uncropped_width: 64,
            uncropped_height: 64,
            linear_response_limit: 1.0,
            iso: 0.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        }
    }

    fn raw_image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(raw_facts())
    }

    fn commit_of(params: &Map<String, Value>, image: &ImageInfo) -> HighlightsCommit {
        let mut state = PipeState::from_image(image);
        resolve_commit(params, image, &mut state).expect("commit")
    }

    fn float_cell(value: f64) -> Value {
        json!({"type": "float", "value": value})
    }

    fn int_cell(value: i64) -> Value {
        json!({"type": "int", "value": value})
    }

    #[test]
    fn absent_keys_read_upstream_defaults() {
        let commit = commit_of(&Map::new(), &raw_image());
        assert_eq!(commit.mode, MODE_OPPOSED);
        assert_eq!(commit.strength, 0.0);
        assert_eq!(commit.clip, 1.0);
        assert_eq!(commit.noise_level, 0.0);
        assert_eq!(commit.iterations, 30);
        assert_eq!(commit.scales, 6);
        assert_eq!(commit.candidating, 0.4);
        assert_eq!(commit.combine, 2.0);
        assert_eq!(commit.recovery, 0);
        assert_eq!(commit.solid_color, 0.0);
        assert_eq!((commit.frame_width, commit.frame_height), (64, 64));
        assert!(!commit.is_xtrans);
    }

    #[test]
    fn default_clip_clamps_to_the_sensor_ceiling() {
        let mut facts = raw_facts();
        facts.linear_response_limit = 0.8;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        assert_eq!(commit_of(&Map::new(), &image).clip, 0.8);
    }

    #[test]
    fn explicit_params_round_trip_verbatim() {
        let params = json!({
            "mode": int_cell(1),
            "strength": float_cell(0.75),
            "clip": float_cell(1.5),
            "noise_level": float_cell(0.1),
            "iterations": int_cell(7),
            "scales": int_cell(3),
            "candidating": float_cell(0.9),
            "combine": float_cell(4.0),
            "recovery": int_cell(2),
            "solid_color": float_cell(0.3),
        });
        let commit = commit_of(params.as_object().unwrap(), &raw_image());
        assert_eq!(commit.mode, MODE_LCH);
        assert_eq!(commit.strength, 0.75);
        assert_eq!(commit.clip, 1.5);
        assert_eq!(commit.noise_level, 0.1);
        assert_eq!(commit.iterations, 7);
        assert_eq!(commit.scales, 3);
        assert_eq!(commit.candidating, 0.9);
        assert_eq!(commit.combine, 4.0);
        assert_eq!(commit.recovery, 2);
        assert_eq!(commit.solid_color, 0.3);
    }

    #[test]
    fn out_of_domain_params_refuse_typed() {
        let image = raw_image();
        let cases: Vec<(&str, Value)> = vec![
            ("mode", int_cell(6)),
            ("mode", int_cell(-1)),
            ("strength", float_cell(1.5)),
            ("clip", float_cell(2.5)),
            ("clip", float_cell(f64::NAN)),
            ("noise_level", float_cell(0.6)),
            ("iterations", int_cell(0)),
            ("iterations", int_cell(257)),
            ("scales", int_cell(12)),
            ("candidating", float_cell(-0.1)),
            ("combine", float_cell(8.5)),
            ("recovery", int_cell(7)),
            ("solid_color", float_cell(1.1)),
        ];
        for (key, cell) in cases {
            let mut params = Map::new();
            params.insert(key.to_owned(), cell);
            let mut state = PipeState::from_image(&image);
            assert!(
                matches!(
                    resolve_commit(&params, &image, &mut state),
                    Err(PipeError::InvalidParams(_))
                ),
                "{key} refuses typed"
            );
        }
    }

    #[test]
    fn four_bayer_captures_fall_back_to_clip() {
        let mut facts = raw_facts();
        facts.four_bayer = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        for mode in [MODE_LCH, MODE_INPAINT, MODE_LAPLACIAN, MODE_SEGMENTS, MODE_OPPOSED] {
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(mode.into()));
            assert_eq!(commit_of(&params, &image).mode, MODE_CLIP);
        }
    }

    #[test]
    fn retired_blend_keys_are_ignored() {
        // v4 history carries blendL/blendC; v5 dropped them, and unknown
        // keys never fail parsing (even mistyped ones).
        let params = json!({
            "mode": int_cell(0),
            "blendL": float_cell(0.5),
            "blendC": json!({"type": "int", "value": 3}),
        });
        let commit = commit_of(params.as_object().unwrap(), &raw_image());
        assert_eq!((commit.mode, commit.clip), (MODE_CLIP, 1.0));
    }

    #[test]
    fn all_six_modes_commit() {
        let image = raw_image();
        for mode in [MODE_CLIP, MODE_LCH, MODE_INPAINT, MODE_LAPLACIAN, MODE_SEGMENTS, MODE_OPPOSED]
        {
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(mode.into()));
            let mut state = PipeState::from_image(&image);
            let commit = resolve_commit(&params, &image, &mut state).expect("mode commits");
            assert_eq!(commit.mode, mode);
        }
    }

    #[test]
    fn non_mosaic_input_refuses_typed() {
        // Plain RGB render (no sensor facts at all).
        let plain = ImageInfo::new(64, 64, ColorSpace::Rgb);
        let mut state = PipeState::from_image(&plain);
        assert!(matches!(
            resolve_commit(&Map::new(), &plain, &mut state),
            Err(PipeError::UnsupportedFormat(_))
        ));
        // RAW capture that already lost its mosaic (linear sRAW shape).
        let mut facts = raw_facts();
        facts.cfa = CfaPattern::None;
        let linear = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        let mut state = PipeState::from_image(&linear);
        assert!(matches!(
            resolve_commit(&Map::new(), &linear, &mut state),
            Err(PipeError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn d65_late_chain_commits_on_every_transcribed_leg() {
        // Temperature publishes the applied/D65 pair now, so no leg refuses
        // late chains anymore: clip scales per lane, opposed corrects its
        // reference average, and LCH/laplacian/inpaint never read the pair.
        let image = raw_image();
        for mode in [MODE_CLIP, MODE_LCH, MODE_INPAINT, MODE_LAPLACIAN, MODE_OPPOSED] {
            for (enabled, late) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut params = Map::new();
                params.insert("mode".to_owned(), int_cell(mode.into()));
                let mut state = PipeState::from_image(&image);
                state.temperature.enabled = enabled;
                state.temperature.late_correction = late;
                let outcome = resolve_commit(&params, &image, &mut state);
                assert!(outcome.is_ok(), "mode {mode} enabled={enabled} late={late}");
                assert_eq!(outcome.expect("checked").mode, mode);
            }
        }
    }

    #[test]
    fn clip_leg_clamps_and_reports_the_maximum() {
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_CLIP.into()));
        params.insert("clip".to_owned(), float_cell(1.0));
        let mut commit_state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let input = vec![0.5f32, 1.5, 2.5, 0.25];
        let mut output = vec![0.0f32; 4];
        let roi = Roi::new(0, 0, 2, 2, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 2, 2, 2, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 2, 2, 2, 1).expect("output plane");
        let mut state = PipeState::from_image(&image);
        module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output, vec![0.5, 1.0, 1.0, 0.25]);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn late_flag_without_enabled_leaves_all_late_legs_unit() {
        // `dt_dev_wb_late_correction` (`format.h:104-108`): the flag alone
        // corrects nothing — only enabled-plus-flag does. A (false, true)
        // chain renders exactly like (false, false) on every leg that
        // reads `pipe->wb`, even with skewed multipliers.
        let module = create();
        for mode in [MODE_CLIP, MODE_OPPOSED, MODE_SEGMENTS] {
            let edge = if mode == MODE_SEGMENTS { 48u32 } else { 32u32 };
            let edge_i = i32::try_from(edge).expect("edge fits");
            let image = ImageInfo::new(edge, edge, ColorSpace::Raw).with_raw(raw_facts());
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(mode.into()));
            params.insert("clip".to_owned(), float_cell(1.0));
            let run = |enabled: bool, late: bool| {
                let mut commit_state = PipeState::from_image(&image);
                let data = module
                    .commit(&params, &image, &mut commit_state, PipeKind::Full)
                    .expect("commit");
                let cells = usize::try_from(edge * edge).expect("tile fits");
                // Bright-but-unclipped floor with a slightly-clipped block:
                // the reconstruction (`max(input, ref + chroma)`) can land
                // on either arm, so the late scaling stays observable.
                let mut input = vec![0.9f32; cells];
                let stride = usize::try_from(edge).expect("edge fits");
                for r in 8..16 {
                    for c in 8..16 {
                        input[r * stride + c] = 1.2;
                    }
                }
                let mut output = vec![0.0f32; cells];
                let roi = Roi::new(0, 0, edge_i, edge_i, 1.0);
                let input_plane =
                    Plane::from_slice_channels(&input, edge, edge, stride, 1).expect("input");
                let mut output_plane =
                    PlaneMut::from_slice_channels(&mut output, edge, edge, stride, 1)
                        .expect("output");
                let mut state = PipeState::from_image(&image);
                state.temperature.enabled = enabled;
                state.temperature.late_correction = late;
                state.temperature.coeffs = [0.5, 1.0, 0.75, 1.0];
                state.temperature.d65_coeffs = [1.0, 1.0, 1.0, 1.0];
                module
                    .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
                    .expect("process");
                output
            };
            assert_eq!(run(false, true), run(false, false), "mode {mode}: flag alone is unit");
            assert_ne!(run(true, true), run(true, false), "mode {mode}: enabled flag applies");
        }
    }

    #[test]
    fn clip_leg_scales_per_lane_under_late_correction() {
        // Lanes read 1.0 * applied-coeffs/D65 (`:777-782`): R 1/2, G 1, B 1/1.5.
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_CLIP.into()));
        params.insert("clip".to_owned(), float_cell(1.0));
        let mut commit_state = PipeState::from_image(&image);
        commit_state.temperature.enabled = true;
        commit_state.temperature.late_correction = true;
        let data = module
            .commit(&params, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        // RGGB 2x2: R and B overexposed, both greens quiet.
        let input = vec![1.5f32, 0.5, 0.5, 1.5];
        let mut output = vec![0.0f32; 4];
        let roi = Roi::new(0, 0, 2, 2, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 2, 2, 2, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 2, 2, 2, 1).expect("output plane");
        let mut state = PipeState::from_image(&image);
        state.temperature.enabled = true;
        state.temperature.late_correction = true;
        state.temperature.coeffs = [1.0, 1.0, 1.0, 1.0];
        state.temperature.d65_coeffs = [2.0, 1.0, 1.5, 1.0];
        module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect("process");
        let blue = super::narrow(1.0 / 1.5);
        assert_eq!(output, vec![0.5, 0.5, 0.5, blue]);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn inpaint_commits_tiles_base_and_passes_unclipped_through() {
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_INPAINT.into()));
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("commit");
        // Identity roi, base tiling (no overlap arm upstream).
        let tile = Roi::new(8, 8, 16, 16, 1.0);
        let ctx = RoiCtx::new(tile, tile);
        assert_eq!(module.roi_out(&data, tile), tile);
        assert_eq!(module.roi_in(&data, tile, ctx), tile);
        let req = module.tiling(&data, &tile, &tile);
        assert_eq!((req.factor, req.maxbuf, req.overlap, req.align), (2.0, 1.0, 0, 1));
        assert_eq!(req.overhead, 0);
        // Unclipped pixels land on pass 3 untouched; the maxima update runs
        // (`:1041-1048` covers inpaint) but unit maxima stay unit.
        let input = vec![0.5f32; 32 * 32];
        let mut output = vec![0.0f32; 32 * 32];
        let roi = Roi::new(0, 0, 32, 32, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 32, 32, 32, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 32, 32, 32, 1).expect("output plane");
        let mut state = PipeState::from_image(&image);
        module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn roi_pair_is_identity_for_clip_and_whole_frame_for_opposed() {
        let module = create();
        let image = raw_image();
        let tile = Roi::new(8, 8, 16, 16, 1.0);
        let ctx = RoiCtx::new(Roi::new(0, 0, 64, 64, 1.0), Roi::new(0, 0, 64, 64, 1.0));
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_CLIP.into()));
        let mut state = PipeState::from_image(&image);
        let clip = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("clip commit");
        assert_eq!(module.roi_out(&clip, tile), tile);
        assert_eq!(module.roi_in(&clip, tile, ctx), tile);
        params.insert("mode".to_owned(), int_cell(MODE_OPPOSED.into()));
        let opposed = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("opposed commit");
        assert_eq!(module.roi_out(&opposed, tile), tile);
        assert_eq!(
            module.roi_in(&opposed, tile, ctx),
            Roi::new(0, 0, 64, 64, 1.0)
        );
        params.insert("mode".to_owned(), int_cell(MODE_SEGMENTS.into()));
        let segments = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("segments commit");
        assert_eq!(module.roi_out(&segments, tile), tile);
        assert_eq!(
            module.roi_in(&segments, tile, ctx),
            Roi::new(0, 0, 64, 64, 1.0)
        );
    }

    #[test]
    fn tiling_matches_upstream_per_mode() {
        let module = create();
        let image = raw_image();
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let req_for = |mode: i32| {
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(mode.into()));
            let mut state = PipeState::from_image(&image);
            let data = module
                .commit(&params, &image, &mut state, PipeKind::Full)
                .expect("commit");
            module.tiling(&data, &roi, &roi)
        };
        let clip = req_for(MODE_CLIP);
        assert_eq!((clip.factor, clip.maxbuf, clip.overlap, clip.align), (2.0, 1.0, 0, 1));
        assert_eq!(clip.overhead, 0);
        let opposed = req_for(MODE_OPPOSED);
        assert_eq!(opposed.factor, 2.5);
        assert_eq!(opposed.overlap, 0);
        let lch = req_for(MODE_LCH);
        assert_eq!(lch.overlap, 1);
        assert_eq!(lch.factor, 2.0);
        let segments = req_for(MODE_SEGMENTS);
        assert_eq!(segments.factor, 5.5);
        let px = 64u64 * 64;
        assert_eq!(segments.overhead, px / 4000 * 100);
        assert_eq!(segments.overlap, 0);
    }

    #[test]
    fn opposed_refuses_a_sub_frame_call() {
        let module = create();
        let image = raw_image();
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&Map::new(), &image, &mut state, PipeKind::Full)
            .expect("opposed commit");
        // Smaller than the frame refuses.
        let input = vec![0.5f32; 256];
        let mut output = vec![0.0f32; 256];
        let tile = Roi::new(0, 0, 16, 16, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 16, 16, 16, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 16, 16, 16, 1).expect("output plane");
        let mut run_state = PipeState::from_image(&image);
        assert!(matches!(
            module.process(&data, &input_plane, &mut output_plane, tile, tile, &mut run_state),
            Err(PipeError::RoiMismatch(_))
        ));
        // Full size but shifted off the origin refuses too (upstream's
        // output loop addresses the input absolutely).
        let input = vec![0.5f32; 64 * 64];
        let mut output = vec![0.0f32; 64 * 64];
        let shifted = Roi::new(4, 4, 64, 64, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 64, 64, 64, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 64, 64, 64, 1).expect("output plane");
        assert!(matches!(
            module.process(
                &data,
                &input_plane,
                &mut output_plane,
                shifted,
                shifted,
                &mut run_state
            ),
            Err(PipeError::RoiMismatch(_))
        ));
    }

    #[test]
    fn segments_refuses_a_sub_frame_call() {
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_SEGMENTS.into()));
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("segments commit");
        let input = vec![0.5f32; 256];
        let mut output = vec![0.0f32; 256];
        let tile = Roi::new(0, 0, 16, 16, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 16, 16, 16, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 16, 16, 16, 1).expect("output plane");
        let mut run_state = PipeState::from_image(&image);
        assert!(matches!(
            module.process(&data, &input_plane, &mut output_plane, tile, tile, &mut run_state),
            Err(PipeError::RoiMismatch(_))
        ));
        // Full frame at the origin but off scale 1 refuses too (upstream
        // pins `roi_in->scale = 1.0`, and the slot budget reads iscale).
        let input = vec![0.5f32; 64 * 64];
        let mut output = vec![0.0f32; 64 * 64];
        let scaled = Roi::new(0, 0, 64, 64, 0.5);
        let input_plane =
            Plane::from_slice_channels(&input, 64, 64, 64, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 64, 64, 64, 1).expect("output plane");
        assert!(matches!(
            module.process(
                &data,
                &input_plane,
                &mut output_plane,
                scaled,
                scaled,
                &mut run_state
            ),
            Err(PipeError::RoiMismatch(_))
        ));
    }

    #[test]
    fn thumbnail_matches_full_bitwise() {
        // The thumbnail fast path reads a GUI config with no counterpart in
        // this pipe, so every kind renders full quality (see opposed docs).
        let module = create();
        let image = raw_image();
        let run = |kind: PipeKind| {
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(MODE_OPPOSED.into()));
            let mut commit_state = PipeState::from_image(&image);
            let data = module
                .commit(&params, &image, &mut commit_state, kind)
                .expect("commit");
            let mut input = vec![0.5f32; 64 * 64];
            for row in 20..30 {
                for col in 20..30 {
                    input[row * 64 + col] = 5.0;
                }
            }
            let mut output = vec![0.0f32; 64 * 64];
            let roi = Roi::new(0, 0, 64, 64, 1.0);
            let input_plane =
                Plane::from_slice_channels(&input, 64, 64, 64, 1).expect("input plane");
            let mut output_plane =
                PlaneMut::from_slice_channels(&mut output, 64, 64, 64, 1).expect("output plane");
            let mut state = PipeState::from_image(&image);
            module
                .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
                .expect("process");
            output
        };
        assert_eq!(run(PipeKind::Thumbnail), run(PipeKind::Full));
    }

    #[test]
    fn descriptor_matches_upstream_metadata() {
        use lightamer_iop_traits::{ColorSpace as Cs, ModuleFlags};
        let module = create();
        let desc = module.desc();
        assert_eq!(desc.id, "highlights");
        assert_eq!(desc.group, Some(ModuleGroup::Base));
        let flags = desc.flags.expect("flags");
        assert!(flags.contains(ModuleFlags::TILING));
        assert!(flags.contains(ModuleFlags::BLEND));
        let spaces = desc.colorspaces.expect("colorspaces");
        assert_eq!((spaces.input, spaces.output), (Cs::Raw, Cs::Raw));
        let history = desc.history.expect("history");
        assert!(!history.multi_instance);
        let fields = desc.params.fields.expect("fields");
        assert_eq!(fields.len(), 10);
        assert_eq!(module.colorspaces(), (Cs::Raw, Cs::Raw));
    }
    #[test]
    fn laplacian_commits_on_bayer_and_refuses_on_xtrans() {
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_LAPLACIAN.into()));
        // Bayer commits, even on a D65-late published chain (this leg never
        // reads the wb pair, only the process-time maxima).
        let mut state = PipeState::from_image(&image);
        state.temperature.enabled = true;
        state.temperature.late_correction = true;
        let commit = resolve_commit(&params, &image, &mut state).expect("bayer commits");
        assert_eq!(commit.mode, MODE_LAPLACIAN);
        assert!(!commit.is_xtrans);
        // X-Trans refuses typed (upstream falls back to opposed off Bayer).
        let mut facts = raw_facts();
        facts.cfa = CfaPattern::XTrans([CfaColor::Green; 36]);
        let xtrans = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        let mut state = PipeState::from_image(&xtrans);
        let err = resolve_commit(&params, &xtrans, &mut state).expect_err("xtrans refuses");
        assert!(matches!(err, PipeError::Backend(_)), "xtrans: {err}");
    }

    #[test]
    fn laplacian_tiling_matches_upstream_wavelet_arm() {
        let module = create();
        let image = raw_image();
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let req_for = |scales: i64| {
            let mut params = Map::new();
            params.insert("mode".to_owned(), int_cell(MODE_LAPLACIAN.into()));
            params.insert("scales".to_owned(), int_cell(scales));
            let mut state = PipeState::from_image(&image);
            let data = module
                .commit(&params, &image, &mut state, PipeKind::Full)
                .expect("commit");
            module.tiling(&data, &roi, &roi)
        };
        // Diameter 0 collapses to one wavelet scale: overlap truncates to 0.
        let narrow = req_for(0);
        assert_eq!(narrow.factor, 2.0 + 2.0 * 4.0 + 6.0 * 4.0 / (4.0 * 4.0));
        assert_eq!(narrow.overlap, 0);
        assert_eq!((narrow.overhead, narrow.align), (0, 1));
        // Default diameter 6 reaches 4 scales: overlap 6.
        let default = req_for(6);
        assert_eq!(default.factor, 11.5);
        assert_eq!(default.overlap, 6);
        // Widest diameter 11 reaches 9 scales: overlap 192.
        assert_eq!(req_for(11).overlap, 192);
        // Largest temp buffer: one decompose row per thread over the height.
        let threads = rayon::current_num_threads() as f32;
        assert_eq!(default.maxbuf, 1.0 / 64.0 * threads * 4.0 / 4.0);
    }

    #[test]
    fn laplacian_refuses_sub_4px_tiles() {
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_LAPLACIAN.into()));
        let mut commit_state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let input = vec![0.5f32; 4];
        let mut output = vec![0.0f32; 4];
        let roi = Roi::new(0, 0, 2, 2, 1.0);
        let input_plane = Plane::from_slice_channels(&input, 2, 2, 2, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 2, 2, 2, 1).expect("output plane");
        let mut state = PipeState::from_image(&image);
        assert!(matches!(
            module.process(&data, &input_plane, &mut output_plane, roi, roi, &mut state),
            Err(PipeError::RoiMismatch(_))
        ));
    }

    #[test]
    fn laplacian_unclipped_tile_passes_through_and_keeps_maxima() {
        let module = create();
        let image = raw_image();
        let mut params = Map::new();
        params.insert("mode".to_owned(), int_cell(MODE_LAPLACIAN.into()));
        params.insert("iterations".to_owned(), int_cell(1));
        params.insert("scales".to_owned(), int_cell(0));
        let mut commit_state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let input = vec![0.5f32; 32 * 32];
        let mut output = vec![0.0f32; 32 * 32];
        let roi = Roi::new(0, 0, 32, 32, 1.0);
        let input_plane =
            Plane::from_slice_channels(&input, 32, 32, 32, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 32, 32, 32, 1).expect("output plane");
        let mut state = PipeState::from_image(&image);
        module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn defaults_enable_bayer_raw_with_empty_params() {
        let module = create();
        let defaults = module.image_defaults(&raw_image(), true, PipeKind::Full);
        assert!(defaults.enabled);
        assert!(defaults.params.is_empty());
    }

    #[test]
    fn defaults_stay_off_for_raster_and_monochrome() {
        let module = create();
        let raster = ImageInfo::new(64, 64, ColorSpace::Rgb);
        assert!(!module.image_defaults(&raster, true, PipeKind::Full).enabled);
        let mut facts = raw_facts();
        facts.monochrome = true;
        let mono = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        assert!(!module.image_defaults(&mono, true, PipeKind::Full).enabled);
    }

}
