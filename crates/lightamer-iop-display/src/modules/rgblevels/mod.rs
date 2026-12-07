// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/rgblevels.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-07 transcribed to Rust (params, the commit-time `_compute_lut`
// with its double `pow`, the three process arms with `powf` extrapolation;
// auto levels, the region picker, the OpenCL kernel, and the GUI are not
// transcribed).
//! `rgblevels`: black/grey/white levels with linked/independent arms.
//!
//! Upstream anchors (`src/iop/rgblevels.c` @ `0217b5f1d5`): params `:40-59`,
//! data `:86-91`, `_compute_lut` `:181-216`, `commit_params` `:834-863`,
//! `init` (`:909-923`), `process` (`:1239-1369`).
//!
//! Deviations, all documented here:
//! - Degenerate parameters (black >= white, grey outside the closed range,
//!   non-finite lanes) are refused at the settings layer (`develop.set`,
//!   XMP decode, probe parse); `commit` itself never refuses, like the
//!   verbatim `_compute_lut`, so a degenerate commit still runs the same
//!   float arithmetic upstream runs (`inf`/`NaN` propagate, no panic).
//! - The linked fold (all three channels read channel 0) happens in
//!   `commit`, like upstream's `commit_params`; the settings surface keeps
//!   all three triplets so the panel keeps its per-channel tabs.
//! - Table indices saturate through Rust `as` where the C `float`-to-`int`
//!   conversion is undefined on overflow; in-range values convert
//!   identically (truncation toward zero, then the `[0, 0xffff]` clamp).
//! - The independent arm leaves the fourth channel unwritten upstream; the
//!   in-place pipe this transcribes makes that a passthrough, so the Rust
//!   arm copies it through (the `rgbcurve` arm does the same).
//! - A work profile that will not build falls back to linear Rec2020, the
//!   same fallback `colorin` uses for unbuildable profiles. HDR work kinds
//!   have no counterpart in this tree (`from_dt_type` answers `None`).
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
// indices are constant-bounded (`[0, 3)` channels, 3 level lanes).

use std::sync::Arc;

use lightamer_color::profile::{
    self, BuiltinProfile, ProfileInfo, RgbNorm, builtin_profile,
};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, WorkProfile, get_floats,
    get_int, par_map_rows,
};
use serde_json::{Map, Value};

/// Settings: the v1 struct's three logical groups (`rgblevels.c:40-59`).
/// Levels ride `Floats` cells (`black, grey, white` flat triples, 3 lanes);
/// codes ride `Int` cells, like the ashift manual cells. `Floats` pairs with
/// `ParamType::Curve` (control-point payloads are plain float lists).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "levels_r",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "levels_g",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "levels_b",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "autoscale",
        ty: ParamType::Int,
    },
    ParamField {
        name: "preserve_colors",
        ty: ParamType::Int,
    },
];

/// Module descriptor: Tone group, `SUPPORTS_BLENDING` only
/// (`rgblevels.c:103-111`, no `ALLOW_TILING`), RGB on both sides.
/// Multi-instance (no `ONE_INSTANCE` upstream).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "rgblevels",
    display_key: None,
    group: Some(ModuleGroup::Tone),
    order: OrderKeys {
        raw: OrderKey {
            priority: 43.0,
            tie: 58,
        },
        jpg: OrderKey {
            priority: 43.0,
            tie: 58,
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
    Arc::new(RgbLevelsModule)
}

/// The rgblevels module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct RgbLevelsModule;

/// Sealed commit: three lookup tables, three `inv_gamma` values, the mode
/// switch, the norm for the linked arm, and the work profile (if any).
#[derive(Debug)]
struct RgbLevelsCommit {
    /// Per-channel 65536-float tables (`_compute_lut` output).
    tables: [Vec<f32>; 3],
    /// Per-channel gamma inverses (`pow(10, tmp)` narrowed to `f32`).
    inv_gamma: [f32; 3],
    /// Effective levels after the linked fold (channel 0 triplet thrice).
    levels: [[f32; 3]; 3],
    /// `true` for independent channels (`autoscale == 1`).
    independent: bool,
    /// Norm for the linked arm (`preserve_colors`).
    norm: RgbNorm,
    /// Work profile for the linked-arm `dt_rgb_norm` (if any).
    work: Option<ProfileInfo>,
}

/// Reads one channel's triplet: exactly 3 finite `Floats`
/// (`black, grey, white`).
fn opt_levels(params: &Map<String, Value>, name: &str) -> Result<[f32; 3], PipeError> {
    let raw = get_floats(params, name)?;
    if raw.len() != 3 {
        return Err(PipeError::InvalidParams(format!(
            "rgblevels '{name}' wants [black, grey, white], found {} floats",
            raw.len()
        )));
    }
    let mut out = [0.0f32; 3];
    for (slot, value) in out.iter_mut().zip(raw.iter()) {
        let lane = *value as f32;
        if !lane.is_finite() {
            return Err(PipeError::InvalidParams(format!(
                "rgblevels '{name}' wants finite levels"
            )));
        }
        *slot = lane;
    }
    Ok(out)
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

/// Commit-time table build (`_compute_lut`, `rgblevels.c:181-216`): the two
/// `pow` calls run in `f64` (unsuffixed `10` and the `percentage` quotient
/// narrow from `float`), everything else in `f32`, like upstream.
/// Public so the oracle gate compares the module's own tables directly.
#[must_use]
pub fn compute_lut(triplet: [f32; 3]) -> (Vec<f32>, f32) {
    let delta = (triplet[2] - triplet[0]) / 2.0f32;
    let mid = triplet[0] + delta;
    // Upstream `tmp` is `float`; only `pow(10, tmp)` widens to `double`.
    let tmp = (triplet[1] - mid) / delta;
    let inv_gamma = 10f64.powf(f64::from(tmp)) as f32;
    let mut table = Vec::with_capacity(65536);
    for i in 0..65536u32 {
        // `(float)i / (float)0x10000ul` is exact (power of two), so the
        // `f64` quotient matches the `f32` one before the `pow`.
        let percentage = f64::from(i) / 65536.0;
        table.push(percentage.powf(f64::from(inv_gamma)) as f32);
    }
    (table, inv_gamma)
}

/// Table index (`rgblevels.c:1322`, `:1350`): `(int)(x * 0x10000)`
/// truncated toward zero, clamped to `[0, 0xffff]`.
fn table_index(x: f32) -> usize {
    ((x * 65536.0) as usize).min(0xffff)
}

impl IopModule for RgbLevelsModule {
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
        let triplets = [
            opt_levels(params, "levels_r")?,
            opt_levels(params, "levels_g")?,
            opt_levels(params, "levels_b")?,
        ];
        let autoscale = get_int(params, "autoscale")?;
        let independent = match autoscale {
            0 => false,
            1 => true,
            other => {
                return Err(PipeError::InvalidParams(format!(
                    "rgblevels 'autoscale' wants 0 or 1, found {other}"
                )))
            }
        };
        let preserve_raw = get_int(params, "preserve_colors")?;
        let preserve = i32::try_from(preserve_raw).map_err(|_| {
            PipeError::InvalidParams(format!(
                "rgblevels 'preserve_colors' out of range: {preserve_raw}"
            ))
        })?;
        // Unknown codes read as average, like upstream's trailing else.
        let norm = RgbNorm::from_code(preserve);
        let work = resolve_work(state);
        // Linked fold (`commit_params`): all three channels read channel 0.
        let levels = if independent {
            triplets
        } else {
            [triplets[0], triplets[0], triplets[0]]
        };
        let mut tables: [Vec<f32>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut inv_gamma = [0.0f32; 3];
        for ch in 0..3 {
            let (table, gamma) = compute_lut(levels[ch]);
            tables[ch] = table;
            inv_gamma[ch] = gamma;
        }
        Ok(Arc::new(RgbLevelsCommit {
            tables,
            inv_gamma,
            levels,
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
        // `init` (`rgblevels.c:909-923`): every channel `0 / 0.5 / 1`,
        // linked, luminance preservation. Disabled by default: upstream
        // never assigns `default_enabled` (it stays FALSE from `imageop.c`),
        // unlike the always-on colorin/colorout pair.
        fn floats(triplet: (f64, f64, f64)) -> Value {
            Value::from_iter([triplet.0, triplet.1, triplet.2].map(Value::from))
        }
        let levels = floats((0.0, 0.5, 1.0));
        let mut params = Map::new();
        for name in ["levels_r", "levels_g", "levels_b"] {
            params.insert(
                name.to_owned(),
                serde_json::json!({"type": "floats", "value": levels}),
            );
        }
        for (name, value) in [("autoscale", 0), ("preserve_colors", 1)] {
            params.insert(
                name.to_owned(),
                serde_json::json!({"type": "int", "value": value}),
            );
        }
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
        let Some(commit) = data.downcast_ref::<RgbLevelsCommit>() else {
            return Err(PipeError::Backend(
                "rgblevels opened a foreign commit".to_owned(),
            ));
        };
        if input.channels() != 4 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "rgblevels needs 4 channels, got {} in and {} out",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y
        {
            return Err(PipeError::RoiMismatch(format!(
                "rgblevels needs equal shapes and origins, got {rin:?} in and {rout:?} out"
            )));
        }
        let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("rgblevels height {} overflows", rout.height))
        })?;
        let width = usize::try_from(rout.width.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("rgblevels width {} overflows", rout.width))
        })?;
        let row_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("rgblevels row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize| -> bool {
            row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        };
        if !fits(input.stride(), input.as_slice().len())
            || !fits(output.stride(), output.as_mut_slice().len())
        {
            return Err(PipeError::RoiMismatch(
                "rgblevels tile overruns its planes".to_owned(),
            ));
        }
        // `mult = 1 / (white - black)` per channel (`rgblevels.c:1285-1288`),
        // always computed, even on degenerate triplets (matches upstream).
        let mult = [
            1.0 / (commit.levels[0][2] - commit.levels[0][0]),
            1.0 / (commit.levels[1][2] - commit.levels[1][0]),
            1.0 / (commit.levels[2][2] - commit.levels[2][0]),
        ];
        let tables = &commit.tables;
        let inv_gamma = &commit.inv_gamma;
        // `independent`/`None` exhausts `autoscale`: commit rejects any other
        // code, so this matches `== INDEPENDENT` / `== LINKED` upstream.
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
                if independent || norm == RgbNorm::None {
                    let min_levels = [
                        commit.levels[0][0],
                        commit.levels[1][0],
                        commit.levels[2][0],
                    ];
                    let max_levels = [
                        commit.levels[0][2],
                        commit.levels[1][2],
                        commit.levels[2][2],
                    ];
                    for (slot, pixel) in pairs {
                        for c in 0..3 {
                            let input_lane = pixel[c];
                            slot[c] = if input_lane <= min_levels[c] {
                                0.0
                            } else if input_lane >= max_levels[c] {
                                let percentage = (input_lane - min_levels[c]) * mult[c];
                                percentage.powf(inv_gamma[c])
                            } else {
                                let percentage = (input_lane - min_levels[c]) * mult[c];
                                tables[c][table_index(percentage)]
                            };
                        }
                        slot[3] = pixel[3];
                    }
                } else {
                    let min_level = commit.levels[0][0];
                    let max_level = commit.levels[0][2];
                    let table = &tables[0];
                    let gamma = inv_gamma[0];
                    let channel_mult = mult[0];
                    for (slot, pixel) in pairs {
                        let lum = profile::rgb_norm(
                            [pixel[0], pixel[1], pixel[2], pixel[3]],
                            norm,
                            work,
                        );
                        if lum > min_level {
                            let percentage = (lum - min_level) * channel_mult;
                            let curve_lum = if lum >= max_level {
                                percentage.powf(gamma)
                            } else {
                                table[table_index(percentage)]
                            };
                            let ratio = curve_lum / lum;
                            for (slot_c, pixel_c) in slot.iter_mut().zip(pixel.iter()) {
                                *slot_c = ratio * pixel_c;
                            }
                        } else {
                            for slot_c in slot.iter_mut() {
                                *slot_c = 0.0;
                            }
                        }
                    }
                }
            },
        )?;
        Ok(())
    }
}
