// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/ashift.c @ 0217b5f1d5
// (Copyright (C) 2013-2026 darktable developers).
// Modified for Lightamer: 2026-12-06 transcribed to Rust (the manual path:
// params, commit, roi pair, distort pair, and the CPU process; the LSD/NMS
// solver, automatic cropping/line fitting, `distort_mask`, legacy params,
// OpenCL, and the GUI are not transcribed).
//! `ashift`: rotate and correct perspective (manual controls only).
//!
//! Upstream anchors (`src/iop/ashift.c` @ `0217b5f1d5`): range constants
//! `:54-59`, `DEFAULT_F_LENGTH` `:87`, enums `:161-253`, params `:272-291`,
//! commit data `:431-444`, `_mat3mulv_fma` `:652-662`, `_homography`
//! `:806-1032`, `_isneutral` `:1037-1051`, the distort pair `:1054-1127`,
//! `modify_roi_out` `:1194-1262`, `modify_roi_in` `:1265-1337`, `process`
//! `:3491-3623`, `commit_params` `:5668-5706`, `init/cleanup_pipe` `:5708-5722`,
//! `reload_defaults` `:5737-5770`. Helpers: `mat3mulv`/`mat3mul`/`deg2radf`
//! (`src/common/math.h`), `mat3inv` (`src/common/matrices.c:53-88`).
//!
//! Documented deviations: (1) upstream disables the piece when the homography
//! shrinks the output below 4 pixels (`:1249-1262`); this pipeline has no
//! enabled bit, so the commit seals `bypass` and the module behaves like the
//! skipped piece (roi_out echoes its input, roi_in echoes its output, the
//! distort pair is a no-op, process copies). (2) `process` has no hook
//! context, so the commit seals `buf_in` (the decoded frame) and
//! `buf_out = roi_out(buf_in)`; this is exact while no earlier node changes
//! the frame, which holds for the product chain (`lens` has identity roi, and
//! `flip`/`crop` come after ashift). (3) `commit_params`' focus shortcut
//! always takes the main arm (there is no focus concept here).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::doc_markdown,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines,
    clippy::needless_range_loop
)]
// Every site mirrors a C assignment: float/int mixes truncate toward zero,
// buffer subscripts mirror the C offsets (the region gate proves them
// in-bounds), and the terse matrix names mirror the C locals.

use std::sync::Arc;

use rayon::prelude::*;

use lightamer_iop_traits::{
    ColorRequirement, ColorSpace, CommitData, HistoryKeys, ImageDefaults, ImageInfo, IopModule,
    ModuleDesc, ModuleFlags, ModuleGroup, OrderKey, OrderKeys, ParamField, ParamType, ParamsDesc,
    PipeError, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule, get_float, get_int,
};
use lightamer_raster::interpolation::{InterpolatorKind, compute_pixel4c};
use serde_json::{Map, Value};

/// Focal length assumed when EXIF carries none (`DEFAULT_F_LENGTH`, `:87`).
pub const DEFAULT_F_LENGTH: f32 = 28.0;

/// Warp resampling filter: bicubic, like upstream's `USERPREF_WARP`
/// fallback (`DEFAULT_WARP = BICUBIC`; same choice as `lens::WARP_INTERP`).
pub const WARP_INTERP: InterpolatorKind = InterpolatorKind::Bicubic;

/// Neutral-value threshold (`_isneutral`, `:1040`).
const NEUTRAL_EPS: f32 = 1.0e-4;

/// Minimum output width/height before the module bypasses (`:1249`).
const MIN_ROI_EDGE: i32 = 4;

/// Settings: the eight adjustment scalars, the mode code, and the crop box
/// (`ashift.c:272-291`; UI-only cells are not listed).
static FIELDS: &[ParamField] = &[
    ParamField {
        name: "rotation",
        ty: ParamType::Float,
    },
    ParamField {
        name: "lensshift_v",
        ty: ParamType::Float,
    },
    ParamField {
        name: "lensshift_h",
        ty: ParamType::Float,
    },
    ParamField {
        name: "shear",
        ty: ParamType::Float,
    },
    ParamField {
        name: "f_length",
        ty: ParamType::Float,
    },
    ParamField {
        name: "crop_factor",
        ty: ParamType::Float,
    },
    ParamField {
        name: "orthocorr",
        ty: ParamType::Float,
    },
    ParamField {
        name: "aspect",
        ty: ParamType::Float,
    },
    ParamField {
        name: "mode",
        ty: ParamType::Int,
    },
    ParamField {
        name: "cl",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cr",
        ty: ParamType::Float,
    },
    ParamField {
        name: "ct",
        ty: ParamType::Float,
    },
    ParamField {
        name: "cb",
        ty: ParamType::Float,
    },
];

/// Module descriptor: correction group, upstream orders, RGB on both sides,
/// single-instance (upstream `ONE_INSTANCE`).
pub static DESC: ModuleDesc = ModuleDesc {
    id: "ashift",
    display_key: None,
    group: Some(ModuleGroup::Correction),
    order: OrderKeys {
        raw: OrderKey {
            priority: 15.0,
            tie: 17,
        },
        jpg: OrderKey {
            priority: 28.0,
            tie: 18,
        },
    },
    params: ParamsDesc {
        fields: Some(FIELDS),
    },
    flags: Some(
        ModuleFlags::TILING
            .union(ModuleFlags::TILING_FULL_ROI)
            .union(ModuleFlags::DISTORT),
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
    Arc::new(AshiftModule)
}

/// The ashift module: stateless, everything seals into the commit.
#[derive(Debug, Default)]
pub struct AshiftModule;

/// Sealed commit product: the resolved `dt_iop_ashift_data_t` cells plus the
/// full-frame anchors `process` cannot read from the hook context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AshiftCommit {
    /// Rotation in degrees.
    pub rotation: f32,
    /// Vertical lens shift.
    pub lensshift_v: f32,
    /// Horizontal lens shift.
    pub lensshift_h: f32,
    /// Shear.
    pub shear: f32,
    /// Resolved focal length (`f_length_kb`).
    pub f_length_kb: f32,
    /// Resolved lens dependence.
    pub orthocorr: f32,
    /// Resolved aspect.
    pub aspect: f32,
    /// Crop-box left.
    pub cl: f32,
    /// Crop-box right.
    pub cr: f32,
    /// Crop-box top.
    pub ct: f32,
    /// Crop-box bottom.
    pub cb: f32,
    /// This node's full-frame input anchor (sealed `piece->buf_in`).
    pub buf_in: Roi,
    /// Computed full-frame output anchor (sealed `piece->buf_out`).
    pub buf_out: Roi,
    /// The insane-data branch cleared `piece->enabled`; a skipped piece.
    pub bypass: bool,
}

/// `deg2radf` (`src/common/math.h:842-845`): same float order.
fn deg2radf(deg: f32) -> f32 {
    deg * std::f32::consts::PI / 180.0
}

/// glib `CLAMP` (`x > high ? high : (x < low ? low : x)`): NaN passes
/// through, unlike `f32::clamp`.
fn clamp(value: f32, low: f32, high: f32) -> f32 {
    if value > high {
        high
    } else if value < low {
        low
    } else {
        value
    }
}

/// glib `CLAMP` on ints, same ternary shape (`high` wins over `low`).
fn clamp_i(value: i32, low: i32, high: i32) -> i32 {
    if value > high {
        high
    } else if value < low {
        low
    } else {
        value
    }
}

/// `feqf` (`src/common/math.h:130-135`).
fn feqf(v1: f32, v2: f32, eps: f32) -> bool {
    (v1 - v2).abs() < eps
}

/// `mat3mulv` (`math.h:244-257`): dest = mat * v, plain multiply-add.
#[allow(clippy::needless_range_loop)] // The index order mirrors the C loops.
fn mat3mulv(dest: &mut [f32; 3], mat: &[f32; 9], v: &[f32; 3]) {
    for k in 0..3 {
        let mut x = 0.0f32;
        for i in 0..3 {
            x += mat[3 * k + i] * v[i];
        }
        dest[k] = x;
    }
}

/// `mat3mul` (`math.h:258-277`): dest = m1 * m2, plain multiply-add.
fn mat3mul(dest: &mut [f32; 9], m1: &[f32; 9], m2: &[f32; 9]) {
    for k in 0..3 {
        for i in 0..3 {
            let mut x = 0.0f32;
            for j in 0..3 {
                x += m1[3 * k + j] * m2[3 * j + i];
            }
            dest[3 * k + i] = x;
        }
    }
}

/// `_mat3mulv_fma` (`ashift.c:652-662`): dest = mat * v with `fmaf`
/// accumulation, the `process` matrix product.
fn mat3mulv_fma(dest: &mut [f32; 3], mat: &[f32; 9], v: &[f32; 3]) {
    for i in 0..3 {
        dest[i] = 0.0f32;
        for j in 0..3 {
            dest[i] = mat[3 * i + j].mul_add(v[j], dest[i]);
        }
    }
}

/// `mat3inv` (`src/common/matrices.c:53-88`): cofactor inverse, `None` when
/// `|det| < 1e-7`. `1.0` is a double literal upstream, so the reciprocal
/// rounds once from the double quotient.
fn mat3inv(src: &[f32; 9]) -> Option<[f32; 9]> {
    let a = |y: usize, x: usize| src[(y - 1) * 3 + (x - 1)];
    let det = a(1, 1) * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3))
        - a(2, 1) * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3))
        + a(3, 1) * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3));
    if det.abs() < 1e-7f32 {
        return None;
    }
    let inv_det = (1.0f64 / f64::from(det)) as f32;
    let mut dst = [0.0f32; 9];
    let mut b = |y: usize, x: usize, value: f32| dst[(y - 1) * 3 + (x - 1)] = value;
    b(1, 1, inv_det * (a(3, 3) * a(2, 2) - a(3, 2) * a(2, 3)));
    b(1, 2, -inv_det * (a(3, 3) * a(1, 2) - a(3, 2) * a(1, 3)));
    b(1, 3, inv_det * (a(2, 3) * a(1, 2) - a(2, 2) * a(1, 3)));
    b(2, 1, -inv_det * (a(3, 3) * a(2, 1) - a(3, 1) * a(2, 3)));
    b(2, 2, inv_det * (a(3, 3) * a(1, 1) - a(3, 1) * a(1, 3)));
    b(2, 3, -inv_det * (a(2, 3) * a(1, 1) - a(2, 1) * a(1, 3)));
    b(3, 1, inv_det * (a(3, 2) * a(2, 1) - a(3, 1) * a(2, 2)));
    b(3, 2, -inv_det * (a(3, 2) * a(1, 1) - a(3, 1) * a(1, 2)));
    b(3, 3, inv_det * (a(2, 2) * a(1, 1) - a(2, 1) * a(1, 2)));
    Some(dst)
}

/// The two corner indices of one axis. Upstream steps `0 .. n` by `n-1`,
/// which never terminates for `n == 1`; a single endpoint is the sane
/// reading and the callers only reach `n >= 4`.
fn corners(extent: i32) -> [i32; 2] {
    if extent > 1 { [0, extent - 1] } else { [0, 0] }
}

/// `_homography` (`ashift.c:806-1032`): the ten-step matrix product, row
/// major. `inverted` selects `mat3inv` on the result (identity on a
/// determinant below `1e-7`).
///
/// The angle's sine/cosine are computed in f64 and narrowed: the oracle TU's
/// adjacent `cosf`/`sinf` pair is fused by clang into `__sincosf_stret`,
/// whose cosine is the correctly rounded value, while a debug-build libm
/// `cosf` differs by one ulp. The bitwise gate pins this choice.
#[must_use]
#[allow(clippy::too_many_arguments)] // Mirrors the C `_homography` signature.
pub fn homography(
    angle: f32,
    shift_v: f32,
    shift_h: f32,
    shear: f32,
    f_length_kb: f32,
    orthocorr: f32,
    aspect: f32,
    width: i32,
    height: i32,
    inverted: bool,
) -> [f32; 9] {
    let u = width as f32;
    let v = height as f32;

    let phi = deg2radf(angle);
    // The oracle TU compiles the adjacent cosf/sinf pair into one
    // `__sincosf_stret` call (clang -O2); its cos is the correctly rounded
    // f64 value, not debug-build libm `cosf`. Compute in f64 and narrow.
    let cosi = f64::from(phi).cos() as f32;
    let sini = f64::from(phi).sin() as f32;
    let ascale = aspect.sqrt();

    let f_global = f_length_kb;
    let horifac = 1.0f32 - orthocorr / 100.0f32;
    let exppa_v = shift_v.exp();
    let fdb_v = f_global / (14.4f32 + (v / u - 1.0f32) * 7.2f32);
    let rad_v = fdb_v * (exppa_v - 1.0f32) / (exppa_v + 1.0f32);
    let alpha_v = clamp(rad_v.atan(), -1.5f32, 1.5f32);
    let rt_v = (0.5f32 * alpha_v).sin();
    let r_v = (2.0f32 * (horifac - 1.0f32) * rt_v * rt_v + 1.0f32).max(0.1f32);

    let vertifac = 1.0f32 - orthocorr / 100.0f32;
    let exppa_h = shift_h.exp();
    let fdb_h = f_global / (14.4f32 + (u / v - 1.0f32) * 7.2f32);
    let rad_h = fdb_h * (exppa_h - 1.0f32) / (exppa_h + 1.0f32);
    let alpha_h = clamp(rad_h.atan(), -1.5f32, 1.5f32);
    let rt_h = (0.5f32 * alpha_h).sin();
    let r_h = (2.0f32 * (vertifac - 1.0f32) * rt_h * rt_h + 1.0f32).max(0.1f32);

    let mut mwork;
    let mut minput;
    let mut moutput = [0.0f32; 9];

    // Step 1: flip x and y coordinates.
    minput = [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

    // Step 2: rotation of the image around its center.
    mwork = [
        cosi,
        -sini,
        -0.5f32 * v * cosi + 0.5f32 * u * sini + 0.5f32 * v,
        sini,
        cosi,
        -0.5f32 * v * sini - 0.5f32 * u * cosi + 0.5f32 * u,
        0.0,
        0.0,
        1.0,
    ];
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 3: apply shearing.
    mwork = [1.0, shear, 0.0, shear, 1.0, 0.0, 0.0, 0.0, 1.0];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 4: apply the vertical lens shift effect.
    mwork = [
        exppa_v,
        0.0,
        0.0,
        0.5f32 * ((exppa_v - 1.0f32) * u) / v,
        2.0f32 * exppa_v / (exppa_v + 1.0f32),
        -0.5f32 * ((exppa_v - 1.0f32) * u) / (exppa_v + 1.0f32),
        (exppa_v - 1.0f32) / v,
        0.0,
        1.0,
    ];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 5: horizontal compression.
    mwork = [
        1.0,
        0.0,
        0.0,
        0.0,
        r_v,
        0.5f32 * u * (1.0f32 - r_v),
        0.0,
        0.0,
        1.0,
    ];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 6: flip x and y back again.
    mwork = [0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 7: horizontal lens shift (now in (x : y : 1)).
    mwork = [
        exppa_h,
        0.0,
        0.0,
        0.5f32 * ((exppa_h - 1.0f32) * v) / u,
        2.0f32 * exppa_h / (exppa_h + 1.0f32),
        -0.5f32 * ((exppa_h - 1.0f32) * v) / (exppa_h + 1.0f32),
        (exppa_h - 1.0f32) / u,
        0.0,
        1.0,
    ];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 8: vertical compression.
    mwork = [
        1.0,
        0.0,
        0.0,
        0.0,
        r_h,
        0.5f32 * v * (1.0f32 - r_h),
        0.0,
        0.0,
        1.0,
    ];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 9: apply aspect ratio scaling.
    mwork = [ascale, 0.0, 0.0, 0.0, 1.0 / ascale, 0.0, 0.0, 0.0, 1.0];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    // Step 10: shift so no negative output coordinate occurs.
    let mut umin = f32::MAX;
    let mut vmin = f32::MAX;
    for y in corners(height) {
        for x in corners(width) {
            let pi = [x as f32, y as f32, 1.0f32];
            let mut po = [0.0f32; 3];
            mat3mulv(&mut po, &moutput, &pi);
            let px = po[0] / po[2];
            let py = po[1] / po[2];
            // glib MIN ternaries, not `f32::min` (NaN differs).
            umin = if umin < px { umin } else { px };
            vmin = if vmin < py { vmin } else { py };
        }
    }
    mwork = [1.0, 0.0, -umin, 0.0, 1.0, -vmin, 0.0, 0.0, 1.0];
    core::mem::swap(&mut minput, &mut moutput);
    mat3mul(&mut moutput, &mwork, &minput);

    if inverted {
        mat3inv(&moutput).unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0])
    } else {
        moutput
    }
}

/// `_isneutral` (`ashift.c:1037-1051`).
fn is_neutral(c: &AshiftCommit) -> bool {
    feqf(c.rotation, 0.0, NEUTRAL_EPS)
        && feqf(c.lensshift_v, 0.0, NEUTRAL_EPS)
        && feqf(c.lensshift_h, 0.0, NEUTRAL_EPS)
        && feqf(c.shear, 0.0, NEUTRAL_EPS)
        && feqf(c.aspect, 1.0, NEUTRAL_EPS)
        && feqf(c.cl, 0.0, NEUTRAL_EPS)
        && feqf(c.cr, 1.0, NEUTRAL_EPS)
        && feqf(c.ct, 0.0, NEUTRAL_EPS)
        && feqf(c.cb, 1.0, NEUTRAL_EPS)
}

/// The resolved `(angle, v, h, shear, f_length_kb, orthocorr, aspect)` tuple
/// every homography site reads.
fn matrix_args(c: &AshiftCommit) -> (f32, f32, f32, f32, f32, f32, f32) {
    (
        c.rotation,
        c.lensshift_v,
        c.lensshift_h,
        c.shear,
        c.f_length_kb,
        c.orthocorr,
        c.aspect,
    )
}

/// Resolves the crop box (`commit_params` `:5687-5705`): any NaN edge falls
/// back to the full frame.
#[must_use]
pub fn resolve_crop_box(cl: f32, cr: f32, ct: f32, cb: f32) -> (f32, f32, f32, f32) {
    if cl.is_nan() || cr.is_nan() || ct.is_nan() || cb.is_nan() {
        (0.0, 1.0, 0.0, 1.0)
    } else {
        (cl, cr, ct, cb)
    }
}

/// `modify_roi_out` (`ashift.c:1194-1262`): the warped bounding box scaled by
/// the crop box. The second value is the upstream `width < 4 || height < 4`
/// bypass signal.
fn compute_roi_out(c: &AshiftCommit, rin: Roi) -> (Roi, bool) {
    if is_neutral(c) {
        return (rin, false);
    }
    let (angle, sv, sh, shear, fk, ortho, aspect) = matrix_args(c);
    // Upstream builds the homography from `piece->buf_in`, not from the
    // region argument (`:1206-1212`); the sealed anchor is that buffer.
    let h = homography(
        angle,
        sv,
        sh,
        shear,
        fk,
        ortho,
        aspect,
        c.buf_in.width,
        c.buf_in.height,
        false,
    );
    let mut xm = f32::MAX;
    let mut x_max = -f32::MAX;
    let mut ym = f32::MAX;
    let mut y_max = -f32::MAX;
    for y in corners(rin.height) {
        for x in corners(rin.width) {
            let mut pin = [(rin.x + x) as f32, (rin.y + y) as f32, 1.0f32];
            pin[0] /= rin.scale;
            pin[1] /= rin.scale;
            let mut pout = [0.0f32; 3];
            mat3mulv(&mut pout, &h, &pin);
            pout[0] /= pout[2];
            pout[1] /= pout[2];
            pout[0] *= rin.scale;
            pout[1] *= rin.scale;
            xm = if xm < pout[0] { xm } else { pout[0] };
            x_max = if x_max > pout[0] { x_max } else { pout[0] };
            ym = if ym < pout[1] { ym } else { pout[1] };
            y_max = if y_max > pout[1] { y_max } else { pout[1] };
        }
    }
    let width = ((x_max - xm + 1.0f32) * (c.cr - c.cl)).floor();
    let height = ((y_max - ym + 1.0f32) * (c.cb - c.ct)).floor();
    if width < MIN_ROI_EDGE as f32 || height < MIN_ROI_EDGE as f32 {
        return (rin, true);
    }
    (Roi::new(rin.x, rin.y, width as i32, height as i32, rin.scale), false)
}

/// `modify_roi_in` (`ashift.c:1265-1337`): the inverse-warped box of the
/// output region plus the two warp-filter widths, clamped to the frame.
fn compute_roi_in(c: &AshiftCommit, buf_in: Roi, buf_out: Roi, rout: Roi) -> Roi {
    if is_neutral(c) {
        return rout;
    }
    let (angle, sv, sh, shear, fk, ortho, aspect) = matrix_args(c);
    let ih = homography(angle, sv, sh, shear, fk, ortho, aspect, buf_in.width, buf_in.height, true);

    let orig_w = rout.scale * buf_in.width as f32;
    let orig_h = rout.scale * buf_in.height as f32;

    let fullwidth = buf_out.width as f32 / (c.cr - c.cl);
    let fullheight = buf_out.height as f32 / (c.cb - c.ct);
    let cx = rout.scale * fullwidth * c.cl;
    let cy = rout.scale * fullheight * c.ct;

    let mut xm = f32::MAX;
    let mut x_max = -f32::MAX;
    let mut ym = f32::MAX;
    let mut y_max = -f32::MAX;
    for y in corners(rout.height) {
        for x in corners(rout.width) {
            let mut pout = [rout.x as f32 + x as f32 + cx, rout.y as f32 + y as f32 + cy, 1.0f32];
            pout[0] /= rout.scale;
            pout[1] /= rout.scale;
            let mut pin = [0.0f32; 3];
            mat3mulv(&mut pin, &ih, &pout);
            pin[0] /= pin[2];
            pin[1] /= pin[2];
            pin[0] *= rout.scale;
            pin[1] *= rout.scale;
            xm = if xm < pin[0] { xm } else { pin[0] };
            x_max = if x_max > pin[0] { x_max } else { pin[0] };
            ym = if ym < pin[1] { ym } else { pin[1] };
            y_max = if y_max > pin[1] { y_max } else { pin[1] };
        }
    }

    let iw1 = WARP_INTERP.half_width() as f32;
    let iw2 = 2.0f32 * iw1;
    // Float-to-int assignment truncates toward zero, like the C casts.
    let mut x = (xm - iw1) as i32;
    let mut y = (ym - iw1) as i32;
    let mut width = (x_max + iw2 - xm + 1.0f32) as i32;
    let mut height = (y_max + iw2 - ym + 1.0f32) as i32;

    // Sanity check (`CLAMP`; the width/height high bounds are already ints).
    x = clamp_i(x, 0, orig_w.floor() as i32);
    y = clamp_i(y, 0, orig_h.floor() as i32);
    width = clamp_i(width, 4, orig_w.floor() as i32 - x);
    height = clamp_i(height, 4, orig_h.floor() as i32 - y);
    Roi::new(x, y, width, height, rout.scale)
}

/// `distort_transform` / `distort_backtransform` (`:1054-1127`): the
/// homography over xy pairs. `reverse` selects the inverted matrix and the
/// offset-add arm; the offset never carries the roi scale here (unlike
/// `roi_in` and `process`).
fn distort(c: &AshiftCommit, ctx: RoiCtx, pts: &mut [f32], reverse: bool) -> bool {
    if c.bypass || is_neutral(c) {
        return true;
    }
    let (angle, sv, sh, shear, fk, ortho, aspect) = matrix_args(c);
    let h = homography(
        angle,
        sv,
        sh,
        shear,
        fk,
        ortho,
        aspect,
        ctx.buf_in.width,
        ctx.buf_in.height,
        reverse,
    );
    let fullwidth = ctx.buf_out.width as f32 / (c.cr - c.cl);
    let fullheight = ctx.buf_out.height as f32 / (c.cb - c.ct);
    let cx = fullwidth * c.cl;
    let cy = fullheight * c.ct;
    for pair in pts.as_chunks_mut::<2>().0 {
        let pi = if reverse {
            [pair[0] + cx, pair[1] + cy, 1.0f32]
        } else {
            [pair[0], pair[1], 1.0f32]
        };
        let mut po = [0.0f32; 3];
        mat3mulv(&mut po, &h, &pi);
        pair[0] = po[0] / po[2] - if reverse { 0.0 } else { cx };
        pair[1] = po[1] / po[2] - if reverse { 0.0 } else { cy };
    }
    true
}

/// Checked process geometry: 4 lanes, tight planes covering their rois.
struct ProcessDims {
    width_out: usize,
    rows_out: usize,
}

fn process_dims(
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<ProcessDims, PipeError> {
    if input.channels() != 4 || output.channels() != 4 {
        return Err(PipeError::RoiMismatch(format!(
            "ashift needs RGBA planes, got {} in and {} out",
            input.channels(),
            output.channels()
        )));
    }
    for (what, roi, plane_w, plane_h, stride, len) in [
        (
            "input",
            rin,
            input.width(),
            input.height(),
            input.stride(),
            input.as_slice().len(),
        ),
        (
            "output",
            rout,
            output.width(),
            output.height(),
            output.stride(),
            output.as_mut_slice().len(),
        ),
    ] {
        if roi.width <= 0 || roi.height <= 0 {
            return Err(PipeError::RoiMismatch(format!(
                "ashift needs non-empty {what} roi, got {}x{}",
                roi.width, roi.height
            )));
        }
        let (w, h) = (u32::try_from(roi.width), u32::try_from(roi.height));
        if w != Ok(plane_w) || h != Ok(plane_h) {
            return Err(PipeError::RoiMismatch(format!(
                "ashift {what} roi {}x{} disagrees with its plane {plane_w}x{plane_h}",
                roi.width, roi.height
            )));
        }
        let need = match (w, h) {
            (Ok(w), Ok(h)) => (w as usize)
                .checked_mul(h as usize)
                .and_then(|n| n.checked_mul(4)),
            _ => None,
        };
        if stride != roi.width as usize * 4 || need.is_none_or(|need| len < need) {
            return Err(PipeError::RoiMismatch(format!(
                "ashift {what} must be a tight RGBA plane"
            )));
        }
    }
    Ok(ProcessDims {
        width_out: rout.width as usize,
        rows_out: rout.height as usize,
    })
}

/// Copies the `rout` rows of a tight RGBA input (the neutral and bypass
/// arms: upstream memcpys `roi_out->width * roi_out->height * ch`).
fn copy_rows(input: &Plane<'_>, output: &mut PlaneMut<'_>, dims: &ProcessDims) {
    let lanes = dims.width_out * 4;
    let out = output.as_mut_slice();
    let src = input.as_slice();
    for row in 0..dims.rows_out {
        let o = row * lanes;
        out[o..o + lanes].copy_from_slice(&src[o..o + lanes]);
    }
}

/// `process` (`ashift.c:3491-3623`, CPU path): inverse-warp each output
/// pixel and resample the input with the warp filter.
fn process_pixels(
    c: &AshiftCommit,
    input: &Plane<'_>,
    output: &mut PlaneMut<'_>,
    rin: Roi,
    rout: Roi,
    dims: &ProcessDims,
) -> Result<(), PipeError> {
    let (angle, sv, sh, shear, fk, ortho, aspect) = matrix_args(c);
    let ih = homography(angle, sv, sh, shear, fk, ortho, aspect, c.buf_in.width, c.buf_in.height, true);
    let fullwidth = c.buf_out.width as f32 / (c.cr - c.cl);
    let fullheight = c.buf_out.height as f32 / (c.cb - c.ct);
    let cx = rout.scale * fullwidth * c.cl;
    let cy = rout.scale * fullheight * c.ct;
    let width = u32::try_from(rin.width)
        .map_err(|_| PipeError::RoiMismatch("ashift input width overflows".to_owned()))?;
    let height = u32::try_from(rin.height)
        .map_err(|_| PipeError::RoiMismatch("ashift input height overflows".to_owned()))?;
    let src = input.as_slice();
    let lanes = dims.width_out * 4;
    let out = output.as_mut_slice();
    out[..dims.rows_out * lanes]
        .par_chunks_mut(lanes)
        .enumerate()
        .try_for_each(|(j, orow)| {
            let j = j as i32;
            for (i, px) in orow.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let i = i as i32;
                // Ints first, then the float offset (`roi_out->x + i + cx`).
                let mut pout = [(rout.x + i) as f32 + cx, (rout.y + j) as f32 + cy, 1.0f32];
                pout[0] /= rout.scale;
                pout[1] /= rout.scale;
                let mut pin = [0.0f32; 3];
                mat3mulv_fma(&mut pin, &ih, &pout);
                pin[0] /= pin[2];
                pin[1] /= pin[2];
                pin[0] *= rin.scale;
                pin[1] *= rin.scale;
                pin[0] -= rin.x as f32;
                pin[1] -= rin.y as f32;
                *px = compute_pixel4c(WARP_INTERP, src, width, height, pin[0], pin[1])
                    .map_err(|err| PipeError::Backend(format!("ashift resample failed: {err}")))?;
            }
            Ok(())
        })
}

fn commit_of(data: &CommitData) -> Result<&AshiftCommit, PipeError> {
    data.downcast_ref::<AshiftCommit>()
        .ok_or_else(|| PipeError::Backend("ashift commit is foreign".to_owned()))
}

fn get_param_float(
    params: &Map<String, Value>,
    name: &str,
    default: f32,
) -> Result<f32, PipeError> {
    if params.contains_key(name) {
        Ok(get_float(params, name)? as f32)
    } else {
        Ok(default)
    }
}

fn get_param_int(params: &Map<String, Value>, name: &str, default: i32) -> Result<i32, PipeError> {
    if params.contains_key(name) {
        let v = get_int(params, name)?;
        i32::try_from(v)
            .map_err(|_| PipeError::InvalidParams(format!("ashift '{name}' wants i32, found {v}")))
    } else {
        Ok(default)
    }
}

impl IopModule for AshiftModule {
    fn desc(&self) -> &ModuleDesc {
        &DESC
    }

    fn commit(
        &self,
        params: &Map<String, Value>,
        image: &ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        // `commit_params` (`ashift.c:5668-5706`). Missing cells default like
        // upstream's struct init; GENERIC zeroes the focal/lens/aspect cells.
        let mode = get_param_int(params, "mode", 0)?;
        let generic = mode == 0;
        let f_length = get_param_float(params, "f_length", DEFAULT_F_LENGTH)?;
        let crop_factor = get_param_float(params, "crop_factor", 1.0)?;
        let f_length_kb = if generic {
            DEFAULT_F_LENGTH
        } else {
            f_length * crop_factor
        };
        let orthocorr = if generic {
            0.0
        } else {
            get_param_float(params, "orthocorr", 100.0)?
        };
        let aspect = if generic {
            1.0
        } else {
            get_param_float(params, "aspect", 1.0)?
        };
        let boxed = [
            get_param_float(params, "cl", 0.0)?,
            get_param_float(params, "cr", 1.0)?,
            get_param_float(params, "ct", 0.0)?,
            get_param_float(params, "cb", 1.0)?,
        ];
        let (cl, cr, ct, cb) = resolve_crop_box(boxed[0], boxed[1], boxed[2], boxed[3]);
        let width = i32::try_from(image.width)
            .map_err(|_| PipeError::InvalidParams(format!("ashift width {} overflows", image.width)))?;
        let height = i32::try_from(image.height).map_err(|_| {
            PipeError::InvalidParams(format!("ashift height {} overflows", image.height))
        })?;
        let buf_in = Roi::new(0, 0, width, height, 1.0);
        let mut commit = AshiftCommit {
            rotation: get_param_float(params, "rotation", 0.0)?,
            lensshift_v: get_param_float(params, "lensshift_v", 0.0)?,
            lensshift_h: get_param_float(params, "lensshift_h", 0.0)?,
            shear: get_param_float(params, "shear", 0.0)?,
            f_length_kb,
            orthocorr,
            aspect,
            cl,
            cr,
            ct,
            cb,
            buf_in,
            buf_out: buf_in,
            bypass: false,
        };
        let (buf_out, bypass) = compute_roi_out(&commit, buf_in);
        commit.buf_out = buf_out;
        commit.bypass = bypass;
        Ok(Arc::new(commit))
    }

    fn image_defaults(
        &self,
        image: &ImageInfo,
        _first_instance: bool,
        _kind: PipeKind,
    ) -> ImageDefaults {
        // `reload_defaults` (`ashift.c:5737-5770`): EXIF focal length and crop
        // factor when sane, else the constants; the module stays disabled.
        let focal = image.exif.focal_length;
        let f_length = if focal > 0.0 && focal <= 1_000_000.0 {
            focal
        } else {
            DEFAULT_F_LENGTH
        };
        let crop = image.exif.crop;
        let crop_factor = if crop > 0.0 && crop <= 1000.0 { crop } else { 1.0 };
        let mut out = Map::new();
        for (name, value) in [("f_length", f_length), ("crop_factor", crop_factor)] {
            out.insert(
                name.to_owned(),
                serde_json::json!({"type": "float", "value": value}),
            );
        }
        ImageDefaults {
            params: out,
            enabled: false,
        }
    }

    fn roi_out(&self, data: &CommitData, rin: Roi) -> Roi {
        // Upstream reads `piece->buf_in`, which the dimensions row hands in
        // as `rin` here.
        let Ok(commit) = commit_of(data) else {
            return rin;
        };
        if commit.bypass {
            return rin;
        }
        compute_roi_out(commit, rin).0
    }

    fn roi_in(&self, data: &CommitData, rout: Roi, ctx: RoiCtx) -> Roi {
        let Ok(commit) = commit_of(data) else {
            return rout;
        };
        if commit.bypass {
            return rout;
        }
        compute_roi_in(commit, ctx.buf_in, ctx.buf_out, rout)
    }

    fn distort_transform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        distort(commit, ctx, pts, false)
    }

    fn distort_backtransform(&self, data: &CommitData, pts: &mut [f32], ctx: RoiCtx) -> bool {
        if !pts.len().is_multiple_of(2) {
            return false;
        }
        let Ok(commit) = commit_of(data) else {
            return false;
        };
        distort(commit, ctx, pts, true)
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
        let commit = commit_of(data)?;
        let dims = process_dims(input, output, rin, rout)?;
        if commit.bypass || is_neutral(commit) {
            copy_rows(input, output, &dims);
            return Ok(());
        }
        process_pixels(commit, input, output, rin, rout, &dims)
    }
}
