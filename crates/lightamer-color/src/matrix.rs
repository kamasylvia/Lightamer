// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::doc_markdown,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]
// Verbatim upstream arithmetic and docs: indices are constant-bounded
// loops and the comparisons are the exact ones the C code makes.
// Padded 3x3 matrix math, transcribed from darktable's `dttypes.h` and
// `matrices.c` @ 0217b5f1d5 (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-02 transcribed to Rust for the colorin
// module (transpose, product, float inverse in upstream expression order).

/// Padded 3x3 matrix (`dt_colormatrix_t`): the fourth row/column stay zero.
pub type Mat3 = [[f32; 4]; 4];

/// Transpose of a padded 3x3 matrix (`transpose_3xSSE`).
#[must_use]
pub fn transpose(input: &Mat3) -> Mat3 {
    let mut out = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = input[j][i];
        }
    }
    out
}

/// Padded matrix product (`dt_colormatrix_mul`): upstream's accumulation
/// order is `sum += m1[k][j] * m2[j][i]` for j = 0, 1, 2.
#[must_use]
pub fn mul(m1: &Mat3, m2: &Mat3) -> Mat3 {
    let mut dst = [[0.0; 4]; 4];
    for k in 0..3 {
        for i in 0..3 {
            let mut sum = 0.0f32;
            for j in 0..3 {
                sum += m1[k][j] * m2[j][i];
            }
            dst[k][i] = sum;
        }
    }
    dst
}

/// The invalid-matrix marker (`dt_mark_colormatrix_invalid`): NaN.
#[must_use]
pub fn invalid() -> Mat3 {
    let mut m = [[0.0; 4]; 4];
    m[0][0] = f32::NAN;
    m
}

/// Whether the marker lane is finite (`dt_is_valid_colormatrix`).
#[must_use]
pub fn is_valid(m: &Mat3) -> bool {
    m[0][0].is_finite()
}

/// Flat 3x3 inverse (`mat3inv`): upstream's cofactor expressions, same
/// order and the same 1e-7 determinant cutoff.
#[must_use]
pub fn inv3_flat(src: &[f32; 9]) -> Option<[f32; 9]> {
    let a = |y: usize, x: usize| src[(y - 1) * 3 + (x - 1)];
    let det = a(1, 1) * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3))
        - a(2, 1) * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3))
        + a(3, 1) * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3));
    if det.abs() < 1e-7f32 {
        return None;
    }
    let inv_det = 1.0f32 / det;
    let mut dst = [0.0f32; 9];
    let mut b = |y: usize, x: usize, value: f32| dst[(y - 1) * 3 + (x - 1)] = value;
    b(1, 1, inv_det * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3)));
    b(1, 2, -inv_det * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3)));
    b(1, 3, inv_det * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)));
    b(2, 1, -inv_det * (a(3, 3) * a(2, 1) - a(3, 1) * a(2, 3)));
    b(2, 2, inv_det * (a(3, 3) * a(1, 1) - a(3, 1) * a(1, 3)));
    b(2, 3, -inv_det * (a(2, 3) * a(1, 1) - a(2, 1) * a(1, 3)));
    b(3, 1, inv_det * (a(3, 2) * a(2, 1) - a(3, 1) * a(2, 2)));
    b(3, 2, -inv_det * (a(3, 2) * a(1, 1) - a(3, 1) * a(1, 2)));
    b(3, 3, inv_det * (a(2, 2) * a(1, 1) - a(2, 1) * a(1, 2)));
    Some(dst)
}

/// Padded 3x3 inverse (`mat3SSEinv`): same arithmetic as [`inv3_flat`] on
/// the upper-left block; [`None`] on a singular input.
#[must_use]
pub fn inv3_padded(src: &Mat3) -> Option<Mat3> {
    let flat: [f32; 9] = std::array::from_fn(|k| src[k / 3][k % 3]);
    let inv = inv3_flat(&flat)?;
    let mut out = [[0.0; 4]; 4];
    for k in 0..9 {
        out[k / 3][k % 3] = inv[k];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::indexing_slicing,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::needless_range_loop,
        clippy::manual_memcpy
    )]
    use super::{Mat3, inv3_flat, inv3_padded, mul, transpose};

    fn identity() -> Mat3 {
        let mut m = [[0.0; 4]; 4];
        for (i, row) in m.iter_mut().enumerate().take(3) {
            row[i] = 1.0;
        }
        m
    }

    #[test]
    fn transpose_round_trips() {
        let mut m = identity();
        m[0][1] = 2.0;
        let back = transpose(&transpose(&m));
        assert_eq!(back, m);
    }

    #[test]
    fn mul_matches_hand_product() {
        let mut a = identity();
        a[0][1] = 2.0;
        let mut b = identity();
        b[1][2] = 3.0;
        let p = mul(&a, &b);
        assert_eq!(p[0][2], 6.0);
        assert_eq!(p[1][1], 1.0);
    }

    #[test]
    fn inverse_round_trips_through_identity() {
        let mut m = identity();
        m[0][1] = 0.5;
        m[2][0] = -0.25;
        let inv = inv3_padded(&m).expect("nonsingular");
        let p = mul(&m, &inv);
        for i in 0..3 {
            for j in 0..3 {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((p[i][j] - want).abs() < 1e-6, "({i},{j}) = {}", p[i][j]);
            }
        }
    }

    #[test]
    fn singular_refuses() {
        let zeros = [0.0f32; 9];
        assert!(inv3_flat(&zeros).is_none());
    }
}
