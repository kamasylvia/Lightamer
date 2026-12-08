// SPDX-License-Identifier: GPL-3.0-or-later
//! `rgbcurve` against the verbatim upstream oracle: shipped defaults, the
//! commit tables and fits, the forward/backward middle-grey pair, the
//! power fit, and the three process arms over synthetic float tiles.
//! Bitwise.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::unreadable_literal)]
use std::ffi::c_int;

use lightamer_color::curve::{Curve, SplineType};
use lightamer_color::profile::{
    self, BuiltinProfile, ProfileInfo, builtin_profile, estimate_exp, profile_info,
    uncompensate_middle_grey,
};
use lightamer_iop_display::modules::rgbcurve::sample_channel;
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_oracle as oracle;
use serde_json::{Map, Value};

const SPLINES: [(u32, SplineType); 3] = [
    (0, SplineType::CubicSpline),
    (1, SplineType::CatmullRom),
    (2, SplineType::MonotoneHermite),
];

/// Eight node groups, mirroring the sampler gate (identity, S, dense-20,
/// uneven, ends off 0/1, out-of-range y, diagonal, mid-flat).
fn node_groups() -> Vec<Vec<(f32, f32)>> {
    let mut dense = Vec::with_capacity(20);
    for i in 0u16..20 {
        let x = f32::from(i) / 19.0;
        dense.push((x, x.powf(1.2)));
    }
    vec![
        vec![(0.0, 0.0), (1.0, 1.0)],
        vec![(0.0, 0.0), (0.3, 0.2), (0.7, 0.8), (1.0, 1.0)],
        dense,
        vec![
            (0.0, 0.0),
            (0.1, 0.15),
            (0.15, 0.1),
            (0.6, 0.7),
            (0.9, 0.85),
            (1.0, 1.0),
        ],
        vec![(0.1, 0.0), (0.9, 1.0)],
        vec![(0.0, 0.0), (0.5, 1.2), (1.0, -0.2)],
        vec![(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)],
        vec![(0.0, 0.0), (0.3, 0.5), (0.7, 0.5), (1.0, 1.0)],
    ]
}

/// Pads one channel's nodes into the oracle's fixed 20-slot layout.
fn pad(nodes: &[(f32, f32)]) -> [[f32; 2]; 20] {
    let mut out = [[0.0f32; 2]; 20];
    for (k, &(x, y)) in nodes.iter().enumerate() {
        out[k] = [x, y];
    }
    out
}

fn linear_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::LinearRec2020).expect("linear profile");
    profile_info(&profile, profile::LUT_SAMPLES).expect("matrix profile")
}

fn srgb_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::Srgb).expect("srgb profile");
    profile_info(&profile, profile::LUT_SAMPLES).expect("matrix profile")
}

/// Mirrors the sampler gate: the oracle's input/output-leg profile built
/// from the same `ProfileInfo` the Rust side resolves.
fn to_curve_profile(info: &ProfileInfo, output: bool) -> oracle::CurveProfile {
    let (luts, coeffs) = if output {
        (&info.lut_out, &info.unbounded_out)
    } else {
        (&info.lut_in, &info.unbounded_in)
    };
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
        luts: luts.clone(),
        coeffs: *coeffs,
        lutsize: c_int::try_from(info.lutsize).expect("lutsize fits"),
        nonlinear: info.nonlinearlut,
    }
}

fn table_index(x: f32) -> usize {
    ((x * 65536.0) as usize).min(0xffff)
}

/// Independent re-derivation of one channel's table and fit through the
/// public color API: what the module's commit must reproduce bitwise.
fn rust_channel(
    kind: SplineType,
    nodes: &[(f32, f32)],
    compensate: bool,
    work: Option<&ProfileInfo>,
) -> (Vec<f32>, [f32; 3]) {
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
    let table: Vec<f32> = Curve::new(kind, source)
        .expect("valid nodes")
        .sample()
        .expect("samples")
        .iter()
        .map(|&s| f32::from(s) * (1.0f32 / 65536.0))
        .collect();
    let xm = source[source.len() - 1].0;
    let xs = [0.7 * xm, 0.8 * xm, 0.9 * xm, xm];
    let ys = [
        table[table_index(0.7 * xm)],
        table[table_index(0.8 * xm)],
        table[table_index(0.9 * xm)],
        table[table_index(xm)],
    ];
    (table, estimate_exp(&xs, &ys))
}

/// Builds the module's param map from one node group: every channel reads
/// the same nodes, `num` counts them.
fn commit_params(
    nodes: &[(f32, f32)],
    codes: [i32; 3],
    autoscale: i32,
    compensate: bool,
    preserve: i32,
) -> Map<String, Value> {
    let floats: Vec<Value> = nodes
        .iter()
        .flat_map(|&(x, y)| [Value::from(x), Value::from(y)])
        .collect();
    let mut map = Map::new();
    for name in ["curve_nodes_r", "curve_nodes_g", "curve_nodes_b"] {
        map.insert(
            name.to_owned(),
            serde_json::json!({"type": "floats", "value": floats}),
        );
    }
    for (name, code) in [
        ("curve_type_r", codes[0]),
        ("curve_type_g", codes[1]),
        ("curve_type_b", codes[2]),
        ("curve_autoscale", autoscale),
        ("preserve_colors", preserve),
    ] {
        map.insert(
            name.to_owned(),
            serde_json::json!({"type": "int", "value": code}),
        );
    }
    map.insert(
        "compensate_middle_grey".to_owned(),
        serde_json::json!({"type": "bool", "value": compensate}),
    );
    map
}

fn commit_of(
    params: &Map<String, Value>,
    work: lightamer_iop_traits::WorkProfile,
) -> lightamer_iop_traits::CommitData {
    let module =
        lightamer_iop_display::lookup_implemented("rgbcurve").expect("rgbcurve implemented");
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
        lightamer_iop_display::lookup_implemented("rgbcurve").expect("rgbcurve implemented");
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
    let (nodes, num, types, autoscale, comp, preserve) = oracle::probe_rgbcurve_defaults();
    // What verbatim `init` writes: the second node to (1, 1); counts,
    // codes, and switches are untouched (their shipped values come from
    // the verbatim `$DEFAULT` annotations in `rgbcurve_params.inc`).
    assert_eq!(num, [0, 0, 0]);
    assert_eq!(types, [0, 0, 0]);
    assert_eq!((autoscale, comp, preserve), (0, 0, 0));
    for ch in nodes {
        assert_eq!(ch[1], [1.0, 1.0]);
    }
    let module =
        lightamer_iop_display::lookup_implemented("rgbcurve").expect("rgbcurve implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let defaults = module.image_defaults(&image, true, PipeKind::Full);
    // Disabled by default upstream (`default_enabled` stays FALSE); the
    // shipped params still follow the `$DEFAULT` annotations.
    assert!(!defaults.enabled);
    for name in ["curve_nodes_r", "curve_nodes_g", "curve_nodes_b"] {
        let got = lightamer_iop_traits::get_floats(&defaults.params, name).expect("nodes");
        assert_eq!(got.len(), 4);
        assert_eq!([got[0], got[1], got[2], got[3]], [0.0, 0.0, 1.0, 1.0]);
    }
    for (name, want) in [
        ("curve_type_r", 2),
        ("curve_type_g", 2),
        ("curve_type_b", 2),
        ("curve_autoscale", 0),
        ("preserve_colors", 1),
    ] {
        assert_eq!(
            lightamer_iop_traits::get_int(&defaults.params, name).expect("code"),
            want,
            "{name}"
        );
    }
    assert!(
        !lightamer_iop_traits::get_bool(&defaults.params, "compensate_middle_grey").expect("comp")
    );
}

#[test]
fn tables_and_coeffs_match_oracle() {
    let linear = linear_info();
    let srgb = srgb_info();
    let linear_out = to_curve_profile(&linear, true);
    let srgb_out = to_curve_profile(&srgb, true);
    for (code, kind) in SPLINES {
        let code = i32::try_from(code).expect("spline code fits");
        for nodes in node_groups() {
            for (autoscale, preserve) in [(0, 1), (1, 2)] {
                for (compensate, work, oracle_profile) in [
                    (false, None, None),
                    (false, Some(&linear as &ProfileInfo), None),
                    (true, Some(&linear as &ProfileInfo), Some(&linear_out)),
                    (true, Some(&srgb as &ProfileInfo), Some(&srgb_out)),
                ] {
                    let padded = [pad(&nodes), pad(&nodes), pad(&nodes)];
                    let n = i32::try_from(nodes.len()).expect("nodes fit");
                    let (tables, coeffs) = oracle::probe_rgbcurve_commit(
                        &padded,
                        &[n, n, n],
                        &[code, code, code],
                        autoscale,
                        i32::from(compensate),
                        preserve,
                        oracle_profile,
                    )
                    .expect("oracle commits");
                    for ch in 0..3 {
                        let (want_table, want_fit) = rust_channel(kind, &nodes, compensate, work);
                        let got_table = &tables[ch * 65536..(ch + 1) * 65536];
                        assert_eq!(got_table.len(), want_table.len());
                        for (k, (&got, &want)) in got_table.iter().zip(&want_table).enumerate() {
                            assert_eq!(
                                got.to_bits(),
                                want.to_bits(),
                                "spline {code} node {k} autoscale {autoscale} comp {compensate}"
                            );
                        }
                        assert_eq!(coeffs[ch], want_fit, "spline {code} fit");
                    }
                }
            }
        }
    }
}

#[test]
fn estimate_exp_matches_oracle() {
    for (x, y) in [
        ([0.7, 0.8, 0.9, 1.0], [0.5, 0.65, 0.8, 1.0]),
        ([0.07, 0.08, 0.09, 0.1], [0.05, 0.065, 0.08, 0.1]),
        ([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]),
        ([-0.3, -0.2, -0.1, 0.5], [0.1, 0.2, 0.3, 0.4]),
        ([0.25, 0.5, 0.75, 1.0], [0.0, 0.0, 0.0, 0.0]),
    ] {
        assert_eq!(
            estimate_exp(&x, &y),
            oracle::probe_estimate_exp(&x, &y),
            "x {x:?} y {y:?}"
        );
    }
}

#[test]
fn compensate_matches_oracle() {
    let linear = linear_info();
    let srgb = srgb_info();
    for info in [&linear, &srgb] {
        // Forward compensation decodes, so the oracle takes the input leg.
        let probe = to_curve_profile(info, false);
        for x in [0.0, 0.18, 0.5, 1.0] {
            assert_eq!(
                profile::compensate_middle_grey(x, info).to_bits(),
                oracle::probe_compensate(x, &probe).to_bits(),
                "x {x}"
            );
        }
    }
}

#[test]
fn process_matches_oracle() {
    use lightamer_iop_traits::WorkProfile;
    let linear = linear_info();
    let srgb = srgb_info();
    let linear_in = to_curve_profile(&linear, false);
    let linear_out = to_curve_profile(&linear, true);
    let srgb_in = to_curve_profile(&srgb, false);
    let srgb_out = to_curve_profile(&srgb, true);
    let groups = node_groups();
    // (autoscale, compensate, work, in-leg, out-leg, norms): the linked
    // norms run the full 0..6 set plus an unknown code (99 reads as
    // average, like upstream's trailing else); alpha rides every pixel.
    let norms: Vec<i32> = (0..=6).chain([99]).collect();
    for (code, _) in SPLINES {
        let code = i32::try_from(code).expect("spline code fits");
        for nodes in &groups {
            let padded = [pad(nodes), pad(nodes), pad(nodes)];
            let n = i32::try_from(nodes.len()).expect("nodes fit");
            let types = [code, code, code];
            for (autoscale, compensate, work, in_leg, out_leg) in [
                (0i32, false, WorkProfile::None, None, None),
                (
                    0,
                    false,
                    WorkProfile::Builtin(4),
                    Some(&linear_in as &oracle::CurveProfile),
                    None,
                ),
                (
                    0,
                    true,
                    WorkProfile::Builtin(4),
                    Some(&linear_in as &oracle::CurveProfile),
                    Some(&linear_out as &oracle::CurveProfile),
                ),
                (
                    0,
                    true,
                    WorkProfile::Builtin(1),
                    Some(&srgb_in as &oracle::CurveProfile),
                    Some(&srgb_out as &oracle::CurveProfile),
                ),
                (
                    1,
                    true,
                    WorkProfile::Builtin(1),
                    Some(&srgb_in as &oracle::CurveProfile),
                    Some(&srgb_out as &oracle::CurveProfile),
                ),
            ] {
                let arm_norms: Vec<i32> = if autoscale == 1 {
                    vec![2]
                } else {
                    norms.clone()
                };
                for preserve in arm_norms {
                    let params =
                        commit_params(nodes, [code, code, code], autoscale, compensate, preserve);
                    let data = commit_of(&params, work.clone());
                    // The commit leg feeds the oracle LUT derivation.
                    let commit_leg = if compensate { out_leg } else { None };
                    let (tables, coeffs) = oracle::probe_rgbcurve_commit(
                        &padded,
                        &[n, n, n],
                        &types,
                        autoscale,
                        i32::from(compensate),
                        preserve,
                        commit_leg,
                    )
                    .expect("oracle commits");
                    for (width, height, seed) in [(64usize, 48usize, 11u64), (128, 96, 77)] {
                        let input = synthetic(width, height, seed);
                        let ours = render_of(&data, &input, width as u32, height as u32);
                        let mut theirs = vec![0.0f32; input.len()];
                        oracle::probe_rgbcurve_process(
                            &tables,
                            &coeffs,
                            &padded,
                            &[n, n, n],
                            &types,
                            autoscale,
                            i32::from(compensate),
                            preserve,
                            in_leg,
                            out_leg,
                            &input,
                            &mut theirs,
                            width,
                            height,
                        );
                        assert_eq!(ours.len(), theirs.len());
                        for (k, (&got, &want)) in ours.iter().zip(&theirs).enumerate() {
                            assert_eq!(
                                got.to_bits(),
                                want.to_bits(),
                                "spline {code} autoscale {autoscale} comp {compensate} \
                                 preserve {preserve} pixel {k}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn neutral_matches_oracle_identity_path() {
    // Default params render through the same linked-LUMINANCE arm as any
    // other curve; both sides quantize identically, so the outputs match
    // bitwise (this is not a claim that the output equals the input: the
    // u16 tables quantize).
    let params = commit_params(&[(0.0, 0.0), (1.0, 1.0)], [2, 2, 2], 0, false, 1);
    let data = commit_of(&params, lightamer_iop_traits::WorkProfile::None);
    let input = synthetic(64, 48, 5);
    let ours = render_of(&data, &input, 64, 48);
    let padded = [pad(&[(0.0, 0.0), (1.0, 1.0)]); 3];
    let (tables, coeffs) =
        oracle::probe_rgbcurve_commit(&padded, &[2, 2, 2], &[2, 2, 2], 0, 0, 1, None)
            .expect("oracle commits");
    let mut theirs = vec![0.0f32; input.len()];
    oracle::probe_rgbcurve_process(
        &tables,
        &coeffs,
        &padded,
        &[2, 2, 2],
        &[2, 2, 2],
        0,
        0,
        1,
        None,
        None,
        &input,
        &mut theirs,
        64,
        48,
    );
    for (k, (&got, &want)) in ours.iter().zip(&theirs).enumerate() {
        assert_eq!(got.to_bits(), want.to_bits(), "pixel {k}");
    }
}

#[test]
fn invalid_params_are_rejected_and_invalid_curves_render_identity() {
    use lightamer_iop_traits::WorkProfile;
    // Odd-length node lists never reach the sampler.
    let mut odd = commit_params(&[(0.0, 0.0), (1.0, 1.0)], [2, 2, 2], 0, false, 1);
    odd.insert(
        "curve_nodes_r".to_owned(),
        serde_json::json!({"type": "floats", "value": [0.0, 0.0, 1.0]}),
    );
    let module =
        lightamer_iop_display::lookup_implemented("rgbcurve").expect("rgbcurve implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut state = PipeState::from_image(&image);
    assert!(
        module
            .commit(&odd, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Empty node lists never reach the sampler either.
    let mut empty = commit_params(&[(0.0, 0.0), (1.0, 1.0)], [2, 2, 2], 0, false, 1);
    empty.insert(
        "curve_nodes_g".to_owned(),
        serde_json::json!({"type": "floats", "value": []}),
    );
    assert!(
        module
            .commit(&empty, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Unknown spline codes never reach the sampler.
    let bad_type = commit_params(&[(0.0, 0.0), (1.0, 1.0)], [7, 2, 2], 0, false, 1);
    assert!(
        module
            .commit(&bad_type, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // A non-monotone channel falls back to the identity curve and still
    // commits, matching an explicit identity render pixel for pixel.
    let non_monotone = commit_params(
        &[(0.0, 0.0), (0.5, 0.7), (0.4, 0.3), (1.0, 1.0)],
        [2, 2, 2],
        0,
        false,
        1,
    );
    let identity = commit_params(&[(0.0, 0.0), (1.0, 1.0)], [2, 2, 2], 0, false, 1);
    let bad_data = commit_of(&non_monotone, WorkProfile::None);
    let good_data = commit_of(&identity, WorkProfile::None);
    let input = synthetic(64, 48, 9);
    assert_eq!(
        render_of(&bad_data, &input, 64, 48),
        render_of(&good_data, &input, 64, 48)
    );
    // Three channels never reach the pixel arms: `Plane` only carries 1 or
    // 4 channels, so the pipe cannot hand this module a 3-channel plane;
    // the `channels != 4` arm is defensive and untestable through the
    // public plane API.
}

#[test]
fn module_tables_match_oracle_directly() {
    // B11-5: the module's own `sample_channel` against the verbatim commit
    // tables and fits. `tables_and_coeffs_match_oracle` pins oracle ==
    // re-derived formula; this one pins module == oracle, so a broken
    // module table turns red here.
    let linear = linear_info();
    let srgb = srgb_info();
    let linear_out = to_curve_profile(&linear, true);
    let srgb_out = to_curve_profile(&srgb, true);
    for (code, kind) in SPLINES {
        let code = i32::try_from(code).expect("spline code fits");
        for nodes in node_groups() {
            for (autoscale, preserve) in [(0, 1), (1, 2)] {
                for (compensate, work, oracle_profile) in [
                    (false, None, None),
                    (false, Some(&linear as &ProfileInfo), None),
                    (true, Some(&linear as &ProfileInfo), Some(&linear_out)),
                    (true, Some(&srgb as &ProfileInfo), Some(&srgb_out)),
                ] {
                    let padded = [pad(&nodes), pad(&nodes), pad(&nodes)];
                    let n = i32::try_from(nodes.len()).expect("nodes fit");
                    let (tables, coeffs) = oracle::probe_rgbcurve_commit(
                        &padded,
                        &[n, n, n],
                        &[code, code, code],
                        autoscale,
                        i32::from(compensate),
                        preserve,
                        oracle_profile,
                    )
                    .expect("oracle commits");
                    for ch in 0..3 {
                        let (want_table, want_fit) =
                            sample_channel(kind, &nodes, compensate, work).expect("module samples");
                        let got_table = &tables[ch * 65536..(ch + 1) * 65536];
                        assert_eq!(got_table.len(), want_table.len());
                        for (k, (&got, &want)) in got_table.iter().zip(&want_table).enumerate() {
                            assert_eq!(
                                got.to_bits(),
                                want.to_bits(),
                                "spline {code} channel {ch} entry {k} autoscale {autoscale} comp {compensate}"
                            );
                        }
                        assert_eq!(coeffs[ch], want_fit, "spline {code} channel {ch} fit");
                    }
                }
            }
        }
    }
}
