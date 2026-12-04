// SPDX-License-Identifier: GPL-3.0-or-later
//! A/B probe: the self-built static lensfun vs the Homebrew dylib.
//!
//! Both sides load the same database files (the pinned submodule snapshot)
//! and run identical modifier setups; the comparison is bit-wise. The full
//! matrix is `#[ignore]` (run explicitly for the B8-0 report); the small
//! gate runs in the normal suite. `unsafe` here only drives the
//! dynamically loaded dylib through `libloading` (the static side goes
//! through the safe wrappers); this file belongs to the same crate that
//! owns the FFI boundary.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Probe-only: raw calls into the dlopen'd Homebrew library. Same crate as
// the FFI boundary (`src/`), so the "unsafe stays in lightamer-lensfun"
// rule still holds; every block has its SAFETY note.
#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_float, c_int, c_uint, c_void};
use std::path::PathBuf;

use libloading::Library;
use lightamer_lensfun::ffi::{LF_MODIFY_DISTORTION, LF_MODIFY_GEOMETRY};
use lightamer_lensfun::{Geometry, LensfunDb, Modifier, PixelFormat, comp_role_rgba};

/// Homebrew dylib under test (missing library = skip with a notice, not a failure).
const BREW_DYLIB: &str = "/opt/homebrew/opt/lensfun/lib/liblensfun.1.dylib";

/// Probe fixtures: a prime with distortion + TCA + vignetting calibration.
const CAM_MAKER: &str = "Canon";
const CAM_MODEL: &str = "Canon EOS R5";
const LENS_NAME: &str = "Canon RF 50mm F1.8 STM";
const CROP: f32 = 1.0;
const FRAME_W: u32 = 3000;
const FRAME_H: u32 = 2000;

/// (focal, aperture, distance) configs inside the calibration ranges.
const CONFIGS: &[(f32, f32, f32)] = &[(50.0, 1.8, 10.0), (50.0, 2.5, 1000.0), (50.0, 5.0, 10.0)];

fn db_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db")
}

/// 16-byte-aligned f32 scratch (upstream's vector legs fault otherwise).
struct AlignedF32 {
    buf: Vec<f32>,
    start: usize,
    len: usize,
}

impl AlignedF32 {
    fn new(len: usize) -> Self {
        let mut buf = vec![0.0f32; len + 4];
        // Round the start forward to a 16-byte boundary (4-byte elems).
        let off = (16 - (buf.as_ptr() as usize) % 16) % 16 / 4;
        buf[off] = 0.0; // touch to keep the offset calculation live
        Self {
            buf,
            start: off,
            len,
        }
    }

    fn as_mut(&mut self) -> &mut [f32] {
        let (start, len) = (self.start, self.len);
        &mut self.buf[start..start + len]
    }

    fn as_slice(&self) -> &[f32] {
        &self.buf[self.start..self.start + self.len]
    }
}

/// 16-byte-aligned byte scratch for the color leg.
struct AlignedU8 {
    buf: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedU8 {
    fn new(len: usize) -> Self {
        let buf = vec![0u8; len + 16];
        let off = (16 - (buf.as_ptr() as usize) % 16) % 16;
        Self {
            buf,
            start: off,
            len,
        }
    }

    fn as_mut(&mut self) -> &mut [u8] {
        let (start, len) = (self.start, self.len);
        &mut self.buf[start..start + len]
    }

    fn as_slice(&self) -> &[u8] {
        &self.buf[self.start..self.start + self.len]
    }
}

/// Raw entry points resolved from the Homebrew dylib (plain fn pointers,
/// copied out of their `Symbol`s so no borrow of the `Library` escapes).
struct Brew {
    _lib: Library,
    db_new: unsafe extern "C" fn() -> *mut c_void,
    db_destroy: unsafe extern "C" fn(*mut c_void),
    db_load_directory: unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int,
    db_find_cameras_ext: unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const c_char,
        c_int,
    ) -> *mut *const c_void,
    db_find_lenses_hd: unsafe extern "C" fn(
        *const c_void,
        *const c_void,
        *const c_char,
        *const c_char,
        c_int,
    ) -> *mut *const c_void,
    free_fn: unsafe extern "C" fn(*mut c_void),
    modifier_new: unsafe extern "C" fn(*const c_void, c_float, c_int, c_int) -> *mut c_void,
    modifier_destroy: unsafe extern "C" fn(*mut c_void),
    modifier_initialize: unsafe extern "C" fn(
        *mut c_void,
        *const c_void,
        c_uint,
        c_float,
        c_float,
        c_float,
        c_float,
        c_uint,
        c_int,
        c_int,
    ) -> c_int,
    apply_geometry:
        unsafe extern "C" fn(*mut c_void, c_float, c_float, c_int, c_int, *mut c_float) -> c_int,
    apply_subpixel:
        unsafe extern "C" fn(*mut c_void, c_float, c_float, c_int, c_int, *mut c_float) -> c_int,
    apply_color: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        c_float,
        c_float,
        c_int,
        c_int,
        c_int,
        c_int,
    ) -> c_int,
}

impl Brew {
    /// Load the dylib, or return `None` (caller skips with a notice).
    fn load() -> Option<Self> {
        // SAFETY: `Library::new` only maps the file; every symbol below is
        // read with the exact C signature from `lensfun.h` 0.3.4 (same
        // declarations the safe wrappers use), so the fn pointers are valid.
        unsafe {
            let lib = Library::new(BREW_DYLIB).ok()?;
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get($name).ok()?
                };
            }
            Some(Self {
                db_new: sym!(b"lf_db_new"),
                db_destroy: sym!(b"lf_db_destroy"),
                db_load_directory: sym!(b"lf_db_load_directory"),
                db_find_cameras_ext: sym!(b"lf_db_find_cameras_ext"),
                db_find_lenses_hd: sym!(b"lf_db_find_lenses_hd"),
                free_fn: sym!(b"lf_free"),
                modifier_new: sym!(b"lf_modifier_new"),
                modifier_destroy: sym!(b"lf_modifier_destroy"),
                modifier_initialize: sym!(b"lf_modifier_initialize"),
                apply_geometry: sym!(b"lf_modifier_apply_geometry_distortion"),
                apply_subpixel: sym!(b"lf_modifier_apply_subpixel_distortion"),
                apply_color: sym!(b"lf_modifier_apply_color_modification"),
                _lib: lib,
            })
        }
    }

    /// Count find results for one query (array is freed; entries stay with the db).
    ///
    /// # Safety
    ///
    /// `array` must be NULL or a NULL-terminated find-result array owned by
    /// the caller (freed here exactly once with `lf_free`).
    unsafe fn count(&self, array: *mut *const c_void) -> usize {
        if array.is_null() {
            return 0;
        }
        let mut n = 0;
        // SAFETY: NULL-terminated pointer run per the find contract.
        while !unsafe { *array.add(n) }.is_null() {
            n += 1;
        }
        // SAFETY: find-result array, freed exactly once with `lf_free`.
        unsafe { (self.free_fn)(array.cast()) };
        n
    }

    /// First-hit entry pointer of one query (NULL when nothing matched).
    ///
    /// # Safety
    ///
    /// Same contract as [`Self::count`]; the returned entry borrows the
    /// database and must not outlive it.
    unsafe fn first_hit(&self, array: *mut *const c_void) -> *const c_void {
        if array.is_null() {
            return std::ptr::null();
        }
        // SAFETY: same array contract as `count`.
        let hit = unsafe { array.read() };
        // SAFETY: same free contract as `count`.
        unsafe { (self.free_fn)(array.cast()) };
        hit
    }
}

/// Bit-wise comparison report for one float run.
struct Cmp {
    /// Points compared.
    n: usize,
    /// Points with differing bits.
    diffs: usize,
    /// Max |a-b| over differing points.
    max_abs: f64,
    /// Max |a-b|/max(|a|,|b|,tiny) over differing points.
    max_rel: f64,
    /// Max ULP distance over differing points.
    max_ulp: u64,
}

fn cmp_f32(a: &[f32], b: &[f32]) -> Cmp {
    assert_eq!(a.len(), b.len());
    let mut out = Cmp {
        n: a.len(),
        diffs: 0,
        max_abs: 0.0,
        max_rel: 0.0,
        max_ulp: 0,
    };
    for (x, y) in a.iter().zip(b.iter()) {
        if x.to_bits() != y.to_bits() {
            out.diffs += 1;
            let (xf, yf) = (f64::from(*x), f64::from(*y));
            out.max_abs = out.max_abs.max((xf - yf).abs());
            let denom = xf.abs().max(yf.abs()).max(1e-30);
            out.max_rel = out.max_rel.max((xf - yf).abs() / denom);
            out.max_ulp = out.max_ulp.max(ulp_dist(*x, *y));
        }
    }
    out
}

/// ULP distance for same-sign finite floats (huge otherwise, exact enough
/// to tell "1 ULP" from "real divergence").
fn ulp_dist(a: f32, b: f32) -> u64 {
    // Bit reinterpret (not a value cast): sign-magnitude ordering needs i32.
    let (mut x, mut y) = (
        i32::from_ne_bytes(a.to_bits().to_ne_bytes()),
        i32::from_ne_bytes(b.to_bits().to_ne_bytes()),
    );
    if (x < 0) != (y < 0) || !a.is_finite() || !b.is_finite() {
        return u64::MAX;
    }
    if x < 0 {
        x = i32::MIN - x;
        y = i32::MIN - y;
    }
    u64::from(x.abs_diff(y))
}

/// Run one config on both sides over the same blocks; return the three legs'
/// comparisons (geometry, subpixel, color) plus the armed-flags pair.
fn run_config(
    brew: &Brew,
    brew_lens: *const c_void,
    statik: &LensfunDb,
    blocks: &[(f32, f32, u32, u32)],
    color_w: u32,
    color_h: u32,
    config: (f32, f32, f32),
) -> (Vec<Cmp>, Vec<Cmp>, Cmp, (c_int, c_int)) {
    const FLAGS: c_int = 0x0000_0001 | 0x0000_0002 | 0x0000_0008; // TCA|VIGNETTING|DISTORTION
    let (focal, aperture, distance) = config;

    // Static side through the safe wrappers.
    let cams = statik
        .find_cameras(Some(CAM_MAKER), Some(CAM_MODEL))
        .unwrap();
    let lenses = statik
        .find_lenses(Some(&cams[0]), None, Some(LENS_NAME))
        .unwrap();
    let mut ours = Modifier::new(&lenses[0], CROP, FRAME_W, FRAME_H).unwrap();
    let ours_armed = ours
        .initialize(
            &lenses[0],
            PixelFormat::F32,
            focal,
            aperture,
            distance,
            1.0,
            Geometry::Rectilinear,
            FLAGS,
            false,
        )
        .unwrap();

    // Brew side through raw calls (same inputs, same database files).
    // SAFETY: `brew_lens` is live (found above on the brew db, which outlives
    // this call); all pointers outlive their calls; scratch is 16-byte
    // aligned and sized per the apply contracts.
    let (fw, fh) = (
        c_int::try_from(FRAME_W).unwrap(),
        c_int::try_from(FRAME_H).unwrap(),
    );
    // SAFETY: `brew_lens` is live on the brew db (outlives this call);
    // the fresh modifier is NULL-checked and destroyed inside `run_config`.
    let (brew_mod, brew_armed) = unsafe {
        let m = (brew.modifier_new)(brew_lens, CROP, fw, fh);
        assert!(!m.is_null());
        // format=3 (F32), targeom=1 (rectilinear): same values the safe
        // wrapper sends (`PixelFormat::F32`, `Geometry::Rectilinear`).
        let armed = (brew.modifier_initialize)(
            m, brew_lens, 3, focal, aperture, distance, 1.0, 1, FLAGS, 0,
        );
        (m, armed)
    };

    let mut geos = Vec::new();
    let mut subs = Vec::new();
    for (xu, yu, w, h) in blocks {
        let (xu, yu, w, h) = (*xu, *yu, *w, *h);
        let (w_i, h_i) = (c_int::try_from(w).unwrap(), c_int::try_from(h).unwrap());
        let mut ours_g = AlignedF32::new(w as usize * h as usize * 2);
        ours.apply_geometry(xu, yu, w, h, ours_g.as_mut()).unwrap();
        let mut ours_s = AlignedF32::new(w as usize * h as usize * 6);
        ours.apply_subpixel(xu, yu, w, h, ours_s.as_mut()).unwrap();
        let mut brew_g = AlignedF32::new(w as usize * h as usize * 2);
        let mut brew_s = AlignedF32::new(w as usize * h as usize * 6);
        // SAFETY: live modifier; both scratch buffers are 16-byte aligned
        // and hold exactly their leg's floats; borrowed for the calls.
        unsafe {
            assert_ne!(
                (brew.apply_geometry)(brew_mod, xu, yu, w_i, h_i, brew_g.as_mut().as_mut_ptr()),
                0
            );
            assert_ne!(
                (brew.apply_subpixel)(brew_mod, xu, yu, w_i, h_i, brew_s.as_mut().as_mut_ptr()),
                0
            );
        }
        geos.push(cmp_f32(ours_g.as_slice(), brew_g.as_slice()));
        subs.push(cmp_f32(ours_s.as_slice(), brew_s.as_slice()));
    }

    // Color leg over a deterministic F32 RGBA frame.
    let stride = color_w as usize * 16;
    let mut ours_px = AlignedU8::new(stride * color_h as usize);
    fill_frame(ours_px.as_mut(), color_w, color_h);
    let mut brew_px = AlignedU8::new(stride * color_h as usize);
    brew_px.as_mut().copy_from_slice(ours_px.as_slice());
    ours.apply_color(
        ours_px.as_mut(),
        0.0,
        0.0,
        color_w,
        color_h,
        comp_role_rgba(),
        stride,
    )
    .unwrap();
    // SAFETY: live modifier; the frame buffer is 16-byte aligned and
    // spans the block's rows at stride; borrowed mutably for the call.
    unsafe {
        assert_ne!(
            (brew.apply_color)(
                brew_mod,
                brew_px.as_mut().as_mut_ptr().cast(),
                0.0,
                0.0,
                c_int::try_from(color_w).unwrap(),
                c_int::try_from(color_h).unwrap(),
                comp_role_rgba(),
                c_int::try_from(stride).unwrap(),
            ),
            0
        );
        (brew.modifier_destroy)(brew_mod);
    }
    let color = cmp_bytes(ours_px.as_slice(), brew_px.as_slice());

    (geos, subs, color, (ours_armed, brew_armed))
}

/// Deterministic frame fill: a gradient that exercises the full 0..1 range.
// Alignment is established by `AlignedU8` and re-checked in the SAFETY note
// below; the lint cannot see through the constructor.
#[allow(clippy::cast_ptr_alignment)]
fn fill_frame(px: &mut [u8], w: u32, h: u32) {
    // SAFETY: `px` is 16-byte aligned with a 4-divisible length (both
    // guaranteed by `AlignedU8`), so the float view is aligned and in bounds.
    let floats =
        unsafe { std::slice::from_raw_parts_mut(px.as_mut_ptr().cast::<f32>(), px.len() / 4) };
    for y in 0..h as usize {
        for x in 0..w as usize {
            let base = (y * w as usize + x) * 4;
            let t = f32::from(u8::try_from((x * 7 + y * 13) % 251).unwrap()) / 255.0 + 0.125;
            floats[base] = t;
            floats[base + 1] = 1.0 - t * 0.5;
            floats[base + 2] = t * t + 0.25;
            floats[base + 3] = 1.0;
        }
    }
}

fn cmp_bytes(a: &[u8], b: &[u8]) -> Cmp {
    assert_eq!(a.len(), b.len());
    let mut diffs = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        if x != y {
            diffs += 1;
        }
    }
    // Byte view: report diffs over the float count for a comparable scale.
    Cmp {
        n: a.len() / 4,
        diffs,
        max_abs: if diffs == 0 { 0.0 } else { f64::NAN },
        max_rel: if diffs == 0 { 0.0 } else { f64::NAN },
        max_ulp: if diffs == 0 { 0 } else { u64::MAX },
    }
}

/// Match-result comparison: same queries, both sides, counts must agree.
fn match_counts(
    brew: &Brew,
    brew_db: *mut c_void,
    statik: &LensfunDb,
) -> Vec<(String, usize, usize)> {
    let queries = [
        (Some(CAM_MAKER), Some(CAM_MODEL)),
        (Some("SONY"), Some("ILCE-7RM5")),
        (Some("NIKON"), Some("Nikon Z 8")),
        (None, Some("EOS")),
        (Some("NoSuchMaker"), Some("NoSuchModel")),
    ];
    let mut out = Vec::new();
    for (maker, model) in queries {
        let ours = statik.find_cameras(maker, model).unwrap().len();
        let cm = maker.map(|s| CString::new(s).unwrap());
        let co = model.map(|s| CString::new(s).unwrap());
        // SAFETY: `brew_db` is live; C strings outlive the call; the array
        // is drained by `count` (NULL-safe, freed once).
        let theirs = unsafe {
            let arr = (brew.db_find_cameras_ext)(
                brew_db,
                cm.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                co.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                1,
            );
            brew.count(arr)
        };
        out.push((format!("{maker:?}/{model:?}"), ours, theirs));
    }
    // Lens queries against the first EOS R5 hit on each side.
    let lens_queries = [
        (None, Some(LENS_NAME)),
        (Some("Canon"), Some("RF 50")),
        (None, Some("NoSuchLens")),
    ];
    for (maker, name) in lens_queries {
        let cams = statik
            .find_cameras(Some(CAM_MAKER), Some(CAM_MODEL))
            .unwrap();
        let ours = statik
            .find_lenses(Some(&cams[0]), maker, name)
            .unwrap()
            .len();
        let cm = maker.map(|s| CString::new(s).unwrap());
        let cn = name.map(|s| CString::new(s).unwrap());
        let cam_m = CString::new(CAM_MAKER).unwrap();
        let cam_o = CString::new(CAM_MODEL).unwrap();
        // SAFETY: `brew_db` is live; C strings outlive the calls; both
        // arrays are drained (`first_hit`/`count`, NULL-safe, freed once);
        // `cam_hit` (maybe NULL) is a legal scoping argument.
        let theirs = unsafe {
            let cam_arr = (brew.db_find_cameras_ext)(brew_db, cam_m.as_ptr(), cam_o.as_ptr(), 1);
            let cam_hit = brew.first_hit(cam_arr);
            let arr = (brew.db_find_lenses_hd)(
                brew_db,
                cam_hit,
                cm.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                cn.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
                1,
            );
            brew.count(arr)
        };
        out.push((format!("lens {maker:?}/{name:?}"), ours, theirs));
    }
    out
}

/// Open the brew db on the same files; returns (db, first-hit lens).
fn open_brew(brew: &Brew) -> (*mut c_void, *const c_void) {
    let dir = CString::new(db_dir().to_string_lossy().into_owned()).unwrap();
    let cam_m = CString::new(CAM_MAKER).unwrap();
    let cam_o = CString::new(CAM_MODEL).unwrap();
    let lens_n = CString::new(LENS_NAME).unwrap();
    // SAFETY: fresh db (NULL-checked); C strings outlive the calls; both
    // arrays are drained by `first_hit`; the lens outlives this function
    // via the returned db pointer (caller destroys both at the end).
    unsafe {
        let db = (brew.db_new)();
        assert!(!db.is_null());
        assert_ne!((brew.db_load_directory)(db, dir.as_ptr()), 0);
        let cam_arr = (brew.db_find_cameras_ext)(db, cam_m.as_ptr(), cam_o.as_ptr(), 1);
        let cam_hit = brew.first_hit(cam_arr);
        assert!(!cam_hit.is_null());
        let lens_arr = (brew.db_find_lenses_hd)(db, cam_hit, std::ptr::null(), lens_n.as_ptr(), 1);
        let lens_hit = brew.first_hit(lens_arr);
        assert!(!lens_hit.is_null());
        (db, lens_hit)
    }
}

fn open_static() -> LensfunDb {
    let mut db = LensfunDb::open().unwrap();
    db.load_dir(&db_dir()).unwrap();
    db
}

fn total(c: &[Cmp]) -> (usize, usize) {
    (c.iter().map(|x| x.n).sum(), c.iter().map(|x| x.diffs).sum())
}

/// Geometry-leg bound: our strict build (`-ffp-contract=off`) vs Homebrew's
/// default-contract build differ on ~1% of geometry points (attributed: the
/// compiler-default rebuild is bit-identical, see B80-REPORT). The gate pins
/// the measured envelope (config0: 108/8704, `max_abs` 2.403e-4, `max_rel`
/// 4.902e-3) with headroom, so a real build/ABI/source breakage still trips.
fn assert_geom_bound(tag: &str, geos: &[Cmp]) {
    let (n, d) = total(geos);
    let max_abs = geos.iter().map(|c| c.max_abs).fold(0.0, f64::max);
    let max_rel = geos.iter().map(|c| c.max_rel).fold(0.0, f64::max);
    assert!(
        d * 100 <= n * 2,
        "{tag}: geometry diff rate {d}/{n} exceeds 2%"
    );
    assert!(
        max_abs <= 5e-4,
        "{tag}: geometry max_abs {max_abs:.3e} exceeds 5e-4"
    );
    assert!(
        max_rel <= 1e-2,
        "{tag}: geometry max_rel {max_rel:.3e} exceeds 1e-2"
    );
}

#[test]
fn homebrew_parity_gate_small() {
    let Some(brew) = Brew::load() else {
        eprintln!("SKIP: {BREW_DYLIB} absent ({})", std::env::consts::OS);
        return;
    };
    let statik = open_static();
    let (brew_db, brew_lens) = open_brew(&brew);
    // 8x8 block, one config, all three legs.
    let (geos, subs, color, (ours_armed, brew_armed)) = run_config(
        &brew,
        brew_lens,
        &statik,
        &[(0.0, 0.0, 8, 8)],
        8,
        8,
        CONFIGS[0],
    );
    assert_eq!(ours_armed, brew_armed, "armed flags differ");
    assert_eq!(ours_armed & 0x0B, 0x0B, "all three legs must arm");
    assert_geom_bound("small", &geos);
    let (n, d) = total(&subs);
    assert_eq!(d, 0, "subpixel diffs {d}/{n}");
    assert_eq!(
        color.diffs, 0,
        "color byte diffs {}/{}",
        color.diffs, color.n
    );
    for (q, ours, theirs) in match_counts(&brew, brew_db, &statik) {
        assert_eq!(ours, theirs, "match counts differ for {q}");
    }
    // SAFETY: `brew_db` came from `open_brew` (live, caller-owned);
    // destroyed here exactly once, after its last use above.
    unsafe {
        (brew.db_destroy)(brew_db);
    }
}

/// Fisheye-to-rectilinear geometry arm: pins the `lfLensType` enum mapping
/// (E1: `LF_UNKNOWN=0` sits before `LF_RECTILINEAR=1`). A shifted mapping
/// sends `UNKNOWN` as the target and the GEOMETRY leg never arms, so this
/// test fails loudly instead of masking like the rectilinear-only matrix.
#[test]
fn geometry_target_mapping_fisheye() {
    let Some(brew) = Brew::load() else {
        eprintln!("SKIP: {BREW_DYLIB} absent");
        return;
    };
    let statik = open_static();
    let cams = statik
        .find_cameras(Some("Canon"), Some("Canon EOS 5D Mark IV"))
        .unwrap();
    assert!(!cams.is_empty(), "5D Mark IV must be found");
    let lenses = statik
        .find_lenses(
            Some(&cams[0]),
            None,
            Some("Canon EF 8-15mm f/4L Fisheye USM"),
        )
        .unwrap();
    assert!(!lenses.is_empty(), "EF 8-15 fisheye must be found");
    let mut ours = Modifier::new(&lenses[0], 1.0, FRAME_W, FRAME_H).unwrap();
    let ours_armed = ours
        .initialize(
            &lenses[0],
            PixelFormat::F32,
            8.0,
            4.0,
            10.0,
            1.0,
            Geometry::Rectilinear,
            LF_MODIFY_GEOMETRY | LF_MODIFY_DISTORTION,
            false,
        )
        .unwrap();
    assert_ne!(
        ours_armed & LF_MODIFY_GEOMETRY,
        0,
        "GEOMETRY must arm for fisheye->rectilinear (ours_armed={ours_armed:#x})"
    );
    // Same arm on the brew side, then one 8x8 geometry block both sides.
    let cam_m = CString::new("Canon").unwrap();
    let cam_o = CString::new("Canon EOS 5D Mark IV").unwrap();
    let lens_n = CString::new("Canon EF 8-15mm f/4L Fisheye USM").unwrap();
    let dir = CString::new(db_dir().to_string_lossy().into_owned()).unwrap();
    // SAFETY: fresh brew db on the same files; find results are drained
    // per the array contract; the lens outlives the modifier below.
    let (brew_db, brew_lens) = unsafe {
        let db = (brew.db_new)();
        assert!(!db.is_null());
        assert_ne!((brew.db_load_directory)(db, dir.as_ptr()), 0);
        let cam_arr = (brew.db_find_cameras_ext)(db, cam_m.as_ptr(), cam_o.as_ptr(), 1);
        let cam_hit = brew.first_hit(cam_arr);
        assert!(!cam_hit.is_null());
        let lens_arr = (brew.db_find_lenses_hd)(db, cam_hit, std::ptr::null(), lens_n.as_ptr(), 1);
        let lens_hit = brew.first_hit(lens_arr);
        assert!(!lens_hit.is_null());
        (db, lens_hit)
    };
    let fw = c_int::try_from(FRAME_W).unwrap();
    let fh = c_int::try_from(FRAME_H).unwrap();
    // SAFETY: `brew_lens` is live on `brew_db` (both alive through this
    // test); the modifier is destroyed before the db at the end.
    let (brew_mod, brew_armed) = unsafe {
        let m = (brew.modifier_new)(brew_lens, 1.0, fw, fh);
        assert!(!m.is_null());
        let armed = (brew.modifier_initialize)(
            m,
            brew_lens,
            3,
            8.0,
            4.0,
            10.0,
            1.0,
            1,
            LF_MODIFY_GEOMETRY | LF_MODIFY_DISTORTION,
            0,
        );
        (m, armed)
    };
    assert_eq!(ours_armed, brew_armed, "fisheye armed flags differ");
    let mut ours_g = AlignedF32::new(8 * 8 * 2);
    ours.apply_geometry(0.0, 0.0, 8, 8, ours_g.as_mut())
        .unwrap();
    let mut brew_g = AlignedF32::new(8 * 8 * 2);
    // SAFETY: live modifier; scratch is 16-byte aligned and holds 8x8x2
    // floats; borrowed for the call. Modifier destroyed before its db,
    // db destroyed here exactly once (caller-owned from above).
    unsafe {
        assert_ne!(
            (brew.apply_geometry)(brew_mod, 0.0, 0.0, 8, 8, brew_g.as_mut().as_mut_ptr()),
            0
        );
        (brew.modifier_destroy)(brew_mod);
        (brew.db_destroy)(brew_db);
    }
    let cmp = cmp_f32(ours_g.as_slice(), brew_g.as_slice());
    // Strict-build envelope for the projection-conversion path (measured
    // 12/128, max_abs 6.104e-5; the default-flag rebuild is bit-identical,
    // so this is the same fp-contract attribution as the prime matrix).
    assert!(
        cmp.diffs <= 16 && cmp.max_abs <= 2e-4,
        "fisheye geometry outside the strict-build envelope: {}/{} max_abs={:.3e}",
        cmp.diffs,
        cmp.n,
        cmp.max_abs
    );
}

#[test]
#[ignore = "full A/B matrix; run explicitly with --ignored for the adoption report"]
fn homebrew_parity_probe_full() {
    let Some(brew) = Brew::load() else {
        eprintln!("SKIP: {BREW_DYLIB} absent");
        return;
    };
    let statik = open_static();
    let (brew_db, brew_lens) = open_brew(&brew);
    // 64x64 uniform grid + four corner blocks (edge-dense).
    let mut blocks = vec![(0.0, 0.0, 64u32, 64u32)];
    for (cx, cy) in [(0.0, 0.0), (2936.0, 0.0), (0.0, 1936.0), (2936.0, 1936.0)] {
        blocks.push((cx, cy, 8, 8));
    }
    for (i, config) in CONFIGS.iter().enumerate() {
        let (geos, subs, color, (ours_armed, brew_armed)) =
            run_config(&brew, brew_lens, &statik, &blocks, 64, 64, *config);
        let (gn, gd) = total(&geos);
        let (sn, sd) = total(&subs);
        println!(
            "config{i} f={} a={} d={}: armed ours={ours_armed:#x} brew={brew_armed:#x} | \
             geom {gd}/{gn} max_abs={:.3e} max_rel={:.3e} max_ulp={} | \
             sub {sd}/{sn} max_abs={:.3e} max_rel={:.3e} max_ulp={} | \
             color bytes {}/{}",
            config.0,
            config.1,
            config.2,
            geos.iter().map(|c| c.max_abs).fold(0.0, f64::max),
            geos.iter().map(|c| c.max_rel).fold(0.0, f64::max),
            geos.iter().map(|c| c.max_ulp).max().unwrap_or(0),
            subs.iter().map(|c| c.max_abs).fold(0.0, f64::max),
            subs.iter().map(|c| c.max_rel).fold(0.0, f64::max),
            subs.iter().map(|c| c.max_ulp).max().unwrap_or(0),
            color.diffs,
            color.n * 4,
        );
        assert_eq!(ours_armed, brew_armed, "config{i}: armed flags differ");
        assert_geom_bound(&format!("config{i}"), &geos);
        assert_eq!(sd, 0, "config{i}: subpixel diffs");
        assert_eq!(color.diffs, 0, "config{i}: color byte diffs");
    }
    for (q, ours, theirs) in match_counts(&brew, brew_db, &statik) {
        println!("match {q}: static={ours} brew={theirs}");
        assert_eq!(ours, theirs, "match counts differ for {q}");
    }
    // SAFETY: `brew_db` came from `open_brew` (live, caller-owned);
    // destroyed here exactly once, after its last use above.
    unsafe {
        (brew.db_destroy)(brew_db);
    }
}
