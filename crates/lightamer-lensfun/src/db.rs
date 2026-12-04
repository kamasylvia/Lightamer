// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe wrapper over the lensfun database: loading plus camera/lens lookup.
//!
//! [`LensfunDb`] owns one `lfDatabase` (RAII: drop destroys it). Lookups
//! return [`Camera`] / [`Lens`] handles that borrow the database, so the
//! database cannot be destroyed while a handle is alive. Handles are the
//! only way [`crate::modifier::Modifier`] receives a lens.

use std::ffi::{CString, c_char};
use std::fmt;
use std::marker::PhantomData;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::sync::Mutex;

use crate::ffi;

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
    /// second loads freeing duplicates. Concurrent loads on *different*
    /// databases are additionally serialized by convention: parsing
    /// briefly switches `LC_NUMERIC` process-wide (upstream
    /// `database.cpp`), so two threads must not load at once.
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
                ffi::LF_SEARCH_LOOSE,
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
        let c_maker = to_opt_cstring(maker, "maker")?;
        let c_name = to_opt_cstring(name, "lens name")?;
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
                ffi::LF_SEARCH_LOOSE,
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
        // SAFETY: `&mut` proves no other user (all other access is through
        // `&self` + the mutex); the pointer came from `lf_db_new`, the call
        // `lf_db_destroy` expects exactly once.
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

impl Camera<'_> {
    /// The raw entry pointer, for the modifier constructor.
    pub(crate) fn as_ptr(&self) -> *const ffi::lfCamera {
        self.ptr
    }
}

impl Lens<'_> {
    /// The raw entry pointer, for the modifier constructor.
    pub(crate) fn as_ptr(&self) -> *const ffi::lfLens {
        self.ptr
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
