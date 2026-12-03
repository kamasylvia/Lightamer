// SPDX-License-Identifier: GPL-3.0-or-later
//! B7 order gate: `cacorrect` precedes `cacorrectrgb` on both the RAW and
//! the JPEG chains, at their upstream priorities (5.0 vs 13.5 on RAW, 5.0
//! vs 28.0 on JPEG).
//!
//! Lives here (not in any core crate) because `check-no-iop-names` forbids
//! module-name literals in the four core crates; the CLI is exempt.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use lightamer_iop_traits::ModuleDesc;
use lightamer_registry::{find, jpg_chain, raw_chain};

/// Index of `id` in `chain` (a missing module is a registry bug, so the
/// test fails loudly with the chain name).
fn position(chain: &[&ModuleDesc], id: &str, chain_name: &str) -> usize {
    let found = chain.iter().position(|desc| desc.id == id);
    assert!(found.is_some(), "{chain_name} chain lacks {id}");
    found.expect("checked above")
}

#[test]
fn cacorrect_precedes_cacorrectrgb_on_both_chains() {
    for (name, chain) in [("raw", raw_chain()), ("jpg", jpg_chain())] {
        let early = position(&chain, "cacorrect", name);
        let late = position(&chain, "cacorrectrgb", name);
        assert!(
            early < late,
            "{name} chain: cacorrect at {early} must precede cacorrectrgb at {late}"
        );
    }
}

#[test]
fn both_modules_sit_at_their_upstream_priorities() {
    let ca = find("cacorrect").expect("cacorrect described");
    assert_eq!((ca.order.raw.priority, ca.order.raw.tie), (5.0, 5));
    assert_eq!((ca.order.jpg.priority, ca.order.jpg.tie), (5.0, 5));
    let rgb = find("cacorrectrgb").expect("cacorrectrgb described");
    assert_eq!((rgb.order.raw.priority, rgb.order.raw.tie), (13.5, 15));
    assert_eq!((rgb.order.jpg.priority, rgb.order.jpg.tie), (28.0, 16));
}
