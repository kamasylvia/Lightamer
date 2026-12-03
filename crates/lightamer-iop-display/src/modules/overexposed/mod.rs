// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/overexposed.c @ 0217b5f1d5
// (Copyright (C) 2010-2024 darktable developers). Modified for Lightamer:
// 2026-12-03 transcribed to Rust (flags, the RGB colorspace declaration,
// the Full-pipe enable gate, the CPU `process` clipping arms, the tiling
// callback, and the indicator colors; the OpenCL path, the mask-display
// alpha copy, and the GUI are not transcribed — see the module docs).
//! `overexposed`: the clipping indicator overlay.
//!
//! Upstream anchors (`src/iop/overexposed.c` @ `0217b5f1d5`): the indicator
//! table `:42-54`, `_indicator_colors` `:56-64`, `default_group` `:81-84`,
//! `flags()` `:86-89`, `process` `:115-307`, the tiling callback `:382-393`,
//! `commit_params` `:413-417`. Pixels first convert from the pipe's current
//! (output) profile to the scope (histogram) profile, then one of four
//! clipping modes (`gamut`/`anyrgb`/`luminance`/`saturation`) repaints
//! out-of-range pixels with the scheme's indicator pair.
//!
//! Three documented deviations: (1) upstream reads its settings from
//! `dev->overexposed` (GTK-owned); here they arrive as ordinary params,
//! driven by the engine's `display.set` instead of the photo history —
//! `mode`/`colorscheme`/`lower`/`upper` mirror the `darkroom/ui/overexposed/*`
//! keys, `scope_profile` names the histogram profile (default sRGB, the
//! registry default at `colorspaces.c:1562`), and `enabled` is the switch.
//! (2) The indicator pair converts sRGB → output: upstream converts the
//! window-device values to the output encoding, and this pipe has no window
//! device, so the device end pins to sRGB (identity for sRGB output).
//! (3) The denormal flush (`dt_mm_enable_flush_zero`) has no counterpart:
//! setting the CPU flush flag is process-global state a library must not
//! touch, so denormal-adjacent pixels may differ from upstream there.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation
)]
// Params narrow to the f32 C fields and the per-pixel loops index
// constant-bounded lanes; every site mirrors a C assignment.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_color::profile::{
    BuiltinProfile, Intent, LUT_SAMPLES, Profile, ProfileInfo, builtin_profile, profile_info,
};
use lightamer_color::transform::{RgbConverter, RgbProfileKey, rgb_luminance};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, TilingReq, WorkProfile,
};
use serde_json::{Map, Value};

/// Settings: the `dev->overexposed` fields as engine-driven params. `mode`
/// defaults to `gamut` (`darktableconfig.xml.in` carries no `overexposed/mode`
/// key, so the missing-key read yields 0 = `DT_CLIPPING_PREVIEW_GAMUT`);
/// `colorscheme` defaults to `redblue` (`:2772`); `lower`/`upper` to
/// `-12.69`/`99.99` (`:2777-2786`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "mode",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "colorscheme",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "lower",
        ty: ParamType::Float,
    },
    ParamField {
        name: "upper",
        ty: ParamType::Float,
    },
    ParamField {
        name: "scope_profile",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "enabled",
        ty: ParamType::Bool,
    },
];

/// Module descriptor: `BASIC | TECHNICAL` → Base (first tab wins);
/// `ALLOW_TILING | HIDDEN | ONE_INSTANCE | NO_HISTORY_STACK` → our
/// vocabulary plus `DISPLAY_ASSIST` (engine-driven, never history);
/// `ONE_INSTANCE` rides the map key (one entry per module id); RGB on
/// both sides (`overexposed.c:81-96`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "overexposed",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 73.0,
            tie: 91,
        },
        jpg: OrderKey {
            priority: 73.0,
            tie: 91,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(
        ModuleFlags::TILING
            .union(ModuleFlags::HIDDEN)
            .union(ModuleFlags::NO_HISTORY_STACK)
            .union(ModuleFlags::DISPLAY_ASSIST),
    ),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Rgb,
        input: ColorSpace::Rgb,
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
    Arc::new(OverexposedModule)
}

/// The overexposed module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct OverexposedModule;

/// Clipping mode (`dt_clipping_preview_mode_t`, `develop.h:92-98`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClipMode {
    Gamut,
    AnyRgb,
    Luminance,
    Saturation,
}

/// Indicator pairs (`dt_iop_overexposed_colors`, `overexposed.c:42-54`):
/// `[upper_color, lower_color]` per scheme.
const INDICATORS: [[[f32; 4]; 2]; 3] = [
    [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]],
    [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
    [[0.371, 0.434, 0.934, 1.0], [0.512, 0.934, 0.371, 1.0]],
];

/// Live commit product: the current→scope converter, the scope profile's
/// matrix half (luminance modes), and the converted indicator pair. Only an
/// active commit carries one; inactive commits copy through untouched.
struct OverexposedLive {
    converter: RgbConverter,
    scope: ProfileInfo,
    upper_color: [f32; 4],
    lower_color: [f32; 4],
}

/// Sealed commit product: the gate, the thresholds, and the live data.
struct OverexposedCommit {
    active: bool,
    mode: ClipMode,
    lower: f32,
    upper: f32,
    live: Option<Box<OverexposedLive>>,
}

impl std::fmt::Debug for OverexposedCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverexposedCommit")
            .field("active", &self.active)
            .field("mode", &self.mode)
            .field("lower", &self.lower)
            .field("upper", &self.upper)
            .field("live", &self.live.is_some())
            .finish()
    }
}

/// Reads an optional `{"type": "enum", "value": "<name>"}` cell: strict shape
/// when present, [`None`] when absent.
fn opt_enum(params: &Map<String, Value>, name: &str) -> Result<Option<String>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let obj = cell.as_object().ok_or_else(|| {
        PipeError::InvalidParams(format!("overexposed '{name}' wants {{\"type\": ...}}"))
    })?;
    let tag = obj.get("type").and_then(Value::as_str).unwrap_or("?");
    if tag != "enum" {
        return Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants enum, found {tag}"
        )));
    }
    match obj.get("value").and_then(Value::as_str) {
        Some(value) => Ok(Some(value.to_owned())),
        None => Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants a string value"
        ))),
    }
}

/// Reads an optional `{"type": "float", "value": <number>}` cell.
fn opt_float(params: &Map<String, Value>, name: &str) -> Result<Option<f64>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let obj = cell.as_object().ok_or_else(|| {
        PipeError::InvalidParams(format!("overexposed '{name}' wants {{\"type\": ...}}"))
    })?;
    let tag = obj.get("type").and_then(Value::as_str).unwrap_or("?");
    if tag != "float" {
        return Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants float, found {tag}"
        )));
    }
    match obj.get("value").and_then(Value::as_f64) {
        Some(value) => Ok(Some(value)),
        None => Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants a numeric value"
        ))),
    }
}

/// Reads an optional `{"type": "bool", "value": <bool>}` cell.
fn opt_bool(params: &Map<String, Value>, name: &str) -> Result<Option<bool>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let obj = cell.as_object().ok_or_else(|| {
        PipeError::InvalidParams(format!("overexposed '{name}' wants {{\"type\": ...}}"))
    })?;
    let tag = obj.get("type").and_then(Value::as_str).unwrap_or("?");
    if tag != "bool" {
        return Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants bool, found {tag}"
        )));
    }
    match obj.get("value").and_then(Value::as_bool) {
        Some(value) => Ok(Some(value)),
        None => Err(PipeError::InvalidParams(format!(
            "overexposed '{name}' wants a boolean value"
        ))),
    }
}

/// Scope profile names to built-in profiles (`dt_colorspaces_color_profile_type_t`
/// values in parentheses): the histogram profile vocabulary.
fn scope_profile(name: &str) -> Option<(BuiltinProfile, i32)> {
    match name {
        "srgb" => Some((BuiltinProfile::Srgb, 1)),
        "adobergb" => Some((BuiltinProfile::AdobeRgb, 2)),
        "linear_rec709" => Some((BuiltinProfile::LinearRec709, 3)),
        "linear_rec2020" => Some((BuiltinProfile::LinearRec2020, 4)),
        "rec709" => Some((BuiltinProfile::Rec709, 20)),
        "prophoto" => Some((BuiltinProfile::ProPhotoRgb, 21)),
        "display_p3" => Some((BuiltinProfile::DisplayP3, 26)),
        _ => None,
    }
}

/// Resolves the pipe's current (output) profile to a key plus a built
/// handle: [`None`](WorkProfile::None) (no colorout ran, or its Lab/leave-out
/// leg) defaults to sRGB, and an unbuildable builtin or file falls back to
/// sRGB like colorout's substitution.
fn resolve_current(published: &WorkProfile) -> Result<(RgbProfileKey, Profile), PipeError> {
    let srgb = || {
        builtin_profile(BuiltinProfile::Srgb)
            .map(|profile| (RgbProfileKey::Builtin(1), profile))
            .ok_or_else(|| PipeError::Backend("overexposed: sRGB profile refused".to_owned()))
    };
    match published {
        WorkProfile::None => srgb(),
        WorkProfile::Builtin(kind) => {
            if let Some(builtin) = BuiltinProfile::from_dt_type(*kind)
                && let Some(profile) = builtin_profile(builtin)
            {
                return Ok((RgbProfileKey::Builtin(*kind), profile));
            }
            srgb()
        }
        WorkProfile::File(path) => {
            if !path.is_empty()
                && let Ok(profile) = Profile::new_file(path.as_ref() as &str)
            {
                return Ok((RgbProfileKey::File(path.to_string()), profile));
            }
            srgb()
        }
    }
}

/// Checked process geometry: 4 lanes, planes covering their rois.
struct ProcessDims {
    rows: usize,
    width: usize,
}

fn process_dims(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    // `dt_iop_have_required_input_format(4, ...)` plus the equal-shape
    // check: this module declares no roi hooks, so tiled runs hand it
    // equal input/output tiles.
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "overexposed needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "overexposed needs equal shapes and origins, got {rin:?} in and {rout:?} out"
        )));
    }
    let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("overexposed height {} overflows", rout.height))
    })?;
    let width = usize::try_from(rout.width.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("overexposed width {} overflows", rout.width))
    })?;
    let row_len = width
        .checked_mul(4)
        .ok_or_else(|| PipeError::RoiMismatch("overexposed row overflows".to_owned()))?;
    let fits = |stride: usize, len: usize| -> bool {
        row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(input.stride(), input.as_slice().len())
        || !fits(output.stride(), output.as_mut_slice().len())
    {
        return Err(PipeError::RoiMismatch(
            "overexposed tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims { rows, width })
}

/// Copies `rows` tight rows out of a possibly strided plane.
fn gather(src: &[f32], stride: usize, width: usize, rows: usize) -> Vec<f32> {
    let row_len = width * 4;
    let mut out = vec![0.0f32; rows * row_len];
    for (r, row) in out.chunks_mut(row_len).enumerate().take(rows) {
        row.copy_from_slice(&src[r * stride..r * stride + row_len]);
    }
    out
}

/// Scatters tight rows into a possibly strided plane.
fn scatter(dst: &mut [f32], stride: usize, src: &[f32], width: usize, rows: usize) {
    let row_len = width * 4;
    for (r, row) in src.chunks(row_len).enumerate().take(rows) {
        dst[r * stride..r * stride + row_len].copy_from_slice(row);
    }
}

/// Per-channel saturation (`overexposed.c:206-213`): the relative distance
/// from luminance over the same denominator.
fn saturation(tmp: &[f32; 4], luminance: f32) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let diff = tmp[c] - luminance;
        out[c] = (diff * diff / (luminance * luminance + tmp[c] * tmp[c])).sqrt();
    }
    out
}

/// Whether any RGB lane reaches `upper`.
fn any_over(tmp: &[f32; 4], upper: f32) -> bool {
    tmp[0] >= upper || tmp[1] >= upper || tmp[2] >= upper
}

/// Whether every RGB lane sits at or under `lower`.
fn all_under(tmp: &[f32; 4], lower: f32) -> bool {
    tmp[0] <= lower && tmp[1] <= lower && tmp[2] <= lower
}

impl IopModule for OverexposedModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &ImageInfo,
        state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let mode = match opt_enum(params, "mode")?.as_deref().unwrap_or("gamut") {
            "gamut" => ClipMode::Gamut,
            "anyrgb" => ClipMode::AnyRgb,
            "luminance" => ClipMode::Luminance,
            "saturation" => ClipMode::Saturation,
            other => {
                return Err(PipeError::InvalidParams(format!(
                    "overexposed 'mode' wants gamut|anyrgb|luminance|saturation, found {other}"
                )));
            }
        };
        let scheme = match opt_enum(params, "colorscheme")?
            .as_deref()
            .unwrap_or("redblue")
        {
            "blackwhite" => 0,
            "redblue" => 1,
            "purplegreen" => 2,
            other => {
                return Err(PipeError::InvalidParams(format!(
                    "overexposed 'colorscheme' wants blackwhite|redblue|purplegreen, found {other}"
                )));
            }
        };
        let lower_ev = opt_float(params, "lower")?.unwrap_or(-12.69) as f32;
        let upper_pc = opt_float(params, "upper")?.unwrap_or(99.99) as f32;
        if !lower_ev.is_finite() || !upper_pc.is_finite() {
            return Err(PipeError::InvalidParams(
                "overexposed 'lower'/'upper' want finite numbers".to_owned(),
            ));
        }
        let scope_name = opt_enum(params, "scope_profile")?.unwrap_or_else(|| "srgb".to_owned());
        let Some((scope_builtin, scope_type)) = scope_profile(&scope_name) else {
            return Err(PipeError::InvalidParams(format!(
                "overexposed 'scope_profile' wants srgb|adobergb|linear_rec709|linear_rec2020|rec709|prophoto|display_p3, found {scope_name}"
            )));
        };
        let enabled = opt_bool(params, "enabled")?.unwrap_or(true);
        // `commit_params` (`overexposed.c:413-417`): the switch, the Full
        // pipe, and (upstream only) an attached GUI. Other pipes and a
        // cleared switch render the inactive copy-through.
        let active = enabled && kind == PipeKind::Full;
        // Thresholds in the C evaluation order (`overexposed.c:134-135`).
        let lower = lower_ev.min(-4.0).exp2();
        let upper = upper_pc / 100.0;
        if !active {
            // Profiles stay unresolved: an inactive instance neither fails
            // on exotic outputs nor pays for converters it never runs.
            return Ok(Arc::new(OverexposedCommit {
                active: false,
                mode,
                lower,
                upper,
                live: None,
            }));
        }
        let (current_key, current) = resolve_current(&state.output_profile)?;
        let scope_key = RgbProfileKey::Builtin(scope_type);
        let scope_handle = builtin_profile(scope_builtin).ok_or_else(|| {
            PipeError::Backend(format!("overexposed: scope profile '{scope_name}' refused"))
        })?;
        let converter = RgbConverter::new(
            &current_key,
            &current,
            &scope_key,
            &scope_handle,
            LUT_SAMPLES,
            Intent::RelativeColorimetric,
        )
        .map_err(|err| PipeError::Backend(format!("overexposed: {err}")))?;
        let scope = profile_info(&scope_handle, LUT_SAMPLES).ok_or_else(|| {
            PipeError::Backend(format!(
                "overexposed: scope profile '{scope_name}' has no matrix"
            ))
        })?;
        // `_indicator_colors` (`overexposed.c:56-64`): the scheme pair,
        // authored as sRGB device values, converted to the output.
        // Indicator alpha stays 1.0 on both sides (COPY_ALPHA over 1.0
        // sources; marked pixels take the full indicator quad).
        let srgb = builtin_profile(BuiltinProfile::Srgb)
            .ok_or_else(|| PipeError::Backend("overexposed: sRGB profile refused".to_owned()))?;
        let indicator_converter = RgbConverter::new(
            &RgbProfileKey::Builtin(1),
            &srgb,
            &current_key,
            &current,
            LUT_SAMPLES,
            Intent::RelativeColorimetric,
        )
        .map_err(|err| PipeError::Backend(format!("overexposed: {err}")))?;
        let pair = INDICATORS[scheme];
        let src = [
            pair[0][0], pair[0][1], pair[0][2], pair[0][3], pair[1][0], pair[1][1], pair[1][2],
            pair[1][3],
        ];
        let mut flat = [0.0f32; 8];
        indicator_converter.convert(&src, &mut flat, 2);
        Ok(Arc::new(OverexposedCommit {
            active: true,
            mode,
            lower,
            upper,
            live: Some(Box::new(OverexposedLive {
                converter,
                scope,
                upper_color: [flat[0], flat[1], flat[2], flat[3]],
                lower_color: [flat[4], flat[5], flat[6], flat[7]],
            })),
        }))
    }

    fn tiling(&self, _data: &CommitData, _rin: &Roi, _rout: &Roi) -> TilingReq {
        // `tiling_callback` (`overexposed.c:382-393`): in + out + temp.
        TilingReq {
            factor: 3.0,
            maxbuf: 1.0,
            overhead: 0,
            overlap: 0,
            align: 1,
        }
    }

    #[expect(clippy::too_many_lines)] // one transcription of the four C clipping arms; splitting would scatter the per-mode match
    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<OverexposedCommit>() else {
            return Err(PipeError::Backend(
                "overexposed opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(input, output, rin, rout)?;
        if !commit.active {
            let row_len = dims.width * 4;
            let src = input.as_slice();
            let src_stride = input.stride();
            let dst_stride = output.stride();
            let dst = output.as_mut_slice();
            for r in 0..dims.rows {
                dst[r * dst_stride..r * dst_stride + row_len]
                    .copy_from_slice(&src[r * src_stride..r * src_stride + row_len]);
            }
            return Ok(());
        }
        let Some(live) = commit.live.as_deref() else {
            return Err(PipeError::Backend(
                "overexposed active commit holds no live data".to_owned(),
            ));
        };
        let tight_in = gather(input.as_slice(), input.stride(), dims.width, dims.rows);
        let mut tmp = vec![0.0f32; tight_in.len()];
        live.converter.convert(&tight_in, &mut tmp, dims.width);
        let mut tight_out = vec![0.0f32; tight_in.len()];
        let mode = commit.mode;
        let lower = commit.lower;
        let upper = commit.upper;
        let scope = &live.scope;
        let upper_color = live.upper_color;
        let lower_color = live.lower_color;
        // `process` (`overexposed.c:165-298`): one arm per clipping mode,
        // rows in parallel; unmarked pixels copy the input, not the
        // converted scratch.
        tight_out
            .par_chunks_mut(dims.width * 4)
            .zip(tmp.par_chunks(dims.width * 4))
            .zip(tight_in.par_chunks(dims.width * 4))
            .for_each(|((out_row, tmp_row), in_row)| {
                let out_pixels = out_row.as_chunks_mut::<4>().0;
                let tmp_pixels = tmp_row.as_chunks::<4>().0;
                let in_pixels = in_row.as_chunks::<4>().0;
                for ((out, tmp), input) in out_pixels.iter_mut().zip(tmp_pixels).zip(in_pixels) {
                    let marked: Option<[f32; 4]> = match mode {
                        ClipMode::AnyRgb => {
                            if any_over(tmp, upper) {
                                Some(upper_color)
                            } else if all_under(tmp, lower) {
                                Some(lower_color)
                            } else {
                                None
                            }
                        }
                        ClipMode::Gamut => {
                            let luminance = rgb_luminance(*tmp, scope);
                            if luminance >= upper {
                                Some(upper_color)
                            } else if luminance <= lower {
                                Some(lower_color)
                            } else {
                                let sat = saturation(tmp, luminance);
                                if sat[0] > upper
                                    || sat[1] > upper
                                    || sat[2] > upper
                                    || any_over(tmp, upper)
                                {
                                    Some(upper_color)
                                } else if all_under(tmp, lower) {
                                    Some(lower_color)
                                } else {
                                    None
                                }
                            }
                        }
                        ClipMode::Luminance => {
                            let luminance = rgb_luminance(*tmp, scope);
                            if luminance >= upper {
                                Some(upper_color)
                            } else if luminance <= lower {
                                Some(lower_color)
                            } else {
                                None
                            }
                        }
                        ClipMode::Saturation => {
                            let luminance = rgb_luminance(*tmp, scope);
                            if luminance < upper && luminance > lower {
                                let sat = saturation(tmp, luminance);
                                if sat[0] > upper
                                    || sat[1] > upper
                                    || sat[2] > upper
                                    || any_over(tmp, upper)
                                {
                                    Some(upper_color)
                                } else if all_under(tmp, lower) {
                                    Some(lower_color)
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        }
                    };
                    *out = marked.unwrap_or(*input);
                }
            });
        let out_stride = output.stride();
        scatter(
            output.as_mut_slice(),
            out_stride,
            &tight_out,
            dims.width,
            dims.rows,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    // Test-only narrowing: tile sizes are single digits.
    use serde_json::json;

    use super::{
        DESC, FIELDS, ImageInfo, IopModule, Map, ModuleFlags, ModuleGroup, OverexposedModule,
        PipeKind, PipeState, Plane, PlaneMut, Roi, Value, create,
    };
    use lightamer_iop_traits::ColorSpace;

    fn image() -> ImageInfo {
        ImageInfo::new(8, 8, ColorSpace::Rgb)
    }

    fn params(value: &serde_json::Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn commit(
        value: &serde_json::Value,
        kind: PipeKind,
    ) -> Result<super::CommitData, super::PipeError> {
        let module = OverexposedModule;
        let image = image();
        let mut state = PipeState::from_image(&image);
        module.commit(&params(value), &image, &mut state, kind)
    }

    fn run(data: &super::CommitData, input: &[f32], width: usize, height: usize) -> Vec<f32> {
        let module = OverexposedModule;
        let plane_in = Plane::from_slice_channels(input, width as u32, height as u32, width * 4, 4)
            .expect("plane");
        let mut buf = vec![0.0f32; input.len()];
        let mut plane_out =
            PlaneMut::from_slice_channels(&mut buf, width as u32, height as u32, width * 4, 4)
                .expect("plane");
        let roi = Roi::new(0, 0, width as i32, height as i32, 1.0);
        let mut state = PipeState::from_image(&image());
        module
            .process(data, &plane_in, &mut plane_out, roi, roi, &mut state)
            .expect("process");
        buf
    }

    #[test]
    fn descriptor_carries_group_flags_and_params() {
        assert_eq!(DESC.id, "overexposed");
        assert_eq!(DESC.group, Some(ModuleGroup::Base));
        let flags = DESC.flags.expect("flags");
        assert!(flags.contains(ModuleFlags::TILING));
        assert!(flags.contains(ModuleFlags::HIDDEN));
        assert!(flags.contains(ModuleFlags::NO_HISTORY_STACK));
        assert!(flags.contains(ModuleFlags::DISPLAY_ASSIST));
        let names: Vec<_> = FIELDS.iter().map(|f| f.name).collect();
        assert_eq!(
            names,
            [
                "mode",
                "colorscheme",
                "lower",
                "upper",
                "scope_profile",
                "enabled"
            ]
        );
        assert_eq!(create().desc().id, "overexposed");
    }

    #[test]
    fn only_full_kind_activates() {
        let dim = json!({
            "mode": {"type": "enum", "value": "anyrgb"},
            "upper": {"type": "float", "value": 90.0},
        });
        // One bright pixel: marked on Full, copied elsewhere.
        let input = vec![0.95f32, 0.5, 0.5, 1.0];
        let full = commit(&dim, PipeKind::Full).expect("commit");
        assert_eq!(&run(&full, &input, 1, 1), &[1.0, 0.0, 0.0, 1.0]);
        for kind in [PipeKind::Export, PipeKind::Preview, PipeKind::Thumbnail] {
            let data = commit(&dim, kind).expect("commit");
            assert_eq!(run(&data, &input, 1, 1), input);
        }
        let off = commit(
            &json!({"enabled": {"type": "bool", "value": false}}),
            PipeKind::Full,
        )
        .expect("commit");
        assert_eq!(run(&off, &input, 1, 1), input);
    }

    #[test]
    fn anyrgb_marks_over_and_under() {
        let data = commit(
            &json!({
                "mode": {"type": "enum", "value": "anyrgb"},
                "colorscheme": {"type": "enum", "value": "redblue"},
                "lower": {"type": "float", "value": -6.0},
                "upper": {"type": "float", "value": 90.0},
            }),
            PipeKind::Full,
        )
        .expect("commit");
        // Bright, dark (all lanes under exp2(-6)), and mid gray.
        let input = vec![
            0.95, 0.5, 0.5, 1.0, //
            0.001, 0.002, 0.003, 1.0, //
            0.5, 0.5, 0.5, 1.0,
        ];
        assert_eq!(
            run(&data, &input, 3, 1),
            vec![
                1.0, 0.0, 0.0, 1.0, //
                0.0, 0.0, 1.0, 1.0, //
                0.5, 0.5, 0.5, 1.0,
            ]
        );
    }

    #[test]
    fn bad_params_are_typed_errors() {
        for value in [
            json!({"mode": {"type": "enum", "value": "nope"}}),
            json!({"colorscheme": {"type": "enum", "value": "nope"}}),
            json!({"scope_profile": {"type": "enum", "value": "nope"}}),
            json!({"mode": {"type": "float", "value": 1.0}}),
            json!({"lower": {"type": "enum", "value": "x"}}),
        ] {
            assert!(commit(&value, PipeKind::Full).is_err());
        }
    }

    #[test]
    fn tiling_matches_the_c_callback() {
        let data = commit(&json!({}), PipeKind::Full).expect("commit");
        let module = OverexposedModule;
        let roi = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let req = module.tiling(&data, &roi, &roi);
        assert_eq!(req.factor, 3.0);
        assert_eq!(req.maxbuf, 1.0);
        assert_eq!(req.overhead, 0);
        assert_eq!(req.overlap, 0);
        assert_eq!(req.align, 1);
    }
}
