// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/demosaic.c @ 0217b5f1d5
// (Copyright (C) 2010-2026 darktable developers).
// Modified for Lightamer: 2026-11-29 transcribed to Rust (method commit,
// RCD + passthrough + monochrome legs, green equilibration, color
// smoothing, roi pair, tiling; PPG/AMaZE/VNG/Markesteijn/LMMSE/dual/
// X-Trans algorithms/capture/GUI/OpenCL not transcribed).
//! `demosaic`: reconstruct full RGB pixels from the sensor mosaic.
//!
//! Upstream anchors (`src/iop/demosaic.c` @ `0217b5f1d5`): `process`
//! `:811-1133`, `commit_params` `:1736-1829`, `reload_defaults`
//! `:1842-1873` (method defaults only; the threshold helper lives in the
//! oracle), `modify_roi_out`/`modify_roi_in` `:612-634`,
//! `_tiling_requirements` `:636-757`, `default_colorspace` `:378-383`,
//! `input/output_colorspace` `:582-594`. RCD core in `rcd`.
mod rcd;

use std::sync::Arc;

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo,
    IopModule, ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType,
    ParamsDesc, PipeError, PipeKind, PipeState, PixelFormat, Plane, PlaneMut, RenderNotice, Roi,
    RoiCtx, SharedModule, TilingReq, get_bool, get_float, get_int,
};
use rayon::prelude::*;
use serde_json::{Map, Value};

use rcd::{
    color_smoothing, green_equilibration_favg, green_equilibration_lavg, passthrough_color_bayer,
    passthrough_color_xtrans, passthrough_monochrome, rcd_demosaic,
};

/// Settings: the fifteen upstream settings in struct order
/// (`demosaic.c:144-174`). Enums arrive as tagged ints (the settings model
/// has no enum payload yet, like temperature's preset tag).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "green_eq",
        ty: ParamType::Int,
    },
    ParamField {
        name: "median_thrs",
        ty: ParamType::Float,
    },
    ParamField {
        name: "color_smoothing",
        ty: ParamType::Int,
    },
    ParamField {
        name: "demosaicing_method",
        ty: ParamType::Int,
    },
    ParamField {
        name: "lmmse_refine",
        ty: ParamType::Int,
    },
    ParamField {
        name: "dual_thrs",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cs_radius",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cs_thrs",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cs_boost",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cs_iter",
        ty: ParamType::Int,
    },
    ParamField {
        name: "cs_center",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cs_enabled",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "moire_thrs",
        ty: ParamType::Float,
    },
    ParamField {
        name: "moire_mix",
        ty: ParamType::Float,
    },
    ParamField {
        name: "dng_gainmap",
        ty: ParamType::Bool,
    },
];

/// Module descriptor: id + orders from the A3 stub, everything else filled
/// from upstream (`flags()` `:373-376`, `default_group()` `:368-371`,
/// `default/input/output_colorspace()` `:378-383,582-594`,
/// `IOP_FLAGS_ONE_INSTANCE`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "demosaic",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 8.0,
            tie: 8,
        },
        jpg: OrderKey {
            priority: 8.0,
            tie: 8,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::NONE),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Raw,
        input: ColorSpace::Raw,
        output: ColorSpace::Rgb,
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
    Arc::new(DemosaicModule)
}

/// The demosaic module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct DemosaicModule;

// Upstream method codes (`dt_iop_demosaic_method_t`, `demosaic.c:56-78`).
const METHOD_RCD: i32 = 5;
const METHOD_PASSTHROUGH_MONO: i32 = 3;
const METHOD_PASSTHROUGH_COLOR: i32 = 4;
const METHOD_MONO: i32 = 7;
const METHOD_MARKESTEIJN: i32 = 1024 | 1;
const METHOD_MARKESTEIJN_3: i32 = 1024 | 2;
const METHOD_PASSTHR_MONOX: i32 = 1024 | 3;
const METHOD_PASSTHR_COLORX: i32 = 1024 | 5;
const MASK_XTRANS: i32 = 1024;
const MASK_DUAL: i32 = 2048;

/// Which transcribed arm commit resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arm {
    /// Ratio-corrected demosaicing (Bayer, incl. patternless mono-Bayer).
    Rcd,
    /// `passthrough (monochrome)`: replicate the photosite.
    PassMono,
    /// `photosite color (debug)`: scatter by CFA color.
    PassColor,
    /// True-monochrome small-RAW: copy the 4-wide input whole.
    Mono,
}

/// Sealed commit product: resolved arm, gates, and the fallback note.
/// Fixed-size stack data; the [`CommitData`] `Arc` is its only heap.
#[derive(Debug, Clone, Copy)]
struct DemosaicCommit {
    arm: Arm,
    /// Resolved green equilibration, 0..=3 (commit-clamped like upstream).
    green_eq: u8,
    /// Local-average threshold: `0.0001 * iso`.
    green_threshold: f32,
    /// Resolved smoothing passes (commit-zeroed per the passing/dual rules).
    smoothing: i32,
    /// Preview pipe: skips greens, smoothing, and capture like upstream's
    /// `run_fast` (this pipe has no separate fast pipe).
    run_fast: bool,
    /// Green equilibration applies (commit side; process re-checks the
    /// process-time CFA is still Bayer).
    greens: bool,
    /// X-Trans capture (tiling aligns to 6, like upstream's `vsnapper`).
    is_xtrans: bool,
    /// X-Trans fallback that rendered: `(requested, applied)` upstream
    /// method codes, reported through [`IopModule::notices`].
    fallback: Option<(i32, i32)>,
}

/// Upstream's float domain (`$MIN`/`$MAX` on each slider).
fn check_range(name: &str, value: f64, lo: f64, hi: f64) -> Result<f32, PipeError> {
    if !value.is_finite() || value < lo || value > hi {
        return Err(PipeError::InvalidParams(format!(
            "demosaic '{name}' wants {lo}..={hi}, found {value}"
        )));
    }
    #[expect(clippy::cast_possible_truncation)]
    // Narrowing a small finite double to float rounds once, like the C
    // params the GUI sliders produce.
    Ok(value as f32)
}

/// Upstream's int domain (`$MIN`/`$MAX` on `cs_iter`).
fn check_int_range(name: &str, value: i64, lo: i64, hi: i64) -> Result<i32, PipeError> {
    if value < lo || value > hi {
        return Err(PipeError::InvalidParams(format!(
            "demosaic '{name}' wants {lo}..={hi}, found {value}"
        )));
    }
    #[expect(clippy::cast_possible_truncation)]
    // Range-checked above; the cast only narrows the attitude.
    Ok(value as i32)
}

/// Reads an optional tagged float: strict shape when present, [`None`] when
/// the key is absent (the caller falls back to upstream's default).
fn get_opt_float(params: &Map<String, Value>, name: &str) -> Result<Option<f64>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_float(params, name).map(Some)
}

/// Reads an optional tagged int: strict shape when present.
fn get_opt_int(params: &Map<String, Value>, name: &str) -> Result<Option<i64>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_int(params, name).map(Some)
}

/// Reads an optional tagged switch: strict shape when present.
fn get_opt_bool(params: &Map<String, Value>, name: &str) -> Result<Option<bool>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_bool(params, name).map(Some)
}

#[allow(clippy::too_many_lines)]
// One transcribed `commit_params`: fifteen validated settings plus the
// verbatim method-resolution cascade.
fn resolve_commit(
    params: &Map<String, Value>,
    image: &ImageInfo,
    kind: PipeKind,
) -> Result<DemosaicCommit, PipeError> {
    let Some(raw) = image.raw else {
        return Err(PipeError::UnsupportedFormat(
            "demosaic needs a RAW capture".to_owned(),
        ));
    };
    if raw.four_bayer {
        return Err(PipeError::Backend(
            "demosaic does not transcribe four-color Bayer".to_owned(),
        ));
    }
    // Params in struct order, upstream `$DEFAULT`s (`demosaic.c:144-174`).
    let green_param = get_opt_int(params, "green_eq")?.unwrap_or(0);
    let _median: f32 = check_range(
        "median_thrs",
        get_opt_float(params, "median_thrs")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    let smoothing_param = get_opt_int(params, "color_smoothing")?.unwrap_or(0);
    // Upstream stores the method in an `int` enum: anything wider never
    // came from a real history stack.
    let method_param = get_opt_int(params, "demosaicing_method")?.unwrap_or(i64::from(METHOD_RCD));
    let method_param = i32::try_from(method_param).map_err(|_| {
        PipeError::InvalidParams("demosaic 'demosaicing_method' out of int range".to_owned())
    })?;
    let _lmmse: i64 = get_opt_int(params, "lmmse_refine")?.unwrap_or(1);
    let _dual: f32 = check_range(
        "dual_thrs",
        get_opt_float(params, "dual_thrs")?.unwrap_or(0.2),
        0.0,
        1.0,
    )?;
    let _cs_radius: f32 = check_range(
        "cs_radius",
        get_opt_float(params, "cs_radius")?.unwrap_or(0.5),
        0.0,
        1.5,
    )?;
    let _cs_thrs: f32 = check_range(
        "cs_thrs",
        get_opt_float(params, "cs_thrs")?.unwrap_or(0.4),
        0.0,
        1.0,
    )?;
    let _cs_boost: f32 = check_range(
        "cs_boost",
        get_opt_float(params, "cs_boost")?.unwrap_or(0.0),
        0.0,
        1.5,
    )?;
    let _cs_iter: i32 = check_int_range(
        "cs_iter",
        get_opt_int(params, "cs_iter")?.unwrap_or(8),
        1,
        25,
    )?;
    let _cs_center: f32 = check_range(
        "cs_center",
        get_opt_float(params, "cs_center")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    let cs_enabled = get_opt_bool(params, "cs_enabled")?.unwrap_or(false);
    let _moire_thrs: f32 = check_range(
        "moire_thrs",
        get_opt_float(params, "moire_thrs")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    let _moire_mix: f32 = check_range(
        "moire_mix",
        get_opt_float(params, "moire_mix")?.unwrap_or(0.0),
        0.0,
        1.0,
    )?;
    let _dng_gainmap: bool = get_opt_bool(params, "dng_gainmap")?.unwrap_or(true);

    // Method resolution, verbatim `commit_params` `:1761-1782`: the sensor
    // classes first (from the capture facts, like `image_storage`), then
    // the mismatch substitutions in order.
    let true_mono = raw.s_raw && raw.monochrome;
    let is_xtrans = matches!(raw.cfa, CfaPattern::XTrans(_));
    let bayer = !is_xtrans && !true_mono;
    // `four_bayer` refused above, so it reads false from here on.
    let xmethod = method_param & MASK_XTRANS != 0;
    let is_dual = method_param & MASK_DUAL != 0;
    let passing = method_param == METHOD_PASSTHROUGH_MONO || method_param == METHOD_PASSTHROUGH_COLOR;
    let mut resolved = method_param;
    if bayer && xmethod {
        resolved = if is_dual { MASK_DUAL | METHOD_RCD } else { METHOD_RCD };
    }
    if is_xtrans && !xmethod {
        resolved = if is_dual {
            MASK_DUAL | METHOD_MARKESTEIJN_3
        } else {
            METHOD_MARKESTEIJN
        };
    }
    if true_mono {
        resolved = METHOD_MONO;
    }
    if resolved == METHOD_PASSTHR_MONOX {
        resolved = METHOD_PASSTHROUGH_MONO;
    }
    if resolved == METHOD_PASSTHR_COLORX {
        resolved = METHOD_PASSTHROUGH_COLOR;
    }

    // Green clamp (`:1788-1793`) then the smoothing kills (`:1796-1800`).
    let mut green_eq = green_param;
    if !(0..=3).contains(&green_eq) {
        green_eq = 0;
    }
    if passing || !bayer {
        green_eq = 0;
    }
    let mut smoothing = smoothing_param;
    if passing || true_mono {
        smoothing = 0;
    }
    if resolved & MASK_DUAL != 0 {
        smoothing = 0;
    }

    // Arm mapping: transcribed arms run, everything else refuses typed.
    // X-Trans resolving to Markesteijn from the default RCD falls back to
    // passthrough monochrome with a notice (plan card); an explicitly
    // selected Markesteijn refuses like every other untranscribed method.
    let mut fallback = None;
    let arm = if resolved == METHOD_RCD {
        Arm::Rcd
    } else if resolved == METHOD_PASSTHROUGH_MONO {
        Arm::PassMono
    } else if resolved == METHOD_PASSTHROUGH_COLOR {
        Arm::PassColor
    } else if resolved == METHOD_MONO {
        if !true_mono {
            return Err(PipeError::Backend(
                "demosaic monochrome needs a monochrome small-RAW".to_owned(),
            ));
        }
        Arm::Mono
    } else if resolved == METHOD_MARKESTEIJN && method_param == METHOD_RCD {
        fallback = Some((METHOD_RCD, METHOD_PASSTHROUGH_MONO));
        Arm::PassMono
    } else {
        return Err(PipeError::Backend(format!(
            "demosaic does not transcribe method {resolved}"
        )));
    };

    // Capture sharpen (`process` `:897`): enabled, unrushed, and neither a
    // passthrough nor a preview away from running it — refused, since the
    // whole leg stays untranscribed.
    let run_fast = matches!(kind, PipeKind::Preview);
    let passthru = matches!(arm, Arm::PassMono | Arm::PassColor);
    if !passthru && !run_fast && cs_enabled {
        return Err(PipeError::Backend(
            "demosaic does not transcribe capture sharpening".to_owned(),
        ));
    }

    Ok(DemosaicCommit {
        arm,
        green_eq: u8::try_from(green_eq).unwrap_or(0),
        green_threshold: 0.0001 * raw.iso,
        smoothing: i32::try_from(smoothing).map_err(|_| {
            PipeError::InvalidParams("demosaic 'color_smoothing' out of int range".to_owned())
        })?,
        run_fast,
        greens: green_eq != 0 && !run_fast && bayer && !true_mono,
        is_xtrans,
        fallback,
    })
}

/// Tile-origin phase for CFA lookups: non-negative remainder, the pipe's
/// form of upstream's per-piece CFA shift (`dt_dev_prepare_piece_cfa`).
fn origin_shift(origin: i32, period: i32) -> usize {
    usize::try_from(origin.rem_euclid(period)).unwrap_or(0)
}

/// Scales one roi component down, verbatim `modify_roi_in` arithmetic: C
/// float division truncated toward zero on assignment. Rust `as` saturates
/// garbage scales where C would go undefined; valid inputs compute
/// identically.
#[expect(clippy::cast_possible_truncation)]
// Same conversion upstream applies; `as` only differs on garbage input.
fn scale_down(value: i32, scale: f32) -> i32 {
    if scale == 0.0 {
        0
    } else {
        #[allow(clippy::cast_precision_loss)]
        // `value` is a roi edge (thousands); the float holds it exactly.
        let scaled = (value as f32) / scale;
        scaled as i32
    }
}

/// Builds the dcraw filter word from 2x2 Bayer cells shifted by the tile
/// origin, the enum form of `dt_rawspeed_crop_dcraw_filters` (like
/// rawprepare's shift): cell `(r, c)` comes from
/// `((r + oy) % 2, (c + ox) % 2)`. Colors map R/G/B to 0/1/2, anything
/// else to green (decode emits Bayer R/G/B only, so the fallback never
/// fires on real captures); the word never holds the G2 nibble, which is
/// what keeps the RCD `rgb` indexing in range.
fn bayer_filters(cells: [CfaColor; 4], ox: usize, oy: usize) -> u32 {
    let number = |color: CfaColor| -> u32 {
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
    };
    let at = |r: usize, c: usize| -> u32 {
        number(cells.get(((r + oy) % 2) * 2 + (c + ox) % 2).copied().unwrap_or(CfaColor::Green))
    };
    let byte = at(0, 0) | at(0, 1) << 2 | at(1, 0) << 4 | at(1, 1) << 6;
    byte | byte << 8 | byte << 16 | byte << 24
}

/// Builds the 6x6 X-Trans table shifted by the tile origin, verbatim
/// `dt_dev_prepare_piece_cfa` index math. Cells map R/G/B to 0/1/2
/// (Fuji green reads green).
fn xtrans_table(cells: [CfaColor; 36], ox: usize, oy: usize) -> [[u8; 6]; 6] {
    let number = |color: CfaColor| -> u8 {
        match color {
            CfaColor::Red => 0,
            CfaColor::Blue => 2,
            CfaColor::Green
            | CfaColor::FujiGreen
            | CfaColor::Cyan
            | CfaColor::Magenta
            | CfaColor::Yellow
            | CfaColor::White
            | CfaColor::Unknown => 1,
        }
    };
    let mut table = [[1u8; 6]; 6];
    for (r, row) in table.iter_mut().enumerate() {
        for (c, slot) in row.iter_mut().enumerate() {
            let idx = ((r + oy) % 6) * 6 + (c + ox) % 6;
            *slot = number(cells.get(idx).copied().unwrap_or(CfaColor::Green));
        }
    }
    table
}

/// Processed maximum, verbatim `dt_iop_get_processed_maximum`
/// (`imageop_math.h:172-175`): `fmaxf(1.0, max3f(...))` in that order.
fn processed_maximum(max: [f32; 4]) -> f32 {
    1.0f32.max(max[0].max(max[1]).max(max[2]))
}

/// RCD scratch per thread, bytes: six tile buffers
/// (`VH 112² + PQ 112²/2 + CFA 112² + P/Q 2x112²/2 + RGB 3x112²` floats).
const RCD_SCRATCH_BYTES: u64 = 81_536 * 4;

/// Renders one contiguous tile: greens, the resolved arm, smoothing. Split
/// out of [`IopModule::process`] so the tight-plane fast path borrows the
/// output plane directly while the strided path renders into scratch.
#[allow(clippy::too_many_arguments)]
// One tile render with its loop bounds and row lengths; splitting further
// would scatter the arm dispatch.
fn render_arms(
    commit: &DemosaicCommit,
    state: &PipeState,
    src: &[f32],
    dst: &mut [f32],
    width: usize,
    rows: usize,
    rin: Roi,
    src_len: usize,
    dst_len: usize,
) -> Result<(), PipeError> {
        let scaler = processed_maximum(state.processed_maximum);
        match commit.arm {
            Arm::Rcd => {
                let filters = match state.cfa {
                    CfaPattern::Bayer(cells) => {
                        let ox = origin_shift(rin.x, 2);
                        let oy = origin_shift(rin.y, 2);
                        bayer_filters(cells, ox, oy)
                    }
                    CfaPattern::None => 0,
                    CfaPattern::XTrans(_) => {
                        return Err(PipeError::Backend(
                            "demosaic RCD met an X-Trans buffer".to_owned(),
                        ));
                    }
                };
                // Green equilibration (`:993-1028`): one owned buffer when
                // it runs, the input otherwise.
                let greens_on = commit.greens && matches!(state.cfa, CfaPattern::Bayer(_));
                let mut green_buf = Vec::new();
                let mosaic: &[f32] = if greens_on {
                    green_buf
                        .try_reserve_exact(rows.saturating_mul(width))
                        .map_err(|_| PipeError::Backend("demosaic green buffer failed".to_owned()))?;
                    green_buf.resize(rows.saturating_mul(width), 0.0);
                    match commit.green_eq {
                        1 => green_equilibration_lavg(
                            &mut green_buf,
                            src,
                            width,
                            rows,
                            filters,
                            commit.green_threshold,
                        ),
                        2 => green_equilibration_favg(&mut green_buf, src, width, rows, filters),
                        _ => {
                            let mut aux = Vec::new();
                            aux.try_reserve_exact(rows.saturating_mul(width)).map_err(|_| {
                                PipeError::Backend("demosaic green buffer failed".to_owned())
                            })?;
                            aux.resize(rows.saturating_mul(width), 0.0);
                            green_equilibration_favg(&mut aux, src, width, rows, filters);
                            green_equilibration_lavg(
                                &mut green_buf,
                                &aux,
                                width,
                                rows,
                                filters,
                                commit.green_threshold,
                            );
                        }
                    }
                    &green_buf
                } else {
                    src
                };
                rcd_demosaic(dst, mosaic, width, rows, filters, scaler);
                if commit.smoothing != 0 && !commit.run_fast {
                    color_smoothing(dst, width, rows, commit.smoothing);
                }
            }
            Arm::PassMono => {
                passthrough_monochrome(dst, src, width, rows);
                if commit.smoothing != 0 && !commit.run_fast {
                    color_smoothing(dst, width, rows, commit.smoothing);
                }
            }
            Arm::PassColor => {
                match state.cfa {
                    CfaPattern::Bayer(cells) => {
                        let ox = origin_shift(rin.x, 2);
                        let oy = origin_shift(rin.y, 2);
                        passthrough_color_bayer(dst, src, width, rows, bayer_filters(cells, ox, oy));
                    }
                    CfaPattern::XTrans(cells) => {
                        let ox = origin_shift(rin.x, 6);
                        let oy = origin_shift(rin.y, 6);
                        passthrough_color_xtrans(dst, src, width, rows, xtrans_table(cells, ox, oy));
                    }
                    CfaPattern::None => {
                        passthrough_color_bayer(dst, src, width, rows, 0);
                    }
                }
                if commit.smoothing != 0 && !commit.run_fast {
                    color_smoothing(dst, width, rows, commit.smoothing);
                }
            }
            Arm::Mono => {
                dst.par_chunks_exact_mut(dst_len)
                    .zip(src.par_chunks_exact(src_len))
                    .for_each(|(d, s)| d.copy_from_slice(s));
                if commit.smoothing != 0 && !commit.run_fast {
                    color_smoothing(dst, width, rows, commit.smoothing);
                }
            }
        }
        // Upstream writes no `dsc` on these arms; state passes through.
        Ok(())
    }

impl IopModule for DemosaicModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn colorspaces(&self) -> (ColorSpace, ColorSpace) {
        (ColorSpace::Raw, ColorSpace::Rgb)
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(resolve_commit(params, image, kind)?))
    }

    fn image_defaults(&self, image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`demosaic.c:1842-1873`): per-sensor method +
        // enabled for RAW or monochrome small-RAW (`:1860`). Only the
        // monochrome arms need listing (mono small-RAW reads MONO, other
        // monochrome reads passthrough): Bayer falls back to RCD, and the
        // X-Trans/4Bayer methods stay untranscribed (absent keeps the
        // explicit-empty behavior, including the X-Trans passthrough
        // fallback). Presence is this pipe's RAW bit.
        let mut out = Map::new();
        if let Some(raw) = image.raw
            && (raw.monochrome || raw.monochrome_bayer)
        {
            let method = if raw.s_raw && raw.monochrome {
                METHOD_MONO
            } else {
                METHOD_PASSTHROUGH_MONO
            };
            out.insert(
                "demosaicing_method".to_owned(),
                serde_json::json!({"type": "int", "value": method}),
            );
        }
        ImageDefaults {
            params: out,
            enabled: image.is_raw(),
        }
    }

    fn output_format(&self, input: PixelFormat) -> PixelFormat {
        match input {
            PixelFormat::MonoF32 | PixelFormat::RgbaF32Premul => PixelFormat::RgbaF32Premul,
            _ => input,
        }
    }

    /// Identity geometry: unlike upstream's `modify_roi_out` (`:612-620`),
    /// the output origin is NOT zeroed. Upstream zeroes because each piece
    /// owns a fresh buffer; this pipe chains regions through pieces
    /// (`forward`/stream all thread origins), so zeroing
    /// would break chained sub-region rendering while changing no pixel
    /// (`process` ignores the output origin; CFA phase rides the input
    /// origin). Shapes and scales match upstream exactly.
    fn roi_out(&self, _data: &CommitData, rin: Roi) -> Roi {
        rin
    }

    /// Input region, verbatim `modify_roi_in` (`:622-633`): origin scales
    /// down (truncating, like the C float-to-int assignment), extents grow
    /// to 8, scale resets to 1.
    fn roi_in(&self, _data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        Roi::new(
            scale_down(rout.x, rout.scale).max(0),
            scale_down(rout.y, rout.scale).max(0),
            scale_down(rout.width, rout.scale).max(8),
            scale_down(rout.height, rout.scale).max(8),
            1.0,
        )
    }

    fn tiling(&self, data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        let base = TilingReq::default_for(rin, rout, self.flags());
        let Some(commit) = data.downcast_ref::<DemosaicCommit>() else {
            return base;
        };
        let overlap = if commit.arm == Arm::Rcd { 10 } else { 0 };
        let align = if commit.is_xtrans { 6 } else { 2 };
        // Input-relative multiples (the laplacian plea convention): mosaic
        // in (1x) plus RGBA out (4x) plus the green buffer when it runs
        // plus the both-mode transient. The planner multiplies by output
        // bytes, so this over-tiles rather than under-fits; the memory
        // probe pins the real peak beside it.
        let factor = match commit.arm {
            Arm::Rcd => {
                let greens = if commit.greens { 1.0 } else { 0.0 };
                let both = if commit.green_eq == 3 && commit.greens { 1.0 } else { 0.0 };
                5.0 + greens + both
            }
            Arm::PassMono | Arm::PassColor => 5.0,
            Arm::Mono => 2.0,
        };
        let overhead = if commit.arm == Arm::Rcd {
            let threads = u64::try_from(rayon::current_num_threads()).unwrap_or(u64::MAX);
            RCD_SCRATCH_BYTES.saturating_mul(threads)
        } else {
            0
        };
        TilingReq {
            factor,
            maxbuf: 1.0,
            overhead,
            overlap,
            align,
        }
    }

    fn notices(&self, data: &CommitData) -> Vec<RenderNotice> {
        let Some(commit) = data.downcast_ref::<DemosaicCommit>() else {
            return Vec::new();
        };
        match commit.fallback {
            Some((requested, applied)) => {
                vec![RenderNotice::XTransDemosaicFallback { requested, applied }]
            }
            None => Vec::new(),
        }
    }

    /// Renders one tile: greens, the resolved arm, smoothing — the `process`
    /// CPU path (`:811-1133`) minus the rejected legs. Scale must be 1
    /// (this pipe holds full-resolution buffers); tiles under 16 pixels
    /// refuse on the RCD/mono arms (upstream would silently switch to VNG)
    /// and run on the passthrough arms (upstream exempts them).
    #[allow(clippy::too_many_lines)]
    // One transcribed `process`: gates, one dispatch, smoothing.
    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<DemosaicCommit>() else {
            return Err(PipeError::Backend("demosaic opened a foreign commit".to_owned()));
        };
        if rin.scale.to_bits() != 1.0f32.to_bits() || rout.scale.to_bits() != 1.0f32.to_bits() {
            return Err(PipeError::RoiMismatch(format!(
                "demosaic needs scale 1, got {} in and {} out",
                rin.scale, rout.scale
            )));
        }
        if rin.width != rout.width || rin.height != rout.height {
            return Err(PipeError::RoiMismatch(format!(
                "demosaic needs equal shapes, got {}x{} in and {}x{} out",
                rin.width, rin.height, rout.width, rout.height
            )));
        }
        if rin.width <= 0 || rin.height <= 0 {
            // Empty tiles render nothing on every arm (all upstream loops
            // go empty there too).
            return Ok(());
        }
        if rin.width < 16 || rin.height < 16 {
            match commit.arm {
                Arm::Rcd | Arm::Mono => {
                    return Err(PipeError::Backend(format!(
                        "demosaic refuses a {}x{} tile: upstream would silently switch to VNG",
                        rin.width, rin.height
                    )));
                }
                Arm::PassMono | Arm::PassColor => {}
            }
        }
        let want_in = if commit.arm == Arm::Mono { 4 } else { 1 };
        if input.channels() != want_in {
            return Err(PipeError::UnsupportedFormat(format!(
                "demosaic needs {want_in} input channel(s), got {}",
                input.channels()
            )));
        }
        if output.channels() != 4 {
            return Err(PipeError::RoiMismatch(format!(
                "demosaic needs a 4-wide output, got {}",
                output.channels()
            )));
        }
        let rows = usize::try_from(rout.height.max(0))
            .map_err(|_| PipeError::RoiMismatch(format!("demosaic height {} overflows", rout.height)))?;
        let width =
            usize::try_from(rout.width.max(0)).map_err(|_| PipeError::RoiMismatch(format!(
                "demosaic width {} overflows",
                rout.width
            )))?;
        let src_stride = input.stride();
        let dst_stride = output.stride();
        let src_len = width
            .checked_mul(want_in as usize)
            .ok_or_else(|| PipeError::RoiMismatch("demosaic row overflows".to_owned()))?;
        let dst_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("demosaic row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize, need: usize| -> bool {
            need <= stride && rows.checked_mul(stride).is_some_and(|n| n <= len)
        };
        if !fits(src_stride, input.as_slice().len(), src_len)
            || !fits(dst_stride, output.as_mut_slice().len(), dst_len)
        {
            return Err(PipeError::RoiMismatch("demosaic tile overruns its planes".to_owned()));
        }
        // Strided planes (tiled edge scratch) gather into contiguous rows;
        // tight planes run in place with no copy.
        let tight_in = src_stride == src_len;
        let tight_out = dst_stride == dst_len;
        let owned_in;
        let src: &[f32] = if tight_in {
            input.as_slice()
        } else {
            let mut buf = Vec::new();
            buf.try_reserve_exact(rows.saturating_mul(src_len))
                .map_err(|_| PipeError::Backend("demosaic input gather failed".to_owned()))?;
            buf.resize(rows.saturating_mul(src_len), 0.0);
            for (dst_row, r) in buf.chunks_exact_mut(src_len).zip(0..rows) {
                let start = r.saturating_mul(src_stride);
                let end = start.saturating_add(src_len);
                let Some(piece) = input.as_slice().get(start..end) else {
                    return Err(PipeError::RoiMismatch(
                        "demosaic input gather overruns its plane".to_owned(),
                    ));
                };
                dst_row.copy_from_slice(piece);
            }
            owned_in = buf;
            &owned_in
        };
        if tight_out {
            render_arms(
                commit, state, src, output.as_mut_slice(), width, rows, rin, src_len, dst_len,
            )?;
        } else {
            let mut buf = Vec::new();
            buf.try_reserve_exact(rows.saturating_mul(dst_len))
                .map_err(|_| PipeError::Backend("demosaic output gather failed".to_owned()))?;
            buf.resize(rows.saturating_mul(dst_len), 0.0);
            render_arms(commit, state, src, &mut buf, width, rows, rin, src_len, dst_len)?;
            let plane = output.as_mut_slice();
            for r in 0..rows {
                let from = r.saturating_mul(dst_len);
                let to = r.saturating_mul(dst_stride);
                let (Some(piece), Some(slot)) = (
                    buf.get(from..from.saturating_add(dst_len)),
                    plane.get_mut(to..to.saturating_add(dst_len)),
                ) else {
                    return Err(PipeError::RoiMismatch(
                        "demosaic output scatter overruns its plane".to_owned(),
                    ));
                };
                slot.copy_from_slice(piece);
            }
        }
        // Upstream writes no `dsc` on these arms; state passes through.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        Arm, CfaColor, CfaPattern, ColorSpace, DemosaicCommit, ImageInfo, ModuleGroup, PipeError,
        PipeKind, PipeState, PixelFormat, Plane, PlaneMut, RenderNotice, Roi, RoiCtx, create,
    };
    use lightamer_iop_traits::RawFacts;
    use serde_json::{Map, Value, json};

    fn bayer_raw() -> RawFacts {
        RawFacts {
            black: [0, 0, 0, 0],
            white: 16383,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([CfaColor::Red, CfaColor::Green, CfaColor::Green, CfaColor::Blue]),
            crop_x: 0,
            crop_y: 0,
            p_width: 64,
            p_height: 64,
            uncropped_width: 64,
            uncropped_height: 64,
            linear_response_limit: 1.0,
            iso: 100.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        }
    }

    fn bayer_image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(bayer_raw())
    }

    fn int_cell(value: i64) -> Value {
        json!({"type": "int", "value": value})
    }

    fn float_cell(value: f64) -> Value {
        json!({"type": "float", "value": value})
    }

    fn bool_cell(value: bool) -> Value {
        json!({"type": "bool", "value": value})
    }

    fn commit_with(
        pairs: &[(&str, Value)],
        image: &ImageInfo,
        kind: PipeKind,
    ) -> Result<super::CommitData, PipeError> {
        let module = create();
        let mut params = Map::new();
        for (name, value) in pairs {
            params.insert((*name).to_owned(), value.clone());
        }
        let mut state = PipeState::from_image(image);
        module.commit(&params, image, &mut state, kind)
    }

    fn arm_of(data: &super::CommitData) -> Arm {
        data.downcast_ref::<DemosaicCommit>().expect("own commit").arm
    }

    #[test]
    fn descriptor_matches_upstream_metadata() {
        let module = create();
        assert_eq!(module.id(), "demosaic");
        let desc = module.desc();
        assert_eq!(desc.group, Some(ModuleGroup::Base));
        assert_eq!(desc.params.fields.expect("fields").len(), 15);
        assert_eq!(module.colorspaces(), (ColorSpace::Raw, ColorSpace::Rgb));
        assert_eq!(
            module.output_format(PixelFormat::MonoF32),
            PixelFormat::RgbaF32Premul
        );
        assert_eq!(
            module.output_format(PixelFormat::RgbaF32Premul),
            PixelFormat::RgbaF32Premul
        );
    }

    #[test]
    fn default_params_resolve_rcd_on_bayer() {
        let image = bayer_image();
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        assert_eq!(arm_of(&data), Arm::Rcd);
        let module = create();
        assert_eq!(module.notices(&data), Vec::new());
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let req = module.tiling(&data, &roi, &roi);
        assert_eq!((req.overlap, req.align), (10, 2));
        assert_eq!(req.factor, 5.0);
    }

    #[test]
    fn default_rcd_on_xtrans_falls_back_with_a_notice() {
        let mut raw = bayer_raw();
        raw.cfa = CfaPattern::XTrans([CfaColor::Green; 36]);
        let image = ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(raw);
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        assert_eq!(arm_of(&data), Arm::PassMono);
        let module = create();
        assert_eq!(
            module.notices(&data),
            vec![RenderNotice::XTransDemosaicFallback {
                requested: 5,
                applied: 3
            }]
        );
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let req = module.tiling(&data, &roi, &roi);
        assert_eq!((req.overlap, req.align), (0, 6));
    }

    #[test]
    fn untranscribed_methods_refuse_typed() {
        let image = bayer_image();
        // PPG, AMaZE, VNG4, LMMSE, both duals, and a garbage code refuse.
        for method in [0, 1, 2, 6, 2048 | 5, 2048 | 1, 42] {
            let err = commit_with(
                &[("demosaicing_method", int_cell(method))],
                &image,
                PipeKind::Full,
            )
            .expect_err("must refuse");
            assert!(matches!(err, PipeError::Backend(_)), "{method}: {err}");
        }
        // X-Trans codes on Bayer substitute to RCD verbatim (upstream
        // `:1770-1771`) and run silently.
        for method in [1024, 1025, 1026, 1028] {
            let data = commit_with(
                &[("demosaicing_method", int_cell(method))],
                &image,
                PipeKind::Full,
            )
            .expect("substitution runs");
            assert_eq!(arm_of(&data), Arm::Rcd);
        }
        // Explicit X-Trans methods on X-Trans refuse (only the default-RCD
        // substitution falls back); Bayer passthrough codes on X-Trans
        // refuse too (upstream substitutes them to Markesteijn, which is
        // exactly what we cannot run).
        let mut raw = bayer_raw();
        raw.cfa = CfaPattern::XTrans([CfaColor::Green; 36]);
        let xtrans = ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(raw);
        for method in [1024, 1025, 1026, 1028, 3, 4] {
            let err = commit_with(
                &[("demosaicing_method", int_cell(method))],
                &xtrans,
                PipeKind::Full,
            )
            .expect_err("must refuse");
            assert!(matches!(err, PipeError::Backend(_)), "{method}: {err}");
        }
    }

    #[test]
    fn passthrough_aliases_map_verbatim() {
        let mut raw = bayer_raw();
        raw.cfa = CfaPattern::XTrans([CfaColor::Green; 36]);
        let xtrans = ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(raw);
        for (code, arm) in [(1027, Arm::PassMono), (1029, Arm::PassColor)] {
            let data =
                commit_with(&[("demosaicing_method", int_cell(code))], &xtrans, PipeKind::Full)
                    .expect("commit");
            assert_eq!(arm_of(&data), arm);
            assert_eq!(create().notices(&data), Vec::new());
        }
    }

    #[test]
    fn capture_enabled_refuses_unless_preview_or_passthrough() {
        let image = bayer_image();
        let err = commit_with(&[("cs_enabled", bool_cell(true))], &image, PipeKind::Full)
            .expect_err("must refuse");
        assert!(matches!(err, PipeError::Backend(_)));
        // Preview rushes past capture like upstream's `run_fast`.
        commit_with(&[("cs_enabled", bool_cell(true))], &image, PipeKind::Preview).expect("commit");
        // Passthrough never runs capture upstream either.
        commit_with(
            &[
                ("cs_enabled", bool_cell(true)),
                ("demosaicing_method", int_cell(3)),
            ],
            &image,
            PipeKind::Full,
        )
        .expect("commit");
    }

    #[test]
    fn four_bayer_and_non_raw_refuse() {
        let mut raw = bayer_raw();
        raw.four_bayer = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(raw);
        assert!(matches!(
            commit_with(&[], &image, PipeKind::Full),
            Err(PipeError::Backend(_))
        ));
        let plain = ImageInfo::new(64, 64, ColorSpace::Rgb);
        assert!(matches!(
            commit_with(&[], &plain, PipeKind::Full),
            Err(PipeError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn mono_arm_needs_true_monochrome() {
        let mut raw = bayer_raw();
        raw.s_raw = true;
        raw.monochrome = true;
        raw.cfa = CfaPattern::None;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(PixelFormat::MonoF32)
            .with_raw(raw);
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        assert_eq!(arm_of(&data), Arm::Mono);
        // Forced MONO on a plain mosaic refuses: upstream would mis-copy.
        let bayer = bayer_image();
        assert!(matches!(
            commit_with(&[("demosaicing_method", int_cell(7))], &bayer, PipeKind::Full),
            Err(PipeError::Backend(_))
        ));
    }

    #[test]
    fn green_eq_clamps_and_gates() {
        let image = bayer_image();
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let module = create();
        // Crazy values clamp to off (factor stays 5).
        let data =
            commit_with(&[("green_eq", int_cell(99))], &image, PipeKind::Full).expect("commit");
        assert_eq!(module.tiling(&data, &roi, &roi).factor, 5.0);
        // Local and full add the green buffer; both adds the transient too.
        for (eq, factor) in [(1, 6.0), (2, 6.0), (3, 7.0)] {
            let data =
                commit_with(&[("green_eq", int_cell(eq))], &image, PipeKind::Full).expect("commit");
            assert_eq!(module.tiling(&data, &roi, &roi).factor, factor);
        }
        // Preview rushes past greens.
        let data = commit_with(&[("green_eq", int_cell(2))], &image, PipeKind::Preview)
            .expect("commit");
        assert_eq!(module.tiling(&data, &roi, &roi).factor, 5.0);
    }

    #[test]
    fn roi_pair_is_identity_out_and_verbatim_in() {
        let module = create();
        let image = bayer_image();
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        let rin = Roi::new(4, 6, 64, 64, 1.0);
        assert_eq!(module.roi_out(&data, rin), rin);
        let back = module.roi_in(&data, Roi::new(4, 6, 64, 64, 1.0), RoiCtx::new(rin, rin));
        assert_eq!((back.x, back.y, back.width, back.height, back.scale), (4, 6, 64, 64, 1.0));
        let tiny = module.roi_in(&data, Roi::new(0, 0, 4, 4, 1.0), RoiCtx::new(rin, rin));
        assert_eq!((tiny.width, tiny.height, tiny.scale), (8, 8, 1.0));
    }

    #[test]
    fn tiny_tiles_refuse_on_rcd_and_run_on_passthrough() {
        let module = create();
        let image = bayer_image();
        let tiny = Roi::new(0, 0, 8, 8, 1.0);
        let input = Plane::from_slice_channels(&[0.5f32; 64], 8, 8, 8, 1).expect("plane");
        let mut out = vec![0.0f32; 8 * 8 * 4];
        let mut output = PlaneMut::from_slice_channels(&mut out, 8, 8, 32, 4).expect("plane");
        let mut state = PipeState::from_image(&image);
        let rcd = commit_with(&[], &image, PipeKind::Full).expect("commit");
        let err = module
            .process(&rcd, &input, &mut output, tiny, tiny, &mut state)
            .expect_err("must refuse");
        assert!(matches!(err, PipeError::Backend(_)));
        let pass = commit_with(&[("demosaicing_method", int_cell(3))], &image, PipeKind::Full)
            .expect("commit");
        module
            .process(&pass, &input, &mut output, tiny, tiny, &mut state)
            .expect("passthrough runs");
        assert!(out.iter().step_by(4).all(|v| v.to_bits() == 0.5f32.to_bits()));
    }

    #[test]
    fn process_rejects_off_scale_and_wrong_channels() {
        let module = create();
        let image = bayer_image();
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        let input = Plane::from_slice_channels(&[0.5f32; 64 * 64], 64, 64, 64, 1).expect("plane");
        let mut out = vec![0.0f32; 64 * 64 * 4];
        let mut output =
            PlaneMut::from_slice_channels(&mut out, 64, 64, 256, 4).expect("plane");
        let mut state = PipeState::from_image(&image);
        let ok = Roi::new(0, 0, 64, 64, 1.0);
        let scaled = Roi::new(0, 0, 64, 64, 0.5);
        assert!(matches!(
            module.process(&data, &input, &mut output, scaled, ok, &mut state),
            Err(PipeError::RoiMismatch(_))
        ));
        let wide_buf = vec![0.5f32; 64 * 64 * 4];
        let wide = Plane::from_slice_channels(&wide_buf, 64, 64, 256, 4).expect("plane");
        assert!(matches!(
            module.process(&data, &wide, &mut output, ok, ok, &mut state),
            Err(PipeError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn rcd_smoke_renders_finite_with_zero_alpha() {
        let module = create();
        let image = bayer_image();
        let data = commit_with(&[], &image, PipeKind::Full).expect("commit");
        let input: Vec<f32> = (0..64 * 64)
            .map(|i| f32::from(u8::try_from(i % 251).unwrap_or(0)) / 1024.0)
            .collect();
        let plane = Plane::from_slice_channels(&input, 64, 64, 64, 1).expect("plane");
        let mut out = vec![0.0f32; 64 * 64 * 4];
        let mut output =
            PlaneMut::from_slice_channels(&mut out, 64, 64, 256, 4).expect("plane");
        let mut state = PipeState::from_image(&image);
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        module
            .process(&data, &plane, &mut output, roi, roi, &mut state)
            .expect("process");
        assert!(out.iter().all(|v| v.is_finite()));
        assert!(out.iter().skip(3).step_by(4).all(|v| *v == 0.0));
        assert!(out.iter().any(|v| *v != 0.0));
    }

    #[test]
    fn invalid_params_refuse() {
        let image = bayer_image();
        // Out-of-domain float, mistyped cell, out-of-range int.
        assert!(matches!(
            commit_with(&[("median_thrs", float_cell(2.0))], &image, PipeKind::Full),
            Err(PipeError::InvalidParams(_))
        ));
        assert!(matches!(
            commit_with(&[("cs_enabled", int_cell(1))], &image, PipeKind::Full),
            Err(PipeError::InvalidParams(_))
        ));
        assert!(matches!(
            commit_with(&[("cs_iter", int_cell(0))], &image, PipeKind::Full),
            Err(PipeError::InvalidParams(_))
        ));
    }

    #[test]
    fn defaults_enable_bayer_raw_with_empty_params() {
        let module = create();
        let defaults = module.image_defaults(&bayer_image(), true, PipeKind::Full);
        assert!(defaults.enabled);
        assert!(defaults.params.is_empty());
    }

    #[test]
    fn defaults_stay_off_for_raster() {
        let module = create();
        let raster = ImageInfo::new(64, 64, ColorSpace::Rgb);
        let defaults = module.image_defaults(&raster, true, PipeKind::Full);
        assert!(!defaults.enabled);
        assert!(defaults.params.is_empty());
    }

    #[test]
    fn defaults_pin_the_monochrome_methods() {
        let module = create();
        let mut facts = bayer_raw();
        facts.s_raw = true;
        facts.monochrome = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        let defaults = module.image_defaults(&image, true, PipeKind::Full);
        assert!(defaults.enabled);
        assert_eq!(
            defaults.params.get("demosaicing_method"),
            Some(&json!({"type": "int", "value": super::METHOD_MONO}))
        );
        let mut facts = bayer_raw();
        facts.monochrome_bayer = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        let defaults = module.image_defaults(&image, true, PipeKind::Full);
        assert!(defaults.enabled);
        assert_eq!(
            defaults.params.get("demosaicing_method"),
            Some(&json!({"type": "int", "value": super::METHOD_PASSTHROUGH_MONO}))
        );
    }

    #[test]
    fn defaults_enable_non_monochrome_sraw_by_presence() {
        // Presence is this pipe's RAW bit, so a non-monochrome small-RAW
        // reads enabled with no method cell (RCD fallback); upstream keys
        // off the RAW flag and would read disabled. Known synthetic-domain
        // divergence: production never sets `s_raw` (`fill_facts`).
        let module = create();
        let mut facts = bayer_raw();
        facts.s_raw = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        let defaults = module.image_defaults(&image, true, PipeKind::Full);
        assert!(defaults.enabled);
        assert!(defaults.params.is_empty());
    }

}
