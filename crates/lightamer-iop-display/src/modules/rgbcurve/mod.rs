// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/rgbcurve.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-07 transcribed to Rust (params, commit incl. the middle-grey
// compensation and the right-side extrapolation, the three process arms;
// presets, the OpenCL kernel, the histogram legs, and the GUI are not
// transcribed).
//! `rgbcurve`: per-channel tone curves with linked/independent arms.
//!
//! Upstream anchors (`src/iop/rgbcurve.c` @ `0217b5f1d5`): params `:63-72`,
//! `_rgbcurve_nodes` `:358-362`, `init_pipe` `:1600-1626`, `init`
//! `:1640-1653`, `_generate_curve_lut` `:1673-1744`, `commit_params`
//! `:1746-1774`, `process` `:1872-1946`.
//!
//! Deviations, all documented here:
//! - `curve_changed` / `type_work` caching does not exist: `commit` has no
//!   work-profile input and no tiling pieces, so it rebuilds the three
//!   curves on every commit (the single-threaded submit path never tiles).
//! - An unsamplable channel (fewer than two nodes, non-increasing `x`, a
//!   failed solve) renders the identity curve instead of keeping the
//!   previous table: the stateless pipe has no previous table. The first
//!   commit on an upstream piece behaves identically (`init_pipe` leaves
//!   identity tables); only the keep-old-table leg has no counterpart.
//! - Table indices saturate through Rust `as` where the C `float`-to-`int`
//!   conversion is undefined on overflow; in-range values convert
//!   identically (truncation toward zero, then the `[0, 0xffff]` clamp).
//! - A `compensate_middle_grey` commit without a published work profile
//!   takes the plain-node path, like the upstream `NULL`-profile leg.
//! - An unbuildable work profile falls back to linear Rec2020, the same
//!   fallback `colorin` uses for unbuildable profiles. HDR work kinds have
//!   no counterpart in this tree (`from_dt_type` answers `None` for them).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::too_many_lines
)]
// Float cells narrow from the f64 JSON domain after the finite check;
// indices are constant-bounded (`[0, 3)` channels, 20 node slots).

use std::sync::Arc;

use lightamer_color::curve::{Curve, SplineType};
use lightamer_color::profile::{
    self, BuiltinProfile, ProfileInfo, RgbNorm, builtin_profile, estimate_exp, eval_exp,
    uncompensate_middle_grey,
};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, WorkProfile, get_bool,
    get_floats, get_int, par_map_rows,
};
use serde_json::{Map, Value};

/// Settings: the v1 struct's six logical groups (`rgbcurve.c:63-72`).
/// Nodes ride `Floats` cells (`x, y` alternating, length / 2 nodes); codes
/// ride `Int` cells, like the ashift manual cells.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "curve_nodes_r",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_nodes_g",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_nodes_b",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_type_r",
        ty: ParamType::Int,
    },
    ParamField {
        name: "curve_type_g",
        ty: ParamType::Int,
    },
    ParamField {
        name: "curve_type_b",
        ty: ParamType::Int,
    },
    ParamField {
        name: "curve_autoscale",
        ty: ParamType::Int,
    },
    ParamField {
        name: "compensate_middle_grey",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "preserve_colors",
        ty: ParamType::Int,
    },
];

/// Module descriptor: TONE group, `ALLOW_TILING | SUPPORTS_BLENDING`
/// (`rgbcurve.c:127-130`), RGB on both sides (`:132-137`). Multi-instance
/// (no `ONE_INSTANCE` upstream).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "rgbcurve",
    display_key: None,
    group: Some(ModuleGroup::Tone),
    order: OrderKeys {
        raw: OrderKey {
            priority: 42.0,
            tie: 57,
        },
        jpg: OrderKey {
            priority: 42.0,
            tie: 57,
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
    Arc::new(RgbCurveModule)
}

/// The rgbcurve module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct RgbCurveModule;

/// Sealed commit: three float tables, three extrapolation fits, the mode
/// switch, the norm for the linked arm, and the work profile (if any).
#[derive(Debug)]
struct RgbCurveCommit {
    /// Sampled float tables, one per channel (`table`, `:1673-1744`).
    tables: [Vec<f32>; 3],
    /// Right-side power fits (`unbounded_coeffs`).
    coeffs: [[f32; 3]; 3],
    /// `true` for the independent arm (`DT_S_SCALE_MANUAL_RGB`).
    independent: bool,
    /// Norm for the linked arm (`preserve_colors`).
    norm: RgbNorm,
    /// Work profile for `compensate_middle_grey` and `dt_rgb_norm`.
    work: Option<ProfileInfo>,
}

/// Reads one channel's nodes: even-length `Floats`, 2..=40 entries, every
/// lane finite.
fn opt_nodes(params: &Map<String, Value>, name: &str) -> Result<Vec<(f32, f32)>, PipeError> {
    let raw = get_floats(params, name)?;
    if raw.len() < 2 || raw.len() > 40 || raw.len() % 2 != 0 {
        return Err(PipeError::InvalidParams(format!(
            "rgbcurve '{name}' wants 1..=20 x/y pairs, found {} floats",
            raw.len()
        )));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let x = pair[0] as f32;
        let y = pair[1] as f32;
        if !x.is_finite() || !y.is_finite() {
            return Err(PipeError::InvalidParams(format!(
                "rgbcurve '{name}' wants finite nodes, found {x}, {y}"
            )));
        }
        out.push((x, y));
    }
    Ok(out)
}

/// Reads one channel's spline code.
fn opt_spline(params: &Map<String, Value>, name: &str) -> Result<SplineType, PipeError> {
    let code = get_int(params, name)?;
    let unsigned = u32::try_from(code).map_err(|_| {
        PipeError::InvalidParams(format!("rgbcurve '{name}' wants a spline code, found {code}"))
    })?;
    SplineType::from_code(unsigned).ok_or_else(|| {
        PipeError::InvalidParams(format!("rgbcurve '{name}' wants 0..=2, found {code}"))
    })
}

/// Resolves the work profile behind `state.work_profile`, falling back to
/// linear Rec2020 when the published kind will not build (the `colorin`
/// fallback for unbuildable profiles).
fn resolve_work(state: &PipeState) -> Option<ProfileInfo> {
    let profile = match &state.work_profile {
        WorkProfile::None => return None,
        WorkProfile::Builtin(kind) => {
            let builtin = BuiltinProfile::from_dt_type(*kind)?;
            builtin_profile(builtin)?
        }
        WorkProfile::File(path) => profile::Profile::new_file(&**path).ok()?,
    };
    if let Some(info) = profile::profile_info(&profile, profile::LUT_SAMPLES) {
        return Some(info);
    }
    let rec2020 = builtin_profile(BuiltinProfile::LinearRec2020)?;
    profile::profile_info(&rec2020, profile::LUT_SAMPLES)
}

/// Samples one channel: the nodes, optionally middle-grey-compensated,
/// through the shared sampler, then the float table and the fit.
/// Public so the oracle gate compares the module's own tables directly.
///
/// # Errors
///
/// [`PipeError::Backend`] when the node list escapes the params layer or
/// even the identity curve refuses to sample (both unreachable: the commit
/// checks 1..=20 pairs first, and two nodes always solve).
pub fn sample_channel(
    kind: SplineType,
    nodes: &[(f32, f32)],
    compensate: bool,
    work: Option<&ProfileInfo>,
) -> Result<(Vec<f32>, [f32; 3]), PipeError> {
    let adjusted: Vec<(f32, f32)>;
    let source: &[(f32, f32)] = if compensate {
        if let Some(info) = work {
            adjusted = nodes
                .iter()
                .map(|&(x, y)| {
                    (
                        uncompensate_middle_grey(x, info),
                        uncompensate_middle_grey(y, info),
                    )
                })
                .collect();
            &adjusted
        } else {
            nodes
        }
    } else {
        nodes
    };
    // `_rgbcurve_nodes` clamps to [1, 20]; the params layer already holds
    // 1..=20, so the clamp is the identity here.
    let budgeted = Curve::new(kind, source)
        .map_err(|err| PipeError::Backend(format!("rgbcurve tables refused: {err}")))?;
    let samples = match budgeted.sample() {
        Ok(samples) => samples,
        // Stateless pipe: no previous table exists, so an unsamplable
        // channel renders identity (see the module docs).
        Err(_) => Curve::new(SplineType::MonotoneHermite, &[(0.0f32, 0.0), (1.0, 1.0)])
            .map_err(|err| PipeError::Backend(format!("rgbcurve identity refused: {err}")))?
            .sample()
            .map_err(|err| PipeError::Backend(format!("rgbcurve identity failed: {err}")))?,
    };
    // `_smaple_values`: `y = samples * (1 / 0x10000)`.
    let table: Vec<f32> = samples
        .iter()
        .map(|&s| f32::from(s) * (1.0f32 / 65536.0))
        .collect();
    // Right-side extrapolation (`rgbcurve.c:1735-1743`): the last node's `x`
    // anchors four samples at 0.7/0.8/0.9/1.0 of it, read back through the
    // float table with the truncating, clamped index.
    let last = source.len() - 1;
    let xm = source[last].0;
    let sample = |f: f32| table[table_index(f * xm)];
    let xs = [0.7 * xm, 0.8 * xm, 0.9 * xm, xm];
    let ys = [sample(0.7), sample(0.8), sample(0.9), sample(1.0)];
    Ok((table, estimate_exp(&xs, &ys)))
}

/// Table index (`rgbcurve.c:1739-1742`, `:1891`): `(int)(x * 0x10000)`
/// truncated toward zero, clamped to `[0, 0xffff]`.
fn table_index(x: f32) -> usize {
    ((x * 65536.0) as usize).min(0xffff)
}

impl IopModule for RgbCurveModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &ImageInfo,
        state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let nodes = [
            opt_nodes(params, "curve_nodes_r")?,
            opt_nodes(params, "curve_nodes_g")?,
            opt_nodes(params, "curve_nodes_b")?,
        ];
        let kinds = [
            opt_spline(params, "curve_type_r")?,
            opt_spline(params, "curve_type_g")?,
            opt_spline(params, "curve_type_b")?,
        ];
        let autoscale = get_int(params, "curve_autoscale")?;
        let independent = match autoscale {
            0 => false,
            1 => true,
            other => {
                return Err(PipeError::InvalidParams(format!(
                    "rgbcurve 'curve_autoscale' wants 0 or 1, found {other}"
                )))
            }
        };
        let compensate = get_bool(params, "compensate_middle_grey")?;
        let preserve_raw = get_int(params, "preserve_colors")?;
        let preserve = i32::try_from(preserve_raw).map_err(|_| {
            PipeError::InvalidParams(format!(
                "rgbcurve 'preserve_colors' out of range: {preserve_raw}"
            ))
        })?;
        // Unknown codes read as average, like upstream's trailing else.
        let norm = RgbNorm::from_code(preserve);
        let work = resolve_work(state);
        let mut tables: [Vec<f32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut coeffs = [[0.0f32; 3]; 3];
        for ch in 0..3 {
            let (table, fit) =
                sample_channel(kinds[ch], &nodes[ch], compensate, work.as_ref())?;
            tables[ch] = table;
            coeffs[ch] = fit;
        }
        Ok(Arc::new(RgbCurveCommit {
            tables,
            coeffs,
            independent,
            norm,
            work,
        }))
    }

    fn image_defaults(
        &self,
        _image: &ImageInfo,
        _first_instance: bool,
        _kind: PipeKind,
    ) -> ImageDefaults {
        // `init` (`rgbcurve.c:1640-1653`): two identity nodes per channel,
        // monotone-Hermite, linked, no compensation, luminance preservation.
        // Disabled by default: upstream never assigns `default_enabled`
        // (it stays FALSE from `imageop.c:404`), unlike the always-on
        // colorin/colorout pair.
        fn floats(pairs: &[(f64, f64)]) -> Value {
            Value::from_iter(pairs.iter().flat_map(|&(x, y)| {
                [
                    Value::from(x),
                    Value::from(y),
                ]
            }))
        }
        let nodes = floats(&[(0.0, 0.0), (1.0, 1.0)]);
        let mut params = Map::new();
        for name in ["curve_nodes_r", "curve_nodes_g", "curve_nodes_b"] {
            params.insert(
                name.to_owned(),
                serde_json::json!({"type": "floats", "value": nodes}),
            );
        }
        for (name, value) in [
            ("curve_type_r", 2),
            ("curve_type_g", 2),
            ("curve_type_b", 2),
            ("curve_autoscale", 0),
            ("preserve_colors", 1),
        ] {
            params.insert(
                name.to_owned(),
                serde_json::json!({"type": "int", "value": value}),
            );
        }
        params.insert(
            "compensate_middle_grey".to_owned(),
            serde_json::json!({"type": "bool", "value": false}),
        );
        ImageDefaults {
            params,
            enabled: false,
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
        let Some(commit) = data.downcast_ref::<RgbCurveCommit>() else {
            return Err(PipeError::Backend(
                "rgbcurve opened a foreign commit".to_owned(),
            ));
        };
        if input.channels() != 4 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "rgbcurve needs 4 channels, got {} in and {} out",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y
        {
            return Err(PipeError::RoiMismatch(format!(
                "rgbcurve needs equal shapes and origins, got {rin:?} in and {rout:?} out"
            )));
        }
        let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("rgbcurve height {} overflows", rout.height))
        })?;
        let width = usize::try_from(rout.width.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("rgbcurve width {} overflows", rout.width))
        })?;
        let row_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("rgbcurve row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize| -> bool {
            row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        };
        if !fits(input.stride(), input.as_slice().len())
            || !fits(output.stride(), output.as_mut_slice().len())
        {
            return Err(PipeError::RoiMismatch(
                "rgbcurve tile overruns its planes".to_owned(),
            ));
        }
        // `xm = 1 / coeffs[0]`, the last sample point's `x`
        // (`rgbcurve.c:1895-1897`).
        let xm = [
            1.0 / commit.coeffs[0][0],
            1.0 / commit.coeffs[1][0],
            1.0 / commit.coeffs[2][0],
        ];
        let tables = &commit.tables;
        let coeffs = &commit.coeffs;
        // `independent`/`None` exhaust `autoscale`: commit rejects any other
        // code, so this matches `== MANUAL` / `== AUTOMATIC` upstream.
        let independent = commit.independent;
        let norm = commit.norm;
        let work = commit.work.as_ref();
        let in_stride = input.stride();
        let out_stride = output.stride();
        par_map_rows(
            input.as_slice(),
            output.as_mut_slice(),
            rows,
            in_stride,
            out_stride,
            row_len,
            |src, dst| {
                let len = row_len.min(src.len()).min(dst.len());
                let (src, dst) = (&src[..len], &mut dst[..len]);
                let pairs = dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0);
                if independent {
                    for (slot, pixel) in pairs {
                        for c in 0..3 {
                            let x = pixel[c];
                            slot[c] = if x < xm[c] {
                                tables[c][table_index(x)]
                            } else {
                                eval_exp(coeffs[c], x)
                            };
                        }
                        slot[3] = pixel[3];
                    }
                } else if norm == RgbNorm::None {
                    let table = &tables[0];
                    let fit = coeffs[0];
                    let limit = xm[0];
                    for (slot, pixel) in pairs {
                        for c in 0..3 {
                            let x = pixel[c];
                            slot[c] = if x < limit {
                                table[table_index(x)]
                            } else {
                                eval_exp(fit, x)
                            };
                        }
                        slot[3] = pixel[3];
                    }
                } else {
                    let table = &tables[0];
                    let fit = coeffs[0];
                    let limit = xm[0];
                    for (slot, pixel) in pairs {
                        let lum =
                            profile::rgb_norm([pixel[0], pixel[1], pixel[2], pixel[3]], norm, work);
                        let ratio = if lum > 0.0 {
                            let curved = if lum < limit {
                                table[table_index(lum)]
                            } else {
                                eval_exp(fit, lum)
                            };
                            curved / lum
                        } else {
                            1.0
                        };
                        for c in 0..3 {
                            slot[c] = ratio * pixel[c];
                        }
                        slot[3] = pixel[3];
                    }
                }
            },
        )?;
        Ok(())
    }
}
