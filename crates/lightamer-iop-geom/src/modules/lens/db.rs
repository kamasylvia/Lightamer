// SPDX-License-Identifier: GPL-3.0-or-later
//! Database handle resolution for the `lens` module: injected or default.
//!
//! The product never triggers lensfun's default search: the seat exposes no
//! `Load()`-shaped API, and the only default source is the
//! [`LENSFUN_DB_ENV`] directory, read once per process.

use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use lightamer_lensfun::LensfunDb;

/// Environment variable naming the lensfun database directory: the only
/// default source (tower ruling; no implicit locations are probed).
pub const LENSFUN_DB_ENV: &str = "LIGHTAMER_LENSFUN_DB";

/// Process-wide default handle: read once, shared by every default module.
/// [`None`] when the variable is absent or the directory loads nothing.
static DEFAULT_DB: LazyLock<Option<Arc<LensfunDb>>> = LazyLock::new(|| {
    let dir = std::env::var_os(LENSFUN_DB_ENV).map(PathBuf::from)?;
    let mut db = LensfunDb::open().ok()?;
    db.load_dir(&dir).ok()?;
    Some(Arc::new(db))
});

/// Where a module gets its database: explicit injection (tests) or the
/// process default (product).
#[derive(Clone)]
pub enum DbSource {
    /// Caller-provided handle.
    Injected(Arc<LensfunDb>),
    /// The process default ([`LENSFUN_DB_ENV`], read once).
    Default,
}

impl fmt::Debug for DbSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Injected(_) => write!(f, "Injected(..)"),
            Self::Default => write!(f, "Default"),
        }
    }
}

impl DbSource {
    /// Resolves the handle: [`None`] means "no library" (bypass + notice).
    pub fn resolve(&self) -> Option<Arc<LensfunDb>> {
        match self {
            Self::Injected(db) => Some(Arc::clone(db)),
            Self::Default => LazyLock::force(&DEFAULT_DB).clone(),
        }
    }
}
