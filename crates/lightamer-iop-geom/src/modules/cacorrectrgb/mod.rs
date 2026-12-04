// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/cacorrectrgb.c @ 0217b5f1d5
// (Copyright (C) 2021-2024 darktable developers).
// Modified for Lightamer: 2026-12-04 transcribed to Rust (params, commit,
// the CPU `process`, and `tiling_callback`; the OpenCL path, presets, and
// the GUI are not transcribed).
//! `cacorrectrgb`: RGB-domain chromatic aberration correction.
//!
//! Upstream anchors (`src/iop/cacorrectrgb.c` @ `0217b5f1d5`): the guide
//! and mode enums plus params `:133-154`, `flags()` `:185-188`,
//! `commit_params` `:202-205`, `normalize_manifolds` `:207-261`,
//! `get_manifolds` `:264-507`, `apply_correction` `:510-577`,
//! `reduce_artifacts` `:579-635`, `reduce_chromatic_aberrations`
//! `:637-670`, `process` `:672-694`, `tiling_callback` `:696-718`,
//! `reload_defaults` `:889-909`.
//!
//! Three structural notes for readers:
//!
//! * `piece->iscale` reads 1.0 (like `dither`): rawspeed decodes at full
//!   size, so the working buffer matches the raw frame and the zoom term
//!   is `scale = max(1 / rin.scale, 1)`.
//! * Edges below 3 refuse typed: `ds = trunc(w / downsize)` with
//!   `downsize <= 3` would downsample a 1-2px frame to a 0-wide plane,
//!   which is out of contract upstream (the blur init and the bilinear
//!   clamp both assume a non-empty plane).
//! * The three gaussian inits and seven blurs run on B7-1's
//!   [`GaussianBlur`](lightamer_raster::gaussian::GaussianBlur), and both
//!   resamples on
//!   [`interpolate_bilinear`](lightamer_raster::interpolation::interpolate_bilinear)
//!   (4 channels down, 6 channels up); nothing here reimplements either.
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
// Pixel math narrows to the f32 C fields and per-pixel loops index by the
// C subscripts, float equality tests are the upstream predicates, and the
// terse buffer names mirror the C locals; every site mirrors a C assignment.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, TilingReq,
};
use lightamer_raster::gaussian::{GaussianBlur, GaussianOrder};
use lightamer_raster::interpolation::interpolate_bilinear;
use serde_json::{Map, Value};

/// Smallest edge this module renders: the downsampled width truncates
/// `w / downsize` with `downsize <= 3`, so anything below 3 would reshape
/// to a 0-wide plane upstream.
const MIN_EDGE: i32 = 3;
/// Noise guard on the log channel differences
/// (`DT_CACORRECTRGB_MAX_EV_DIFF`, `:263`).
const MAX_EV_DIFF: f32 = 2.0;
/// EV floor below which the manifold weights relax toward 0.5 (`:538`).
const MANIFOLD_EV_FLOOR: f32 = 0.25;

/// Settings: guide channel, blur radius, correction strength, correction
/// mode, and the manifold-refinement switch (`cacorrectrgb.c:147-154`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "guide_channel",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "radius",
        ty: ParamType::Float,
    },
    ParamField {
        name: "strength",
        ty: ParamType::Float,
    },
    ParamField {
        name: "mode",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "refine_manifolds",
        ty: ParamType::Bool,
    },
];

/// Module descriptor: id + orders from the stub, everything else filled
/// from upstream (`default_group()` `:190-193` is `CORRECT | TECHNICAL`,
/// first tab wins; `flags()` `:185-188` is `INCLUDE_IN_STYLES |
/// SUPPORTS_BLENDING` — the styles bit has no counterpart in our flags
/// vocabulary, so only `BLEND` lands here — and never `TILING`; RGB on
/// both sides; several instances may sit on the stack at once, like
/// upstream, which sets no `ONE_INSTANCE`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "cacorrectrgb",
    display_key: None,
    group: Some(ModuleGroup::Correction),
    order: OrderKeys {
        raw: OrderKey {
            priority: 13.5,
            tie: 15,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 16,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::BLEND),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Rgb,
        input: ColorSpace::Rgb,
        output: ColorSpace::Rgb,
    }),
    panel: None,
    history: Some(HistoryKeys {
        aliases: &[],
        multi_instance: true,
        doc_level: false,
    }),
};

/// Builds the module behind a shared pointer (auto-discovery entry).
#[must_use]
pub fn create() -> SharedModule {
    Arc::new(CacorrectrgbModule)
}

/// The cacorrectrgb module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct CacorrectrgbModule;

/// Guide channel (`dt_iop_cacorrectrgb_guide_channel_t`, `:133-138`), in
/// upstream numeric order; names are upstream's `$DESCRIPTION`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum GuideChannel {
    /// `DT_CACORRECT_RGB_R` (0): red guides.
    R,
    /// `DT_CACORRECT_RGB_G` (1): green guides. Default.
    #[default]
    G,
    /// `DT_CACORRECT_RGB_B` (2): blue guides.
    B,
}

impl GuideChannel {
    /// Parses one `$DESCRIPTION` name; [`None`] for anything else.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "red" => Some(Self::R),
            "green" => Some(Self::G),
            "blue" => Some(Self::B),
            _ => None,
        }
    }

    /// Channel lane this guide reads and writes.
    fn lane(self) -> usize {
        match self {
            Self::R => 0,
            Self::G => 1,
            Self::B => 2,
        }
    }
}

/// Correction mode (`dt_iop_cacorrectrgb_mode_t`, `:140-145`), in upstream
/// numeric order; names are upstream's `$DESCRIPTION`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum CorrectionMode {
    /// `DT_CACORRECT_MODE_STANDARD` (0): full replacement. Default.
    #[default]
    Standard,
    /// `DT_CACORRECT_MODE_DARKEN` (1): only darken the guided channels.
    Darken,
    /// `DT_CACORRECT_MODE_BRIGHTEN` (2): only brighten them.
    Brighten,
}

impl CorrectionMode {
    /// Parses one `$DESCRIPTION` name; [`None`] for anything else.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "standard" => Some(Self::Standard),
            "darken only" => Some(Self::Darken),
            "brighten only" => Some(Self::Brighten),
            _ => None,
        }
    }
}

/// Sealed commit product: the five upstream settings plus the frame the
/// whole-frame gate promises. Fixed-size stack data; the [`CommitData`]
/// `Arc` is its only heap.
#[derive(Debug, Clone, Copy)]
struct CaRgbCommit {
    /// Guide channel lane (0/1/2).
    guide: GuideChannel,
    /// Blur radius, 1..=500.
    radius: f32,
    /// Correction strength, 0..=4.
    strength: f32,
    /// Correction mode.
    mode: CorrectionMode,
    /// Iterative manifold refinement for very large aberrations.
    refine_manifolds: bool,
    /// Decoded frame width/height (process renders exactly this).
    frame_width: i32,
    /// Decoded frame height.
    frame_height: i32,
}

/// Reads an optional tagged switch: strict shape when present, [`None`]
/// when the key is absent (the caller falls back to upstream's default).
fn get_opt_bool(params: &Map<String, Value>, name: &str) -> Result<Option<bool>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects bool, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("bool") {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects bool, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_bool) {
        Some(value) => Ok(Some(value)),
        None => Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects bool, found {cell}"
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
            "cacorrectrgb '{name}' expects enum, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("enum") {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects enum, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_str) {
        Some(value) => Ok(Some(value.to_owned())),
        None => Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects enum, found {cell}"
        ))),
    }
}

/// Reads an optional `{"type": "float", "value": <number>}` cell: strict
/// shape when present, [`None`] when absent.
fn get_opt_float(params: &Map<String, Value>, name: &str) -> Result<Option<f64>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects float, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("float") {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects float, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_f64) {
        Some(value) => Ok(Some(value)),
        None => Err(PipeError::InvalidParams(format!(
            "cacorrectrgb '{name}' expects float, found {cell}"
        ))),
    }
}

/// Resolves commit data: parses the five parameters against upstream's
/// ranges and defaults (`reload_defaults`, `:889-909`), then records the
/// frame. Upstream's `commit_params` (`:202-205`) is a memcpy; every pipe
/// kind commits identically (this module never reads `pipe->type`).
fn resolve_commit(
    params: &Map<String, Value>,
    image: &ImageInfo,
    _state: &mut PipeState,
    _kind: PipeKind,
) -> Result<CaRgbCommit, PipeError> {
    let guide = match get_opt_enum(params, "guide_channel")? {
        None => GuideChannel::default(),
        Some(name) => GuideChannel::from_name(&name).ok_or_else(|| {
            PipeError::InvalidParams(format!(
                "cacorrectrgb 'guide_channel' wants red/green/blue, found '{name}'"
            ))
        })?,
    };
    let radius = get_opt_float(params, "radius")?.unwrap_or(5.0);
    if !radius.is_finite() || !(1.0..=500.0).contains(&radius) {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb 'radius' wants 1..=500, found {radius}"
        )));
    }
    let strength = get_opt_float(params, "strength")?.unwrap_or(0.5);
    if !strength.is_finite() || !(0.0..=4.0).contains(&strength) {
        return Err(PipeError::InvalidParams(format!(
            "cacorrectrgb 'strength' wants 0..=4, found {strength}"
        )));
    }
    let mode = match get_opt_enum(params, "mode")? {
        None => CorrectionMode::default(),
        Some(name) => CorrectionMode::from_name(&name).ok_or_else(|| {
            PipeError::InvalidParams(format!(
                "cacorrectrgb 'mode' wants standard/darken only/brighten only, found '{name}'"
            ))
        })?,
    };
    let refine_manifolds = get_opt_bool(params, "refine_manifolds")?.unwrap_or(false);
    Ok(CaRgbCommit {
        guide,
        radius: radius as f32,
        strength: strength as f32,
        mode,
        refine_manifolds,
        frame_width: image.width as i32,
        frame_height: image.height as i32,
    })
}

/// Checked process geometry: whole-frame sizes plus plane strides.
struct ProcessDims {
    /// Frame rows.
    rows: usize,
    /// Frame width.
    width: usize,
    /// Input floats per row.
    src_stride: usize,
    /// Output floats per row.
    dst_stride: usize,
}

/// Checks the process call: 4-channel float planes (upstream's
/// `dt_iop_have_required_input_format(4, …)` gate), the whole frame at the
/// origin (this module sets no `ALLOW_TILING`, so per-tile math would
/// render seams), a finite positive roi scale (it feeds the zoom term),
/// and edges of at least 3 (the downsample truncates below that).
fn process_dims(
    commit: &CaRgbCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if rin.x != 0
        || rin.y != 0
        || rin.width != commit.frame_width
        || rin.height != commit.frame_height
    {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrectrgb needs the whole frame {}x{} at the origin, got ({},{}) {}x{}",
            commit.frame_width, commit.frame_height, rin.x, rin.y, rin.width, rin.height,
        )));
    }
    if !rin.scale.is_finite() || rin.scale <= 0.0 {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrectrgb needs a finite positive roi scale, got {}",
            rin.scale
        )));
    }
    if rin.width != rout.width || rin.height != rout.height {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrectrgb needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrectrgb needs equal origins, got ({},{}) in and ({},{}) out",
            rin.x, rin.y, rout.x, rout.y
        )));
    }
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "cacorrectrgb needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    if rin.width < MIN_EDGE || rin.height < MIN_EDGE {
        return Err(PipeError::RoiMismatch(format!(
            "cacorrectrgb needs edges of at least {MIN_EDGE} (the downsample truncates below that), got {}x{}",
            rin.width, rin.height
        )));
    }
    let rows = usize::try_from(rout.height.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrectrgb height {} overflows", rout.height)))?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("cacorrectrgb width {} overflows", rout.width)))?;
    let src_stride = input.stride();
    let dst_stride = output.stride();
    let fits = |stride: usize, len: usize| -> bool {
        width
            .checked_mul(4)
            .is_some_and(|row| stride >= row && rows.checked_mul(stride).is_some_and(|need| need <= len))
    };
    if !fits(src_stride, input.as_slice().len()) || !fits(dst_stride, output.as_mut_slice().len()) {
        return Err(PipeError::RoiMismatch(
            "cacorrectrgb tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims {
        rows,
        width,
        src_stride,
        dst_stride,
    })
}

impl IopModule for CacorrectrgbModule {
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

    fn tiling(&self, data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        // Upstream's `tiling_callback` (`:696-718`), unreachable in
        // practice: no `ALLOW_TILING` means the B7-1 pipeline gate never
        // consults it. `factor_cl` has no field here (host only).
        let Some(commit) = data.downcast_ref::<CaRgbCommit>() else {
            return TilingReq::default_for(rin, rout, self.flags());
        };
        let scale = (1.0 / rin.scale).max(1.0);
        let sigma = (commit.radius / scale).max(1.0);
        let downsize = 3.0f32.min(sigma);
        let ds = 1.0 / (downsize * downsize);
        TilingReq {
            factor: 2.0 + 1.5 + 2.0 + 6.0 * ds,
            maxbuf: 1.0,
            overhead: 0,
            overlap: 0,
            align: 1,
        }
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<CaRgbCommit>() else {
            return Err(PipeError::Backend(
                "cacorrectrgb opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(commit, input, output, rin, rout)?;
        let row_len = dims.width * 4;
        let need = dims.rows * row_len;
        // Tight views: whole-frame planes arrive tight, so both borrows
        // below usually cost nothing; strided callers pay one gather (in)
        // or one scatter (out), both exact copies.
        let tight_in: Vec<f32>;
        let in_slice: &[f32] = if dims.src_stride == row_len {
            &input.as_slice()[..need]
        } else {
            let src = input.as_slice();
            let mut gather = Vec::with_capacity(need);
            for r in 0..dims.rows {
                gather.extend_from_slice(&src[r * dims.src_stride..r * dims.src_stride + row_len]);
            }
            tight_in = gather;
            &tight_in
        };
        // `process` (`:672-694`): the zoom term, the two sigmas, and the
        // safety factor, in that order.
        let scale = (1.0 / rin.scale).max(1.0);
        let sigma = (commit.radius / scale).max(1.0);
        let sigma2 = (commit.radius * commit.radius / scale).max(1.0);
        let safety = 20f32.powf(1.0 - commit.strength);
        if dims.dst_stride == row_len {
            let out_slice = &mut output.as_mut_slice()[..need];
            reduce_chromatic_aberrations(
                in_slice,
                out_slice,
                dims.width,
                dims.rows,
                sigma,
                sigma2,
                commit.guide.lane(),
                commit.mode,
                commit.refine_manifolds,
                safety,
            )?;
        } else {
            let mut tight_out = alloc_vec(need)?;
            reduce_chromatic_aberrations(
                in_slice,
                &mut tight_out,
                dims.width,
                dims.rows,
                sigma,
                sigma2,
                commit.guide.lane(),
                commit.mode,
                commit.refine_manifolds,
                safety,
            )?;
            let dst = output.as_mut_slice();
            for r in 0..dims.rows {
                dst[r * dims.dst_stride..r * dims.dst_stride + row_len]
                    .copy_from_slice(&tight_out[r * row_len..(r + 1) * row_len]);
            }
        }
        // Upstream writes no `dsc` here; state passes through untouched.
        Ok(())
    }
}

/// Zeroed allocation with a typed out-of-memory error (upstream's gaussian
/// init failing skips the whole module with a log; skipping silently is
/// not an option here, so the run refuses instead — the B7-2 disposition).
fn alloc_vec(len: usize) -> Result<Vec<f32>, PipeError> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(len)
        .map_err(|_| PipeError::Backend("cacorrectrgb out of memory".to_owned()))?;
    buf.resize(len, 0.0);
    Ok(buf)
}

/// Downsample, manifolds, upscale, correction, artifact pass
/// (`reduce_chromatic_aberrations`, `:637-670`). Both planes are tight.
#[allow(clippy::too_many_arguments)]
// Eight scalars mirror the C signature; bundling them would hide drift.
fn reduce_chromatic_aberrations(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    sigma2: f32,
    guide: usize,
    mode: CorrectionMode,
    refine_manifolds: bool,
    safety: f32,
) -> Result<(), PipeError> {
    let downsize = 3.0f32.min(sigma);
    // C divides the `size_t` width by the float and truncates back.
    let ds_width = (width as f32 / downsize) as usize;
    let ds_height = (height as f32 / downsize) as usize;
    let ds_w = u32::try_from(ds_width)
        .map_err(|_| PipeError::Backend("cacorrectrgb downsampled width overflows".to_owned()))?;
    let ds_h = u32::try_from(ds_height)
        .map_err(|_| PipeError::Backend("cacorrectrgb downsampled height overflows".to_owned()))?;
    let width_u32 = u32::try_from(width)
        .map_err(|_| PipeError::Backend("cacorrectrgb width overflows".to_owned()))?;
    let height_u32 = u32::try_from(height)
        .map_err(|_| PipeError::Backend("cacorrectrgb height overflows".to_owned()))?;
    let mut ds_in = alloc_vec(ds_width * ds_height * 4)?;
    let mut ds_manifolds = alloc_vec(ds_width * ds_height * 6)?;
    interpolate_bilinear(input, width_u32, height_u32, &mut ds_in, ds_w, ds_h, 4)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb downsample: {err}")))?;
    get_manifolds(
        &ds_in,
        &mut ds_manifolds,
        ds_width,
        ds_height,
        ds_w,
        ds_h,
        sigma / downsize,
        sigma2 / downsize,
        guide,
        refine_manifolds,
    )?;
    // Upstream frees each stage buffer before allocating the next
    // (`:659/:664/:667`); the explicit drops below mirror that peak shape
    // (M3: bindings would otherwise survive to the function tail).
    drop(ds_in);
    let mut manifolds = alloc_vec(width * height * 6)?;
    interpolate_bilinear(
        &ds_manifolds,
        ds_w,
        ds_h,
        &mut manifolds,
        width_u32,
        height_u32,
        6,
    )
    .map_err(|err| PipeError::Backend(format!("cacorrectrgb upscale: {err}")))?;
    drop(ds_manifolds);
    apply_correction(input, &manifolds, output, guide, mode);
    drop(manifolds);
    reduce_artifacts(input, output, width, height, width_u32, height_u32, sigma, guide, safety)
}

/// Builds the higher/lower manifold pair (`get_manifolds`, `:264-507`).
/// `manifolds` is the packed 6-lane plane both halves share.
#[allow(clippy::too_many_arguments)]
// Nine scalars mirror the C signature; bundling them would hide drift.
fn get_manifolds(
    input: &[f32],
    manifolds: &mut [f32],
    width: usize,
    height: usize,
    width_u32: u32,
    height_u32: u32,
    sigma: f32,
    sigma2: f32,
    guide: usize,
    refine_manifolds: bool,
) -> Result<(), PipeError> {
    let plane = width * height * 4;
    let mut blurred_in = alloc_vec(plane)?;
    let mut manifold_higher = alloc_vec(plane)?;
    let mut manifold_lower = alloc_vec(plane)?;
    let mut blurred_higher = alloc_vec(plane)?;
    let mut blurred_lower = alloc_vec(plane)?;
    let max = [f32::MAX; 4];
    let min = [-f32::MAX, -f32::MAX, -f32::MAX, 0.0];
    // The first estimate takes the larger blur when it gets refined (`:278`).
    let blur_size = if refine_manifolds { sigma2 } else { sigma };
    let mut blur = GaussianBlur::new(width_u32, height_u32, 4, &max, &min, blur_size, GaussianOrder::Zero)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb manifold blur: {err}")))?;
    blur
        .blur_4c(input, &mut blurred_in)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb manifold blur: {err}")))?;
    build_manifolds(
        input,
        &blurred_in,
        &mut manifold_higher,
        &mut manifold_lower,
        guide,
    );
    blur
        .blur_4c(&manifold_higher, &mut blurred_higher)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb manifold blur: {err}")))?;
    blur
        .blur_4c(&manifold_lower, &mut blurred_lower)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb manifold blur: {err}")))?;
    // Upstream frees the first-generation gaussian before normalizing
    // (`:333-335`), so the refine generation never shares the peak.
    drop(blur);
    normalize_manifolds(&blurred_in, &mut blurred_lower, &mut blurred_higher, guide);
    if refine_manifolds {
        let mut refine =
            GaussianBlur::new(width_u32, height_u32, 4, &max, &min, sigma, GaussianOrder::Zero)
                .map_err(|err| PipeError::Backend(format!("cacorrectrgb refine blur: {err}")))?;
        refine
            .blur_4c(input, &mut blurred_in)
            .map_err(|err| PipeError::Backend(format!("cacorrectrgb refine blur: {err}")))?;
        refine_manifold_pass(
            input,
            &blurred_in,
            &blurred_higher,
            &blurred_lower,
            &mut manifold_higher,
            &mut manifold_lower,
            guide,
        );
        refine
            .blur_4c(&manifold_higher, &mut blurred_higher)
            .map_err(|err| PipeError::Backend(format!("cacorrectrgb refine blur: {err}")))?;
        refine
            .blur_4c(&manifold_lower, &mut blurred_lower)
            .map_err(|err| PipeError::Backend(format!("cacorrectrgb refine blur: {err}")))?;
        normalize_manifolds(&blurred_in, &mut blurred_lower, &mut blurred_higher, guide);
    }
    // Both halves share one 6-lane plane so the upscale interpolates once.
    blurred_higher
        .par_chunks(4)
        .zip(blurred_lower.par_chunks(4))
        .zip(manifolds.par_chunks_mut(6))
        .for_each(|((higher, lower), packed)| {
            packed[..3].copy_from_slice(&higher[..3]);
            packed[3..6].copy_from_slice(&lower[..3]);
        });
    Ok(())
}

/// Splits each pixel above/below the local guide average, accumulating the
/// log channel differences into the two manifolds (`:284-328`). Pixel rows
/// are disjoint, so the loop runs over `rayon`.
fn build_manifolds(
    input: &[f32],
    blurred_in: &[f32],
    manifold_higher: &mut [f32],
    manifold_lower: &mut [f32],
    guide: usize,
) {
    let c0 = (guide + 1) % 3;
    let c1 = (guide + 2) % 3;
    manifold_higher
        .par_chunks_mut(4)
        .zip(manifold_lower.par_chunks_mut(4))
        .zip(input.par_chunks(4))
        .zip(blurred_in.par_chunks(4))
        .for_each(|(((higher, lower), pixel), blurred)| {
            let pixelg = pixel[guide].max(1e-6);
            let avg = blurred[guide];
            let mut weighth = f32::from(pixelg >= avg);
            let mut weightl = f32::from(pixelg <= avg);
            let log0 = (pixel[c0].max(1e-6) / pixelg).log2();
            let log1 = (pixel[c1].max(1e-6) / pixelg).log2();
            let max_log = log0.abs().max(log1.abs());
            if max_log > MAX_EV_DIFF {
                let correction = MAX_EV_DIFF / max_log;
                weightl *= correction;
                weighth *= correction;
            }
            higher[c0] = log0 * weighth;
            higher[c1] = log1 * weighth;
            lower[c0] = log0 * weightl;
            lower[c1] = log1 * weightl;
            higher[guide] = pixelg * weighth;
            lower[guide] = pixelg * weightl;
            higher[3] = weighth;
            lower[3] = weightl;
        });
}

/// Normalizes the blurred manifolds back to ratios of the guide
/// (`normalize_manifolds`, `:207-261`), relaxing toward the local average
/// where the weights ran thin.
fn normalize_manifolds(
    blurred_in: &[f32],
    blurred_lower: &mut [f32],
    blurred_higher: &mut [f32],
    guide: usize,
) {
    let c0 = (guide + 1) % 3;
    let c1 = (guide + 2) % 3;
    blurred_higher
        .par_chunks_mut(4)
        .zip(blurred_lower.par_chunks_mut(4))
        .zip(blurred_in.par_chunks(4))
        .for_each(|((higher, lower), blurred)| {
            let weighth = higher[3].max(1e-2);
            let weightl = lower[3].max(1e-2);
            let highg = higher[guide] / weighth;
            let lowg = lower[guide] / weightl;
            higher[guide] = highg;
            lower[guide] = lowg;
            let high0 = higher[c0] / weighth;
            let low0 = lower[c0] / weightl;
            let high1 = higher[c1] / weighth;
            let low1 = lower[c1] / weightl;
            higher[c0] = high0.exp2() * highg;
            lower[c0] = low0.exp2() * lowg;
            higher[c1] = high1.exp2() * highg;
            lower[c1] = low1.exp2() * lowg;
            if weighth < 0.05 {
                let w = (weighth - 0.01) / (0.05 - 0.01);
                for c in 0..4 {
                    higher[c] = w * higher[c] + (1.0 - w) * blurred[c];
                }
            }
            if weightl < 0.05 {
                let w = (weightl - 0.01) / (0.05 - 0.01);
                for c in 0..4 {
                    lower[c] = w * lower[c] + (1.0 - w) * blurred[c];
                }
            }
        });
}

/// Re-weights the manifolds against the first estimate, discounting pixels
/// that look like aberrations themselves (`:340-477`).
#[allow(clippy::too_many_arguments)]
// Seven planes mirror the C loop's inputs; bundling them would hide drift.
fn refine_manifold_pass(
    input: &[f32],
    blurred_in: &[f32],
    blurred_higher: &[f32],
    blurred_lower: &[f32],
    manifold_higher: &mut [f32],
    manifold_lower: &mut [f32],
    guide: usize,
) {
    let c0 = (guide + 1) % 3;
    let c1 = (guide + 2) % 3;
    manifold_higher
        .par_chunks_mut(4)
        .zip(manifold_lower.par_chunks_mut(4))
        .zip(input.par_chunks(4))
        .zip(blurred_in.par_chunks(4))
        .zip(blurred_higher.par_chunks(4))
        .zip(blurred_lower.par_chunks(4))
        .for_each(|(((((higher, lower), pixel), blurred), high), low)| {
            let pixelg = pixel[guide].max(1e-6).log2();
            let highg = high[guide].max(1e-6).log2();
            let lowg = low[guide].max(1e-6).log2();
            let avgg = blurred[guide].max(1e-6).log2();
            let mut w = 1.0;
            for c in [c0, c1] {
                let value = pixel[c].max(1e-6).log2();
                let highc = high[c].max(1e-6).log2();
                let lowc = low[c].max(1e-6).log2();
                let dist_ll = (pixelg - lowg - value + lowc).abs();
                let dist_hh = (pixelg - highg - value + highc).abs();
                let dist_lh = ((pixelg - value) - (highg - lowc)).abs();
                let dist_hl = ((pixelg - value) - (lowg - highc)).abs();
                let (dist_good, dist_bad) = if (pixelg - lowg).abs() < (pixelg - highg).abs() {
                    (dist_ll, dist_hl)
                } else {
                    (dist_hh, dist_lh)
                };
                w *= 1.0 * (0.2 + 1.0 / dist_good.max(0.1)) / (0.2 + 1.0 / dist_bad.max(0.1));
            }
            let log0 = pixel[c0].max(1e-6).log2() - pixelg;
            let log1 = pixel[c1].max(1e-6).log2() - pixelg;
            let max_log = log0.abs().max(log1.abs());
            if max_log > MAX_EV_DIFF {
                w *= MAX_EV_DIFF / max_log;
            }
            // The first iteration's losing half still holds stale values,
            // so the winning half's write zeroes the other (`:451-453`).
            if pixelg > avgg {
                higher[c0] = log0 * w;
                higher[c1] = log1 * w;
                higher[guide] = pixel[guide].max(0.0) * w;
                higher[3] = w;
                lower.fill(0.0);
            } else {
                lower[c0] = log0 * w;
                lower[c1] = log1 * w;
                lower[guide] = pixel[guide].max(0.0) * w;
                lower[3] = w;
                higher.fill(0.0);
            }
        });
}

/// Rebuilds the guided channels as a weighted geometric mean of the two
/// manifold ratios (`apply_correction`, `:510-577`). `manifolds` is the
/// packed 6-lane plane; `sigma` is unused upstream and takes no slot here.
fn apply_correction(
    input: &[f32],
    manifolds: &[f32],
    output: &mut [f32],
    guide: usize,
    mode: CorrectionMode,
) {
    let c0 = (guide + 1) % 3;
    let c1 = (guide + 2) % 3;
    output
        .par_chunks_mut(4)
        .zip(input.par_chunks(4))
        .zip(manifolds.par_chunks(6))
        .for_each(|((out, pixel), packed)| {
            let high_guide = packed[guide].max(1e-6);
            let low_guide = packed[3 + guide].max(1e-6);
            let log_high = high_guide.log2();
            let log_low = low_guide.log2();
            let dist = log_high - log_low;
            let pixelg = pixel[guide].max(0.0);
            let log_pixg = pixelg.max(low_guide).min(high_guide).log2();
            let mut weight_low = (log_high - log_pixg).abs() / dist.max(1e-6);
            if dist < MANIFOLD_EV_FLOOR {
                let weight = dist / MANIFOLD_EV_FLOOR;
                weight_low = weight_low * weight + 0.5 * (1.0 - weight);
            }
            let weight_high = (1.0 - weight_low).max(0.0);
            for c in [c0, c1] {
                let pixelc = pixel[c].max(0.0);
                let ratio_high = packed[c] / high_guide;
                let ratio_low = packed[3 + c] / low_guide;
                let ratio = ratio_low.powf(weight_low) * ratio_high.powf(weight_high);
                let corrected = pixelg * ratio;
                out[c] = match mode {
                    CorrectionMode::Standard => corrected,
                    CorrectionMode::Darken => corrected.min(pixelc),
                    CorrectionMode::Brighten => corrected.max(pixelc),
                };
            }
            out[guide] = pixelg;
            out[3] = pixel[3];
        });
}

/// Pulls the output back toward the input where their local averages
/// disagree (`reduce_artifacts`, `:579-635`). `output` arrives holding the
/// corrected image and leaves holding the blend.
#[allow(clippy::too_many_arguments)]
// Eight scalars mirror the C signature; bundling them would hide drift.
fn reduce_artifacts(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    width_u32: u32,
    height_u32: u32,
    sigma: f32,
    guide: usize,
    safety: f32,
) -> Result<(), PipeError> {
    let c0 = (guide + 1) % 3;
    let c1 = (guide + 2) % 3;
    // Both guided channels of both images share one 4-lane blur (`:586-598`).
    let mut packed_in = alloc_vec(width * height * 4)?;
    packed_in
        .par_chunks_mut(4)
        .zip(input.par_chunks(4))
        .zip(output.par_chunks(4))
        .for_each(|((packed, pixel), corrected)| {
            packed[0] = pixel[c0];
            packed[1] = corrected[c0];
            packed[2] = pixel[c1];
            packed[3] = corrected[c1];
        });
    let mut blurred = alloc_vec(width * height * 4)?;
    let max = [f32::MAX; 4];
    let min = [0.0; 4];
    let mut blur = GaussianBlur::new(width_u32, height_u32, 4, &max, &min, sigma, GaussianOrder::Zero)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb artifact blur: {err}")))?;
    blur
        .blur_4c(&packed_in, &mut blurred)
        .map_err(|err| PipeError::Backend(format!("cacorrectrgb artifact blur: {err}")))?;
    output
        .par_chunks_mut(4)
        .zip(input.par_chunks(4))
        .zip(blurred.par_chunks(4))
        .for_each(|((out, pixel), avg)| {
            let mut w = 1.0;
            for kc in 0..2 {
                let avg_in = avg[kc * 2].max(1e-6).log2();
                let avg_out = avg[kc * 2 + 1].max(1e-6).log2();
                w *= (-(avg_out - avg_in).abs().max(0.01) * safety).exp();
            }
            for c in [c0, c1] {
                out[c] = (1.0 - w).max(0.0) * pixel[c].max(0.0) + w * out[c].max(0.0);
            }
        });
    Ok(())
}
