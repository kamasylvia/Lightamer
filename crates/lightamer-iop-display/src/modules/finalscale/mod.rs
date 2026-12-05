// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/finalscale.c @ 0217b5f1d5
// (Copyright (C) 2015-2025 darktable developers). Modified for Lightamer:
// 2026-12-03 transcribed to Rust (flags, the RGB colorspace declaration,
// `modify_roi_in`, the tiling callback, the CPU `process` dispatch, and the
// `commit_params` enable predicate; the OpenCL path, `distort_mask`, and the
// GUI-fullpipe branch have no counterpart here — see the module docs).
//! `finalscale`: resample into the requested final size.
//!
//! Upstream anchors (`src/iop/finalscale.c` @ `0217b5f1d5`): `flags()`
//! `:40-45`, `default_group()` `:47-50`, `modify_roi_in` `:96-157`, the
//! tiling callback `:159-173`, `process` `:210-229`, `commit_params`
//! `:231-239`. Pixels come from the shared engine
//! ([`lightamer_raster::interpolation`]): the export arm calls
//! `resample_roi` (upstream `dt_iop_clip_and_zoom_roi`), every other pipe
//! calls `resample` (upstream `dt_iop_clip_and_zoom(..., FALSE)`); the tile
//! arm (`dt_iop_clip_and_zoom_tile`) is the engine's `resample_tile`, used
//! by the oracle only — this pipe tiles through the same `process`.
//!
//! Three documented deviations from `finalscale.c`: (1) the `_gui_fullpipe`
//! branch of `modify_roi_in` (canvas/image pipes) has no counterpart — this
//! pipe stands up Export/Full/Preview/Thumbnail only; (2) the tiling-only
//! far-edge extension applies unconditionally — it is a no-op on full-image
//! rois and matches upstream exactly where tiling issues partial rois, so
//! no tiling flag needs threading through `roi_in`; (3) a sub-16px input
//! frame clamps `roi_in` to the frame instead of widening to 16 (upstream
//! never sees such frames; widening would overhang our input plane).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::doc_markdown
)]
// Geometry narrows to the i32 C fields and row copies index whole rows;
// every site mirrors a C assignment.

use std::sync::Arc;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule, TilingReq, get_int,
};
use lightamer_raster::interpolation::{InterpolatorKind, resample, resample_roi};
use serde_json::{Map, Value};

/// Settings: the interpolator preference plus the upstream `dummy` int for
/// struct compatibility (`finalscale.c:28-33` holds only `dummy`; the
/// interpolator arrives via `plugins/lighttable/export/pixel_interpolator`,
/// default `lanczos3`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "interpolator",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "dummy",
        ty: ParamType::Int,
    },
];

/// Module descriptor: `BASIC | TECHNICAL` → Base (first tab wins);
/// `ALLOW_TILING | HIDDEN | TILING_FULL_ROI | ONE_INSTANCE |
/// NO_HISTORY_STACK | WRITE_PIPECACHE_IN` → the four flags our vocabulary
/// carries; RGB on both sides (`finalscale.c:40-57`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "finalscale",
    display_key: None,
    group: Some(ModuleGroup::Base),
    order: OrderKeys {
        raw: OrderKey {
            priority: 69.4,
            tie: 88,
        },
        jpg: OrderKey {
            priority: 69.5,
            tie: 88,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(
        ModuleFlags::TILING
            .union(ModuleFlags::HIDDEN)
            .union(ModuleFlags::NO_HISTORY_STACK)
            .union(ModuleFlags::TILING_FULL_ROI),
    ),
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
    Arc::new(FinalscaleModule)
}

/// The finalscale module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct FinalscaleModule;

/// Sealed commit product: the input frame size `modify_roi_in` clamps to
/// (`piece->buf_in`), the resampling filter, and the pipe kind facts.
#[derive(Debug, Clone, Copy)]
struct FinalscaleCommit {
    /// Input frame size (`piece->buf_in`).
    buf_in: (i32, i32),
    /// Resampling filter (the `pixel_interpolator` preference).
    interpolator: InterpolatorKind,
    /// Whether this commit serves the export pipe (`dt_pipe_is_export`).
    exporting: bool,
    /// The `commit_params` enable predicate (`finalscale.c:231-239`):
    /// export only — the image-final and gui-fullpipe arms have no
    /// counterpart here. A disabled instance at unit scale is a copy, which
    /// `process` fast-paths; an explicit scale request resamples even when
    /// disabled (upstream never issues such geometry off-export, so the arm
    /// is unreachable there, not a behavior change).
    active: bool,
}

/// Reads an optional `{"type": "enum", "value": "<name>"}` cell: strict shape
/// when present, [`None`] when absent.
fn get_opt_enum(params: &Map<String, Value>, name: &str) -> Result<Option<String>, PipeError> {
    let Some(cell) = params.get(name) else {
        return Ok(None);
    };
    let Some(obj) = cell.as_object() else {
        return Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        )));
    };
    if obj.get("type").and_then(Value::as_str) != Some("enum") {
        return Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        )));
    }
    match obj.get("value").and_then(Value::as_str) {
        Some(value) => Ok(Some(value.to_owned())),
        None => Err(PipeError::InvalidParams(format!(
            "parameter '{name}' expects enum, found {cell}"
        ))),
    }
}

/// `modify_roi_in` (`finalscale.c:96-157`), minus the gui-fullpipe branch:
/// `x/y` truncate down by `scale`, the size rounds up by `scale` and clamps
/// to `buf_in`, and `scale` resets to 1.0.
fn compute_roi_in(buf_in: (i32, i32), rout: Roi) -> Roi {
    let scale = rout.scale;
    let x = (rout.x as f32 / scale) as i32;
    let y = (rout.y as f32 / scale) as i32;
    // `MAX(16, MIN(ceilf(out / scale), buf_in))`, except a sub-16px frame
    // clamps to the frame (see the module docs).
    let fit = |out: i32, buf: i32| {
        let want = (out as f32 / scale).ceil() as i32;
        let mut size = want.min(buf).max(1);
        if buf >= 16 {
            size = size.max(16);
        }
        size
    };
    let mut rin = Roi::new(
        x,
        y,
        fit(rout.width, buf_in.0),
        fit(rout.height, buf_in.1),
        1.0,
    );
    // The tiling far-edge extension, applied unconditionally (see the module
    // docs): a tile must reach the input row and column under its last
    // output pixel, and the truncated `x`/`y` above can leave its far edge
    // one short of that.
    let x_end = ((i64::from(rout.x) + i64::from(rout.width)) as f32 / scale).ceil() as i64;
    let y_end = ((i64::from(rout.y) + i64::from(rout.height)) as f32 / scale).ceil() as i64;
    let x_end = x_end.clamp(0, i64::from(buf_in.0)) as i32;
    let y_end = y_end.clamp(0, i64::from(buf_in.1)) as i32;
    rin.width = rin.width.max(x_end - rin.x);
    rin.height = rin.height.max(y_end - rin.y);
    rin
}

/// Checked process geometry: 4 lanes, planes covering their rois.
struct ProcessDims {
    rows_in: usize,
    width_in: usize,
    rows_out: usize,
    width_out: usize,
}

fn process_dims(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "finalscale needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    let rows_in = usize::try_from(rin.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("finalscale height {} overflows", rin.height))
    })?;
    let width_in = usize::try_from(rin.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("finalscale width {} overflows", rin.width)))?;
    let rows_out = usize::try_from(rout.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("finalscale height {} overflows", rout.height))
    })?;
    let width_out = usize::try_from(rout.width.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("finalscale width {} overflows", rout.width))
    })?;
    let fits = |stride: usize, len: usize, width: usize, rows: usize| -> bool {
        width.checked_mul(4).is_some_and(|row| {
            row <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
        })
    };
    if !fits(input.stride(), input.as_slice().len(), width_in, rows_in)
        || !fits(
            output.stride(),
            output.as_mut_slice().len(),
            width_out,
            rows_out,
        )
    {
        return Err(PipeError::RoiMismatch(
            "finalscale tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims {
        rows_in,
        width_in,
        rows_out,
        width_out,
    })
}

/// Gathers `rows` tight rows out of a possibly strided plane.
fn gather(src: &[f32], stride: usize, width: usize, rows: usize) -> Vec<f32> {
    let row_len = width * 4;
    if stride == row_len {
        return src[..rows * row_len].to_vec();
    }
    let mut out = Vec::with_capacity(rows * row_len);
    for r in 0..rows {
        out.extend_from_slice(&src[r * stride..r * stride + row_len]);
    }
    out
}

/// Scatters tight rows into a possibly strided plane.
fn scatter(dst: &mut [f32], stride: usize, src: &[f32], width: usize, rows: usize) {
    let row_len = width * 4;
    if stride == row_len {
        dst[..rows * row_len].copy_from_slice(&src[..rows * row_len]);
        return;
    }
    for r in 0..rows {
        dst[r * stride..r * stride + row_len].copy_from_slice(&src[r * row_len..(r + 1) * row_len]);
    }
}

impl IopModule for FinalscaleModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let interpolator = match get_opt_enum(params, "interpolator")? {
            None => InterpolatorKind::Lanczos3,
            Some(name) => InterpolatorKind::from_name(&name).ok_or_else(|| {
                PipeError::InvalidParams(format!(
                    "finalscale 'interpolator' wants bilinear|bicubic|lanczos2|lanczos3, found {name}"
                ))
            })?,
        };
        if params.get("dummy").is_some() {
            // The upstream v1 struct carries one int; validated, then ignored.
            let _ = get_int(params, "dummy")?;
        }
        let buf_w = i32::try_from(image.width).map_err(|_| {
            PipeError::InvalidParams(format!("finalscale width {} overflows", image.width))
        })?;
        let buf_h = i32::try_from(image.height).map_err(|_| {
            PipeError::InvalidParams(format!("finalscale height {} overflows", image.height))
        })?;
        if buf_w <= 0 || buf_h <= 0 {
            return Err(PipeError::InvalidParams(format!(
                "finalscale needs a non-empty frame, got {buf_w}x{buf_h}"
            )));
        }
        let exporting = kind == PipeKind::Export;
        Ok(Arc::new(FinalscaleCommit {
            buf_in: (buf_w, buf_h),
            interpolator,
            exporting,
            active: exporting,
        }))
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        match data.downcast_ref::<FinalscaleCommit>() {
            Some(commit) => compute_roi_in(commit.buf_in, rout),
            // A foreign commit cannot size the input; echoing keeps the
            // failure at `process`, which refuses typed.
            None => rout,
        }
    }

    fn tiling(&self, _data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        // `_tiling_factor` (`finalscale.c:65-73`): 1 + out/in area, plus half
        // a buffer when the ratio is not exactly one. Areas multiply in
        // `i64` (upstream multiplies in `int`), then the ratio divides in
        // `f32` exactly like the C `(float)a / (float)b`; an empty input
        // yields factor 2.0 instead of upstream's `inf` (same deviation as
        // `TilingReq::default_for`).
        let in_area = i64::from(rin.width.max(0)) * i64::from(rin.height.max(0));
        let out_area = i64::from(rout.width.max(0)) * i64::from(rout.height.max(0));
        #[expect(clippy::cast_precision_loss)]
        // Ratio operands narrow from `i64` areas exactly like the C
        // `(float)a / (float)b`; precision loss is the ported behavior.
        let ioratio = if in_area > 0 {
            (out_area as f32) / (in_area as f32)
        } else {
            1.0
        };
        let factor = 1.0 + ioratio + if ioratio == 1.0 { 0.0 } else { 0.5 };
        TilingReq {
            factor,
            maxbuf: 1.0,
            overhead: 0,
            overlap: 4,
            align: 1,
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
        let Some(commit) = data.downcast_ref::<FinalscaleCommit>() else {
            return Err(PipeError::Backend(
                "finalscale opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(input, output, rin, rout)?;
        // Disabled instance at unit scale: a straight copy (the
        // `commit_params` gate made observable); anything else resamples.
        if !commit.active
            && rin.x == rout.x
            && rin.y == rout.y
            && rin.width == rout.width
            && rin.height == rout.height
            && rout.scale == 1.0
        {
            let row_len = dims.width_out * 4;
            let src = input.as_slice();
            let src_stride = input.stride();
            let dst_stride = output.stride();
            let dst = output.as_mut_slice();
            for r in 0..dims.rows_out {
                dst[r * dst_stride..r * dst_stride + row_len]
                    .copy_from_slice(&src[r * src_stride..r * src_stride + row_len]);
            }
            return Ok(());
        }
        let in_geom = lightamer_geom::Roi::new(rin.x, rin.y, rin.width, rin.height, rin.scale)
            .map_err(|err| PipeError::RoiMismatch(format!("finalscale input roi: {err}")))?;
        let out_geom =
            lightamer_geom::Roi::new(rout.x, rout.y, rout.width, rout.height, rout.scale)
                .map_err(|err| PipeError::RoiMismatch(format!("finalscale output roi: {err}")))?;
        let tight_in = gather(
            input.as_slice(),
            input.stride(),
            dims.width_in,
            dims.rows_in,
        );
        let mut tight_out = vec![0.0f32; dims.rows_out * dims.width_out * 4];
        // `process` (`finalscale.c:210-229`): export shifts nothing
        // (`clip_and_zoom_roi`), other pipes shift by the output origin
        // (`clip_and_zoom`).
        let resampled = if commit.exporting {
            resample_roi(
                commit.interpolator,
                &mut tight_out,
                &out_geom,
                &tight_in,
                &in_geom,
            )
        } else {
            resample(
                commit.interpolator,
                &mut tight_out,
                &out_geom,
                &tight_in,
                &in_geom,
            )
        };
        resampled.map_err(|err| PipeError::RoiMismatch(format!("finalscale resample: {err}")))?;
        let out_stride = output.stride();
        scatter(
            output.as_mut_slice(),
            out_stride,
            &tight_out,
            dims.width_out,
            dims.rows_out,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{DESC, FinalscaleModule, compute_roi_in};
    use lightamer_iop_traits::{
        ColorSpace, ImageInfo, IopModule, ModuleFlags, PipeKind, PipeState, Plane, PlaneMut, Roi,
    };
    use serde_json::{Map, Value, json};

    fn image(w: u32, h: u32) -> ImageInfo {
        ImageInfo::new(w, h, ColorSpace::Rgb)
    }

    fn commit_of(
        params: &Map<String, Value>,
        kind: PipeKind,
    ) -> Result<lightamer_iop_traits::CommitData, lightamer_iop_traits::PipeError> {
        let image = image(128, 96);
        let mut state = PipeState::from_image(&image);
        FinalscaleModule.commit(params, &image, &mut state, kind)
    }

    fn empty_params() -> Map<String, Value> {
        Map::new()
    }

    #[test]
    fn descriptor_carries_group_flags_and_order() {
        assert_eq!(DESC.id, "finalscale");
        assert_eq!(DESC.group, Some(lightamer_iop_traits::ModuleGroup::Base));
        assert_eq!(DESC.order.raw.priority.to_bits(), 69.4f32.to_bits());
        assert_eq!(DESC.order.raw.tie, 88);
        assert_eq!(DESC.order.jpg.priority.to_bits(), 69.5f32.to_bits());
        let flags = DESC.flags.expect("flags");
        assert!(flags.contains(ModuleFlags::TILING));
        assert!(flags.contains(ModuleFlags::HIDDEN));
        assert!(flags.contains(ModuleFlags::NO_HISTORY_STACK));
        assert!(flags.contains(ModuleFlags::TILING_FULL_ROI));
        let spaces = DESC.colorspaces.expect("spaces");
        assert_eq!(
            (spaces.input, spaces.output),
            (ColorSpace::Rgb, ColorSpace::Rgb)
        );
        assert_eq!(DESC.params.fields.expect("fields").len(), 2);
    }

    #[test]
    fn commit_defaults_to_lanczos3_and_validates_names() {
        let data = commit_of(&empty_params(), PipeKind::Export).expect("commit");
        let commit = data
            .downcast_ref::<super::FinalscaleCommit>()
            .expect("commit type");
        assert_eq!(commit.interpolator.name(), "lanczos3");
        assert!(commit.exporting && commit.active);
        assert_eq!(commit.buf_in, (128, 96));

        let params = json!({"interpolator": {"type": "enum", "value": "bilinear"}});
        let data = commit_of(params.as_object().expect("obj"), PipeKind::Full).expect("commit");
        let commit = data
            .downcast_ref::<super::FinalscaleCommit>()
            .expect("commit type");
        assert_eq!(commit.interpolator.name(), "bilinear");
        assert!(!commit.exporting && !commit.active);

        for bad in ["nearest", "", "LANCZOS3"] {
            let params = json!({"interpolator": {"type": "enum", "value": bad}});
            assert!(commit_of(params.as_object().expect("obj"), PipeKind::Full).is_err());
        }
        let params = json!({"interpolator": {"type": "text", "value": "bilinear"}});
        assert!(commit_of(params.as_object().expect("obj"), PipeKind::Full).is_err());
        let params = json!({"dummy": {"type": "int", "value": 3}});
        assert!(commit_of(params.as_object().expect("obj"), PipeKind::Full).is_ok());
        let params = json!({"dummy": {"type": "float", "value": 3.0}});
        assert!(commit_of(params.as_object().expect("obj"), PipeKind::Full).is_err());
    }

    #[test]
    fn roi_in_consumes_scale_and_clamps_to_buf_in() {
        // Halving 64x48 at scale 0.5 from a 128x96 frame: exact double.
        let rin = compute_roi_in((128, 96), Roi::new(0, 0, 64, 48, 0.5));
        assert_eq!((rin.x, rin.y, rin.width, rin.height), (0, 0, 128, 96));
        assert_eq!(rin.scale.to_bits(), 1.0f32.to_bits());
        // Non-integer ratio rounds the origin down and the size up.
        let rin = compute_roi_in((256, 256), Roi::new(7, 5, 53, 39, 0.5));
        assert_eq!((rin.x, rin.y), (14, 10));
        assert_eq!((rin.width, rin.height), (106, 78));
        // Upscale clamps to the frame, never past it.
        let rin = compute_roi_in((48, 36), Roi::new(0, 0, 110, 83, 1.5));
        assert_eq!((rin.width, rin.height), (48, 36));
        // Sub-16px frames clamp to the frame (documented deviation).
        let rin = compute_roi_in((8, 8), Roi::new(0, 0, 8, 8, 1.0));
        assert_eq!((rin.width, rin.height), (8, 8));
    }

    #[test]
    fn tiling_matches_upstream_factor_and_overlap() {
        let req = FinalscaleModule.tiling(
            &commit_of(&empty_params(), PipeKind::Export).expect("commit"),
            &Roi::new(0, 0, 128, 96, 1.0),
            &Roi::new(0, 0, 64, 48, 0.5),
        );
        assert_eq!(req.factor, 1.0 + 0.25 + 0.5);
        assert_eq!(
            (req.maxbuf, req.overhead, req.overlap, req.align),
            (1.0, 0, 4, 1)
        );
        let req = FinalscaleModule.tiling(
            &commit_of(&empty_params(), PipeKind::Export).expect("commit"),
            &Roi::new(0, 0, 64, 64, 1.0),
            &Roi::new(0, 0, 64, 64, 1.0),
        );
        assert_eq!(req.factor, 2.0);
    }

    #[test]
    fn disabled_identity_copies_and_resample_matches_engine() {
        let params = empty_params();
        let data = commit_of(&params, PipeKind::Full).expect("commit");
        let input: Vec<f32> = (0..8 * 8 * 4).map(|i| i as f32).collect();
        let mut output = vec![f32::NAN; 8 * 8 * 4];
        let plane = Plane::from_slice(&input, 8, 8, 8 * 4).expect("in");
        let mut out = PlaneMut::from_slice(&mut output, 8, 8, 8 * 4).expect("out");
        let image = image(8, 8);
        let mut state = PipeState::from_image(&image);
        let roi = Roi::new(0, 0, 8, 8, 1.0);
        FinalscaleModule
            .process(&data, &plane, &mut out, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output, input);

        // Export arm on the same identity geometry resamples byte-equal.
        let data = commit_of(&params, PipeKind::Export).expect("commit");
        let mut output2 = vec![f32::NAN; 8 * 8 * 4];
        let plane = Plane::from_slice(&input, 8, 8, 8 * 4).expect("in");
        let mut out = PlaneMut::from_slice(&mut output2, 8, 8, 8 * 4).expect("out");
        FinalscaleModule
            .process(&data, &plane, &mut out, roi, roi, &mut state)
            .expect("process");
        assert_eq!(output2, input);
    }

    #[test]
    fn loose_strides_gather_and_match_tight() {
        let params = empty_params();
        let data = commit_of(&params, PipeKind::Export).expect("commit");
        // 4x4 image parked in stride-8 rows.
        let mut input = vec![0.0f32; 4 * 8 * 4];
        for r in 0..4 {
            for c in 0..4 * 4 {
                input[r * 8 * 4 + c] = (r * 16 + c) as f32;
            }
        }
        let mut output = vec![f32::NAN; 4 * 8 * 4];
        let plane = Plane::from_slice_channels(&input, 4, 4, 8 * 4, 4).expect("in");
        let mut out = PlaneMut::from_slice_channels(&mut output, 4, 4, 8 * 4, 4).expect("out");
        let image = image(8, 8);
        let mut state = PipeState::from_image(&image);
        let roi = Roi::new(0, 0, 4, 4, 1.0);
        FinalscaleModule
            .process(&data, &plane, &mut out, roi, roi, &mut state)
            .expect("process");
        for r in 0..4 {
            assert_eq!(
                &output[r * 8 * 4..r * 8 * 4 + 16],
                &input[r * 8 * 4..r * 8 * 4 + 16]
            );
        }
    }
}
