// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/lens.cc @ 0217b5f1d5
// (Copyright (C) 2009-2026 darktable developers).
// Modified for Lightamer: 2026-12-04 transcribed to Rust (parameter reading,
// `_lens_sanitize`, `reload_defaults`, the autoscale probe; the embedded
// path, OpenCL, legacy params, and the GUI are not transcribed).
//! Parameter reading, name sanitizing, and per-image defaults for `lens`.
//!
//! Upstream anchors (`src/iop/lens.cc` @ `0217b5f1d5`): params `:54-96`,
//! `_lens_sanitize` `:3782-3811`, `reload_defaults` `:3813-3931`,
//! `_get_autoscale_lf` `:1059-1102`, `_modflags_to_lensfun_mods` and the
//! projection maps `:330-380`.

use std::ffi::c_int;

use lightamer_iop_traits::{ImageInfo, PipeError, get_bool, get_float, get_int, get_text};
use lightamer_lensfun::ffi::{
    LF_MODIFY_DISTORTION, LF_MODIFY_GEOMETRY, LF_MODIFY_SCALE, LF_MODIFY_TCA, LF_MODIFY_VIGNETTING,
};
use lightamer_lensfun::{Camera, Geometry, LensfunDb, Modifier, PixelFormat};
use serde_json::{Map, Value};

/// Correction method codes (`dt_iop_lens_method_t`).
pub const METHOD_EMBEDDED_METADATA: i32 = 0;
/// Lensfun database method (the upstream default).
pub const METHOD_LENSFUN: i32 = 1;
/// Manual vignette only. Dispatch is Lensfun-vs-else by design (out-of-range
/// codes ride the vignette leg), so nothing names this; it documents the
/// code table.
#[allow(dead_code)]
pub const METHOD_ONLYVIGNETTE: i32 = 2;

/// Correction selector bits (`dt_iop_lens_modify_flag_t`).
pub const MODIFY_TCA: i32 = 1;
/// Vignetting selector bit.
pub const MODIFY_VIGNETTING: i32 = 2;
/// Distortion selector bit.
pub const MODIFY_DISTORTION: i32 = 4;

/// All three corrections (`DT_IOP_LENS_MODFLAG_ALL`).
pub const MODFLAG_ALL: i32 = 7;
/// Distortion + vignetting (the monochrome arm).
pub const MODFLAG_DIST_VIGN: i32 = 6;

/// Fixed camera/lens name capacity (`char[128]` both sides; 127 content bytes).
pub const NAME_CAP: usize = 128;

/// Normalizes a stored method (`_get_method` with no embedded channel):
/// explicit embedded falls back to Lensfun on every leg (tower ruling).
#[must_use]
pub const fn normalize_method(method: i32) -> i32 {
    if method == METHOD_EMBEDDED_METADATA {
        METHOD_LENSFUN
    } else {
        method
    }
}

/// `_modflags_to_lensfun_mods`: the selector bits plus the always-on
/// geometry/scale legs.
#[must_use]
pub const fn mods_for_flags(modify_flags: i32) -> c_int {
    let mut mods = LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE;
    if modify_flags & MODIFY_DISTORTION != 0 {
        mods |= LF_MODIFY_DISTORTION;
    }
    if modify_flags & MODIFY_VIGNETTING != 0 {
        mods |= LF_MODIFY_VIGNETTING;
    }
    if modify_flags & MODIFY_TCA != 0 {
        mods |= LF_MODIFY_TCA;
    }
    mods
}

/// `_lenstype_to_lensfun_lenstype` (exhaustive; unknown stays unknown).
#[must_use]
pub const fn map_target(raw: i32) -> Geometry {
    match raw {
        1 => Geometry::Rectilinear,
        2 => Geometry::Fisheye,
        3 => Geometry::Panoramic,
        4 => Geometry::Equirectangular,
        5 => Geometry::FisheyeOrthographic,
        6 => Geometry::FisheyeStereographic,
        7 => Geometry::FisheyeEquisolid,
        8 => Geometry::FisheyeThoby,
        _ => Geometry::Unknown,
    }
}

/// `_lenstype_from_lensfun_lenstype` (exhaustive inverse of [`map_target`]).
#[must_use]
pub const fn unmap_target(target: Geometry) -> i32 {
    match target {
        Geometry::Rectilinear => 1,
        Geometry::Fisheye => 2,
        Geometry::Panoramic => 3,
        Geometry::Equirectangular => 4,
        Geometry::FisheyeOrthographic => 5,
        Geometry::FisheyeStereographic => 6,
        Geometry::FisheyeEquisolid => 7,
        Geometry::FisheyeThoby => 8,
        Geometry::Unknown => 0,
    }
}

/// `_lens_sanitize` verbatim: cuts the lens name at the first ` or ` or ` (`
/// separator (whichever comes first); a separator at position 0 or no
/// separator keeps the whole string. Byte indices: both separators are
/// ASCII, so every cut lands on a boundary.
#[must_use]
pub fn sanitize_lens_name(input: &str) -> String {
    let or = input.find(" or ");
    let paren = input.find(" (");
    if or.is_none() && paren.is_none() {
        return input.to_owned();
    }
    // The C compares `(size_t)(found_or - orig)` with the parenthesis side
    // where a missing side is NULL: the NULL-relative subtraction wraps to
    // a huge value, so `min` picks the present side.
    let pos = or.unwrap_or(usize::MAX).min(paren.unwrap_or(usize::MAX));
    if pos > 0 {
        input[..pos].to_owned()
    } else {
        input.to_owned()
    }
}

/// `dt_strlcpy_to_fixed` into 127 content bytes: cuts at the first NUL, then
/// truncates. The truncation stops at a character boundary where upstream
/// cuts bytes (same documented deviation as `ExifStr`; names in the gates
/// are ASCII, where both agree).
#[must_use]
pub fn truncate_name(input: &str) -> String {
    let mut cut = input;
    if let Some(nul) = cut.find('\0') {
        cut = &cut[..nul];
    }
    if cut.len() > NAME_CAP - 1 {
        let mut take = NAME_CAP - 1;
        while !cut.is_char_boundary(take) {
            take -= 1;
        }
        cut = &cut[..take];
    }
    cut.to_owned()
}

/// Reads an optional tagged int: strict shape when present, `default` when
/// absent. Out-of-`i32` values refuse (method codes are small).
fn opt_int(params: &Map<String, Value>, name: &str, default: i32) -> Result<i32, PipeError> {
    if params.get(name).is_none() {
        return Ok(default);
    }
    let value = get_int(params, name)?;
    i32::try_from(value).map_err(|_| {
        PipeError::InvalidParams(format!("lens '{name}' wants an i32, found {value}"))
    })
}

/// Reads an optional tagged float: strict shape when present, `default`
/// when absent. Non-finite values refuse (exposure's `opt_float` shape).
fn opt_float(params: &Map<String, Value>, name: &str, default: f32) -> Result<f32, PipeError> {
    if params.get(name).is_none() {
        return Ok(default);
    }
    let value = get_float(params, name)? as f32;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(PipeError::InvalidParams(format!(
            "lens '{name}' wants a finite float, found {value}"
        )))
    }
}

/// Reads an optional tagged switch: strict shape when present, `default`
/// when absent.
fn opt_bool(params: &Map<String, Value>, name: &str, default: bool) -> Result<bool, PipeError> {
    if params.contains_key(name) {
        get_bool(params, name)
    } else {
        Ok(default)
    }
}

/// Reads an optional text cell: strict shape when present, `default` when
/// absent.
fn opt_text<'a>(params: &'a Map<String, Value>, name: &str, default: &'a str) -> Result<&'a str, PipeError> {
    if params.get(name).is_none() {
        return Ok(default);
    }
    get_text(params, name)
}

/// The instance parameters read and defaulted: the 17 fields the Lensfun
/// and vignette legs consume (the embedded `cor_*`/`scale_md*`/`md_version`
/// cells validate but do not travel: the commit never reads them on these
/// legs, like upstream).
#[derive(Debug, Clone)]
pub struct RawParams {
    /// Stored correction method (raw: 0 normalizes at merge time).
    pub method: i32,
    /// Stored correction selector.
    pub modify_flags: i32,
    /// Correct/distort mode (nonzero distorts).
    pub inverse: i32,
    /// Extra scale factor.
    pub scale: f32,
    /// Crop factor.
    pub crop: f32,
    /// Focal length in mm.
    pub focal: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focus distance in meters.
    pub distance: f32,
    /// Target geometry code (raw).
    pub target_geom: i32,
    /// Camera name (truncated).
    pub camera: String,
    /// Lens name (truncated).
    pub lens: String,
    /// Manual TCA override switch.
    pub tca_override: bool,
    /// Manual TCA red/blue factors.
    pub tca_r: f32,
    /// Manual TCA blue factor.
    pub tca_b: f32,
    /// Whether the params were user-set (false takes the defaults leg).
    pub has_been_set: bool,
    /// Manual vignette strength/radius/steepness.
    pub v_strength: f32,
    /// Manual vignette radius.
    pub v_radius: f32,
    /// Manual vignette steepness.
    pub v_steepness: f32,
}

/// Reads the 25 parameter cells with upstream's `$DEFAULT`/zero-init
/// fallbacks (`has_been_set` absent counts as set: the unset leg needs an
/// explicit false).
///
/// # Errors
///
/// [`PipeError::InvalidParams`] for mistyped cells, non-finite floats, or
/// out-of-`i32` codes.
pub fn read_params(params: &Map<String, Value>) -> Result<RawParams, PipeError> {
    // The embedded cells validate (shape + finite) but do not travel.
    opt_float(params, "cor_dist_ft", 1.0)?;
    opt_float(params, "cor_vig_ft", 1.0)?;
    opt_float(params, "cor_ca_r_ft", 1.0)?;
    opt_float(params, "cor_ca_b_ft", 1.0)?;
    opt_float(params, "scale_md_v1", 1.0)?;
    opt_int(params, "md_version", 0)?;
    opt_float(params, "scale_md", 1.0)?;
    Ok(RawParams {
        method: opt_int(params, "method", METHOD_LENSFUN)?,
        modify_flags: opt_int(params, "modify_flags", MODFLAG_ALL)?,
        inverse: opt_int(params, "inverse", 0)?,
        scale: opt_float(params, "scale", 1.0)?,
        crop: opt_float(params, "crop", 0.0)?,
        focal: opt_float(params, "focal", 0.0)?,
        aperture: opt_float(params, "aperture", 0.0)?,
        distance: opt_float(params, "distance", 0.0)?,
        target_geom: opt_int(params, "target_geom", 1)?,
        camera: truncate_name(opt_text(params, "camera", "")?),
        lens: truncate_name(opt_text(params, "lens", "")?),
        tca_override: opt_bool(params, "tca_override", false)?,
        tca_r: opt_float(params, "tca_r", 1.0)?,
        tca_b: opt_float(params, "tca_b", 1.0)?,
        has_been_set: opt_bool(params, "has_been_set", true)?,
        v_strength: opt_float(params, "v_strength", 0.0)?,
        v_radius: opt_float(params, "v_radius", 0.5)?,
        v_steepness: opt_float(params, "v_steepness", 0.5)?,
    })
}

/// The ten fields `reload_defaults` writes back.
#[derive(Debug, Clone)]
pub struct Defaults10 {
    /// Sanitized lens name.
    pub lens: String,
    /// Camera name (EXIF model).
    pub camera: String,
    /// Crop factor (database value on a camera hit).
    pub crop: f32,
    /// Aperture f-number (EXIF).
    pub aperture: f32,
    /// Focal length in mm (EXIF).
    pub focal: f32,
    /// Autoscale for the match (1.0 without one).
    pub scale: f32,
    /// Correction selector after the monochrome strip.
    pub modify_flags: i32,
    /// Focus distance (1000.0 when EXIF reports 0).
    pub distance: f32,
    /// Target geometry code.
    pub target_geom: i32,
    /// Correction method code.
    pub method: i32,
}

/// Fixed-lens probe: the mount's first byte is lowercase. A missing mount
/// counts as not-fixed (upstream dereferences blindly; every shipped entry
/// carries one).
fn mount_is_fixed(mount: Option<&str>) -> bool {
    mount
        .and_then(|m| m.as_bytes().first())
        .is_some_and(u8::is_ascii_lowercase)
}

/// Camera lookup that cannot fail: match strings are NUL-free by
/// construction (`ExifStr` cuts at NUL), so the only error is unreachable
/// and an empty result stands in.
fn find_cameras<'db>(
    db: &'db LensfunDb,
    maker: Option<&str>,
    model: Option<&str>,
) -> Vec<Camera<'db>> {
    db.find_cameras_ext(maker, model, 0).unwrap_or_default()
}

/// Lens lookup with the same total contract as [`find_cameras`].
fn find_lenses<'db>(
    db: &'db LensfunDb,
    camera: Option<&Camera<'_>>,
    name: &str,
) -> Vec<lightamer_lensfun::Lens<'db>> {
    db.find_lenses_ext(camera, None, Some(name), 0)
        .unwrap_or_default()
}

/// `reload_defaults` verbatim: EXIF straight through, then the two-level
/// database hit (camera → crop + scale; lens → target geometry), the
/// fixed-lens re-query legs, and the monochrome strip.
pub fn resolve_defaults(image: &ImageInfo, db: Option<&LensfunDb>) -> Defaults10 {
    let exif = &image.exif;
    let mut out = Defaults10 {
        lens: truncate_name(&sanitize_lens_name(exif.lens.as_str())),
        camera: truncate_name(exif.model.as_str()),
        crop: exif.crop,
        aperture: exif.aperture,
        focal: exif.focal_length,
        scale: 1.0,
        modify_flags: MODFLAG_ALL,
        distance: if exif.focus_distance == 0.0 {
            1000.0
        } else {
            exif.focus_distance
        },
        target_geom: 1,
        method: METHOD_LENSFUN,
    };
    let mono = image
        .raw
        .is_some_and(|raw| raw.monochrome || raw.monochrome_bayer);
    if mono {
        out.modify_flags = MODFLAG_DIST_VIGN;
    }
    // The double-empty guard (`maker[0] || model[0]`; the `model[100]`
    // truncation never touches the first byte, so the untruncated guard is
    // equivalent).
    let Some(db) = db else {
        return out;
    };
    if exif.maker.is_empty() && exif.model.is_empty() {
        return out;
    }
    let cams = find_cameras(db, Some(exif.maker.as_str()), Some(exif.model.as_str()));
    let Some(cam0) = cams.first() else {
        return out;
    };
    let mut lenses = find_lenses(db, Some(cam0), &out.lens);
    // Leg A: first query missed on a fixed-lens body → clear the name and
    // re-query.
    if lenses.is_empty() && mount_is_fixed(cam0.mount()) {
        out.lens.clear();
        lenses = find_lenses(db, Some(cam0), &out.lens);
    }
    if !lenses.is_empty() {
        // Leg B (also the direct path: an originally empty name with an
        // immediate hit skips leg A and lands here): no lens name on a
        // fixed-lens body → write back the shortest model (raw bytes, first
        // wins on ties, exactly like upstream's `strlen` scan).
        if out.lens.is_empty() && mount_is_fixed(cam0.mount()) {
            let mut best = 0usize;
            let mut best_len = usize::MAX;
            for (i, lens) in lenses.iter().enumerate() {
                // Missing models sort last (upstream would fault on them;
                // every shipped entry carries one).
                let len = lens.model_raw().map_or(usize::MAX, str::len);
                if len < best_len {
                    best_len = len;
                    best = i;
                }
            }
            out.target_geom = unmap_target(lenses[best].lens_type());
            // `best` aims at a `Some` exactly when one was seen (index 0
            // starts out, and only a strictly shorter `Some` moves it), so
            // one lookup covers the writeback with no second guard.
            if let Some(model) = lenses[best].model_raw() {
                out.lens = truncate_name(model);
            }
        } else {
            out.target_geom = unmap_target(lenses[0].lens_type());
        }
    }
    out.crop = cam0.crop_factor();
    out.scale = autoscale_for(
        db,
        cam0,
        &out.lens,
        out.crop,
        out.focal,
        out.aperture,
        out.distance,
        out.modify_flags,
        0,
        out.target_geom,
        image.width,
        image.height,
    );
    out
}

/// `_get_autoscale_lf`: the scale that keeps the frame full, through a dummy
/// modifier over the database entry (scale 1.0, mask ALL, no force, the
/// caller's inverse). Empty lens name or no match yields 1.0; a modifier
/// that cannot be built does too (unreachable: full-frame dims always fit).
#[allow(clippy::too_many_arguments)]
// Nine scalars, mirroring the dummy `data_t` the C builds inline.
pub fn autoscale_for(
    db: &LensfunDb,
    camera: &Camera<'_>,
    lens_name: &str,
    crop: f32,
    focal: f32,
    aperture: f32,
    distance: f32,
    modify_flags: i32,
    inverse: i32,
    target_geom: i32,
    full_w: u32,
    full_h: u32,
) -> f32 {
    if lens_name.is_empty() {
        return 1.0;
    }
    let lenses = find_lenses(db, Some(camera), lens_name);
    let Some(lens0) = lenses.first() else {
        return 1.0;
    };
    let Ok(mut modifier) = Modifier::new(lens0, crop, full_w, full_h) else {
        return 1.0;
    };
    // Upstream ignores the armed flags and reads the scale unconditionally.
    let _ = modifier.initialize(
        lens0,
        PixelFormat::F32,
        focal,
        aperture,
        distance,
        1.0,
        map_target(target_geom),
        mods_for_flags(modify_flags),
        inverse != 0,
    );
    modifier.auto_scale(inverse != 0)
}
