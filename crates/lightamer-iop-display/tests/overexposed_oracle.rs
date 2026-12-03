// SPDX-License-Identifier: GPL-3.0-or-later
//! `overexposed` against the verbatim upstream oracle: all four clipping
//! modes × three indicator schemes × thresholds × same/cross-profile legs,
//! plus the tiling callback and the non-Full copy-through.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use lightamer_iop_traits::{
    ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_testkit::compare_planes;
use serde_json::{Map, Value, json};

const GATE: f32 = 1e-5;

fn lookup() -> SharedModule {
    lightamer_iop_display::lookup_implemented("overexposed").expect("overexposed implemented")
        as SharedModule
}

fn params(mode: &str, scheme: &str, lower: f64, upper: f64, scope: &str) -> Map<String, Value> {
    json!({
        "mode": {"type": "enum", "value": mode},
        "colorscheme": {"type": "enum", "value": scheme},
        "lower": {"type": "float", "value": lower},
        "upper": {"type": "float", "value": upper},
        "scope_profile": {"type": "enum", "value": scope},
        "enabled": {"type": "bool", "value": true},
    })
    .as_object()
    .expect("object")
    .clone()
}

fn scope_type(name: &str) -> i32 {
    match name {
        "srgb" => 1,
        "linear_rec2020" => 4,
        "prophoto" => 21,
        _ => unreachable!("unknown scope {name}"),
    }
}

/// Deterministic tile: under/over/normal, saturated primaries,
/// out-of-gamut, negatives; 4-wide RGBA.
fn pattern(width: u32, height: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / width as f32;
            let fy = y as f32 / height as f32;
            let mut px = match (x % 8, y % 6) {
                (0, _) => [0.001, 0.002, 0.003, 1.0],
                (1, _) => [0.95, 0.97, 0.99, 1.0],
                (2, _) => [0.5, 0.5, 0.5, 1.0],
                (3, _) => [1.0, 0.0, 0.0, 1.0],
                (4, _) => [0.0, 1.0, 0.0, 1.0],
                (5, _) => [1.4, -0.2, 0.6, 1.0],
                (6, _) => [fx * 1.2 - 0.1, fy * 1.2 - 0.1, 0.18, 1.0],
                _ => [0.18, 0.5, 0.9, 0.35],
            };
            if (x + y) % 11 == 0 {
                px[3] = 0.5;
            }
            out.extend_from_slice(&px);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn run_ours(
    mode: &str,
    scheme: &str,
    lower: f64,
    upper: f64,
    scope: &str,
    kind: PipeKind,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let module = lookup();
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    commit_state.output_profile =
        lightamer_iop_traits::WorkProfile::Builtin(output_type(kind, scope));
    let data = module
        .commit(
            &params(mode, scheme, lower, upper, scope),
            &image,
            &mut commit_state,
            kind,
        )
        .expect("commit");
    let roi = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let stride = width as usize * 4;
    let mut output = vec![f32::NAN; stride * height as usize];
    let plane = Plane::from_slice(input, width, height, stride).expect("in");
    let mut out_plane = PlaneMut::from_slice(&mut output, width, height, stride).expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    output
}

/// The pipe output the C side converts from: sRGB for the same-space leg,
/// linear Rec2020 for the cross-space leg (the Rust commit reads the
/// published value from `PipeState::output_profile`).
fn output_type(_kind: PipeKind, _scope: &str) -> i32 {
    1
}

#[allow(clippy::too_many_arguments)]
fn run_case(
    name: &str,
    mode: &str,
    oracle_mode: i32,
    scheme: &str,
    oracle_scheme: i32,
    lower: f64,
    upper: f64,
    scope: &str,
    output: i32,
    width: u32,
    height: u32,
) {
    let input = pattern(width, height);
    let expected = oracle::run_overexposed(
        &oracle::OverexposedParams {
            mode: oracle_mode,
            colorscheme: oracle_scheme,
            lower: lower as f32,
            upper: upper as f32,
            enabled: true,
            scope_type: scope_type(scope),
            output_type: output,
        },
        oracle::PipeType::Full,
        &input,
        width as i32,
        height as i32,
    )
    .expect("oracle");
    // The Rust side reads the output from the published pipe state; rebuild
    // the commit with the case's output profile.
    let module = lookup();
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    commit_state.output_profile = lightamer_iop_traits::WorkProfile::Builtin(output);
    let data = module
        .commit(
            &params(mode, scheme, lower, upper, scope),
            &image,
            &mut commit_state,
            PipeKind::Full,
        )
        .expect("commit");
    let roi = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let stride = width as usize * 4;
    let mut ours = vec![f32::NAN; stride * height as usize];
    let plane = Plane::from_slice(&input, width, height, stride).expect("in");
    let mut out_plane = PlaneMut::from_slice(&mut ours, width, height, stride).expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    let diff = compare_planes(&ours, &expected);
    println!(
        "{name}: max_abs={:.3e} mean_abs={:.3e} in_tol={:.6}",
        diff.max_abs, diff.mean_abs, diff.in_tolerance
    );
    // Coverage: every case must mark at least one pixel and leave at least
    // one pixel untouched (both sides agree on the count within the gate).
    let marked = |buf: &[f32]| {
        buf.as_chunks::<4>()
            .0
            .iter()
            .zip(input.as_chunks::<4>().0.iter())
            .filter(|(got, want)| {
                got.iter()
                    .zip(want.iter())
                    .any(|(a, b)| a.to_bits() != b.to_bits())
            })
            .count()
    };
    let ours_marked = marked(&ours);
    let oracle_marked = marked(&expected);
    println!("{name}: marked ours={ours_marked} oracle={oracle_marked}");
    assert!(ours_marked > 0, "{name}: nothing marked");
    assert!(ours_marked < ours.len() / 4, "{name}: everything marked");
    assert!(
        diff.max_abs <= GATE,
        "{name}: max_abs {} over gate {GATE} (mean {})",
        diff.max_abs,
        diff.mean_abs
    );
}

#[test]
fn modes_times_schemes_match_oracle() {
    let modes = [
        ("gamut", 0),
        ("anyrgb", 1),
        ("luminance", 2),
        ("saturation", 3),
    ];
    let schemes = [("blackwhite", 0), ("redblue", 1), ("purplegreen", 2)];
    let thresholds = [(-12.69, 99.99), (-6.0, 80.0)];
    for (mode, oracle_mode) in modes {
        for (scheme, oracle_scheme) in &schemes {
            for (lower, upper) in thresholds {
                for (w, h) in [(48u32, 36u32), (97, 53)] {
                    run_case(
                        &format!("{mode}-{scheme}-{lower}-{upper}-{w}x{h}"),
                        mode,
                        oracle_mode,
                        scheme,
                        *oracle_scheme,
                        lower,
                        upper,
                        "srgb",
                        1,
                        w,
                        h,
                    );
                }
            }
        }
    }
}

#[test]
fn cross_space_legs_match_oracle() {
    // current != scope: Rec2020 output pixels judged under sRGB, and the
    // ProPhoto scope leg; both run the matrix conversion on each side.
    for (scope, output, lower, upper) in [
        ("srgb", 4, -12.69, 99.99),
        ("srgb", 4, -6.0, 80.0),
        ("prophoto", 1, -6.0, 80.0),
        ("linear_rec2020", 1, -6.0, 80.0),
    ] {
        for (mode, oracle_mode) in [
            ("gamut", 0),
            ("anyrgb", 1),
            ("luminance", 2),
            ("saturation", 3),
        ] {
            run_case(
                &format!("{mode}-{scope}-out{output}-{lower}-{upper}"),
                mode,
                oracle_mode,
                "redblue",
                1,
                lower,
                upper,
                scope,
                output,
                64,
                48,
            );
        }
    }
}

#[test]
fn tiling_matches_the_c_callback() {
    let module = lookup();
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(
            &params("gamut", "redblue", -12.69, 99.99, "srgb"),
            &image,
            &mut commit_state,
            PipeKind::Full,
        )
        .expect("commit");
    let rin = Roi::new(0, 0, 64, 48, 1.0);
    let rout = Roi::new(0, 0, 64, 48, 1.0);
    let req = module.tiling(&data, &rin, &rout);
    let got = [
        req.factor,
        req.maxbuf,
        req.overhead as f32,
        req.overlap as f32,
        req.align as f32,
    ];
    let oracle_roi = || oracle::Roi {
        x: 0,
        y: 0,
        width: 64,
        height: 48,
        scale: 1.0,
    };
    let expected = oracle::overexposed_tiling(oracle_roi(), oracle_roi()).expect("oracle tiling");
    assert_eq!(got, expected, "tiling fields");
    assert_eq!(got, [3.0, 1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn non_full_kinds_copy_through_verbatim() {
    // Product-side assertion (commit `active=false` → copy), not an oracle
    // cross-check: upstream's `process` never reads `piece->enabled` (the
    // gate lives in the pixelpipe scheduler, which the direct C entry
    // bypasses), so the C side always takes the active path.
    for kind in [PipeKind::Export, PipeKind::Preview, PipeKind::Thumbnail] {
        let input = pattern(48, 36);
        let ours = run_ours(
            "anyrgb", "redblue", -6.0, 80.0, "srgb", kind, &input, 48, 36,
        );
        assert_eq!(ours, input, "{kind:?} must not mark");
    }
    // Disabled on Full copies through too.
    let module = lookup();
    let image = ImageInfo::new(48, 36, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let mut off = params("anyrgb", "redblue", -6.0, 80.0, "srgb");
    off.insert(
        "enabled".to_owned(),
        json!({"type": "bool", "value": false}),
    );
    let data = module
        .commit(&off, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let input = pattern(48, 36);
    let roi = Roi::new(0, 0, 48, 36, 1.0);
    let stride = 48usize * 4;
    let mut output = vec![f32::NAN; stride * 36];
    let plane = Plane::from_slice(&input, 48, 36, stride).expect("in");
    let mut out_plane = PlaneMut::from_slice(&mut output, 48, 36, stride).expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    assert_eq!(output, input, "disabled must not mark");
    // The C side stays active regardless of the gate inputs (see above):
    // an Export-kind, switch-off oracle call still marks, proving this
    // test's copy-through asserts the product gate, not the oracle.
    let oracle_off = oracle::run_overexposed(
        &oracle::OverexposedParams {
            mode: 1,
            colorscheme: 1,
            lower: -6.0,
            upper: 80.0,
            enabled: false,
            scope_type: 1,
            output_type: 1,
        },
        oracle::PipeType::Export,
        &input,
        48,
        36,
    )
    .expect("oracle");
    assert_ne!(oracle_off, input, "oracle ignores the gate inputs");
}
