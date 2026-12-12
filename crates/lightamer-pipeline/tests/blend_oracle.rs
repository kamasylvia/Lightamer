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

// ---- B14-2a: the eleven remaining modes per space -------------------------

use lightamer_blend::{
    BlendMode, blend_masked_lab_mode, blend_masked_rgb_mode, blend_uniform_lab_mode,
    blend_uniform_rgb_mode,
};
use lightamer_oracle::{
    probe_blend_lab_add, probe_blend_lab_average, probe_blend_lab_bounded, probe_blend_lab_darken,
    probe_blend_lab_difference2, probe_blend_lab_lighten, probe_blend_lab_multiply,
    probe_blend_lab_overlay, probe_blend_lab_screen, probe_blend_lab_softlight,
    probe_blend_lab_subtract, probe_blend_rgb_add, probe_blend_rgb_average,
    probe_blend_rgb_bounded, probe_blend_rgb_darken, probe_blend_rgb_difference,
    probe_blend_rgb_lighten, probe_blend_rgb_multiply, probe_blend_rgb_overlay,
    probe_blend_rgb_screen, probe_blend_rgb_softlight, probe_blend_rgb_subtract,
};

/// One probe signature: four faces plus the pixel stride, like the C doors.
type BlendProbe = fn(&[f32], &[f32], &mut [f32], &[f32], usize);

/// The display-RGB row for a mode; `difference2` has no row of its own and
/// maps to `probe_blend_rgb_difference` (`_choose_blend_func`).
fn rgb_probe(mode: BlendMode) -> BlendProbe {
    match mode {
        BlendMode::Normal2 => probe_blend_rgb_normal,
        BlendMode::Average => probe_blend_rgb_average,
        BlendMode::Difference2 => probe_blend_rgb_difference,
        BlendMode::Bounded => probe_blend_rgb_bounded,
        BlendMode::Lighten => probe_blend_rgb_lighten,
        BlendMode::Darken => probe_blend_rgb_darken,
        BlendMode::Screen => probe_blend_rgb_screen,
        BlendMode::Multiply => probe_blend_rgb_multiply,
        BlendMode::Add => probe_blend_rgb_add,
        BlendMode::Subtract => probe_blend_rgb_subtract,
        BlendMode::Overlay => probe_blend_rgb_overlay,
        BlendMode::SoftLight => probe_blend_rgb_softlight,
    }
}

/// The Lab row for a mode.
fn lab_probe(mode: BlendMode) -> BlendProbe {
    match mode {
        BlendMode::Normal2 => probe_blend_lab_normal,
        BlendMode::Average => probe_blend_lab_average,
        BlendMode::Difference2 => probe_blend_lab_difference2,
        BlendMode::Bounded => probe_blend_lab_bounded,
        BlendMode::Lighten => probe_blend_lab_lighten,
        BlendMode::Darken => probe_blend_lab_darken,
        BlendMode::Screen => probe_blend_lab_screen,
        BlendMode::Multiply => probe_blend_lab_multiply,
        BlendMode::Add => probe_blend_lab_add,
        BlendMode::Subtract => probe_blend_lab_subtract,
        BlendMode::Overlay => probe_blend_lab_overlay,
        BlendMode::SoftLight => probe_blend_lab_softlight,
    }
}

/// Display lanes: negatives, both zeros, the unit range, highlights above 1.
const RGB_LANES: [f32; 8] = [-0.5, 0.0, -0.0, 0.25, 0.5, 0.75, 1.0, 1.5];
/// Mask values, feather band included.
const MASKS: [f32; 5] = [0.0, 0.25, 0.5, 0.8, 1.0];
/// Lab L lanes: below black, black, mid, white, above white.
const LAB_L: [f32; 5] = [-10.0, 0.0, 37.5, 100.0, 130.0];
/// Lab a/b lanes: below and above the ±1 scaled range, both signs.
const LAB_AB: [f32; 5] = [-153.6, -60.0, 0.0, 60.0, 153.6];

/// Display-RGB matrix: every `(a, b)` lane pair crossed with every mask value
/// (64 × 5 = 320 pixels).
fn rgb_matrix() -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut a = Vec::with_capacity(320 * 4);
    let mut b = Vec::with_capacity(320 * 4);
    let mut mask = Vec::with_capacity(320);
    for m in MASKS {
        for av in RGB_LANES {
            for bv in RGB_LANES {
                a.extend_from_slice(&[av, av, av, 0.0]);
                b.extend_from_slice(&[bv, bv, bv, 0.0]);
                mask.push(m);
            }
        }
    }
    (a, b, mask)
}

/// Lab matrix: every (L, a, b) triple of the lane grid against every other
/// (125 × 125 = 15625 pixels; 15625 = 976 × 16 + 9, so the row tail is
/// covered), masks cycling through [`MASKS`].
fn lab_matrix() -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let mut triples = Vec::with_capacity(125);
    for l in LAB_L {
        for a in LAB_AB {
            for b in LAB_AB {
                triples.push([l, a, b]);
            }
        }
    }
    let mut a = Vec::with_capacity(15_625 * 4);
    let mut b = Vec::with_capacity(15_625 * 4);
    let mut mask = Vec::with_capacity(15_625);
    for (index, ta) in triples.iter().enumerate() {
        for tb in &triples {
            a.extend_from_slice(&[ta[0], ta[1], ta[2], 0.0]);
            b.extend_from_slice(&[tb[0], tb[1], tb[2], 0.0]);
            mask.push(MASKS[index % MASKS.len()]);
        }
    }
    (a, b, mask)
}

/// Every RGB mode against the verbatim rows, bitwise: the lane matrix under
/// uniform opacities 0…100 (plus 33.3 for rounding), the same matrix under
/// the per-pixel mask at 100 % and 50 %, and two random faces (13 px and
/// 37 px, NaN and ±∞ included) under both paths.
#[test]
fn every_rgb_mode_matches_oracle_bitwise() {
    let (a, b, matrix_mask) = rgb_matrix();
    let pixels = matrix_mask.len();
    assert_eq!(pixels, 320);
    for mode in BlendMode::ALL {
        let probe = rgb_probe(mode);
        for opacity in [0.0f32, 25.0, 50.0, 80.0, 100.0, 33.3] {
            let mask = vec![opacity / 100.0; pixels];
            let mut rust_out = b.clone();
            blend_uniform_rgb_mode(&a, &mut rust_out, opacity, mode).unwrap();
            let mut oracle_out = b.clone();
            probe(&a, &b, &mut oracle_out, &mask, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("rgb {mode:?} uniform opacity {opacity}"),
            );
        }
        for opacity in [100.0f32, 50.0] {
            let premultiplied: Vec<f32> =
                matrix_mask.iter().map(|m| m * (opacity / 100.0)).collect();
            let mut rust_out = b.clone();
            blend_masked_rgb_mode(&a, &mut rust_out, opacity, &matrix_mask, mode).unwrap();
            let mut oracle_out = b.clone();
            probe(&a, &b, &mut oracle_out, &premultiplied, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("rgb {mode:?} masked opacity {opacity}"),
            );
        }
        for (random_pixels, seed) in [(13usize, 31u32), (37, 32)] {
            let (ra, rb) = faces(random_pixels, seed);
            let factor = 50.0f32 / 100.0;
            let uniform = vec![factor; random_pixels];
            let mut rust_out = rb.clone();
            blend_uniform_rgb_mode(&ra, &mut rust_out, 50.0, mode).unwrap();
            let mut oracle_out = rb.clone();
            probe(&ra, &rb, &mut oracle_out, &uniform, random_pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("rgb {mode:?} random {random_pixels}px uniform"),
            );
            let mut rng = XorShift32(seed ^ 0x5eed);
            let mut random_mask = Vec::with_capacity(random_pixels);
            let mut premultiplied = Vec::with_capacity(random_pixels);
            for _ in 0..random_pixels {
                let raw = rng.small(1000) * 0.001;
                random_mask.push(raw);
                premultiplied.push(raw * factor);
            }
            let mut rust_out = rb.clone();
            blend_masked_rgb_mode(&ra, &mut rust_out, 50.0, &random_mask, mode).unwrap();
            let mut oracle_out = rb.clone();
            probe(&ra, &rb, &mut oracle_out, &premultiplied, random_pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("rgb {mode:?} random {random_pixels}px masked"),
            );
        }
    }
}

/// Every Lab mode against the verbatim rows, bitwise; same case shape as the
/// RGB twin over the Lab lane grid.
#[test]
fn every_lab_mode_matches_oracle_bitwise() {
    let (a, b, matrix_mask) = lab_matrix();
    let pixels = matrix_mask.len();
    assert_eq!(pixels, 15_625);
    for mode in BlendMode::ALL {
        let probe = lab_probe(mode);
        for opacity in [0.0f32, 25.0, 50.0, 80.0, 100.0, 33.3] {
            let mask = vec![opacity / 100.0; pixels];
            let mut rust_out = b.clone();
            blend_uniform_lab_mode(&a, &mut rust_out, opacity, mode).unwrap();
            let mut oracle_out = b.clone();
            probe(&a, &b, &mut oracle_out, &mask, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("lab {mode:?} uniform opacity {opacity}"),
            );
        }
        for opacity in [100.0f32, 50.0] {
            let premultiplied: Vec<f32> =
                matrix_mask.iter().map(|m| m * (opacity / 100.0)).collect();
            let mut rust_out = b.clone();
            blend_masked_lab_mode(&a, &mut rust_out, opacity, &matrix_mask, mode).unwrap();
            let mut oracle_out = b.clone();
            probe(&a, &b, &mut oracle_out, &premultiplied, pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("lab {mode:?} masked opacity {opacity}"),
            );
        }
        for (random_pixels, seed) in [(13usize, 41u32), (37, 42)] {
            let (ra, rb) = faces(random_pixels, seed);
            let factor = 50.0f32 / 100.0;
            let uniform = vec![factor; random_pixels];
            let mut rust_out = rb.clone();
            blend_uniform_lab_mode(&ra, &mut rust_out, 50.0, mode).unwrap();
            let mut oracle_out = rb.clone();
            probe(&ra, &rb, &mut oracle_out, &uniform, random_pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("lab {mode:?} random {random_pixels}px uniform"),
            );
            let mut rng = XorShift32(seed ^ 0x5eed);
            let mut random_mask = Vec::with_capacity(random_pixels);
            let mut premultiplied = Vec::with_capacity(random_pixels);
            for _ in 0..random_pixels {
                let raw = rng.small(1000) * 0.001;
                random_mask.push(raw);
                premultiplied.push(raw * factor);
            }
            let mut rust_out = rb.clone();
            blend_masked_lab_mode(&ra, &mut rust_out, 50.0, &random_mask, mode).unwrap();
            let mut oracle_out = rb.clone();
            probe(&ra, &rb, &mut oracle_out, &premultiplied, random_pixels);
            assert_bits_equal(
                &rust_out,
                &oracle_out,
                &format!("lab {mode:?} random {random_pixels}px masked"),
            );
        }
    }
}

/// The mode selector reaches the pixels: at m = 0.5 every non-default RGB
/// mode leaves at least one colour lane different from normal2's run (had
/// `apply_rgb` dropped the mode, all twelve would be identical), and every
/// mode's masked output differs from both faces somewhere on the RGB matrix.
/// The Lab matrix gets the same selector check against normal2 (its m = 0
/// output is only bitwise the input for RGB: Lab rescales through f32).
#[test]
fn every_mode_changes_the_pixels() {
    let (a, b, mask) = rgb_matrix();
    let pixels = mask.len();
    let mut normal = b.clone();
    blend_uniform_rgb_mode(&a, &mut normal, 50.0, BlendMode::Normal2).unwrap();
    for mode in BlendMode::ALL {
        let mut out = b.clone();
        blend_uniform_rgb_mode(&a, &mut out, 50.0, mode).unwrap();
        if mode != BlendMode::Normal2 {
            assert_ne!(out, normal, "{mode:?} must differ from normal2");
        }
        let mut masked = b.clone();
        blend_masked_rgb_mode(&a, &mut masked, 100.0, &mask, mode).unwrap();
        let differs = |face: &[f32]| {
            (0..pixels).any(|pixel| {
                (0..3).any(|lane| {
                    masked[pixel * 4 + lane].to_bits() != face[pixel * 4 + lane].to_bits()
                })
            })
        };
        assert!(differs(&a), "{mode:?} equals the module input face");
        assert!(differs(&b), "{mode:?} equals the module output face");
    }
    let (lab_a, lab_b, lab_mask) = lab_matrix();
    let mut lab_normal = lab_b.clone();
    blend_masked_lab_mode(
        &lab_a,
        &mut lab_normal,
        100.0,
        &lab_mask,
        BlendMode::Normal2,
    )
    .unwrap();
    for mode in BlendMode::ALL
        .into_iter()
        .filter(|m| *m != BlendMode::Normal2)
    {
        let mut out = lab_b.clone();
        blend_masked_lab_mode(&lab_a, &mut out, 100.0, &lab_mask, mode).unwrap();
        assert_ne!(out, lab_normal, "lab {mode:?} must differ from normal2");
    }
}
