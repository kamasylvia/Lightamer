// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/gamma.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-02 transcribed to Rust (v1 params, flags, the RGB colorspace
// declaration, the `_copy_output` normal path and its 4-lane check; the
// mask/channel display overlays, `dt_ioppr_device_to_output` and the GUI are
// not transcribed — mask display belongs to B14).
//! `gamma`: the display-encoding terminator.
//!
//! Upstream anchors (`src/iop/gamma.c` @ `0217b5f1d5`): params `:34-37`,
//! `flags()` `:50-53`, `default_colorspace` `:59-64`, `_copy_output`
//! `:198-210`, `process` `:212-266`. Normal mode copies channels 0..3 and
//! writes lane 3 = 1.0; `mask_display` overlay arms are B14 and return the
//! unmodified copy here.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    clippy::float_cmp
)]
// The per-pixel loops index constant-bounded lanes and mirror C assignments.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule,
};
use serde_json::{Map, Value};

/// Settings: the v1 struct's two floats (`gamma.c:34-37`). Both are unused
/// in normal mode, exactly like upstream.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "gamma",
        ty: ParamType::Float,
    },
    ParamField {
        name: "linear",
        ty: ParamType::Float,
    },
];

/// Module descriptor: COLOR | TECHNICAL → Color; upstream's flags are
/// `HIDDEN` | `ONE_INSTANCE` | `FENCE` | `UNSAFE_COPY` | `WRITE_PIPECACHE` (our
/// vocabulary carries `HIDDEN`); RGB on both sides (`gamma.c:46-64`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "gamma",
    display_key: None,
    group: Some(ModuleGroup::Color),
    order: OrderKeys {
        raw: OrderKey {
            priority: 78.0,
            tie: 96,
        },
        jpg: OrderKey {
            priority: 78.0,
            tie: 96,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::HIDDEN),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Rgb,
        input: ColorSpace::Rgb,
        output: ColorSpace::Rgb,
    }),
    panel: None,
    history: Some(HistoryKeys {
        aliases: &[],
        multi_instance: false,
        doc_level: false,
    }),
};

/// Builds the module behind a shared pointer (auto-discovery entry).
#[must_use]
pub fn create() -> SharedModule {
    Arc::new(GammaModule)
}

/// The gamma module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct GammaModule;

/// The v1 params, validated then ignored (normal mode reads neither field).
#[derive(Debug)]
struct GammaCommit {
    #[allow(dead_code)]
    gamma: f32,
    #[allow(dead_code)]
    linear: f32,
}

fn opt_float(params: &Map<String, Value>, name: &str) -> Result<f32, PipeError> {
    let Some(_cell) = params.get(name) else {
        return Ok(0.0);
    };
    let value = lightamer_iop_traits::get_float(params, name)?;
    let value = value as f32;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(PipeError::InvalidParams(format!(
            "gamma '{name}' wants a finite float, found {value}"
        )))
    }
}

/// `_copy_output` (`gamma.c:198-210`): channels 0..3 copied, lane 3 = 1.0.
fn copy_output(rows: usize, width: usize, src_stride: usize, dst_stride: usize, src: &[f32], dst: &mut [f32]) {
    let row_len = width.saturating_mul(4);
    dst.par_chunks_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, out)| {
            let Some(row) = src.get(r * src_stride..(r + 1) * src_stride) else {
                return;
            };
            let out = &mut out[..row_len.min(row.len())];
            let row = &row[..out.len()];
            for (slot, pixel) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<4>().0)
            {
                slot[..3].copy_from_slice(&pixel[..3]);
                slot[3] = 1.0;
            }
        });
}

impl IopModule for GammaModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(GammaCommit {
            gamma: opt_float(params, "gamma")?,
            linear: opt_float(params, "linear")?,
        }))
    }

    fn image_defaults(&self, _image: &ImageInfo, _first_instance: bool, kind: PipeKind) -> ImageDefaults {
        // `init` (`gamma.c:333-341`): enabled with unused params. Export
        // runs `dt_dev_pixelpipe_process_no_gamma`
        // (`pixelpipe_hb.c:3689-3714`, callers `imageio.c:1367/1394`),
        // which switches the piece off for the render window — the kind
        // gate below is that switch.
        ImageDefaults {
            params: Map::new(),
            enabled: !matches!(kind, PipeKind::Export),
        }
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        if data.downcast_ref::<GammaCommit>().is_none() {
            return Err(PipeError::Backend(
                "gamma opened a foreign commit".to_owned(),
            ));
        }
        // `dt_iop_have_required_input_format(4, ...)` plus the equal-shape
        // check (`gamma.c:224-230`).
        if input.channels() != 4 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "gamma needs 4 channels, got {} in and {} out",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height || rin.x != rout.x || rin.y != rout.y
        {
            return Err(PipeError::RoiMismatch(format!(
                "gamma needs equal shapes and origins, got {rin:?} in and {rout:?} out"
            )));
        }
        let rows = usize::try_from(rout.height.max(0))
            .map_err(|_| PipeError::RoiMismatch(format!("gamma height {} overflows", rout.height)))?;
        let width = usize::try_from(rout.width.max(0))
            .map_err(|_| PipeError::RoiMismatch(format!("gamma width {} overflows", rout.width)))?;
        let row_len = width
            .checked_mul(4)
            .ok_or_else(|| PipeError::RoiMismatch("gamma row overflows".to_owned()))?;
        let fits = |stride: usize, len: usize| -> bool {
            row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        };
        if !fits(input.stride(), input.as_slice().len())
            || !fits(output.stride(), output.as_mut_slice().len())
        {
            return Err(PipeError::RoiMismatch(
                "gamma tile overruns its planes".to_owned(),
            ));
        }
        copy_output(
            rows,
            width,
            input.stride(),
            output.stride(),
            input.as_slice(),
            output.as_mut_slice(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{DESC, FIELDS, GammaModule};
    use lightamer_iop_traits::{
        CfaColor, CfaPattern, ColorSpace, CommitData, ImageInfo, IopModule, PipeError, PipeKind,
        PipeState, Plane, PlaneMut, RawFacts, Roi,
    };
    use serde_json::{Map, Value, json};
    use std::sync::Arc;

    fn image() -> ImageInfo {
        ImageInfo::new(2, 1, ColorSpace::Rgb)
    }

    fn commit_of(params: &Map<String, Value>) -> Result<CommitData, PipeError> {
        let image = image();
        let mut state = PipeState::from_image(&image);
        GammaModule.commit(params, &image, &mut state, PipeKind::Full)
    }

    #[test]
    fn descriptor_is_filled() {
        assert_eq!(DESC.id, "gamma");
        assert_eq!(DESC.params.fields.expect("fields").len(), FIELDS.len());
        assert!(DESC.flags.expect("flags").contains(lightamer_iop_traits::ModuleFlags::HIDDEN));
        assert!(!DESC.flags.expect("flags").contains(lightamer_iop_traits::ModuleFlags::TILING));
        assert!(crate::lookup_implemented("gamma").is_some());
    }

    #[test]
    fn copies_channels_and_forces_opaque_alpha() {
        let data = commit_of(&Map::new()).expect("commit");
        let input = [0.1f32, 0.2, 0.3, 0.0, 2.5, -1.0, 0.5, 0.3];
        let mut output = [f32::NAN; 8];
        let plane = Plane::from_slice_channels(&input, 2, 1, 8, 4).expect("in");
        let mut out_plane = PlaneMut::from_slice_channels(&mut output, 2, 1, 8, 4).expect("out");
        let roi = Roi::new(0, 0, 2, 1, 1.0);
        let mut state = PipeState::from_image(&image());
        GammaModule
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output, [0.1, 0.2, 0.3, 1.0, 2.5, -1.0, 0.5, 1.0]);
    }

    #[test]
    fn mismatched_shapes_are_refused() {
        let data = commit_of(&Map::new()).expect("commit");
        let input = [0.0f32; 8];
        let mut output = [0.0f32; 8];
        let plane = Plane::from_slice_channels(&input, 2, 1, 8, 4).expect("in");
        let mut out_plane = PlaneMut::from_slice_channels(&mut output, 1, 1, 4, 4).expect("out");
        let mut state = PipeState::from_image(&image());
        let err = GammaModule
            .process(
                &data,
                &plane,
                &mut out_plane,
                Roi::new(0, 0, 2, 1, 1.0),
                Roi::new(0, 0, 1, 1, 1.0),
                &mut state,
            )
            .unwrap_err();
        assert!(matches!(err, PipeError::RoiMismatch(_)));
    }

    #[test]
    fn non_finite_params_are_refused() {
        let params = json!({ "gamma": {"type": "float", "value": f64::INFINITY} });
        let err = commit_of(params.as_object().expect("object")).unwrap_err();
        assert!(matches!(err, PipeError::InvalidParams(_)), "{err}");
    }

    #[test]
    fn commit_is_shareable() {
        let data = commit_of(&Map::new()).expect("commit");
        let shared: Arc<dyn std::any::Any + Send + Sync> = data;
        assert!(shared.downcast_ref::<super::GammaCommit>().is_some());
    }

    fn raw_facts() -> RawFacts {
        RawFacts {
            black: [0; 4],
            white: 16383,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([CfaColor::Red, CfaColor::Green, CfaColor::Green, CfaColor::Blue]),
            crop_x: 0,
            crop_y: 0,
            p_width: 64,
            p_height: 64,
            uncropped_width: 64,
            uncropped_height: 64,
            linear_response_limit: 1.0,
            iso: 100.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        }
    }

    fn raw_image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(raw_facts())
    }

    #[test]
    fn defaults_follow_the_kind_gate_for_raw_and_raster() {
        for image in [raw_image(), image()] {
            for kind in [PipeKind::Full, PipeKind::Preview, PipeKind::Thumbnail] {
                let defaults = GammaModule.image_defaults(&image, true, kind);
                assert!(defaults.enabled, "{kind:?}");
                assert!(defaults.params.is_empty());
            }
            let export = GammaModule.image_defaults(&image, true, PipeKind::Export);
            assert!(!export.enabled);
            assert!(export.params.is_empty());
        }
    }

}
