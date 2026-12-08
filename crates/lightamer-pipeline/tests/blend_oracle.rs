// SPDX-License-Identifier: GPL-3.0-or-later
//! Uniform-blend gates: Rust twins vs the verbatim row functions, and the
//! pipe's blend step vs the twins.
//!
//! The oracle probes call the renamed verbatim row functions directly (no
//! glue math between the gate and upstream bytes); `out` starts as a copy
//! of the module-output face on both sides. Bitwise equality holds because
//! both sides compile strict IEEE (`-ffp-contract=off -fno-fast-math` on the
//! C side, no fused ops on the Rust side) and run the same op order.

#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use lightamer_blend::{BlendSettings, blend_uniform_lab, blend_uniform_rgb};
use lightamer_oracle::{probe_blend_lab_normal, probe_blend_rgb_normal};

/// Deterministic 32-bit xorshift: fixed seed, no global state.
struct XorShift32(u32);

impl XorShift32 {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Small whole-number magnitudes as exact `f32` (the modulo bounds fit `u16`).
    fn small(&mut self, modulus: u32) -> f32 {
        f32::from(u16::try_from(self.next() % modulus).expect("modulus bounds the value"))
    }

    /// Floats spanning the interesting bands: negatives, unit range,
    /// highlights above 1, infinities, and the canonical quiet NaN.
    fn next_face_value(&mut self) -> f32 {
        match self.next() % 8 {
            0 => f32::from_bits(0x7fc0_0000),
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => -5.0 + self.small(1000) * 0.01,
            4 => self.small(2000) * 0.001 - 1.0,
            _ => self.small(3000) * 0.001,
        }
    }
}

/// Two faces: the module input and the module output.
fn faces(pixels: usize, seed: u32) -> (Vec<f32>, Vec<f32>) {
    let mut rng = XorShift32(seed);
    let a: Vec<f32> = (0..pixels * 4).map(|_| rng.next_face_value()).collect();
    let b: Vec<f32> = (0..pixels * 4).map(|_| rng.next_face_value()).collect();
    (a, b)
}

const OPACITIES: [f64; 6] = [0.0, 25.0, 50.0, 75.0, 100.0, 33.3];

fn assert_bits_equal(left: &[f32], right: &[f32], what: &str) {
    assert_eq!(left.len(), right.len(), "{what}: length");
    for (index, (l, r)) in left.iter().zip(right.iter()).enumerate() {
        assert_eq!(
            l.to_bits(),
            r.to_bits(),
            "{what}: pixel {} lane {}: {l:e} vs {r:e}",
            index / 4,
            index % 4
        );
    }
}

#[test]
fn uniform_rgb_matches_oracle_bitwise() {
    for (pixels, seed) in [(64, 11), (91, 12)] {
        let (a, b) = faces(pixels, seed);
        for opacity in OPACITIES {
            let settings = BlendSettings::checked(opacity).unwrap();
            let factor = settings.factor();
            let mask = vec![factor; pixels];
            let mut rust_out = b.clone();
            blend_uniform_rgb(&a, &mut rust_out, settings.opacity).unwrap();
            let mut oracle_out = b.clone();
            probe_blend_rgb_normal(&a, &b, &mut oracle_out, &mask, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("rgb {pixels}px opacity {opacity}"),
            );
        }
    }
}

#[test]
fn uniform_lab_matches_oracle_bitwise() {
    for (pixels, seed) in [(64, 13), (91, 14)] {
        let (a, b) = faces(pixels, seed);
        for opacity in OPACITIES {
            let settings = BlendSettings::checked(opacity).unwrap();
            let factor = settings.factor();
            let mask = vec![factor; pixels];
            let mut rust_out = b.clone();
            blend_uniform_lab(&a, &mut rust_out, settings.opacity).unwrap();
            let mut oracle_out = b.clone();
            probe_blend_lab_normal(&a, &b, &mut oracle_out, &mask, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("lab {pixels}px opacity {opacity}"),
            );
        }
    }
}

/// Odd row width (13): the C stride counts pixels, the Rust twin chunks
/// fours — the second size above already covers it, this pins the layout
/// contract explicitly at a non-multiple-of-anything width.
#[test]
fn odd_width_matches_oracle_both_spaces() {
    let pixels = 13 * 7;
    let (a, b) = faces(pixels, 15);
    let settings = BlendSettings::checked(50.0).unwrap();
    let mask = vec![settings.factor(); pixels];
    let mut rust_out = b.clone();
    blend_uniform_rgb(&a, &mut rust_out, settings.opacity).unwrap();
    let mut oracle_out = b.clone();
    probe_blend_rgb_normal(&a, &b, &mut oracle_out, &mask, pixels);
    assert_bits_equal(&rust_out, &oracle_out, "rgb 13x7");
    let mut rust_out = b.clone();
    blend_uniform_lab(&a, &mut rust_out, settings.opacity).unwrap();
    let mut oracle_out = b.clone();
    probe_blend_lab_normal(&a, &b, &mut oracle_out, &mask, pixels);
    assert_bits_equal(&rust_out, &oracle_out, "lab 13x7");
}
