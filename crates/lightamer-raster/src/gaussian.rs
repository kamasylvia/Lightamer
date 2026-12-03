// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/common/gaussian.c @ 0217b5f1d5
// (Copyright (C) 2012-2026 darktable developers). Modified for Lightamer:
// 2026-12-03 transcribed to Rust (the Deriche IIR path:
// `_compute_gauss_params`, `dt_gaussian_init`, `dt_gaussian_blur`,
// `dt_gaussian_blur_4c`, `dt_gaussian_free`; the 9x9 direct convolution,
// the Young-van Vliet helpers, and the OpenCL path are not transcribed).
//! Recursive Gaussian (IIR) blur: the shared Deriche smoothing engine.
//!
//! Upstream anchors (`src/common/gaussian.c` @ `0217b5f1d5`):
//! `_compute_gauss_params` `:29-88`, `dt_gaussian_init` `:157-196`,
//! `dt_gaussian_blur` `:199-351`, `dt_gaussian_blur_4c` `:353-502`,
//! `dt_gaussian_free` `:541-548`.
//!
//! Every float operation mirrors the C evaluation order (no FMA: the oracle
//! builds with `-ffp-contract=off`, and this port never calls `mul_add`),
//! including the `expf` coefficient ladder, the forward/backward recurrences,
//! and the `CLAMPF` input clamping. Columns (vertical pass) and rows
//! (horizontal pass) are independent like upstream's `DT_OMP_FOR()` loops,
//! so both passes run over `rayon` with bitwise-identical results at any
//! thread count.
//!
//! The scratch plane is column-major (column `i` owns one contiguous
//! chunk), so the vertical pass splits into disjoint `&mut` chunks with no
//! aliasing; upstream's row-major scratch holds the same values in a
//! different order, which no pixel result can observe.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::doc_markdown,
    clippy::needless_range_loop
)]
// Widths narrow to the `u32` image fields, float/int casts mirror the C
// arithmetic, and every loop ports a C loop by index, so iterator rewrites
// would hide drift.

use std::fmt;

use rayon::prelude::*;

/// Deriche filter order, mirroring `dt_gaussian_order_t`
/// (`src/common/gaussian.h:24-29` @ `0217b5f1d5`). Discriminants match the C
/// enumerators, so `order as i32` crosses the oracle boundary directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum GaussianOrder {
    /// `DT_IOP_GAUSSIAN_ZERO`: smoothing.
    Zero = 0,
    /// `DT_IOP_GAUSSIAN_ONE`: first derivative.
    One = 1,
    /// `DT_IOP_GAUSSIAN_TWO`: second derivative.
    Two = 2,
}

/// Why a Gaussian blur refused the call.
#[derive(Debug, Clone, PartialEq)]
pub enum GaussianError {
    /// Zero width or height.
    EmptyExtent,
    /// Channel count outside `1..=4` (upstream `MIN(4, …)` silently truncates;
    /// outside the contract refuses instead).
    BadChannels {
        /// Requested channels.
        channels: u32,
    },
    /// A clamp table whose length differs from the channel count.
    ClampLength {
        /// Required entries (the channel count).
        expected: usize,
        /// Entries in `max`.
        max_have: usize,
        /// Entries in `min`.
        min_have: usize,
    },
    /// Non-positive or non-finite sigma. Upstream divides by sigma
    /// (`gaussian.c:40`), so `sigma <= 0` yields NaN/Inf coefficients there;
    /// this port refuses instead.
    BadSigma {
        /// Rejected sigma.
        sigma: f32,
    },
    /// `channels * width * height` overflows `u64`.
    SizeOverflow,
    /// The scratch plane failed to allocate.
    AllocFailed,
    /// The input buffer is short for the extent (`need` vs `have` floats).
    InputTooSmall {
        /// Required floats (`channels * width * height`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
    /// The output buffer is short for the extent (`need` vs `have` floats).
    OutputTooSmall {
        /// Required floats (`channels * width * height`).
        need: u64,
        /// Buffer floats on hand.
        have: u64,
    },
    /// [`GaussianBlur::blur_4c`] on a blur built for another channel count
    /// (upstream `assert(g->channels == 4)`, `gaussian.c:355`).
    NeedsFourChannels {
        /// Channels this blur was built for.
        channels: u32,
    },
}

impl fmt::Display for GaussianError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExtent => write!(f, "gaussian extent is empty"),
            Self::BadChannels { channels } => {
                write!(f, "gaussian needs 1..=4 channels, got {channels}")
            }
            Self::ClampLength {
                expected,
                max_have,
                min_have,
            } => write!(
                f,
                "gaussian clamp tables need {expected} entries, got max {max_have} / min {min_have}"
            ),
            Self::BadSigma { sigma } => {
                write!(f, "gaussian sigma must be finite and positive, got {sigma}")
            }
            Self::SizeOverflow => write!(f, "gaussian plane size overflows"),
            Self::AllocFailed => write!(f, "gaussian scratch allocation failed"),
            Self::InputTooSmall { need, have } => {
                write!(f, "input holds {have} floats, extent needs {need}")
            }
            Self::OutputTooSmall { need, have } => {
                write!(f, "output holds {have} floats, extent needs {need}")
            }
            Self::NeedsFourChannels { channels } => {
                write!(
                    f,
                    "gaussian 4-channel blur needs 4 channels, got {channels}"
                )
            }
        }
    }
}

impl std::error::Error for GaussianError {}

/// Floats one plane holds: `channels * width * height` in `u64`, never wrapping.
pub(crate) fn plane_floats(channels: u32, width: u32, height: u32) -> Option<u64> {
    u64::from(channels)
        .checked_mul(u64::from(width))
        .and_then(|v| v.checked_mul(u64::from(height)))
}

/// `CLAMPF` (`src/common/math.h:83` @ `0217b5f1d5`): the same two-comparison
/// shape, so NaN input still falls through to `min`.
#[inline]
fn clampf(v: f32, min: f32, max: f32) -> f32 {
    if v >= min {
        if v <= max { v } else { max }
    } else {
        min
    }
}

/// Deriche IIR coefficients (`_compute_gauss_params`, `gaussian.c:29-88`):
/// `[a0, a1, a2, a3, b1, b2, coefp, coefn]`, each expression in C order.
#[must_use]
#[expect(clippy::similar_names)]
// `coefp`/`coefn` mirror the C locals; renaming would hide drift.
pub fn gauss_coeffs(sigma: f32, order: GaussianOrder) -> [f32; 8] {
    let alpha = 1.695f32 / sigma;
    let ema = (-alpha).exp();
    let ema2 = (-2.0f32 * alpha).exp();
    let b1 = -2.0f32 * ema;
    let b2 = ema2;
    let (a0, a1, a2, a3) = match order {
        GaussianOrder::Zero => {
            let k = (1.0f32 - ema) * (1.0f32 - ema) / (1.0f32 + (2.0f32 * alpha * ema) - ema2);
            (
                k,
                k * (alpha - 1.0f32) * ema,
                k * (alpha + 1.0f32) * ema,
                -k * ema2,
            )
        }
        GaussianOrder::One => {
            let a0 = (1.0f32 - ema) * (1.0f32 - ema);
            (a0, 0.0f32, -a0, 0.0f32)
        }
        GaussianOrder::Two => {
            let k = -(ema2 - 1.0f32) / (2.0f32 * alpha * ema);
            let mut kn =
                -2.0f32 * (-1.0f32 + (3.0f32 * ema) - (3.0f32 * ema * ema) + (ema * ema * ema));
            kn /= (3.0f32 * ema) + 1.0f32 + (3.0f32 * ema * ema) + (ema * ema * ema);
            (
                kn,
                -kn * (1.0f32 + (k * alpha)) * ema,
                kn * (1.0f32 - (k * alpha)) * ema,
                -kn * ema2,
            )
        }
    };
    let coefp = (a0 + a1) / (1.0f32 + b1 + b2);
    let coefn = (a2 + a3) / (1.0f32 + b1 + b2);
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

/// One recursive Gaussian blur: geometry plus its scratch plane
/// (`dt_gaussian_t`, `src/common/gaussian.h:32-40` @ `0217b5f1d5`).
///
/// Built once per geometry, blurred as often as needed; each [`blur`](Self::blur)
/// overwrites the scratch, so overlapping blurs need separate blurs.
#[derive(Debug)]
pub struct GaussianBlur {
    width: u32,
    height: u32,
    channels: u32,
    sigma: f32,
    order: GaussianOrder,
    max: [f32; 4],
    min: [f32; 4],
    /// Scratch plane in column-major order (column `i` owns chunk
    /// `[i * height * channels .. (i + 1) * height * channels]`), holding
    /// the vertical pass for the horizontal pass to read.
    buf: Vec<f32>,
}

impl GaussianBlur {
    /// Builds a blur (`dt_gaussian_init`, `gaussian.c:157-196`): `max`/`min`
    /// clamp each channel on entry to both passes, like upstream.
    ///
    /// # Errors
    ///
    /// [`GaussianError::EmptyExtent`] for a zero extent,
    /// [`GaussianError::BadChannels`] outside `1..=4`,
    /// [`GaussianError::ClampLength`] for a mistabled clamp,
    /// [`GaussianError::BadSigma`] for a non-positive or non-finite sigma,
    /// [`GaussianError::SizeOverflow`] for an overflowing plane, or
    /// [`GaussianError::AllocFailed`] when the scratch will not allocate.
    pub fn new(
        width: u32,
        height: u32,
        channels: u32,
        max: &[f32],
        min: &[f32],
        sigma: f32,
        order: GaussianOrder,
    ) -> Result<Self, GaussianError> {
        if width == 0 || height == 0 {
            return Err(GaussianError::EmptyExtent);
        }
        if !(1..=4).contains(&channels) {
            return Err(GaussianError::BadChannels { channels });
        }
        let expected = channels as usize;
        if max.len() != expected || min.len() != expected {
            return Err(GaussianError::ClampLength {
                expected,
                max_have: max.len(),
                min_have: min.len(),
            });
        }
        if !sigma.is_finite() || sigma <= 0.0 {
            return Err(GaussianError::BadSigma { sigma });
        }
        let floats = plane_floats(channels, width, height).ok_or(GaussianError::SizeOverflow)?;
        let len = usize::try_from(floats).map_err(|_| GaussianError::SizeOverflow)?;
        let mut buf = Vec::new();
        buf.try_reserve_exact(len)
            .map_err(|_| GaussianError::AllocFailed)?;
        buf.resize(len, 0.0f32);
        let mut cmax = [0.0f32; 4];
        let mut cmin = [0.0f32; 4];
        cmax[..expected].copy_from_slice(max);
        cmin[..expected].copy_from_slice(min);
        Ok(Self {
            width,
            height,
            channels,
            sigma,
            order,
            max: cmax,
            min: cmin,
            buf,
        })
    }

    /// Blurs `input` into `output` (`dt_gaussian_blur`, `gaussian.c:199-351`).
    /// Buffers hold at least their planes; the vertical pass runs per column
    /// and the horizontal pass per row, each over `rayon`.
    ///
    /// # Errors
    ///
    /// [`GaussianError::InputTooSmall`] / [`GaussianError::OutputTooSmall`]
    /// for a short buffer.
    pub fn blur(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), GaussianError> {
        let need = self.plane_len();
        if (input.len() as u64) < need {
            return Err(GaussianError::InputTooSmall {
                need,
                have: input.len() as u64,
            });
        }
        if (output.len() as u64) < need {
            return Err(GaussianError::OutputTooSmall {
                need,
                have: output.len() as u64,
            });
        }
        let coeffs = gauss_coeffs(self.sigma, self.order);
        Self::vertical(
            input,
            &mut self.buf,
            self.width as usize,
            self.height as usize,
            self.channels as usize,
            &coeffs,
            &self.min,
            &self.max,
        );
        Self::horizontal(
            &self.buf,
            output,
            self.width as usize,
            self.height as usize,
            self.channels as usize,
            &coeffs,
            &self.min,
            &self.max,
        );
        Ok(())
    }

    /// Blurs `buf` in place: the vertical pass reads the input while writing
    /// only the scratch, so reading and writing one buffer matches upstream's
    /// `dt_gaussian_blur(red, redfactor, redfactor)`
    /// (`src/iop/cacorrect.c:1178-1179` @ `0217b5f1d5`).
    ///
    /// # Errors
    ///
    /// [`GaussianError::InputTooSmall`] for a short buffer.
    pub fn blur_in_place(&mut self, buf: &mut [f32]) -> Result<(), GaussianError> {
        let need = self.plane_len();
        if (buf.len() as u64) < need {
            return Err(GaussianError::InputTooSmall {
                need,
                have: buf.len() as u64,
            });
        }
        let coeffs = gauss_coeffs(self.sigma, self.order);
        Self::vertical(
            buf,
            &mut self.buf,
            self.width as usize,
            self.height as usize,
            self.channels as usize,
            &coeffs,
            &self.min,
            &self.max,
        );
        Self::horizontal(
            &self.buf,
            buf,
            self.width as usize,
            self.height as usize,
            self.channels as usize,
            &coeffs,
            &self.min,
            &self.max,
        );
        Ok(())
    }

    /// Blurs `input` into `output` through the 4-channel entry
    /// (`dt_gaussian_blur_4c`, `gaussian.c:353-502`). The C 4-channel body
    /// computes the same recurrences as the generic body at `channels == 4`
    /// (only the loop shape differs: `for_four_channels` with whole-pixel
    /// stores), so this shares the generic passes after the channel check.
    ///
    /// # Errors
    ///
    /// [`GaussianError::NeedsFourChannels`] for a non-4-channel blur,
    /// [`GaussianError::InputTooSmall`] / [`GaussianError::OutputTooSmall`]
    /// for a short buffer.
    pub fn blur_4c(&mut self, input: &[f32], output: &mut [f32]) -> Result<(), GaussianError> {
        if self.channels != 4 {
            return Err(GaussianError::NeedsFourChannels {
                channels: self.channels,
            });
        }
        self.blur(input, output)
    }

    /// Floats one plane holds; computed in the constructor's checked domain.
    fn plane_len(&self) -> u64 {
        u64::from(self.channels) * u64::from(self.width) * u64::from(self.height)
    }

    /// Vertical pass (`gaussian.c:215-281`): each column runs its
    /// forward/backward recurrence into its own scratch chunk, in parallel.
    #[expect(clippy::too_many_arguments)]
    // One pass with its geometry, coefficients, and clamps; a params struct would just rename the args.
    #[expect(clippy::similar_names)]
    // Same C-local rationale as `gauss_coeffs`.
    fn vertical(
        input: &[f32],
        buf: &mut [f32],
        width: usize,
        height: usize,
        ch: usize,
        coeffs: &[f32; 8],
        min: &[f32; 4],
        max: &[f32; 4],
    ) {
        let [a0, a1, a2, a3, b1, b2, coefp, coefn] = *coeffs;
        let stride = height * ch;
        buf.par_chunks_mut(stride)
            .enumerate()
            .for_each(|(i, column)| {
                let mut xp = [0.0f32; 4];
                let mut yb = [0.0f32; 4];
                let mut yp = [0.0f32; 4];
                for k in 0..ch {
                    xp[k] = clampf(input[i * ch + k], min[k], max[k]);
                    yb[k] = xp[k] * coefp;
                    yp[k] = yb[k];
                }
                let mut xc = [0.0f32; 4];
                let mut yc = [0.0f32; 4];
                let mut xn = [0.0f32; 4];
                let mut xa = [0.0f32; 4];
                let mut yn = [0.0f32; 4];
                let mut ya = [0.0f32; 4];
                for j in 0..height {
                    let offset = (j * width + i) * ch;
                    for k in 0..ch {
                        xc[k] = clampf(input[offset + k], min[k], max[k]);
                        yc[k] = (a0 * xc[k]) + (a1 * xp[k]) - (b1 * yp[k]) - (b2 * yb[k]);
                        column[j * ch + k] = yc[k];
                        xp[k] = xc[k];
                        yb[k] = yp[k];
                        yp[k] = yc[k];
                    }
                }
                for k in 0..ch {
                    xn[k] = clampf(input[((height - 1) * width + i) * ch + k], min[k], max[k]);
                    xa[k] = xn[k];
                    yn[k] = xn[k] * coefn;
                    ya[k] = yn[k];
                }
                for j in (0..height).rev() {
                    let offset = (j * width + i) * ch;
                    for k in 0..ch {
                        xc[k] = clampf(input[offset + k], min[k], max[k]);
                        yc[k] = (a2 * xn[k]) + (a3 * xa[k]) - (b1 * yn[k]) - (b2 * ya[k]);
                        xa[k] = xn[k];
                        xn[k] = xc[k];
                        ya[k] = yn[k];
                        yn[k] = yc[k];
                        column[j * ch + k] += yc[k];
                    }
                }
            });
    }

    /// Horizontal pass (`gaussian.c:283-350`): each row runs its
    /// forward/backward recurrence from the scratch into the output, in parallel.
    #[expect(clippy::too_many_arguments)]
    // Same one-pass rationale as `vertical`.
    #[expect(clippy::similar_names)]
    // Same C-local rationale as `gauss_coeffs`.
    fn horizontal(
        buf: &[f32],
        output: &mut [f32],
        width: usize,
        height: usize,
        ch: usize,
        coeffs: &[f32; 8],
        min: &[f32; 4],
        max: &[f32; 4],
    ) {
        let [a0, a1, a2, a3, b1, b2, coefp, coefn] = *coeffs;
        let col_stride = height * ch;
        let row_stride = width * ch;
        output
            .par_chunks_mut(row_stride)
            .take(height)
            .enumerate()
            .for_each(|(j, row)| {
                let at = |i: usize, k: usize| buf[i * col_stride + j * ch + k];
                let mut xp = [0.0f32; 4];
                let mut yb = [0.0f32; 4];
                let mut yp = [0.0f32; 4];
                for k in 0..ch {
                    xp[k] = clampf(at(0, k), min[k], max[k]);
                    yb[k] = xp[k] * coefp;
                    yp[k] = yb[k];
                }
                let mut xc = [0.0f32; 4];
                let mut yc = [0.0f32; 4];
                let mut xn = [0.0f32; 4];
                let mut xa = [0.0f32; 4];
                let mut yn = [0.0f32; 4];
                let mut ya = [0.0f32; 4];
                for i in 0..width {
                    for k in 0..ch {
                        xc[k] = clampf(at(i, k), min[k], max[k]);
                        yc[k] = (a0 * xc[k]) + (a1 * xp[k]) - (b1 * yp[k]) - (b2 * yb[k]);
                        row[i * ch + k] = yc[k];
                        xp[k] = xc[k];
                        yb[k] = yp[k];
                        yp[k] = yc[k];
                    }
                }
                for k in 0..ch {
                    xn[k] = clampf(at(width - 1, k), min[k], max[k]);
                    xa[k] = xn[k];
                    yn[k] = xn[k] * coefn;
                    ya[k] = yn[k];
                }
                for i in (0..width).rev() {
                    for k in 0..ch {
                        xc[k] = clampf(at(i, k), min[k], max[k]);
                        yc[k] = (a2 * xn[k]) + (a3 * xa[k]) - (b1 * yn[k]) - (b2 * ya[k]);
                        xa[k] = xn[k];
                        xn[k] = xc[k];
                        ya[k] = yn[k];
                        yn[k] = yc[k];
                        row[i * ch + k] += yc[k];
                    }
                }
            });
    }
}
