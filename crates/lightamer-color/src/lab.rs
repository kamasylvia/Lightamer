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
// Lab / XYZ / ProPhoto / HSV conversions, transcribed from darktable's
// `colorspaces_inline_conversions.h` @ 932be3daa (Copyright (C)
// 2017-2023 darktable developers). Modified for Lightamer: 2026-12-02
// transcribed to Rust for colorin's Lab-output and DNG-look legs.

/// D50 white point (`d50`, `colorspaces_inline_conversions.h:49`).
pub const D50: [f32; 4] = [0.9642, 1.0, 0.8249, 0.0];
/// Inverse D50 white point (`d50_inv`, same line).
pub const D50_INV: [f32; 4] = [1.0 / 0.9642, 1.0, 1.0 / 0.8249, 0.0];

/// XYZ to Lab under D50 (`dt_XYZ_to_Lab`).
#[must_use]
pub fn xyz_to_lab(xyz: [f32; 4]) -> [f32; 4] {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    let mut f = [0.0f32; 4];
    for i in 0..4 {
        let x = xyz[i] * D50_INV[i];
        f[i] = if x > EPSILON {
            x.cbrt()
        } else {
            // `(kappa * x + 16) * (1 / 116)`, not `/ 116`: the rounded
            // reciprocal is what upstream multiplies by (1 ulp apart).
            (KAPPA * x + 16.0) * (1.0 / 116.0)
        };
    }
    let coeff = [116.0f32, 500.0, -200.0, 0.0];
    let offset = [16.0f32, 0.0, 0.0, 0.0];
    let zero = [0.0f32; 4];
    let tmp1 = [f[1], f[0], f[2], f[3]];
    let tmp2 = [zero[0], f[1], f[1], zero[0]];
    let mut lab = [0.0f32; 4];
    for c in 0..4 {
        lab[c] = coeff[c] * (tmp1[c] - tmp2[c]) - offset[c];
    }
    lab
}

/// One inverse Lab transfer value (`lab_f_inv`).
fn lab_f_inv(x: f32) -> f32 {
    const EPSILON: f32 = 0.206_896_56;
    const KAPPA: f32 = 24389.0 / 27.0;
    if x > EPSILON {
        x * x * x
    } else {
        (116.0 * x - 16.0) / KAPPA
    }
}

/// Lab to XYZ under D50 (`dt_Lab_to_XYZ`).
#[must_use]
pub fn lab_to_xyz(lab: [f32; 4]) -> [f32; 4] {
    let f = [lab[1], lab[0], lab[2], lab[3]];
    let offset = [0.0f32, 16.0, 0.0, 0.0];
    let coeff = [1.0f32 / 500.0, 1.0 / 116.0, -1.0 / 200.0, 0.0];
    let add_coeff = [1.0f32, 0.0, 1.0, 0.0];
    let mut scaled = [0.0f32; 4];
    for c in 0..4 {
        scaled[c] = (f[c] + offset[c]) * coeff[c];
    }
    let mut inv = [0.0f32; 4];
    for c in 0..4 {
        inv[c] = lab_f_inv(scaled[c] + scaled[1] * add_coeff[c]);
    }
    let mut xyz = [0.0f32; 4];
    for c in 0..4 {
        xyz[c] = D50[c] * inv[c];
    }
    xyz
}

/// XYZ to ProPhoto RGB under D50 (`dt_XYZ_to_prophotorgb`).
#[must_use]
pub fn xyz_to_prophoto(xyz: [f32; 4]) -> [f32; 4] {
    const M: [[f32; 4]; 3] = [
        [1.345_943_3, -0.544_598_9, 0.0, 0.0],
        [-0.255_607_5, 1.508_167_3, 0.0, 0.0],
        [-0.051_111_8, 0.020_535_1, 1.211_812_8, 0.0],
    ];
    apply_transposed(xyz, &M)
}

/// ProPhoto RGB to XYZ under D50 (`dt_prophotorgb_to_XYZ`).
#[must_use]
pub fn prophoto_to_xyz(rgb: [f32; 4]) -> [f32; 4] {
    const M: [[f32; 4]; 3] = [
        [0.797_674_9, 0.288_040_2, 0.0, 0.0],
        [0.135_191_7, 0.711_874_1, 0.0, 0.0],
        [0.031_353_4, 0.000_085_7, 0.825_210_0, 0.0],
    ];
    apply_transposed(rgb, &M)
}

/// Lab to ProPhoto (`dt_Lab_to_prophotorgb`); returns the XYZ Y as upstream.
#[must_use]
pub fn lab_to_prophoto(lab: [f32; 4]) -> ([f32; 4], f32) {
    let xyz = lab_to_xyz(lab);
    (xyz_to_prophoto(xyz), xyz[1])
}

/// ProPhoto to Lab (`dt_prophotorgb_to_Lab`).
#[must_use]
pub fn prophoto_to_lab(rgb: [f32; 4]) -> [f32; 4] {
    xyz_to_lab(prophoto_to_xyz(rgb))
}

/// `dt_apply_transposed_color_matrix`: `out[r] = m[0][r]*in[0] +
/// m[1][r]*in[1] + m[2][r]*in[2]`.
#[must_use]
pub fn apply_transposed(input: [f32; 4], matrix: &[[f32; 4]]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for r in 0..4 {
        out[r] = matrix[0][r] * input[0] + matrix[1][r] * input[1] + matrix[2][r] * input[2];
    }
    out
}

/// `dt_apply_color_matrix_by_row`, the row-packed variant.
#[must_use]
pub fn apply_by_row(input: [f32; 4], rows: &[[f32; 4]]) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    for r in 0..4 {
        out[r] = rows[0][r] * input[0] + rows[1][r] * input[1] + rows[2][r] * input[2];
    }
    out
}

/// `dt_RGB_to_Lab` through three row-packed matrix rows.
#[must_use]
pub fn rgb_to_lab(rgb: [f32; 4], rows: &[[f32; 4]]) -> [f32; 4] {
    xyz_to_lab(apply_by_row(rgb, rows))
}

fn min3(rgb: [f32; 4]) -> f32 {
    rgb[0].min(rgb[1]).min(rgb[2])
}

fn max3(rgb: [f32; 4]) -> f32 {
    rgb[0].max(rgb[1]).max(rgb[2])
}

fn rgb_to_hue(rgb: [f32; 4], max: f32, delta: f32) -> f32 {
    let hue = if rgb[0] == max {
        (rgb[1] - rgb[2]) / delta
    } else if rgb[1] == max {
        2.0 + (rgb[2] - rgb[0]) / delta
    } else {
        4.0 + (rgb[0] - rgb[1]) / delta
    };
    hue / 6.0
}

fn hue_to_rgb(hue: f32, c: f32, m: f32) -> [f32; 4] {
    let h6 = hue * 6.0;
    let top = c + m;
    let min = m;
    let inc = (h6 % 2.0) * c + m;
    let dec = (2.0 - h6 % 2.0) * c + m;
    let i = h6.floor() as i32;
    let mut rgb = [0.0f32; 4];
    if i == 0 || i == 6 {
        rgb[0] = top;
        rgb[1] = inc;
        rgb[2] = min;
    } else if i == 1 {
        rgb[0] = dec;
        rgb[1] = top;
        rgb[2] = min;
    } else if i == 2 {
        rgb[0] = min;
        rgb[1] = top;
        rgb[2] = inc;
    } else if i == 3 {
        rgb[0] = min;
        rgb[1] = dec;
        rgb[2] = top;
    } else if i == 4 {
        rgb[0] = inc;
        rgb[1] = min;
        rgb[2] = top;
    } else {
        rgb[0] = top;
        rgb[1] = min;
        rgb[2] = dec;
    }
    rgb
}

/// `dt_RGB_2_HSV`.
#[must_use]
pub fn rgb_to_hsv(rgb: [f32; 4]) -> [f32; 4] {
    let min = min3(rgb);
    let max = max3(rgb);
    let delta = max - min;
    let v = max;
    let (s, h) = if max.abs() > 1e-6 && delta.abs() > 1e-6 {
        (delta / max, rgb_to_hue(rgb, max, delta))
    } else {
        (0.0, 0.0)
    };
    [h, s, v, 0.0]
}

/// `dt_HSV_2_RGB`.
#[must_use]
pub fn hsv_to_rgb(hsv: [f32; 4]) -> [f32; 4] {
    let c = hsv[1] * hsv[2];
    let m = hsv[2] - c;
    hue_to_rgb(hsv[0], c, m)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        apply_transposed, hsv_to_rgb, lab_to_xyz, prophoto_to_xyz, rgb_to_hsv, xyz_to_lab,
        xyz_to_prophoto,
    };

    #[test]
    fn lab_round_trip_is_close() {
        let lab = [50.0f32, 20.0, -30.0, 0.0];
        let back = xyz_to_lab(lab_to_xyz(lab));
        assert!((back[0] - lab[0]).abs() < 1e-3, "L = {}", back[0]);
        assert!((back[1] - lab[1]).abs() < 1e-2, "a = {}", back[1]);
        assert!((back[2] - lab[2]).abs() < 1e-2, "b = {}", back[2]);
    }

    #[test]
    fn prophoto_round_trip_is_close() {
        let rgb = [0.3f32, 0.5, 0.7, 0.0];
        let back = xyz_to_prophoto(prophoto_to_xyz(rgb));
        for c in 0..3 {
            assert!((back[c] - rgb[c]).abs() < 1e-5, "lane {c}");
        }
    }

    #[test]
    fn hsv_round_trip_is_close() {
        let rgb = [0.2f32, 0.6, 0.9, 0.0];
        let back = hsv_to_rgb(rgb_to_hsv(rgb));
        for c in 0..3 {
            assert!((back[c] - rgb[c]).abs() < 1e-5, "lane {c}");
        }
    }

    #[test]
    fn transposed_apply_is_row_dot() {
        let mut m = [[0.0f32; 4]; 3];
        m[0][0] = 1.0;
        m[1][1] = 2.0;
        m[2][2] = 3.0;
        let out = apply_transposed([1.0, 1.0, 1.0, 0.0], &m);
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0]);
    }
}
