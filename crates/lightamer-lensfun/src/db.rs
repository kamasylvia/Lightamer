// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe wrapper over the lensfun database: loading plus camera/lens lookup.
//!
//! [`LensfunDb`] owns one `lfDatabase` (RAII: drop destroys it). Lookups
//! return [`Camera`] / [`Lens`] handles that borrow the database, so the
//! database cannot be destroyed while a handle is alive. Handles are the
//! only way [`crate::modifier::Modifier`] receives a lens.

use std::ffi::{CStr, CString, c_char, c_int};
use std::fmt;
use std::marker::PhantomData;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::ffi;
use crate::modifier::Geometry;

/// Errors from the lensfun database and modifier wrappers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LensfunError {
    /// A path or match string contained an interior NUL byte.
    InteriorNul {
        /// What was being converted (path, maker, model, lens name).
        what: &'static str,
    },
    /// `lf_db_new` returned NULL (out of memory).
    AllocFailed,
    /// `lf_db_load_directory` loaded nothing from the directory.
    LoadDirectoryFailed,
    /// `lf_db_load_data` rejected the XML (`LF_WRONG_FORMAT`).
    WrongFormat,
    /// A load call reported `LF_NO_DATABASE`.
    NoDatabase,
    /// A lensfun call returned a negative `-errno` code.
    Errno(i32),
    /// An unrecognized positive `lfError` code.
    UnknownErrorCode(i32),
    /// `lf_lens_new` returned NULL (out of memory).
    LensAllocFailed,
    /// `lf_modifier_new` returned NULL (out of memory).
    ModifierAllocFailed,
    /// `lf_modifier_initialize` armed no leg (returned 0 flags).
    NoLegArmed,
    /// A modifier `apply_*` call reported failure.
    ApplyFailed {
        /// Which leg (`"geometry"`, `"subpixel"`, `"color"`).
        leg: &'static str,
    },
}

impl fmt::Display for LensfunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InteriorNul { what } => write!(f, "lensfun: {what} contains an interior NUL"),
            Self::AllocFailed => write!(f, "lensfun: lf_db_new returned NULL"),
            Self::LoadDirectoryFailed => {
                write!(f, "lensfun: lf_db_load_directory loaded nothing")
            }
            Self::WrongFormat => write!(f, "lensfun: XML rejected (LF_WRONG_FORMAT)"),
            Self::NoDatabase => write!(f, "lensfun: no database (LF_NO_DATABASE)"),
            Self::Errno(code) => write!(f, "lensfun: -errno {code}"),
            Self::UnknownErrorCode(code) => write!(f, "lensfun: unknown lfError {code}"),
            Self::LensAllocFailed => write!(f, "lensfun: lf_lens_new returned NULL"),
            Self::ModifierAllocFailed => write!(f, "lensfun: lf_modifier_new returned NULL"),
            Self::NoLegArmed => write!(f, "lensfun: initialize armed no leg"),
            Self::ApplyFailed { leg } => write!(f, "lensfun: apply_{leg} reported failure"),
        }
    }
}

impl std::error::Error for LensfunError {}

/// Map an `lfError` return into `Ok(())` or the named variant.
fn check_lferror(code: i32) -> Result<(), LensfunError> {
    match code {
        c if c == ffi::LF_NO_ERROR => Ok(()),
        c if c == ffi::LF_WRONG_FORMAT => Err(LensfunError::WrongFormat),
        c if c == ffi::LF_NO_DATABASE => Err(LensfunError::NoDatabase),
        c if c < 0 => Err(LensfunError::Errno(c)),
        c => Err(LensfunError::UnknownErrorCode(c)),
    }
}

/// A lensfun camera/lens database.
///
/// RAII: drop destroys the underlying `lfDatabase` (which also frees every
/// entry it owns; handles borrow the database so they cannot outlive it).
///
/// Loads take `&mut`: a second load frees and replaces duplicate entries
/// (upstream's `_lf_ptr_array_insert_unique` destroys compare-equal
/// neighbors), so loading must never alias a live [`Camera`] / [`Lens`]
/// handle — the borrow checker enforces that. Finds take `&self` behind an
/// internal mutex, mirroring upstream's own consumer (darktable serializes
/// all database access behind its global plugin lock).
pub struct LensfunDb {
    /// Never NULL after construction; guarded so concurrent `&self` finds
    /// are serialized exactly like upstream's consumers do it.
    inner: Mutex<*mut ffi::lfDatabase>,
}

// `Mutex<*mut _>` is `Send + Sync` (`*mut` is `Send`); the mutex is the
// whole argument, no further claim needed.
unsafe impl Send for LensfunDb {}
unsafe impl Sync for LensfunDb {}

impl LensfunDb {
    /// Allocate an empty database.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::AllocFailed`] when `lf_db_new` returns NULL.
    pub fn open() -> Result<Self, LensfunError> {
        // SAFETY: `lf_db_new` takes no input and returns an owned pointer or
        // NULL; NULL is mapped to `AllocFailed`, never stored.
        let raw = unsafe { ffi::lf_db_new() };
        if raw.is_null() {
            return Err(LensfunError::AllocFailed);
        }
        Ok(Self {
            inner: Mutex::new(raw),
        })
    }

    /// Load every `*.xml` in `dir` (the shipped snapshot lives at
    /// `external/lensfun/data/db/`; tests derive that path from
    /// `CARGO_MANIFEST_DIR`). Takes `&mut`: see the type-level note on
    /// second loads freeing duplicates. Also takes the crate's process
    /// lock: loading constructs and destroys `lfLens` objects and runs
    /// `lfLens::GuessParameters` on each entry, both of which touch the
    /// process-global lens-name regex table (see `FFI_LOCK`).
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] when the path holds a NUL byte,
    /// [`LensfunError::LoadDirectoryFailed`] when nothing loaded.
    pub fn load_dir(&mut self, dir: &Path) -> Result<(), LensfunError> {
        let bytes = dir.as_os_str().as_bytes();
        let c_dir = CString::new(bytes).map_err(|_| LensfunError::InteriorNul { what: "path" })?;
        // A poisoned mutex means another thread panicked mid-FFI; take the
        // lock anyway (the database itself is still a valid object) rather
        // than turning every later call into a panic.
        let _ffi = lock_ffi();
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: `raw` is a live database (only `drop`, which takes `&mut`,
        // destroys it); `c_dir` outlives the call; the mutex serializes us
        // against every other database call.
        let loaded = unsafe { ffi::lf_db_load_directory(*guard, c_dir.as_ptr()) };
        if loaded == 0 {
            return Err(LensfunError::LoadDirectoryFailed);
        }
        Ok(())
    }

    /// Parse one XML document from memory (`name` only labels errors).
    /// Takes `&mut` for the same reason as [`Self::load_dir`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] for a NUL-bearing name, or the
    /// `lfError` mapping ([`LensfunError::WrongFormat`] /
    /// [`LensfunError::NoDatabase`] / [`LensfunError::Errno`]) on failure.
    pub fn load_bytes(&mut self, name: &str, xml: &[u8]) -> Result<(), LensfunError> {
        let c_name = CString::new(name).map_err(|_| LensfunError::InteriorNul { what: "name" })?;
        let _ffi = lock_ffi();
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: same liveness/serialization argument as `load_dir`, plus:
        // `xml` is borrowed for the call and `load_data` copies what it
        // keeps, so no borrowed pointer escapes.
        let code = unsafe {
            ffi::lf_db_load_data(*guard, c_name.as_ptr(), xml.as_ptr().cast(), xml.len())
        };
        check_lferror(code)
    }

    /// Fuzzy camera lookup (`maker`/`model` mirror EXIF strings; either may
    /// be `None` to match anything). Empty result is `Ok(vec![])`, not an error.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] when a match string holds a NUL byte.
    pub fn find_cameras(
        &self,
        maker: Option<&str>,
        model: Option<&str>,
    ) -> Result<Vec<Camera<'_>>, LensfunError> {
        self.find_cameras_ext(maker, model, ffi::LF_SEARCH_LOOSE)
    }

    /// Camera lookup with explicit search flags (`LF_SEARCH_*`; darktable's
    /// lens path passes 0). Same contract as [`Self::find_cameras`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] when a match string holds a NUL byte.
    pub fn find_cameras_ext(
        &self,
        maker: Option<&str>,
        model: Option<&str>,
        sflags: c_int,
    ) -> Result<Vec<Camera<'_>>, LensfunError> {
        let c_maker = to_opt_cstring(maker, "maker")?;
        let c_model = to_opt_cstring(model, "model")?;
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: live database (see `load_dir`); the returned array (or
        // NULL) is drained by `drain_find_results` and released with
        // `lf_free`, the documented deallocator for find results.
        let array = unsafe {
            ffi::lf_db_find_cameras_ext(
                *guard,
                opt_ptr(c_maker.as_ref()),
                opt_ptr(c_model.as_ref()),
                sflags,
            )
        };
        let found = drain_find_results(array.cast());
        Ok(found
            .into_iter()
            .map(|ptr| Camera {
                ptr: ptr.cast(),
                scope: PhantomData,
            })
            .collect())
    }

    /// Fuzzy lens lookup, optionally scoped to one `camera`.
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] when a match string holds a NUL byte.
    pub fn find_lenses(
        &self,
        camera: Option<&Camera<'_>>,
        maker: Option<&str>,
        name: Option<&str>,
    ) -> Result<Vec<Lens<'_>>, LensfunError> {
        self.find_lenses_ext(camera, maker, name, ffi::LF_SEARCH_LOOSE)
    }

    /// Lens lookup with explicit search flags. Same contract as
    /// [`Self::find_lenses`].
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::InteriorNul`] when a match string holds a NUL byte.
    pub fn find_lenses_ext(
        &self,
        camera: Option<&Camera<'_>>,
        maker: Option<&str>,
        name: Option<&str>,
        sflags: c_int,
    ) -> Result<Vec<Lens<'_>>, LensfunError> {
        let c_maker = to_opt_cstring(maker, "maker")?;
        let c_name = to_opt_cstring(name, "lens name")?;
        let _ffi = lock_ffi();
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: live database; `camera` (if any) borrows this same
        // database, so its entry pointer is live; the result array is
        // drained and freed exactly like the camera leg above.
        let array = unsafe {
            ffi::lf_db_find_lenses_hd(
                *guard,
                camera.map_or(std::ptr::null(), Camera::as_ptr),
                opt_ptr(c_maker.as_ref()),
                opt_ptr(c_name.as_ref()),
                sflags,
            )
        };
        let found = drain_find_results(array.cast());
        Ok(found
            .into_iter()
            .map(|ptr| Lens {
                ptr: ptr.cast(),
                scope: PhantomData,
            })
            .collect())
    }
}

impl Drop for LensfunDb {
    fn drop(&mut self) {
        let _ffi = lock_ffi();
        // SAFETY: `&mut` proves no other user (all other access is through
        // `&self` + the mutex); the pointer came from `lf_db_new`, the call
        // `lf_db_destroy` expects exactly once; the process lock serializes
        // every lens destruction it performs (regex-refcount decrements).
        unsafe {
            ffi::lf_db_destroy(
                *self
                    .inner
                    .get_mut()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
        }
    }
}

/// A camera entry. Borrows its database; the entry stays valid while the
/// borrow holds (loads take `&mut`, so no load can alias a live handle).
pub struct Camera<'db> {
    ptr: *const ffi::lfCamera,
    scope: PhantomData<&'db LensfunDb>,
}

/// A lens entry. Same borrowing and stability rules as [`Camera`].
pub struct Lens<'db> {
    ptr: *const ffi::lfLens,
    scope: PhantomData<&'db LensfunDb>,
}

// Handles are pointers whose referents are immutable while borrowed and
// owned by a database that outlives them (lifetime). The only mutation
// (`load_*`) takes `&mut`, so it cannot run while any handle is alive;
// upstream's own consumer likewise runs pixel threads against shared
// entries concurrently. Sharing handles across threads is therefore sound.
unsafe impl Send for Camera<'_> {}
unsafe impl Sync for Camera<'_> {}
unsafe impl Send for Lens<'_> {}
unsafe impl Sync for Lens<'_> {}

impl<'db> Camera<'db> {
    /// The raw entry pointer, for the modifier constructor.
    pub(crate) fn as_ptr(&self) -> *const ffi::lfCamera {
        self.ptr
    }

    /// Maker display string via `lf_mlstr_get` (the same call `lens.cc`
    /// uses). `None` when the field is NULL, resolves to NULL, or is not
    /// UTF-8. Borrowed from the entry: valid while the database lives.
    #[must_use]
    pub fn maker(&self) -> Option<&'db str> {
        // SAFETY: `self.ptr` is live (the handle borrows the database;
        // loads and drop take `&mut`, so neither aliases a live handle)
        // and the mirror layout is pinned by `tests/fields.rs`; the entry
        // is immutable while borrowed, and `mlstr_field` serializes the
        // locale-cache read inside `lf_mlstr_get`.
        unsafe { mlstr_field((*self.ptr).Maker) }
    }

    /// Model display string. Same contract as [`Self::maker`].
    #[must_use]
    pub fn model(&self) -> Option<&'db str> {
        // SAFETY: same argument as [`Self::maker`].
        unsafe { mlstr_field((*self.ptr).Model) }
    }

    /// Mount name (a plain C string, not multi-language). `None` when the
    /// field is NULL or not UTF-8. Borrowed from the entry, like [`Self::maker`].
    #[must_use]
    pub fn mount(&self) -> Option<&'db str> {
        // SAFETY: same liveness argument as [`Self::maker`]; `Mount` is a
        // plain NUL-terminated field (upstream invariant), read directly.
        unsafe { cstr_field((*self.ptr).Mount) }
    }

    /// Camera crop factor (`CropFactor`; `commit_params` reads it for `d->crop`).
    #[must_use]
    pub fn crop_factor(&self) -> f32 {
        // SAFETY: same liveness argument as [`Self::maker`]; a `f32` copy.
        unsafe { (*self.ptr).CropFactor }
    }
}

impl<'db> Lens<'db> {
    /// The raw entry pointer, for the modifier constructor.
    pub(crate) fn as_ptr(&self) -> *const ffi::lfLens {
        self.ptr
    }

    /// Maker display string. Same contract as [`Camera::maker`].
    #[must_use]
    pub fn maker(&self) -> Option<&'db str> {
        // SAFETY: same argument as [`Camera::maker`] (this handle borrows
        // the same database the entry belongs to).
        unsafe { mlstr_field((*self.ptr).Maker) }
    }

    /// Model display string. Same contract as [`Camera::maker`].
    #[must_use]
    pub fn model(&self) -> Option<&'db str> {
        // SAFETY: same argument as [`Camera::maker`].
        unsafe { mlstr_field((*self.ptr).Model) }
    }

    /// Raw default model bytes (up to the first NUL): exactly what
    /// darktable's `strlen(Model)`/`strlcpy` see. Unlike [`Self::model`]
    /// (locale-resolved, e.g. `"fixed lens"` for the R1 entry under the C
    /// locale), this is the stored default segment
    /// (`"DSC-R1 & compatibles (Standard)"`). `None` when the field is NULL
    /// or not UTF-8. The fixed-lens shortest-model leg needs this form.
    #[must_use]
    pub fn model_raw(&self) -> Option<&'db str> {
        // SAFETY: same liveness argument as [`Camera::maker`]; the mlstr
        // default segment is NUL-terminated by construction (`lf_mlstr_add`
        // always terminates; entries built by `SetModel(text, lang)` with a
        // language read their tag as the default, exactly like upstream).
        unsafe { cstr_field((*self.ptr).Model) }
    }

    /// Lens projection (`Type`; `commit_params` and `_get_modifier` read it).
    /// Values outside the `lfLensType` family map to [`Geometry::Unknown`].
    #[must_use]
    pub fn lens_type(&self) -> Geometry {
        // SAFETY: same liveness argument as [`Camera::maker`]; a C-enum copy.
        Geometry::from_raw(unsafe { (*self.ptr).Type })
    }

    /// Minimum focal length in mm (`MinFocal`).
    #[must_use]
    pub fn min_focal(&self) -> f32 {
        // SAFETY: same liveness argument as [`Camera::maker`]; a `f32` copy.
        unsafe { (*self.ptr).MinFocal }
    }

    /// Smallest f-number (`MinAperture`).
    #[must_use]
    pub fn min_aperture(&self) -> f32 {
        // SAFETY: same liveness argument as [`Camera::maker`]; a `f32` copy.
        unsafe { (*self.ptr).MinAperture }
    }

    /// Whether TCA calibration data is present (`CalibTCA != NULL`), the
    /// check `commit_params` runs before installing manual TCA. The
    /// calibration contents are never read.
    #[must_use]
    pub fn has_tca_calibration(&self) -> bool {
        // SAFETY: same liveness argument as [`Camera::maker`]; a NULL check
        // on an opaque placeholder, contents untouched.
        unsafe { !(*self.ptr).CalibTCA.is_null() }
    }
}

/// An owned lens copy: `lf_lens_new` + `lf_lens_copy` of one database entry,
/// so the manual TCA override can rewrite the calibration pool without
/// touching the shared database (darktable's `*d->lens = *lens[0]`).
///
/// RAII: drop runs `lf_lens_destroy`. Mutation (`clear_tca`,
/// `add_linear_tca`) takes `&mut`; after commit only `&self` reads flow
/// into the modifier bridge, which is the `Sync` contract below.
pub struct OwnedLens {
    raw: *mut ffi::lfLens,
}

// `Send`: the pointer is exclusively owned (drop takes `&mut`, like every
// mutator). `Sync`: after the owning commit publishes it, only `&self`
// readers run (the modifier bridge passes the pointer as `*const lfLens`;
// no `&mut` re-borrow exists past publication), so concurrent reads are
// sound; upstream's own consumer likewise shares committed lenses across
// its pixel threads.
unsafe impl Send for OwnedLens {}
unsafe impl Sync for OwnedLens {}

impl OwnedLens {
    /// Deep-copies `source` (all calibration arrays included).
    ///
    /// # Errors
    ///
    /// Returns [`LensfunError::LensAllocFailed`] when `lf_lens_new` returns NULL.
    pub fn copy_of(source: &Lens<'_>) -> Result<Self, LensfunError> {
        // The process lock spans both calls: `lf_lens_new` bumps lensfun's
        // non-atomic regex refcount, and no other thread may construct,
        // destroy, or look up a lens (which reads the regex table) between
        // the two.
        let _ffi = lock_ffi();
        // SAFETY: `lf_lens_new` takes no input and returns an owned pointer
        // or NULL; NULL is mapped, never stored.
        let raw = unsafe { ffi::lf_lens_new() };
        if raw.is_null() {
            return Err(LensfunError::LensAllocFailed);
        }
        // SAFETY: `raw` is a live owned lens; `source` borrows a live
        // database entry; `lf_lens_copy` deep-copies one into the other.
        unsafe { ffi::lf_lens_copy(raw, source.as_ptr()) };
        Ok(Self { raw })
    }

    /// Drops every TCA calibration row (`while remove(0)`, which ends exactly
    /// when the pool is empty: `_lf_delobj` reports false on an empty pool).
    pub fn clear_tca(&mut self) {
        // SAFETY: `self.raw` is live and exclusively borrowed (`&mut`).
        while unsafe { ffi::lf_lens_remove_calib_tca(self.raw, 0) } != 0 {}
    }

    /// Appends one linear TCA row (`Focal`, R/B terms; upstream copies it).
    pub fn add_linear_tca(&mut self, focal: f32, r: f32, b: f32) {
        let row = ffi::lfLensCalibTCA {
            Model: ffi::LF_TCA_MODEL_LINEAR,
            Focal: focal,
            Terms: [r, b, 0.0, 0.0, 0.0, 0.0],
        };
        // SAFETY: `self.raw` is live and exclusively borrowed; `row` outlives
        // the call and upstream copies what it keeps.
        unsafe { ffi::lf_lens_add_calib_tca(self.raw, &raw const row) };
    }

    /// The raw lens pointer, for the modifier bridge.
    pub(crate) fn as_ptr(&self) -> *const ffi::lfLens {
        self.raw.cast_const()
    }

    /// Whether a maker string is present (copies preserve it).
    #[must_use]
    pub fn has_maker(&self) -> bool {
        // SAFETY: `self.raw` is a live owned lens, shared reads are sound
        // (see the `Sync` contract above); a NULL check on a C-string field.
        unsafe { !(*self.raw).Maker.is_null() }
    }

    /// Model display string. `None` when the field is NULL, resolves to NULL,
    /// or is not UTF-8. Same locale-serialized contract as [`Lens::model`].
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        // SAFETY: `self.raw` is live (owned; drop takes `&mut`, so no live
        // borrow aliases destruction); the entry is unmutated while shared.
        unsafe { mlstr_field((*self.raw).Model) }
    }

    /// Lens projection (`Type`); out-of-family values map to [`Geometry::Unknown`].
    #[must_use]
    pub fn lens_type(&self) -> Geometry {
        // SAFETY: same liveness argument as [`Self::has_maker`]; a C-enum copy.
        unsafe { Geometry::from_raw((*self.raw).Type) }
    }

    /// Minimum focal length in mm (`MinFocal`).
    #[must_use]
    pub fn min_focal(&self) -> f32 {
        // SAFETY: same liveness argument as [`Self::has_maker`]; a `f32` copy.
        unsafe { (*self.raw).MinFocal }
    }

    /// Smallest f-number (`MinAperture`).
    #[must_use]
    pub fn min_aperture(&self) -> f32 {
        // SAFETY: same liveness argument as [`Self::has_maker`]; a `f32` copy.
        unsafe { (*self.raw).MinAperture }
    }

    /// Whether TCA calibration data is present (`CalibTCA != NULL`).
    #[must_use]
    pub fn has_tca_calibration(&self) -> bool {
        // SAFETY: same liveness argument as [`Self::has_maker`]; a NULL check
        // on an opaque placeholder, contents untouched.
        unsafe { !(*self.raw).CalibTCA.is_null() }
    }
}

impl Drop for OwnedLens {
    fn drop(&mut self) {
        let _ffi = lock_ffi();
        // SAFETY: `&mut` proves exclusive ownership; the pointer came from
        // `lf_lens_new` and is destroyed exactly once here; the process lock
        // serializes the regex-refcount decrement against every other lens
        // construction/destruction and regex-table reader.
        unsafe {
            ffi::lf_lens_destroy(self.raw);
        }
    }
}

/// Convert an `Option<&str>` to an owned C string (`None` stays `None`).
fn to_opt_cstring(
    value: Option<&str>,
    what: &'static str,
) -> Result<Option<CString>, LensfunError> {
    value
        .map(|s| CString::new(s).map_err(|_| LensfunError::InteriorNul { what }))
        .transpose()
}

/// Borrow the pointer form (`None` becomes NULL).
fn opt_ptr(value: Option<&CString>) -> *const c_char {
    value.map_or(std::ptr::null(), |c| c.as_ptr())
}

/// Drain a NULL-terminated find-result array into owned entry pointers,
/// then free the array itself (the entries stay owned by the database).
/// NULL array (no match) yields an empty vec.
fn drain_find_results(array: *mut *const std::ffi::c_void) -> Vec<*const std::ffi::c_void> {
    let mut out = Vec::new();
    if array.is_null() {
        return out;
    }
    let mut i = 0;
    loop {
        // SAFETY: `array` is a NULL-terminated pointer run per the find
        // contract; reads stop at the terminator, so every read is in bounds.
        let entry = unsafe { *array.add(i) };
        if entry.is_null() {
            break;
        }
        out.push(entry);
        i += 1;
    }
    // SAFETY: the array came from a find call, whose contract frees it with
    // `lf_free` exactly once; entry pointers were copied out, not freed.
    unsafe { ffi::lf_free(array.cast()) };
    out
}

/// Serializes every FFI call that touches lensfun's process-global state.
///
/// Pinned lensfun (`external/lensfun`, upstream v0.3.4) has three such
/// spots: the lazily compiled lens-name regex table and its plain-`int`
/// refcount (`libs/lensfun/lens.cpp` — table at 18-44, compile/use at
/// 61-92, `_lf_lens_regex_refs` at 106, bumped by the default constructor
/// at 108-117 and dropped by the destructor at 119-132, which frees the
/// table when the count hits zero); the `LC_NUMERIC` save/set/restore in
/// `lfLens::GuessParameters` (`lens.cpp:246-342`); and the language cache
/// behind `lf_mlstr_get` (function statics in `auxfun.cpp`). Every call
/// that may construct or destroy an `lfLens`, or read the regex table,
/// takes this lock, so callers no longer serialize anything themselves.
///
/// The lock covers the call only — pointers lensfun returns aim into the
/// entries, not into a static buffer. It is the outermost lock: a path
/// holding it may then take a database's `inner` mutex, never the reverse.
static FFI_LOCK: Mutex<()> = Mutex::new(());

/// Take [`FFI_LOCK`], ignoring poisoning: a poisoned lock means another
/// thread panicked during an FFI call, and each call finishes or aborts
/// under the lock, so later calls proceed rather than cascade the panic.
fn lock_ffi() -> MutexGuard<'static, ()> {
    FFI_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Borrow a multi-language field through `lf_mlstr_get`: a NULL field, a
/// NULL result, or non-UTF-8 all yield `None`.
///
/// # Safety
///
/// `mlstr` must be NULL or point into a live entry whose database outlives
/// `'db`; the entry must stay unmutated while the borrow holds.
unsafe fn mlstr_field<'db>(mlstr: *mut c_char) -> Option<&'db str> {
    if mlstr.is_null() {
        return None;
    }
    let raw = {
        let _ffi = lock_ffi();
        // SAFETY: upheld by the caller (see above); `lf_mlstr_get` scans
        // the buffer and the language cache under the lock and returns NULL
        // or an interior pointer, never allocating.
        unsafe { ffi::lf_mlstr_get(mlstr) }
    };
    if raw.is_null() {
        return None;
    }
    // SAFETY: interior pointer into a live NUL-terminated buffer (same
    // liveness as `mlstr`); the borrow is bounded by `'db`.
    unsafe { CStr::from_ptr(raw) }.to_str().ok()
}

/// Borrow a plain C-string field (`char *`, not multi-language).
///
/// # Safety
///
/// Same contract as [`mlstr_field`]; the buffer must be NUL-terminated.
unsafe fn cstr_field<'db>(ptr: *mut c_char) -> Option<&'db str> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: upheld by the caller; a direct read, no locale cache involved.
    unsafe { CStr::from_ptr(ptr) }.to_str().ok()
}
