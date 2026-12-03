// SPDX-License-Identifier: GPL-3.0-or-later
//! `dither` against the verbatim upstream oracle: random (bitwise),
//! Floyd-Steinberg all ten modes (bitwise-or-1e-5), posterize 2..8
//! (bitwise), and FSAUTO under levels × pipe kinds.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use lightamer_iop_traits::{
    ColorSpace, ImageInfo, OutputChannels, OutputLevels, OutputPrecision, PipeKind, PipeState,
    Plane, PlaneMut, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_testkit::compare_planes;
use serde_json::{Map, Value, json};

const FS_GATE: f32 = 1e-5;

fn lookup() -> SharedModule {
    lightamer_iop_display::lookup_implemented("dither").expect("dither implemented") as SharedModule
}

fn params(dtype: &str, damping: f64) -> Map<String, Value> {
    json!({
        "dither_type": {"type": "enum", "value": dtype},
        "damping": {"type": "float", "value": damping},
    })
    .as_object()
    .expect("object")
    .clone()
}

/// Deterministic tile: ramps, NaN/Inf probes, out-of-range values.
fn pattern(width: u32, height: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / width as f32;
            let fy = y as f32 / height as f32;
            let mut px = [
                fx * 1.5 - 0.25,
                fy * fy * 2.0 - 0.5,
                (fx * fy * 7.0).fract() - 0.125,
                if (x + y) % 2 == 0 { 1.0 } else { 0.35 },
            ];
            if x == 1 && y == 1 {
                px[0] = f32::NAN;
            }
            if x == 2 && y == 1 {
                px[1] = f32::INFINITY;
            }
            if x == 3 && y == 1 {
                px[2] = f32::NEG_INFINITY;
            }
            out.extend_from_slice(&px);
        }
    }
    out
}

fn levels(channels: OutputChannels, precision: OutputPrecision) -> OutputLevels {
    OutputLevels {
        channels,
        precision,
    }
}

fn levels_bits(levels: OutputLevels) -> i32 {
    let ch = match levels.channels {
        OutputChannels::Rgb => oracle::IMAGEIO_RGB,
        OutputChannels::Gray => oracle::IMAGEIO_GRAY,
    };
    let prec = match levels.precision {
        OutputPrecision::Int8 => oracle::IMAGEIO_INT8,
        OutputPrecision::Int10 => oracle::IMAGEIO_INT10,
        OutputPrecision::Int12 => oracle::IMAGEIO_INT12,
        OutputPrecision::Int16 => oracle::IMAGEIO_INT16,
        OutputPrecision::Bw => oracle::IMAGEIO_BW,
        OutputPrecision::Int32 => oracle::IMAGEIO_INT32,
        OutputPrecision::Float => oracle::IMAGEIO_FLOAT,
    };
    ch | prec
}

fn pipe_kind(kind: PipeKind) -> oracle::PipeType {
    match kind {
        PipeKind::Full => oracle::PipeType::Full,
        PipeKind::Export => oracle::PipeType::Export,
        PipeKind::Preview => oracle::PipeType::Preview,
        PipeKind::Thumbnail => oracle::PipeType::Thumbnail,
    }
}

fn run_ours(
    dtype: &str,
    damping: f64,
    kind: PipeKind,
    out_levels: OutputLevels,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let module = lookup();
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    commit_state.output_levels = out_levels;
    let data = module
        .commit(&params(dtype, damping), &image, &mut commit_state, kind)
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

fn check_case(name: &str, ours: &[f32], expected: &[f32], gate: f32) {
    let diff = compare_planes(ours, expected);
    println!(
        "{name}: max_abs={:.3e} mean_abs={:.3e} in_tol={:.6}",
        diff.max_abs, diff.mean_abs, diff.in_tolerance
    );
    assert!(
        diff.max_abs <= gate,
        "{name}: max_abs {} over gate {gate} (mean {})",
        diff.max_abs,
        diff.mean_abs
    );
}

fn check_bitwise(name: &str, ours: &[f32], expected: &[f32]) {
    assert_eq!(ours.len(), expected.len(), "{name}: length");
    let mut worst = 0u32;
    for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
        let (x, y) = (a.to_bits(), b.to_bits());
        if x != y {
            // NaN payloads: both NaN counts as equal (C and Rust write
            // different quiet-NaN payloads through different paths).
            if a.is_nan() && b.is_nan() {
                continue;
            }
            let ulps = x.abs_diff(y);
            worst = worst.max(ulps);
            if worst == ulps {
                println!("{name}: first diff at {i}: ours {a} ({x:#x}) oracle {b} ({y:#x})");
            }
        }
    }
    println!("{name}: worst {worst} ulps");
    assert_eq!(worst, 0, "{name}: not bitwise");
}

#[test]
fn random_matches_oracle_bitwise() {
    for damping in [-200.0f64, -100.0, -40.0, 0.0] {
        for (w, h) in [(64u32, 48u32), (131, 97)] {
            let input = pattern(w, h);
            let expected = oracle::run_dither(
                &oracle::DitherParams {
                    dither_type: oracle::DITHER_RANDOM,
                    damping: damping as f32,
                },
                oracle::PipeType::Full,
                oracle::IMAGEIO_RGB | oracle::IMAGEIO_INT8,
                &input,
                w as i32,
                h as i32,
                1.0,
                false,
            )
            .expect("oracle");
            let ours = run_ours(
                "random",
                damping,
                PipeKind::Full,
                levels(OutputChannels::Rgb, OutputPrecision::Int8),
                &input,
                w,
                h,
            );
            check_bitwise(&format!("random-{damping}-{w}x{h}"), &ours, &expected);
        }
    }
}

#[test]
fn floyd_steinberg_modes_match_oracle() {
    let modes = [
        ("fs1bit", oracle::DITHER_FS1BIT),
        ("fs1bit_color", oracle::DITHER_FS1BIT_COLOR),
        ("fs2bit_gray", oracle::DITHER_FS2BIT_GRAY),
        ("fs2bit", oracle::DITHER_FS2BIT),
        ("fs4bit_gray", oracle::DITHER_FS4BIT_GRAY),
        ("fs4bit", oracle::DITHER_FS4BIT),
        ("fs6bit_gray", oracle::DITHER_FS6BIT_GRAY),
        ("fs8bit", oracle::DITHER_FS8BIT),
        ("fs16bit", oracle::DITHER_FS16BIT),
    ];
    // (kind, scale): export pins bds = 1; the Full x non-power-of-two
    // scale row drives the l1-squared bds path off-export.
    let legs = [
        (PipeKind::Export, oracle::PipeType::Export, 1.0f32),
        (PipeKind::Export, oracle::PipeType::Export, 0.5f32),
        (PipeKind::Full, oracle::PipeType::Full, 0.7f32),
    ];
    for (name, code) in modes {
        for (kind, oracle_kind, scale) in legs {
            for (w, h) in [(64u32, 48u32), (131, 97)] {
                let input = pattern(w, h);
                let expected = oracle::run_dither(
                    &oracle::DitherParams {
                        dither_type: code,
                        damping: -100.0,
                    },
                    oracle_kind,
                    oracle::IMAGEIO_RGB | oracle::IMAGEIO_INT8,
                    &input,
                    w as i32,
                    h as i32,
                    scale,
                    false,
                )
                .expect("oracle");
                // Our FS arm reads scale from rin.scale: drive it by scaling
                // the roi through a custom run.
                let module = lookup();
                let image = ImageInfo::new(w, h, ColorSpace::Rgb);
                let mut commit_state = PipeState::from_image(&image);
                let data = module
                    .commit(&params(name, -100.0), &image, &mut commit_state, kind)
                    .expect("commit");
                let roi = Roi::new(0, 0, w as i32, h as i32, scale);
                let stride = w as usize * 4;
                let mut ours = vec![f32::NAN; stride * h as usize];
                let plane = Plane::from_slice(&input, w, h, stride).expect("in");
                let mut out_plane = PlaneMut::from_slice(&mut ours, w, h, stride).expect("out");
                let mut state = PipeState::from_image(&image);
                module
                    .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
                    .expect("process");
                check_case(
                    &format!("{name}-{kind:?}-scale{scale}-{w}x{h}"),
                    &ours,
                    &expected,
                    FS_GATE,
                );
            }
        }
    }
}

#[test]
fn fsauto_follows_levels_and_kind() {
    let cases = [
        (OutputChannels::Rgb, OutputPrecision::Int8, PipeKind::Export),
        (
            OutputChannels::Rgb,
            OutputPrecision::Int16,
            PipeKind::Export,
        ),
        (
            OutputChannels::Gray,
            OutputPrecision::Int8,
            PipeKind::Export,
        ),
        (
            OutputChannels::Rgb,
            OutputPrecision::Float,
            PipeKind::Export,
        ),
        (
            OutputChannels::Rgb,
            OutputPrecision::Int8,
            PipeKind::Preview,
        ),
        (
            OutputChannels::Rgb,
            OutputPrecision::Int8,
            PipeKind::Thumbnail,
        ),
        (OutputChannels::Rgb, OutputPrecision::Int8, PipeKind::Full),
    ];
    for (ch, prec, kind) in cases {
        let out_levels = levels(ch, prec);
        let (w, h) = (64u32, 48u32);
        let input = pattern(w, h);
        let expected = oracle::run_dither(
            &oracle::DitherParams {
                dither_type: oracle::DITHER_FSAUTO,
                damping: -100.0,
            },
            pipe_kind(kind),
            levels_bits(out_levels),
            &input,
            w as i32,
            h as i32,
            1.0,
            false,
        )
        .expect("oracle");
        let ours = run_ours("fsauto", -100.0, kind, out_levels, &input, w, h);
        check_case(
            &format!("fsauto-{ch:?}-{prec:?}-{kind:?}"),
            &ours,
            &expected,
            FS_GATE,
        );
    }
}

#[test]
fn posterize_matches_oracle_bitwise() {
    let modes = [
        ("poster2", oracle::DITHER_POSTER_2),
        ("poster3", oracle::DITHER_POSTER_3),
        ("poster4", oracle::DITHER_POSTER_4),
        ("poster5", oracle::DITHER_POSTER_5),
        ("poster6", oracle::DITHER_POSTER_6),
        ("poster7", oracle::DITHER_POSTER_7),
        ("poster8", oracle::DITHER_POSTER_8),
    ];
    for (name, code) in modes {
        let (w, h) = (64u32, 48u32);
        let input = pattern(w, h);
        let expected = oracle::run_dither(
            &oracle::DitherParams {
                dither_type: code,
                damping: -100.0,
            },
            oracle::PipeType::Full,
            oracle::IMAGEIO_RGB | oracle::IMAGEIO_INT8,
            &input,
            w as i32,
            h as i32,
            1.0,
            false,
        )
        .expect("oracle");
        let ours = run_ours(
            name,
            -100.0,
            PipeKind::Full,
            levels(OutputChannels::Rgb, OutputPrecision::Int8),
            &input,
            w,
            h,
        );
        check_bitwise(name, &ours, &expected);
    }
}

#[test]
fn chain_runner_agrees_with_direct_dither() {
    // The display chain row (`oracle_run_display`) runs the same verbatim
    // process: pixels agree with the direct entry on one FS mode.
    let (w, h) = (32u32, 24u32);
    let input = pattern(w, h);
    let params = oracle::DitherParams {
        dither_type: oracle::DITHER_FS8BIT,
        damping: -100.0,
    };
    let direct = oracle::run_dither(
        &params,
        oracle::PipeType::Export,
        oracle::IMAGEIO_RGB | oracle::IMAGEIO_INT8,
        &input,
        w as i32,
        h as i32,
        1.0,
        false,
    )
    .expect("oracle");
    let facts = oracle::Facts {
        width: w as i32,
        height: h as i32,
        p_width: w as i32,
        p_height: h as i32,
        crop: [0, 0, 0, 0],
        black: [0; 4],
        white: 65535,
        filters: 0,
        xtrans: [0; 36],
        flags: 0,
        buf_channels: 4,
        buf_datatype: oracle::BufferType::Float,
        id: 1,
    };
    let blob = oracle::dither_blob(&params).expect("blob");
    let roi = oracle::Roi {
        x: 0,
        y: 0,
        width: w as i32,
        height: h as i32,
        scale: 1.0,
    };
    let (chained, _) = oracle::run_display_stage(
        oracle::DITHER,
        &blob,
        &facts,
        oracle::PipeType::Export,
        oracle::IMAGEIO_RGB | oracle::IMAGEIO_INT8,
        &input,
        roi,
        roi,
        false,
    )
    .expect("chain");
    check_bitwise("chain-vs-direct", &chained, &direct);
}
