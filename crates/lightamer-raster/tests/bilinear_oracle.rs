// SPDX-License-Identifier: GPL-3.0-or-later
//! Bilinear interpolation against the verbatim upstream oracle: upscale,
//! downscale, identity, and 1-wide extents × 1/3/4 channels, plus the 6-lane
//! manifold-upscale shape. Gate: bitwise (`max_abs == 0.0`); any drift stops
//! here, never widens.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use lightamer_oracle as oracle;
use lightamer_raster::interpolation::{BilinearError, interpolate_bilinear};
use lightamer_testkit::compare_planes;

/// `(width_in, height_in, width_out, height_out)`: up ×2 / ×1.5 / ×4.7,
/// down ÷2 / ÷3 / ÷1.7, identity, and 1-wide extents.
const CASES: [(u32, u32, u32, u32); 11] = [
    (8, 6, 16, 12),
    (8, 6, 12, 9),
    (10, 10, 47, 47),
    (16, 12, 8, 6),
    (15, 9, 5, 3),
    (17, 10, 10, 6),
    (9, 7, 9, 7),
    (1, 8, 3, 16),
    (8, 1, 16, 3),
    (1, 1, 4, 5),
    (5, 4, 1, 1),
];

/// Deterministic plane: ramps, negatives, and overshoots (no NaNs).
fn pattern(width: u32, height: u32, channels: u32) -> Vec<f32> {
    let (w, h, ch) = (width as usize, height as usize, channels as usize);
    let mut out = Vec::with_capacity(w * h * ch);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let px = [
                fx * 1.5 - 0.25,
                fy * fy * 2.0 - 0.5,
                (fx * fy * 7.0).fract() - 0.125,
                if (x + y) % 2 == 0 { 1.0 } else { 0.35 },
            ];
            out.extend_from_slice(&px[..ch]);
        }
    }
    out
}

#[test]
fn bilinear_matches_oracle_bitwise() {
    let mut groups = 0;
    let mut worst = 0.0f32;
    for (w_in, h_in, w_out, h_out) in CASES {
        for channels in [1, 3, 4] {
            let input = pattern(w_in, h_in, channels);
            let mut ours = vec![0.0f32; w_out as usize * h_out as usize * channels as usize];
            interpolate_bilinear(&input, w_in, h_in, &mut ours, w_out, h_out, channels)
                .expect("bilinear runs");
            let expected =
                oracle::run_interpolate_bilinear(&input, w_in, h_in, w_out, h_out, channels)
                    .expect("oracle interpolates");
            let name = format!("{w_in}x{h_in}->{w_out}x{h_out} ch{channels}");
            assert_eq!(ours.len(), expected.len(), "{name}: length drift");
            for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
                assert_eq!(a.to_bits(), b.to_bits(), "{name}: pixel {i} ({a} vs {b})");
            }
            let diff = compare_planes(&ours, &expected);
            if diff.max_abs > worst {
                worst = diff.max_abs;
            }
            groups += 1;
        }
    }
    println!("bilinear: {groups} groups bitwise, worst max_abs={worst:.3e}");
    assert_eq!(worst, 0.0);
}

#[test]
fn bilinear_errors_are_typed() {
    assert_eq!(
        interpolate_bilinear(&[0.0; 4], 0, 2, &mut [0.0; 4], 2, 2, 1).expect_err("zero w_in"),
        BilinearError::EmptyExtent
    );
    assert_eq!(
        interpolate_bilinear(&[0.0; 4], 2, 2, &mut [0.0; 4], 2, 0, 1).expect_err("zero h_out"),
        BilinearError::EmptyExtent
    );
    assert_eq!(
        interpolate_bilinear(&[0.0; 4], 2, 2, &mut [0.0; 4], 2, 2, 0).expect_err("zero channels"),
        BilinearError::ZeroChannels
    );
    assert_eq!(
        interpolate_bilinear(&[0.0; 3], 2, 2, &mut [0.0; 16], 4, 4, 1).expect_err("short input"),
        BilinearError::InputTooSmall { need: 4, have: 3 }
    );
    assert_eq!(
        interpolate_bilinear(&[0.0; 4], 2, 2, &mut [0.0; 15], 4, 4, 1).expect_err("short output"),
        BilinearError::OutputTooSmall { need: 16, have: 15 }
    );
    assert_eq!(
        interpolate_bilinear(&[], u32::MAX, u32::MAX, &mut [], 2, 2, u32::MAX)
            .expect_err("u64 overflow"),
        BilinearError::SizeOverflow
    );
}

#[test]
fn oversized_output_leaves_the_tail_untouched() {
    // E1: same contract as the gaussian blur — extra floats stay as found.
    let (w_in, h_in, w_out, h_out, ch) = (5u32, 4u32, 9u32, 7u32, 3u32);
    let need = w_out as usize * h_out as usize * ch as usize;
    let input = pattern(w_in, h_in, ch);
    let mut exact = vec![0.0f32; need];
    interpolate_bilinear(&input, w_in, h_in, &mut exact, w_out, h_out, ch).expect("exact runs");
    for extra in [1, w_out as usize * ch as usize] {
        let mut roomy = vec![f32::from_bits(0xDEAD_BEEF); need + extra];
        roomy[..need].fill(0.0);
        interpolate_bilinear(&input, w_in, h_in, &mut roomy, w_out, h_out, ch).expect("roomy runs");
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

/// Six-lane plane (the manifold upscale shape): two 3-lane halves with
/// disjoint value ranges, so a lane mix-up cannot hide.
fn pattern_6ch(width: u32, height: u32) -> Vec<f32> {
    let (w, h) = (width as usize, height as usize);
    let mut out = Vec::with_capacity(w * h * 6);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            out.extend_from_slice(&[
                fx * 1.5 - 0.25,
                fy * fy * 2.0 - 0.5,
                (fx * fy * 7.0).fract() - 0.125,
                10.0 + fx * 3.0,
                -7.0 + fy * fy * 5.0,
                (fx * 3.0 + fy * 5.0).fract() * 4.0 - 2.0,
            ]);
        }
    }
    out
}

#[test]
fn bilinear_6ch_matches_oracle_bitwise() {
    // B7-3: pins the manifold-upscale path (`cacorrectrgb` upscales its
    // packed 6-lane manifolds to full resolution through this call).
    let mut groups = 0;
    let mut worst = 0.0f32;
    for (w_in, h_in, w_out, h_out) in CASES {
        let input = pattern_6ch(w_in, h_in);
        let mut ours = vec![0.0f32; w_out as usize * h_out as usize * 6];
        interpolate_bilinear(&input, w_in, h_in, &mut ours, w_out, h_out, 6).expect("runs");
        let expected = oracle::run_interpolate_bilinear(&input, w_in, h_in, w_out, h_out, 6)
            .expect("oracle interpolates");
        let name = format!("{w_in}x{h_in}->{w_out}x{h_out} ch6");
        assert_eq!(ours.len(), expected.len(), "{name}: length drift");
        for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: pixel {i} ({a} vs {b})");
        }
        let diff = compare_planes(&ours, &expected);
        if diff.max_abs > worst {
            worst = diff.max_abs;
        }
        groups += 1;
    }
    println!("bilinear 6ch: {groups} groups bitwise, worst max_abs={worst:.3e}");
    assert_eq!(worst, 0.0);
}
