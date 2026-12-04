// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/common/histogram.c @ 0217b5f1d5
// (Copyright (C) 2014-2026 darktable developers). Modified for Lightamer:
// 2026-12-04 transcribed to Rust (the RAW arm: `_bin_raw`, `_hist_worker`
// row loop and pixel count, `_histogram_max` skipped like its NULL-maximum
// callers; the RGB/Lab/LCh arms and the OpenCL path are not transcribed).
//! Raw histograms: one bin per u16 value over the cropped mosaic.
//!
//! Upstream anchors (`src/common/histogram.c` @ `0217b5f1d5`): `_bin_raw`
//! `:54-70`, `_hist_worker` `:164-199` (allocation, zeroing, row loop, pixel
//! count), `dt_histogram_helper` `:243-266` (the `IOP_CS_RAW` arm).
//!
//! Upstream bins the crop rectangle of the uncropped decoder buffer; this
//! pipe's mosaic arrives pre-cropped, so the same pixels are the whole
//! input plane and the ROI mapping collapses to a straight pass. Bin counts
//! are integer sums (order-free), so this serial loop equals upstream's
//! OpenMP row reduction bit for bit at any thread count.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::indexing_slicing
)]
// Bin indices narrow to the `u32` sample domain (negatives saturate to zero,
// like the C binning loop's unsigned domain) and mirror the C binning loop
// by index, so iterator rewrites would hide drift.

use super::frame::RasterError;

/// Count of bins in a raw histogram: every u16 value gets one bin
/// (`DEFLICKER_BINS_COUNT`, `src/iop/exposure.c:64` @ `0217b5f1d5`).
pub const RAW_HISTOGRAM_BINS: usize = 65536;

/// A raw histogram: per-value counts plus the sampled pixel count (upstream's
/// `dt_dev_histogram_stats_t` for `IOP_CS_RAW`: `bins_count` is constant,
/// `pixels` the cropped area, `ch` 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawHistogram {
    /// Per-value counts: bin `v` holds the samples equal to `v`. Boxed:
    /// 256 KiB stays off the calling thread's stack (pool threads carry
    /// small stacks).
    pub bins: Box<[u32]>,
    /// Sampled pixels (`pixels`).
    pub pixels: u32,
}

/// Bins exact-u16-valued float samples (`_bin_raw`, `histogram.c:54-70`):
/// sample `v` lands in bin `min(v, 65535)`, counts wrap like C `uint32_t`.
/// Deflicker-gated inputs are u16-valued, so the float-to-int step is exact
/// there; out-of-domain floats saturate through the cast, then clamp.
/// `pixels` is the sample count (`_hist_worker`, `:197-198`).
///
/// # Errors
///
/// [`RasterError::TooLarge`] when the sample count exceeds `u32`.
pub fn histogram_raw(samples: &[f32]) -> Result<RawHistogram, RasterError> {
    let pixels = u32::try_from(samples.len()).map_err(|_| RasterError::TooLarge {
        elems: samples.len() as u64,
    })?;
    let mut bins = vec![0u32; RAW_HISTOGRAM_BINS].into_boxed_slice();
    for &sample in samples {
        // `as` saturates out-of-range floats; the `min` is `_bin_raw:68`.
        let bin = sample as u32;
        let bin = bin.min((RAW_HISTOGRAM_BINS - 1) as u32);
        let slot = &mut bins[bin as usize];
        // C `histogram[i]++` wraps; sums commute, so any order matches.
        *slot = slot.wrapping_add(1);
    }
    Ok(RawHistogram { bins, pixels })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used)]
    use super::{RAW_HISTOGRAM_BINS, histogram_raw};

    #[test]
    fn counts_values_and_pixels() {
        let hist = histogram_raw(&[0.0, 1.0, 1.0, 65535.0]).unwrap();
        assert_eq!(hist.pixels, 4);
        assert_eq!(hist.bins[0], 1);
        assert_eq!(hist.bins[1], 2);
        assert_eq!(hist.bins[65535], 1);
        assert_eq!(hist.bins.iter().sum::<u32>(), 4);
    }

    #[test]
    fn empty_samples_bin_nothing() {
        let hist = histogram_raw(&[]).unwrap();
        assert_eq!(hist.pixels, 0);
        assert!(hist.bins.iter().all(|&count| count == 0));
    }

    #[test]
    fn out_of_domain_floats_clamp() {
        let hist = histogram_raw(&[-3.0, 65535.0, 100_000.0]).unwrap();
        assert_eq!(hist.pixels, 3);
        assert_eq!(hist.bins[0], 1);
        assert_eq!(hist.bins[65535], 2);
    }

    #[test]
    fn bin_count_matches_upstream() {
        assert_eq!(RAW_HISTOGRAM_BINS, 65536);
    }
}
