// SPDX-License-Identifier: GPL-3.0-or-later
//! `display-demo` end to end through the built binary: the seven printed
//! steps, the history-flat assertions, the Full/Export pixel claims, and
//! the reopen round-trip. The binary runs as a child with its own temp
//! dir; no test here reads the photo library or the real app support.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

#[test]
fn display_demo_reports_green_with_all_steps() -> Result<(), Box<dyn std::error::Error>> {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_lightamer-cli"));
    let output = Command::new(binary)
        .args(["display-demo", "--size", "48"])
        .output()?;
    assert!(
        output.status.success(),
        "display-demo failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = String::from_utf8_lossy(&output.stdout);
    for needle in [
        "step 2: quiet Full render",
        "red=0 blue=0 untouched=2304 steps=1",
        "step 3: display.set switches the indicator on",
        "history steps after display.set: 1",
        "red=768 blue=768 untouched=768",
        "step 4: tighten upper to 40",
        "red=1536 blue=768 untouched=0",
        "step 5: second photo keeps the same thresholds",
        "photo2 red=1536 blue=768",
        "step 6: Export render is the quiet baseline",
        "export == quiet baseline: ok",
        "step 7: history commands still refuse the assist module",
        "develop.set: refused",
        "develop.updateInteraction: refused",
        "step 8: close and reopen",
        "reopened: enabled=true upper=Some(Float(40.0))",
        "demo: ALL GREEN",
    ] {
        assert!(log.contains(needle), "missing {needle:?} in:\n{log}");
    }
    Ok(())
}
