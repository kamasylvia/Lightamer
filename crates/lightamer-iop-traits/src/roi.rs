// SPDX-License-Identifier: GPL-3.0-or-later
//! Roi wire shape for module calls.

/// Region of interest as modules see it: plain data, same five fields as
/// `dt_iop_roi_t` (`src/develop/pixelpipe.h:36-39`).
///
/// This is deliberately not the op-rich `lightamer_geom::Roi`: same-layer
/// rules forbid this crate from depending on it, so the trait carries its
/// own wire shape and the pipeline converts field by field (validating at
/// the `lightamer_geom` boundary). Modules must echo back well-formed rois;
/// garbage is rejected there with the module blamed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roi {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Resolution relative to the decoded frame.
    pub scale: f32,
}

impl Roi {
    /// Builds a wire roi; no validation (the geometry crate owns that).
    #[must_use]
    pub const fn new(x: i32, y: i32, width: i32, height: i32, scale: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            scale,
        }
    }
}

/// The dimensions row's record for one node: what upstream stores as
/// `piece->buf_in` / `piece->buf_out` in `dt_dev_pixelpipe_get_dimensions`
/// (`src/develop/pixelpipe_hb.c:4060-4098`). The pipe walks the row once per
/// render and hands each node its own record wherever the module needs the
/// full-frame anchors (`roi_in`, the distort pair) instead of the render's
/// own regions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoiCtx {
    /// This node's full-frame input anchor (`piece->buf_in`).
    pub buf_in: Roi,
    /// This node's full-frame output anchor (`piece->buf_out`).
    pub buf_out: Roi,
    /// The scale of the region the piece processed
    /// (`piece->processed_roi_out.scale`, `src/develop/pixelpipe_hb.h:104`):
    /// flip places its mirror axis on whole pixels of the scaled buffer.
    /// [`RoiCtx::new`] leaves it at `1.0`, the full-resolution pipe this
    /// renderer serves.
    pub processed_scale: f32,
}

impl RoiCtx {
    /// Builds a context from the row's two records at full resolution.
    #[must_use]
    pub const fn new(buf_in: Roi, buf_out: Roi) -> Self {
        Self {
            buf_in,
            buf_out,
            processed_scale: 1.0,
        }
    }

    /// Overrides the processed-output scale (chainable).
    #[must_use]
    pub const fn with_scale(mut self, scale: f32) -> Self {
        self.processed_scale = scale;
        self
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::Roi;

    #[test]
    fn wire_shape_round_trips_its_five_fields() {
        let roi = Roi::new(-3, 7, 100, 60, 0.5);
        assert_eq!((roi.x, roi.y, roi.width, roi.height), (-3, 7, 100, 60));
        assert_eq!(roi.scale.to_bits(), 0.5f32.to_bits());
        assert_eq!(roi, roi);
    }
}
