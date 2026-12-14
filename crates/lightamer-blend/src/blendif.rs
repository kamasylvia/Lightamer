// SPDX-License-Identifier: GPL-3.0-or-later
//! Parametric (blendif) masks in the Lab blend colorspace, L channel
//! (B14-1c-c-1).
//!
//! Upstream counterpart: `dt_develop_blendif_lab_make_mask`
//! (`src/develop/blends/blendif_lab.c:191-324`) with the per-channel
//! response from `_blendif_compute_factor` (`:60-92`), the row multipliers
//! `_blendif_lab_l` / `_a` / `_b` (`:94-131`), the channel dispatcher
//! `_blendif_combine_channels` (`:152-189`) and the processed parameter
//! blocks of `dt_develop_blendif_process_parameters`
//! (`src/develop/blend.c:162-217`).
//!
//! This wave transcribes the L channel only (input range bits `1 << 0`,
//! output `1 << 4`, and their polarity bits `1 << 16` / `1 << 20`). An active
//! C or h channel bit is refused with [`BlendError::MaskInvalid`]: the
//! pairing is C/h-order dependent (`_blendif_lch` runs both through
//! `dt_Lab_2_LCH`), it has no transcription yet, and silently dropping it
//! would render a different mask than upstream. `BlendError` lives in
//! `lib.rs`, which this lane does not grow, so the existing "mask cannot
//! render" variant carries it.
//!
//! `boost` is validated to all zeros before this module runs (see
//! `ParametricShape`): `exp2f` is a libm call and non-zero boosts need their
//! own bit gate first. The formula still applies `exp2` per channel, which is
//! exactly `1.0` at zero.
//!
//! The C build compiles `-ffp-contract=off -fno-fast-math` and the file-top
//! `#pragma GCC optimize(... "fast-math" ...)` of `blendif_lab.c:19-27` is not
//! extracted (clang ignores it anyway), so both sides are strict IEEE. The
//! arm64 `dt_mm_enable_flush_zero()` inside `make_mask` is a no-op upstream
//! (`src/common/darktable.h:1160-1181` sets MXCSR on x86 only) and is not
//! transcribed.

use crate::BlendError;

/// `_blendif_compute_factor` (`blendif_lab.c:60-92`): the response of one
/// channel at `value`, from its six processed parameters
/// `[p0, p1, p2, p3, up-slope, down-slope]`. The comparisons are the
/// upstream ones, so `value == p1` lands on the upper plateau and
/// `value == p2` on the plateau's last sample. The fixed width makes a short
/// parameter block unrepresentable.
#[must_use]
pub fn compute_factor(value: f32, invert: bool, parameters: &[f32; 6]) -> f32 {
    let factor = if value <= parameters[0] {
        0.0
    } else if value < parameters[1] {
        (value - parameters[0]) * parameters[4]
    } else if value <= parameters[2] {
        1.0
    } else if value < parameters[3] {
        1.0 - (value - parameters[2]) * parameters[5]
    } else {
        0.0
    };
    if invert { 1.0 - factor } else { factor }
}

/// `dt_develop_blendif_process_parameters` (`blend.c:162-217`) with the
/// blend colorspace fixed at Lab: the A and B channels shift by `0.5`
/// before the boost, the slopes divide the boosted limits, and the open-end
/// rewrites are decided on the *raw* ranges (which is why they are checked
/// after the slopes are computed).
///
/// Inputs and output are the four-range / sixteen-channel shapes of
/// `dt_develop_blend_params_t`.
#[must_use]
#[expect(clippy::indexing_slicing)] // fixed 16/64/96-size loops
pub fn process_parameters(blendif: u32, parameters: &[f32; 64], boost: &[f32; 16]) -> [f32; 96] {
    let mut out = [0.0f32; 96];
    for channel in 0..16 {
        let j = 6 * channel;
        if blendif & (1 << channel) != 0 {
            // DEVELOP_BLENDIF_A_in/B_in/A_out/B_out: the Lab a/b channels
            // are stored centered on zero.
            let offset = if matches!(channel, 1 | 2 | 5 | 6) {
                0.5f32
            } else {
                0.0f32
            };
            let gain = boost[channel].exp2();
            for k in 0..4 {
                out[j + k] = (parameters[4 * channel + k] - offset) * gain;
            }
            out[j + 4] = 1.0 / f32::max(0.001, out[j + 1] - out[j]);
            out[j + 5] = 1.0 / f32::max(0.001, out[j + 3] - out[j + 2]);
            // One end open: decided on the raw range, not the shifted one.
            if parameters[4 * channel] <= 0.0 && parameters[4 * channel + 1] <= 0.0 {
                out[j] = -f32::MAX;
                out[j + 1] = -f32::MAX;
            }
            if parameters[4 * channel + 2] >= 1.0 && parameters[4 * channel + 3] >= 1.0 {
                out[j + 2] = f32::MAX;
                out[j + 3] = f32::MAX;
            }
        } else {
            // An inactive channel selects everything: full-open limits, zero
            // slopes.
            out[j] = -f32::MAX;
            out[j + 1] = -f32::MAX;
            out[j + 2] = f32::MAX;
            out[j + 3] = f32::MAX;
            out[j + 4] = 0.0;
            out[j + 5] = 0.0;
        }
    }
    out
}

/// `_blendif_lab_l` (`blendif_lab.c:94-105`): `mask *= factor(L / 100)`,
/// with the pipeline's Lab lightness in 0..100.
#[expect(clippy::indexing_slicing)] // the caller sizes the row to four lanes per pixel
fn lab_l(pixels: &[f32], mask: &mut [f32], stride: usize, parameters: &[f32; 6], invert: bool) {
    for x in 0..stride {
        mask[x] *= compute_factor(pixels[4 * x] / 100.0, invert, parameters);
    }
}

/// `_blendif_lab_a` (`blendif_lab.c:107-118`): `mask *= factor(a / 256)`.
#[expect(clippy::indexing_slicing)]
fn lab_a(pixels: &[f32], mask: &mut [f32], stride: usize, parameters: &[f32; 6], invert: bool) {
    for x in 0..stride {
        mask[x] *= compute_factor(pixels[4 * x + 1] / 256.0, invert, parameters);
    }
}

/// `_blendif_lab_b` (`blendif_lab.c:120-131`): `mask *= factor(b / 256)`.
#[expect(clippy::indexing_slicing)]
fn lab_b(pixels: &[f32], mask: &mut [f32], stride: usize, parameters: &[f32; 6], invert: bool) {
    for x in 0..stride {
        mask[x] *= compute_factor(pixels[4 * x + 2] / 256.0, invert, parameters);
    }
}

/// Six processed parameters of one channel. `process_parameters` always
/// yields sixteen six-wide blocks, and the output row passes a slice that
/// starts on channel 4, so every index used here is in range.
#[expect(clippy::indexing_slicing, clippy::expect_used)] // the block width is fixed by `process_parameters`
fn channel_block(parameters: &[f32], channel: usize) -> &[f32; 6] {
    parameters[6 * channel..6 * channel + 6]
        .try_into()
        .expect("process_parameters yields sixteen six-wide channel blocks")
}

/// `_blendif_combine_channels` (`blendif_lab.c:152-189`) for the L / A / B
/// arms, one row at a time. The C/H arm returns
/// [`BlendError::MaskInvalid`] instead of running `_blendif_lch`: see the
/// module docs.
///
/// `blendif` carries the active bits and their polarity bits (16..); the
/// per-channel parameter block starts at `6 * channel` in `parameters`.
///
/// # Errors
///
/// [`BlendError::MaskInvalid`] when a C or h channel is active.
pub(crate) fn combine_channels(
    pixels: &[f32],
    mask: &mut [f32],
    stride: usize,
    blendif: u32,
    parameters: &[f32],
) -> Result<(), BlendError> {
    // DEVELOP_BLENDIF_L_in / A_in / B_in.
    if blendif & (1 << 0) != 0 {
        let invert = (blendif >> 16) & (1 << 0) != 0;
        lab_l(pixels, mask, stride, channel_block(parameters, 0), invert);
    }
    if blendif & (1 << 1) != 0 {
        let invert = (blendif >> 16) & (1 << 1) != 0;
        lab_a(pixels, mask, stride, channel_block(parameters, 1), invert);
    }
    if blendif & (1 << 2) != 0 {
        let invert = (blendif >> 16) & (1 << 2) != 0;
        lab_b(pixels, mask, stride, channel_block(parameters, 2), invert);
    }
    // DEVELOP_BLENDIF_C_in / h_in.
    if blendif & ((1 << 8) | (1 << 9)) != 0 {
        return Err(BlendError::MaskInvalid);
    }
    Ok(())
}

/// The four `mask_combine` × `mask_inversed` composition formulas
/// (`blendif_lab.c:290-317`), one pixel at a time.
///
/// The inclusive arm is not reachable from [`make_mask_lab`] while only the
/// L channels are active: the inclusive XOR turns every inactive Lab channel
/// into a canceling one, and the C/H channels cannot be active without the
/// C/H make-mask this wave refuses. It stays transcribed (and is tested
/// directly) so the full upstream expression is present.
#[inline]
fn compose(mask: f32, temp: f32, global_opacity: f32, inclusive: bool, inversed: bool) -> f32 {
    if inclusive {
        if inversed {
            global_opacity * (1.0 - mask) * temp
        } else {
            global_opacity * (1.0 - (1.0 - mask) * temp)
        }
    } else if inversed {
        global_opacity * (1.0 - mask * temp)
    } else {
        global_opacity * mask * temp
    }
}

/// `dt_develop_blendif_lab_make_mask` (`blendif_lab.c:191-324`) with
/// `roi_in == roi_out` (the model's identity region: `xoffs = yoffs = 0`,
/// `iwidth = owidth`) and `piece->colors = 4` already established.
///
/// The three upstream paths are kept in order: non-conditional (scale the
/// incoming mask), a cancelling or inactive channel (fill one constant), and
/// the main path (a `width × height` temporary starts at 1.0, the input guide
/// row multiplies the active channels in, the output guide row multiplies
/// the output channels in, then one of four inclusive/exclusive ×
/// inverted/normal formulas scales the incoming mask by the temporary and
/// the global opacity). Rows are serial, in upstream order.
///
/// `parameters` / `boost` are the member's raw ranges (the `parametric.c`
/// copy replaces the module's with the form's; `opacity` is the percent the
/// form forces to 100, `mask_mode` its `ENABLED | CONDITIONAL`, and
/// `mask_combine` stays the module's).
///
/// # Errors
///
/// [`BlendError::ShapeMismatch`] when the guides are not four channels per
/// pixel of `width * height` or `mask_io` is not one value per pixel;
/// [`BlendError::MaskInvalid`] for a C/h channel (see `combine_channels`).
#[expect(clippy::indexing_slicing)]
#[expect(clippy::too_many_arguments)] // one verbatim entry point; a struct would rename the upstream fields
pub fn make_mask_lab(
    blendif: u32,
    parameters: &[f32; 64],
    boost: &[f32; 16],
    mask_mode: u32,
    mask_combine: u32,
    opacity: f32,
    guide_in: &[f32],
    guide_out: &[f32],
    width: usize,
    height: usize,
    mask_io: &mut [f32],
) -> Result<(), BlendError> {
    let pixels = width.checked_mul(height).ok_or(BlendError::MaskInvalid)?;
    let lanes = pixels.checked_mul(4).ok_or(BlendError::MaskInvalid)?;
    if mask_io.len() != pixels || guide_in.len() != lanes || guide_out.len() != lanes {
        return Err(BlendError::ShapeMismatch);
    }

    // `DEVELOP_BLENDIF_Lab_MASK` / `DEVELOP_MASK_CONDITIONAL` /
    // `DEVELOP_COMBINE_INCL` / `DEVELOP_COMBINE_INV`.
    let any_channel_active = blendif & 0x3377;
    let mask_inclusive = mask_combine & 0x02 != 0;
    let mask_inversed = mask_combine & 0x01 != 0;
    let blendif = blendif ^ if mask_inclusive { 0x3377 << 16 } else { 0 };
    let canceling_channel = (blendif >> 16) & !blendif & 0x3377;
    // `clamp_simd(opacity / 100)`: `fminf(fmaxf(x, 0), 1)` keeps +0.0 for a
    // -0.0 input and 0.0 for NaN, which `f32::clamp` does not; the strict
    // comparisons reproduce the libm pair.
    let scaled = opacity / 100.0;
    let nonneg = if scaled > 0.0 { scaled } else { 0.0 };
    let global_opacity = if nonneg < 1.0 { nonneg } else { 1.0 };

    if mask_mode & (1 << 2) == 0 || (canceling_channel == 0 && any_channel_active == 0) {
        if mask_inversed {
            for value in mask_io.iter_mut() {
                *value = global_opacity * (1.0 - *value);
            }
        } else {
            for value in mask_io.iter_mut() {
                *value *= global_opacity;
            }
        }
    } else if canceling_channel != 0 || any_channel_active == 0 {
        let fill = if mask_inversed ^ mask_inclusive {
            global_opacity
        } else {
            0.0
        };
        mask_io.fill(fill);
    } else {
        let parameters = process_parameters(blendif, parameters, boost);
        let mut temp_mask = vec![1.0f32; pixels];
        // Input guide rows: `a + (y * iwidth) * 4`, `temp + y * owidth`.
        for y in 0..height {
            let start = y * width * 4;
            let row = &mut temp_mask[y * width..y * width + width];
            combine_channels(&guide_in[start..], row, width, blendif, &parameters)?;
        }
        // Output guide rows: `blendif >> L_out`, `parameters + 6 * L_out`.
        for y in 0..height {
            let start = y * width * 4;
            let row = &mut temp_mask[y * width..y * width + width];
            combine_channels(
                &guide_out[start..],
                row,
                width,
                blendif >> 4,
                &parameters[24..],
            )?;
        }
        // The four composition formulas, in upstream order.
        for (value, temp) in mask_io.iter_mut().zip(&temp_mask) {
            *value = compose(*value, *temp, global_opacity, mask_inclusive, mask_inversed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

    use super::{compute_factor, make_mask_lab, process_parameters};

    const FLT_MAX: u32 = 0x7f7f_ffff;
    const NEG_FLT_MAX: u32 = 0xff7f_ffff;

    fn ranges(raw: &[(usize, [f32; 4])]) -> [f32; 64] {
        let mut parameters = [0.0f32; 64];
        for (channel, values) in raw {
            parameters[4 * channel..4 * channel + 4].copy_from_slice(values);
        }
        parameters
    }

    fn assert_block(out: &[f32], block: usize, want: &[u32]) {
        for (k, expected) in want.iter().enumerate() {
            assert_eq!(
                out[block * 6 + k].to_bits(),
                *expected,
                "channel {block} slot {k}: {} vs {:#010x}",
                out[block * 6 + k],
                expected
            );
        }
    }

    /// Four pixels, four channels each, the L lane as given.
    fn guide(l_values: [f32; 4]) -> Vec<f32> {
        let mut lanes = vec![0.0f32; 16];
        for (pixel, value) in l_values.iter().enumerate() {
            lanes[4 * pixel] = *value;
        }
        lanes
    }

    #[test]
    fn compute_factor_walks_the_five_segments() {
        // [p0, p1, p2, p3, up-slope, down-slope], every breakpoint and both
        // slopes exact in f32 (slope 2 = 1 / 0.5, slope 16 = 1 / 0.0625).
        let parameters = [0.25f32, 0.75, 0.875, 0.9375, 2.0, 16.0];
        let cases = [
            (0.1f32, 0.0f32), // below the keyframe
            (0.5, 0.5),       // bottom slope: (0.5 - 0.25) * 2
            (0.8, 1.0),       // plateau
            (0.90625, 0.5),   // top slope: 1 - (0.90625 - 0.875) * 16
            (0.95, 0.0),      // above the keyframe
            (0.25, 0.0),      // value == p0: first arm, `<=`
            (0.75, 1.0),      // value == p1: `<= p2` arm, the plateau
            (0.875, 1.0),     // value == p2: ramp's last sample
            (0.9375, 0.0),    // value == p3: the else arm
        ];
        for (value, expected) in cases {
            assert_eq!(
                compute_factor(value, false, &parameters).to_bits(),
                expected.to_bits(),
                "value {value}"
            );
        }
        // Inverted flips every arm, including the exact zero and one.
        for (value, expected) in cases {
            assert_eq!(
                compute_factor(value, true, &parameters).to_bits(),
                (1.0f32 - expected).to_bits(),
                "inverted {value}"
            );
        }
    }

    #[test]
    fn process_parameters_l_limits_and_slopes() {
        let blendif = 1u32 << 0;
        let boost = [0.0f32; 16];

        // Rising slope 1/(0.4f - 0.2f) == 5 exactly; falling slope
        // 1/(0.9f - 0.8f) is 0x41200004, not the literal 10.0.
        let out = process_parameters(blendif, &ranges(&[(0, [0.2, 0.4, 0.8, 0.9])]), &boost);
        assert_block(
            &out,
            0,
            &[
                0x3e4c_cccd,
                0x3ecc_cccd,
                0x3f4c_cccd,
                0x3f66_6666,
                0x40a0_0000,
                0x4120_0004,
            ],
        );

        // Low end open: the slopes are computed before the limits are
        // rewritten, from the shifted limits.
        let out = process_parameters(blendif, &ranges(&[(0, [0.0, 0.0, 0.6, 0.8])]), &boost);
        assert_block(
            &out,
            0,
            &[
                NEG_FLT_MAX,
                NEG_FLT_MAX,
                0x3f19_999a,
                0x3f4c_cccd,
                0x4479_ffff,
                0x40a0_0001,
            ],
        );

        // High end open.
        let out = process_parameters(blendif, &ranges(&[(0, [0.2, 0.4, 1.0, 1.0])]), &boost);
        assert_block(
            &out,
            0,
            &[
                0x3e4c_cccd,
                0x3ecc_cccd,
                FLT_MAX,
                FLT_MAX,
                0x40a0_0000,
                0x4479_ffff,
            ],
        );
    }

    #[test]
    fn process_parameters_ab_shift_by_half() {
        let boost = [0.0f32; 16];
        // Channel 1 = A_in: every limit shifts by 0.5 before the slopes.
        let out = process_parameters(1u32 << 1, &ranges(&[(1, [0.6, 0.7, 0.9, 1.0])]), &boost);
        assert_block(
            &out,
            1,
            &[
                0x3dcc_ccd0,
                0x3e4c_cccc,
                0x3ecc_cccc,
                0x3f00_0000,
                0x4120_0004,
                0x411f_fffe,
            ],
        );
        // The shifted rise is one ulp off the unshifted 5.0.
        let out = process_parameters(1u32 << 1, &ranges(&[(1, [0.2, 0.4, 0.8, 1.0])]), &boost);
        assert_block(
            &out,
            1,
            &[
                0xbe99_999a,
                0xbdcc_cccc,
                0x3e99_999a,
                0x3f00_0000,
                0x409f_ffff,
                0x40a0_0001,
            ],
        );
        // B_in, A_out and B_out take the same 0.5 shift.
        for channel in [2usize, 5, 6] {
            let out = process_parameters(
                1u32 << channel,
                &ranges(&[(channel, [0.2, 0.4, 0.8, 1.0])]),
                &boost,
            );
            assert_block(
                &out,
                channel,
                &[
                    0xbe99_999a,
                    0xbdcc_cccc,
                    0x3e99_999a,
                    0x3f00_0000,
                    0x409f_ffff,
                    0x40a0_0001,
                ],
            );
        }
    }

    #[test]
    fn process_parameters_inactive_channels_are_full_open() {
        let out = process_parameters(1u32 << 0, &ranges(&[(0, [0.2, 0.4, 0.8, 0.9])]), &[0.0; 16]);
        assert_block(&out, 1, &[NEG_FLT_MAX, NEG_FLT_MAX, FLT_MAX, FLT_MAX, 0, 0]);
        assert_block(
            &out,
            15,
            &[NEG_FLT_MAX, NEG_FLT_MAX, FLT_MAX, FLT_MAX, 0, 0],
        );
    }

    #[test]
    fn make_mask_lab_samples_both_slopes_and_the_ramp() {
        // Input range [0.3, 0.5, 0.8, 0.9]; L = 15 / 35 / 85 / 65 lands below,
        // on the bottom slope, on the top slope and on the plateau.
        let parameters = ranges(&[(0, [0.3, 0.5, 0.8, 0.9])]);
        let input = guide([15.0, 35.0, 85.0, 65.0]);
        let empty = vec![0.0f32; 16];
        let mut mask = [1.0f32; 4];
        make_mask_lab(
            1,
            &parameters,
            &[0.0; 16],
            1 | (1 << 2),
            0,
            100.0,
            &input,
            &empty,
            2,
            2,
            &mut mask,
        )
        .unwrap();
        assert_eq!(
            mask.map(f32::to_bits),
            [0, 0x3e7f_fffc, 0x3eff_fff6, 0x3f80_0000]
        );
        // Polarity bit on the same input range.
        let mut mask = [1.0f32; 4];
        make_mask_lab(
            1 | (1 << 16),
            &parameters,
            &[0.0; 16],
            1 | (1 << 2),
            0,
            100.0,
            &input,
            &empty,
            2,
            2,
            &mut mask,
        )
        .unwrap();
        assert_eq!(
            mask.map(f32::to_bits),
            [0x3f80_0000, 0x3f40_0001, 0x3f00_0005, 0]
        );
    }

    #[test]
    fn make_mask_lab_multiplies_input_and_output_rows() {
        // Input [0.3, 0.5, 0.8, 0.9], output [0, 0, 0.45, 0.6]; the output
        // guide's L is 15 / 15 / 50 / 85. Exclusive, not inverted, opacity 1:
        // mask = input factor * output factor.
        let parameters = ranges(&[(0, [0.3, 0.5, 0.8, 0.9]), (4, [0.0, 0.0, 0.45, 0.6])]);
        let input = guide([15.0, 35.0, 85.0, 65.0]);
        let output = guide([15.0, 15.0, 50.0, 85.0]);
        let mut mask = [1.0f32; 4];
        make_mask_lab(
            (1 << 0) | (1 << 4),
            &parameters,
            &[0.0; 16],
            1 | (1 << 2),
            0,
            100.0,
            &input,
            &output,
            2,
            2,
            &mut mask,
        )
        .unwrap();
        // The second pixel pairs 0x3E7FFFFC with an output factor of exactly
        // 1, and the third 0x3EFFFFF6 with 0x3F2AAAAA; the task book's
        // 0.5 / 0x3EAAAAAA do not survive the f32 arithmetic (report §1).
        assert_eq!(mask.map(f32::to_bits), [0, 0x3e7f_fffc, 0x3eaa_aaa3, 0]);
    }

    #[test]
    fn make_mask_lab_early_paths() {
        let parameters = ranges(&[(0, [0.3, 0.5, 0.8, 0.9])]);
        let empty = vec![0.0f32; 16];
        // Not conditional: the incoming mask scales by the global opacity.
        for (combine, want) in [(0u32, [0x3e19_999a; 4]), (1, [0x3ee6_6667; 4])] {
            let mut mask = [0.25f32; 4];
            make_mask_lab(
                1,
                &parameters,
                &[0.0; 16],
                1,
                combine,
                60.0,
                &empty,
                &empty,
                2,
                2,
                &mut mask,
            )
            .unwrap();
            assert_eq!(mask.map(f32::to_bits), want, "combine {combine}");
        }
        // A channel that cancels: only the polarity bit is set, so
        // `canceling_channel` is non-zero while `any_channel_active` is zero;
        // the plane is one constant chosen by the XOR rule.
        for (combine, want) in [(0u32, 0u32), (1, 0x3f19_999a), (2, 0x3f19_999a)] {
            let mut mask = [0.75f32; 4];
            make_mask_lab(
                1 << 16,
                &parameters,
                &[0.0; 16],
                1 | (1 << 2),
                combine,
                60.0,
                &empty,
                &empty,
                2,
                2,
                &mut mask,
            )
            .unwrap();
            assert_eq!(mask.map(f32::to_bits), [want; 4], "combine {combine}");
        }
        // No active channel at all is the first path, not the second: the
        // incoming mask scales by the opacity (the task book's "early exit
        // 2" does not fire; report §1).
        let mut mask = [0.5f32; 4];
        make_mask_lab(
            0,
            &parameters,
            &[0.0; 16],
            1 | (1 << 2),
            0,
            60.0,
            &empty,
            &empty,
            2,
            2,
            &mut mask,
        )
        .unwrap();
        assert_eq!(mask.map(f32::to_bits), [0x3e99_999a; 4]);
    }

    #[test]
    fn compose_applies_the_four_mask_combine_formulas() {
        // The four formulas, isolated: make_mask's main path composes the
        // temporary with the incoming mask through one of these.
        let cases = [
            (true, true, 0x3e66_6667u32),
            (true, false, 0x3ec0_0000),
            (false, true, 0x3f06_6667),
            (false, false, 0x3d99_999a),
        ];
        for (inclusive, inversed, want) in cases {
            let value = super::compose(0.25, 0.5, 0.6, inclusive, inversed);
            assert_eq!(
                value.to_bits(),
                want,
                "inclusive {inclusive}, inversed {inversed}"
            );
        }
    }

    #[test]
    fn make_mask_lab_refuses_c_and_h_channels() {
        let parameters = ranges(&[(0, [0.2, 0.4, 0.8, 1.0])]);
        // Two pixels on one row, four channels each.
        let guide = vec![0.0f32; 8];
        // C/h input bits, an L input bit beside a C bit (rejected on the
        // input row), and the C output bit (rejected on the output row,
        // where `blendif >> 4` lands on C input).
        for blendif in [1 << 8, 1 << 9, (1 << 0) | (1 << 8), 1 << 12] {
            let mut mask = [1.0f32; 2];
            assert_eq!(
                make_mask_lab(
                    blendif,
                    &parameters,
                    &[0.0; 16],
                    1 | (1 << 2),
                    0,
                    100.0,
                    &guide,
                    &guide,
                    2,
                    1,
                    &mut mask,
                ),
                Err(crate::BlendError::MaskInvalid),
                "blendif {blendif:#x}"
            );
        }
        // Positive control: the L input bit alone renders.
        let mut mask = [1.0f32; 2];
        assert_eq!(
            make_mask_lab(
                1,
                &parameters,
                &[0.0; 16],
                1 | (1 << 2),
                0,
                100.0,
                &guide,
                &guide,
                2,
                1,
                &mut mask,
            ),
            Ok(())
        );
    }

    #[test]
    fn make_mask_lab_refuses_misfit_planes() {
        let parameters = ranges(&[(0, [0.0, 1.0, 1.0, 1.0])]);
        let guide = vec![0.0f32; 16];
        let mut short = [0.0f32; 3];
        assert!(
            make_mask_lab(
                1,
                &parameters,
                &[0.0; 16],
                5,
                0,
                100.0,
                &guide,
                &guide,
                2,
                2,
                &mut short
            )
            .is_err()
        );
        let mut mask = [0.0f32; 4];
        assert!(
            make_mask_lab(
                1,
                &parameters,
                &[0.0; 16],
                5,
                0,
                100.0,
                &guide[..12],
                &guide,
                2,
                2,
                &mut mask
            )
            .is_err()
        );
    }
}
