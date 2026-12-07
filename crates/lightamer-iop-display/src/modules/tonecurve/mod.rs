// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/tonecurve.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-07 transcribed to Rust (params, the commit-time 16-bit tables with
// Lab scaling, the XYZ/RGB L-table rewrites, the five power-law fits, and
// the four process arms; machine presets, the OpenCL kernel, `process_cl`,
// and the GUI are not transcribed).
//! `tonecurve`: Lab tone curves with four saturation-handling arms.
//!
//! Upstream anchors (`src/iop/tonecurve.c` @ `0217b5f1d5`): params `:73-112`,
//! data `:137-148`, `legacy_params` `:191-303`, `process` `:384-506`,
//! `_tonecurve_nodes` `:727-731`, `commit_params` `:733-852`,
//! `init_pipe` `:861-887`, `init` `:932-949`.
//!
//! Deviations, all documented here:
//! - `curve_changed` / `curve_nodes` caching does not exist: `commit` has no
//!   tiling pieces, so it rebuilds the three curves on every commit (the
//!   single-threaded submit path never tiles). The stored-vs-clamped count
//!   distinction is moot: validated counts are already 1..=20, so the clamp
//!   is the identity on every reachable input.
//! - An unsamplable channel (fewer than two nodes, non-increasing `x`, a
//!   failed solve) renders the identity curve instead of keeping the
//!   previous table: the stateless pipe has no previous table. The first
//!   commit on an upstream piece behaves identically (`init_pipe` leaves
//!   identity tables); only the keep-old-table leg has no counterpart.
//! - Table indices saturate through Rust `as` where the C `float`-to-`int`
//!   conversion is undefined on overflow; in-range values convert
//!   identically (truncation toward zero, then the `[0, 0xffff]` clamp).
//! - The linked XYZ/RGB L-table rewrites run in place, ascending, exactly
//!   like upstream: later reads may observe rewritten lanes (only on
//!   non-monotonic curves), and any other order would diverge there.
//! - `legacy_params` (v1/v3/v4) is not implemented: over-long or
//!   over-versioned blobs are refused at the XMP layer and fall back to a
//!   neutral chain, like temperature/highlights.
//! - The prophoto profile for the RGB arm is built from the compiled-in
//!   linear ProPhoto (`BuiltinProfile::ProPhotoRgb`), the same profile
//!   upstream's `add_profile_info_to_list(PROPHOTO_RGB, ...)` resolves.
//!   Upstream-leg equality is pinned by the 22 MP end-to-end gate, not by
//!   the oracle (see the oracle README).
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
use lightamer_color::lab::{lab_to_prophoto, lab_to_xyz, prophoto_to_lab, xyz_to_lab};
use lightamer_color::profile::{
    self, BuiltinProfile, ProfileInfo, RgbNorm, builtin_profile, estimate_exp, eval_exp,
};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, get_floats, get_int,
    par_map_rows,
};
use serde_json::{Map, Value};

/// Settings: nine cells mirroring the params struct (`tonecurve.c:73-112`).
/// Nodes ride `Floats` cells (`x, y` alternating, length / 2 = node count);
/// codes ride `Int` cells, like the ashift manual cells. `Floats` pairs with
/// `ParamType::Curve` (control-point payloads are plain float lists).
/// `tonecurve_preset` has no cell: the UI exposes no such control, the XMP
/// struct still round-trips the field, and `commit` never reads it.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "curve_nodes_l",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_nodes_a",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_nodes_b",
        ty: ParamType::Curve,
    },
    ParamField {
        name: "curve_type_l",
        ty: ParamType::Int,
    },
    ParamField {
        name: "curve_type_a",
        ty: ParamType::Int,
    },
    ParamField {
        name: "curve_type_b",
        ty: ParamType::Int,
    },
    ParamField {
        name: "tonecurve_autoscale",
        ty: ParamType::Int,
    },
    ParamField {
        name: "unbound_ab",
        ty: ParamType::Int,
    },
    ParamField {
        name: "preserve_colors",
        ty: ParamType::Int,
    },
];

/// Module descriptor: Tone group, `ALLOW_TILING | SUPPORTS_BLENDING`
/// (`tonecurve.c:170-173`), Lab on both sides (`:175-180`).
/// Multi-instance (no `ONE_INSTANCE` upstream).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "tonecurve",
    flags: Some(ModuleFlags::TILING.union(ModuleFlags::BLEND)),
    display_key: None,
    group: Some(ModuleGroup::Tone),
    order: OrderKeys {
        raw: OrderKey {
            priority: 48.0,
            tie: 67,
        },
        jpg: OrderKey {
            priority: 48.0,
            tie: 67,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Lab,
        input: ColorSpace::Lab,
        output: ColorSpace::Lab,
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
    Arc::new(ToneCurveModule)
}

/// The tonecurve module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct ToneCurveModule;

/// Saturation-handling arm (`tonecurve_autoscale_ab`, `tonecurve.c:87-100`).
/// Public so the oracle gate can drive [`build_commit_tables`] directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToneMode {
    /// Independent channels (`DT_S_SCALE_MANUAL`, 0).
    Manual,
    /// Lab-linked saturation (`DT_S_SCALE_AUTOMATIC`, 1).
    Lab,
    /// XYZ-linked saturation (`DT_S_SCALE_AUTOMATIC_XYZ`, 2).
    Xyz,
    /// ProPhoto-linked saturation (`DT_S_SCALE_AUTOMATIC_RGB`, 3).
    Rgb,
}

impl ToneMode {
    /// Reads the validated mode code (commit rejects anything outside 0..=3,
    /// so this is exhaustive on reachable inputs).
    fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Manual),
            1 => Some(Self::Lab),
            2 => Some(Self::Xyz),
            3 => Some(Self::Rgb),
            _ => None,
        }
    }
}

/// Sealed commit: three Lab-scaled lookup tables, the L fit, the twelve ab
/// fits, the mode switch, and the prophoto profile for the RGB arm.
#[derive(Debug)]
struct ToneCurveCommit {
    /// Per-channel tables: L in ×100 units, a/b in ×256−128 units.
    tables: [Vec<f32>; 3],
    /// L right-side power-law fit (`{1/x0, y0, g}`).
    coeffs_l: [f32; 3],
    /// a/b right- and left-side fits (left mirrors the x-axis).
    coeffs_ab: [f32; 12],
    /// Saturation-handling arm.
    mode: ToneMode,
    /// Two-sided a/b extrapolation (`unbound_ab != 0`).
    unbound: bool,
    /// Norm for the RGB arm (`preserve_colors`).
    norm: RgbNorm,
    /// Linear prophoto profile for the RGB-arm `dt_rgb_norm`.
    prophoto: Option<ProfileInfo>,
}

/// Reads one channel's nodes: even-length `Floats`, 2..=40 entries, every
/// lane finite.
fn opt_nodes(params: &Map<String, Value>, name: &str) -> Result<Vec<(f32, f32)>, PipeError> {
    let raw = get_floats(params, name)?;
    if raw.len() < 2 || raw.len() > 40 || raw.len() % 2 != 0 {
        return Err(PipeError::InvalidParams(format!(
            "tonecurve '{name}' wants 1..=20 x/y pairs, found {} floats",
            raw.len()
        )));
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let x = pair[0] as f32;
        let y = pair[1] as f32;
        if !x.is_finite() || !y.is_finite() {
            return Err(PipeError::InvalidParams(format!(
                "tonecurve '{name}' wants finite nodes, found {x}, {y}"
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
        PipeError::InvalidParams(format!("tonecurve '{name}' wants a spline code, found {code}"))
    })?;
    SplineType::from_code(unsigned).ok_or_else(|| {
        PipeError::InvalidParams(format!("tonecurve '{name}' wants 0..=2, found {code}"))
    })
}

/// Table index (`tonecurve.c` `CLAMP((int)(x * 0x10000ul), 0, 0xffff)`):
/// `(int)(x * 0x10000)` truncated toward zero, clamped to `[0, 0xffff]`.
fn table_index(x: f32) -> usize {
    ((x * 65536.0) as usize).min(0xffff)
}

/// L lookup with right-side power-law extrapolation (`process` `:404-405`):
/// below the last fit sample the table answers, at or above it the fit does.
/// The limit is upstream's `xm = 1 / coeffs[0]`, passed in by the caller so
/// the five near-identical upstream names never share a scope.
fn curve_l(table: &[f32], fit: [f32; 3], limit: f32, x: f32) -> f32 {
    if x < limit {
        table[table_index(x)]
    } else {
        eval_exp(fit, x)
    }
}

/// Samples one channel through the shared sampler, then scales the float
/// table into Lab units (`commit_params` `:744-751`): L ×100, a/b ×256−128.
///
/// # Errors
///
/// [`PipeError::Backend`] when even the identity curve refuses to sample
/// (unreachable: two nodes always solve).
fn sample_channel(
    kind: SplineType,
    nodes: &[(f32, f32)],
    lab_scale: bool,
) -> Result<Vec<f32>, PipeError> {
    let budgeted = Curve::new(kind, nodes)
        .map_err(|err| PipeError::Backend(format!("tonecurve tables refused: {err}")))?;
    let samples = match budgeted.sample() {
        Ok(samples) => samples,
        // Stateless pipe: no previous table exists, so an unsamplable
        // channel renders identity (see the module docs).
        Err(_) => Curve::new(SplineType::MonotoneHermite, &[(0.0f32, 0.0), (1.0, 1.0)])
            .map_err(|err| PipeError::Backend(format!("tonecurve identity refused: {err}")))?
            .sample()
            .map_err(|err| PipeError::Backend(format!("tonecurve identity failed: {err}")))?,
    };
    // `_smaple_values`: `y = samples * (1 / 0x10000)`, then the Lab scaling
    // (`commit_params` `:749-751`): `unit = s * (1/0x10000)` in `float`,
    // L `y = unit * 100`, a/b `y = unit * 256 - 128` — the multiply runs
    // before the subtract/add, like the C expression.
    let table: Vec<f32> = samples
        .iter()
        .map(|&s| {
            let unit = f32::from(s) * (1.0f32 / 65536.0);
            if lab_scale {
                unit * 256.0 - 128.0
            } else {
                unit * 100.0
            }
        })
        .collect();
    Ok(table)
}

/// Right-side power-law fit over a table (`commit_params` `:807-817`): the
/// last node anchors four samples at 0.7/0.8/0.9/1.0 of its `x`, read back
/// through the float table with the truncating, clamped index.
fn fit_right(table: &[f32], xm: f32) -> [f32; 3] {
    let sample = |f: f32| table[table_index(f * xm)];
    let xs = [0.7 * xm, 0.8 * xm, 0.9 * xm, xm];
    let ys = [sample(0.7), sample(0.8), sample(0.9), sample(1.0)];
    estimate_exp(&xs, &ys)
}

/// Left-side power-law fit over an a/b table (`:819-838`): the first node's
/// `x` anchors the mirror axis, `1 − x` reads the table.
fn fit_left(table: &[f32], first_x: f32) -> [f32; 3] {
    let mirror = 1.0 - first_x;
    let sample = |f: f32| table[table_index(1.0 - f * mirror)];
    let xs = [0.7 * mirror, 0.8 * mirror, 0.9 * mirror, mirror];
    let ys = [sample(0.7), sample(0.8), sample(0.9), sample(1.0)];
    estimate_exp(&xs, &ys)
}

/// Builds the commit tables and fits: sample, scale into Lab units, rewrite
/// the L table for the XYZ/RGB arms, then estimate the fits. Infallible on
/// validated inputs (unsamplable channels fall back to identity).
///
/// Upstream anchors: sampling + scaling `:744-751`, XYZ rewrite `:756-767`,
/// RGB rewrite `:769-780`, fits `:807-852`.
#[must_use]
pub fn build_commit_tables(
    nodes: [&[(f32, f32)]; 3],
    kinds: [SplineType; 3],
    mode: ToneMode,
) -> ([Vec<f32>; 3], [f32; 3], [f32; 12]) {
    // `sample_channel` maps unsamplable channels to identity and only fails
    // when even identity refuses (unreachable: two nodes always solve), so
    // every table below is full-length on validated inputs.
    let mut tables = [
        sample_channel(kinds[0], nodes[0], false).unwrap_or_else(|_| Vec::new()),
        sample_channel(kinds[1], nodes[1], true).unwrap_or_else(|_| Vec::new()),
        sample_channel(kinds[2], nodes[2], true).unwrap_or_else(|_| Vec::new()),
    ];
    debug_assert!(tables.iter().all(|t| t.len() == 65536));
    // Linked XYZ: rewrite the L table into `Y_in → Y_out` (`:756-767`), in
    // place and ascending, like upstream (reads may observe rewritten
    // lanes on non-monotonic curves).
    if mode == ToneMode::Xyz {
        let table = &mut tables[0];
        for k in 0..65536u32 {
            let g = k as f32 / 65536.0;
            let lab = xyz_to_lab([g, g, g, 0.0]);
            let mapped = table[table_index(lab[0] / 100.0)];
            let back = lab_to_xyz([mapped, lab[1], lab[2], 0.0]);
            table[k as usize] = back[1];
        }
    }
    // Linked RGB: rewrite the L table into `G_in → G_out` (`:769-780`), same
    // in-place discipline.
    if mode == ToneMode::Rgb {
        let table = &mut tables[0];
        for k in 0..65536u32 {
            let g = k as f32 / 65536.0;
            let lab = prophoto_to_lab([g, g, g, 0.0]);
            let mapped = table[table_index(lab[0] / 100.0)];
            let (rgb, _) = lab_to_prophoto([mapped, lab[1], lab[2], 0.0]);
            table[k as usize] = rgb[1];
        }
    }
    // Fits are estimated after the rewrite, so the XYZ/RGB L fits live in
    // Y/G units while the independent/Lab fits live in ×100 units; both
    // sides stay consistent because `process` reads the same tables.
    let last_x = |ch: usize| nodes[ch].last().map_or(1.0, |(x, _)| *x);
    let coeffs_l = fit_right(&tables[0], last_x(0));
    let coeffs_ab = {
        let ar = fit_right(&tables[1], last_x(1));
        let al = fit_left(&tables[1], nodes[1].first().map_or(0.0, |(x, _)| *x));
        let br = fit_right(&tables[2], last_x(2));
        let bl = fit_left(&tables[2], nodes[2].first().map_or(0.0, |(x, _)| *x));
        [
            ar[0], ar[1], ar[2], al[0], al[1], al[2], br[0], br[1], br[2], bl[0], bl[1], bl[2],
        ]
    };
    (tables, coeffs_l, coeffs_ab)
}

/// Resolves the linear prophoto profile behind the RGB arm (what upstream's
/// `add_profile_info_to_list(PROPHOTO_RGB, ...)` publishes; the oracle
/// injector feeds the same construction to the verbatim side).
fn resolve_prophoto() -> Option<ProfileInfo> {
    let profile = builtin_profile(BuiltinProfile::ProPhotoRgb)?;
    profile::profile_info(&profile, profile::LUT_SAMPLES)
}

impl IopModule for ToneCurveModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let nodes = [
            opt_nodes(params, "curve_nodes_l")?,
            opt_nodes(params, "curve_nodes_a")?,
            opt_nodes(params, "curve_nodes_b")?,
        ];
        let kinds = [
            opt_spline(params, "curve_type_l")?,
            opt_spline(params, "curve_type_a")?,
            opt_spline(params, "curve_type_b")?,
        ];
        let autoscale = get_int(params, "tonecurve_autoscale")?;
        let mode = ToneMode::from_code(autoscale).ok_or_else(|| {
            PipeError::InvalidParams(format!(
                "tonecurve 'tonecurve_autoscale' wants 0..=3, found {autoscale}"
            ))
        })?;
        let unbound_raw = get_int(params, "unbound_ab")?;
        let unbound = match unbound_raw {
            0 => false,
            1 => true,
            other => {
                return Err(PipeError::InvalidParams(format!(
                    "tonecurve 'unbound_ab' wants 0 or 1, found {other}"
                )))
            }
        };
        let preserve_raw = get_int(params, "preserve_colors")?;
        let preserve = i32::try_from(preserve_raw).map_err(|_| {
            PipeError::InvalidParams(format!(
                "tonecurve 'preserve_colors' out of range: {preserve_raw}"
            ))
        })?;
        // Unknown codes read as average, like upstream's trailing else.
        let norm = RgbNorm::from_code(preserve);
        let (tables, coeffs_l, coeffs_ab) =
            build_commit_tables([&nodes[0], &nodes[1], &nodes[2]], kinds, mode);
        // The prophoto profile only feeds the RGB arm; other arms never
        // read it. A missing build is a backend failure (upstream's fixed
        // profile cannot fail): surface it instead of silently changing
        // colorimetry.
        let prophoto = if mode == ToneMode::Rgb {
            Some(resolve_prophoto().ok_or_else(|| {
                PipeError::Backend("tonecurve prophoto profile refused".to_owned())
            })?)
        } else {
            None
        };
        Ok(Arc::new(ToneCurveCommit {
            tables,
            coeffs_l,
            coeffs_ab,
            mode,
            unbound,
            norm,
            prophoto,
        }))
    }

    fn image_defaults(
        &self,
        _image: &ImageInfo,
        _first_instance: bool,
        _kind: PipeKind,
    ) -> ImageDefaults {
        // `init` (`tonecurve.c:932-949`): L two nodes, a/b three with the
        // midpoint, monotone-Hermite, RGB-linked, unbound a/b, average
        // preservation. Disabled by default: upstream never assigns
        // `default_enabled` (it stays FALSE from `imageop.c:404`), unlike
        // the always-on colorin/colorout pair.
        fn floats(pairs: &[(f64, f64)]) -> Value {
            Value::from_iter(pairs.iter().flat_map(|&(x, y)| [Value::from(x), Value::from(y)]))
        }
        let nodes_l = floats(&[(0.0, 0.0), (1.0, 1.0)]);
        let nodes_ab = floats(&[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)]);
        let mut params = Map::new();
        for (name, nodes) in [
            ("curve_nodes_l", &nodes_l),
            ("curve_nodes_a", &nodes_ab),
            ("curve_nodes_b", &nodes_ab),
        ] {
            params.insert(
                name.to_owned(),
                serde_json::json!({"type": "floats", "value": nodes}),
            );
        }
        for (name, value) in [
            ("curve_type_l", 2),
            ("curve_type_a", 2),
            ("curve_type_b", 2),
            ("tonecurve_autoscale", 3),
            ("unbound_ab", 1),
            ("preserve_colors", 3),
        ] {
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
        let Some(commit) = data.downcast_ref::<ToneCurveCommit>() else {
            return Err(PipeError::Backend(
                "tonecurve opened a foreign commit".to_owned(),
            ));
        };
        if input.channels() != 4 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "tonecurve needs 4 channels, got {} in and {} out",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y
        {
            return Err(PipeError::RoiMismatch(format!(
                "tonecurve needs equal shapes and origins, got {rin:?} in and {rout:?} out"
            )));
        }
        let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("tonecurve height {} overflows", rout.height))
        })?;
        let width = usize::try_from(rout.width.max(0)).map_err(|_| {
            PipeError::RoiMismatch(format!("tonecurve width {} overflows", rout.width))
        })?;
        let row_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("tonecurve row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize| -> bool {
            row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        };
        if !fits(input.stride(), input.as_slice().len())
            || !fits(output.stride(), output.as_mut_slice().len())
        {
            return Err(PipeError::RoiMismatch(
                "tonecurve tile overruns its planes".to_owned(),
            ));
        }
        // Extrapolation limits (`tonecurve.c:390-394`): one array in L /
        // a-right / a-left / b-right / b-left order, so the five
        // near-identical upstream `xm_*` names never share a scope
        // (clippy `similar_names`).
        let xm = [
            1.0 / commit.coeffs_l[0],
            1.0 / commit.coeffs_ab[0],
            1.0 - 1.0 / commit.coeffs_ab[3],
            1.0 / commit.coeffs_ab[6],
            1.0 - 1.0 / commit.coeffs_ab[9],
        ];
        // `low_approximation = table_L[(int)(0.01f * 0x10000ul)]`
        // (`:395`): `(int)(655.36)` truncates to 655.
        let low_approximation = commit.tables[0][655];
        let tables = &commit.tables;
        let coeffs_l = commit.coeffs_l;
        let coeffs_ab = commit.coeffs_ab;
        let mode = commit.mode;
        let unbound = commit.unbound;
        let norm = commit.norm;
        let prophoto = commit.prophoto.as_ref();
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
                for (slot, pixel) in pairs {
                    let l_in = pixel[0] / 100.0;
                    slot[0] = curve_l(&tables[0], coeffs_l, xm[0], l_in);
                    match mode {
                        ToneMode::Manual => {
                            let a_in = (pixel[1] + 128.0) / 256.0;
                            let b_in = (pixel[2] + 128.0) / 256.0;
                            if unbound {
                                // Two-sided extrapolation with x-axis
                                // mirroring on the left (`:424-431`);
                                // limits ride `xm[1..]` (a-right / a-left /
                                // b-right / b-left).
                                slot[1] = if a_in > xm[1] {
                                    eval_exp(
                                        [
                                            coeffs_ab[0],
                                            coeffs_ab[1],
                                            coeffs_ab[2],
                                        ],
                                        a_in,
                                    )
                                } else if a_in < xm[2] {
                                    eval_exp(
                                        [
                                            coeffs_ab[3],
                                            coeffs_ab[4],
                                            coeffs_ab[5],
                                        ],
                                        1.0 - a_in,
                                    )
                                } else {
                                    tables[1][table_index(a_in)]
                                };
                                slot[2] = if b_in > xm[3] {
                                    eval_exp(
                                        [
                                            coeffs_ab[6],
                                            coeffs_ab[7],
                                            coeffs_ab[8],
                                        ],
                                        b_in,
                                    )
                                } else if b_in < xm[4] {
                                    eval_exp(
                                        [
                                            coeffs_ab[9],
                                            coeffs_ab[10],
                                            coeffs_ab[11],
                                        ],
                                        1.0 - b_in,
                                    )
                                } else {
                                    tables[2][table_index(b_in)]
                                };
                            } else {
                                // Old-style clamping lookup (`:414-418`).
                                slot[1] = tables[1][table_index(a_in)];
                                slot[2] = tables[2][table_index(b_in)];
                            }
                        }
                        ToneMode::Lab => {
                            // Compressed-luminance saturation (`:441-448`):
                            // the numerator is the scaled `out_L`, the
                            // denominator the undivided input L.
                            if l_in > 0.01 {
                                slot[1] = pixel[1] * slot[0] / pixel[0];
                                slot[2] = pixel[2] * slot[0] / pixel[0];
                            } else {
                                slot[1] = pixel[1] * low_approximation;
                                slot[2] = pixel[2] * low_approximation;
                            }
                        }
                        ToneMode::Xyz => {
                            // Lab → XYZ, every lane through the L
                            // table, back to Lab (`:452-458`): the
                            // reconversion overwrites L too (the entry
                            // `slot[0]` write above read the rewritten
                            // table and is discarded here).
                            let xyz = lab_to_xyz([pixel[0], pixel[1], pixel[2], 0.0]);
                            let mut mapped = [0.0f32; 4];
                            for (target, value) in mapped.iter_mut().zip(xyz).take(3) {
                                *target = curve_l(&tables[0], coeffs_l, xm[0], value);
                            }
                            let lab = xyz_to_lab(mapped);
                            slot[0] = lab[0];
                            slot[1] = lab[1];
                            slot[2] = lab[2];
                        }
                        ToneMode::Rgb => {
                            // Lab → prophoto, ratio or per-lane table,
                            // back to Lab (`:461-484`): same overwrite as
                            // the XYZ arm.
                            let (mut rgb, _) =
                                lab_to_prophoto([pixel[0], pixel[1], pixel[2], 0.0]);
                            if norm == RgbNorm::None {
                                for lane in rgb.iter_mut().take(3) {
                                    *lane = curve_l(&tables[0], coeffs_l, xm[0], *lane);
                                }
                            } else {
                                let lum = profile::rgb_norm(
                                    [rgb[0], rgb[1], rgb[2], 0.0],
                                    norm,
                                    prophoto,
                                );
                                let mut ratio = 1.0;
                                if lum > 0.0 {
                                    let curve_lum =
                                        curve_l(&tables[0], coeffs_l, xm[0], lum);
                                    ratio = curve_lum / lum;
                                }
                                for lane in rgb.iter_mut().take(3) {
                                    *lane *= ratio;
                                }
                            }
                            let lab = prophoto_to_lab(rgb);
                            slot[0] = lab[0];
                            slot[1] = lab[1];
                            slot[2] = lab[2];
                        }
                    }
                    slot[3] = pixel[3];
                }
            },
        )?;
        Ok(())
    }
}
