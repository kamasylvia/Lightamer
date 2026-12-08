// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/colorout.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers). Modified for Lightamer:
// 2026-12-02 transcribed to Rust (v5 params, the CPU process arms: Lab
// passthrough, leave-out passthrough, the matrix fast path with the
// unbounded tone-curve extrapolation, and the lcms2 fallback; GUI, OpenCL,
// soft proof, gamut warning, display windows and HDR PQ/HLG are not
// transcribed — see the module docs for the typed refusals).
//! `colorout`: convert the pipeline reference to the output's RGB.
//!
//! Upstream anchors (`src/iop/colorout.c` @ `0217b5f1d5`): params `:89-94`,
//! data `:51-81`, `default_colorspace`/`input_colorspace`/
//! `output_colorspace` `:129-159`, `_lerp_u_lut` `:307-316`, `_lerp_lut`
//! `:319-331`, `_process_fastpath_apply_tonecurves` `:457-494`,
//! `_transform_cmatrix_linear` `:496-522`, `_transform_cmatrix` `:562-578`,
//! `_transform_lcms` `:580-595`, `_to_output` `:737-768`, `process`
//! `:770-798`, `_matrix_path` `:823-833`, `_create_transforms` `:880-927`.
//! Profile machinery lives in `lightamer_color::profile`; Lab/XYZ math in
//! `lightamer_color::lab`.
//!
//! Out of this wave's scope, refused with a typed [`PipeError::Backend`](lightamer_iop_traits::PipeError::Backend)
//! instead of a silent fallback: the HDR output spaces (22..=25), the
//! display/soft-proof/export pseudo-types, and the camera-matrix input
//! types. A missing or unsupported ICC file falls back to sRGB like upstream
//! and reports a [`RenderNotice::OutputProfileFallback`](lightamer_iop_traits::RenderNotice::OutputProfileFallback).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::doc_markdown
)]
// Params narrow to the f32 C fields and per-pixel loops index
// constant-bounded lanes; every site mirrors a C assignment.

use std::sync::{Arc, Mutex, MutexGuard};

use rayon::prelude::*;

use lightamer_color::lab::lab_to_xyz;
use lightamer_color::matrix::{self, Mat3};
use lightamer_color::profile::{
    self, BuiltinProfile, LUT_SAMPLES, RGBA_FLT, XYZA_FLT, builtin_profile, eval_exp,
    rgba_transform, unbounded_coeffs,
};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, IopModule, ModuleDesc, ModuleFlags,
    ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError, PipeKind,
    PipeState, Plane, PlaneMut, RenderNotice, Roi, SharedModule, WorkProfile, get_int, get_text,
};
use serde_json::{Map, Value};

/// `DT_COLORSPACE_NONE` (colorout left out; the pixels stay in the working RGB).
const TYPE_NONE: i32 = -1;
/// `DT_COLORSPACE_FILE`.
const TYPE_FILE: i32 = 0;
/// `DT_COLORSPACE_SRGB`.
const TYPE_SRGB: i32 = 1;
/// `DT_COLORSPACE_XYZ`.
const TYPE_XYZ: i32 = 5;
/// `DT_COLORSPACE_LAB`.
const TYPE_LAB: i32 = 6;

/// Settings: the v5 struct's three fields (`colorout.c:89-94`).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "type",
        ty: ParamType::Int,
    },
    ParamField {
        name: "filename",
        ty: ParamType::Text,
    },
    ParamField {
        name: "intent",
        ty: ParamType::Int,
    },
];

/// Module descriptor: `default_group` = COLOR | TECHNICAL → Color;
/// `flags()` = ALLOW_TILING | ONE_INSTANCE; the static colorspace contract
/// is Lab in, RGB out (`:129-159`); the committed instance overrides it for
/// the Lab passthrough and the leave-out arm.
pub static DESC: ModuleDesc = ModuleDesc {
    id: "colorout",
    display_key: None,
    group: Some(ModuleGroup::Color),
    order: OrderKeys {
        raw: OrderKey {
            priority: 70.0,
            tie: 89,
        },
        jpg: OrderKey {
            priority: 70.0,
            tie: 89,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::TILING),
    colorspaces: Some(ColorRequirement {
        default_space: ColorSpace::Lab,
        input: ColorSpace::Lab,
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
    Arc::new(ColoroutModule)
}

/// The colorout module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct ColoroutModule;

/// One lcms2 transform, guarded so the type stays `Sync` (the cached lcms2
/// handle is not shareable; the mutex serializes the same parallel-row calls
/// upstream makes through OpenMP).
type Transform = Mutex<profile::RgbaTransform>;

/// How the commit renders (`_to_output`'s arms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    /// `DT_COLORSPACE_LAB`: copy the four lanes.
    Lab,
    /// `DT_COLORSPACE_NONE`: the pipe leaves colorout out; copy unchanged.
    LeaveOut,
    /// Matrix fast path (`_matrix_path` succeeded).
    Matrix,
    /// lcms2 fallback (`_create_transforms`).
    Lcms,
}

/// Sealed commit product: the resolved output profile data.
struct ColoroutCommit {
    leg: Leg,
    /// Padded XYZ-to-RGB matrix (output direction), valid for [`Leg::Matrix`].
    matrix: Mat3,
    /// Reversed output TRCs; [`None`] marks a linear channel.
    luts: [Option<Vec<f32>>; 3],
    /// Unbounded extrapolation fits (`_init_unbounded_coeffs`).
    unbounded: [[f32; 3]; 3],
    /// The lcms2 transform, valid for [`Leg::Lcms`].
    transform: Option<Transform>,
    /// Substitution the caller should know about.
    notice: Option<RenderNotice>,
}

impl std::fmt::Debug for ColoroutCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColoroutCommit")
            .field("leg", &self.leg)
            .field("notice", &self.notice)
            .finish_non_exhaustive()
    }
}

fn lcms_intent(intent: i32) -> profile::Intent {
    match intent {
        1 => profile::Intent::RelativeColorimetric,
        2 => profile::Intent::Saturation,
        3 => profile::Intent::AbsoluteColorimetric,
        _ => profile::Intent::Perceptual,
    }
}

/// `_lerp_lut` (`colorout.c:319-331`): only called with `v < 1.0`; negative
/// values clamp to zero, and the truncation cannot overrun.
fn lerp_lut(lut: &[f32], v: f32) -> f32 {
    const LAST: f32 = (LUT_SAMPLES - 1) as f32;
    let z = v.max(0.0);
    let ft = z * LAST;
    let t = ft as usize;
    mixf(lut[t], lut[t + 1], ft - t as f32)
}

/// `mixf` (`math.h:143-150`): endpoint early exits keep `a == 0`/`a == 1`
/// bit-exact.
fn mixf(x: f32, y: f32, a: f32) -> f32 {
    if a == 0.0 {
        return x;
    }
    if a == 1.0 {
        return y;
    }
    a.mul_add(y - x, x)
}

/// `_process_fastpath_apply_tonecurves` (`colorout.c:457-494`): the output
/// TRC, LUT below 1 and the unbounded exponential fit above it.
fn apply_tonecurves(
    commit: &ColoroutCommit,
    out: &mut [f32],
    rows: usize,
    width: usize,
    stride: usize,
) {
    if commit.leg != Leg::Matrix {
        return;
    }
    let any = commit.luts.iter().any(Option::is_some);
    if !any {
        return;
    }
    let row_len = width.saturating_mul(4);
    out.par_chunks_mut(stride).take(rows).for_each(|row| {
        let Some(row) = row.get_mut(..row_len) else {
            return;
        };
        for pixel in row.as_chunks_mut::<4>().0 {
            for c in 0..3 {
                let Some(lut) = &commit.luts[c] else {
                    continue;
                };
                pixel[c] = if pixel[c] < 1.0 {
                    lerp_lut(lut, pixel[c])
                } else {
                    eval_exp(commit.unbounded[c], pixel[c])
                };
            }
        }
    });
}

/// `_transform_cmatrix_linear` (`colorout.c:496-522`): Lab to XYZ, then the
/// output matrix. Upstream writes four lanes with the padded matrix's zero
/// fourth column, so lane 3 comes out zero — pinned by the oracle tests.
fn transform_cmatrix(
    commit: &ColoroutCommit,
    rows: usize,
    width: usize,
    src: &[f32],
    src_stride: usize,
    dst: &mut [f32],
    dst_stride: usize,
) {
    let matrix = &commit.matrix;
    let row_len = width.saturating_mul(4);
    dst.par_chunks_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, out)| {
            let Some(row) = src.get(r * src_stride..r * src_stride + row_len) else {
                return;
            };
            let Some(out) = out.get_mut(..row_len) else {
                return;
            };
            for (pixel, slot) in row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(out.as_chunks_mut::<4>().0.iter_mut())
            {
                let xyz = lab_to_xyz(*pixel);
                // `transpose_3xSSE(d->cmatrix)` + the row dot: output channel
                // r reads row r of the extracted XYZ-to-RGB matrix.
                let mut rgb = [0.0f32; 4];
                for (r, lane) in rgb.iter_mut().enumerate().take(3) {
                    *lane = matrix[r][0] * xyz[0] + matrix[r][1] * xyz[1] + matrix[r][2] * xyz[2];
                }
                *slot = rgb;
            }
        });
}

fn lock_transform(transform: &Transform) -> MutexGuard<'_, profile::RgbaTransform> {
    transform
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `_transform_lcms` (`colorout.c:580-595`): the lcms2 fallback, row by row.
fn transform_lcms(
    commit: &ColoroutCommit,
    rows: usize,
    width: usize,
    src: &[f32],
    src_stride: usize,
    dst: &mut [f32],
    dst_stride: usize,
) {
    let Some(transform) = &commit.transform else {
        return;
    };
    let row_len = width.saturating_mul(4);
    dst.par_chunks_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, out)| {
            let Some(row) = src.get(r * src_stride..r * src_stride + row_len) else {
                return;
            };
            let Some(out) = out.get_mut(..row_len) else {
                return;
            };
            out.copy_from_slice(row);
            // Lock per row: the cached lcms2 handle is `Send + !Sync`, and
            // the guard never crosses the closure boundary.
            let transform = lock_transform(transform);
            transform.transform_in_place(out.as_chunks_mut::<4>().0);
            // cmsCreateTransform without cmsFLAGS_COPY_ALPHA leaves the
            // extra channel to the caller; the oracle's buffers start zeroed
            // and lcms does not write lane 3 there, so the pinned output is
            // zero (the matrix arm writes zero too).
            for pixel in out.as_chunks_mut::<4>().0 {
                pixel[3] = 0.0;
            }
        });
}

/// Matrix arm pieces: padded output matrix, reversed TRCs, lcms2 transform.
type Arm = (Mat3, [Option<Vec<f32>>; 3], Option<Transform>);

/// Resolved output: leg, matrix arm pieces, the substitution notice, and the
/// effective output profile identity for [`PipeState::output_profile`].
type Resolved = (
    Leg,
    Mat3,
    [Option<Vec<f32>>; 3],
    Option<Transform>,
    Option<RenderNotice>,
    WorkProfile,
);

/// Turns one profile into the ready-to-render arm: the matrix fast path
/// first (`_matrix_path`), the lcms2 transform otherwise.
fn build_arm(
    output: &profile::Profile,
    output_format: profile::PixelFormat,
    intent: profile::Intent,
) -> Option<Arm> {
    if let Ok(matrix) = profile::get_matrix_from_profile(output, false, LUT_SAMPLES) {
        return Some((matrix.matrix, matrix.luts, None));
    }
    // `_create_transforms(d, Lab, output, output_format, NULL, intent, 0, 0)`
    let lab = builtin_profile(BuiltinProfile::Lab)?;
    let transform = rgba_transform(&lab, profile::LABA_FLT, output, output_format, intent).ok()?;
    Some((
        matrix::invalid(),
        [None, None, None],
        Some(Mutex::new(transform)),
    ))
}

/// Shell-style profile for the fallback: sRGB, exactly like `_build_transforms`
/// replacing a missing or unsupported profile.
fn srgb() -> Option<profile::Profile> {
    builtin_profile(BuiltinProfile::Srgb)
}

/// Resolves the requested output and prepares its arm. `notice` reports a
/// substitution, never a silent one.
fn resolve_output(
    requested: i32,
    filename: &str,
    intent: profile::Intent,
) -> Result<Resolved, PipeError> {
    if requested == TYPE_LAB {
        return Ok((
            Leg::Lab,
            matrix::invalid(),
            [None, None, None],
            None,
            None,
            WorkProfile::None,
        ));
    }
    if requested == TYPE_NONE {
        return Ok((
            Leg::LeaveOut,
            matrix::invalid(),
            [None, None, None],
            None,
            None,
            WorkProfile::None,
        ));
    }
    let output = match requested {
        TYPE_FILE => profile::Profile::new_file(filename).ok(),
        _ => BuiltinProfile::from_dt_type(requested).and_then(builtin_profile),
    };
    // Upstream's `_build_transforms` only has profiles for these classes;
    // the rest (HDR, display, soft proof, matrices) is out of this wave.
    if output.is_none()
        && requested != TYPE_FILE
        && BuiltinProfile::from_dt_type(requested).is_none()
    {
        return Err(PipeError::Backend(format!(
            "colorout: output profile type {requested} is not transcribed"
        )));
    }
    let output_format = if requested == TYPE_XYZ {
        XYZA_FLT
    } else {
        RGBA_FLT
    };
    let mut notice = None;
    let arm = output
        .as_ref()
        .and_then(|profile| build_arm(profile, output_format, intent));
    let (arm, published) = if let Some(arm) = arm {
        let published = if requested == TYPE_FILE {
            WorkProfile::File(std::sync::Arc::from(filename))
        } else {
            WorkProfile::Builtin(requested)
        };
        (arm, published)
    } else {
        // missing/unsupported output profile → sRGB, like upstream
        notice = Some(RenderNotice::OutputProfileFallback { requested });
        let srgb = srgb().ok_or_else(|| {
            PipeError::Backend("colorout: sRGB fallback profile refused".to_owned())
        })?;
        let arm = build_arm(&srgb, output_format, intent).ok_or_else(|| {
            PipeError::Backend(
                "colorout: sRGB fallback has neither a matrix nor a transform".to_owned(),
            )
        })?;
        (arm, WorkProfile::Builtin(TYPE_SRGB))
    };
    let (matrix, luts, transform) = arm;
    let leg = if transform.is_some() {
        Leg::Lcms
    } else {
        Leg::Matrix
    };
    Ok((leg, matrix, luts, transform, notice, published))
}

/// Checked process geometry: identity roi, 4 lanes, whole-row bounds.
struct ProcessDims {
    rows: usize,
    width: usize,
}

fn process_dims(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if rin.width != rout.width || rin.height != rout.height {
        return Err(PipeError::RoiMismatch(format!(
            "colorout needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "colorout needs equal origins, got ({},{}) in and ({},{}) out",
            rin.x, rin.y, rout.x, rout.y
        )));
    }
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "colorout needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    let rows = usize::try_from(rout.height.max(0)).map_err(|_| {
        PipeError::RoiMismatch(format!("colorout height {} overflows", rout.height))
    })?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("colorout width {} overflows", rout.width)))?;
    let row_len = width
        .checked_mul(4)
        .ok_or_else(|| PipeError::RoiMismatch("colorout row overflows".to_owned()))?;
    let fits = |stride: usize, len: usize| -> bool {
        row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(input.stride(), input.as_slice().len())
        || !fits(output.stride(), output.as_mut_slice().len())
    {
        return Err(PipeError::RoiMismatch(
            "colorout tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims { rows, width })
}

impl IopModule for ColoroutModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn colorspaces_for(&self, data: &CommitData) -> (ColorSpace, ColorSpace) {
        match data.downcast_ref::<ColoroutCommit>() {
            Some(commit) if commit.leg == Leg::Lab => (ColorSpace::Lab, ColorSpace::Lab),
            Some(commit) if commit.leg == Leg::LeaveOut => (ColorSpace::Rgb, ColorSpace::Rgb),
            _ => (ColorSpace::Lab, ColorSpace::Rgb),
        }
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &lightamer_iop_traits::ImageInfo,
        state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let requested = if params.get("type").is_some() {
            get_int(params, "type")?
        } else {
            i64::from(TYPE_SRGB)
        };
        let requested = i32::try_from(requested).map_err(|_| {
            PipeError::InvalidParams(format!("colorout 'type' out of range: {requested}"))
        })?;
        if !(-1..=28).contains(&requested) {
            return Err(PipeError::InvalidParams(format!(
                "colorout 'type' wants -1..=28, found {requested}"
            )));
        }
        let intent = if params.get("intent").is_some() {
            i32::try_from(get_int(params, "intent")?).map_err(|_| {
                PipeError::InvalidParams("colorout 'intent' out of range".to_owned())
            })?
        } else {
            0
        };
        if !(0..=3).contains(&intent) {
            return Err(PipeError::InvalidParams(format!(
                "colorout 'intent' wants 0..=3, found {intent}"
            )));
        }
        let filename = if params.get("filename").is_some() {
            get_text(params, "filename")?
        } else {
            ""
        };
        let (leg, matrix, luts, transform, notice, published) =
            resolve_output(requested, filename, lcms_intent(intent))?;
        // `pipe->output_profile_info`: the clipping indicators downstream
        // read the effective output from here.
        state.output_profile = published;
        let unbounded = if leg == Leg::Matrix {
            unbounded_coeffs(&luts, LUT_SAMPLES).0
        } else {
            [[-1.0; 3]; 3]
        };
        Ok(Arc::new(ColoroutCommit {
            leg,
            matrix,
            luts,
            unbounded,
            transform,
            notice,
        }))
    }

    fn image_defaults(
        &self,
        _image: &lightamer_iop_traits::ImageInfo,
        _first_instance: bool,
        _kind: PipeKind,
    ) -> ImageDefaults {
        // No `reload_defaults` upstream; `init` (`colorout.c:1462-1468`)
        // enables with zeroed params. Absent keys fall back to the sRGB
        // output, so the hook reports only the switch. (The export
        // module's output-profile override has no counterpart here.)
        ImageDefaults {
            params: Map::new(),
            enabled: true,
        }
    }

    fn notices(&self, data: &CommitData) -> Vec<RenderNotice> {
        data.downcast_ref::<ColoroutCommit>()
            .and_then(|commit| commit.notice)
            .into_iter()
            .collect()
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
        let Some(commit) = data.downcast_ref::<ColoroutCommit>() else {
            return Err(PipeError::Backend(
                "colorout opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(input, output, rin, rout)?;
        let src = input.as_slice();
        let src_stride = input.stride();
        let dst_stride = output.stride();
        let dst = output.as_mut_slice();
        match commit.leg {
            Leg::Lab | Leg::LeaveOut => {
                // `dt_iop_image_copy`; the leave-out arm is upstream's
                // disabled piece whose pixels pass through untouched.
                let row_len = dims.width.saturating_mul(4);
                dst.par_chunks_mut(dst_stride)
                    .take(dims.rows)
                    .enumerate()
                    .for_each(|(r, out)| {
                        if let Some(row) = src.get(r * src_stride..r * src_stride + row_len)
                            && let Some(out) = out.get_mut(..row_len)
                        {
                            out.copy_from_slice(row);
                        }
                    });
            }
            Leg::Matrix => {
                transform_cmatrix(
                    commit, dims.rows, dims.width, src, src_stride, dst, dst_stride,
                );
                apply_tonecurves(commit, dst, dims.rows, dims.width, dst_stride);
            }
            Leg::Lcms => transform_lcms(
                commit, dims.rows, dims.width, src, src_stride, dst, dst_stride,
            ),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{ColoroutModule, DESC, FIELDS, TYPE_FILE, TYPE_LAB, TYPE_NONE, TYPE_SRGB};
    use lightamer_iop_traits::{
        CfaColor, CfaPattern, ColorSpace, CommitData, ImageInfo, IopModule, PipeError, PipeKind,
        PipeState, Plane, PlaneMut, RawFacts, RenderNotice, Roi,
    };
    use serde_json::{Map, Value, json};
    use std::sync::Arc;

    fn image() -> ImageInfo {
        ImageInfo::new(4, 1, ColorSpace::Lab)
    }

    fn commit_of(params: &Map<String, Value>) -> Result<CommitData, PipeError> {
        let image = image();
        let mut state = PipeState::from_image(&image);
        ColoroutModule.commit(params, &image, &mut state, PipeKind::Full)
    }

    fn run(params: &Map<String, Value>, input: &[f32], width: u32) -> (Vec<f32>, CommitData) {
        let data = commit_of(params).expect("commit");
        let height = 1u32;
        let area = usize::try_from(width).expect("w");
        let mut output = vec![f32::NAN; area * 4];
        let stride = area * 4;
        let plane = Plane::from_slice_channels(input, width, height, stride, 4).expect("in");
        let mut out_plane =
            PlaneMut::from_slice_channels(&mut output, width, height, stride, 4).expect("out");
        let roi = Roi::new(
            0,
            0,
            i32::try_from(width).expect("w"),
            i32::try_from(height).expect("h"),
            1.0,
        );
        let mut state = PipeState::from_image(&image());
        ColoroutModule
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        (output, data)
    }

    #[test]
    fn descriptor_is_filled() {
        assert_eq!(DESC.id, "colorout");
        assert_eq!(DESC.params.fields.expect("fields").len(), FIELDS.len());
        assert_eq!(
            DESC.colorspaces.expect("colorspaces"),
            lightamer_iop_traits::ColorRequirement {
                default_space: ColorSpace::Lab,
                input: ColorSpace::Lab,
                output: ColorSpace::Rgb
            }
        );
        assert!(crate::lookup_implemented("colorout").is_some());
    }

    #[test]
    fn default_commits_to_srgb() {
        let data = commit_of(&Map::new()).expect("commit");
        assert_eq!(
            ColoroutModule.colorspaces_for(&data),
            (ColorSpace::Lab, ColorSpace::Rgb)
        );
        assert_eq!(ColoroutModule.notices(&data), Vec::new());
    }

    #[test]
    fn commit_publishes_the_effective_output_profile() {
        use lightamer_iop_traits::WorkProfile;
        for (params, want) in [
            (json!({}), WorkProfile::Builtin(TYPE_SRGB)),
            (
                json!({ "type": {"type": "int", "value": TYPE_LAB} }),
                WorkProfile::None,
            ),
            (
                json!({ "type": {"type": "int", "value": TYPE_NONE} }),
                WorkProfile::None,
            ),
            (
                json!({ "type": {"type": "int", "value": TYPE_FILE},
                        "filename": {"type": "text", "value": "/no/such.icc"} }),
                WorkProfile::Builtin(TYPE_SRGB),
            ),
        ] {
            let image = image();
            let mut state = PipeState::from_image(&image);
            ColoroutModule
                .commit(
                    params.as_object().expect("object"),
                    &image,
                    &mut state,
                    PipeKind::Full,
                )
                .expect("commit");
            assert_eq!(state.output_profile, want);
        }
    }

    #[test]
    fn lab_output_passes_all_four_lanes() {
        let params = json!({ "type": {"type": "int", "value": TYPE_LAB} });
        let input = vec![50.0f32, 10.0, -20.0, 0.3];
        let (out, data) = run(params.as_object().expect("object"), &input, 1);
        assert_eq!(out, input);
        assert_eq!(
            ColoroutModule.colorspaces_for(&data),
            (ColorSpace::Lab, ColorSpace::Lab)
        );
    }

    #[test]
    fn none_leaves_pixels_in_the_working_rgb() {
        let params = json!({ "type": {"type": "int", "value": TYPE_NONE} });
        let input = vec![0.2f32, 0.4, 0.6, 0.9];
        let (out, data) = run(params.as_object().expect("object"), &input, 1);
        assert_eq!(out, input);
        assert_eq!(
            ColoroutModule.colorspaces_for(&data),
            (ColorSpace::Rgb, ColorSpace::Rgb)
        );
    }

    #[test]
    fn matrix_output_is_finite_and_zeroes_the_alpha_lane() {
        let input = vec![50.0f32, 10.0, -20.0, 0.7, 20.0, 0.0, 0.0, 0.1];
        let (out, data) = run(&Map::new(), &input, 2);
        assert!(out.iter().all(|v| v.is_finite()), "{out:?}");
        assert_eq!(out[3], 0.0);
        assert_eq!(out[7], 0.0);
        assert_eq!(ColoroutModule.notices(&data), Vec::new());
    }

    #[test]
    fn output_trc_maps_mid_grey_to_the_srgb_encoding() {
        // Lab 100 (white) through sRGB's reversed TRC lands near 1.0.
        let input = vec![100.0f32, 0.0, 0.0, 0.0];
        let (out, _) = run(&Map::new(), &input, 1);
        assert!(out[0] > 0.9 && out[0] <= 1.0 + 1e-3, "{}", out[0]);
        assert!(out[1] > 0.9 && out[1] <= 1.0 + 1e-3, "{}", out[1]);
        assert!(out[2] > 0.9 && out[2] <= 1.0 + 1e-3, "{}", out[2]);
    }

    #[test]
    fn highlights_above_white_extrapolate() {
        // Padded matrix rows are zero in the fourth column, so the alpha lane
        // stays zero; the unbounded fit carries values past 1.
        let input = vec![120.0f32, 0.0, 0.0, 0.0];
        let (out, _) = run(&Map::new(), &input, 1);
        assert!(out.iter().all(|v| v.is_finite()), "{out:?}");
        assert!(out[0] > 1.0, "{}", out[0]);
    }

    #[test]
    fn missing_file_falls_back_to_srgb_with_a_notice() {
        let params = json!({
            "type": {"type": "int", "value": TYPE_FILE},
            "filename": {"type": "text", "value": "/nonexistent/out.icc"},
        });
        let (_, data) = run(
            params.as_object().expect("object"),
            &[50.0, 0.0, 0.0, 0.0],
            1,
        );
        assert_eq!(
            ColoroutModule.notices(&data),
            vec![RenderNotice::OutputProfileFallback { requested: 0 }]
        );
    }

    #[test]
    fn hdr_and_display_types_are_refused() {
        for kind in [8, 17, 22, 25] {
            let params = json!({ "type": {"type": "int", "value": kind} });
            let err = commit_of(params.as_object().expect("object")).unwrap_err();
            assert!(matches!(err, PipeError::Backend(_)), "{kind}: {err}");
        }
    }

    #[test]
    fn out_of_domain_params_rejected() {
        for params in [
            json!({ "type": {"type": "int", "value": 99} }),
            json!({ "intent": {"type": "int", "value": 4} }),
        ] {
            let err = commit_of(params.as_object().expect("object")).unwrap_err();
            assert!(matches!(err, PipeError::InvalidParams(_)), "{err}");
        }
    }

    #[test]
    fn every_sdr_builtin_output_prepares_a_leg() {
        // sRGB, linear Rec2020, gamma Rec709, linear ProPhoto.
        for kind in [TYPE_SRGB, 4, 20, 21] {
            let params = json!({ "type": {"type": "int", "value": kind} });
            let input = vec![50.0f32, 5.0, -5.0, 0.0];
            let (out, data) = run(params.as_object().expect("object"), &input, 1);
            assert!(out.iter().all(|v| v.is_finite()), "{kind}: {out:?}");
            assert!(
                ColoroutModule.notices(&data).is_empty(),
                "{kind} substituted a profile"
            );
        }
    }

    #[test]
    fn commit_is_shareable() {
        let data = commit_of(&Map::new()).expect("commit");
        let shared: Arc<dyn std::any::Any + Send + Sync> = data;
        assert!(shared.downcast_ref::<super::ColoroutCommit>().is_some());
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
    fn defaults_enable_with_empty_params_for_raw_and_raster() {
        for image in [raw_image(), image()] {
            let defaults = ColoroutModule.image_defaults(&image, true, PipeKind::Full);
            assert!(defaults.enabled);
            assert!(defaults.params.is_empty());
        }
    }

}
