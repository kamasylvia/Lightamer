// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/colorin.c @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-02 transcribed to Rust (v8 params,
// commit_params profile resolution and matrix/TRC preparation, the CPU
// process legs: RGB matrix, Lab cmatrix fast/bm/proper, lcms2 proper/bm,
// Lab input, and the DNG look table is refused — the facts do not carry
// it; GUI, OpenCL, legacy_params and the measured-matrix tables are not
// transcribed).
//! `colorin`: convert the camera RGB input into the pipeline working space.
//!
//! Upstream anchors (`src/iop/colorin.c` @ `0217b5f1d5`): params `:83-94`,
//! data `:111-141`, `commit_params` `:1645-2042`, `process` `:1550-1643`,
//! `_process_rgb_matrix` `:1516-1547`, `_process_cmatrix_bm`
//! `:1085-1147`, the fast/proper cmatrix legs `:1148-1515`, the lcms2
//! legs `:1393-1515`, `_apply_tone_curves` `:822-842`, `_apply_blue_mapping`
//! `:1063-1084`, `init_pipe`/`cleanup_pipe` `:2044-2087`. Profile machinery
//! lives in `lightamer_color::profile`; matrix/Lab math in
//! `lightamer_color::{matrix,lab}`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::doc_markdown
)]
// Params narrow to the f32 C fields, LUT positions cast to f32, and the
// per-pixel loops index constant-bounded lanes; every site mirrors a C
// assignment or a bounded loop.


use std::sync::{Arc, Mutex, MutexGuard};

use rayon::prelude::*;

use lightamer_color::lab::{apply_transposed, lab_to_xyz, xyz_to_lab};
use lightamer_color::matrix::{self, Mat3};
use lightamer_color::profile::{
    self, BuiltinProfile, LUT_SAMPLES, ProfileInfo, RGBA_FLT, XYZA_FLT, encode_rgb, rgba_transform,
};
use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, RawFacts, Roi, SharedModule, WorkProfile, get_bool,
    get_int, get_text,
};
use serde_json::{Map, Value};

/// `DT_COLORSPACE_FILE`.
const TYPE_FILE: i32 = 0;
/// `DT_COLORSPACE_SRGB`.
const TYPE_SRGB: i32 = 1;
/// `DT_COLORSPACE_LIN_REC709`.
const TYPE_LIN_REC709: i32 = 3;
/// `DT_COLORSPACE_LIN_REC2020`.
const TYPE_LIN_REC2020: i32 = 4;
/// `DT_COLORSPACE_LAB`.
const TYPE_LAB: i32 = 6;
/// `DT_COLORSPACE_EMBEDDED_ICC`.
const TYPE_EMBEDDED_ICC: i32 = 9;
/// `DT_COLORSPACE_EMBEDDED_MATRIX`.
const TYPE_EMBEDDED_MATRIX: i32 = 10;
/// `DT_COLORSPACE_STANDARD_MATRIX`.
const TYPE_STANDARD_MATRIX: i32 = 11;
/// `DT_COLORSPACE_ENHANCED_MATRIX`.
const TYPE_ENHANCED_MATRIX: i32 = 12;
/// `DT_COLORSPACE_VENDOR_MATRIX`.
const TYPE_VENDOR_MATRIX: i32 = 13;
/// `DT_COLORSPACE_ALTERNATE_MATRIX`.
const TYPE_ALTERNATE_MATRIX: i32 = 14;
/// `DT_COLORSPACE_FORWARD_MATRIX`.
const TYPE_FORWARD_MATRIX: i32 = 27;
/// `DT_COLORSPACE_DNG_LOOK`.
const TYPE_DNG_LOOK: i32 = 28;

/// `DT_NORMALIZE_OFF`.
const NORMALIZE_OFF: i32 = 0;
/// `DT_NORMALIZE_SRGB`.
const NORMALIZE_SRGB: i32 = 1;
/// `DT_NORMALIZE_ADOBE_RGB`.
const NORMALIZE_ADOBE_RGB: i32 = 2;
/// `DT_NORMALIZE_LINEAR_REC709_RGB`.
const NORMALIZE_LIN_REC709: i32 = 3;
/// `DT_NORMALIZE_LINEAR_REC2020_RGB`.
const NORMALIZE_LIN_REC2020: i32 = 4;

/// Settings: the v8 struct's scalars plus the two ICC file names, now that
/// the settings model has a text type (empty = a built-in profile).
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
    ParamField {
        name: "normalize",
        ty: ParamType::Int,
    },
    ParamField {
        name: "blue_mapping",
        ty: ParamType::Bool,
    },
    ParamField {
        name: "type_work",
        ty: ParamType::Int,
    },
    ParamField {
        name: "filename_work",
        ty: ParamType::Text,
    },
    ParamField {
        name: "output_rgb",
        ty: ParamType::Bool,
    },
];

/// Module descriptor: `default_group` BASIC? No: COLOR | TECHNICAL maps to
/// [`ModuleGroup::Color`]; `flags()` = ALLOW_TILING | ONE_INSTANCE; the
/// colorspace callbacks answer RGB on both sides (LAB input/output is the
/// per-commit legacy arm and cannot be expressed statically).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "colorin",
    display_key: None,
    group: Some(ModuleGroup::Color),
    order: OrderKeys {
        raw: OrderKey {
            priority: 28.0,
            tie: 33,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 10,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::TILING),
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
    Arc::new(ColorinModule)
}

/// The colorin module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct ColorinModule;

/// One lcms2 transform, guarded so the type stays `Sync` (lcms2 transforms
/// are Send but the cached variant is not Sync; upstream calls
/// `cmsDoTransform` from its parallel row loop, and the mutex serializes the
/// same calls instead of sharing lcms2's internal cache).
type Transform = Mutex<profile::RgbaTransform>;

/// lcms2 transforms of one commit (`d->xform_*`).
struct LcmsTransforms {
    cam_out: Transform,
    cam_nrgb: Option<Transform>,
    nrgb_out: Option<Transform>,
}

/// How the commit renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    /// Input profile reduced to a matrix + TRCs (`_process_rgb_matrix` or
    /// the cmatrix legs, depending on `output_rgb`).
    Matrix,
    /// Input profile needs lcms2 (`process_lcms2_proper` / `_bm`).
    Lcms,
    /// `type == DT_COLORSPACE_LAB` with RGB output.
    LabToRgb,
    /// `type == DT_COLORSPACE_LAB` with Lab output (copy).
    LabPass,
}

/// Sealed commit product: resolved profile data and prepared matrices.
/// The only heap is the `Arc`, the TRC LUTs, and the lcms2 transforms.
#[allow(clippy::struct_excessive_bools)]
struct ColorinCommit {
    leg: Leg,
    output_rgb: bool,
    cmatrix: Mat3,
    nmatrix: Mat3,
    lmatrix: Mat3,
    rgb_matrix: Mat3,
    rgb_lmatrix: Mat3,
    has_nrgb: bool,
    input_luts: [Option<Vec<f32>>; 3],
    input_unbounded: [[f32; 3]; 3],
    work: ProfileInfo,
    transforms: Option<LcmsTransforms>,
    blue_mapping: bool,
    blue_ok: bool,
}

impl std::fmt::Debug for ColorinCommit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColorinCommit")
            .field("leg", &self.leg)
            .field("output_rgb", &self.output_rgb)
            .field("has_nrgb", &self.has_nrgb)
            .field("blue_mapping", &self.blue_mapping)
            .finish_non_exhaustive()
    }
}

fn opt_int(params: &Map<String, Value>, name: &str) -> Result<Option<i32>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    let value = get_int(params, name)?;
    i32::try_from(value)
        .map(Some)
        .map_err(|_| PipeError::InvalidParams(format!("colorin '{name}' out of range: {value}")))
}

fn opt_bool(params: &Map<String, Value>, name: &str) -> Result<Option<bool>, PipeError> {
    if params.get(name).is_none() {
        return Ok(None);
    }
    get_bool(params, name).map(Some)
}

fn opt_text<'a>(params: &'a Map<String, Value>, name: &str) -> Result<&'a str, PipeError> {
    if params.get(name).is_none() {
        return Ok("");
    }
    get_text(params, name)
}

fn check_intent(intent: i32) -> Result<(), PipeError> {
    if (0..=3).contains(&intent) {
        Ok(())
    } else {
        Err(PipeError::InvalidParams(format!(
            "colorin 'intent' wants 0..=3, found {intent}"
        )))
    }
}

fn check_normalize(normalize: i32) -> Result<(), PipeError> {
    if (NORMALIZE_OFF..=NORMALIZE_LIN_REC2020).contains(&normalize) {
        Ok(())
    } else {
        Err(PipeError::InvalidParams(format!(
            "colorin 'normalize' wants 0..=4, found {normalize}"
        )))
    }
}

fn check_profile_type(kind: i32) -> Result<(), PipeError> {
    if (-1..=28).contains(&kind) {
        Ok(())
    } else {
        Err(PipeError::InvalidParams(format!(
            "colorin 'type' wants -1..=28, found {kind}"
        )))
    }
}

fn normalize_profile(normalize: i32) -> Option<BuiltinProfile> {
    match normalize {
        NORMALIZE_SRGB => Some(BuiltinProfile::Srgb),
        NORMALIZE_ADOBE_RGB => Some(BuiltinProfile::AdobeRgb),
        NORMALIZE_LIN_REC709 => Some(BuiltinProfile::LinearRec709),
        NORMALIZE_LIN_REC2020 => Some(BuiltinProfile::LinearRec2020),
        _ => None,
    }
}

fn builtin(kind: i32) -> Option<BuiltinProfile> {
    BuiltinProfile::from_dt_type(kind)
}

/// `dt_image_is_matrix_correction_supported`: RAW-ish and not monochrome.
fn matrix_supported(raw: Option<&RawFacts>) -> bool {
    raw.is_some_and(|raw| !raw.monochrome)
}

fn is_zero_matrix(m: &[f32; 9]) -> bool {
    let mut sum = 0.0f32;
    for v in m {
        sum += v.abs();
    }
    sum == 0.0
}

/// Opens a FILE profile (`dt_colorspaces_get_profile(DT_COLORSPACE_FILE, ...)`).
fn open_file_profile(filename: &str) -> Option<profile::Profile> {
    if filename.is_empty() {
        return None;
    }
    profile::Profile::new_file(filename).ok()
}

/// Resolves the input profile exactly like `commit_params`' fallback chain
/// (`colorin.c:1744-1888`). Returns the profile and the type that produced
/// it; [`None`] only for arms this pipe refuses outright.
fn resolve_input_profile(
    requested: i32,
    filename: &str,
    raw: Option<&RawFacts>,
) -> Result<(Option<profile::Profile>, i32), PipeError> {
    if raw.is_some_and(|raw| {
        raw.four_bayer
            && matches!(
                requested,
                TYPE_ENHANCED_MATRIX
                    | TYPE_VENDOR_MATRIX
                    | TYPE_ALTERNATE_MATRIX
                    | TYPE_EMBEDDED_ICC
                    | TYPE_EMBEDDED_MATRIX
                    | TYPE_STANDARD_MATRIX
            )
    }) {
        return Err(PipeError::Backend(
            "colorin: four-color Bayer input is not transcribed (no 4x3 matrix)".to_owned(),
        ));
    }
    let mut kind = requested;
    if matches!(
        kind,
        TYPE_ENHANCED_MATRIX | TYPE_VENDOR_MATRIX | TYPE_ALTERNATE_MATRIX
    ) {
        // The measured camera-matrix tables are not shipped; upstream falls
        // back to the embedded profile for a camera absent from them, which
        // is the A7R5 case this pipe guarantees.
        kind = TYPE_EMBEDDED_ICC;
    }
    if kind == TYPE_EMBEDDED_ICC {
        // ImageInfo carries no embedded ICC bytes yet; upstream falls back
        // to the embedded matrix when the image has no profile.
        kind = TYPE_EMBEDDED_MATRIX;
    }
    if kind == TYPE_FORWARD_MATRIX {
        return Err(PipeError::Backend(
            "colorin: DNG forward matrix facts are not carried by this pipe".to_owned(),
        ));
    }
    if kind == TYPE_DNG_LOOK {
        return Err(PipeError::Backend(
            "colorin: DNG look-table facts are not carried by this pipe".to_owned(),
        ));
    }
    if kind == TYPE_EMBEDDED_MATRIX {
        if let Some(matrix) = raw.and_then(|raw| raw.xyz_to_cam_d65)
            && !is_zero_matrix(&matrix)
            && let Some(profile) = profile::create_xyzimatrix_profile(&matrix)
        {
            return Ok((Some(profile), kind));
        }
        kind = TYPE_STANDARD_MATRIX;
    }
    if kind == TYPE_STANDARD_MATRIX {
        let matrix = raw.and_then(|raw| raw.xyz_to_cam_d65);
        let valid = matrix.is_some_and(|m| !is_zero_matrix(&m));
        if valid {
            let matrix = matrix.unwrap_or([0.0; 9]);
            if let Some(profile) = profile::create_xyzimatrix_profile(&matrix) {
                return Ok((Some(profile), kind));
            }
        }
        kind = TYPE_LIN_REC709;
    }
    if let Some(builtin_kind) = builtin(kind) {
        if let Some(profile) = profile::builtin_profile(builtin_kind) {
            return Ok((Some(profile), kind));
        }
        return Err(PipeError::Backend(format!(
            "colorin: lcms2 refused built-in profile type {kind}"
        )));
    }
    if kind == TYPE_FILE {
        if let Some(profile) = open_file_profile(filename) {
            return Ok((Some(profile), kind));
        }
    } else if kind == TYPE_SRGB {
        if let Some(profile) = profile::builtin_profile(BuiltinProfile::Srgb) {
            return Ok((Some(profile), kind));
        }
    } else if kind != -1 {
        // Upstream has a built-in for every other type (REC709 gamma,
        // ProPhoto, PQ/HLG, P3, ...); this pipe does not transcribe them.
        return Err(PipeError::Backend(format!(
            "colorin: profile type {requested} is not transcribed"
        )));
    }
    // Upstream's final resorts: linear Rec709 for a missing non-sRGB
    // profile, then sRGB.
    if kind != TYPE_SRGB
        && let Some(profile) = profile::builtin_profile(BuiltinProfile::LinearRec709)
    {
        return Ok((Some(profile), TYPE_LIN_REC709));
    }
    if let Some(profile) = profile::builtin_profile(BuiltinProfile::Srgb) {
        return Ok((Some(profile), TYPE_SRGB));
    }
    Err(PipeError::Backend(
        "colorin: input profile could not be generated".to_owned(),
    ))
}

/// Resolves the working profile, falling back to linear Rec2020 like
/// `dt_ioppr_set_pipe_work_profile_info` (which also returns the profile
/// actually in effect). The resolved profile rides
/// [`PipeState::work_profile`] so the pipe's RGB <-> Lab conversions use the
/// same matrices this commit does.
fn resolve_work_profile(
    kind: i32,
    filename: &str,
) -> Result<(WorkProfile, ProfileInfo), PipeError> {
    // The HDR working spaces (PQ/HLG, 22..=25) are not transcribed; a
    // request must fail loudly instead of silently landing on Rec2020.
    if (22..=25).contains(&kind) {
        return Err(PipeError::Backend(format!(
            "colorin: HDR work profile type {kind} is not transcribed"
        )));
    }
    let profile = if let Some(builtin_kind) = builtin(kind) {
        profile::builtin_profile(builtin_kind)
    } else if kind == TYPE_FILE {
        open_file_profile(filename)
    } else {
        None
    };
    if let Some(info) = profile.and_then(|p| profile::profile_info(&p, LUT_SAMPLES)) {
        let published = if kind == TYPE_FILE {
            WorkProfile::File(std::sync::Arc::from(filename))
        } else {
            WorkProfile::Builtin(kind)
        };
        return Ok((published, info));
    }
    let rec2020 = profile::builtin_profile(BuiltinProfile::LinearRec2020)
        .and_then(|p| profile::profile_info(&p, LUT_SAMPLES))
        .ok_or_else(|| {
            PipeError::Backend("colorin: linear Rec2020 work profile refused".to_owned())
        })?;
    Ok((WorkProfile::Builtin(TYPE_LIN_REC2020), rec2020))
}

fn lcms_intent(intent: i32) -> profile::Intent {
    match intent {
        1 => profile::Intent::RelativeColorimetric,
        2 => profile::Intent::Saturation,
        3 => profile::Intent::AbsoluteColorimetric,
        _ => profile::Intent::Perceptual,
    }
}

fn transform(
    input: &profile::Profile,
    input_format: profile::PixelFormat,
    output: &profile::Profile,
    output_format: profile::PixelFormat,
    intent: profile::Intent,
) -> Result<Transform, PipeError> {
    rgba_transform(input, input_format, output, output_format, intent)
        .map(Mutex::new)
        .map_err(|err| PipeError::Backend(format!("colorin: lcms2 transform refused: {err}")))
}

#[allow(clippy::too_many_lines, clippy::similar_names)]
// One transcription of upstream's 400-line commit_params; splitting it
// would scatter the fallback chain it exists to mirror.
fn resolve_commit(
    params: &Map<String, Value>,
    image: &ImageInfo,
    state: &mut PipeState,
    _kind: PipeKind,
) -> Result<ColorinCommit, PipeError> {
    let requested = opt_int(params, "type")?.unwrap_or(TYPE_ENHANCED_MATRIX);
    check_profile_type(requested)?;
    let intent = opt_int(params, "intent")?.unwrap_or(0);
    check_intent(intent)?;
    let normalize = opt_int(params, "normalize")?.unwrap_or(NORMALIZE_OFF);
    check_normalize(normalize)?;
    let blue_mapping = opt_bool(params, "blue_mapping")?.unwrap_or(false);
    let type_work = opt_int(params, "type_work")?.unwrap_or(TYPE_LIN_REC2020);
    check_profile_type(type_work)?;
    let output_rgb = opt_bool(params, "output_rgb")?.unwrap_or(true);
    let filename = opt_text(params, "filename")?;
    let filename_work = opt_text(params, "filename_work")?;
    let raw = image.raw.as_ref();
    let blue_ok = matrix_supported(raw);
    let (work_kind, work) = resolve_work_profile(type_work, filename_work)?;
    // `dt_ioppr_set_pipe_work_profile_info` publishes the effective profile
    // on the pipe; the RGB <-> Lab conversions read it from there.
    state.work_profile = work_kind;

    if requested == TYPE_LAB {
        return Ok(ColorinCommit {
            leg: if output_rgb { Leg::LabToRgb } else { Leg::LabPass },
            output_rgb,
            cmatrix: matrix::invalid(),
            nmatrix: matrix::invalid(),
            lmatrix: matrix::invalid(),
            rgb_matrix: matrix::invalid(),
            rgb_lmatrix: matrix::invalid(),
            has_nrgb: false,
            input_luts: [None, None, None],
            input_unbounded: [[0.0; 3]; 3],
            work,
            transforms: None,
            blue_mapping,
            blue_ok,
        });
    }

    let (input, _resolved) = resolve_input_profile(requested, filename, raw)?;
    let input = input.ok_or_else(|| {
        PipeError::Backend("colorin: input profile could not be generated".to_owned())
    })?;
    let input_format = if profile::is_rgb(&input) {
        RGBA_FLT
    } else if profile::is_xyz(&input) {
        XYZA_FLT
    } else {
        return Err(PipeError::Backend(
            "colorin: input profile color space is not RGB or XYZ".to_owned(),
        ));
    };

    // The work profile's own profile handle is needed for the lcms2 output.
    let work_profile = if let Some(builtin_kind) = builtin(type_work) {
        profile::builtin_profile(builtin_kind)
    } else if type_work == TYPE_FILE {
        open_file_profile(filename_work)
    } else {
        None
    };
    let work_profile = work_profile
        .or_else(|| profile::builtin_profile(BuiltinProfile::LinearRec2020))
        .ok_or_else(|| PipeError::Backend("colorin: work profile refused".to_owned()))?;

    let nrgb_profile = normalize_profile(normalize);
    let nrgb = nrgb_profile.and_then(profile::builtin_profile);

    let mut input_luts: [Option<Vec<f32>>; 3] = [None, None, None];
    let mut input_unbounded = [[0.0; 3]; 3];
    let mut cmatrix = matrix::invalid();
    let mut nmatrix = matrix::invalid();
    let mut lmatrix = matrix::invalid();
    let mut xforms = None;
    let mut has_nrgb = nrgb.is_some();
    let intent_lcms = lcms_intent(intent);
    let output_format = if output_rgb {
        RGBA_FLT
    } else {
        profile::LABA_FLT
    };

    let input_matrix = profile::get_matrix_from_profile(&input, true, LUT_SAMPLES);
    if let Ok(matrix) = input_matrix {
        cmatrix = matrix.matrix;
        input_luts = matrix.luts;
        let (coeffs, _) = profile::unbounded_coeffs(&input_luts, LUT_SAMPLES);
        input_unbounded = coeffs;
        if let Some(nrgb) = &nrgb {
            // `dt_colorspaces_get_matrix_from_output_profile(nrgb)`; the
            // LUT size is a dummy here (upstream passes 1): only the matrix
            // is consumed.
            if let Ok(out) = profile::get_matrix_from_profile(nrgb, false, 1) {
                nmatrix = matrix::mul(&out.matrix, &cmatrix);
            } else {
                has_nrgb = false;
            }
            if let Ok(inn) = profile::get_matrix_from_profile(nrgb, true, 1) {
                lmatrix = inn.matrix;
            } else {
                has_nrgb = false;
            }
        }
    } else {
        // lcms2 fallback; upstream marks process_cl_ready false and builds
        // the transforms. A failed link is not fatal: upstream's later
        // `!xform_cam_out && !valid(cmatrix)` check retries linear Rec709.
        if let Ok(cam_out) = transform(
            &input,
            input_format,
            &work_profile,
            output_format,
            intent_lcms,
        ) {
            let mut cam_nrgb = None;
            let mut nrgb_out = None;
            if let Some(nrgb) = &nrgb {
                if let (Ok(a), Ok(b)) = (
                    transform(&input, input_format, nrgb, RGBA_FLT, intent_lcms),
                    transform(nrgb, RGBA_FLT, &work_profile, output_format, intent_lcms),
                ) {
                    cam_nrgb = Some(a);
                    nrgb_out = Some(b);
                } else {
                    has_nrgb = false;
                }
            }
            xforms = Some(LcmsTransforms {
                cam_out,
                cam_nrgb,
                nrgb_out,
            });
        } else {
            has_nrgb = false;
        }
    }
    if !has_nrgb {
        nmatrix = matrix::invalid();
        lmatrix = matrix::invalid();
    }

    // Unsupported input profile: replace with linear Rec709 and retry once
    // (`colorin.c:1957-1975`). A missing matrix *and* transform means lcms2
    // could not link the profile either.
    if !matrix::is_valid(&cmatrix) && xforms.is_none() {
        let lin709 = profile::builtin_profile(BuiltinProfile::LinearRec709)
            .ok_or_else(|| PipeError::Backend("colorin: linear Rec709 refused".to_owned()))?;
        let matrix = profile::get_matrix_from_profile(&lin709, true, LUT_SAMPLES)
            .map_err(|_| PipeError::Backend("colorin: linear Rec709 has no matrix".to_owned()))?;
        cmatrix = matrix.matrix;
        input_luts = matrix.luts;
        let (coeffs, _) = profile::unbounded_coeffs(&input_luts, LUT_SAMPLES);
        input_unbounded = coeffs;
        has_nrgb = false;
        nmatrix = matrix::invalid();
        lmatrix = matrix::invalid();
        xforms = None;
    }

    let mut rgb_matrix = matrix::invalid();
    let mut rgb_lmatrix = matrix::invalid();
    if output_rgb && matrix::is_valid(&cmatrix) {
        rgb_matrix = matrix::mul(&work.matrix_out, &cmatrix);
        if has_nrgb {
            rgb_lmatrix = matrix::mul(&work.matrix_out, &lmatrix);
        }
    }

    let leg = if xforms.is_some() {
        Leg::Lcms
    } else {
        Leg::Matrix
    };
    Ok(ColorinCommit {
        leg,
        output_rgb,
        cmatrix,
        nmatrix,
        lmatrix,
        rgb_matrix,
        rgb_lmatrix,
        has_nrgb,
        input_luts,
        input_unbounded,
        work,
        transforms: xforms,
        blue_mapping,
        blue_ok,
    })
}

impl IopModule for ColorinModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn colorspaces_for(&self, data: &CommitData) -> (ColorSpace, ColorSpace) {
        match data.downcast_ref::<ColorinCommit>() {
            Some(commit) if commit.leg == Leg::LabPass => (ColorSpace::Lab, ColorSpace::Lab),
            Some(commit) if commit.leg == Leg::LabToRgb => (ColorSpace::Lab, ColorSpace::Rgb),
            _ => (ColorSpace::Rgb, ColorSpace::Rgb),
        }
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(resolve_commit(params, image, state, kind)?))
    }

    fn image_defaults(&self, image: &ImageInfo, _first_instance: bool, _kind: PipeKind) -> ImageDefaults {
        // `reload_defaults` (`colorin.c:2161-2412`): always enabled (`:2163`)
        // with the input profile off the image ladder. Only two arms need
        // listing: raster captures read sRGB — absent would fall through to
        // linear Rec709 — and four-color Bayer reads linear Rec2020, which
        // absent would refuse; color RAW falls back through the
        // enhanced-matrix chain to the embedded matrix.
        let mut out = Map::new();
        let profile = match image.raw {
            None => Some(TYPE_SRGB),
            Some(raw) if raw.four_bayer => Some(TYPE_LIN_REC2020),
            Some(_) => None,
        };
        if let Some(profile) = profile {
            out.insert(
                "type".to_owned(),
                serde_json::json!({"type": "int", "value": profile}),
            );
        }
        ImageDefaults {
            params: out,
            enabled: true,
        }
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        state: &mut PipeState,
    ) -> Result<(), PipeError> {
        let Some(commit) = data.downcast_ref::<ColorinCommit>() else {
            return Err(PipeError::Backend(
                "colorin opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(input, output, rin, rout)?;
        // `dt_dev_wb_late_correction` + `dt_dev_wb_get_rgb_correction`.
        let corrected = state.temperature.enabled
            && state.temperature.late_correction
            && commit.leg != Leg::LabToRgb
            && commit.leg != Leg::LabPass;
        let mut coeffs = [1.0f32; 4];
        if corrected {
            for k in 0..3 {
                coeffs[k] = if state.temperature.coeffs[k] > 1e-6 {
                    // Upstream divides the double pair and stores a float.
                    (state.temperature.d65_coeffs[k] / f64::from(state.temperature.coeffs[k])) as f32
                } else {
                    1.0
                };
            }
            for k in 0..3 {
                state.temperature.coeffs[k] = state.temperature.d65_coeffs[k] as f32;
                state.processed_maximum[k] *= coeffs[k];
            }
        }
        let src = input.as_slice();
        let src_stride = input.stride();
        let dst_stride = output.stride();
        let dst = output.as_mut_slice();
        let width = dims.width;
        let rows = dims.rows;
        let ctx = RowContext {
            commit,
            coeffs,
            width,
        };
        match commit.leg {
            Leg::LabPass => copy_rows(src, dst, rows, width, src_stride, dst_stride),
            Leg::LabToRgb => run_rows(src, dst, rows, width, src_stride, dst_stride, |row, out| {
                for (pixel, slot) in row.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0) {
                    let xyz = lab_to_xyz(*pixel);
                    let mut linear =
                        apply_transposed(xyz, rows_of(&commit.work.matrix_out_transposed));
                    linear[3] = pixel[3];
                    *slot = encode_rgb(linear, &commit.work);
                }
            }),
            Leg::Matrix => run_rows(src, dst, rows, width, src_stride, dst_stride, |row, out| {
                ctx.matrix_row(row, out);
            }),
            Leg::Lcms => run_rows(src, dst, rows, width, src_stride, dst_stride, |row, out| {
                ctx.lcms_row(row, out);
            }),
        }
        Ok(())
    }
}

struct RowContext<'a> {
    commit: &'a ColorinCommit,
    coeffs: [f32; 4],
    width: usize,
}

impl RowContext<'_> {
    fn apply_tone_curves(&self, mut pixel: [f32; 4]) -> [f32; 4] {
        let commit = self.commit;
        for c in 0..3 {
            if let Some(lut) = &commit.input_luts[c] {
                pixel[c] = if pixel[c] < 1.0 {
                    profile::extrapolate_lut(lut, pixel[c], LUT_SAMPLES)
                } else {
                    profile::eval_exp(commit.input_unbounded[c], pixel[c])
                };
            }
        }
        pixel
    }



    fn matrix_row(&self, row: &[f32], out: &mut [f32]) {
        let commit = self.commit;
        let blue = commit.blue_mapping && commit.blue_ok;
        if commit.output_rgb {
            // `_process_rgb_matrix`.
            let matrix = matrix::transpose(if commit.has_nrgb {
                &commit.nmatrix
            } else {
                &commit.rgb_matrix
            });
            let clipping = matrix::transpose(&commit.rgb_lmatrix);
            for (pixel, slot) in row.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0) {
                let mut cam = [0.0f32; 4];
                for c in 0..3 {
                    cam[c] = pixel[c] * self.coeffs[c];
                }
                cam[3] = pixel[3];
                cam = self.apply_tone_curves(cam);
                if blue {
                    cam = blue_map(cam);
                }
                let mut linear = apply_transposed(cam, rows_of(&matrix));
                if commit.has_nrgb {
                    clip4(&mut linear);
                    let cam2 = apply_transposed(linear, rows_of(&clipping));
                    linear = cam2;
                }
                linear[3] = pixel[3];
                *slot = encode_rgb(linear, &commit.work);
            }
        } else {
            // The Lab-output cmatrix legs (`_process_cmatrix_bm` when blue
            // mapping applies, otherwise the proper leg; the fastpath is the
            // same arithmetic with linear TRCs).
            let cmatrix = matrix::transpose(&commit.cmatrix);
            let nmatrix = matrix::transpose(&commit.nmatrix);
            let lmatrix = matrix::transpose(&commit.lmatrix);
            for (pixel, slot) in row.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0) {
                let mut cam = [0.0f32; 4];
                if blue {
                    cam = *pixel;
                    cam = self.apply_tone_curves(cam);
                    cam[3] = 0.0;
                    cam = blue_map(cam);
                } else {
                    for c in 0..3 {
                        cam[c] = pixel[c] * self.coeffs[c];
                    }
                    cam[3] = 1.0;
                    cam = self.apply_tone_curves(cam);
                }
                let lab = if commit.has_nrgb {
                    let nrgb = apply_transposed(cam, rows_of(&nmatrix));
                    let mut clipped = nrgb;
                    clip4(&mut clipped);
                    xyz_to_lab(apply_transposed(clipped, rows_of(&lmatrix)))
                } else {
                    xyz_to_lab(apply_transposed(cam, rows_of(&cmatrix)))
                };
                *slot = lab;
            }
        }
    }

    fn lcms_row(&self, row: &[f32], out: &mut [f32]) {
        let commit = self.commit;
        let Some(xforms) = &commit.transforms else {
            // Unreachable: Leg::Lcms implies transforms.
            out.copy_from_slice(row);
            return;
        };
        let blue = commit.blue_mapping && commit.blue_ok;
        let width = self.width;
        if commit.output_rgb {
            // `process_lcms2_proper`.
            // shortcut: per-row scratch (upstream allocates per thread); the
            // ICC paths are not the default hot path.
            let mut scratch = vec![[0.0f32; 4]; width];
            let correcting = self.coeffs[0] != 1.0 || self.coeffs[1] != 1.0 || self.coeffs[2] != 1.0;
            let source: &[[f32; 4]] = if correcting || commit.output_rgb {
                for (slot, pixel) in scratch.iter_mut().zip(row.as_chunks::<4>().0) {
                    let mut p = [0.0f32; 4];
                    for c in 0..4 {
                        p[c] = pixel[c] * self.coeffs[c];
                    }
                    if blue {
                        p = blue_map(p);
                    }
                    *slot = p;
                }
                &scratch
            } else {
                row.as_chunks::<4>().0
            };
            let dst = out.as_chunks_mut::<4>().0;
            if commit.has_nrgb {
                let (Some(cam_nrgb), Some(nrgb_out)) =
                    (&xforms.cam_nrgb, &xforms.nrgb_out)
                else {
                    out.copy_from_slice(row);
                    return;
                };
                let mut tmp = vec![[0.0f32; 4]; width];
                {
                    let transform = lock_transform(cam_nrgb);
                    transform.transform_pixels(source, &mut tmp);
                }
                for pixel in &mut tmp {
                    clip4(pixel);
                }
                let transform = lock_transform(nrgb_out);
                transform.transform_pixels(&tmp, dst);
            } else {
                let transform = lock_transform(&xforms.cam_out);
                transform.transform_pixels(source, dst);
            }
        } else {
            // `process_lcms2_bm` (blue mapping) or the no-mapping proper leg.
            // shortcut: per-row scratch (upstream allocates per thread); the
            // ICC paths are not the default hot path.
            let mut scratch = vec![[0.0f32; 4]; width];
            let correcting =
                self.coeffs[0] != 1.0 || self.coeffs[1] != 1.0 || self.coeffs[2] != 1.0;
            let source: &[[f32; 4]] = if blue {
                for (slot, pixel) in scratch.iter_mut().zip(row.as_chunks::<4>().0) {
                    *slot = blue_map(*pixel);
                }
                &scratch
            } else if correcting {
                for (slot, pixel) in scratch.iter_mut().zip(row.as_chunks::<4>().0) {
                    let mut p = [0.0f32; 4];
                    for c in 0..4 {
                        p[c] = pixel[c] * self.coeffs[c];
                    }
                    *slot = p;
                }
                &scratch
            } else {
                row.as_chunks::<4>().0
            };
            let dst = out.as_chunks_mut::<4>().0;
            if commit.has_nrgb {
                let (Some(cam_nrgb), Some(nrgb_out)) =
                    (&xforms.cam_nrgb, &xforms.nrgb_out)
                else {
                    out.copy_from_slice(row);
                    return;
                };
                let mut tmp = vec![[0.0f32; 4]; width];
                {
                    let transform = lock_transform(cam_nrgb);
                    transform.transform_pixels(source, &mut tmp);
                }
                for pixel in &mut tmp {
                    clip4(pixel);
                }
                let transform = lock_transform(nrgb_out);
                transform.transform_pixels(&tmp, dst);
            } else {
                let transform = lock_transform(&xforms.cam_out);
                transform.transform_pixels(source, dst);
            }
        }
        if commit.output_rgb && !matrix::is_valid(&commit.cmatrix) {
            // `dt_ioppr_decode_rgb` back to the linear working space.
            for pixel in out.as_chunks_mut::<4>().0.iter_mut().take(width) {
                *pixel = profile::decode_rgb(*pixel, &commit.work);
            }
        }
    }
}

fn lock_transform(transform: &Transform) -> MutexGuard<'_, profile::RgbaTransform> {
    transform
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn rows_of(matrix: &Mat3) -> &[[f32; 4]] {
    // A padded matrix's first three rows are the color matrix rows.
    &matrix[..3]
}

/// `_apply_blue_mapping` (`colorin.c:1063-1084`): a legacy blue-channel
/// correction applied before the matrix.
fn blue_map(pixel: [f32; 4]) -> [f32; 4] {
    let mut out = pixel;
    let yy = out[0] + out[1] + out[2];
    if yy > 0.0 {
        let zz = out[2] / yy;
        let bound_z = 0.5f32;
        let bound_y = 0.5f32;
        let amount = 0.11f32;
        if zz > bound_z {
            let t = (zz - bound_z) / (1.0 - bound_z) * (1.0f32).min(yy / bound_y);
            out[1] += t * amount;
            out[2] -= t * amount;
        }
    }
    out
}

// Upstream CLIP maps NaN to 0; f32::clamp would keep it, so the max/min
// pair stays.
#[allow(clippy::manual_clamp)]
fn clip4(pixel: &mut [f32; 4]) {
    for lane in pixel.iter_mut() {
        *lane = lane.max(0.0).min(1.0);
    }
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
            "colorin needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "colorin needs equal origins, got ({},{}) in and ({},{}) out",
            rin.x, rin.y, rout.x, rout.y
        )));
    }
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "colorin needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    let rows = usize::try_from(rout.height.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("colorin height {} overflows", rout.height)))?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("colorin width {} overflows", rout.width)))?;
    let row_len = width
        .checked_mul(4)
        .ok_or_else(|| PipeError::RoiMismatch("colorin row overflows".to_owned()))?;
    let fits = |stride: usize, len: usize| -> bool {
        row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(input.stride(), input.as_slice().len())
        || !fits(output.stride(), output.as_mut_slice().len())
    {
        return Err(PipeError::RoiMismatch(
            "colorin tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims { rows, width })
}

fn run_rows(
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
    row_fn: impl Fn(&[f32], &mut [f32]) + Sync,
) {
    if rows == 0 || width == 0 {
        return;
    }
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, out)| {
            let row = src.get(r * src_stride..(r + 1) * src_stride).unwrap_or(&[]);
            row_fn(&row[..width * 4], &mut out[..width * 4]);
        });
}

fn copy_rows(
    src: &[f32],
    dst: &mut [f32],
    rows: usize,
    width: usize,
    src_stride: usize,
    dst_stride: usize,
) {
    if rows == 0 || width == 0 {
        return;
    }
    dst.par_chunks_exact_mut(dst_stride)
        .take(rows)
        .enumerate()
        .for_each(|(r, out)| {
            let row = src.get(r * src_stride..(r + 1) * src_stride).unwrap_or(&[]);
            out[..width * 4].copy_from_slice(&row[..width * 4]);
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        ColorinModule, DESC, FIELDS, TYPE_DNG_LOOK, TYPE_FORWARD_MATRIX, TYPE_LAB,
        TYPE_LIN_REC2020, TYPE_SRGB,
    };
    use lightamer_iop_traits::{
        CfaColor, CfaPattern, ColorSpace, ImageInfo, IopModule, PipeError, PipeKind, PipeState,
        Plane, PlaneMut, RawFacts, Roi,
    };
    use serde_json::{Map, Value, json};

    fn raw_facts() -> RawFacts {
        RawFacts {
            black: [512; 4],
            white: 15360,
            wb: [2.5, 1.0, 1.7, 0.0],
            xyz_to_cam_d65: Some([
                0.4124, 0.3576, 0.1804, //
                0.2126, 0.7152, 0.0722, //
                0.0193, 0.1192, 0.9503, //
            ]),
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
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
        ImageInfo::new(64, 64, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
            .with_raw(raw_facts())
    }

    fn commit_of(params: &Map<String, Value>, image: &ImageInfo) -> Result<super::ColorinCommit, PipeError> {
        let mut state = PipeState::from_image(image);
        super::resolve_commit(params, image, &mut state, PipeKind::Full)
    }

    fn run(
        params: &Map<String, Value>,
        image: &ImageInfo,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> (Vec<f32>, PipeState) {
        let module = ColorinModule;
        let mut commit_state = PipeState::from_image(image);
        let commit = super::resolve_commit(params, image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let data: std::sync::Arc<dyn std::any::Any + Send + Sync> =
            std::sync::Arc::new(commit);
        let area = usize::try_from(width).expect("w") * usize::try_from(height).expect("h");
        let mut output = vec![0.0; area * 4];
        let stride = usize::try_from(width).expect("w") * 4;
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
        let mut state = PipeState::from_image(image);
        module
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        (output, state)
    }

    #[test]
    fn descriptor_is_filled() {
        assert_eq!(DESC.id, "colorin");
        assert_eq!(DESC.params.fields.expect("fields").len(), FIELDS.len());
        assert!(crate::lookup_implemented("colorin").is_some());
    }

    #[test]
    fn default_params_resolve_the_camera_matrix() {
        let commit = commit_of(&Map::new(), &raw_image()).expect("commit");
        assert!(matches!(commit.leg, super::Leg::Matrix));
        assert!(lightamer_color::matrix::is_valid(&commit.cmatrix));
        assert!(lightamer_color::matrix::is_valid(&commit.rgb_matrix));
        assert!(!commit.blue_mapping);
    }

    #[test]
    fn forward_matrix_and_dng_look_are_refused() {
        for kind in [TYPE_FORWARD_MATRIX, TYPE_DNG_LOOK] {
            let params = json!({ "type": {"type": "int", "value": kind} });
            let err = commit_of(params.as_object().expect("object"), &raw_image()).unwrap_err();
            assert!(matches!(err, PipeError::Backend(_)), "kind {kind}: {err}");
        }
    }

    #[test]
    fn four_bayer_matrix_leg_is_refused() {
        let mut facts = raw_facts();
        facts.four_bayer = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
            .with_raw(facts);
        let err = commit_of(&Map::new(), &image).unwrap_err();
        assert!(matches!(err, PipeError::Backend(_)));
    }

    #[test]
    fn lab_input_renders_lab_to_rgb() {
        let params = json!({ "type": {"type": "int", "value": TYPE_LAB} });
        let commit = commit_of(params.as_object().expect("object"), &raw_image()).expect("commit");
        assert!(matches!(commit.leg, super::Leg::LabToRgb));
        let data: std::sync::Arc<dyn std::any::Any + Send + Sync> = std::sync::Arc::new(commit);
        assert_eq!(
            ColorinModule.colorspaces_for(&data),
            (ColorSpace::Lab, ColorSpace::Rgb)
        );
    }

    #[test]
    fn lab_output_reports_lab_both_sides() {
        let params = json!({
            "type": {"type": "int", "value": TYPE_LAB},
            "output_rgb": {"type": "bool", "value": false},
        });
        let commit = commit_of(params.as_object().expect("object"), &raw_image()).expect("commit");
        assert!(matches!(commit.leg, super::Leg::LabPass));
        let data: std::sync::Arc<dyn std::any::Any + Send + Sync> = std::sync::Arc::new(commit);
        assert_eq!(
            ColorinModule.colorspaces_for(&data),
            (ColorSpace::Lab, ColorSpace::Lab)
        );
    }

    #[test]
    fn hdr_work_profile_is_refused() {
        for kind in [22, 25] {
            let params = json!({ "type_work": {"type": "int", "value": kind} });
            let err = commit_of(params.as_object().expect("object"), &raw_image()).unwrap_err();
            assert!(matches!(err, PipeError::Backend(_)), "{kind}: {err}");
        }
    }

    #[test]
    fn sdr_work_profiles_publish_their_kind() {
        for kind in [4, 20, 21, 26] {
            let params = json!({ "type_work": {"type": "int", "value": kind} });
            let image = raw_image();
            let mut state = PipeState::from_image(&image);
            super::resolve_commit(params.as_object().expect("object"), &image, &mut state, PipeKind::Full)
                .expect("commit");
            assert_eq!(
                state.work_profile,
                lightamer_iop_traits::WorkProfile::Builtin(kind),
                "type_work {kind}"
            );
        }
    }

    #[test]
    fn work_profile_falls_back_to_rec2020_and_says_so() {
        let params = json!({
            "type": {"type": "int", "value": TYPE_SRGB},
            "type_work": {"type": "int", "value": 8},
        });
        let image = raw_image();
        let mut state = PipeState::from_image(&image);
        super::resolve_commit(params.as_object().expect("object"), &image, &mut state, PipeKind::Full)
            .expect("commit");
        assert_eq!(
            state.work_profile,
            lightamer_iop_traits::WorkProfile::Builtin(TYPE_LIN_REC2020)
        );
    }

    #[test]
    fn out_of_domain_params_rejected() {
        for params in [
            json!({ "type": {"type": "int", "value": 99} }),
            json!({ "intent": {"type": "int", "value": 4} }),
            json!({ "normalize": {"type": "int", "value": 5} }),
        ] {
            let err = commit_of(params.as_object().expect("object"), &raw_image()).unwrap_err();
            assert!(matches!(err, PipeError::InvalidParams(_)), "{err}");
        }
    }

    #[test]
    fn explicit_srgb_matrix_leg_is_finite() {
        let params = json!({
            "type": {"type": "int", "value": TYPE_SRGB},
            "type_work": {"type": "int", "value": TYPE_LIN_REC2020},
        });
        let commit = commit_of(params.as_object().expect("object"), &raw_image()).expect("commit");
        assert!(matches!(commit.leg, super::Leg::Matrix));
        assert!(commit.input_luts[0].is_some(), "sRGB TRC LUT");
    }

    #[test]
    fn matrix_leg_maps_gray_and_copies_alpha() {
        let image = raw_image();
        let input = vec![0.25f32, 0.25, 0.25, 1.0, 0.5, 0.5, 0.5, 0.5];
        let (output, _) = run(&Map::new(), &image, &input, 2, 1);
        assert_eq!(output[3], 1.0);
        assert_eq!(output[7], 0.5);
        assert!(output.iter().all(|v| v.is_finite()));
        // A neutral camera gray stays neutral in Rec2020 (same white point).
        assert!((output[0] - output[1]).abs() < 1e-5, "{output:?}");
        assert!((output[1] - output[2]).abs() < 1e-5, "{output:?}");
    }

    #[test]
    fn standard_matrix_path_is_bit_stable_across_runs() {
        let params = Map::new();
        let a = commit_of(&params, &raw_image()).expect("commit");
        let b = commit_of(&params, &raw_image()).expect("commit");
        assert_eq!(a.cmatrix, b.cmatrix);
        assert_eq!(a.rgb_matrix, b.rgb_matrix);
    }

    fn raster_image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
    }

    #[test]
    fn defaults_read_srgb_for_raster() {
        let defaults = ColorinModule.image_defaults(&raster_image(), true, PipeKind::Full);
        assert!(defaults.enabled);
        assert_eq!(
            defaults.params.get("type"),
            Some(&json!({"type": "int", "value": TYPE_SRGB}))
        );
    }

    #[test]
    fn defaults_stay_absent_for_color_raw() {
        let defaults = ColorinModule.image_defaults(&raw_image(), true, PipeKind::Full);
        assert!(defaults.enabled);
        assert!(defaults.params.is_empty());
    }

    #[test]
    fn defaults_read_linear_rec2020_for_four_bayer() {
        let mut facts = raw_facts();
        facts.four_bayer = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
            .with_raw(facts);
        let defaults = ColorinModule.image_defaults(&image, true, PipeKind::Full);
        assert!(defaults.enabled);
        assert_eq!(
            defaults.params.get("type"),
            Some(&json!({"type": "int", "value": TYPE_LIN_REC2020}))
        );
    }

    #[test]
    fn defaults_leave_monochrome_with_matrix_absent() {
        // Absent falls through to the embedded matrix when one rides
        // along, where upstream's monochrome arm forces linear Rec709.
        // Known synthetic-domain divergence: production never sets
        // `monochrome` (`fill_facts`).
        let mut facts = raw_facts();
        facts.monochrome = true;
        let image = ImageInfo::new(64, 64, ColorSpace::Rgb)
            .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
            .with_raw(facts);
        let defaults = ColorinModule.image_defaults(&image, true, PipeKind::Full);
        assert!(defaults.enabled);
        assert!(defaults.params.is_empty());
    }

}
