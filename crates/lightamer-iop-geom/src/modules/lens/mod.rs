// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/lens.cc @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-04 transcribed to Rust (the Lensfun
// correction path, manual vignette preprocessing, dispatch, and the
// roi/tiling pair; the embedded-metadata path, OpenCL, legacy params, and
// the GUI are not transcribed).
//! `lens`: lensfun geometric/TCA/vignetting correction + manual vignette.
//!
//! Upstream anchors (`src/iop/lens.cc` @ `0217b5f1d5`): params `:54-96`,
//! `flags()`/`operation_tags()` `:311-320`, `_get_modifier` `:1012-1057`,
//! `_get_autoscale_lf` `:1059-1102`, the grid family `:1104-1392`,
//! `_process_lf` `:1394-1643`, `_tiling_callback_lf` `:1833-1846`,
//! `_modify_roi_in_lf` `:2012-2118`, `_commit_params_lf` `:2120-2237`,
//! the vignette spline + preprocess `:2240-2305`, `_commit_params_vig`
//! `:2930-2943`, `_tiling_callback_vg` `:2958-2969`, `_modify_roi_in_vg`
//! `:3345-3352`, `process` `:3355-3401`, dispatch `:3504-3598`,
//! `_get_method` + `commit_params` `:3602-3670`, `init/cleanup_pipe`
//! `:3672-3694`, `_lens_sanitize` `:3782-3811`, `reload_defaults`
//! `:3813-3931`.
//!
//! Layout: `params` (reading, sanitizing, defaults), `grid` (sampling
//! grids), `vignette` (manual spline), `db` (handle resolution); this
//! file holds the descriptor, the commit product, and the trait impl.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::needless_range_loop,
    clippy::doc_markdown
)]
// Every site mirrors a C assignment: dims and codes narrow to the f32/i32 C
// fields (full-frame extents stay far below 2^31, so the casts are exact),
// per-pixel loops index by the C subscripts, float equality tests are the
// upstream predicates, and the terse buffer names mirror the C locals.

mod db;
mod grid;
mod params;
mod vignette;

use std::ffi::c_int;
use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, RenderNotice, Roi, RoiCtx, SharedModule,
    TilingReq,
};
use lightamer_lensfun::ffi::{
    LF_MODIFY_ALL, LF_MODIFY_DISTORTION, LF_MODIFY_GEOMETRY, LF_MODIFY_SCALE, LF_MODIFY_TCA,
};
use lightamer_lensfun::{Geometry, LensfunDb, Modifier, OwnedLens, PixelFormat};
use lightamer_raster::interpolation::{InterpolatorKind, compute_sample};
use serde_json::{Map, Value};

use params::{METHOD_LENSFUN, MODIFY_TCA, RawParams, mods_for_flags, normalize_method};

/// Warp resampling filter: bicubic, like upstream's `USERPREF_WARP` fallback
/// (this pipeline has no user preference to read; the oracle pins the same
/// filter through its empty-preference fallback).
pub const WARP_INTERP: InterpolatorKind = InterpolatorKind::Bicubic;

/// Settings: the 25 parameter cells (`lens.cc:54-96`, upstream field names).
/// Codes travel as ints, names as text, the two switches as bools.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "method",
        ty: ParamType::Int,
    },
    ParamField {
        name: "modify_flags",
        ty: ParamType::Int,
    },
    ParamField {
        name: "inverse",
        ty: ParamType::Int,
    },
    ParamField {
        name: "scale",
        ty: ParamType::Float,
    },
    ParamField {
        name: "crop",
        ty: ParamType::Float,
    },
    ParamField {
        name: "focal",
        ty: ParamType::Float,
    },
    ParamField {
        name: "aperture",
        ty: ParamType::Float,
    },
    ParamField {
        name: "distance",
        ty: ParamType::Float,
    },
    ParamField {
        name: "target_geom",
        ty: ParamType::Int,
    },
    ParamField {
        name: "camera",
        ty: ParamType::Text,
    },
    ParamField {
        name: "lens",
        ty: ParamType::Text,
    },
    ParamField {
        name: "tca_override",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "tca_r",
        ty: ParamType::Float,
    },
    ParamField {
        name: "tca_b",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cor_dist_ft",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cor_vig_ft",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cor_ca_r_ft",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cor_ca_b_ft",
        ty: ParamType::Float,
    },
    ParamField {
        name: "scale_md_v1",
        ty: ParamType::Float,
    },
    ParamField {
        name: "md_version",
        ty: ParamType::Int,
    },
    ParamField {
        name: "scale_md",
        ty: ParamType::Float,
    },
    ParamField {
        name: "has_been_set",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "v_strength",
        ty: ParamType::Float,
    },
    ParamField {
        name: "v_radius",
        ty: ParamType::Float,
    },
    ParamField {
        name: "v_steepness",
        ty: ParamType::Float,
    },
];

/// Module descriptor: correction group, upstream orders, RGB on both sides,
/// multi-instance (no `ONE_INSTANCE` upstream).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "lens",
    display_key: None,
    group: Some(ModuleGroup::Correction),
    order: OrderKeys {
        raw: OrderKey {
            priority: 13.0,
            tie: 14,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 15,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(
        ModuleFlags::TILING
            .union(ModuleFlags::TILING_FULL_ROI)
            .union(ModuleFlags::DISTORT),
    ),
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

/// Builds the module behind a shared pointer (auto-discovery entry): the
/// database resolves from the process default.
#[must_use]
pub fn create() -> SharedModule {
    Arc::new(LensModule {
        source: db::DbSource::Default,
    })
}

/// Why a commit bypasses correction (identity + notice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BypassReason {
    /// No correction database (absent variable or empty directory).
    NoDatabase,
    /// The camera or lens name matched nothing.
    NoMatch,
}

/// Sealed commit product (`dt_iop_lens_data_t` on the transcribed legs):
/// the resolved scalars, the owned lens copy (absent on bypass), the full
/// frame the `orig_*` math scales from, and the modifier/autoscale probes.
/// Public so the oracle gates can read the probes back through a downcast.
#[expect(clippy::struct_excessive_bools)]
// Five named commit flags mirror five upstream `gboolean`/predicate reads.
pub struct LensCommit {
    /// Committed method (normalized: explicit embedded reads as Lensfun).
    pub method: i32,
    /// Committed selector (TCA stripped on monochrome).
    pub modify_flags: i32,
    /// Owned lens copy ([`None`] on bypass). Private: the `Sync` contract
    /// forbids post-publication `&mut` re-borrows, and a public field
    /// would admit them through `Arc::get_mut` + `downcast_mut`.
    owned: Option<OwnedLens>,
    /// Correct/distort mode (nonzero distorts).
    pub inverse: i32,
    /// Extra scale factor.
    pub scale: f32,
    /// Crop factor (database value, or 0.0 on a camera miss).
    pub crop: f32,
    /// Focal length in mm.
    pub focal: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focus distance in meters.
    pub distance: f32,
    /// Target geometry code (raw).
    pub target_geom: i32,
    /// Target geometry (mapped).
    pub target: Geometry,
    /// Whether non-finite coordinates zero the pixel.
    pub do_nan_checks: bool,
    /// Whether the manual TCA override is armed.
    pub tca_override: bool,
    /// Monochrome capture (baked: `process` takes no image).
    pub monochrome: bool,
    /// Manual vignette strength.
    pub v_strength: f32,
    /// Manual vignette radius.
    pub v_radius: f32,
    /// Manual vignette steepness.
    pub v_steepness: f32,
    /// Full-frame width/height (the `orig_*` base): the decoded size, sealed
    /// at commit. Upstream reads `piece->buf_in` instead (`lens.cc:2023-2024`
    /// etc.); B9-1 keeps the sealed size because this module orders 13.0,
    /// ahead of flip 16.0 / crop 24.5, so no geometry module can change the
    /// frame before it (revisit with the pre-crop gap, B).
    pub full_w: u32,
    /// Full-frame height.
    pub full_h: u32,
    /// lensfun legs actually armed (`LF_MODIFY_*` bits).
    pub mods_done: i32,
    /// Autoscale for the match (-1.0 without a camera hit).
    pub autoscale: f32,
    /// Whether a camera entry matched.
    pub cam_found: bool,
    /// Whether a lens entry matched (never on the vignette leg).
    pub lens_found: bool,
    /// Bypass cause ([`None`] renders corrections).
    pub bypass: Option<BypassReason>,
}

/// The lens module: a database source; everything else flows through commit
/// data, like upstream's per-piece data.
#[derive(Debug)]
pub struct LensModule {
    /// Where commits resolve the database from.
    source: db::DbSource,
}

impl LensModule {
    /// Builds the module with an explicit database handle (tests inject the
    /// nail directory this way; the product uses [`create`]).
    #[must_use]
    pub fn with_db(db: Arc<LensfunDb>) -> SharedModule {
        Arc::new(Self {
            source: db::DbSource::Injected(db),
        })
    }
}

/// Instantiates the modifier over the owned copy and arms `mods_todo`
/// (`_get_modifier` on the 0.3.4 arm): [`None`] when the modifier cannot be
/// built (dims past `c_int`, out of memory); the armed flags ride [`Some`]
/// (0 when nothing arms, like upstream's `Initialize` return). Callers map
/// [`None`] to their leg: the commit probes read 0 (best-effort),
/// `process` refuses typed.
#[allow(clippy::too_many_arguments)] // Eleven narrow scalars, like `_get_modifier`.
fn arm_modifier(
    owned: &OwnedLens,
    crop: f32,
    w: u32,
    h: u32,
    focal: f32,
    aperture: f32,
    distance: f32,
    scale: f32,
    target: Geometry,
    mods_todo: c_int,
    reverse: bool,
) -> Option<(Modifier<'_>, i32)> {
    let mut modifier = Modifier::new_for_owned(owned, crop, w, h).ok()?;
    let armed = modifier
        .initialize_for_owned(
            owned,
            PixelFormat::F32,
            focal,
            aperture,
            distance,
            scale,
            target,
            mods_todo,
            reverse,
        )
        .unwrap_or(0);
    Some((modifier, armed))
}

/// Effective commit inputs: the instance params, or the per-image defaults
/// on the unset leg (method preserved from the instance, like upstream's
/// `p = default_params` + `p->method` write-back).
struct Effective {
    /// Normalized method.
    method: i32,
    /// Stored selector (pre-strip).
    modify_flags: i32,
    /// Correct/distort mode.
    inverse: i32,
    /// Extra scale factor.
    scale: f32,
    /// Params/defaults crop (feeds the autoscale dummy only; the committed
    /// crop resolves from the camera re-query, like upstream).
    crop_param: f32,
    /// Focal length in mm.
    focal: f32,
    /// Aperture f-number.
    aperture: f32,
    /// Focus distance in meters.
    distance: f32,
    /// Target geometry code (raw).
    target_geom: i32,
    /// Camera/lens names (truncated).
    camera: String,
    /// Lens name (truncated).
    lens: String,
    /// Manual TCA override switch + factors.
    tca_override: bool,
    /// Manual TCA red factor.
    tca_r: f32,
    /// Manual TCA blue factor.
    tca_b: f32,
    /// Manual vignette triple.
    v_strength: f32,
    /// Manual vignette radius.
    v_radius: f32,
    /// Manual vignette steepness.
    v_steepness: f32,
}

/// Merges instance params with per-image defaults on the unset leg.
fn effective_for(raw: &RawParams, image: &ImageInfo, db: Option<&LensfunDb>) -> Effective {
    if raw.has_been_set {
        Effective {
            method: normalize_method(raw.method),
            modify_flags: raw.modify_flags,
            inverse: raw.inverse,
            scale: raw.scale,
            crop_param: raw.crop,
            focal: raw.focal,
            aperture: raw.aperture,
            distance: raw.distance,
            target_geom: raw.target_geom,
            camera: raw.camera.clone(),
            lens: raw.lens.clone(),
            tca_override: raw.tca_override,
            tca_r: raw.tca_r,
            tca_b: raw.tca_b,
            v_strength: raw.v_strength,
            v_radius: raw.v_radius,
            v_steepness: raw.v_steepness,
        }
    } else {
        // The rest is calloc-zero, like an untouched `default_params`.
        let d = params::resolve_defaults(image, db);
        Effective {
            method: normalize_method(raw.method),
            modify_flags: d.modify_flags,
            inverse: 0,
            scale: d.scale,
            crop_param: d.crop,
            focal: d.focal,
            aperture: d.aperture,
            distance: d.distance,
            target_geom: d.target_geom,
            camera: d.camera,
            lens: d.lens,
            tca_override: false,
            tca_r: 0.0,
            tca_b: 0.0,
            v_strength: 0.0,
            v_radius: 0.0,
            v_steepness: 0.0,
        }
    }
}

/// The Lensfun leg's resolution: the owned copy, the committed crop, the
/// probes, and the bypass cause.
struct LfResolved {
    /// Owned lens copy ([`None`] on bypass).
    owned: Option<OwnedLens>,
    /// Matched lens projection (`Unknown` without a hit; feeds `do_nan`).
    lens_type: Geometry,
    /// Committed crop (camera value, or 0.0 on a camera miss).
    crop: f32,
    /// Armed legs probe (0 on bypass).
    mods_done: i32,
    /// Autoscale probe (-1.0 without a camera hit).
    autoscale: f32,
    /// Camera/lens hits.
    cam_found: bool,
    /// Lens hit.
    lens_found: bool,
    /// Bypass cause.
    bypass: Option<BypassReason>,
}

/// `_commit_params_lf`: guarded camera/lens lookups, the owned copy, the
/// TCA override install, and the modifier/autoscale probes.
#[allow(clippy::too_many_arguments)] // Eight commit scalars; one leg, one function.
fn commit_lf(
    db: Option<&LensfunDb>,
    eff: &Effective,
    modify_flags: i32,
    target: Geometry,
    full_w: u32,
    full_h: u32,
) -> Result<LfResolved, PipeError> {
    let none = |bypass| LfResolved {
        owned: None,
        lens_type: Geometry::Unknown,
        crop: 0.0,
        mods_done: 0,
        autoscale: -1.0,
        cam_found: false,
        lens_found: false,
        bypass: Some(bypass),
    };
    let Some(db) = db else {
        return Ok(none(BypassReason::NoDatabase));
    };
    // The two guarded lookups are independent, like upstream's twin `if`s:
    // a missed camera still lets the lens leg run unscoped (`None`).
    let cams = if eff.camera.is_empty() {
        Vec::new()
    } else {
        db.find_cameras_ext(None, Some(&eff.camera), 0).unwrap_or_default()
    };
    let cam0 = cams.first();
    let mut crop = 0.0f32;
    let mut cam_found = false;
    if let Some(cam) = cam0 {
        cam_found = true;
        crop = cam.crop_factor();
    }
    let mut owned = None;
    let mut lens_found = false;
    let mut lens_type = Geometry::Unknown;
    let mut autoscale = -1.0f32;
    if let Some(cam) = cam0 {
        // The autoscale probe runs over the borrowed entry: the manual
        // override must not leak in (upstream queries `lenslist[0]`).
        autoscale = params::autoscale_for(
            db,
            cam,
            &eff.lens,
            eff.crop_param,
            eff.focal,
            eff.aperture,
            eff.distance,
            // The dummy carries the effective flags: stripped on the
            // unset leg (via `resolve_defaults`), raw on the set leg —
            // like upstream's `p->modify_flags` in both callers.
            eff.modify_flags,
            eff.inverse,
            eff.target_geom,
            full_w,
            full_h,
        );
    }
    if !eff.lens.is_empty() {
        let lenses = db
            .find_lenses_ext(cam0, None, Some(&eff.lens), 0)
            .unwrap_or_default();
        if let Some(lens0) = lenses.first() {
            lens_type = lens0.lens_type();
            let mut copy = OwnedLens::copy_of(lens0).map_err(|err| {
                PipeError::Backend(format!("lens copy failed: {err}"))
            })?;
            if eff.tca_override {
                copy.clear_tca();
                copy.add_linear_tca(0.0, eff.tca_r, eff.tca_b);
            }
            // The Maker arm of the probe guard: copies preserve it, and a
            // Maker-less hit counts as a miss (upstream checks both).
            if copy.has_maker() {
                lens_found = true;
                owned = Some(copy);
            }
        }
    }
    let bypass = if owned.is_none() {
        Some(BypassReason::NoMatch)
    } else {
        None
    };
    // The modifier probe (mask ALL over the stripped flags: stripping TCA
    // at commit makes ALL coincide with the process-time mask).
    let mods_done = match owned.as_ref() {
        Some(lens) if crop > 0.0 => arm_modifier(
            lens,
            crop,
            full_w,
            full_h,
            eff.focal,
            eff.aperture,
            eff.distance,
            eff.scale,
            target,
            mods_for_flags(modify_flags),
            eff.inverse != 0,
        )
        .map_or(0, |(_, armed)| armed),
        _ => 0,
    };
    Ok(LfResolved {
        owned,
        lens_type,
        crop,
        mods_done,
        autoscale,
        cam_found,
        lens_found,
        bypass,
    })
}

/// Downcasts commit data, refusing foreign products typed.
fn commit_of(data: &CommitData) -> Result<&LensCommit, PipeError> {
    data.downcast_ref::<LensCommit>()
        .ok_or_else(|| PipeError::Backend("lens opened a foreign commit".to_owned()))
}

/// `dt_iop_image_copy_by_size`: copies `w * h * ch` floats from the input
/// start. Buffers short for that refuse typed (upstream reads out of
/// bounds there; the engine sizes them to fit).
fn copy_by_size(src: &[f32], out: &mut [f32], w: i32, h: i32) -> Result<(), PipeError> {
    let need = w as usize * h as usize * 4;
    if src.len() < need || out.len() < need {
        return Err(PipeError::RoiMismatch(format!(
            "lens bypass needs {need} floats, holds {}/{}",
            src.len(),
            out.len()
        )));
    }
    out[..need].copy_from_slice(&src[..need]);
    Ok(())
}

/// `dt_iop_copy_image_roi` (`imagebuf.c:188-241`): the fast path copies the
/// whole buffer when the extents match; the offset path shifts rows when
/// the output sits inside the input; otherwise each location copies or
/// zero-fills.
fn copy_roi(src: &[f32], out: &mut [f32], rin: &Roi, rout: &Roi) -> Result<(), PipeError> {
    let in_need = rin.width as usize * rin.height as usize * 4;
    let out_need = rout.width as usize * rout.height as usize * 4;
    if src.len() < in_need || out.len() < out_need {
        return Err(PipeError::RoiMismatch(format!(
            "lens roi copy needs {in_need}/{out_need} floats, holds {}/{}",
            src.len(),
            out.len()
        )));
    }
    if rin.width == rout.width && rin.height == rout.height {
        out[..out_need].copy_from_slice(&src[..out_need]);
        return Ok(());
    }
    let dy = rout.y - rin.y;
    let dx = rout.x - rin.x;
    if dx >= 0
        && dy >= 0
        && rin.width - dx >= rout.width
        && rin.height - dy >= rout.height
    {
        let row_floats = rout.width as usize * 4;
        for row in 0..rout.height as usize {
            let o = row * row_floats;
            let i = ((row as i32 + dy) as usize * rin.width as usize + dx as usize) * 4;
            out[o..o + row_floats].copy_from_slice(&src[i..i + row_floats]);
        }
        return Ok(());
    }
    for row in 0..rout.height {
        for col in 0..rout.width {
            let irow = row + dy;
            let icol = col + dx;
            let ox = (row as usize * rout.width as usize + col as usize) * 4;
            let avail =
                irow >= 0 && irow < rin.height && icol >= 0 && icol < rin.width;
            for c in 0..4 {
                out[ox + c] = if avail {
                    let ix = (irow as usize * rin.width as usize + icol as usize) * 4;
                    src[ix + c]
                } else {
                    0.0
                };
            }
        }
    }
    Ok(())
}

/// Samples one output row through the coordinate grid: each RGB lane at its
/// own TCA-shifted position, alpha forced to zero (upstream leaves the
/// alpha lane unwritten and the oracle zero-initializes it).
#[allow(clippy::too_many_arguments)] // One row call; the C loop reads the same state.
fn resample_row(
    commit: &LensCommit,
    coords: &grid::Grid,
    modifier: &Modifier<'_>,
    tmp: &[f32],
    iw: i32,
    ih: i32,
    rin: &Roi,
    y: i32,
    ow: i32,
    orow: &mut [f32],
) -> Result<(), PipeError> {
    let map = |err| PipeError::Backend(format!("lens resample failed: {err}"));
    let mut scratch = grid::AlignedF32::new(ow as usize * 6);
    let positions = scratch.as_mut_slice();
    grid::row(coords, modifier, y, ow, positions)?;
    for (x, px) in orow.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let base = x * 6;
        for c in 0..3 {
            let gx = positions[base + c * 2];
            let gy = positions[base + c * 2 + 1];
            if commit.do_nan_checks && (!gx.is_finite() || !gy.is_finite()) {
                px[c] = 0.0;
                continue;
            }
            // `fmaxf(fminf(g - origin, extent - 1), 0)`: `f32::{min, max}`
            // are `fminf`/`fmaxf` (NaN-tolerant both sides).
            let pi0 = (gx - rin.x as f32).min(iw as f32 - 1.0).max(0.0);
            let pi1 = (gy - rin.y as f32).min(ih as f32 - 1.0).max(0.0);
            px[c] = compute_sample(WARP_INTERP, tmp, iw as u32, ih as u32, c as u32, pi0, pi1)
                .map_err(map)?;
        }
        px[3] = 0.0;
    }
    Ok(())
}

/// Multiplies one row by the vignetting grid (`out[c] *= vig[c]`, RGB).
fn multiply_vig_row(
    vig: &grid::Grid,
    modifier: &Modifier<'_>,
    y: i32,
    w: i32,
    row: &mut [f32],
) -> Result<(), PipeError> {
    let mut scratch = grid::AlignedF32::new(w as usize * 4);
    let factors = scratch.as_mut_slice();
    grid::row(vig, modifier, y, w, factors)?;
    for (px, f) in row.as_chunks_mut::<4>().0.iter_mut().zip(factors.as_chunks::<4>().0) {
        px[0] *= f[0];
        px[1] *= f[1];
        px[2] *= f[2];
    }
    Ok(())
}

/// `_process_lf`: bypass, modifier arming, grid build, and the two
/// directional arms. `src`/`out` are tight `rin`/`rout` RGBA buffers.
fn process_lf(
    commit: &LensCommit,
    src: &[f32],
    out: &mut [f32],
    rin: &Roi,
    rout: &Roi,
) -> Result<(), PipeError> {
    let Some(owned) = commit.owned.as_ref() else {
        return copy_by_size(src, out, rout.width, rout.height);
    };
    if commit.crop <= 0.0 {
        return copy_by_size(src, out, rout.width, rout.height);
    }
    let orig_w = rin.scale * commit.full_w as f32;
    let orig_h = rin.scale * commit.full_h as f32;
    let used_mask = if commit.monochrome {
        LF_MODIFY_ALL & !LF_MODIFY_TCA
    } else {
        LF_MODIFY_ALL
    };
    let reverse = commit.inverse != 0;
    let Some((modifier, armed)) = arm_modifier(
        owned,
        commit.crop,
        orig_w as u32,
        orig_h as u32,
        commit.focal,
        commit.aperture,
        commit.distance,
        commit.scale,
        commit.target,
        mods_for_flags(commit.modify_flags) & used_mask,
        reverse,
    ) else {
        return Err(PipeError::Backend("lens modifier failed to build".to_owned()));
    };
    let grids = grid::build_grids(&modifier, armed, rin, rout, reverse)?;
    let (iw, ih) = (rin.width, rin.height);
    let (ow, oh) = (rout.width, rout.height);
    // Upstream tests the reverse direction first; the arms read in C order.
    if reverse {
        if let Some(coords) = grids.coords.as_ref() {
            out.par_chunks_mut(ow as usize * 4)
                .enumerate()
                .try_for_each(|(y, orow)| {
                    resample_row(
                        commit, coords, &modifier, src, iw, ih, rin, y as i32, ow, orow,
                    )
                })?;
        } else {
            copy_by_size(src, out, ow, oh)?;
        }
        if let Some(vig) = grids.vig.as_ref() {
            out.par_chunks_mut(ow as usize * 4)
                .enumerate()
                .try_for_each(|(y, orow)| multiply_vig_row(vig, &modifier, y as i32, ow, orow))?;
        }
    } else {
        let mut tmp = src.to_vec();
        if let Some(vig) = grids.vig.as_ref() {
            tmp.par_chunks_mut(iw as usize * 4)
                .enumerate()
                .try_for_each(|(y, trow)| multiply_vig_row(vig, &modifier, y as i32, iw, trow))?;
        }
        if let Some(coords) = grids.coords.as_ref() {
            out.par_chunks_mut(ow as usize * 4)
                .enumerate()
                .try_for_each(|(y, orow)| {
                    resample_row(
                        commit, coords, &modifier, &tmp, iw, ih, rin, y as i32, ow, orow,
                    )
                })?;
        } else if iw == ow && ih == oh {
            copy_by_size(&tmp, out, ow, oh)?;
        } else {
            // No coordinate arm with mismatched extents: upstream copies
            // past the output there (its tiling sizes keep them equal).
            return Err(PipeError::RoiMismatch(
                "lens memcpy arm needs equal rois".to_owned(),
            ));
        }
    }
    Ok(())
}

/// `_modify_roi_in_lf`, serial: maps the output border through the
/// modifier and grows the input region to cover it (plus the warp
/// filter's width). `MIN`/`MAX`/`CLAMP` are the glib ternaries, verbatim
/// (they differ from `f32::{min, max}` on signed zeros).
fn modroi_lf(commit: &LensCommit, rout: &Roi) -> Roi {
    let fallback = *rout;
    let Some(owned) = commit.owned.as_ref() else {
        return fallback;
    };
    if commit.crop <= 0.0 {
        return fallback;
    }
    let orig_w = rout.scale * commit.full_w as f32;
    let orig_h = rout.scale * commit.full_h as f32;
    let reverse = commit.inverse != 0;
    let Some((modifier, armed)) = arm_modifier(
        owned,
        commit.crop,
        orig_w as u32,
        orig_h as u32,
        commit.focal,
        commit.aperture,
        commit.distance,
        commit.scale,
        commit.target,
        mods_for_flags(commit.modify_flags),
        reverse,
    ) else {
        return fallback;
    };
    if armed & (LF_MODIFY_TCA | LF_MODIFY_DISTORTION | LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE) == 0
    {
        return fallback;
    }
    let (xoff, yoff, width, height) = (rout.x, rout.y, rout.width, rout.height);
    let (awidth, aheight) = (width.abs(), height.abs());
    let (xstep, ystep) = (
        if width < 0 { -1 } else { 1 },
        if height < 0 { -1 } else { 1 },
    );
    let nbpoints = (2 * awidth + 2 * aheight) as usize;
    let mut points = vec![0.0f32; nbpoints * 6];
    // One aligned scratch, reused per point (upstream evaluates into
    // `buf + 6k`, unaligned for odd `k`; the ARM64 lensfun build has no
    // vector legs — `VECTORIZATION_SSE` is undefined in its config — so
    // alignment never changes values on this platform).
    let mut cell = grid::AlignedF32::new(6);
    // The four border runs, in upstream's fill order (top, bottom, left,
    // right); a failed evaluation keeps the input region (upstream cannot
    // fail here — the modifier just armed).
    let mut eval_at = |x: i32, y: i32, slot: &mut [f32]| -> bool {
        if modifier
            .apply_subpixel_geometry(x as f32, y as f32, 1, 1, cell.as_mut_slice())
            .is_err()
        {
            return false;
        }
        slot.copy_from_slice(cell.as_mut_slice());
        true
    };
    let mut k = 0usize;
    for i in 0..awidth {
        let slot = &mut points[k * 6..][..6];
        if !eval_at(xoff + i * xstep, yoff, slot) {
            return fallback;
        }
        k += 1;
    }
    for i in 0..awidth {
        let slot = &mut points[k * 6..][..6];
        if !eval_at(xoff + i * xstep, yoff + height - 1, slot) {
            return fallback;
        }
        k += 1;
    }
    for j in 0..aheight {
        let slot = &mut points[k * 6..][..6];
        if !eval_at(xoff, yoff + j * ystep, slot) {
            return fallback;
        }
        k += 1;
    }
    for j in 0..aheight {
        let slot = &mut points[k * 6..][..6];
        if !eval_at(xoff + width - 1, yoff + j * ystep, slot) {
            return fallback;
        }
        k += 1;
    }
    let mut xm = f32::INFINITY;
    let mut x_max = f32::NEG_INFINITY;
    let mut ym = f32::INFINITY;
    let mut y_max = f32::NEG_INFINITY;
    for k in 0..nbpoints {
        for c in (0..6).step_by(2) {
            let x = points[6 * k + c];
            let y = points[6 * k + c + 1];
            // `isnan(v) ? acc : MIN/MAX(acc, v)`, glib ternaries verbatim.
            if !x.is_nan() {
                xm = if xm < x { xm } else { x };
                x_max = if x_max > x { x_max } else { x };
            }
            if !y.is_nan() {
                ym = if ym < y { ym } else { y };
                y_max = if y_max > y { y_max } else { y };
            }
        }
    }
    // Lensfun can return NaN coords, so the extremes fall back to the
    // frame edges unless finite and in range (range checks verbatim).
    if !(xm.is_finite() && 0.0 <= xm && xm < orig_w) {
        xm = 0.0;
    }
    if !(x_max.is_finite() && 1.0 <= x_max && x_max < orig_w) {
        x_max = orig_w;
    }
    if !(ym.is_finite() && 0.0 <= ym && ym < orig_h) {
        ym = 0.0;
    }
    if !(y_max.is_finite() && 1.0 <= y_max && y_max < orig_h) {
        y_max = orig_h;
    }
    let iw = WARP_INTERP.half_width() as f32;
    // Upstream assigns the truncated origins first and sizes from the
    // ints — not from the floats (a fractional origin would shrink the
    // width by one). Order and truncation verbatim.
    let fx = if 0.0 > xm - iw { 0.0 } else { xm - iw };
    let fy = if 0.0 > ym - iw { 0.0 } else { ym - iw };
    let mut x = fx as i32;
    let mut y = fy as i32;
    let xf = x as f32;
    let yf = y as f32;
    let in_w = if orig_w - xf < x_max - xf + iw {
        orig_w - xf
    } else {
        x_max - xf + iw
    };
    let in_h = if orig_h - yf < y_max - yf + iw {
        orig_h - yf
    } else {
        y_max - yf + iw
    };
    // Sanity check (`CLAMP` on ints; `as i32` truncates like the C
    // assignment, and the inputs are finite by construction above).
    x = x.clamp(0, (orig_w - 2.0).floor() as i32);
    y = y.clamp(0, (orig_h - 2.0).floor() as i32);
    let w = (in_w as i32).clamp(1, orig_w.ceil() as i32 - x);
    let h = (in_h as i32).clamp(1, orig_h.ceil() as i32 - y);
    Roi::new(x, y, w, h, rout.scale)
}

/// `_distort_transform_lf` / `_distort_backtransform_lf`: warps xy pairs in
/// place (`false` = the transform did not run). `reverse` is upstream's
/// `(force_inverse) ? !inverse : inverse`: the forward hook passes
/// force=TRUE, the backward hook FALSE. Reachable guard: `crop <= 0` on a
/// camera miss (or explicit zero crop) with a lens hit, like upstream.
fn distort_lf(commit: &LensCommit, pts: &mut [f32], reverse: bool) -> bool {
    if !pts.len().is_multiple_of(2) {
        return false;
    }
    let Some(owned) = commit.owned.as_ref() else {
        return false;
    };
    if commit.crop <= 0.0 {
        return false;
    }
    let used_mask = if commit.monochrome {
        LF_MODIFY_ALL & !LF_MODIFY_TCA
    } else {
        LF_MODIFY_ALL
    };
    let Some((modifier, armed)) = arm_modifier(
        owned,
        commit.crop,
        commit.full_w,
        commit.full_h,
        commit.focal,
        commit.aperture,
        commit.distance,
        commit.scale,
        commit.target,
        mods_for_flags(commit.modify_flags) & used_mask,
        reverse,
    ) else {
        return false;
    };
    if armed & (LF_MODIFY_TCA | LF_MODIFY_DISTORTION | LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE) == 0
    {
        return true;
    }
    // One aligned scratch, reused per point (same note as `modroi_lf`: the
    // ARM64 lensfun build has no vector legs, so alignment never changes
    // values on this platform).
    let mut cell = grid::AlignedF32::new(6);
    for pair in pts.as_chunks_mut::<2>().0 {
        if modifier
            .apply_subpixel_geometry(pair[0], pair[1], 1, 1, cell.as_mut_slice())
            .is_err()
        {
            return false;
        }
        pair[0] = cell.as_mut_slice()[0];
        pair[1] = cell.as_mut_slice()[3];
    }
    true
}

impl IopModule for LensModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let raw = params::read_params(params)?;
        let mono = image
            .raw
            .is_some_and(|raw| raw.monochrome || raw.monochrome_bayer);
        let db = self.source.resolve();
        let eff = effective_for(&raw, image, db.as_deref());
        let mut modify_flags = eff.modify_flags;
        if mono {
            modify_flags &= !MODIFY_TCA;
        }
        let target = params::map_target(eff.target_geom);
        let (full_w, full_h) = (image.width, image.height);
        if eff.method == METHOD_LENSFUN {
            let r = commit_lf(
                db.as_deref(),
                &eff,
                modify_flags,
                target,
                full_w,
                full_h,
            )?;
            let do_nan_checks = target != Geometry::Rectilinear && target != r.lens_type;
            Ok(Arc::new(LensCommit {
                method: eff.method,
                modify_flags,
                owned: r.owned,
                inverse: eff.inverse,
                scale: eff.scale,
                crop: r.crop,
                focal: eff.focal,
                aperture: eff.aperture,
                distance: eff.distance,
                target_geom: eff.target_geom,
                target,
                do_nan_checks,
                tca_override: eff.tca_override,
                monochrome: mono,
                v_strength: eff.v_strength,
                v_radius: eff.v_radius,
                v_steepness: eff.v_steepness,
                full_w,
                full_h,
                mods_done: r.mods_done,
                autoscale: r.autoscale,
                cam_found: r.cam_found,
                lens_found: r.lens_found,
                bypass: r.bypass,
            }))
        } else {
            // The vignette-only leg commits nothing but the pre-dispatch
            // fields (method/flags/v triple); the Lensfun scalars stay
            // calloc-zero, like upstream. The autoscale probe still runs
            // over the effective camera name.
            let (autoscale, cam_found) = match db.as_deref() {
                None => (-1.0, false),
                Some(db) if eff.camera.is_empty() => {
                    let _ = db;
                    (-1.0, false)
                }
                Some(db) => {
                    let cams = db.find_cameras_ext(None, Some(&eff.camera), 0).unwrap_or_default();
                    match cams.first() {
                        None => (-1.0, false),
                        Some(cam0) => (
                            params::autoscale_for(
                                db,
                                cam0,
                                &eff.lens,
                                eff.crop_param,
                                eff.focal,
                                eff.aperture,
                                eff.distance,
                                eff.modify_flags,
                                eff.inverse,
                                eff.target_geom,
                                full_w,
                                full_h,
                            ),
                            true,
                        ),
                    }
                }
            };
            // The vignette leg never touches the library: no bypass, ever
            // (it renders with or without a database; a notice here would
            // claim an identity that never happens).
            Ok(Arc::new(LensCommit {
                method: eff.method,
                modify_flags,
                owned: None,
                inverse: 0,
                scale: 0.0,
                crop: 0.0,
                focal: 0.0,
                aperture: 0.0,
                distance: 0.0,
                target_geom: 0,
                target: Geometry::Unknown,
                do_nan_checks: false,
                tca_override: false,
                monochrome: mono,
                v_strength: eff.v_strength,
                v_radius: eff.v_radius,
                v_steepness: eff.v_steepness,
                full_w,
                full_h,
                mods_done: 0,
                autoscale,
                cam_found,
                lens_found: false,
                bypass: None,
            }))
        }
    }

    fn image_defaults(&self, image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults`: the ten fields; upstream has no per-instance
        // variation. Floats widen to f64 exactly; ints and names keep
        // their cell shapes.
        let db = self.source.resolve();
        let d = params::resolve_defaults(image, db.as_deref());
        let mut out = Map::new();
        out.insert(
            "lens".to_owned(),
            serde_json::json!({"type": "text", "value": d.lens}),
        );
        out.insert(
            "camera".to_owned(),
            serde_json::json!({"type": "text", "value": d.camera}),
        );
        for (name, value) in [
            ("crop", f64::from(d.crop)),
            ("aperture", f64::from(d.aperture)),
            ("focal", f64::from(d.focal)),
            ("scale", f64::from(d.scale)),
            ("distance", f64::from(d.distance)),
        ] {
            out.insert(
                name.to_owned(),
                serde_json::json!({"type": "float", "value": value}),
            );
        }
        for (name, value) in [
            ("modify_flags", d.modify_flags),
            ("target_geom", d.target_geom),
            ("method", d.method),
        ] {
            out.insert(name.to_owned(), serde_json::json!({"type": "int", "value": value}));
        }
        ImageDefaults {
            params: out,
            enabled: false,
        }
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        let Ok(commit) = commit_of(data) else {
            return rout;
        };
        if commit.method == METHOD_LENSFUN {
            modroi_lf(commit, &rout)
        } else {
            rout
        }
    }

    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], _ctx: RoiCtx) -> bool {
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.method != METHOD_LENSFUN {
            return false;
        }
        distort_lf(commit, pts, commit.inverse == 0)
    }

    fn distort_backtransform(&self, data: &CommitData, pts: &mut [f32], _ctx: RoiCtx) -> bool {
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        if commit.method != METHOD_LENSFUN {
            return false;
        }
        distort_lf(commit, pts, commit.inverse != 0)
    }

    fn tiling(&self, data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        // Upstream ignores both regions; foreign products take the default.
        let Ok(commit) = commit_of(data) else {
            return TilingReq::default_for(rin, rout, self.flags());
        };
        if commit.method == METHOD_LENSFUN {
            // `factor = 4.5`, plus 1.0 with manual vignette, verbatim.
            let mut factor = 4.5;
            if commit.v_strength != 0.0 {
                factor += 1.0;
            }
            TilingReq {
                factor,
                maxbuf: 1.5,
                overhead: 0,
                overlap: 4,
                align: 1,
            }
        } else {
            TilingReq {
                factor: 2.0,
                maxbuf: 1.0,
                overhead: 0,
                overlap: 4,
                align: 1,
            }
        }
    }

    fn notices(&self, data: &CommitData) -> Vec<RenderNotice> {
        let Ok(commit) = commit_of(data) else {
            return Vec::new();
        };
        match commit.bypass {
            None => Vec::new(),
            Some(BypassReason::NoDatabase) => vec![RenderNotice::CorrectionDatabaseMissing],
            Some(BypassReason::NoMatch) => vec![RenderNotice::CorrectionEntryUnmatched],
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
        let commit = commit_of(data)?;
        if rin.width < 1 || rin.height < 1 || rout.width < 1 || rout.height < 1 {
            return Err(PipeError::RoiMismatch("lens needs positive rois".to_owned()));
        }
        // Tight RGBA on both sides (upstream indexes `ch * width` rows).
        for (what, w, h, channels, stride, len) in [
            (
                "input",
                rin.width,
                rin.height,
                input.channels(),
                input.stride(),
                input.as_slice().len(),
            ),
            (
                "output",
                rout.width,
                rout.height,
                output.channels(),
                output.stride(),
                output.as_mut_slice().len(),
            ),
        ] {
            if channels != 4 || stride != w as usize * 4 {
                return Err(PipeError::RoiMismatch(format!(
                    "lens {what} must be tight RGBA"
                )));
            }
            if len < w as usize * h as usize * 4 {
                return Err(PipeError::RoiMismatch(format!(
                    "lens {what} is short for its roi"
                )));
            }
        }
        let in_need = rin.width as usize * rin.height as usize * 4;
        let out_need = rout.width as usize * rout.height as usize * 4;
        let src_full = input.as_slice();
        let src_full = &src_full[..in_need];
        let out_full = output.as_mut_slice();
        let out_full = &mut out_full[..out_need];
        // `pre_vignette = mask || v_strength > 0` with no mask leg.
        let mut vig_tmp;
        let src: &[f32] = if commit.v_strength > 0.0 {
            let spline = vignette::init_spline(commit.v_radius, commit.v_steepness);
            vig_tmp = vec![0.0f32; in_need];
            vignette::preprocess(
                src_full,
                &mut vig_tmp,
                &rin,
                commit.full_w,
                commit.full_h,
                commit.v_strength,
                &spline,
            )?;
            &vig_tmp
        } else {
            src_full
        };
        if commit.method == METHOD_LENSFUN {
            process_lf(commit, src, out_full, &rin, &rout)
        } else {
            copy_roi(src, out_full, &rin, &rout)
        }
    }
}
