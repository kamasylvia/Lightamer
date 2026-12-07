// SPDX-License-Identifier: GPL-3.0-or-later
//! `tonecurve` against the verbatim upstream oracle: shipped defaults, the
//! commit tables and fifteen extrapolation fits, and the four process arms
//! over synthetic Lab float tiles. Bitwise.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
#![allow(clippy::too_many_lines, clippy::unreadable_literal)]
use std::ffi::c_int;

use lightamer_color::profile::{self, BuiltinProfile, ProfileInfo, builtin_profile, profile_info};
use lightamer_iop_display::modules::tonecurve::{ToneMode, build_commit_tables};
use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_oracle as oracle;
use serde_json::{Map, Value};

/// Prophoto profile the module resolves internally for the RGB arm; the
/// oracle probe is fed the same construction.
fn prophoto_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::ProPhotoRgb).expect("prophoto profile");
    profile_info(&profile, profile::LUT_SAMPLES).expect("matrix profile")
}

/// Mirrors the rgblevels gate: the oracle's input-leg profile built from the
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
/// Node groups per channel: the shipped defaults, an L S-curve, dense
/// uneven channels, and last-node-off-unity channels.
fn node_groups() -> Vec<[[(f32, f32); 4]; 3]> {
    let ident3 = [(0.0f32, 0.0f32), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)];
    let ident2 = [(0.0f32, 0.0f32), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)];
    let dense_l = [(0.0f32, 0.0f32), (0.33, 0.3), (0.66, 0.7), (1.0, 1.0)];
    vec![
        // Defaults shape: L 2 nodes, a/b 3 nodes, identity.
        [ident2, ident3, ident3],
        // L S-curve, a/b identity.
        [
            [(0.0, 0.0), (0.4, 0.3), (0.6, 0.7), (1.0, 1.0)],
            ident3,
            ident3,
        ],
        // Dense uneven L, wavy a, flat b tail.
        [
            dense_l,
            [(0.0, 0.0), (0.25, 0.3), (0.75, 0.7), (1.0, 1.0)],
            [(0.0, 0.2), (0.5, 0.5), (1.0, 0.8), (0.0, 0.0)],
        ],
        // Last node off unity on every channel.
        [
            [(0.0, 0.0), (0.45, 0.4), (0.9, 0.92), (0.0, 0.0)],
            [(0.0, 0.1), (0.5, 0.5), (0.85, 0.9), (0.0, 0.0)],
            [(0.1, 0.0), (0.5, 0.55), (0.9, 1.0), (0.0, 0.0)],
        ],
    ]
}

/// Node counts per group (entries past the count are padding).
fn group_counts() -> Vec<[i32; 3]> {
    vec![[2, 3, 3], [4, 3, 3], [4, 4, 3], [3, 3, 3]]
}

/// Spline code sets: three uniform plus one mixed.
fn type_sets() -> Vec<[i32; 3]> {
    vec![[2, 2, 2], [0, 0, 0], [1, 1, 1], [0, 1, 2]]
}

/// Packs one group's nodes into the fixed exchange shape plus counts.
fn pack(group: [[(f32, f32); 4]; 3], counts: [i32; 3]) -> (oracle::ToneNodes, [i32; 3]) {
    let mut nodes = [[[0.0f32; 2]; oracle::TONECURVE_MAX_NODES]; oracle::TONECURVE_CHANNELS];
    for (ch, channel) in group.iter().enumerate() {
        for (k, &(x, y)) in channel.iter().enumerate().take(counts[ch] as usize) {
            nodes[ch][k] = [x, y];
        }
    }
    (nodes, counts)
}

/// Rust-side copies of the packed exchange shape (only the first `num[ch]`
/// pairs are live, like upstream).
fn copies(nodes: &oracle::ToneNodes, num: &[i32; 3]) -> [Vec<(f32, f32)>; 3] {
    [
        nodes[0][..num[0] as usize]
            .iter()
            .map(|&[x, y]| (x, y))
            .collect(),
        nodes[1][..num[1] as usize]
            .iter()
            .map(|&[x, y]| (x, y))
            .collect(),
        nodes[2][..num[2] as usize]
            .iter()
            .map(|&[x, y]| (x, y))
            .collect(),
    ]
}

/// Module params for one node group: three `Floats` node lists plus the
/// three codes and three switches.
fn commit_params(
    group: [[(f32, f32); 4]; 3],
    counts: [i32; 3],
    types: [i32; 3],
    autoscale: i32,
    unbound: i32,
    preserve: i32,
) -> Map<String, Value> {
    fn floats(nodes: &[(f32, f32)]) -> Value {
        let flat: Vec<Value> = nodes
            .iter()
            .flat_map(|&(x, y)| [Value::from(x), Value::from(y)])
            .collect();
        json_like_floats(&flat)
    }
    fn json_like_floats(flat: &[Value]) -> Value {
        serde_json::json!({"type": "floats", "value": flat})
    }
    let mut map = Map::new();
    for (name, channel, count) in [
        ("curve_nodes_l", &group[0], counts[0]),
        ("curve_nodes_a", &group[1], counts[1]),
        ("curve_nodes_b", &group[2], counts[2]),
    ] {
        map.insert(name.to_owned(), floats(&channel[..count as usize]));
    }
    for (name, code) in [
        ("curve_type_l", types[0]),
        ("curve_type_a", types[1]),
        ("curve_type_b", types[2]),
        ("tonecurve_autoscale", autoscale),
        ("unbound_ab", unbound),
        ("preserve_colors", preserve),
    ] {
        map.insert(
            name.to_owned(),
            serde_json::json!({"type": "int", "value": code}),
        );
    }
    map
}

fn kinds_of(types: [i32; 3]) -> [lightamer_color::curve::SplineType; 3] {
    types.map(|code| {
        lightamer_color::curve::SplineType::from_code(code as u32).expect("spline code")
    })
}

fn mode_of(code: i32) -> ToneMode {
    match code {
        0 => ToneMode::Manual,
        1 => ToneMode::Lab,
        2 => ToneMode::Xyz,
        3 => ToneMode::Rgb,
        _ => unreachable!("gate only feeds 0..=3"),
    }
}

fn commit_of(
    params: &Map<String, Value>,
    work: lightamer_iop_traits::WorkProfile,
) -> lightamer_iop_traits::CommitData {
    let module =
        lightamer_iop_display::lookup_implemented("tonecurve").expect("tonecurve implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Lab);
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
        lightamer_iop_display::lookup_implemented("tonecurve").expect("tonecurve implemented");
    let image = ImageInfo::new(width, height, ColorSpace::Lab);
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

/// Deterministic pseudo-random Lab tile with out-of-range lanes: L straddles
/// the 0.01 low gate and the extrapolation limit, a/b straddle `[0, 1]` in
/// lookup units, every alpha odd.
fn synthetic(width: usize, height: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let mut next = |lo: f32, hi: f32| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let bits = (state >> 33) as f32 / (u32::MAX as f32);
        lo + bits * (hi - lo)
    };
    let mut out = Vec::with_capacity(width * height * 4);
    for k in 0..width * height {
        let lane = k % 7;
        let l = match lane {
            0 => next(-5.0, 0.5),
            1 => next(0.5, 1.5),
            2 => next(90.0, 160.0),
            _ => next(0.0, 100.0),
        };
        let a = match lane {
            3 => next(-200.0, -130.0),
            4 => next(130.0, 200.0),
            _ => next(-128.0, 127.0),
        };
        let b = match lane {
            5 => next(-200.0, -130.0),
            6 => next(130.0, 200.0),
            _ => next(-128.0, 127.0),
        };
        out.push(l);
        out.push(a);
        out.push(b);
        out.push(next(-1.0, 2.0));
    }
    out
}

#[test]
fn defaults_match_oracle() {
    let (nodes, num, _types, _autoscale, _unbound, _preserve) = oracle::probe_tonecurve_defaults();
    // What verbatim `init` writes: only the node values (num 2/3/3 plus
    // L/a/b slots; the type/mode/unbound/preserve switches stay zero in
    // the zeroed stack struct and ride the `$DEFAULT` comments, the rgbcurve
    // `$DEFAULT` precedent). The Rust shipped defaults carry the rest.
    assert_eq!(num, [2, 3, 3]);
    assert_eq!(nodes[0][0], [0.0, 0.0]);
    assert_eq!(nodes[0][1], [1.0, 1.0]);
    for channel in nodes.iter().skip(1) {
        assert_eq!(channel[0], [0.0, 0.0]);
        assert_eq!(channel[1], [0.5, 0.5]);
        assert_eq!(channel[2], [1.0, 1.0]);
    }
    // The Rust shipped defaults carry the `$DEFAULT` comment values the
    // verbatim `init` never writes: type 2, RGB-linked, unbound, average.
    let shipped = [2, 2, 2, 3, 1, 3];
    let module =
        lightamer_iop_display::lookup_implemented("tonecurve").expect("tonecurve implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Lab);
    let defaults = module.image_defaults(&image, true, PipeKind::Full);
    assert!(!defaults.enabled);
    let params = defaults.params;
    for (name, want) in [
        ("curve_type_l", shipped[0]),
        ("curve_type_a", shipped[1]),
        ("curve_type_b", shipped[2]),
        ("tonecurve_autoscale", shipped[3]),
        ("unbound_ab", shipped[4]),
        ("preserve_colors", shipped[5]),
    ] {
        let got = params
            .get(name)
            .expect("switch cell")
            .get("value")
            .expect("int value")
            .as_i64()
            .expect("int");
        assert_eq!(got, i64::from(want), "{name}");
    }
}

#[test]
fn tables_and_fits_match_oracle() {
    // The Lab arm shares the independent tables (saturation is a process
    // affair), so mode 1 is covered by the process gate; the table gate
    // runs modes 0/2/3.
    for (gi, group) in node_groups().into_iter().enumerate() {
        let counts = group_counts()[gi];
        let (nodes, num) = pack(group, counts);
        for types in type_sets() {
            for mode in [0, 2, 3] {
                let (tables, coeffs_l, coeffs_ab) =
                    oracle::probe_tonecurve_commit(&nodes, &num, &types, mode, 1, 3)
                        .expect("oracle commit");
                let kinds = kinds_of(types);
                let owned = copies(&nodes, &num);
                let (ours, ours_l, ours_ab) =
                    build_commit_tables([&owned[0], &owned[1], &owned[2]], kinds, mode_of(mode));
                for (ch, table) in tables.as_chunks::<65536>().0.iter().enumerate() {
                    assert_eq!(ours[ch].len(), 65536);
                    for (k, (&got, &want)) in ours[ch].iter().zip(table.iter()).enumerate() {
                        assert!(
                            got.to_bits() == want.to_bits(),
                            "mode {mode} types {types:?} group {gi} ch {ch} k {k}"
                        );
                    }
                }
                assert_eq!(ours_l, coeffs_l);
                assert_eq!(ours_ab, coeffs_ab);
            }
        }
    }
}

#[test]
fn process_matches_oracle() {
    let prophoto = prophoto_info();
    let profile = to_curve_profile(&prophoto);
    // (mode, unbound, norms): the independent arm runs both unbound legs;
    // linked arms run luminance plus the unknown-code fallback (99 reads as
    // average, like upstream's trailing else).
    let arms: Vec<(i32, i32, Vec<i32>)> = vec![
        (0, 0, vec![3]),
        (0, 1, vec![3]),
        (1, 1, vec![3]),
        (2, 1, vec![3]),
        (3, 1, vec![0, 1, 3, 99]),
    ];
    for (gi, group) in node_groups().into_iter().enumerate() {
        let counts = group_counts()[gi];
        let (nodes, num) = pack(group, counts);
        for types in type_sets() {
            for (mode, unbound, norms) in &arms {
                for preserve in norms {
                    let (tables, coeffs_l, coeffs_ab) = oracle::probe_tonecurve_commit(
                        &nodes, &num, &types, *mode, *unbound, *preserve,
                    )
                    .expect("oracle commit");
                    let oracle_profile = if *mode == 3 { Some(&profile) } else { None };
                    let params = commit_params(group, counts, types, *mode, *unbound, *preserve);
                    let data = commit_of(&params, lightamer_iop_traits::WorkProfile::None);
                    // The module commit rebuilds the same tables the gate
                    // compared above; the pixel gate pins commit+process end
                    // to end through the sealed commit product.
                    let _ = (tables, coeffs_l, coeffs_ab);
                    for (width, height, seed) in [(64usize, 48usize, 11u64), (128, 96, 77)] {
                        let input = synthetic(width, height, seed);
                        let ours = render_of(&data, &input, width as u32, height as u32);
                        let mut theirs = input.clone();
                        oracle::probe_tonecurve_process(
                            &nodes,
                            &num,
                            &types,
                            *mode,
                            *unbound,
                            *preserve,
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
                                "mode {mode} unbound {unbound} preserve {preserve} pixel {k}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn default_renders_identity_path() {
    // The Rust shipped defaults (type 2, RGB-linked, unbound, average) are
    // what the default render exercises; the oracle probe takes the same.
    let prophoto = prophoto_info();
    let default_profile = to_curve_profile(&prophoto);
    let (mut nodes, mut num, mut types, autoscale, unbound, preserve) =
        ([[[0.0f32; 2]; 20]; 3], [2, 3, 3], [2, 2, 2], 3, 1, 3);
    for (ch, channel) in nodes.iter_mut().enumerate() {
        let count = if ch == 0 { 2 } else { 3 };
        for (k, slot) in channel.iter_mut().take(count).enumerate() {
            let (x, y) = if ch == 0 {
                if k == 0 { (0.0f32, 0.0f32) } else { (1.0, 1.0) }
            } else if k == 0 {
                (0.0f32, 0.0f32)
            } else if k == 1 {
                (0.5, 0.5)
            } else {
                (1.0, 1.0)
            };
            *slot = [x, y];
        }
        num[ch] = count as i32;
        types[ch] = 2;
    }
    let params = commit_params(
        [
            [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [2, 3, 3],
        [2, 2, 2],
        3,
        1,
        3,
    );
    let data = commit_of(&params, lightamer_iop_traits::WorkProfile::None);
    for (width, height, seed) in [(64usize, 48usize, 11u64), (128, 96, 77)] {
        let input = synthetic(width, height, seed);
        let ours = render_of(&data, &input, width as u32, height as u32);
        let mut theirs = input.clone();
        oracle::probe_tonecurve_process(
            &nodes,
            &num,
            &types,
            autoscale,
            unbound,
            preserve,
            Some(&default_profile),
            &input,
            &mut theirs,
            width,
            height,
        );
        assert_eq!(ours.len(), theirs.len());
        for (k, (&got, &want)) in ours.iter().zip(&theirs).enumerate() {
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "default pixel {k}"
            );
        }
    }
}

#[test]
fn invalid_params_are_rejected() {
    let module =
        lightamer_iop_display::lookup_implemented("tonecurve").expect("tonecurve implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Lab);
    let mut state = PipeState::from_image(&image);
    // Odd-length nodes refuse.
    let mut bad = commit_params(
        [
            [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [2, 3, 3],
        [2, 2, 2],
        3,
        1,
        3,
    );
    if let Some(cell) = bad.get_mut("curve_nodes_l") {
        *cell = serde_json::json!({"type": "floats", "value": [0.0, 0.0, 1.0]});
    }
    assert!(
        module
            .commit(&bad, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Bad spline code refuses.
    let mut bad_type = commit_params(
        [
            [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [2, 3, 3],
        [9, 2, 2],
        3,
        1,
        3,
    );
    let _ = &mut bad_type;
    assert!(
        module
            .commit(&bad_type, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Bad mode refuses.
    let bad_mode = commit_params(
        [
            [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [2, 3, 3],
        [2, 2, 2],
        7,
        1,
        3,
    );
    assert!(
        module
            .commit(&bad_mode, &image, &mut state, PipeKind::Full)
            .is_err()
    );
    // Unknown preserve code is accepted (reads as average upstream).
    let unknown_norm = commit_params(
        [
            [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [2, 3, 3],
        [2, 2, 2],
        3,
        1,
        99,
    );
    assert!(
        module
            .commit(&unknown_norm, &image, &mut state, PipeKind::Full)
            .is_ok()
    );
    // Unordered nodes do not panic: the channel falls back to identity.
    let unordered = commit_params(
        [
            [(0.0, 0.0), (0.6, 0.6), (0.4, 0.4), (1.0, 1.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
            [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 0.0)],
        ],
        [4, 3, 3],
        [2, 2, 2],
        0,
        1,
        3,
    );
    let data = module
        .commit(&unordered, &image, &mut state, PipeKind::Full)
        .expect("unordered commits");
    let input = synthetic(64, 48, 3);
    let out = render_of(&data, &input, 64, 48);
    assert_eq!(out.len(), input.len());
    // Mismatched rois refuse.
    let bad_roi = Roi::new(0, 0, 32, 24, 1.0);
    let small_roi = Roi::new(0, 0, 16, 12, 1.0);
    let plane = Plane::from_slice_channels(&input[..input.len()], 64, 48, 256, 4).expect("in");
    let mut plane_out = vec![0.0f32; input.len()];
    let mut out_plane = PlaneMut::from_slice_channels(&mut plane_out, 64, 48, 256, 4).expect("out");
    assert!(
        module
            .process(
                &data,
                &plane,
                &mut out_plane,
                bad_roi,
                small_roi,
                &mut state
            )
            .is_err()
    );
}
