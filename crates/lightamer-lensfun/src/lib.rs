// SPDX-License-Identifier: GPL-3.0-or-later
//! `lightamer-lensfun`: lensfun C library seat (L1).
//!
//! This crate builds lensfun 0.3.4 from the pinned submodule
//! (`external/lensfun`) in `build.rs` (static lib, everything under
//! `OUT_DIR`), declares the small slice of its C API the correction path
//! needs, and exposes safe RAII wrappers: [`db::LensfunDb`] (database load
//! plus camera/lens lookup) and [`modifier::Modifier`] (per-shot correction
//! runs). The database and the modifier stay opaque; the three public
//! entry structs (`lfMount`/`lfCamera`/`lfLens`) are mirrored read-only
//! from the header, pinned by the header-order guard and known-value tests
//! in `tests/fields.rs`, so a future re-pin cannot silently desynchronize us.
//!
//! Entry-pool note: [`db::LensfunDb::load_dir`] reads the shipped snapshot
//! (`external/lensfun/data/db/`); embedding the database into the binary is
//! deferred to the distribution wave (B16), see the crate README.
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

// B8-0: this crate owns the lensfun FFI boundary. `unsafe` is confined to
// `ffi` (declarations) plus one documented block per extern call in `db`
// and `modifier`; every block carries a `SAFETY` comment naming the
// contract it upholds.
#[expect(unsafe_code)]
pub mod db;
#[expect(unsafe_code)]
pub mod ffi;
#[expect(unsafe_code)]
pub mod modifier;

pub use db::{Camera, Lens, LensfunDb, LensfunError, OwnedLens};
pub use modifier::{Geometry, Modifier, PixelFormat, comp_role_rgba};

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #[test]
    fn package_metadata_resolves() {
        assert_ne!(env!("CARGO_PKG_NAME"), "");
        assert_ne!(env!("CARGO_PKG_VERSION"), "");
    }
}
