// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/exposure.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-04 transcribed to Rust (manual mode, deflicker histogram +
// correction, black level, both compensation switches, commit incl. the
// linear record, per-image defaults; OpenCL, legacy params, presets, the
// color picker, and the GUI are not transcribed).
//! `exposure`: manual exposure, black level, and automatic deflicker.
//!
//! Upstream anchors (`src/iop/exposure.c` @ `0217b5f1d5`): params `:66-75`,
//! `reload_defaults` `:346-384`, `_deflicker_prepare_histogram` `:387-424`,
//! `_raw_to_ev` `:428-441`, `_compute_deflicker_correction` `:443-475`,
//! `_black_and_scale` `:480-486`, `_process_common_setup` `:488-518`,
//! `process` `:550-575`, `_get_exposure_bias` `:578-591`,
//! `_get_highlight_bias` `:593-609`, `_exposure_compensation_ev` `:615-629`,
//! `_total_adjustment_ev` `:634-638`, `commit_params` `:651-683`.
//!
//! Deflicker statistics come from the chain's full input mosaic (the
//! pre-cropped u16-valued plane), binned once per render through
//! [`IopModule::prepare_full_stats`](lightamer_iop_traits::IopModule::prepare_full_stats);
//! `process` then streams band by band. An unset result (non-RAW input,
//! refused fetch) renders the manual total, like upstream's NULL-histogram
//! path.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]
// Float cells narrow from the f64 JSON domain after the finite check;
// u64/i64 counters below 2^24 convert to f64 exactly; the black literal
// keeps upstream's exact digits (precisely −2⁻¹²).

use std::sync::{Arc, OnceLock};

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, EXPOSURE_BIAS_UNSET, ExifFacts, HistoryKeys,
    ImageDefaults, ImageInfo, IopModule, LinearPass, ModuleDesc, ModuleFlags, ModuleGroup,
    OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError, PipeKind, PipeState,
    Plane, PlaneMut, RawFacts, Roi, SharedModule, StatsNeeds, get_bool, get_float, par_map_rows,
};
use lightamer_raster::histogram::{RawHistogram, histogram_raw};
use serde_json::{Map, Value};

/// Settings: the v7 struct's seven fields (`exposure.c:66-75`). `mode` is
/// `manual`/`automatic` (the `$DESCRIPTION` strings); the floats keep
/// upstream's `$MIN`/`$MAX` domain in the panel, while `commit` only
/// requires finite values, like upstream's unclamped commit.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "mode",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "black",
        ty: ParamType::Float,
    },
    ParamField {
        name: "exposure",
        ty: ParamType::Float,
    },
    ParamField {
        name: "deflicker_percentile",
        ty: ParamType::Float,
    },
    ParamField {
        name: "deflicker_target_level",
        ty: ParamType::Float,
    },
    ParamField {
        name: "compensate_exposure_bias",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "compensate_hilite_pres",
        ty: ParamType::Bool,
    },
];

/// Module descriptor: BASIC group, `ALLOW_TILING | SUPPORTS_BLENDING`
/// (`exposure.c:137-153`), RGB on both sides, multi-instance (no
/// `ONE_INSTANCE` upstream). Orders keep the stub values (M12: match the
/// registry fixture's 21.0/25 + 28.0/26).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "exposure",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 21.0,
            tie: 25,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 26,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::TILING.union(ModuleFlags::BLEND)),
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
    Arc::new(ExposureModule)
}

/// The exposure module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct ExposureModule;

/// Upstream's `EXPOSURE_MODE_MANUAL` / `EXPOSURE_MODE_DEFLICKER`
/// (`exposure.c:49-53`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExposureMode {
    Manual,
    Deflicker,
}

/// Whole-frame deflicker result: the computed exposure that replaces the
/// manual total in `process` (`_compute_deflicker_correction`, `:443-475`).
#[derive(Debug, Clone, Copy)]
struct DeflickerStats {
    correction: f32,
}

/// Sealed commit product: the manual total (`d->params.exposure`), the
/// black parameter, the deflicker pair, the deflicker gate, and the
/// once-per-render statistics slot (set by `prepare_full_stats`).
#[derive(Debug)]
struct ExposureCommit {
    total: f32,
    black_param: f32,
    percentile: f32,
    target: f32,
    deflicker: bool,
    stats: OnceLock<DeflickerStats>,
}

/// `exposure2white(x) = exp2f(-(x))` (`exposure.c:44`).
fn exposure_to_white(exposure: f32) -> f32 {
    (-exposure).exp2()
}

/// `_black_and_scale` (`exposure.c:480-486`): the white point derived from
/// the total exposure, the black parameter clamped below it, and the scale.
fn black_and_scale(exposure: f32, black_param: f32) -> (f32, f32) {
    let white = exposure_to_white(exposure);
    let black = if black_param >= white {
        white - 0.01
    } else {
        black_param
    };
    (black, 1.0 / (white - black))
}

/// `_get_exposure_bias` (`exposure.c:578-591`): the in-camera compensation,
/// 0 when the tag is absent, clamped to ±5 EV.
fn exposure_bias(exif: &ExifFacts) -> f32 {
    let bias = exif.exposure_bias;
    if bias == EXPOSURE_BIAS_UNSET {
        0.0
    } else {
        bias.clamp(-5.0, 5.0)
    }
}

/// `_get_highlight_bias` (`exposure.c:593-609`): the withheld exposure of
/// an in-camera highlight-preservation mode, 0 unless positive, clamped to
/// −1..4 EV. The `> 0` gate excludes the unset sentinel, so the sentinel
/// check is dead and stays out.
fn highlight_bias(exif: &ExifFacts) -> f32 {
    let bias = exif.highlight_preservation;
    if bias > 0.0 { bias.clamp(-1.0, 4.0) } else { 0.0 }
}

/// `_exposure_compensation_ev` (`exposure.c:615-629`): minus the camera bias
/// (when switched on) plus the highlight bias (when switched on).
fn compensation_ev(
    exif: &ExifFacts,
    compensate_bias: bool,
    compensate_hilite: bool,
) -> f32 {
    let mut compensation = 0.0f32;
    if compensate_bias {
        compensation -= exposure_bias(exif);
    }
    if compensate_hilite {
        compensation += highlight_bias(exif);
    }
    compensation
}

/// `_raw_to_ev` (`exposure.c:428-441`): the EV of raw value `raw` between
/// the committed black and white levels.
fn raw_to_ev(raw: u32, black_level: u32, white_level: u32) -> f64 {
    let raw_max = white_level.wrapping_sub(black_level);
    let raw_val = (i64::from(raw) - i64::from(black_level)).max(1);
    -(f64::from(raw_max)).log2() + (raw_val as f64).log2()
}

/// `_compute_deflicker_correction` (`exposure.c:443-475`): the percentile
/// raw value's EV, subtracted from the target level.
fn deflicker_correction(
    percentile: f32,
    target: f32,
    histogram: &RawHistogram,
    black: u16,
    white: u16,
) -> f32 {
    let pixels = f64::from(histogram.pixels);
    let thr = (pixels * f64::from(percentile) / 100.0).clamp(0.0, pixels);
    let mut n = 0u64;
    let mut raw = 0u32;
    for (index, &count) in histogram.bins.iter().enumerate() {
        n += u64::from(count);
        if n as f64 >= thr {
            raw = index as u32;
            break;
        }
    }
    let ev = raw_to_ev(raw, u32::from(black), u32::from(white));
    (f64::from(target) - ev) as f32
}

/// Reads an optional `{"type": "enum", "value": "<name>"}` cell: strict shape
/// when present, [`None`] when absent (dither's `get_opt_enum` shape).
fn get_opt_enum(params: &Map<String, Value>, name: &str) -> Result<Option<String>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("enum") {
        return Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_str) {
        Some(value) => Ok(Some(value.to_owned())),
        None => Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        ))),
    }
}

/// Reads an optional tagged float: strict shape when present, `default`
/// when absent. Non-finite values refuse, like gamma's `opt_float`.
fn opt_float(params: &Map<String, Value>, name: &str, default: f32) -> Result<f32, PipeError> {
    if params.get(name).is_none() {
        return Ok(default);
    }
    let value = get_float(params, name)? as f32;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(PipeError::InvalidParams(format!(
            "exposure '{name}' wants a finite float, found {value}"
        )))
    }
}

/// Reads an optional tagged switch: strict shape when present, `default`
/// when absent.
fn opt_bool(params: &Map<String, Value>, name: &str, default: bool) -> Result<bool, PipeError> {
    if params.contains_key(name) {
        get_bool(params, name)
    } else {
        Ok(default)
    }
}

/// The deflicker gate (`commit_params`, `exposure.c:666-672`): automatic
/// mode on a 16-bit mono RAW buffer (`Mosaic::U16`, i.e. RAW facts without
/// the HDR float flag).
fn deflicker_applies(mode: ExposureMode, raw: Option<RawFacts>) -> bool {
    mode == ExposureMode::Deflicker && raw.is_some_and(|facts| !facts.hdr)
}

impl IopModule for ExposureModule {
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
        let mode = match get_opt_enum(params, "mode")?.as_deref() {
            None | Some("manual") => ExposureMode::Manual,
            Some("automatic") => ExposureMode::Deflicker,
            Some(name) => {
                return Err(PipeError::InvalidParams(format!(
                    "exposure 'mode' unknown: {name}"
                )));
            }
        };
        let black_param = opt_float(params, "black", 0.0)?;
        let slider = opt_float(params, "exposure", 0.0)?;
        let percentile = opt_float(params, "deflicker_percentile", 50.0)?;
        let target = opt_float(params, "deflicker_target_level", -4.0)?;
        let compensate_bias = opt_bool(params, "compensate_exposure_bias", false)?;
        let compensate_hilite = opt_bool(params, "compensate_hilite_pres", true)?;
        // `_total_adjustment_ev` (`exposure.c:634-638`).
        let total = slider + compensation_ev(&image.exif, compensate_bias, compensate_hilite);
        // The linear record (`commit_params`, `:676-682`): manual mode only.
        // The deflicker arm resets the whole record (upstream's per-piece
        // record starts fresh, `init_pipe`), so no earlier node's values leak
        // through on a multi-instance chain.
        if mode == ExposureMode::Manual {
            let (offset, scale) = black_and_scale(total, black_param);
            state.linear_pass = LinearPass {
                valid: true,
                offset,
                scale,
                compensation: compensation_ev(&image.exif, compensate_bias, compensate_hilite),
            };
        } else {
            state.linear_pass = LinearPass::default();
        }
        Ok(Arc::new(ExposureCommit {
            total,
            black_param,
            percentile,
            target,
            deflicker: deflicker_applies(mode, image.raw),
            stats: OnceLock::new(),
        }))
    }

    fn image_defaults(&self, image: &ImageInfo, first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`exposure.c:346-384`): scene-referred RAW at the
        // first instance takes the 0.7 EV boost plus the DNG baseline and a
        // black nudge; the monochrome arm keeps its formula although the fill
        // layer never reports monochrome yet. `mode`/percentile/target are
        // constants and stay with the commit fallbacks.
        let mut params = Map::new();
        let scene_raw = image.raw.is_some();
        let mono = image
            .raw
            .is_some_and(|raw| raw.monochrome || raw.monochrome_bayer);
        let (exposure, black, bias_switch) = if scene_raw && first_instance {
            let exposure = if mono { 0.0f32 } else { 0.7f32 } + image.exif.baseline_exposure;
            let black = if mono { 0.0f32 } else { -0.000244140625f32 };
            (exposure, black, true)
        } else {
            (0.0f32, 0.0f32, false)
        };
        params.insert(
            "exposure".to_owned(),
            serde_json::json!({"type": "float", "value": exposure}),
        );
        params.insert(
            "black".to_owned(),
            serde_json::json!({"type": "float", "value": black}),
        );
        params.insert(
            "compensate_exposure_bias".to_owned(),
            serde_json::json!({"type": "bool", "value": bias_switch}),
        );
        params.insert(
            "compensate_hilite_pres".to_owned(),
            serde_json::json!({"type": "bool", "value": first_instance}),
        );
        ImageDefaults {
            params,
            enabled: false,
        }
    }

    fn stats(&self) -> StatsNeeds {
        StatsNeeds::WholeImage
    }

    fn prepare_full_stats(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        _image: &ImageInfo,
        state: &PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<ExposureCommit>() else {
            return Err(PipeError::Backend(
                "exposure opened a foreign commit".to_owned(),
            ));
        };
        if !commit.deflicker || input.channels() != 1 {
            return Ok(());
        }
        let (black, white) = state
            .sensor_levels
            .map_or((0, 0), |levels| (levels.black, levels.white));
        let histogram = histogram_raw(input.as_slice())
            .map_err(|err| PipeError::Backend(format!("exposure histogram failed: {err}")))?;
        let correction =
            deflicker_correction(commit.percentile, commit.target, &histogram, black, white);
        let _ = commit.stats.set(DeflickerStats { correction });
        Ok(())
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
        let Some(commit) = data.downcast_ref::<ExposureCommit>() else {
            return Err(PipeError::Backend(
                "exposure opened a foreign commit".to_owned(),
            ));
        };
        if input.channels() != 4 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "exposure needs 4 channels, got {} in and {} out",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y
        {
            return Err(PipeError::RoiMismatch(format!(
                "exposure needs equal shapes and origins, got {rin:?} in and {rout:?} out"
            )));
        }
        let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("exposure height {} overflows", rout.height))
        })?;
        let width = usize::try_from(rout.width.max(0))
            .map_err(|_| PipeError::RoiMismatch(format!("exposure width {} overflows", rout.width)))?;
        let row_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("exposure row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize| -> bool {
            row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        };
        if !fits(input.stride(), input.as_slice().len())
            || !fits(output.stride(), output.as_mut_slice().len())
        {
            return Err(PipeError::RoiMismatch(
                "exposure tile overruns its planes".to_owned(),
            ));
        }
        // `_process_common_setup` (`exposure.c:488-518`): the computed
        // correction replaces the manual total; unset statistics keep it.
        let mut total = commit.total;
        if commit.deflicker && let Some(stats) = commit.stats.get() {
            total = stats.correction;
        }
        let (black, scale) = black_and_scale(total, commit.black_param);
        let src_stride = input.stride();
        let dst_stride = output.stride();
        par_map_rows(
            input.as_slice(),
            output.as_mut_slice(),
            rows,
            src_stride,
            dst_stride,
            row_len,
            |src, dst| {
                for (out, sample) in dst.iter_mut().zip(src.iter()) {
                    *out = (*sample - black) * scale;
                }
            },
        )?;
        for maximum in state.processed_maximum.iter_mut().take(3) {
            *maximum *= scale;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{black_and_scale, compensation_ev, deflicker_correction};
    use lightamer_iop_traits::{ExifFacts, EXPOSURE_BIAS_UNSET};
    use lightamer_raster::histogram::histogram_raw;

    #[test]
    fn black_clamps_below_white() {
        // exposure 0 -> white 1: a black at/above 1 drops to white − 0.01.
        assert_eq!(black_and_scale(0.0, 0.0), (0.0, 1.0));
        let pinned = 1.0f32 / (1.0f32 - 0.99f32);
        assert_eq!(black_and_scale(0.0, 1.0), (0.99, pinned));
        assert_eq!(black_and_scale(0.0, 2.0), (0.99, pinned));
    }

    #[test]
    fn compensation_clamps_and_sentinels() {
        let mut exif = ExifFacts::empty();
        // Absent bias reads 0 even with the switch on.
        assert_eq!(exif.exposure_bias, EXPOSURE_BIAS_UNSET);
        assert_eq!(compensation_ev(&exif, true, false), 0.0);
        // Present bias subtracts, clamped to ±5.
        exif.exposure_bias = 8.0;
        assert_eq!(compensation_ev(&exif, true, false), -5.0);
        exif.exposure_bias = -8.0;
        assert_eq!(compensation_ev(&exif, true, false), 5.0);
        // Highlight preservation adds, clamped to −1..4, gated on > 0.
        exif.exposure_bias = 0.0;
        exif.highlight_preservation = 9.0;
        assert_eq!(compensation_ev(&exif, false, true), 4.0);
        exif.highlight_preservation = -2.0;
        assert_eq!(compensation_ev(&exif, false, true), 0.0);
        // Switches off silence both arms.
        exif.highlight_preservation = 2.0;
        assert_eq!(compensation_ev(&exif, false, false), 0.0);
    }

    #[test]
    fn deflicker_percentile_picks_the_rank() {
        // Four samples: percentile 50 lands on value 1, like the C scan
        // (`n >= thr` with `thr = 2`).
        let histogram = histogram_raw(&[0.0, 1.0, 2.0, 3.0]).unwrap();
        let correction = deflicker_correction(50.0, -4.0, &histogram, 0, 100);
        let raw = 1u32;
        let expected = (-4.0f64 - (-(f64::from(100)).log2() + (f64::from(raw)).log2())) as f32;
        assert_eq!(correction, expected);
        // (0, 0) levels (absent publisher, like upstream's zero-initialized
        // `dsc`): `-log2(0)` is +inf on both sides, deterministically.
        let correction = deflicker_correction(50.0, -4.0, &histogram, 0, 0);
        assert_eq!(correction, f32::NEG_INFINITY);
    }
}
