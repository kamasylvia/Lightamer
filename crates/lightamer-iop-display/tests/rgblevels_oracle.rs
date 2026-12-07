// SPDX-License-Identifier: GPL-3.0-or-later
//! `rgblevels` against the verbatim upstream oracle: shipped defaults, the
//! commit tables and `inv_gamma` values, and the independent/linked process
//! arms over synthetic float tiles. Bitwise.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::unreadable_literal)]
use std::ffi::c_int;

use lightamer_color::profile::{self, BuiltinProfile, ProfileInfo, builtin_profile, profile_info};
use lightamer_iop_display::modules::rgblevels::compute_lut;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_oracle as oracle;
use serde_json::{Map, Value};

/// Level grids: the default triplet plus narrow, wide, asymmetric,
/// off-center-grey, and degenerate (zero-width, grey-out-of-range) shapes.
fn triplet_groups() -> Vec<[[f32; 3]; 3]> {
    let linked = |triplet: [f32; 3]| [triplet, triplet, triplet];
    vec![
        linked([0.0, 0.5, 1.0]),
        linked([0.2, 0.5, 0.8]),
        linked([0.0, 0.25, 1.0]),
        linked([0.1, 0.9, 0.95]),
        [[0.05, 0.4, 0.95], [0.1, 0.55, 0.9], [0.0, 0.6, 1.0]],
        [[0.3, 0.31, 0.32], [0.3, 0.31, 0.32], [0.3, 0.31, 0.32]],
        // Degenerate: zero-width and grey-out-of-range still commit upstream
        // (`_compute_lut` builds `inf`/out-of-range `inv_gamma` and the
        // process arms propagate IEEE values without panicking).
        linked([0.4, 0.4, 0.4]),
        linked([0.2, 0.9, 0.8]),
        linked([0.2, 0.0, 0.8]),
    ]
}

fn linear_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::LinearRec2020).expect("linear profile");
    profile_info(&profile, profile::LUT_SAMPLES).expect("matrix profile")
}

fn srgb_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::Srgb).expect("srgb profile");
    profile_info(&profile, profile::LUT_SAMPLES).expect("matrix profile")
}

/// Mirrors the rgbcurve gate: the oracle's input-leg profile built from the
/// same `ProfileInfo` the Rust side resolves.
fn to_curve_profile(info: &ProfileInfo) -> oracle::CurveProfile {
    let mut matrix_in = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            matrix_in[r * 3 + c] = info.matrix_in[r][c];
        }
    }
    let mut matrix_out_t16 = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            matrix_out_t16[r * 4 + c] = info.matrix_out_transposed[r][c];
        }
    }
    oracle::CurveProfile {
        matrix_in,
        matrix_out_t16,
        luts: info.lut_in.clone(),
        coeffs: info.unbounded_in,
        lutsize: c_int::try_from(info.lutsize).expect("lutsize fits"),
        nonlinear: info.nonlinearlut,
    }
}

/// Independent re-derivation of one channel's table and `inv_gamma` straight
/// from the upstream `_compute_lut` text (f32 arithmetic, f64 `pow`): what
/// the oracle commit must reproduce bitwise. The Rust module is pinned to
/// the same values transitively: this gate nails oracle == formula, the
/// process gate nails module == oracle end to end.
fn rust_lut(triplet: [f32; 3]) -> (Vec<f32>, f32) {
    let delta = (triplet[2] - triplet[0]) / 2.0f32;
    let mid = triplet[0] + delta;
    let tmp = (triplet[1] - mid) / delta;
    let inv_gamma = 10f64.powf(f64::from(tmp)) as f32;
    let mut table = Vec::with_capacity(65536);
    for i in 0..65536u32 {
        let percentage = f64::from(i) / 65536.0;
        table.push(percentage.powf(f64::from(inv_gamma)) as f32);
    }
    (table, inv_gamma)
}

/// Module params for one level grid: three flat `Floats` triplets plus the
/// two `Int` switches.
fn commit_params(levels: &[[f32; 3]; 3], autoscale: i32, preserve: i32) -> Map<String, Value> {
    let mut map = Map::new();
    for (name, triplet) in [
        ("levels_r", &levels[0]),
        ("levels_g", &levels[1]),
        ("levels_b", &levels[2]),
    ] {
        let floats: Vec<Value> = triplet.iter().map(|&lane| Value::from(lane)).collect();
        map.insert(
            name.to_owned(),
            serde_json::json!({"type": "floats", "value": floats}),
        );
    }
    for (name, code) in [("autoscale", autoscale), ("preserve_colors", preserve)] {
        map.insert(
            name.to_owned(),
            serde_json::json!({"type": "int", "value": code}),
        );
    }
    map
}

fn commit_of(
    params: &Map<String, Value>,
    work: lightamer_iop_traits::WorkProfile,
) -> lightamer_iop_traits::CommitData {
    let module =
        lightamer_iop_display::lookup_implemented("rgblevels").expect("rgblevels implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut state = PipeState::from_image(&image);
    state.work_profile = work;
    module
        .commit(params, &image, &mut state, PipeKind::Full)
        .expect("commit")
}

fn render_of(
    data: &lightamer_iop_traits::CommitData,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let module =
        lightamer_iop_display::lookup_implemented("rgblevels").expect("rgblevels implemented");
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let stride = usize::try_from(width).expect("width") * 4;
    let mut output = vec![f32::NAN; stride * usize::try_from(height).expect("height")];
    let plane = Plane::from_slice_channels(input, width, height, stride, 4).expect("in");
    let mut out_plane =
        PlaneMut::from_slice_channels(&mut output, width, height, stride, 4).expect("out");
    let roi = Roi::new(
        0,
        0,
        i32::try_from(width).expect("width"),
        i32::try_from(height).expect("height"),
        1.0,
    );
    let mut state = PipeState::from_image(&image);
    module
        .process(data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    output
}

/// Deterministic pseudo-random tile with out-of-range lanes: negatives,
/// unit, and above-one values on every channel, odd alphas included.
fn synthetic(width: usize, height: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let bits = (state >> 33) as f32 / (u32::MAX as f32);
        bits * 2.5 - 0.5
    };
    (0..width * height * 4).map(|_| next()).collect()
}

#[test]
fn defaults_match_oracle() {
    let (levels, autoscale, preserve) = oracle::probe_rgblevels_defaults();
    // What verbatim `init` writes: every channel `0 / 0.5 / 1`; the switches
    // are untouched (the zeroed struct reads 0, like rgbcurve's num/types).
    for channel in levels {
        assert_eq!(channel, [0.0, 0.5, 1.0]);
    }
    assert_eq!((autoscale, preserve), (0, 0));
    let module =
        lightamer_iop_display::lookup_implemented("rgblevels").expect("rgblevels implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let defaults = module.image_defaults(&image, true, PipeKind::Full);
    assert!(!defaults.enabled);
    for name in ["levels_r", "levels_g", "levels_b"] {
        let cell = defaults.params.get(name).expect("levels cell");
        assert_eq!(
            cell.get("type").and_then(|kind| kind.as_str()),
            Some("floats")
        );
        let lanes: Vec<f64> = cell
            .get("value")
            .and_then(|value| value.as_array())
            .expect("levels array")
            .iter()
            .map(|lane| lane.as_f64().expect("lane"))
            .collect();
        assert_eq!(lanes, [0.0, 0.5, 1.0]);
    }
    assert_eq!(
        defaults
            .params
            .get("autoscale")
            .and_then(|cell| cell.get("value")),
        Some(&Value::from(0)),
    );
    assert_eq!(
        defaults
            .params
            .get("preserve_colors")
            .and_then(|cell| cell.get("value")),
        Some(&Value::from(1)),
    );
}

#[test]
fn tables_match_oracle() {
    for autoscale in [0, 1] {
        for levels in triplet_groups() {
            // The linked fold reads channel 0 on both sides: the oracle
            // folds in `commit_params`, the formula folds by construction.
            let folded = if autoscale == 0 {
                [levels[0], levels[0], levels[0]]
            } else {
                levels
            };
            let (tables, inv_gamma) = oracle::probe_rgblevels_commit(autoscale, 1, &levels);
            for ch in 0..3 {
                let (want_table, want_gamma) = rust_lut(folded[ch]);
                assert!(
                    want_gamma.to_bits() == inv_gamma[ch].to_bits()
                        || (want_gamma.is_nan() && inv_gamma[ch].is_nan()),
                    "autoscale {autoscale} channel {ch}"
                );
                let got_table = &tables[ch * 65536..(ch + 1) * 65536];
                for (k, (&got, &want)) in got_table.iter().zip(&want_table).enumerate() {
                    assert!(
                        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                        "autoscale {autoscale} channel {ch} entry {k}"
                    );
                }
            }
        }
    }
}

#[test]
fn process_matches_oracle() {
    use lightamer_iop_traits::WorkProfile;
    let linear = linear_info();
    let srgb = srgb_info();
    let linear_profile = to_curve_profile(&linear);
    let srgb_profile = to_curve_profile(&srgb);
    // (autoscale, work, oracle profile, norms): linked arms run the full
    // 0..6 norm set plus an unknown code (99 reads as average, like
    // upstream's trailing else); independent arms fix luminance.
    let norms: Vec<i32> = (0..=6).chain([99]).collect();
    // Zero-width triplets stay out of the pixel gate: `(int)` of an
    // infinite percentage is undefined in C (the module documents the
    // saturating deviation), while the tables gate above pins the same
    // triplets through the deterministic `pow` legs. Grey-out-of-range
    // triplets stay in (finite `mult`, deterministic everywhere).
    for levels in triplet_groups()
        .into_iter()
        .filter(|grid| grid.iter().all(|triplet| triplet[0] < triplet[2]))
    {
        for (autoscale, work, oracle_profile) in [
            (0i32, WorkProfile::None, None),
            (
                0,
                WorkProfile::Builtin(4),
                Some(&linear_profile as &oracle::CurveProfile),
            ),
            (
                0,
                WorkProfile::Builtin(1),
                Some(&srgb_profile as &oracle::CurveProfile),
            ),
            (1, WorkProfile::None, None),
            (
                1,
                WorkProfile::Builtin(4),
                Some(&linear_profile as &oracle::CurveProfile),
            ),
        ] {
            let arm_norms: Vec<i32> = if autoscale == 1 {
                vec![0, 1]
            } else {
                norms.clone()
            };
            for preserve in arm_norms {
                let params = commit_params(&levels, autoscale, preserve);
                let data = commit_of(&params, work.clone());
                for (width, height, seed) in [(64usize, 48usize, 11u64), (128, 96, 77)] {
                    let input = synthetic(width, height, seed);
                    let ours = render_of(&data, &input, width as u32, height as u32);
                    // The independent arm leaves alpha unwritten upstream;
                    // the probe documents in-place equivalence, so the
                    // expected buffer starts as the input.
                    let mut theirs = input.clone();
                    oracle::probe_rgblevels_process(
                        autoscale,
                        preserve,
                        &levels,
                        oracle_profile,
                        &input,
                        &mut theirs,
                        width,
                        height,
                    );
                    assert_eq!(ours.len(), theirs.len());
                    for (k, (&got, &want)) in ours.iter().zip(&theirs).enumerate() {
                        assert!(
                            got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                            "autoscale {autoscale} preserve {preserve} pixel {k}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn default_renders_identity_path() {
    use lightamer_iop_traits::WorkProfile;
    // Default params render through the linked-LUMINANCE arm; both sides
    // quantize identically, so the outputs match bitwise (this is not a
    // claim that the output equals the input: the float tables round).
    let levels = [[0.0f32, 0.5, 1.0]; 3];
    let params = commit_params(&levels, 0, 1);
    let data = commit_of(&params, WorkProfile::None);
    let input = synthetic(64, 48, 5);
    let ours = render_of(&data, &input, 64, 48);
    let mut theirs = input.clone();
    oracle::probe_rgblevels_process(0, 1, &levels, None, &input, &mut theirs, 64, 48);
    for (k, (&got, &want)) in ours.iter().zip(&theirs).enumerate() {
        assert!(
            got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
            "pixel {k}"
        );
    }
}

#[test]
fn invalid_params_are_rejected() {
    let module =
        lightamer_iop_display::lookup_implemented("rgblevels").expect("rgblevels implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut state = PipeState::from_image(&image);
    // Bad autoscale codes never reach the fold.
    let bad_mode = commit_params(&[[0.0, 0.5, 1.0]; 3], 2, 1);
    assert!(
        module
            .commit(&bad_mode, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Triplets must be exactly three finite lanes.
    let mut short = commit_params(&[[0.0, 0.5, 1.0]; 3], 0, 1);
    short.insert(
        "levels_r".to_owned(),
        serde_json::json!({"type": "floats", "value": [0.0, 0.5]}),
    );
    assert!(
        module
            .commit(&short, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // `f64::INFINITY` cannot ride a JSON wire (`json!` folds it to null),
    // so the finite-lane check in `opt_levels` is defensive: the wire
    // already refuses it.
    // Unknown preservation codes read as average (upstream's trailing else),
    // so the commit accepts them.
    let unknown_norm = commit_params(&[[0.0, 0.5, 1.0]; 3], 0, 99);
    assert!(
        module
            .commit(&unknown_norm, &image, &mut state, PipeKind::Full)
            .is_ok()
    );
    // Degenerate triplets commit (the settings layer refuses them, the
    // commit itself never does) and render without panicking.
    let degenerate = commit_params(&[[0.4, 0.4, 0.4]; 3], 1, 1);
    let data = module
        .commit(&degenerate, &image, &mut state, PipeKind::Full)
        .expect("degenerate commits");
    let input = synthetic(64, 48, 9);
    let _ = render_of(&data, &input, 64, 48);
    // Unequal shapes never reach the pixel arms.
    let good = commit_params(&[[0.0, 0.5, 1.0]; 3], 0, 1);
    let good_data = commit_of(&good, lightamer_iop_traits::WorkProfile::None);
    let stride = 64 * 4;
    let plane = Plane::from_slice_channels(&input, 64, 48, stride, 4).expect("in");
    let mut output = vec![0.0f32; stride * 48];
    let mut out_plane = PlaneMut::from_slice_channels(&mut output, 64, 48, stride, 4).expect("out");
    let roi_in = Roi::new(0, 0, 64, 48, 1.0);
    let roi_out = Roi::new(0, 0, 32, 48, 1.0);
    let mut run_state = PipeState::from_image(&image);
    assert!(
        module
            .process(
                &good_data,
                &plane,
                &mut out_plane,
                roi_in,
                roi_out,
                &mut run_state
            )
            .is_err()
    );
}

#[test]
fn module_tables_match_oracle_directly() {
    // B11-4: the module's own `compute_lut` against the verbatim commit
    // tables. `tables_match_oracle` pins oracle == re-derived formula; this
    // one pins module == oracle, so a broken module table turns red here.
    for autoscale in [0, 1] {
        for levels in triplet_groups() {
            // The linked fold reads channel 0 on both sides: the oracle
            // folds in `commit_params`, the module folds by construction.
            let folded = if autoscale == 0 {
                [levels[0], levels[0], levels[0]]
            } else {
                levels
            };
            let (tables, inv_gamma) = oracle::probe_rgblevels_commit(autoscale, 1, &levels);
            for ch in 0..3 {
                let (want_table, want_gamma) = compute_lut(folded[ch]);
                assert!(
                    want_gamma.to_bits() == inv_gamma[ch].to_bits()
                        || (want_gamma.is_nan() && inv_gamma[ch].is_nan()),
                    "autoscale {autoscale} channel {ch}"
                );
                let got_table = &tables[ch * 65536..(ch + 1) * 65536];
                for (k, (&got, &want)) in got_table.iter().zip(&want_table).enumerate() {
                    assert!(
                        got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                        "autoscale {autoscale} channel {ch} entry {k}"
                    );
                }
            }
        }
    }
}
