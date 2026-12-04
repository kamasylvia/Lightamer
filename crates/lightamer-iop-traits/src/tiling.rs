// SPDX-License-Identifier: GPL-3.0-or-later
//! Tiling requests: how much memory a module needs per tile.

use super::{ModuleFlags, Roi};

/// Memory/overlap/alignment needs of one module, mirroring
/// `dt_develop_tiling_t` (`src/develop/tiling.h:25-41`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TilingReq {
    /// Memory as a multiple of the image buffer (host).
    pub factor: f32,
    /// Largest temp buffer as a multiple of the image buffer (host).
    pub maxbuf: f32,
    /// Flat on-top requirement in bytes, independent of input size.
    pub overhead: u64,
    /// Pixels of overlap needed between neighbor tiles.
    pub overlap: u32,
    /// Tile origins align to multiples of this.
    pub align: u32,
}

impl TilingReq {
    /// darktable's default callback (`src/develop/tiling.c:1903-1932`):
    /// factor `1 + out_area / in_area` (f32, like the C callback), `maxbuf`
    /// 1, no overhead, no overlap, align 1; `TILING_FULL_ROI` modules get
    /// overlap 4.
    ///
    /// Documented deviation: an empty input area yields factor 2. Upstream
    /// computes `out_area / in_area` in f32, so `out > 0, in == 0` is `inf`
    /// and `0 / 0` is `NaN`; the product never consults the factor for an
    /// empty roi (the deciders return whole-frame first).
    #[must_use]
    pub fn default_for(roi_in: &Roi, roi_out: &Roi, flags: ModuleFlags) -> Self {
        // The C callback multiplies in f32 (`(float)width * (float)height`);
        // keep the same rounding so budget-boundary plans match the oracle.
        #[expect(clippy::cast_precision_loss)] // i32 dimensions round exactly below 2^24
        let in_area = (roi_in.width.max(0) as f32) * (roi_in.height.max(0) as f32);
        #[expect(clippy::cast_precision_loss)] // same bound
        let out_area = (roi_out.width.max(0) as f32) * (roi_out.height.max(0) as f32);
        let factor = if in_area > 0.0 {
            1.0 + out_area / in_area
        } else {
            2.0
        };
        let overlap = if flags.contains(ModuleFlags::TILING_FULL_ROI) {
            4
        } else {
            0
        };
        Self {
            factor,
            maxbuf: 1.0,
            overhead: 0,
            overlap,
            align: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{ModuleFlags, Roi, TilingReq};

    const PLAIN: ModuleFlags = ModuleFlags::TILING;

    #[test]
    fn default_factor_is_one_plus_area_ratio() {
        let rin = Roi::new(0, 0, 100, 100, 1.0);
        let rout = Roi::new(0, 0, 50, 50, 1.0);
        let req = TilingReq::default_for(&rin, &rout, PLAIN);
        assert_eq!(req.factor, 1.25);
        assert_eq!(req.maxbuf, 1.0);
        assert_eq!((req.overhead, req.overlap, req.align), (0, 0, 1));
    }

    #[test]
    fn default_factor_for_identity_is_two() {
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        assert_eq!(TilingReq::default_for(&roi, &roi, PLAIN).factor, 2.0);
    }

    #[test]
    fn full_roi_flags_request_overlap_four() {
        let roi = Roi::new(0, 0, 64, 64, 1.0);
        let req = TilingReq::default_for(&roi, &roi, ModuleFlags::TILING_FULL_ROI);
        assert_eq!(req.overlap, 4);
        assert_eq!(req.factor, 2.0);
    }

    #[test]
    fn empty_input_yields_factor_two_not_inf() {
        let empty = Roi::new(0, 0, 0, 0, 1.0);
        let out = Roi::new(0, 0, 64, 64, 1.0);
        let req = TilingReq::default_for(&empty, &out, PLAIN);
        assert_eq!(req.factor, 2.0);
        assert!(req.factor.is_finite());
    }
}
