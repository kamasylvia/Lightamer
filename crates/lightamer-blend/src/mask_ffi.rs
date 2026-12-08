// SPDX-License-Identifier: GPL-3.0-or-later
//! System `erff` behind a safe wrapper: the only `unsafe` in this crate.
//!
//! The gradient mask rasterizer calls `erff` exactly like upstream
//! (`src/develop/masks/gradient.c:1304`). Bit-exactness against the oracle
//! requires the same libm the C fragment links, so the call goes to the
//! platform's `erff` instead of a Rust reimplementation.
#![expect(unsafe_code)] // one extern declaration; the call below carries its SAFETY note

unsafe extern "C" {
    fn erff(x: f32) -> f32;
}

/// The C library's `erff`: same function the oracle fragment links.
#[must_use]
pub(crate) fn erf(x: f32) -> f32 {
    // SAFETY: `erff` is a pure libm function over one `f32`; no pointers,
    // no state, defined for every f32 bit pattern (Inf/NaN included).
    unsafe { erff(x) }
}
