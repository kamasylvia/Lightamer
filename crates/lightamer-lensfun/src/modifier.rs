// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe wrapper over the lensfun correction modifier.
//!
//! A [`Modifier`] is built for one lens plus one frame geometry, armed with
//! [`Modifier::initialize`], then run over coordinate or pixel blocks. One
//! modifier per thread (upstream's own consumer builds them per pixelpipe
//! thread); the wrapper is `Send` so it can move to its worker, and
//! intentionally not `Sync`.

use std::ffi::c_int;
use std::marker::PhantomData;

use crate::db::{Lens, LensfunError, OwnedLens};
use crate::ffi;

/// Pixel format selector for [`Modifier::initialize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Unsigned 8-bit R,G,B (`LF_PF_U8`).
    U8,
    /// Unsigned 16-bit R,G,B (`LF_PF_U16`).
    U16,
    /// Unsigned 32-bit R,G,B (`LF_PF_U32`).
    U32,
    /// 32-bit floating-point R,G,B (`LF_PF_F32`).
    F32,
    /// 64-bit floating-point R,G,B (`LF_PF_F64`).
    F64,
}

impl PixelFormat {
    fn as_raw(self) -> u32 {
        match self {
            Self::U8 => ffi::LF_PF_U8,
            Self::U16 => ffi::LF_PF_U16,
            Self::U32 => ffi::LF_PF_U32,
            Self::F32 => ffi::LF_PF_F32,
            Self::F64 => ffi::LF_PF_F64,
        }
    }
}

/// Target projection for [`Modifier::initialize`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geometry {
    /// Unknown (`LF_UNKNOWN`, the enum zero value; never a real target).
    Unknown,
    /// Rectilinear (`LF_RECTILINEAR`).
    Rectilinear,
    /// Generic fisheye (`LF_FISHEYE`).
    Fisheye,
    /// Panoramic (`LF_PANORAMIC`).
    Panoramic,
    /// Equirectangular (`LF_EQUIRECTANGULAR`).
    Equirectangular,
    /// Orthographic fisheye (`LF_FISHEYE_ORTHOGRAPHIC`).
    FisheyeOrthographic,
    /// Stereographic fisheye (`LF_FISHEYE_STEREOGRAPHIC`).
    FisheyeStereographic,
    /// Equisolid fisheye (`LF_FISHEYE_EQUISOLID`).
    FisheyeEquisolid,
    /// Thoby fisheye (`LF_FISHEYE_THOBY`).
    FisheyeThoby,
}

impl Geometry {
    fn as_raw(self) -> u32 {
        match self {
            Self::Unknown => ffi::LF_UNKNOWN,
            Self::Rectilinear => ffi::LF_RECTILINEAR,
            Self::Fisheye => ffi::LF_FISHEYE,
            Self::Panoramic => ffi::LF_PANORAMIC,
            Self::Equirectangular => ffi::LF_EQUIRECTANGULAR,
            Self::FisheyeOrthographic => ffi::LF_FISHEYE_ORTHOGRAPHIC,
            Self::FisheyeStereographic => ffi::LF_FISHEYE_STEREOGRAPHIC,
            Self::FisheyeEquisolid => ffi::LF_FISHEYE_EQUISOLID,
            Self::FisheyeThoby => ffi::LF_FISHEYE_THOBY,
        }
    }

    /// Decode a `lfLensType` value; anything outside the family is [`Self::Unknown`].
    pub(crate) fn from_raw(raw: u32) -> Self {
        match raw {
            ffi::LF_RECTILINEAR => Self::Rectilinear,
            ffi::LF_FISHEYE => Self::Fisheye,
            ffi::LF_PANORAMIC => Self::Panoramic,
            ffi::LF_EQUIRECTANGULAR => Self::Equirectangular,
            ffi::LF_FISHEYE_ORTHOGRAPHIC => Self::FisheyeOrthographic,
            ffi::LF_FISHEYE_STEREOGRAPHIC => Self::FisheyeStereographic,
            ffi::LF_FISHEYE_EQUISOLID => Self::FisheyeEquisolid,
            ffi::LF_FISHEYE_THOBY => Self::FisheyeThoby,
            _ => Self::Unknown,
        }
    }
}

/// Component role word for packed F32 R,G,B,A pixels: the alpha lane is
/// `UNKNOWN`, so the color leg leaves it alone. Equals the C macro
/// `LF_CR_4(RED, GREEN, BLUE, UNKNOWN)`.
#[must_use]
pub const fn comp_role_rgba() -> c_int {
    const RED: c_int = 4;
    const GREEN: c_int = 5;
    const BLUE: c_int = 6;
    const UNKNOWN: c_int = 2;
    RED | (GREEN << 4) | (BLUE << 8) | (UNKNOWN << 12)
}

/// A lensfun correction modifier (RAII: drop destroys it).
///
/// Built from a [`Lens`] handle or an [`OwnedLens`] copy plus the frame
/// geometry; the borrow keeps the lens alive while the modifier exists.
/// `Send` (move to a worker thread) and `Sync` for the `apply_*` legs only
/// (see below); arming stays `&mut`.
pub struct Modifier<'lens> {
    raw: *mut ffi::lfModifier,
    scope: PhantomData<&'lens ()>,
}

// Owned pointer, exclusively held (`initialize`/`auto_scale` take `&mut`,
// so arming can never alias). The four `apply_*` legs are `const` upstream
// (`ApplyColorModification`, `ApplyGeometryDistortion`,
// `ApplySubpixelDistortion`, `ApplySubpixelGeometryDistortion`), and
// upstream's own consumer shares one modifier across its OpenMP row loops
// (darktable's `_process_lf`/`modify_roi_in` pass one `const lfModifier*`
// into every row worker), so concurrent `&self` application is sound and
// `Sync` holds under that contract: only the `apply_*` legs may run
// concurrently, never `initialize`/`auto_scale` (`GetAutoScale` is
// non-const upstream; this crate only calls it from single-threaded
// probes).
unsafe impl Send for Modifier<'_> {}
unsafe impl Sync for Modifier<'_> {}

impl Modifier<'_> {
    /// Create a modifier for `lens` at crop factor `crop` over a
    /// `width` x `height` frame.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ModifierAllocFailed`] when the frame exceeds
    /// `c_int` range or `lf_modifier_new` returns NULL.
    pub fn new(lens: &Lens<'_>, crop: f32, width: u32, height: u32) -> Result<Self, LensfunError> {
        Self::new_raw(lens.as_ptr(), crop, width, height)
    }

    /// Create a modifier for an [`OwnedLens`] copy. Same contract as
    /// [`Self::new`]; the borrow keeps the copy alive.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ModifierAllocFailed`] when the frame exceeds
    /// `c_int` range or `lf_modifier_new` returns NULL.
    pub fn new_for_owned(
        lens: &OwnedLens,
        crop: f32,
        width: u32,
        height: u32,
    ) -> Result<Self, LensfunError> {
        Self::new_raw(lens.as_ptr(), crop, width, height)
    }

    /// Shared constructor behind [`Self::new`] and [`Self::new_for_owned`].
    fn new_raw(
        lens: *const ffi::lfLens,
        crop: f32,
        width: u32,
        height: u32,
    ) -> Result<Self, LensfunError> {
        let (width, height) = (c_int::try_from(width), c_int::try_from(height));
        let (Ok(width), Ok(height)) = (width, height) else {
            return Err(LensfunError::ModifierAllocFailed);
        };
        // SAFETY: `lens` is live (the caller borrows it for the returned
        // lifetime); NULL (out of memory or absurd geometry) is mapped,
        // never stored.
        let raw = unsafe { ffi::lf_modifier_new(lens, crop, width, height) };
        if raw.is_null() {
            return Err(LensfunError::ModifierAllocFailed);
        }
        Ok(Self {
            raw,
            scope: PhantomData,
        })
    }

    /// Arm the `flags` (`LF_MODIFY_*`) legs for this shot. Returns the flags
    /// actually in effect; 0 (nothing armed) is [`LensfunError::NoLegArmed`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::NoLegArmed`] when upstream arms nothing.
    #[allow(clippy::too_many_arguments)] // Mirrors upstream's 9-parameter `Initialize`.
    pub fn initialize(
        &mut self,
        lens: &Lens<'_>,
        format: PixelFormat,
        focal: f32,
        aperture: f32,
        distance: f32,
        scale: f32,
        target: Geometry,
        flags: c_int,
        reverse: bool,
    ) -> Result<c_int, LensfunError> {
        self.initialize_raw(
            lens.as_ptr(),
            format,
            focal,
            aperture,
            distance,
            scale,
            target,
            flags,
            reverse,
        )
    }

    /// Arm the `flags` legs against an [`OwnedLens`] copy. Same contract as
    /// [`Self::initialize`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::NoLegArmed`] when upstream arms nothing.
    #[allow(clippy::too_many_arguments)] // Mirrors upstream's 9-parameter `Initialize`.
    pub fn initialize_for_owned(
        &mut self,
        lens: &OwnedLens,
        format: PixelFormat,
        focal: f32,
        aperture: f32,
        distance: f32,
        scale: f32,
        target: Geometry,
        flags: c_int,
        reverse: bool,
    ) -> Result<c_int, LensfunError> {
        self.initialize_raw(
            lens.as_ptr(),
            format,
            focal,
            aperture,
            distance,
            scale,
            target,
            flags,
            reverse,
        )
    }

    /// Shared arming behind [`Self::initialize`] and [`Self::initialize_for_owned`].
    #[allow(clippy::too_many_arguments)] // Mirrors upstream's 9-parameter `Initialize`.
    fn initialize_raw(
        &mut self,
        lens: *const ffi::lfLens,
        format: PixelFormat,
        focal: f32,
        aperture: f32,
        distance: f32,
        scale: f32,
        target: Geometry,
        flags: c_int,
        reverse: bool,
    ) -> Result<c_int, LensfunError> {
        // SAFETY: `self.raw` is live and exclusively borrowed (`&mut`, and
        // upstream's `Initialize` is non-const); `lens` is live (the caller
        // borrows it for this call).
        let armed = unsafe {
            ffi::lf_modifier_initialize(
                self.raw,
                lens,
                format.as_raw(),
                focal,
                aperture,
                distance,
                scale,
                target.as_raw(),
                flags,
                c_int::from(reverse),
            )
        };
        if armed == 0 {
            return Err(LensfunError::NoLegArmed);
        }
        Ok(armed)
    }

    /// The scale that keeps the output frame full after correction.
    pub fn auto_scale(&mut self, reverse: bool) -> f32 {
        // SAFETY: same exclusive-liveness argument as `initialize`
        // (upstream's `GetAutoScale` is non-const, hence `&mut` here too).
        unsafe { ffi::lf_modifier_get_auto_scale(self.raw, c_int::from(reverse)) }
    }

    /// Undistort a `width` x `height` coordinate block starting at
    /// `(xu, yu)`; `res` receives x/y pairs (`width*height*2` floats).
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ApplyFailed`] when the buffer is misaligned,
    /// undersized, or upstream reports failure.
    pub fn apply_geometry(
        &self,
        xu: f32,
        yu: f32,
        width: u32,
        height: u32,
        res: &mut [f32],
    ) -> Result<(), LensfunError> {
        check_aligned(res.as_ptr().cast(), "geometry")?;
        let (width_i, height_i) = checked_block(width, height, res.len(), 2, "geometry")?;
        // SAFETY: `self.raw` is live (shared use is sound: upstream marks
        // this leg `const` and documents it safe for parallel use); `res`
        // holds the required floats, 16-byte aligned (checked), borrowed for
        // the call.
        let ok = unsafe {
            ffi::lf_modifier_apply_geometry_distortion(
                self.raw,
                xu,
                yu,
                width_i,
                height_i,
                res.as_mut_ptr(),
            )
        };
        if ok == 0 {
            return Err(LensfunError::ApplyFailed { leg: "geometry" });
        }
        Ok(())
    }

    /// Per-channel coordinate block (TCA leg); `res` holds three x/y pairs
    /// per point (`width*height*6` floats).
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ApplyFailed`] when the buffer is misaligned,
    /// undersized, or upstream reports failure.
    pub fn apply_subpixel(
        &self,
        xu: f32,
        yu: f32,
        width: u32,
        height: u32,
        res: &mut [f32],
    ) -> Result<(), LensfunError> {
        check_aligned(res.as_ptr().cast(), "subpixel")?;
        let (width_i, height_i) = checked_block(width, height, res.len(), 6, "subpixel")?;
        // SAFETY: same argument as `apply_geometry` (`const` upstream leg).
        let ok = unsafe {
            ffi::lf_modifier_apply_subpixel_distortion(
                self.raw,
                xu,
                yu,
                width_i,
                height_i,
                res.as_mut_ptr(),
            )
        };
        if ok == 0 {
            return Err(LensfunError::ApplyFailed { leg: "subpixel" });
        }
        Ok(())
    }

    /// Combined TCA-plus-geometry coordinate block; layout like
    /// [`Self::apply_subpixel`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ApplyFailed`] when the buffer is misaligned,
    /// undersized, or upstream reports failure.
    pub fn apply_subpixel_geometry(
        &self,
        xu: f32,
        yu: f32,
        width: u32,
        height: u32,
        res: &mut [f32],
    ) -> Result<(), LensfunError> {
        check_aligned(res.as_ptr().cast(), "subpixel")?;
        let (width_i, height_i) = checked_block(width, height, res.len(), 6, "subpixel")?;
        // SAFETY: same argument as `apply_geometry` (`const` upstream leg).
        let ok = unsafe {
            ffi::lf_modifier_apply_subpixel_geometry_distortion(
                self.raw,
                xu,
                yu,
                width_i,
                height_i,
                res.as_mut_ptr(),
            )
        };
        if ok == 0 {
            return Err(LensfunError::ApplyFailed { leg: "subpixel" });
        }
        Ok(())
    }

    /// Vignetting leg over a packed-pixel block, in place. `pixels` is the
    /// whole frame bytes (`row_stride` bytes per row); the `width` x
    /// `height` block at `(x, y)` is corrected.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ApplyFailed`] when the buffer is misaligned,
    /// too short for the block, or upstream reports failure.
    #[allow(clippy::too_many_arguments)] // Mirrors upstream's 8-parameter `ApplyColorModification`.
    pub fn apply_color(
        &self,
        pixels: &mut [u8],
        x: f32,
        y: f32,
        width: u32,
        height: u32,
        comp_role: c_int,
        row_stride: usize,
    ) -> Result<(), LensfunError> {
        let width_i =
            c_int::try_from(width).map_err(|_| LensfunError::ApplyFailed { leg: "color" })?;
        let height_i =
            c_int::try_from(height).map_err(|_| LensfunError::ApplyFailed { leg: "color" })?;
        let stride_i =
            c_int::try_from(row_stride).map_err(|_| LensfunError::ApplyFailed { leg: "color" })?;
        check_aligned(pixels.as_ptr(), "color")?;
        // The block must fit the buffer: every touched row's full stride
        // must be inside (u64 arithmetic: adversarial dimensions must not
        // wrap the check itself). `x`/`y` need no bound check: upstream
        // (`mod-color.cpp`, `ApplyColorModification`) writes `width` pixels
        // per row starting at `pixels`, stepping `row_stride` bytes per row,
        // and folds `x`/`y` only into the radius computation (the vignetting
        // center) — offsets never widen the write range.
        let need = u64::from(height).saturating_mul(row_stride as u64);
        if need > pixels.len() as u64 {
            return Err(LensfunError::ApplyFailed { leg: "color" });
        }
        // SAFETY: live modifier (`const` leg, see `apply_geometry`); `pixels`
        // is borrowed mutably for the call, 16-byte aligned (checked), and
        // spans the block's rows at stride (checked), so the in-place writes
        // land inside the buffer; `x`/`y` only shift the radius computation.
        let ok = unsafe {
            ffi::lf_modifier_apply_color_modification(
                self.raw,
                pixels.as_mut_ptr().cast(),
                x,
                y,
                width_i,
                height_i,
                comp_role,
                stride_i,
            )
        };
        if ok == 0 {
            return Err(LensfunError::ApplyFailed { leg: "color" });
        }
        Ok(())
    }

    /// Vignetting factors over an `n` x 1 run at `(x, y)` into `out` (`4*n`
    /// floats): upstream only multiplies its factors into pixels, so the
    /// run is 0.5-filled, corrected in place, and doubled back — the grid
    /// probe's exact shape (`_lens_grid_eval`). The row stride is the true
    /// byte width (upstream passes `4*n`, unread at height 1 either way).
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::ApplyFailed`] when the buffer is misaligned,
    /// undersized, or upstream reports failure.
    pub fn sample_vignetting(
        &self,
        x: f32,
        y: f32,
        n: u32,
        out: &mut [f32],
    ) -> Result<(), LensfunError> {
        check_aligned(out.as_ptr().cast(), "vignetting")?;
        let need = u64::from(n).saturating_mul(4);
        if (out.len() as u64) < need {
            return Err(LensfunError::ApplyFailed { leg: "vignetting" });
        }
        let need =
            usize::try_from(need).map_err(|_| LensfunError::ApplyFailed { leg: "vignetting" })?;
        for v in out.iter_mut().take(need) {
            *v = 0.5;
        }
        // SAFETY: `out` is 16-byte aligned (checked) with a 4-divisible
        // prefix of `need` floats (checked), so the byte view is aligned
        // and in bounds; the single row steps no stride.
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(out.as_mut_ptr().cast::<u8>(), need * size_of::<f32>())
        };
        self.apply_color(bytes, x, y, n, 1, comp_role_rgba(), need * size_of::<f32>())?;
        for v in out.iter_mut().take(need) {
            *v *= 2.0;
        }
        Ok(())
    }
}

impl Drop for Modifier<'_> {
    fn drop(&mut self) {
        // SAFETY: `&mut` proves exclusive ownership; the pointer came from
        // `lf_modifier_new`, the call `lf_modifier_destroy` expects once.
        unsafe { ffi::lf_modifier_destroy(self.raw) };
    }
}

/// Validate a coordinate block: dimensions fit `c_int` and the buffer holds
/// `width*height*floats_per_point` floats. (Alignment is gated separately
/// by [`check_aligned`]: upstream demands 16-byte-aligned buffers — its SSE
/// legs fault or fall back to scalar otherwise — so the gate keeps the
/// conservative contract.)
fn checked_block(
    width: u32,
    height: u32,
    have: usize,
    floats_per_point: u64,
    leg: &'static str,
) -> Result<(c_int, c_int), LensfunError> {
    let failed = || LensfunError::ApplyFailed { leg };
    let width_i = c_int::try_from(width).map_err(|_| failed())?;
    let height_i = c_int::try_from(height).map_err(|_| failed())?;
    let need = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(floats_per_point);
    if (have as u64) < need {
        return Err(failed());
    }
    Ok((width_i, height_i))
}

/// 16-byte alignment gate (see [`checked_block`]).
fn check_aligned(ptr: *const u8, leg: &'static str) -> Result<(), LensfunError> {
    if !(ptr as usize).is_multiple_of(16) {
        return Err(LensfunError::ApplyFailed { leg });
    }
    Ok(())
}
