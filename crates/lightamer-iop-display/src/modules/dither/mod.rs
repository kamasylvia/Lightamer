// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/dither.c @ 0217b5f1d5
// (Copyright (C) 2012-2026 darktable developers) and src/common/tea.h
// (Copyright (C) 2010-2024 darktable developers). Modified for Lightamer:
// 2026-12-03 transcribed to Rust (the v2 params, flags, the RGB colorspace
// declaration, `_process_random` + `encrypt_tea`/`tpdf`, `_get_posterize_levels`,
// `_get_dither_parameters`, `_process_floyd_steinberg`, `_process_posterize`,
// the `process` dispatch, and `commit_params`; the OpenCL kernel, the
// `process_cl_ready` clear, presets, and the GUI are not transcribed).
//! `dither`: random, Floyd-Steinberg, and posterize bit-depth reduction.
//!
//! Upstream anchors (`src/iop/dither.c` @ `0217b5f1d5`): the type enum
//! `:46-65`, params `:69-82`, `_quantize` `:189-196`, `_rgb_to_gray`
//! `:199-202`, `_nearest_color` `:205-235`, `_diffuse_error` `:237-246`,
//! `_clipnan` `:249-257`, `_get_posterize_levels` `:267-299`,
//! `_get_dither_parameters` `:301-396`, `_process_floyd_steinberg`
//! `:404-577`, `_process_random` `:579-615`, `_process_posterize`
//! `:617-650`, `process` `:653-676`, `commit_params` `:729-744`; the TEA
//! PRNG (`src/common/tea.h:54-68`) seeds per pixel, so the random arm is
//! thread-count independent and runs over `rayon`.
//!
//! Two documented deviations: (1) Floyd-Steinberg always runs the slow
//! (pre-release-identical) arm — `fast_mode` is the `FAST` pipe bit, which
//! this pipe's [`PipeKind`](lightamer_iop_traits::PipeKind) has no
//! counterpart for; (2) `piece->iscale` reads 1.0 (tiles run as their own
//! image at scale 1, like the oracle), so the `bds` scale is `rin.scale`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::doc_markdown
)]
// Pixel math narrows to the f32 C fields and per-pixel loops index
// constant-bounded lanes; every site mirrors a C assignment.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, IopModule, ModuleDesc, ModuleFlags,
    ModuleGroup, OrderKey, OrderKeys, OutputLevels, ParamField, ParamType, ParamsDesc, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, SharedModule, get_float,
};
use serde_json::{Map, Value};

/// Settings: the v2 struct's live fields (`dither.c:69-82`); `palette`,
/// `radius`, and `range` are reserved upstream and stay undeclared.
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "dither_type",
        ty: ParamType::Enum,
    },
    ParamField {
        name: "damping",
        ty: ParamType::Float,
    },
];

/// Module descriptor: `CORRECT | TECHNICAL` → Correction (first tab wins);
/// `SUPPORTS_BLENDING` only — Floyd-Steinberg diffuses errors across the
/// whole frame, so tiling is never allowed; RGB on both sides
/// (`dither.c:127-142`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "dither",
    display_key: None,
    group: Some(ModuleGroup::Correction),
    order: OrderKeys {
        raw: OrderKey {
            priority: 75.0,
            tie: 93,
        },
        jpg: OrderKey {
            priority: 75.0,
            tie: 93,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(ModuleFlags::BLEND),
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
    Arc::new(DitherModule)
}

/// The dither module: stateless, everything flows through commit data.
#[derive(Debug)]
pub struct DitherModule;

/// Dither method (`dt_iop_dither_type_t`, `dither.c:46-65`), in upstream
/// numeric order. Posterize variants carry the `0x100` flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DitherType {
    /// `DITHER_RANDOM` (0): triangular-PDF noise.
    Random,
    /// `DITHER_FS1BIT` (1): Floyd-Steinberg 1-bit B&W.
    Fs1bit,
    /// `DITHER_FS1BIT_COLOR` (6): Floyd-Steinberg 1-bit RGB.
    Fs1bitColor,
    /// `DITHER_FS2BIT_GRAY` (7): Floyd-Steinberg 2-bit gray.
    Fs2bitGray,
    /// `DITHER_FS2BIT` (8): Floyd-Steinberg 2-bit RGB.
    Fs2bit,
    /// `DITHER_FS4BIT_GRAY` (2): Floyd-Steinberg 4-bit gray.
    Fs4bitGray,
    /// `DITHER_FS4BIT` (9): Floyd-Steinberg 4-bit RGB.
    Fs4bit,
    /// `DITHER_FS6BIT_GRAY` (10): Floyd-Steinberg 6-bit gray.
    Fs6bitGray,
    /// `DITHER_FS8BIT` (3): Floyd-Steinberg 8-bit RGB.
    Fs8bit,
    /// `DITHER_FS16BIT` (4): Floyd-Steinberg 16-bit RGB.
    Fs16bit,
    /// `DITHER_FSAUTO` (5): Floyd-Steinberg at the export depth. Default.
    #[default]
    Fsauto,
    /// `POSTER_2`..`POSTER_8` (`0x101`..`0x107`): N levels per channel.
    Poster2,
    /// `POSTER_3`.
    Poster3,
    /// `POSTER_4`.
    Poster4,
    /// `POSTER_5`.
    Poster5,
    /// `POSTER_6`.
    Poster6,
    /// `POSTER_7`.
    Poster7,
    /// `POSTER_8`.
    Poster8,
}

impl DitherType {
    /// Settings name of this method.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::Fs1bit => "fs1bit",
            Self::Fs1bitColor => "fs1bit_color",
            Self::Fs2bitGray => "fs2bit_gray",
            Self::Fs2bit => "fs2bit",
            Self::Fs4bitGray => "fs4bit_gray",
            Self::Fs4bit => "fs4bit",
            Self::Fs6bitGray => "fs6bit_gray",
            Self::Fs8bit => "fs8bit",
            Self::Fs16bit => "fs16bit",
            Self::Fsauto => "fsauto",
            Self::Poster2 => "poster2",
            Self::Poster3 => "poster3",
            Self::Poster4 => "poster4",
            Self::Poster5 => "poster5",
            Self::Poster6 => "poster6",
            Self::Poster7 => "poster7",
            Self::Poster8 => "poster8",
        }
    }

    /// Parses a settings name; [`None`] for anything else.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "random" => Self::Random,
            "fs1bit" => Self::Fs1bit,
            "fs1bit_color" => Self::Fs1bitColor,
            "fs2bit_gray" => Self::Fs2bitGray,
            "fs2bit" => Self::Fs2bit,
            "fs4bit_gray" => Self::Fs4bitGray,
            "fs4bit" => Self::Fs4bit,
            "fs6bit_gray" => Self::Fs6bitGray,
            "fs8bit" => Self::Fs8bit,
            "fs16bit" => Self::Fs16bit,
            "fsauto" => Self::Fsauto,
            "poster2" => Self::Poster2,
            "poster3" => Self::Poster3,
            "poster4" => Self::Poster4,
            "poster5" => Self::Poster5,
            "poster6" => Self::Poster6,
            "poster7" => Self::Poster7,
            "poster8" => Self::Poster8,
            _ => return None,
        })
    }

    /// Whether this method is a posterize level (`POSTERIZE_FLAG`).
    const fn is_posterize(self) -> bool {
        matches!(
            self,
            Self::Poster2
                | Self::Poster3
                | Self::Poster4
                | Self::Poster5
                | Self::Poster6
                | Self::Poster7
                | Self::Poster8
        )
    }

    /// Posterize levels (`_get_posterize_levels`, `dither.c:267-299`).
    const fn posterize_levels(self) -> u32 {
        match self {
            Self::Poster2 => 2,
            Self::Poster3 => 3,
            Self::Poster4 => 4,
            Self::Poster5 => 5,
            Self::Poster6 => 6,
            Self::Poster7 => 7,
            Self::Poster8 => 8,
            _ => 65_536,
        }
    }
}

/// Sealed commit product: the resolved method, damping, and the facts the
/// Floyd-Steinberg arm reads (`dt_pipe_is_export`, preview/thumbnail for
/// `FSAUTO`, and `pipe->levels`).
#[derive(Debug, Clone, Copy)]
struct DitherCommit {
    dtype: DitherType,
    damping: f32,
    exporting: bool,
    preview_or_thumb: bool,
    levels: OutputLevels,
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

/// `encrypt_tea` (`src/common/tea.h:54-68` @ `0217b5f1d5`): 8 rounds of Tiny
/// Encryption Algorithm mixing over the two-word state, wrapping arithmetic.
fn encrypt_tea(arg: &mut [u32; 2]) {
    const KEY: [u32; 4] = [0xa341_316c, 0xc801_3ea4, 0xad90_777d, 0x7e95_761e];
    const DELTA: u32 = 0x9e37_79b9;
    let (mut v0, mut v1) = (arg[0], arg[1]);
    let mut sum = 0u32;
    for _ in 0..8 {
        sum = sum.wrapping_add(DELTA);
        v0 = v0.wrapping_add(
            (v1.wrapping_shl(4).wrapping_add(KEY[0]) ^ v1.wrapping_add(sum))
                ^ v1.wrapping_shr(5).wrapping_add(KEY[1]),
        );
        v1 = v1.wrapping_add(
            (v0.wrapping_shl(4).wrapping_add(KEY[2]) ^ v0.wrapping_add(sum))
                ^ v0.wrapping_shr(5).wrapping_add(KEY[3]),
        );
    }
    arg[0] = v0;
    arg[1] = v1;
}

/// `tpdf` (`src/common/tea.h:70-77`): uniform bits to triangular-PDF noise.
fn tpdf(urandom: u32) -> f32 {
    let frandom = urandom as f32 / u32::MAX as f32;
    if frandom < 0.5 {
        (2.0 * frandom).sqrt() - 1.0
    } else {
        1.0 - (2.0 * (1.0 - frandom)).sqrt()
    }
}

/// `CLIP` (`src/common/math.h:76`): clamp into `[0, 1]`; NaN reads 0.
fn clip(x: f32) -> f32 {
    if x >= 0.0 {
        if x <= 1.0 { x } else { 1.0 }
    } else {
        0.0
    }
}

/// `_quantize` (`dither.c:189-196`): round up only when the fraction strictly
/// exceeds 0.5.
fn quantize(val: f32, f: f32, rf: f32) -> f32 {
    rf * (val * f - 0.5).ceil()
}

/// `_clipnan` (`dither.c:249-257`): NaN reads 0.5, otherwise clamp.
fn clipnan(x: f32) -> f32 {
    if x >= 0.0 {
        if x < 1.0 { x } else { 1.0 }
    } else if x.is_nan() {
        0.5
    } else {
        0.0
    }
}

/// `_nearest_color` (`dither.c:205-235`): quantize one pixel to `levels`,
/// writing the per-lane error into `err`. All four lanes, like
/// `for_each_channel` (`DT_PIXEL_SIMD_CHANNELS` is 4).
fn nearest_color(val: &mut [f32], err: &mut [f32; 4], graymode: bool, f: f32, rf: f32) {
    if graymode {
        let gray = 0.30 * val[0] + 0.59 * val[1] + 0.11 * val[2];
        let new = quantize(gray, f, rf);
        for c in 0..4 {
            err[c] = val[c] - new;
            val[c] = new;
        }
    } else {
        for c in 0..4 {
            let old = val[c];
            let new = quantize(old, f, rf);
            err[c] = old - new;
            val[c] = new;
        }
    }
}

/// `_diffuse_error` (`dither.c:237-246`): spread one pixel's error.
fn diffuse_error(val: &mut [f32], err: &[f32; 4], factor: f32) {
    for c in 0..4 {
        val[c] += err[c] * factor;
    }
}

/// `_get_dither_parameters` (`dither.c:301-396`): the graymode flag (-1
/// passes through, 1 grays, 0 keeps RGB) plus the level count. `scale` is
/// `roi_in.scale / iscale` with `iscale` 1.0 (see the module docs).
fn dither_parameters(
    dtype: DitherType,
    exporting: bool,
    preview_or_thumb: bool,
    levels: OutputLevels,
    scale: f32,
) -> (i32, u32) {
    // `dt_log2f` is `log2f` on glibc, `logf/logf(2)` on macOS
    // (`math.h:413-421`): both libm spellings round identically here, so
    // `f32::log2` computes the same value (the FS gate covers exact and
    // inexact scales, including Full x 0.7). `i64` headroom: upstream
    // multiplies in `int` (undefined past 2^31), while every defined
    // result fits far below it — identical outputs.
    let l1 = (1.0 + (1.0 / scale).log2()).floor() as i64;
    let bds = if exporting { 1i64 } else { l1 * l1 };
    match dtype {
        DitherType::Fs1bit => (1, 2.max((bds + 1).min(256)) as u32),
        DitherType::Fs1bitColor => (0, 2.max((bds + 1).min(4)) as u32),
        DitherType::Fs2bitGray => (1, 4),
        DitherType::Fs2bit => (0, 4),
        DitherType::Fs4bitGray => (1, 16.max((15 * bds + 1).min(256)) as u32),
        DitherType::Fs4bit => (0, 16),
        DitherType::Fs6bitGray => (1, 64.max((63 * bds + 1).min(256)) as u32),
        DitherType::Fs8bit => (0, 256),
        DitherType::Fs16bit => (0, 65_536),
        DitherType::Fsauto => {
            let mut graymode = match levels.channels {
                lightamer_iop_traits::OutputChannels::Rgb => 0,
                lightamer_iop_traits::OutputChannels::Gray => 1,
            };
            let mut out_levels = 65_536u32;
            match levels.precision {
                lightamer_iop_traits::OutputPrecision::Int8 => out_levels = 256,
                lightamer_iop_traits::OutputPrecision::Int10 => out_levels = 1024,
                lightamer_iop_traits::OutputPrecision::Int12 => out_levels = 4096,
                lightamer_iop_traits::OutputPrecision::Int16 => out_levels = 65_536,
                lightamer_iop_traits::OutputPrecision::Bw => out_levels = 2,
                lightamer_iop_traits::OutputPrecision::Int32
                | lightamer_iop_traits::OutputPrecision::Float => graymode = -1,
            }
            if preview_or_thumb {
                graymode = -1;
            }
            (graymode, out_levels)
        }
        DitherType::Random
        | DitherType::Poster2
        | DitherType::Poster3
        | DitherType::Poster4
        | DitherType::Poster5
        | DitherType::Poster6
        | DitherType::Poster7
        | DitherType::Poster8 => (-1, 65_536),
    }
}

/// `_process_random` (`dither.c:579-615`): per-pixel seeded TEA noise with
/// triangular PDF, scaled by `2^(damping/10)`. Rows run over `rayon`; the
/// seed is a pure function of `(row, col)`, so any thread count computes
/// bitwise-identical pixels.
fn process_random(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    in_stride: usize,
    out_stride: usize,
    damping: f32,
) {
    let dither = 2.0f32.powf(damping / 10.0);
    output
        .par_chunks_mut(out_stride)
        .take(height)
        .enumerate()
        .for_each(|(j, orow)| {
            let irow = &input[j * in_stride..j * in_stride + width * 4];
            for i in 0..width {
                let mut tea_state = [(j * width + i) as u32, 0];
                encrypt_tea(&mut tea_state);
                let dith = dither * tpdf(tea_state[0]);
                for c in 0..4 {
                    orow[i * 4 + c] = clip(irow[i * 4 + c] + dith);
                }
            }
        });
}

/// `_process_posterize` (`dither.c:617-650`): per-lane quantization to
/// `levels`, over `rayon` (pixels are independent).
fn process_posterize(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    in_stride: usize,
    out_stride: usize,
    levels: u32,
) {
    let f = levels as f32 - 1.0;
    let rf = 1.0 / f;
    output
        .par_chunks_mut(out_stride)
        .take(height)
        .enumerate()
        .for_each(|(j, orow)| {
            let irow = &input[j * in_stride..j * in_stride + width * 4];
            for i in 0..width {
                for c in 0..4 {
                    orow[i * 4 + c] = quantize(irow[i * 4 + c], f, rf);
                }
            }
        });
}

/// `_process_floyd_steinberg` (`dither.c:404-577`) at `fast_mode = FALSE`:
/// the slow arm, serial by construction (each pixel reads its neighbors'
/// diffused errors). Tight buffers only; the caller gathers/scatters.
#[expect(clippy::too_many_lines)] // one serial diffusion pass (top-row prep, bulk rows, final row); splitting would scatter the neighbor-offset state
fn process_floyd_steinberg(
    commit: &DitherCommit,
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    scale: f32,
) {
    const RIGHT_WT: f32 = 7.0 / 16.0;
    const DOWNRIGHT_WT: f32 = 1.0 / 16.0;
    const DOWN_WT: f32 = 5.0 / 16.0;
    const DOWNLEFT_WT: f32 = 3.0 / 16.0;
    let (graymode, levels) = dither_parameters(
        commit.dtype,
        commit.exporting,
        commit.preview_or_thumb,
        commit.levels,
        scale,
    );
    if graymode < 0 {
        for j in 0..width * height {
            for c in 0..4 {
                output[j * 4 + c] = clipnan(input[j * 4 + c]);
            }
        }
        return;
    }
    let graymode = graymode != 0;
    let f = levels as f32 - 1.0;
    let rf = 1.0 / f;
    let mut err = [0.0f32; 4];
    if width < 3 || height < 3 {
        for j in 0..width * height {
            for c in 0..4 {
                output[j * 4 + c] = clipnan(input[j * 4 + c]);
            }
            let (head, tail) = output.split_at_mut(j * 4);
            let _ = head;
            nearest_color(&mut tail[..4], &mut err, graymode, f, rf);
        }
        return;
    }
    // Offsets to neighboring pixels, in floats.
    let right = 4usize;
    let downleft = 4 * (width - 1);
    let down = 4 * width;
    let downright = 4 * (width + 1);
    // Prepare the top row before the diffusion starts.
    for j in 0..width {
        for c in 0..4 {
            output[j * 4 + c] = clipnan(input[j * 4 + c]);
        }
    }
    // The bulk: all rows except the last one.
    for j in 0..height - 1 {
        let row = j * width * 4;
        let inrow = j * width * 4;
        // Leftmost pixel: quantize, prepare down + downright, diffuse to
        // right/down/downright (no downleft past the edge).
        nearest_color(&mut output[row..row + 4], &mut err, graymode, f, rf);
        for c in 0..4 {
            output[row + down + c] = clipnan(input[inrow + down + c]);
            output[row + downright + c] = clipnan(input[inrow + downright + c]);
        }
        {
            let (head, tail) = output.split_at_mut(row + right);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, RIGHT_WT);
        }
        {
            let (head, tail) = output.split_at_mut(row + down);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, DOWN_WT);
        }
        {
            let (head, tail) = output.split_at_mut(row + downright);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, DOWNRIGHT_WT);
        }
        // Main part of the row.
        for i in 1..width - 1 {
            let pixel = row + i * 4;
            let inpix = inrow + i * 4;
            nearest_color(&mut output[pixel..pixel + 4], &mut err, graymode, f, rf);
            for c in 0..4 {
                output[pixel + downright + c] = clipnan(input[inpix + downright + c]);
            }
            {
                let (head, tail) = output.split_at_mut(pixel + right);
                let _ = head;
                diffuse_error(&mut tail[..4], &err, RIGHT_WT);
            }
            {
                let (head, tail) = output.split_at_mut(pixel + downleft);
                let _ = head;
                diffuse_error(&mut tail[..4], &err, DOWNLEFT_WT);
            }
            {
                let (head, tail) = output.split_at_mut(pixel + down);
                let _ = head;
                diffuse_error(&mut tail[..4], &err, DOWN_WT);
            }
            {
                let (head, tail) = output.split_at_mut(pixel + downright);
                let _ = head;
                diffuse_error(&mut tail[..4], &err, DOWNRIGHT_WT);
            }
        }
        // Last column: quantize, diffuse to downleft + down only.
        let pixel = row + (width - 1) * 4;
        nearest_color(&mut output[pixel..pixel + 4], &mut err, graymode, f, rf);
        {
            let (head, tail) = output.split_at_mut(pixel + downleft);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, DOWNLEFT_WT);
        }
        {
            let (head, tail) = output.split_at_mut(pixel + down);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, DOWN_WT);
        }
    }
    // Final row: spread right only, then quantize the last pixel bare.
    let row = (height - 1) * width * 4;
    for i in 0..width - 1 {
        let pixel = row + i * 4;
        nearest_color(&mut output[pixel..pixel + 4], &mut err, graymode, f, rf);
        {
            let (head, tail) = output.split_at_mut(pixel + right);
            let _ = head;
            diffuse_error(&mut tail[..4], &err, RIGHT_WT);
        }
    }
    let pixel = row + (width - 1) * 4;
    nearest_color(&mut output[pixel..pixel + 4], &mut err, graymode, f, rf);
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
            "dither needs equal shapes, got {}x{} in and {}x{} out",
            rin.width, rin.height, rout.width, rout.height
        )));
    }
    if rin.x != rout.x || rin.y != rout.y {
        return Err(PipeError::RoiMismatch(format!(
            "dither needs equal origins, got ({},{}) in and ({},{}) out",
            rin.x, rin.y, rout.x, rout.y
        )));
    }
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::UnsupportedFormat(format!(
            "dither needs 4 channels, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    let rows = usize::try_from(rout.height.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("dither height {} overflows", rout.height)))?;
    let width = usize::try_from(rout.width.max(0))
        .map_err(|_| PipeError::RoiMismatch(format!("dither width {} overflows", rout.width)))?;
    let row_len = width
        .checked_mul(4)
        .ok_or_else(|| PipeError::RoiMismatch("dither row overflows".to_owned()))?;
    let fits = |stride: usize, len: usize| -> bool {
        row_len <= stride && rows.checked_mul(stride).is_some_and(|need| need <= len)
    };
    if !fits(input.stride(), input.as_slice().len())
        || !fits(output.stride(), output.as_mut_slice().len())
    {
        return Err(PipeError::RoiMismatch(
            "dither tile overruns its planes".to_owned(),
        ));
    }
    Ok(ProcessDims { rows, width })
}

impl IopModule for DitherModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        _image: &lightamer_iop_traits::ImageInfo,
        state: &mut PipeState,
        kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        let dtype = match get_opt_enum(params, "dither_type")? {
            None => DitherType::Fsauto,
            Some(name) => DitherType::from_name(&name).ok_or_else(|| {
                PipeError::InvalidParams(format!("dither 'dither_type' unknown: {name}"))
            })?,
        };
        let damping = if params.get("damping").is_some() {
            get_float(params, "damping")?
        } else {
            -100.0
        };
        if !(-200.0..=0.0).contains(&damping) {
            return Err(PipeError::InvalidParams(format!(
                "dither 'damping' wants -200.0..=0.0, found {damping}"
            )));
        }
        Ok(Arc::new(DitherCommit {
            dtype,
            damping: damping as f32,
            exporting: kind == PipeKind::Export,
            preview_or_thumb: matches!(kind, PipeKind::Preview | PipeKind::Thumbnail),
            levels: state.output_levels,
        }))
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
        let Some(commit) = data.downcast_ref::<DitherCommit>() else {
            return Err(PipeError::Backend(
                "dither opened a foreign commit".to_owned(),
            ));
        };
        let dims = process_dims(input, output, rin, rout)?;
        let in_stride = input.stride();
        let out_stride = output.stride();
        // `process` (`dither.c:653-676`): random, posterize, else
        // Floyd-Steinberg (serial, so through tight scratch).
        if commit.dtype == DitherType::Random {
            process_random(
                input.as_slice(),
                output.as_mut_slice(),
                dims.width,
                dims.rows,
                in_stride,
                out_stride,
                commit.damping,
            );
            return Ok(());
        }
        if commit.dtype.is_posterize() {
            process_posterize(
                input.as_slice(),
                output.as_mut_slice(),
                dims.width,
                dims.rows,
                in_stride,
                out_stride,
                commit.dtype.posterize_levels(),
            );
            return Ok(());
        }
        let row_len = dims.width * 4;
        let tight_in = if in_stride == row_len {
            input.as_slice()[..dims.rows * row_len].to_vec()
        } else {
            let src = input.as_slice();
            let mut tight = Vec::with_capacity(dims.rows * row_len);
            for r in 0..dims.rows {
                tight.extend_from_slice(&src[r * in_stride..r * in_stride + row_len]);
            }
            tight
        };
        let mut tight_out = vec![0.0f32; dims.rows * row_len];
        process_floyd_steinberg(
            commit,
            &tight_in,
            &mut tight_out,
            dims.width,
            dims.rows,
            rin.scale,
        );
        let dst = output.as_mut_slice();
        if out_stride == row_len {
            dst[..dims.rows * row_len].copy_from_slice(&tight_out);
        } else {
            for r in 0..dims.rows {
                dst[r * out_stride..r * out_stride + row_len]
                    .copy_from_slice(&tight_out[r * row_len..(r + 1) * row_len]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_possible_wrap, clippy::cast_precision_loss)]
    use super::{DESC, DitherModule, DitherType, dither_parameters};
    use lightamer_iop_traits::{
        ColorSpace, ImageInfo, IopModule, ModuleFlags, OutputChannels, OutputLevels,
        OutputPrecision, PipeKind, PipeState, Plane, PlaneMut, Roi,
    };
    use serde_json::{Map, Value, json};

    fn image() -> ImageInfo {
        ImageInfo::new(16, 16, ColorSpace::Rgb)
    }

    fn commit_of(
        params: &Map<String, Value>,
        kind: PipeKind,
        levels: OutputLevels,
    ) -> Result<lightamer_iop_traits::CommitData, lightamer_iop_traits::PipeError> {
        let image = image();
        let mut state = PipeState::from_image(&image);
        state.output_levels = levels;
        DitherModule.commit(params, &image, &mut state, kind)
    }

    fn levels8() -> OutputLevels {
        OutputLevels {
            channels: OutputChannels::Rgb,
            precision: OutputPrecision::Int8,
        }
    }

    fn run(
        params: &Map<String, Value>,
        kind: PipeKind,
        levels: OutputLevels,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Vec<f32> {
        let data = commit_of(params, kind, levels).expect("commit");
        let roi = Roi::new(0, 0, width as i32, height as i32, 1.0);
        let stride = width as usize * 4;
        let mut output = vec![f32::NAN; stride * height as usize];
        let plane = Plane::from_slice(input, width, height, stride).expect("in");
        let mut out_plane = PlaneMut::from_slice(&mut output, width, height, stride).expect("out");
        let image = image();
        let mut state = PipeState::from_image(&image);
        DitherModule
            .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
            .expect("process");
        output
    }

    fn dtype_params(name: &str) -> Map<String, Value> {
        json!({"dither_type": {"type": "enum", "value": name}})
            .as_object()
            .expect("obj")
            .clone()
    }

    #[test]
    fn descriptor_carries_group_blend_and_order() {
        assert_eq!(DESC.id, "dither");
        assert_eq!(
            DESC.group,
            Some(lightamer_iop_traits::ModuleGroup::Correction)
        );
        assert_eq!(DESC.order.raw.priority.to_bits(), 75.0f32.to_bits());
        assert_eq!(DESC.order.raw.tie, 93);
        let flags = DESC.flags.expect("flags");
        assert!(flags.contains(ModuleFlags::BLEND));
        assert!(!flags.contains(ModuleFlags::TILING));
        let spaces = DESC.colorspaces.expect("spaces");
        assert_eq!(
            (spaces.input, spaces.output),
            (ColorSpace::Rgb, ColorSpace::Rgb)
        );
    }

    #[test]
    fn type_names_roundtrip_and_default_is_fsauto() {
        assert_eq!(DitherType::default(), DitherType::Fsauto);
        for dtype in [
            DitherType::Random,
            DitherType::Fs1bit,
            DitherType::Fs1bitColor,
            DitherType::Fs2bitGray,
            DitherType::Fs2bit,
            DitherType::Fs4bitGray,
            DitherType::Fs4bit,
            DitherType::Fs6bitGray,
            DitherType::Fs8bit,
            DitherType::Fs16bit,
            DitherType::Fsauto,
            DitherType::Poster2,
            DitherType::Poster3,
            DitherType::Poster4,
            DitherType::Poster5,
            DitherType::Poster6,
            DitherType::Poster7,
            DitherType::Poster8,
        ] {
            assert_eq!(DitherType::from_name(dtype.name()), Some(dtype));
        }
        assert_eq!(DitherType::from_name("fs32bit"), None);
        let data = commit_of(&Map::new(), PipeKind::Full, levels8()).expect("commit");
        assert_eq!(
            data.downcast_ref::<super::DitherCommit>()
                .expect("type")
                .dtype,
            DitherType::Fsauto
        );
    }

    #[test]
    fn damping_validates_range_and_shape() {
        let good = json!({"damping": {"type": "float", "value": -40.0}});
        assert!(commit_of(good.as_object().expect("obj"), PipeKind::Full, levels8()).is_ok());
        for bad in [-200.5, 0.5, f64::NAN, f64::INFINITY] {
            let params = json!({"damping": {"type": "float", "value": bad}});
            assert!(
                commit_of(params.as_object().expect("obj"), PipeKind::Full, levels8()).is_err()
            );
        }
        let bad = json!({"damping": {"type": "int", "value": -100}});
        assert!(commit_of(bad.as_object().expect("obj"), PipeKind::Full, levels8()).is_err());
        let bad = json!({"dither_type": {"type": "enum", "value": "fs32bit"}});
        assert!(commit_of(bad.as_object().expect("obj"), PipeKind::Full, levels8()).is_err());
        let bad = json!({"dither_type": {"type": "text", "value": "random"}});
        assert!(commit_of(bad.as_object().expect("obj"), PipeKind::Full, levels8()).is_err());
    }

    #[test]
    fn random_is_deterministic_across_runs_and_thread_counts() {
        let input: Vec<f32> = (0..32 * 24 * 4).map(|i| (i % 251) as f32 / 251.0).collect();
        let params = json!({
            "dither_type": {"type": "enum", "value": "random"},
            "damping": {"type": "float", "value": -40.0},
        });
        let params = params.as_object().expect("obj").clone();
        let run_in = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .expect("pool");
            pool.install(|| run(&params, PipeKind::Full, levels8(), &input, 32, 24))
        };
        let one = run_in(1);
        let many = run_in(8);
        let again = run(&params, PipeKind::Full, levels8(), &input, 32, 24);
        assert_eq!(one.len(), many.len());
        for ((a, b), c) in one.iter().zip(many.iter()).zip(again.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }
        // Damping 0 dithers audibly away from the input; deep damping hides it.
        let loud = json!({
            "dither_type": {"type": "enum", "value": "random"},
            "damping": {"type": "float", "value": 0.0},
        });
        let loud = run(
            loud.as_object().expect("obj"),
            PipeKind::Full,
            levels8(),
            &input,
            32,
            24,
        );
        assert_ne!(&loud[..16], &input[..16]);
    }

    #[test]
    fn posterize_quantizes_to_its_levels() {
        let input: Vec<f32> = (0..8 * 8 * 4).map(|i| (i % 97) as f32 / 97.0).collect();
        let out = run(
            &dtype_params("poster2"),
            PipeKind::Full,
            levels8(),
            &input,
            8,
            8,
        );
        for v in &out {
            assert!(*v == 0.0 || *v == 1.0, "poster2 out of {{0, 1}}: {v}");
        }
        let out = run(
            &dtype_params("poster4"),
            PipeKind::Full,
            levels8(),
            &input,
            8,
            8,
        );
        for v in &out {
            let step = (v * 3.0).round() / 3.0;
            assert!((v - step).abs() < 1e-6, "poster4 off lattice: {v}");
        }
    }

    #[test]
    fn fsauto_follows_levels_and_pipe_kind() {
        // (graymode, levels) at unit scale, export pipe.
        let probe = |channels, precision| {
            dither_parameters(
                DitherType::Fsauto,
                true,
                false,
                OutputLevels {
                    channels,
                    precision,
                },
                1.0,
            )
        };
        assert_eq!(probe(OutputChannels::Rgb, OutputPrecision::Int8), (0, 256));
        assert_eq!(probe(OutputChannels::Gray, OutputPrecision::Int8), (1, 256));
        assert_eq!(
            probe(OutputChannels::Rgb, OutputPrecision::Int16),
            (0, 65_536)
        );
        assert_eq!(
            probe(OutputChannels::Rgb, OutputPrecision::Int10),
            (0, 1024)
        );
        assert_eq!(
            probe(OutputChannels::Rgb, OutputPrecision::Int12),
            (0, 4096)
        );
        assert_eq!(probe(OutputChannels::Rgb, OutputPrecision::Bw), (0, 2));
        assert_eq!(
            dither_parameters(
                DitherType::Fsauto,
                true,
                false,
                OutputLevels {
                    channels: OutputChannels::Rgb,
                    precision: OutputPrecision::Float,
                },
                1.0
            )
            .0,
            -1
        );
        assert_eq!(
            dither_parameters(
                DitherType::Fsauto,
                true,
                false,
                OutputLevels {
                    channels: OutputChannels::Rgb,
                    precision: OutputPrecision::Int32,
                },
                1.0
            )
            .0,
            -1
        );
        // Preview and thumbnail pass through untouched (clipnan only).
        assert_eq!(
            dither_parameters(DitherType::Fsauto, true, true, levels8(), 1.0).0,
            -1
        );
        // Fixed modes ignore levels; bds widens the 1-bit legs off-export.
        assert_eq!(
            dither_parameters(DitherType::Fs1bit, true, false, levels8(), 1.0),
            (1, 2)
        );
        assert_eq!(
            dither_parameters(DitherType::Fs1bit, false, false, levels8(), 0.5),
            (1, 5)
        );
        assert_eq!(
            dither_parameters(DitherType::Fs8bit, false, false, levels8(), 0.5),
            (0, 256)
        );
    }

    #[test]
    fn fs_tiny_images_quantize_without_diffusion() {
        // 2x2 takes the small-image arm (no neighbor writes past the edge).
        let input = vec![0.3f32; 2 * 2 * 4];
        let out = run(
            &dtype_params("fs8bit"),
            PipeKind::Export,
            levels8(),
            &input,
            2,
            2,
        );
        let step = (0.3f32 * 255.0 - 0.5).ceil() / 255.0;
        for v in &out {
            assert_eq!(v.to_bits(), step.to_bits());
        }
        // Grayscale collapses all four lanes to one value.
        let input: Vec<f32> = vec![0.1, 0.5, 0.9, 0.7];
        let out = run(
            &dtype_params("fs4bit_gray"),
            PipeKind::Export,
            levels8(),
            &input,
            1,
            1,
        );
        assert_eq!(out[0].to_bits(), out[1].to_bits());
        assert_eq!(out[1].to_bits(), out[2].to_bits());
        assert_eq!(out[2].to_bits(), out[3].to_bits());
    }

    #[test]
    fn fs_passthrough_clips_nans_and_clamps() {
        // Float levels pass through with clipnan only (NaN -> 0.5).
        let float_levels = OutputLevels {
            channels: OutputChannels::Rgb,
            precision: OutputPrecision::Float,
        };
        let input = vec![f32::NAN, -1.0, 2.0, 0.25];
        let out = run(
            &dtype_params("fsauto"),
            PipeKind::Export,
            float_levels,
            &input,
            1,
            1,
        );
        assert_eq!(out, vec![0.5, 0.0, 1.0, 0.25]);
    }
}
