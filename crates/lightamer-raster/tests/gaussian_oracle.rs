// SPDX-License-Identifier: GPL-3.0-or-later
//! Recursive Gaussian blur against the verbatim upstream oracle: the eight
//! IIR coefficients first, then the generic 1-4 channel blur and the
//! 4-channel entry over sizes × sigmas × orders × clamp tables × inputs.
//! Gate: bitwise (`max_abs == 0.0`); any drift stops here, never widens.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use lightamer_oracle as oracle;
use lightamer_raster::gaussian::{GaussianBlur, GaussianError, GaussianOrder, gauss_coeffs};
use lightamer_testkit::compare_planes;

const SIGMAS: [f32; 5] = [0.5, 1.0, 2.5, 10.0, 30.0];
const COEFF_SIGMAS: [f32; 8] = [0.25, 0.5, 1.0, 1.695, 2.5, 10.0, 30.0, 500.0];
const ORDERS: [(GaussianOrder, i32); 3] = [
    (GaussianOrder::Zero, oracle::GAUSS_ZERO),
    (GaussianOrder::One, oracle::GAUSS_ONE),
    (GaussianOrder::Two, oracle::GAUSS_TWO),
];
const SIZES: [(u32, u32); 7] = [
    (1, 1),
    (1, 7),
    (7, 1),
    (7, 5),
    (64, 48),
    (257, 131),
    (320, 200),
];

fn sharp_input(width: u32, height: u32, channels: u32, which: usize) -> Vec<f32> {
    let (w, h, ch) = (width as usize, height as usize, channels as usize);
    let mut out = vec![0.0f32; w * h * ch];
    for y in 0..h {
        for x in 0..w {
            for c in 0..ch {
                let v = match which {
                    // Ramp across [-1, 2].
                    0 => ((x * 7 + y * 13 + c * 29) % 97) as f32 / 96.0 * 3.0 - 1.0,
                    // Impulses on a 0.25 floor: center, edge middle, corner.
                    1 if x == w / 2 && y == h / 2 => 5.0,
                    2 if x == w - 1 && y == h / 2 => 5.0,
                    3 if x == 0 && y == 0 => 5.0,
                    1..=3 => 0.25,
                    // All-negative wash in [-4, 0].
                    4 => -(((x * 3 + y * 5 + c) % 11) as f32) / 10.0 * 4.0,
                    // Flat field.
                    _ => 0.7,
                };
                out[(y * w + x) * ch + c] = v;
            }
        }
    }
    out
}

fn clamp_tables(channels: u32, which: usize) -> (Vec<f32>, Vec<f32>) {
    let ch = channels as usize;
    match which {
        // No clamping.
        0 => (vec![f32::MAX; ch], vec![-f32::MAX; ch]),
        // Unit range.
        1 => (vec![1.0; ch], vec![0.0; ch]),
        // Per-channel asymmetric clamps.
        2 => (
            [0.5, 1.5, 2.5, 10.0][..ch].to_vec(),
            [-2.0, -0.25, 0.0, 0.1][..ch].to_vec(),
        ),
        // The B7-2 cacorrect pair, broadcast past one channel.
        _ => (vec![10.0; ch], vec![0.1; ch]),
    }
}

fn check_case(name: &str, ours: &[f32], expected: &[f32], worst: &mut f32) {
    assert_eq!(ours.len(), expected.len(), "{name}: length drift");
    for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{name}: pixel {i} drifted ({a} vs {b})"
        );
    }
    let diff = compare_planes(ours, expected);
    if diff.max_abs > *worst {
        *worst = diff.max_abs;
    }
}

#[test]
fn coefficients_match_oracle_bitwise() {
    let mut groups = 0;
    for sigma in COEFF_SIGMAS {
        for (order, code) in ORDERS {
            let ours = gauss_coeffs(sigma, order);
            let expected = oracle::run_gaussian_params(sigma, code).expect("oracle params");
            for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "sigma {sigma} order {code} coeff {i}: {a} vs {b}"
                );
            }
            groups += 1;
        }
    }
    println!("coefficients: {groups} groups bitwise, max_abs=0.0");
}

fn blur_channel_gate(channels: u32) {
    let mut groups = 0;
    let mut worst = 0.0f32;
    for (width, height) in SIZES {
        for sigma in SIGMAS {
            for (order, code) in ORDERS {
                for clamp in 0..4 {
                    let (max, min) = clamp_tables(channels, clamp);
                    for input_kind in 0..6 {
                        let input = sharp_input(width, height, channels, input_kind);
                        let mut ours = vec![0.0f32; input.len()];
                        GaussianBlur::new(width, height, channels, &max, &min, sigma, order)
                            .expect("blur builds")
                            .blur(&input, &mut ours)
                            .expect("blur runs");
                        let expected = oracle::run_gaussian_blur(
                            width, height, channels, &max, &min, sigma, code, &input,
                        )
                        .expect("oracle blurs");
                        check_case(
                            &format!(
                                "ch{channels} {width}x{height} s{sigma} o{code} c{clamp} i{input_kind}"
                            ),
                            &ours,
                            &expected,
                            &mut worst,
                        );
                        groups += 1;
                    }
                }
            }
        }
    }
    println!("blur ch{channels}: {groups} groups bitwise, worst max_abs={worst:.3e}");
    assert_eq!(worst, 0.0);
}

#[test]
fn blur_1ch_matches_oracle_bitwise() {
    blur_channel_gate(1);
}

#[test]
fn blur_2ch_matches_oracle_bitwise() {
    blur_channel_gate(2);
}

#[test]
fn blur_3ch_matches_oracle_bitwise() {
    blur_channel_gate(3);
}

#[test]
fn blur_4ch_matches_oracle_bitwise() {
    blur_channel_gate(4);
}

#[test]
fn blur_4c_matches_oracle_bitwise() {
    let mut groups = 0;
    let mut worst = 0.0f32;
    let clamps: [(Vec<f32>, Vec<f32>); 5] = [
        (vec![f32::MAX; 4], vec![-f32::MAX; 4]),
        (vec![1.0; 4], vec![0.0; 4]),
        (vec![0.5, 1.5, 2.5, 10.0], vec![-2.0, -0.25, 0.0, 0.1]),
        // The B7-3 cacorrectrgb manifold pair.
        (
            vec![f32::MAX; 4],
            vec![-f32::MAX, -f32::MAX, -f32::MAX, 0.0],
        ),
        // The B7-3 artifact pair.
        (vec![f32::MAX; 4], vec![0.0; 4]),
    ];
    for (width, height) in SIZES {
        for sigma in SIGMAS {
            for (order, code) in ORDERS {
                for (clamp, (max, min)) in clamps.iter().enumerate() {
                    for input_kind in 0..6 {
                        let input = sharp_input(width, height, 4, input_kind);
                        let mut ours = vec![0.0f32; input.len()];
                        GaussianBlur::new(width, height, 4, max, min, sigma, order)
                            .expect("blur builds")
                            .blur_4c(&input, &mut ours)
                            .expect("4c runs");
                        let expected = oracle::run_gaussian_blur_4c(
                            width, height, 4, max, min, sigma, code, &input,
                        )
                        .expect("oracle 4c blurs");
                        check_case(
                            &format!("4c {width}x{height} s{sigma} o{code} c{clamp} i{input_kind}"),
                            &ours,
                            &expected,
                            &mut worst,
                        );
                        groups += 1;
                    }
                }
            }
        }
    }
    println!("blur_4c: {groups} groups bitwise, worst max_abs={worst:.3e}");
    assert_eq!(worst, 0.0);
}

#[test]
fn in_place_matches_copy_blur_bitwise() {
    let mut groups = 0;
    for (width, height) in [(7, 5), (64, 48), (257, 131)] {
        for channels in [1, 4] {
            for sigma in [1.0, 30.0] {
                for (order, code) in [ORDERS[0], ORDERS[2]] {
                    let (max, min) = clamp_tables(channels, 2);
                    let input = sharp_input(width, height, channels, 0);
                    let mut placed = input.clone();
                    GaussianBlur::new(width, height, channels, &max, &min, sigma, order)
                        .expect("blur builds")
                        .blur_in_place(&mut placed)
                        .expect("in-place runs");
                    // The oracle has no in-place entry; blurring the same
                    // buffer through a copy is the same call upstream makes.
                    let expected = oracle::run_gaussian_blur(
                        width, height, channels, &max, &min, sigma, code, &input,
                    )
                    .expect("oracle blurs");
                    for (i, (a, b)) in placed.iter().zip(expected.iter()).enumerate() {
                        assert_eq!(
                            a.to_bits(),
                            b.to_bits(),
                            "in-place {width}x{height} ch{channels} pixel {i}"
                        );
                    }
                    groups += 1;
                }
            }
        }
    }
    println!("in-place: {groups} groups bitwise, max_abs=0.0");
}

#[test]
fn blur_is_deterministic_across_thread_counts() {
    let (width, height) = (64usize, 48usize);
    let input: Vec<f32> = (0..width * height * 4)
        .map(|i| (i.wrapping_mul(2_654_435_761) % 1000) as f32 / 1000.0 - 0.25)
        .collect();
    let (max, min) = clamp_tables(4, 2);
    let run = || {
        let mut output = vec![0.0f32; input.len()];
        GaussianBlur::new(
            width as u32,
            height as u32,
            4,
            &max,
            &min,
            2.5,
            GaussianOrder::One,
        )
        .expect("blur builds")
        .blur(&input, &mut output)
        .expect("blur runs");
        output
    };
    let run_pooled = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("pool");
        pool.install(run)
    };
    let one = run_pooled(1);
    for (name, other) in [("2 threads", run_pooled(2)), ("8 threads", run_pooled(8))] {
        assert_eq!(one.len(), other.len(), "{name}: length drift");
        for (i, (a, b)) in one.iter().zip(other.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: pixel {i} drifted");
        }
    }
    let default = run();
    assert_eq!(one.len(), default.len(), "default pool: length drift");
    for (i, (a, b)) in one.iter().zip(default.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "default pool: pixel {i} drifted");
    }
    println!("determinism: 1/2/8/default pools bitwise identical");
}

#[test]
fn blur_errors_are_typed() {
    assert_eq!(
        GaussianBlur::new(0, 8, 1, &[1.0], &[0.0], 1.0, GaussianOrder::Zero)
            .expect_err("zero width"),
        GaussianError::EmptyExtent
    );
    assert_eq!(
        GaussianBlur::new(8, 8, 5, &[1.0], &[0.0], 1.0, GaussianOrder::Zero)
            .expect_err("five channels"),
        GaussianError::BadChannels { channels: 5 }
    );
    assert_eq!(
        GaussianBlur::new(8, 8, 0, &[], &[], 1.0, GaussianOrder::Zero).expect_err("zero channels"),
        GaussianError::BadChannels { channels: 0 }
    );
    assert_eq!(
        GaussianBlur::new(8, 8, 2, &[1.0], &[0.0, 0.0], 1.0, GaussianOrder::Zero)
            .expect_err("short max"),
        GaussianError::ClampLength {
            expected: 2,
            max_have: 1,
            min_have: 2
        }
    );
    assert_eq!(
        GaussianBlur::new(8, 8, 1, &[1.0], &[0.0], 0.0, GaussianOrder::Zero)
            .expect_err("zero sigma"),
        GaussianError::BadSigma { sigma: 0.0 }
    );
    assert_eq!(
        GaussianBlur::new(8, 8, 1, &[1.0], &[0.0], -2.0, GaussianOrder::Zero)
            .expect_err("negative sigma"),
        GaussianError::BadSigma { sigma: -2.0 }
    );
    // NaN never equals itself, so the NaN sigma asserts by shape, not value.
    assert!(
        matches!(
            GaussianBlur::new(8, 8, 1, &[1.0], &[0.0], f32::NAN, GaussianOrder::Zero)
                .expect_err("NaN sigma"),
            GaussianError::BadSigma { sigma } if sigma.is_nan()
        ),
        "NaN sigma must refuse typed"
    );
    let mut blur =
        GaussianBlur::new(8, 8, 1, &[1.0], &[0.0], 1.0, GaussianOrder::Zero).expect("blur builds");
    assert_eq!(
        blur.blur(&[0.0; 8], &mut [0.0; 64])
            .expect_err("short input"),
        GaussianError::InputTooSmall { need: 64, have: 8 }
    );
    assert_eq!(
        blur.blur(&[0.0; 64], &mut [0.0; 8])
            .expect_err("short output"),
        GaussianError::OutputTooSmall { need: 64, have: 8 }
    );
    assert_eq!(
        blur.blur_4c(&[0.0; 64], &mut [0.0; 64])
            .expect_err("4c on 1ch"),
        GaussianError::NeedsFourChannels { channels: 1 }
    );
    assert_eq!(
        blur.blur_in_place(&mut [0.0; 8])
            .expect_err("short in-place"),
        GaussianError::InputTooSmall { need: 64, have: 8 }
    );
}

#[test]
fn oversized_buffers_leave_the_tail_untouched() {
    // E1: the output contract is "at least the plane"; extra floats must
    // stay exactly as found (the row loop takes exactly `height` chunks).
    let (width, height, channels) = (7u32, 5u32, 3u32);
    let need = width as usize * height as usize * channels as usize;
    let input = sharp_input(width, height, channels, 0);
    let (max, min) = clamp_tables(channels, 2);
    let mut exact = vec![0.0f32; need];
    GaussianBlur::new(width, height, channels, &max, &min, 2.5, GaussianOrder::One)
        .expect("blur builds")
        .blur(&input, &mut exact)
        .expect("exact runs");
    for extra in [1, width as usize * channels as usize] {
        let mut roomy = vec![f32::from_bits(0xDEAD_BEEF); need + extra];
        roomy[..need].fill(0.0);
        GaussianBlur::new(width, height, channels, &max, &min, 2.5, GaussianOrder::One)
            .expect("blur builds")
            .blur(&input, &mut roomy)
            .expect("roomy runs");
        assert_eq!(roomy[..need], exact[..], "extra {extra}: plane drifted");
        for (i, v) in roomy[need..].iter().enumerate() {
            assert_eq!(
                v.to_bits(),
                0xDEAD_BEEF,
                "extra {extra}: tail float {i} touched"
            );
        }
    }
}
