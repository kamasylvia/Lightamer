// SPDX-License-Identifier: GPL-3.0-or-later
//! Blend modes over full frames: opacity, an optional drawn mask, and the
//! twelve per-pixel operators B14-2a ships.
//!
//! Upstream counterpart: `dt_develop_blend_process`'s uniform leg
//! (`src/develop/blend.c:1104-1110`, mask filled with `opacity / 100`) and
//! the mask leg feeding the per-space row functions
//! (`src/develop/blends/blendif_rgb_hsl.c:369-598`,
//! `src/develop/blends/blendif_lab.c:345-735`) chosen by
//! `_choose_blend_func`. Only the CPU row functions live here; the
//! 22 MP end-to-end gate and the XMP/engine wiring are B14-2b/2c.
//!
//! # Why f32 on the wire
//!
//! Opacity travels as `f32`: the blend math, the C probes, and the pixel
//! planes are all `float`. The one `f64` (command JSON) → `f32` narrowing
//! happens inside [`BlendSettings::checked`], after the range check, so no
//! caller converts on its own.
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use lightamer_iop_traits::{BLEND_OPACITY_MAX, BLEND_OPACITY_MIN};
use serde::{Deserialize, Serialize};

mod blendif;
pub mod mask;
mod mask_ffi;
pub mod path;

pub use mask::{CropSpace, IdentitySpace, MaskShapeSettings, MaskSpace, MaskSpec, RoiGeometry};

/// Which upstream blending operator a node runs (B14-2a).
///
/// The twelve values are the CPU modes this wave ships; each variant names
/// its upstream constant (`src/develop/blend.h:50-97`) and row function.
/// The other twenty-five names of the pinned GUI table
/// (`src/develop/blend_gui.c:59-145`) and the `DEVELOP_BLEND_REVERSE` bit
/// (`0x80000000`, which swaps the two faces) are not part of this enum.
///
/// The wire spelling is the serde name: `normal2`, `average`,
/// `difference2`, `bounded`, `lighten`, `darken`, `screen`, `multiply`,
/// `add`, `subtract`, `overlay`, `softlight`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlendMode {
    /// `DEVELOP_BLEND_NORMAL2` (0x18): `_blend_normal_unbounded`.
    #[default]
    Normal2,
    /// `DEVELOP_BLEND_AVERAGE` (0x05): `_blend_average`.
    Average,
    /// `DEVELOP_BLEND_DIFFERENCE2` (0x17): Lab's `_blend_difference2`;
    /// display RGB has no row of its own and shares `_blend_difference`
    /// (`_choose_blend_func`, `blendif_rgb_hsl.c:1013-1017`).
    Difference2,
    /// `DEVELOP_BLEND_BOUNDED` (0x19): `_blend_normal_bounded`.
    Bounded,
    /// `DEVELOP_BLEND_LIGHTEN` (0x02): `_blend_lighten`.
    Lighten,
    /// `DEVELOP_BLEND_DARKEN` (0x03): `_blend_darken`.
    Darken,
    /// `DEVELOP_BLEND_SCREEN` (0x09): `_blend_screen`.
    Screen,
    /// `DEVELOP_BLEND_MULTIPLY` (0x04): `_blend_multiply`.
    Multiply,
    /// `DEVELOP_BLEND_ADD` (0x06): `_blend_add`.
    Add,
    /// `DEVELOP_BLEND_SUBTRACT` (0x07): `_blend_subtract`.
    Subtract,
    /// `DEVELOP_BLEND_OVERLAY` (0x0A): `_blend_overlay`.
    Overlay,
    /// `DEVELOP_BLEND_SOFTLIGHT` (0x0B): `_blend_softlight`.
    SoftLight,
}

impl BlendMode {
    /// Every mode in upstream GUI-table order
    /// (`src/develop/blend_gui.c:59-145` filtered to these twelve): unit
    /// tests and gates iterate this (the panel description arrives with the
    /// engine-command / XMP lane).
    pub const ALL: [BlendMode; 12] = [
        BlendMode::Normal2,
        BlendMode::Average,
        BlendMode::Difference2,
        BlendMode::Bounded,
        BlendMode::Lighten,
        BlendMode::Darken,
        BlendMode::Screen,
        BlendMode::Multiply,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Overlay,
        BlendMode::SoftLight,
    ];
}

/// Default-mode predicate for `skip_serializing_if`: `Normal2` never writes
/// a key, so mode-less snapshots keep their bytes.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls skip_serializing_if with &T"
)]
fn is_normal2(mode: &BlendMode) -> bool {
    *mode == BlendMode::Normal2
}

/// Blend settings: opacity, the mode, and an optional drawn mask.
///
/// `None` at the instance/node level means no blending at all (upstream's
/// `mask_mode == DEVELOP_MASK_DISABLED` short-circuit); `Some` with no mask
/// means uniform blending; `Some` with a mask blends per pixel through the
/// rasterized shape group.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlendSettings {
    /// Opacity in percent, 0–100 inclusive. Validated at construction.
    pub opacity: f32,
    /// Blending operator; missing reads as [`BlendMode::Normal2`], which is
    /// also the value that writes no key.
    #[serde(default, skip_serializing_if = "is_normal2")]
    pub mode: BlendMode,
    /// Drawn mask; absent (and a missing key on load) means uniform
    /// blending. Not a module parameter: only the pipe reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<MaskSpec>,
}

impl BlendSettings {
    /// Builds validated settings from a command-level number.
    ///
    /// # Errors
    ///
    /// [`BlendError::OpacityOutOfRange`] for a non-finite value or anything
    /// outside 0–100. Values are never silently clamped: upstream clamps with
    /// `CLIP(opacity / 100)` (`blend.c:1083`), we refuse instead (report §Q5).
    pub fn checked(opacity: f64) -> Result<Self, BlendError> {
        if !opacity.is_finite()
            || opacity < f64::from(BLEND_OPACITY_MIN)
            || opacity > f64::from(BLEND_OPACITY_MAX)
        {
            return Err(BlendError::OpacityOutOfRange);
        }
        // Range-checked above, so the narrowing only drops f64 decimal dust
        // the f32 math never observes.
        #[expect(clippy::cast_possible_truncation)]
        let narrowed = opacity as f32;
        Ok(Self {
            opacity: narrowed,
            mode: BlendMode::Normal2,
            mask: None,
        })
    }

    /// Builds validated settings plus a blend mode.
    ///
    /// # Errors
    ///
    /// Same as [`BlendSettings::checked`]: a non-finite opacity or one
    /// outside 0–100.
    pub fn with_mode(opacity: f64, mode: BlendMode) -> Result<Self, BlendError> {
        let mut settings = Self::checked(opacity)?;
        settings.mode = mode;
        Ok(settings)
    }

    /// Opacity as a 0–1 factor. Exact for validated inputs by construction.
    #[must_use]
    pub fn factor(&self) -> f32 {
        self.opacity / 100.0
    }
}

/// What blending refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendError {
    /// Opacity outside 0–100, or non-finite.
    OpacityOutOfRange,
    /// Input and output faces differ in length, or the shared length is not
    /// a whole number of four-channel pixels (a mask plane must be one value
    /// per pixel).
    ShapeMismatch,
    /// A mask that cannot render: no shapes, a non-finite number, a negative
    /// radius/border, a zero-size circle, a member opacity outside 0..1, or a
    /// parametric member with any channel other than the Lab L input/output
    /// pair (A/B/C/h), a non-zero `channel`, or a non-zero boost.
    MaskInvalid,
}

impl std::fmt::Display for BlendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlendError::OpacityOutOfRange => write!(f, "opacity is outside 0-100"),
            BlendError::ShapeMismatch => {
                write!(f, "blend planes are not equal four-channel frames")
            }
            BlendError::MaskInvalid => write!(f, "mask is not renderable"),
        }
    }
}

impl std::error::Error for BlendError {}

/// Four-channel pixel as an array: the only shape the row loops destructure.
type Pixel = [f32; 4];

/// Channels per pixel, matching [`Pixel`].
const CHANNELS: usize = 4;

fn check_opacity(opacity: f32) -> Result<f32, BlendError> {
    if !opacity.is_finite() || opacity < BLEND_OPACITY_MIN || opacity > BLEND_OPACITY_MAX {
        return Err(BlendError::OpacityOutOfRange);
    }
    Ok(opacity / 100.0)
}

fn check_faces(a: &[f32], out: &[f32]) -> Result<(), BlendError> {
    if a.len() != out.len() || !a.len().is_multiple_of(CHANNELS) {
        return Err(BlendError::ShapeMismatch);
    }
    Ok(())
}

/// Upstream `clamp_simd` (`src/develop/openmp_maths.h:83-87`): the display
/// RGB row clamp.
///
/// Rust's `f32::max`/`min` lower to the same `fmax`/`fmin` and were
/// measured to agree with `fmaxf`/`fminf` on ±0 (`fmaxf(-0,+0) = +0`,
/// `fminf(-0,+0) = -0`, both orders) and on NaN, so the two calls keep the
/// upstream shape without a hand-rolled tie-break.
#[inline]
#[expect(
    clippy::manual_clamp,
    reason = "f32::clamp propagates NaN; upstream clamp_simd(fmaxf then fminf) turns it into 0"
)]
fn clamp01(x: f32) -> f32 {
    x.max(0.0).min(1.0)
}

/// One mixed display-RGB pixel, upstream `_blend_normal_unbounded`
/// (`src/develop/blends/blendif_rgb_hsl.c:387-403`) verbatim:
/// `out = a * (1 - m) + b * m`, fourth channel `m`.
#[inline]
fn mix_rgb_normal(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [a0 * inv + b0 * m, a1 * inv + b1 * m, a2 * inv + b2 * m, m]
}

/// `_blend_normal_bounded` (`:369-384`): the normal lerp, clamped.
#[inline]
fn mix_rgb_bounded(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + b0 * m),
        clamp01(a1 * inv + b1 * m),
        clamp01(a2 * inv + b2 * m),
        m,
    ]
}

/// `_blend_lighten` (`:405-420`): `fmaxf(a, b)` under the mask.
#[inline]
fn mix_rgb_lighten(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + a0.max(b0) * m),
        clamp01(a1 * inv + a1.max(b1) * m),
        clamp01(a2 * inv + a2.max(b2) * m),
        m,
    ]
}

/// `_blend_darken` (`:423-438`): `fminf(a, b)` under the mask.
#[inline]
fn mix_rgb_darken(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + a0.min(b0) * m),
        clamp01(a1 * inv + a1.min(b1) * m),
        clamp01(a2 * inv + a2.min(b2) * m),
        m,
    ]
}

/// `_blend_multiply` (`:441-456`).
#[inline]
fn mix_rgb_multiply(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + (a0 * b0) * m),
        clamp01(a1 * inv + (a1 * b1) * m),
        clamp01(a2 * inv + (a2 * b2) * m),
        m,
    ]
}

/// `_blend_average` (`:459-474`): `(a + b) / 2` under the mask.
#[inline]
#[expect(
    clippy::manual_midpoint,
    reason = "upstream spells (a + b) / 2.0f; f32::midpoint rounds differently"
)]
fn mix_rgb_average(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + (a0 + b0) / 2.0 * m),
        clamp01(a1 * inv + (a1 + b1) / 2.0 * m),
        clamp01(a2 * inv + (a2 + b2) / 2.0 * m),
        m,
    ]
}

/// `_blend_add` (`:477-492`): `a + b` under the mask.
#[inline]
fn mix_rgb_add(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + (a0 + b0) * m),
        clamp01(a1 * inv + (a1 + b1) * m),
        clamp01(a2 * inv + (a2 + b2) * m),
        m,
    ]
}

/// `_blend_subtract` (`:495-510`): `(b + a) - 1` under the mask.
#[inline]
fn mix_rgb_subtract(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + ((b0 + a0) - 1.0) * m),
        clamp01(a1 * inv + ((b1 + a1) - 1.0) * m),
        clamp01(a2 * inv + ((b2 + a2) - 1.0) * m),
        m,
    ]
}

/// `_blend_difference` (`:513-528`): `fabsf(a - b)` under the mask; the row
/// display-RGB `DIFFERENCE2` shares via `_choose_blend_func`.
#[inline]
fn mix_rgb_difference2(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    [
        clamp01(a0 * inv + (a0 - b0).abs() * m),
        clamp01(a1 * inv + (a1 - b1).abs() * m),
        clamp01(a2 * inv + (a2 - b2).abs() * m),
        m,
    ]
}

/// `_blend_screen` (`:531-548`): `1 - (1 - la)(1 - lb)` on clamped faces.
#[inline]
fn mix_rgb_screen(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    let screen = |la: f32, lb: f32| 1.0 - (1.0 - la) * (1.0 - lb);
    [
        clamp01(clamp01(a0) * inv + screen(clamp01(a0), clamp01(b0)) * m),
        clamp01(clamp01(a1) * inv + screen(clamp01(a1), clamp01(b1)) * m),
        clamp01(clamp01(a2) * inv + screen(clamp01(a2), clamp01(b2)) * m),
        m,
    ]
}

/// `_blend_overlay` (`:551-573`): the branch sits at `la > 0.5` and the mask
/// enters squared (`local_opacity2`).
#[inline]
fn mix_rgb_overlay(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let m2 = m * m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    let over = |la: f32, lb: f32| {
        if la > 0.5 {
            1.0 - (1.0 - 2.0 * (la - 0.5)) * (1.0 - lb)
        } else {
            2.0 * la * lb
        }
    };
    [
        clamp01(clamp01(a0) * (1.0 - m2) + over(clamp01(a0), clamp01(b0)) * m2),
        clamp01(clamp01(a1) * (1.0 - m2) + over(clamp01(a1), clamp01(b1)) * m2),
        clamp01(clamp01(a2) * (1.0 - m2) + over(clamp01(a2), clamp01(b2)) * m2),
        m,
    ]
}

/// `_blend_softlight` (`:576-598`): the branch sits at `lb > 0.5`, mask
/// squared.
#[inline]
fn mix_rgb_softlight(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let m2 = m * m;
    let [a0, a1, a2, _] = a;
    let [b0, b1, b2, _] = b;
    let soft = |la: f32, lb: f32| {
        if lb > 0.5 {
            1.0 - (1.0 - la) * (1.0 - (lb - 0.5))
        } else {
            la * (lb + 0.5)
        }
    };
    [
        clamp01(clamp01(a0) * (1.0 - m2) + soft(clamp01(a0), clamp01(b0)) * m2),
        clamp01(clamp01(a1) * (1.0 - m2) + soft(clamp01(a1), clamp01(b1)) * m2),
        clamp01(clamp01(a2) * (1.0 - m2) + soft(clamp01(a2), clamp01(b2)) * m2),
        m,
    ]
}

/// Upstream `_CLAMP` (`src/develop/blends/blendif_lab.c:48-52`): the Lab
/// row clamp. Same measured `fminf(fmaxf(..))` equivalence as [`clamp01`].
#[inline]
fn clamp_lab(x: f32, min: f32, max: f32) -> f32 {
    x.max(min).min(max)
}

/// Per-channel Lab scales, upstream `_blend_Lab_scale` values verbatim.
const LAB_SCALE: Pixel = [1.0 / 100.0, 1.0 / 128.0, 1.0 / 128.0, 1.0];
/// Per-channel Lab rescales, upstream `_blend_Lab_rescale` values verbatim.
const LAB_RESCALE: Pixel = [100.0, 128.0, 128.0, 1.0];
/// The bounds every Lab row receives, upstream
/// `dt_develop_blendif_lab_blend`'s fixed constants
/// (`blendif_lab.c:1481-1482`, "minimum and maximum values after scaling").
const LAB_MIN: Pixel = [0.0, -1.0, -1.0, 0.0];
/// Upper bounds paired with [`LAB_MIN`].
const LAB_MAX: Pixel = [1.0, 1.0, 1.0, 1.0];

fn scale_pixel(px: Pixel, scale: Pixel) -> Pixel {
    let [x0, x1, x2, x3] = px;
    let [s0, s1, s2, s3] = scale;
    [x0 * s0, x1 * s1, x2 * s2, x3 * s3]
}

/// Rescales a solved scaled-Lab pixel and stamps the mask value: upstream's
/// `_blend_Lab_rescale(tb, out + j)` followed by `out[j + 3] = m`.
///
/// The fourth lane of `tb` is never read (upstream overwrites `out[j + 3]`
/// unconditionally too), so callers may pass the scaled or a zeroed alpha
/// interchangeably; the returned fourth lane is always `m`.
#[inline]
fn finish_lab(tb: Pixel, m: f32) -> Pixel {
    let [n0, n1, n2, _] = scale_pixel(tb, LAB_RESCALE);
    [n0, n1, n2, m]
}

/// One mixed Lab pixel, upstream `_blend_normal_unbounded` (`:371-394`):
/// scale → lerp → rescale; fourth channel `m`.
#[inline]
fn mix_lab_normal(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    let [n0, n1, n2, _] = scale_pixel(
        [
            a0 * inv + b0 * m,
            a1 * inv + b1 * m,
            a2 * inv + b2 * m,
            a3 * inv + b3 * m,
        ],
        LAB_RESCALE,
    );
    [n0, n1, n2, m]
}

/// Lab `_blend_normal_bounded` (`:345-368`): the four-channel lerp, clamped.
#[inline]
fn mix_lab_bounded(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    finish_lab(
        [
            clamp_lab(a0 * inv + b0 * m, LAB_MIN[0], LAB_MAX[0]),
            clamp_lab(a1 * inv + b1 * m, LAB_MIN[1], LAB_MAX[1]),
            clamp_lab(a2 * inv + b2 * m, LAB_MIN[2], LAB_MAX[2]),
            clamp_lab(a3 * inv + b3 * m, LAB_MIN[3], LAB_MAX[3]),
        ],
        m,
    )
}

/// Lab `_blend_lighten` (`:397-423`): L picks the larger face (ternary, not
/// `fmaxf`), a/b lerp by `|tb0 - ta0|` with the **updated** `tb0`.
#[inline]
#[expect(
    clippy::manual_midpoint,
    reason = "upstream spells 0.5f * (a + b); f32::midpoint rounds differently"
)]
fn mix_lab_lighten(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let l0 = clamp_lab(
        a0 * inv + (if a0 > b0 { a0 } else { b0 }) * m,
        LAB_MIN[0],
        LAB_MAX[0],
    );
    let d = (l0 - a0).abs();
    let l1 = clamp_lab(a1 * (1.0 - d) + 0.5 * (a1 + b1) * d, LAB_MIN[1], LAB_MAX[1]);
    let l2 = clamp_lab(a2 * (1.0 - d) + 0.5 * (a2 + b2) * d, LAB_MIN[2], LAB_MAX[2]);
    finish_lab([l0, l1, l2, a3], m)
}

/// Lab `_blend_darken` (`:426-452`): the `<` mirror of `_blend_lighten`.
#[inline]
#[expect(
    clippy::manual_midpoint,
    reason = "upstream spells 0.5f * (a + b); f32::midpoint rounds differently"
)]
fn mix_lab_darken(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let l0 = clamp_lab(
        a0 * inv + (if a0 < b0 { a0 } else { b0 }) * m,
        LAB_MIN[0],
        LAB_MAX[0],
    );
    let d = (l0 - a0).abs();
    let l1 = clamp_lab(a1 * (1.0 - d) + 0.5 * (a1 + b1) * d, LAB_MIN[1], LAB_MAX[1]);
    let l2 = clamp_lab(a2 * (1.0 - d) + 0.5 * (a2 + b2) * d, LAB_MIN[2], LAB_MAX[2]);
    finish_lab([l0, l1, l2, a3], m)
}

/// Lab `_blend_multiply` (`:455-480`): a/b ride the **updated** `tb0`
/// divided by `fmaxf(ta0, 0.01)`.
#[inline]
fn mix_lab_multiply(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let l0 = clamp_lab(a0 * inv + (a0 * b0) * m, LAB_MIN[0], LAB_MAX[0]);
    let f = a0.max(0.01);
    let l1 = clamp_lab(a1 * inv + (a1 + b1) * l0 / f * m, LAB_MIN[1], LAB_MAX[1]);
    let l2 = clamp_lab(a2 * inv + (a2 + b2) * l0 / f * m, LAB_MIN[2], LAB_MAX[2]);
    finish_lab([l0, l1, l2, a3], m)
}

/// Lab `_blend_average` (`:483-506`): the four-channel `(a + b) / 2` lerp.
#[inline]
#[expect(
    clippy::manual_midpoint,
    reason = "upstream spells (a + b) / 2.0f; f32::midpoint rounds differently"
)]
fn mix_lab_average(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    finish_lab(
        [
            clamp_lab(a0 * inv + (a0 + b0) / 2.0 * m, LAB_MIN[0], LAB_MAX[0]),
            clamp_lab(a1 * inv + (a1 + b1) / 2.0 * m, LAB_MIN[1], LAB_MAX[1]),
            clamp_lab(a2 * inv + (a2 + b2) / 2.0 * m, LAB_MIN[2], LAB_MAX[2]),
            clamp_lab(a3 * inv + (a3 + b3) / 2.0 * m, LAB_MIN[3], LAB_MAX[3]),
        ],
        m,
    )
}

/// Lab `_blend_add` (`:509-532`): the four-channel `a + b` lerp.
#[inline]
fn mix_lab_add(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    finish_lab(
        [
            clamp_lab(a0 * inv + (a0 + b0) * m, LAB_MIN[0], LAB_MAX[0]),
            clamp_lab(a1 * inv + (a1 + b1) * m, LAB_MIN[1], LAB_MAX[1]),
            clamp_lab(a2 * inv + (a2 + b2) * m, LAB_MIN[2], LAB_MAX[2]),
            clamp_lab(a3 * inv + (a3 + b3) * m, LAB_MIN[3], LAB_MAX[3]),
        ],
        m,
    )
}

/// Lab `_blend_subtract` (`:535-559`): `(b + a) - |min + max|` per channel
/// (1 on L, 0 on a/b).
#[inline]
fn mix_lab_subtract(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, b3] = scale_pixel(b, LAB_SCALE);
    finish_lab(
        [
            clamp_lab(
                a0 * inv + ((b0 + a0) - (LAB_MIN[0] + LAB_MAX[0]).abs()) * m,
                LAB_MIN[0],
                LAB_MAX[0],
            ),
            clamp_lab(
                a1 * inv + ((b1 + a1) - (LAB_MIN[1] + LAB_MAX[1]).abs()) * m,
                LAB_MIN[1],
                LAB_MAX[1],
            ),
            clamp_lab(
                a2 * inv + ((b2 + a2) - (LAB_MIN[2] + LAB_MAX[2]).abs()) * m,
                LAB_MIN[2],
                LAB_MAX[2],
            ),
            clamp_lab(
                a3 * inv + ((b3 + a3) - (LAB_MIN[3] + LAB_MAX[3]).abs()) * m,
                LAB_MIN[3],
                LAB_MAX[3],
            ),
        ],
        m,
    )
}

/// Lab `_blend_difference2` (`:593-620`): the channel differences / their
/// ranges, reduced by `max3f` into L; a/b zero.
#[inline]
fn mix_lab_difference2(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let d0 = (a0 - b0).abs() / (LAB_MAX[0] - LAB_MIN[0]).abs();
    let d1 = (a1 - b1).abs() / (LAB_MAX[1] - LAB_MIN[1]).abs();
    let d2 = (a2 - b2).abs() / (LAB_MAX[2] - LAB_MIN[2]).abs();
    let l0 = clamp_lab(a0 * inv + d0.max(d1).max(d2) * m, LAB_MIN[0], LAB_MAX[0]);
    finish_lab([l0, 0.0, 0.0, a3], m)
}

/// Lab `_blend_screen` (`:623-656`): L shifts by `|min|`, screens, shifts
/// back; a/b ride the **updated** `tb0`.
#[inline]
#[expect(
    clippy::manual_midpoint,
    reason = "upstream spells 0.5f * (a + b); f32::midpoint rounds differently"
)]
fn mix_lab_screen(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let inv = 1.0 - m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let lmin = 0.0;
    let lmax = LAB_MAX[0] + LAB_MIN[0].abs();
    let la = clamp_lab(a0 + LAB_MIN[0].abs(), lmin, lmax);
    let lb = clamp_lab(b0 + LAB_MIN[0].abs(), lmin, lmax);
    let l0 = clamp_lab(
        la * inv + (lmax - (lmax - la) * (lmax - lb)) * m,
        lmin,
        lmax,
    ) - LAB_MIN[0].abs();
    let f = a0.max(0.01);
    let l1 = clamp_lab(
        a1 * inv + 0.5 * (a1 + b1) * l0 / f * m,
        LAB_MIN[1],
        LAB_MAX[1],
    );
    let l2 = clamp_lab(
        a2 * inv + 0.5 * (a2 + b2) * l0 / f * m,
        LAB_MIN[2],
        LAB_MAX[2],
    );
    finish_lab([l0, l1, l2, a3], m)
}

/// Lab `_blend_overlay` (`:659-696`): L branch at `la > halfmax` with the
/// doubled range; a/b ride the **updated** `tb0`, mask squared.
#[inline]
fn mix_lab_overlay(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let m2 = m * m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let lmin = 0.0;
    let lmax = LAB_MAX[0] + LAB_MIN[0].abs();
    let la = clamp_lab(a0 + LAB_MIN[0].abs(), lmin, lmax);
    let lb = clamp_lab(b0 + LAB_MIN[0].abs(), lmin, lmax);
    let halfmax = lmax / 2.0;
    let doublemax = lmax * 2.0;
    let over = if la > halfmax {
        lmax - (lmax - doublemax * (la - halfmax)) * (lmax - lb)
    } else {
        (doublemax * la) * lb
    };
    let l0 = clamp_lab(la * (1.0 - m2) + over * m2, lmin, lmax) - LAB_MIN[0].abs();
    let f = a0.max(0.01);
    let l1 = clamp_lab(
        a1 * (1.0 - m2) + (a1 + b1) * l0 / f * m2,
        LAB_MIN[1],
        LAB_MAX[1],
    );
    let l2 = clamp_lab(
        a2 * (1.0 - m2) + (a2 + b2) * l0 / f * m2,
        LAB_MIN[2],
        LAB_MAX[2],
    );
    finish_lab([l0, l1, l2, a3], m)
}

/// Lab `_blend_softlight` (`:699-735`): L branch at `lb > halfmax`; a/b
/// ride the **updated** `tb0`, mask squared.
#[inline]
fn mix_lab_softlight(a: Pixel, b: Pixel, m: f32) -> Pixel {
    let m2 = m * m;
    let [a0, a1, a2, a3] = scale_pixel(a, LAB_SCALE);
    let [b0, b1, b2, _] = scale_pixel(b, LAB_SCALE);
    let lmin = 0.0;
    let lmax = LAB_MAX[0] + LAB_MIN[0].abs();
    let la = clamp_lab(a0 + LAB_MIN[0].abs(), lmin, lmax);
    let lb = clamp_lab(b0 + LAB_MIN[0].abs(), lmin, lmax);
    let halfmax = lmax / 2.0;
    let soft = if lb > halfmax {
        lmax - (lmax - la) * (lmax - (lb - halfmax))
    } else {
        la * (lb + halfmax)
    };
    let l0 = clamp_lab(la * (1.0 - m2) + soft * m2, lmin, lmax) - LAB_MIN[0].abs();
    let f = a0.max(0.01);
    let l1 = clamp_lab(
        a1 * (1.0 - m2) + (a1 + b1) * l0 / f * m2,
        LAB_MIN[1],
        LAB_MAX[1],
    );
    let l2 = clamp_lab(
        a2 * (1.0 - m2) + (a2 + b2) * l0 / f * m2,
        LAB_MIN[2],
        LAB_MAX[2],
    );
    finish_lab([l0, l1, l2, a3], m)
}

/// One row over the faces: `m_of` yields the per-pixel mask value.
fn run_rgb<M, F>(a: &[f32], out: &mut [f32], m_of: M, mix: F)
where
    M: Iterator<Item = f32>,
    F: Fn(Pixel, Pixel, f32) -> Pixel,
{
    // `check_faces` holds equal lengths that are whole pixels, so the
    // remainders below are empty and the zipped heads cover every lane.
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for ((pa, po), m) in a_pixels.iter().zip(out_pixels.iter_mut()).zip(m_of) {
        *po = mix(*pa, *po, m);
    }
}

/// Dispatches the RGB mode once; each arm monomorphizes [`run_rgb`] over
/// its row, so the pixel loop carries no per-pixel mode test.
fn apply_rgb<M: Iterator<Item = f32>>(a: &[f32], out: &mut [f32], m_of: M, mode: BlendMode) {
    match mode {
        BlendMode::Normal2 => run_rgb(a, out, m_of, mix_rgb_normal),
        BlendMode::Average => run_rgb(a, out, m_of, mix_rgb_average),
        BlendMode::Difference2 => run_rgb(a, out, m_of, mix_rgb_difference2),
        BlendMode::Bounded => run_rgb(a, out, m_of, mix_rgb_bounded),
        BlendMode::Lighten => run_rgb(a, out, m_of, mix_rgb_lighten),
        BlendMode::Darken => run_rgb(a, out, m_of, mix_rgb_darken),
        BlendMode::Screen => run_rgb(a, out, m_of, mix_rgb_screen),
        BlendMode::Multiply => run_rgb(a, out, m_of, mix_rgb_multiply),
        BlendMode::Add => run_rgb(a, out, m_of, mix_rgb_add),
        BlendMode::Subtract => run_rgb(a, out, m_of, mix_rgb_subtract),
        BlendMode::Overlay => run_rgb(a, out, m_of, mix_rgb_overlay),
        BlendMode::SoftLight => run_rgb(a, out, m_of, mix_rgb_softlight),
    }
}

/// Lab twin of [`run_rgb`].
fn run_lab<M, F>(a: &[f32], out: &mut [f32], m_of: M, mix: F)
where
    M: Iterator<Item = f32>,
    F: Fn(Pixel, Pixel, f32) -> Pixel,
{
    let (a_pixels, _) = a.as_chunks::<CHANNELS>();
    let (out_pixels, _) = out.as_chunks_mut::<CHANNELS>();
    for ((pa, po), m) in a_pixels.iter().zip(out_pixels.iter_mut()).zip(m_of) {
        *po = mix(*pa, *po, m);
    }
}

/// Lab twin of [`apply_rgb`].
fn apply_lab<M: Iterator<Item = f32>>(a: &[f32], out: &mut [f32], m_of: M, mode: BlendMode) {
    match mode {
        BlendMode::Normal2 => run_lab(a, out, m_of, mix_lab_normal),
        BlendMode::Average => run_lab(a, out, m_of, mix_lab_average),
        BlendMode::Difference2 => run_lab(a, out, m_of, mix_lab_difference2),
        BlendMode::Bounded => run_lab(a, out, m_of, mix_lab_bounded),
        BlendMode::Lighten => run_lab(a, out, m_of, mix_lab_lighten),
        BlendMode::Darken => run_lab(a, out, m_of, mix_lab_darken),
        BlendMode::Screen => run_lab(a, out, m_of, mix_lab_screen),
        BlendMode::Multiply => run_lab(a, out, m_of, mix_lab_multiply),
        BlendMode::Add => run_lab(a, out, m_of, mix_lab_add),
        BlendMode::Subtract => run_lab(a, out, m_of, mix_lab_subtract),
        BlendMode::Overlay => run_lab(a, out, m_of, mix_lab_overlay),
        BlendMode::SoftLight => run_lab(a, out, m_of, mix_lab_softlight),
    }
}

/// Uniform normal blend in display RGB, in place: `out = a * (1 - m) +
/// out * m`, `out[3] = m`.
///
/// The [`BlendMode::Normal2`] convenience entry; [`blend_uniform_rgb_mode`]
/// takes any mode. Verbatim of `_blend_normal_unbounded`
/// (`src/develop/blends/blendif_rgb_hsl.c:387-403`): no clamping, no
/// simplification, the fourth channel overwritten with the mask value.
/// `a` is the module's input face, `out` its output face on entry.
/// In place because the render already owns both full-frame buffers; a
/// three-slice form would spend a second full frame per blended node.
/// Per-pixel op order matches the upstream row function exactly, so the
/// oracle gate compares this directly against the C probe.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_rgb(a: &[f32], out: &mut [f32], opacity: f32) -> Result<(), BlendError> {
    blend_uniform_rgb_mode(a, out, opacity, BlendMode::Normal2)
}

/// Uniform blend in display RGB under any mode, in place:
/// `out = a * (1 - m) + f(a, b) * m` with `m = opacity / 100` and `f` the
/// mode's row function.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_rgb_mode(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mode: BlendMode,
) -> Result<(), BlendError> {
    let m = check_opacity(opacity)?;
    check_faces(a, out)?;
    apply_rgb(a, out, std::iter::repeat_n(m, a.len() / CHANNELS), mode);
    Ok(())
}

/// Drawn-mask normal blend in display RGB, in place: the same row math with
/// `m = mask[pixel] * opacity / 100`.
///
/// Upstream's order is the mask plane first scaled by the global opacity
/// (`dt_iop_image_mul_const`, `blendif_rgb_hsl.c:263-275`) and then handed to
/// the row function per pixel, which is what this loop computes.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_rgb(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
) -> Result<(), BlendError> {
    blend_masked_rgb_mode(a, out, opacity, mask, BlendMode::Normal2)
}

/// Drawn-mask blend in display RGB under any mode: [`blend_masked_rgb`]
/// with the mode passed through.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_rgb_mode(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
    mode: BlendMode,
) -> Result<(), BlendError> {
    let global = check_opacity(opacity)?;
    check_faces(a, out)?;
    if mask.len() != a.len() / CHANNELS {
        return Err(BlendError::ShapeMismatch);
    }
    apply_rgb(a, out, mask.iter().map(|&raw| raw * global), mode);
    Ok(())
}

/// Uniform normal blend in Lab, in place: scale → lerp → rescale, `out[3] = m`.
///
/// Verbatim of `_blend_normal_unbounded`
/// (`src/develop/blends/blendif_lab.c:371-394`) with `_blend_Lab_scale`
/// / `_blend_Lab_rescale` (`:327-341`): the round trip is f32 both ways, so
/// Lab blending is not the same as lerping Lab directly. Same face contract
/// as [`blend_uniform_rgb`]. The [`BlendMode::Normal2`] convenience entry;
/// [`blend_uniform_lab_mode`] takes any mode.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_lab(a: &[f32], out: &mut [f32], opacity: f32) -> Result<(), BlendError> {
    blend_uniform_lab_mode(a, out, opacity, BlendMode::Normal2)
}

/// Uniform blend in Lab under any mode: [`blend_uniform_lab`] with the mode
/// passed through.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity or mismatched planes.
pub fn blend_uniform_lab_mode(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mode: BlendMode,
) -> Result<(), BlendError> {
    let m = check_opacity(opacity)?;
    check_faces(a, out)?;
    apply_lab(a, out, std::iter::repeat_n(m, a.len() / CHANNELS), mode);
    Ok(())
}

/// Drawn-mask normal blend in Lab, in place: `mix_lab_normal` with
/// `m = mask[pixel] * opacity / 100`, same order as [`blend_masked_rgb`].
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_lab(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
) -> Result<(), BlendError> {
    blend_masked_lab_mode(a, out, opacity, mask, BlendMode::Normal2)
}

/// Drawn-mask blend in Lab under any mode: [`blend_masked_lab`] with the
/// mode passed through.
///
/// # Errors
///
/// [`BlendError`] for an out-of-range opacity, mismatched faces, or a mask
/// plane whose length is not one value per pixel.
pub fn blend_masked_lab_mode(
    a: &[f32],
    out: &mut [f32],
    opacity: f32,
    mask: &[f32],
    mode: BlendMode,
) -> Result<(), BlendError> {
    let global = check_opacity(opacity)?;
    check_faces(a, out)?;
    if mask.len() != a.len() / CHANNELS {
        return Err(BlendError::ShapeMismatch);
    }
    apply_lab(a, out, mask.iter().map(|&raw| raw * global), mode);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        BlendError, BlendMode, BlendSettings, blend_masked_lab, blend_masked_rgb,
        blend_masked_rgb_mode, blend_uniform_lab, blend_uniform_rgb,
    };

    #[test]
    fn mask_invalid_reads_as_the_parametric_refusal_too() {
        assert_eq!(
            BlendError::MaskInvalid.to_string(),
            "mask is not renderable"
        );
    }

    #[test]
    fn checked_accepts_the_closed_range() {
        assert_eq!(
            BlendSettings::checked(0.0).unwrap().opacity.to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            BlendSettings::checked(100.0).unwrap().opacity.to_bits(),
            100.0f32.to_bits()
        );
        assert_eq!(
            BlendSettings::checked(33.3).unwrap().factor().to_bits(),
            (33.3f32 / 100.0).to_bits()
        );
    }

    #[test]
    fn checked_refuses_without_repair() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.5, 100.5] {
            assert_eq!(
                BlendSettings::checked(bad),
                Err(BlendError::OpacityOutOfRange)
            );
        }
    }

    #[test]
    fn planes_must_match_in_four_channel_steps() {
        let a = [0.0f32; 8];
        let mut out = [0.0f32; 4];
        assert_eq!(
            blend_uniform_rgb(&a, &mut out, 50.0),
            Err(BlendError::ShapeMismatch)
        );
        let b = [0.0f32; 8];
        let mut out = [0.0f32; 8];
        assert_eq!(
            blend_uniform_rgb(&b[..6], &mut out, 50.0),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_uniform_lab(&b, &mut out, f32::NAN),
            Err(BlendError::OpacityOutOfRange)
        );
    }

    #[test]
    fn masked_blend_uses_the_per_pixel_mask() {
        // opacity 100: the mask value is the mix factor, so 0 keeps the input
        // face and 1 keeps the module output, pixel by pixel.
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut out = b;
        blend_masked_rgb(&a, &mut out, 100.0, &[0.0, 1.0]).unwrap();
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0, 1.0, 2.0, 3.0, 1.0]);
        // Half opacity halves the mask before the row math.
        let mut out = b;
        blend_masked_rgb(&a, &mut out, 50.0, &[1.0, 0.0]).unwrap();
        assert_eq!(out, [5.0, 5.0, 5.0, 0.5, 5.0, 6.0, 7.0, 0.0]);
    }

    #[test]
    fn masked_endpoint_planes_match_the_uniform_face() {
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut uniform = b;
        blend_uniform_rgb(&a, &mut uniform, 37.5).unwrap();
        let mut masked = b;
        blend_masked_rgb(&a, &mut masked, 100.0, &[0.375, 0.375]).unwrap();
        assert_eq!(uniform, masked);
        let mut uniform = b;
        blend_uniform_lab(&a, &mut uniform, 37.5).unwrap();
        let mut masked = b;
        blend_masked_lab(&a, &mut masked, 100.0, &[0.375, 0.375]).unwrap();
        assert_eq!(uniform, masked);
    }

    #[test]
    fn masked_blend_refuses_a_short_mask() {
        let a = [0.0f32; 8];
        let mut out = [0.0f32; 8];
        assert_eq!(
            blend_masked_rgb(&a, &mut out, 50.0, &[1.0]),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_masked_lab(&a, &mut out, 50.0, &[1.0]),
            Err(BlendError::ShapeMismatch)
        );
        assert_eq!(
            blend_masked_rgb(&a, &mut out, f32::NAN, &[1.0, 1.0]),
            Err(BlendError::OpacityOutOfRange)
        );
    }

    #[test]
    fn uniform_endpoints_hold_their_face() {
        // m = 0 keeps the module input face; m = 1 keeps the module output.
        let a = [1.0f32, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0];
        let b = [9.0f32, 8.0, 7.0, 0.0, 1.0, 2.0, 3.0, 0.0];
        let mut out = b;
        blend_uniform_rgb(&a, &mut out, 0.0).unwrap();
        assert_eq!(out, [1.0, 2.0, 3.0, 0.0, 5.0, 6.0, 7.0, 0.0]);
        let mut out = b;
        blend_uniform_rgb(&a, &mut out, 100.0).unwrap();
        assert_eq!(out, [9.0, 8.0, 7.0, 1.0, 1.0, 2.0, 3.0, 1.0]);
    }

    /// The twelve RGB rows against the hand-computed table (all values are
    /// binary-exact): two asymmetric pairs at m = 0.5 so lighten/darken
    /// cannot collapse onto normal, and one m = 1 case for the bare
    /// row value (add clamps to 1, subtract bottoms at 0).
    #[test]
    fn rgb_modes_match_the_hand_table() {
        // Expected lanes indexed by `BlendMode::ALL`.
        let cases: [(f32, f32, f32, [f32; 12]); 3] = [
            (
                0.25,
                0.75,
                0.5,
                [
                    0.5, 0.375, 0.375, 0.5, 0.5, 0.25, 0.53125, 0.21875, 0.625, 0.125, 0.28125,
                    0.296_875,
                ],
            ),
            (
                0.75,
                0.25,
                0.5,
                [
                    0.5, 0.625, 0.625, 0.5, 0.75, 0.5, 0.78125, 0.46875, 0.875, 0.375, 0.71875,
                    0.703_125,
                ],
            ),
            (
                0.25,
                0.75,
                1.0,
                [
                    0.75, 0.5, 0.5, 0.75, 0.75, 0.25, 0.8125, 0.1875, 1.0, 0.0, 0.375, 0.4375,
                ],
            ),
        ];
        for (a, b, m, expected) in cases {
            for (index, mode) in BlendMode::ALL.into_iter().enumerate() {
                let mut out = [b, b, b, 0.0];
                blend_masked_rgb_mode(&[a, a, a, 0.0], &mut out, 100.0, &[m], mode).unwrap();
                for (lane, got) in out.iter().take(3).enumerate() {
                    assert_eq!(
                        got.to_bits(),
                        expected[index].to_bits(),
                        "a={a} b={b} m={m} {mode:?} lane {lane}"
                    );
                }
                assert_eq!(out[3].to_bits(), m.to_bits(), "{mode:?} stamps the mask");
            }
        }
    }

    /// m = 0 leaves the module-input face untouched on every RGB mode: with
    /// finite lanes inside [0, 1] the clamp is the identity, so `a * 1 +
    /// f(a, b) * 0` is bitwise `a` (the fourth lane becomes the mask).
    #[test]
    fn rgb_modes_keep_the_input_at_zero_mask() {
        let a = [0.25f32, 0.5, 0.75, 0.0];
        let b = [0.75f32, 0.25, 0.5, 0.5];
        for mode in BlendMode::ALL {
            let mut out = b;
            blend_masked_rgb_mode(&a, &mut out, 100.0, &[0.0], mode).unwrap();
            assert_eq!(
                out.map(f32::to_bits),
                a.map(f32::to_bits),
                "{mode:?} at m = 0"
            );
        }
    }

    #[test]
    fn with_mode_keeps_the_checked_range() {
        assert_eq!(
            BlendSettings::with_mode(101.0, BlendMode::Screen),
            Err(BlendError::OpacityOutOfRange)
        );
        let settings = BlendSettings::with_mode(50.0, BlendMode::Screen).unwrap();
        assert_eq!(settings.mode, BlendMode::Screen);
        assert_eq!(settings.opacity.to_bits(), 50.0f32.to_bits());
    }

    /// `max3f` (`dttypes.h:261-264`) against the verbatim bytes, NaN and ±0
    /// included: `fmaxf(fmaxf(a, b), c)` never propagates NaN.
    #[test]
    fn max3f_matches_the_oracle() {
        for values in [
            [0.25f32, 0.5, 0.75],
            [f32::NAN, 1.0, f32::NAN],
            [-0.0, 0.0, -0.0],
            [f32::INFINITY, 1.0, f32::NEG_INFINITY],
        ] {
            assert_eq!(
                lightamer_oracle::probe_blend_max3f(values).to_bits(),
                values[0].max(values[1]).max(values[2]).to_bits(),
                "{values:?}"
            );
        }
    }

    /// The verbatim enum's values in `BlendMode::ALL` order: the GUI table
    /// order filtered to these twelve (`src/develop/blend.h:50-97`). The
    /// literals are the cross-check on the C probe's order, not its source.
    #[test]
    fn mode_codes_follow_the_all_order() {
        assert_eq!(
            lightamer_oracle::blend_mode_codes(),
            [
                0x18, 0x05, 0x17, 0x19, 0x02, 0x03, 0x09, 0x04, 0x06, 0x07, 0x0A, 0x0B
            ]
        );
    }
}
