// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared curve sampler and RGB norms against the verbatim upstream
//! oracle: full 65536-entry tables, direct evaluation, all seven norms (plus
//! an unknown code), and the middle-grey uncompensation. Bitwise.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_color::curve::{CURVE_TABLE_LEN, Curve, CurveError, SplineType};
use lightamer_color::profile::{
    BuiltinProfile, ProfileInfo, RgbNorm, builtin_profile, camera_luminance, matrix_luminance,
    profile_info, rgb_norm, uncompensate_middle_grey,
};
use lightamer_oracle as oracle;
use std::ffi::c_int;

const SPLINES: [(u32, SplineType); 3] = [
    (0, SplineType::CubicSpline),
    (1, SplineType::CatmullRom),
    (2, SplineType::MonotoneHermite),
];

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

fn split(nodes: &[(f32, f32)]) -> (Vec<f32>, Vec<f32>) {
    let xs = nodes.iter().map(|&(x, _)| x).collect();
    let ys = nodes.iter().map(|&(_, y)| y).collect();
    (xs, ys)
}

fn table_to_float(table: &[u16; CURVE_TABLE_LEN]) -> Vec<f32> {
    table
        .iter()
        .map(|&s| f32::from(s) * (1.0f32 / 65536.0))
        .collect()
}

#[test]
fn curve_tables_match_oracle_bitwise() {
    for (code, kind) in SPLINES {
        for nodes in node_groups() {
            let (xs, ys) = split(&nodes);
            let (a, b) = (xs.clone(), ys.clone());
            let (rc, theirs) = oracle::probe_curve_table(code, &a, &b).expect("probe runs");
            assert_eq!(rc, oracle::CURVE_OK, "code {code} nodes {nodes:?}");
            let ours = Curve::new(kind, &nodes)
                .expect("valid nodes")
                .sample()
                .expect("samples");
            let ours_float = table_to_float(&ours);
            assert_eq!(ours_float.len(), theirs.len());
            for (k, (&got, &want)) in ours_float.iter().zip(&theirs).enumerate() {
                assert_eq!(
                    got.to_bits(),
                    want.to_bits(),
                    "spline {code} node {k} nodes {nodes:?}"
                );
            }
        }
    }
}

#[test]
fn curve_eval_matches_oracle_bitwise() {
    for (code, kind) in SPLINES {
        for nodes in node_groups() {
            let curve = Curve::new(kind, &nodes).expect("valid nodes");
            let (xs, ys) = split(&nodes);
            let mut grid: Vec<f32> = (-1..=11)
                .map(|k| f32::from(k as i16) / 10.0 - 0.1)
                .collect();
            grid.extend(xs.iter().copied());
            for x in grid {
                let want = oracle::probe_curve_eval(code, &xs, &ys, x).expect("probe runs");
                assert_eq!(
                    curve.evaluate(x).to_bits(),
                    want.to_bits(),
                    "spline {code} x {x} nodes {nodes:?}"
                );
            }
        }
    }
}

#[test]
fn curve_invalid_paths_report_typed_errors() {
    // Single node: both sides refuse.
    let one = vec![(0.5f32, 0.5f32)];
    let (xs, ys) = split(&one);
    for (code, kind) in SPLINES {
        let (rc, _) = oracle::probe_curve_table(code, &xs, &ys).expect("probe runs");
        assert_eq!(rc, 100, "spline {code} single node rc");
        let err = Curve::new(kind, &one)
            .expect("one node stores")
            .sample()
            .expect_err("no sample");
        assert_eq!(err, CurveError::TooFewNodes);
    }
    // Flat x on the Hermite legs.
    let flat = vec![(0.0f32, 0.0f32), (0.0, 1.0), (1.0, 1.0)];
    let (xs, ys) = split(&flat);
    let (rc, _) = oracle::probe_curve_table(2, &xs, &ys).expect("probe runs");
    assert_eq!(rc, 100, "monotone flat x rc");
    let err = Curve::new(SplineType::MonotoneHermite, &flat)
        .expect("flat stores")
        .sample()
        .expect_err("no sample");
    assert_eq!(err, CurveError::NotStrictlyIncreasing);
    // Flat x on the cubic leg.
    let flat2 = vec![(0.5f32, 0.0f32), (0.5, 1.0)];
    let (xs, ys) = split(&flat2);
    let (rc, _) = oracle::probe_curve_table(0, &xs, &ys).expect("probe runs");
    assert_eq!(rc, 100, "cubic flat x rc");
    // Unknown type code.
    let nodes = vec![(0.0f32, 0.0f32), (1.0, 1.0)];
    let (xs, ys) = split(&nodes);
    let (rc, _) = oracle::probe_curve_table(99, &xs, &ys).expect("probe runs");
    assert_eq!(rc, 100, "unknown type rc");
    assert_eq!(SplineType::from_code(99), None);
    // Empty curve: legal identity on both sides; compare the whole table.
    let (rc, theirs) = oracle::probe_curve_table(2, &[], &[]).expect("probe runs");
    assert_eq!(rc, oracle::CURVE_OK);
    let ours = Curve::new(SplineType::MonotoneHermite, &[])
        .expect("empty stores")
        .sample()
        .expect("identity samples");
    for (k, (&got, &want)) in table_to_float(&ours).iter().zip(&theirs).enumerate() {
        assert_eq!(got.to_bits(), want.to_bits(), "identity node {k}");
    }
    // Too many nodes never reaches either sampler.
    let many = vec![(0.0f32, 0.0f32); 21];
    let err = Curve::new(SplineType::MonotoneHermite, &many).expect_err("21 nodes rejected");
    assert_eq!(err, CurveError::TooManyNodes);
    assert!(oracle::probe_curve_table(2, &[0.0; 21], &[0.0; 21]).is_err());
}

fn linear_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::LinearRec2020).expect("linear profile");
    profile_info(&profile, 256).expect("matrix profile")
}

fn srgb_info() -> ProfileInfo {
    let profile = builtin_profile(BuiltinProfile::Srgb).expect("srgb profile");
    profile_info(&profile, 1024).expect("matrix profile")
}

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

const NORM_PIXELS: [[f32; 4]; 4] = [
    [0.0, 0.0, 0.0, 1.0],
    [-0.2, 0.1, 0.3, 0.5],
    [1.5, 0.8, 2.0, 1.0],
    [0.2, 0.5, 0.8, 0.25],
];

#[test]
fn rgb_norm_matches_oracle_bitwise() {
    let linear = linear_info();
    let srgb = srgb_info();
    assert!(srgb.nonlinearlut, "srgb test profile carries a TRC");
    assert!(!linear.nonlinearlut, "linear test profile is TRC-free");
    let linear_probe = to_curve_profile(&linear, false);
    let srgb_probe = to_curve_profile(&srgb, false);
    // Mixed channels: G linear (marker LUT) between TRC'd R/B, the
    // `_clear_lut_curves` shape real profiles can carry.
    let mut mixed = srgb.clone();
    mixed.lut_in[1] = None;
    mixed.unbounded_in[1] = [-1.0, 0.0, 0.0];
    let mixed_probe = to_curve_profile(&mixed, false);
    for code in [0, 1, 2, 3, 4, 5, 6, 99] {
        let norm = RgbNorm::from_code(code);
        // Unknown codes read as average, like upstream's trailing else.
        if code == 99 {
            assert_eq!(norm, RgbNorm::Average);
        }
        for pixel in NORM_PIXELS {
            assert_eq!(
                rgb_norm(pixel, norm, None).to_bits(),
                oracle::probe_rgb_norm(pixel, code, None).to_bits(),
                "code {code} pixel {pixel:?} without profile"
            );
            assert_eq!(
                rgb_norm(pixel, norm, Some(&linear)).to_bits(),
                oracle::probe_rgb_norm(pixel, code, Some(&linear_probe)).to_bits(),
                "code {code} pixel {pixel:?} linear profile"
            );
            assert_eq!(
                rgb_norm(pixel, norm, Some(&srgb)).to_bits(),
                oracle::probe_rgb_norm(pixel, code, Some(&srgb_probe)).to_bits(),
                "code {code} pixel {pixel:?} srgb profile"
            );
            assert_eq!(
                rgb_norm(pixel, norm, Some(&mixed)).to_bits(),
                oracle::probe_rgb_norm(pixel, code, Some(&mixed_probe)).to_bits(),
                "code {code} pixel {pixel:?} mixed profile"
            );
        }
    }
    // Spot values: camera coefficients and the linear white luminance.
    let cam = camera_luminance([1.0, 1.0, 1.0, 0.0]);
    assert!((cam - 1.0).abs() < 1e-6, "camera white luminance {cam}");
    let lum = matrix_luminance([1.0, 1.0, 1.0, 0.0], &linear);
    assert!((lum - 1.0).abs() < 1e-6, "linear white luminance {lum}");
}

#[test]
fn uncompensate_matches_oracle_bitwise() {
    for info in [linear_info(), srgb_info()] {
        let probe = to_curve_profile(&info, true);
        for x in [0.0f32, 0.18, 0.5, 1.0] {
            assert_eq!(
                uncompensate_middle_grey(x, &info).to_bits(),
                oracle::probe_uncompensate(x, &probe).to_bits(),
                "x {x}"
            );
        }
    }
}
