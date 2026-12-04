// SPDX-License-Identifier: GPL-3.0-or-later
//! Raw FFI declarations for the lensfun C API (`lensfun.h`, 0.3.4).
//!
//! Only the functions the correction path needs are declared (database
//! load/find plus modifier create/initialize/apply). Lensfun objects are
//! opaque here on purpose: the structs' fields are read by C callers
//! directly, but this crate never copies their layout, so a future lensfun
//! re-pin cannot silently desynchronize us. All calls happen through the
//! safe wrappers in [`crate::db`] and [`crate::modifier`]; every `unsafe`
//! block there carries a `SAFETY` comment naming the contract it upholds.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_float, c_int, c_uint, c_void};

// --- Opaque object types: never dereferenced, never laid out. ---

/// Opaque lensfun database object (`lfDatabase`).
pub enum lfDatabase {}
/// Opaque lensfun camera entry (`lfCamera`), owned by its database.
pub enum lfCamera {}
/// Opaque lensfun lens entry (`lfLens`), owned by its database.
pub enum lfLens {}
/// Opaque lensfun correction modifier (`lfModifier`), owned by us.
pub enum lfModifier {}

// --- `lfError` codes (`lensfun.h`, `enum lfError`). ---

/// `LF_NO_ERROR`: the call succeeded.
pub const LF_NO_ERROR: c_int = 0;
/// `LF_WRONG_FORMAT`: the XML data has the wrong format.
pub const LF_WRONG_FORMAT: c_int = 1;
/// `LF_NO_DATABASE`: no database could be loaded.
pub const LF_NO_DATABASE: c_int = 2;

// --- `LF_MODIFY_*` correction selector flags. ---

/// `LF_MODIFY_TCA`: transverse chromatic aberration leg.
pub const LF_MODIFY_TCA: c_int = 0x0000_0001;
/// `LF_MODIFY_VIGNETTING`: vignetting leg.
pub const LF_MODIFY_VIGNETTING: c_int = 0x0000_0002;
/// `LF_MODIFY_DISTORTION`: geometric distortion leg.
pub const LF_MODIFY_DISTORTION: c_int = 0x0000_0008;
/// `LF_MODIFY_GEOMETRY`: projection-transform leg.
pub const LF_MODIFY_GEOMETRY: c_int = 0x0000_0010;
/// `LF_MODIFY_SCALE`: extra-resize leg.
pub const LF_MODIFY_SCALE: c_int = 0x0000_0020;
/// `LF_MODIFY_ALL`: every correction available.
pub const LF_MODIFY_ALL: c_int = !0;

// --- `lfPixelFormat` (`enum lfPixelFormat`). ---

/// `LF_PF_U8`: unsigned 8-bit R,G,B.
pub const LF_PF_U8: c_uint = 0;
/// `LF_PF_U16`: unsigned 16-bit R,G,B.
pub const LF_PF_U16: c_uint = 1;
/// `LF_PF_U32`: unsigned 32-bit R,G,B.
pub const LF_PF_U32: c_uint = 2;
/// `LF_PF_F32`: 32-bit floating-point R,G,B.
pub const LF_PF_F32: c_uint = 3;
/// `LF_PF_F64`: 64-bit floating-point R,G,B.
pub const LF_PF_F64: c_uint = 4;

// --- `lfLensType` (`enum lfLensType`; starts at `LF_UNKNOWN = 0`). ---

/// `LF_UNKNOWN`: unknown lens type (zero value of the enum).
pub const LF_UNKNOWN: c_uint = 0;
/// `LF_RECTILINEAR`: rectilinear projection.
pub const LF_RECTILINEAR: c_uint = 1;
/// `LF_FISHEYE`: generic fisheye projection.
pub const LF_FISHEYE: c_uint = 2;
/// `LF_PANORAMIC`: panoramic projection.
pub const LF_PANORAMIC: c_uint = 3;
/// `LF_EQUIRECTANGULAR`: equirectangular projection.
pub const LF_EQUIRECTANGULAR: c_uint = 4;
/// `LF_FISHEYE_ORTHOGRAPHIC`: orthographic fisheye.
pub const LF_FISHEYE_ORTHOGRAPHIC: c_uint = 5;
/// `LF_FISHEYE_STEREOGRAPHIC`: stereographic fisheye.
pub const LF_FISHEYE_STEREOGRAPHIC: c_uint = 6;
/// `LF_FISHEYE_EQUISOLID`: equisolid fisheye.
pub const LF_FISHEYE_EQUISOLID: c_uint = 7;
/// `LF_FISHEYE_THOBY`: Thoby fisheye.
pub const LF_FISHEYE_THOBY: c_uint = 8;

// --- `LF_SEARCH_*` fuzzy-match flags for the `find` calls. ---

/// `LF_SEARCH_LOOSE`: loose (substring-tolerant) matching.
pub const LF_SEARCH_LOOSE: c_int = 1;
/// `LF_SEARCH_SORT_AND_UNIQUIFY`: sort results and drop duplicates.
pub const LF_SEARCH_SORT_AND_UNIQUIFY: c_int = 2;

unsafe extern "C" {
    // --- Database lifetime and loading. ---

    /// `lf_db_new`: allocate an empty database.
    pub fn lf_db_new() -> *mut lfDatabase;
    /// `lf_db_destroy`: free the database and every entry it owns.
    pub fn lf_db_destroy(db: *mut lfDatabase);
    /// `lf_db_load_directory`: load every `*.xml` in `dirname` (0 on
    /// failure, nonzero when at least one file loaded).
    pub fn lf_db_load_directory(db: *mut lfDatabase, dirname: *const c_char) -> c_int;
    /// `lf_db_load_data`: parse one XML document from memory.
    pub fn lf_db_load_data(
        db: *mut lfDatabase,
        errcontext: *const c_char,
        data: *const c_char,
        data_size: usize,
    ) -> c_int;
    /// `lf_free`: release a heap block the library returned (find-result
    /// arrays; the entries themselves stay owned by the database).
    pub fn lf_free(data: *mut c_void);

    // --- Database lookup. Both return a NULL-terminated array owned by the
    // caller (free with `lf_free`), or NULL when nothing matched. ---

    /// `lf_db_find_cameras_ext`: fuzzy camera lookup.
    pub fn lf_db_find_cameras_ext(
        db: *const lfDatabase,
        maker: *const c_char,
        model: *const c_char,
        sflags: c_int,
    ) -> *mut *const lfCamera;
    /// `lf_db_find_lenses_hd`: fuzzy lens lookup, optionally scoped to a camera.
    pub fn lf_db_find_lenses_hd(
        db: *const lfDatabase,
        camera: *const lfCamera,
        maker: *const c_char,
        lens: *const c_char,
        sflags: c_int,
    ) -> *mut *const lfLens;

    // --- Modifier lifetime, setup, and application. ---

    /// `lf_modifier_new`: create a modifier for `lens` at `crop` over a
    /// `width` x `height` frame.
    pub fn lf_modifier_new(
        lens: *const lfLens,
        crop: c_float,
        width: c_int,
        height: c_int,
    ) -> *mut lfModifier;
    /// `lf_modifier_destroy`: free the modifier.
    pub fn lf_modifier_destroy(modifier: *mut lfModifier);
    /// `lf_modifier_initialize`: arm the `flags` legs; returns the flags
    /// actually in effect (0 when nothing could be armed).
    #[allow(clippy::too_many_arguments)]
    pub fn lf_modifier_initialize(
        modifier: *mut lfModifier,
        lens: *const lfLens,
        format: c_uint,
        focal: c_float,
        aperture: c_float,
        distance: c_float,
        scale: c_float,
        targeom: c_uint,
        flags: c_int,
        reverse: c_int,
    ) -> c_int;
    /// `lf_modifier_get_auto_scale`: the scale that keeps the output frame full.
    pub fn lf_modifier_get_auto_scale(modifier: *mut lfModifier, reverse: c_int) -> c_float;
    /// `lf_modifier_apply_geometry_distortion`: undistort a coordinate run
    /// (`width` x `height` points from `(xu, yu)` into `res` as x/y pairs).
    pub fn lf_modifier_apply_geometry_distortion(
        modifier: *mut lfModifier,
        xu: c_float,
        yu: c_float,
        width: c_int,
        height: c_int,
        res: *mut c_float,
    ) -> c_int;
    /// `lf_modifier_apply_subpixel_distortion`: per-channel coordinate run
    /// (TCA leg; `res` holds three x/y pairs per point).
    pub fn lf_modifier_apply_subpixel_distortion(
        modifier: *mut lfModifier,
        xu: c_float,
        yu: c_float,
        width: c_int,
        height: c_int,
        res: *mut c_float,
    ) -> c_int;
    /// `lf_modifier_apply_subpixel_geometry_distortion`: combined TCA plus
    /// geometry coordinate run.
    pub fn lf_modifier_apply_subpixel_geometry_distortion(
        modifier: *mut lfModifier,
        xu: c_float,
        yu: c_float,
        width: c_int,
        height: c_int,
        res: *mut c_float,
    ) -> c_int;
    /// `lf_modifier_apply_color_modification`: vignetting leg over a pixel run.
    #[allow(clippy::too_many_arguments)]
    pub fn lf_modifier_apply_color_modification(
        modifier: *mut lfModifier,
        pixels: *mut c_void,
        x: c_float,
        y: c_float,
        width: c_int,
        height: c_int,
        comp_role: c_int,
        row_stride: c_int,
    ) -> c_int;
}
