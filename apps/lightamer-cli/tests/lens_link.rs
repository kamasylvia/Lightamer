// SPDX-License-Identifier: GPL-3.0-or-later
//! B8-4a link gate: the `lens` module renders a real correction inside a
//! product binary, with the nail database injected through the environment.
//!
//! Lives here (not in any core crate) because `check-no-iop-names` forbids
//! module-name literals in the four core crates; the CLI is exempt. The
//! single test sets the variable before the module's first read-once
//! resolution, so no other test can contend with it.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
#![allow(unsafe_code)] // Single env mutation below; see the SAFETY comment.

use std::path::PathBuf;

use lightamer_iop_traits::{
    ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo, PipeKind, PipeState, Plane,
    PlaneMut, Roi,
};
use serde_json::json;

fn nail_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db")
}

#[test]
fn lens_renders_correction_in_product_binary() {
    // SAFETY: this binary's tests never touch the environment otherwise;
    // the mutation races with nothing.
    unsafe {
        std::env::set_var("LIGHTAMER_LENSFUN_DB", nail_dir());
    }
    let module = lightamer_iop_geom::lookup_implemented("lens").expect("implemented");
    // X-T5 frame facts (the nail data calibrates this pair end to end).
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new("FUJIFILM"),
        model: ExifStr::new("X-T5"),
        lens: ExifStr::new("XF18mmF2 R"),
        focal_length: 18.0,
        aperture: 4.0,
        focus_distance: 0.0,
        crop: 1.5,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
        orientation: 0,
    });
    let params = json!({
        "method": {"type": "int", "value": 1},
        "modify_flags": {"type": "int", "value": 7},
        "inverse": {"type": "int", "value": 0},
        "scale": {"type": "float", "value": 1.0},
        "crop": {"type": "float", "value": 1.534},
        "focal": {"type": "float", "value": 18.0},
        "aperture": {"type": "float", "value": 4.0},
        "distance": {"type": "float", "value": 10.0},
        "target_geom": {"type": "int", "value": 1},
        "camera": {"type": "text", "value": "X-T5"},
        "lens": {"type": "text", "value": "XF18mmF2 R"},
        "tca_override": {"type": "bool", "value": false},
        "tca_r": {"type": "float", "value": 1.0},
        "tca_b": {"type": "float", "value": 1.0},
        "has_been_set": {"type": "bool", "value": true},
        "v_strength": {"type": "float", "value": 0.0},
        "v_radius": {"type": "float", "value": 0.5},
        "v_steepness": {"type": "float", "value": 0.5},
    });
    let params = params.as_object().cloned().expect("object");
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    assert!(
        module.notices(&data).is_empty(),
        "calibrated pair renders without notices"
    );
    let input: Vec<f32> = (0..64 * 48 * 4).map(|i| (i % 251) as f32 / 251.0).collect();
    let mut output = vec![0.0f32; input.len()];
    let rin = Roi::new(0, 0, 64, 48, 1.0);
    let input_plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("in");
    let mut output_plane = PlaneMut::from_slice(&mut output, 64, 48, 64 * 4).expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &input_plane, &mut output_plane, rin, rin, &mut state)
        .expect("process");
    assert_ne!(output, input, "a real correction changes pixels");
}
