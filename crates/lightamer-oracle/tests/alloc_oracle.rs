// SPDX-License-Identifier: GPL-3.0-or-later
//! Stub allocator pin (B8-3b R2): `dt_alloc_aligned` zeroes on success at
//! cacheline alignment, `dt_round_size` keeps the upstream rounding. Calls
//! the C stubs directly (no new C entry); the zeroing is what makes
//! upstream's uninitialized heap reads deterministic (README "Uninitialized
//! memory reads as zero").

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Direct stub calls: same crate as the FFI boundary (`src/`); every block
// has its SAFETY note.
#![allow(unsafe_code)]

use std::ffi::c_void;

// The test never touches the Rust API, so the rlib's native deps would not
// link; name the glue archive explicitly (`-L` arrives from build.rs).
#[link(name = "lightamer_oracle_glue", kind = "static")]
unsafe extern "C" {
    fn dt_alloc_aligned(size: usize) -> *mut c_void;
    fn dt_round_size(size: usize, alignment: usize) -> usize;
    fn free(ptr: *mut c_void);
}

#[test]
fn stub_allocator_zeroes_aligns_and_rounds() {
    // SAFETY: `dt_alloc_aligned` returns malloc-like memory (or NULL); the
    // requested size always lies inside the zeroed rounded-up region, and
    // the block is freed exactly once below. `dt_round_size` is pure
    // arithmetic, no memory touched.
    unsafe {
        let ptr = dt_alloc_aligned(1000);
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 64, 0, "cacheline alignment");
        let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), 1000);
        assert!(bytes.iter().all(|&b| b == 0), "fresh block reads as zero");
        free(ptr);

        assert_eq!(dt_round_size(0, 64), 0);
        assert_eq!(dt_round_size(1, 64), 64);
        assert_eq!(dt_round_size(64, 64), 64);
        assert_eq!(dt_round_size(65, 64), 128);
        assert_eq!(dt_round_size(1000, 128), 1024);

        // A zero-byte request must not crash; posix_memalign may return NULL
        // or a block, and the stub only zeroes when non-null.
        let zero = dt_alloc_aligned(0);
        if !zero.is_null() {
            free(zero);
        }
    }
}
