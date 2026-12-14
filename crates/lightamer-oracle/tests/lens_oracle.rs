// SPDX-License-Identifier: GPL-3.0-or-later
//! `lens` oracle boundary: nail stats, sanitize pins, the five-camera
//! defaults table, commit probes, correction/vignette pixel legs, geometry,
//! mismatch bypass, determinism, input rejection, and the XDG isolation
//! check. Oracle-only: no product module exists yet (B8-4 adds the gates).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and pins are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]

use lightamer_oracle as oracle;
use oracle::{
    INTERP_BICUBIC, LENS_GEOM_FISHEYE, LENS_GEOM_RECTILINEAR, LENS_METHOD_LENSFUN,
    LENS_METHOD_ONLYVIGNETTE, LENS_MODE_DISTORT, LENS_MODFLAG_ALL, LENS_MODFLAG_DIST_VIGN,
    LENS_MODIFY_DISTORTION, LENS_MODIFY_TCA, LENS_MODIFY_VIGNETTING, LF_MODIFY_DISTORTION,
    LF_MODIFY_GEOMETRY, LF_MODIFY_SCALE, LF_MODIFY_TCA, LF_MODIFY_VIGNETTING, LensExifFacts,
    LensFacts, LensParams, LensRoi, NailDb,
};
use std::path::PathBuf;
use std::process::Command;

/// Nail database dir (same `CARGO_MANIFEST_DIR` derivation as the seat's pins).
fn nail_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db")
}

fn nail_db() -> NailDb {
    NailDb::load_dir(&nail_dir()).expect("nail data loads")
}

/// FNV-1a 64 over float bits: the pixel pin hash.
fn hash_pixels(px: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for f in px {
        for b in f.to_bits().to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Synthetic RGBA plane: gradients + grid lines + corner blocks + anchors.
// Pinned input bits: `midpoint` would round the blue lane differently.
#[allow(clippy::manual_midpoint)]
fn synth_plane(w: i32, h: i32) -> Vec<f32> {
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let grid = if x % 8 == 0 || y % 8 == 0 { 0.25 } else { 0.0 };
            let corner = if (x < 4 || x >= w - 4) && (y < 4 || y >= h - 4) {
                0.5
            } else {
                0.0
            };
            out.push(fx + grid);
            out.push(fy + grid);
            out.push((fx + fy) * 0.5 + corner);
            out.push(1.0);
        }
    }
    out
}

fn full_roi(w: i32, h: i32) -> LensRoi {
    LensRoi {
        x: 0,
        y: 0,
        w,
        h,
        scale: 1.0,
    }
}

fn facts_64x48() -> LensFacts {
    LensFacts {
        flags: 0,
        correction: 0,
        full_w: 64,
        full_h: 48,
    }
}

/// R5 + RF 50/1.8, all corrections, correct mode (the seat's known-good pair).
fn params_rf50() -> LensParams {
    LensParams {
        camera: "Canon EOS R5".to_string(),
        lens: "Canon RF 50mm F1.8 STM".to_string(),
        focal: 50.0,
        aperture: 8.0,
        distance: 10.0,
        ..LensParams::default()
    }
}

#[test]
fn nail_db_stats_shape() {
    let db = nail_db();
    let s = oracle::lens_db_stats(&db).expect("stats");
    println!(
        "nail: cameras={} lenses={} mounts={} r5={} rm5={} x2d={} probe={}",
        s.cameras, s.lenses, s.mounts, s.r5, s.rm5, s.x2d, s.probe
    );
    assert!(s.cameras > 100 && s.lenses > 100 && s.mounts > 0);
    assert!(s.r5 && s.rm5, "R5 + 7RM5 must hit the nail data");
    assert!(!s.x2d && !s.probe, "X2D + marker must miss the nail data");
    assert_eq!((s.cameras, s.lenses, s.mounts), (948, 1304, 49));
}

#[test]
fn lens_sanitize_pins() {
    let cases = [
        (
            "Canon EF 50mm f/1.4 USM or Sigma 50mm",
            "Canon EF 50mm f/1.4 USM",
        ),
        (
            "Nikkor Z 14-24mm f/2.8 S (Z mount)",
            "Nikkor Z 14-24mm f/2.8 S",
        ),
        ("FE 50mm F1.2 GM", "FE 50mm F1.2 GM"),
        ("", ""),
        (" or leading", " or leading"),
        (" (leading paren", " (leading paren"),
        ("a (b) or c", "a"),
        ("a or b (c)", "a"),
        (" or ", " or "),
    ];
    for (input, want) in cases {
        let got = oracle::lens_sanitize(input).expect("sanitize");
        println!("sanitize {input:?} -> {got:?}");
        assert_eq!(got, want, "input {input:?}");
    }
}

/// Five CC0 EXIF shapes (maker/model/lens/focal/aperture/focus/crop from the
/// B8-1 sample table; frame sizes are the bodies' public specs, recorded here).
fn cc0_facts() -> [(&'static str, LensExifFacts); 5] {
    [
        (
            "A7R5",
            LensExifFacts {
                maker: "SONY".to_string(),
                model: "ILCE-7RM5".to_string(),
                lens: "FE 50mm F1.2 GM".to_string(),
                focal: 50.0,
                aperture: 1.2,
                focus_distance: 0.0,
                crop: 1.0,
                monochrome: false,
                correction: 0,
                full_w: 9504,
                full_h: 6336,
            },
        ),
        (
            "Z8",
            LensExifFacts {
                maker: "NIKON CORPORATION".to_string(),
                model: "NIKON Z 8".to_string(),
                lens: "Nikkor Z 14-24mm f/2.8 S".to_string(),
                focal: 24.0,
                aperture: 8.0,
                focus_distance: 0.0,
                crop: 1.0,
                monochrome: false,
                correction: 0,
                full_w: 8256,
                full_h: 5504,
            },
        ),
        (
            "5D3",
            LensExifFacts {
                maker: "Canon".to_string(),
                model: "Canon EOS 5D Mark III".to_string(),
                lens: "EF70-200mm f/2.8L IS II USM".to_string(),
                focal: 70.0,
                aperture: 2.8,
                focus_distance: 0.0,
                crop: 1.0,
                monochrome: false,
                correction: 0,
                full_w: 5760,
                full_h: 3840,
            },
        ),
        (
            "GFX100S",
            LensExifFacts {
                maker: "FUJIFILM".to_string(),
                model: "GFX100S".to_string(),
                lens: "GF45mmF2.8 R WR".to_string(),
                focal: 45.0,
                aperture: 4.0,
                focus_distance: 0.0,
                crop: 0.8,
                monochrome: false,
                correction: 0,
                full_w: 11648,
                full_h: 8736,
            },
        ),
        (
            "X-T5",
            LensExifFacts {
                maker: "FUJIFILM".to_string(),
                model: "X-T5".to_string(),
                lens: "XF18mmF2 R".to_string(),
                focal: 18.0,
                aperture: 4.0,
                focus_distance: 0.0,
                crop: 1.5,
                monochrome: false,
                correction: 0,
                full_w: 7728,
                full_h: 5152,
            },
        ),
    ]
}

#[test]
fn lens_defaults_cc0_table() {
    // Pinned (lens, camera, crop, scale, flags, geom) per body: every body
    // matches (scales != 1.0); GFX/X-T5 crops come from the database,
    // overriding the EXIF values (0.8/1.5).
    let want = [
        ("A7R5", "FE 50mm F1.2 GM", "ILCE-7RM5", 1.0, 1.0116483, 7, 1),
        (
            "Z8",
            "Nikkor Z 14-24mm f/2.8 S",
            "NIKON Z 8",
            1.0,
            1.0140821,
            7,
            1,
        ),
        (
            "5D3",
            "EF70-200mm f/2.8L IS II USM",
            "Canon EOS 5D Mark III",
            1.0,
            1.002001,
            7,
            1,
        ),
        (
            "GFX100S",
            "GF45mmF2.8 R WR",
            "GFX100S",
            0.79,
            0.9999298,
            7,
            1,
        ),
        ("X-T5", "XF18mmF2 R", "X-T5", 1.534, 1.002001, 7, 1),
    ];
    let db = nail_db();
    for ((name, facts), (_, lens, camera, crop, scale, flags, geom)) in
        cc0_facts().into_iter().zip(want)
    {
        let d = oracle::lens_defaults(&db, &facts).expect("defaults");
        println!(
            "{name}: lens={:?} camera={:?} crop={} aperture={} focal={} scale={:?} flags={} dist={} geom={} method={}",
            d.lens,
            d.camera,
            d.crop,
            d.aperture,
            d.focal,
            d.scale,
            d.modify_flags,
            d.distance,
            d.target_geom,
            d.method
        );
        assert_eq!(d.method, LENS_METHOD_LENSFUN, "{name}: method");
        assert_eq!(d.distance, 1000.0, "{name}: zero focus -> 1000");
        assert_eq!(d.lens, lens, "{name}: lens");
        assert_eq!(d.camera, camera, "{name}: camera");
        assert_eq!(d.crop, crop, "{name}: crop");
        assert_eq!(d.scale, scale, "{name}: scale");
        assert_eq!(d.modify_flags, flags, "{name}: flags");
        assert_eq!(d.target_geom, geom, "{name}: geom");
        assert_eq!(d.aperture, facts.aperture, "{name}: aperture echo");
        assert_eq!(d.focal, facts.focal, "{name}: focal echo");
    }
}

#[test]
fn lens_defaults_mono_and_correction_legs() {
    let db = nail_db();
    // Monochrome strips TCA from the selector.
    let mut mono = cc0_facts()[2].1.clone();
    mono.monochrome = true;
    let d = oracle::lens_defaults(&db, &mono).expect("mono defaults");
    println!("mono 5D3: flags={}", d.modify_flags);
    assert_eq!(d.modify_flags, LENS_MODFLAG_DIST_VIGN);
    // Nonzero correction flips the embedded arm (verbatim branch, pinned).
    let mut md = cc0_facts()[2].1.clone();
    md.correction = 3;
    let d = oracle::lens_defaults(&db, &md).expect("md defaults");
    println!("md 5D3: method={} scale={}", d.method, d.scale);
    assert_eq!(d.method, 0, "embedded metadata method");
}

#[test]
fn lens_defaults_fixed_compact_requery() {
    let db = nail_db();
    // Empty lens name on a fixed-lens body: the requery leg picks the
    // shortest model in the mount's list and writes it back.
    let facts = LensExifFacts {
        maker: "Sony".to_string(),
        model: "DSC-R1".to_string(),
        lens: String::new(),
        focal: 14.0,
        aperture: 2.8,
        focus_distance: 0.0,
        crop: 1.0,
        monochrome: false,
        correction: 0,
        full_w: 3880,
        full_h: 2600,
    };
    let d = oracle::lens_defaults(&db, &facts).expect("r1 defaults");
    println!(
        "R1: lens={:?} camera={:?} crop={} scale={:?} geom={}",
        d.lens, d.camera, d.crop, d.scale, d.target_geom
    );
    assert!(!d.lens.is_empty(), "requery writes a lens back");
    assert_eq!(d.lens, "DSC-R1 & compatibles (Standard)");
    assert_eq!(d.camera, "DSC-R1");
    assert_eq!(d.crop, 1.68);
    assert_eq!(d.scale, 1.001);
    assert_eq!(d.target_geom, LENS_GEOM_RECTILINEAR);
}

#[test]
fn lens_commit_probes() {
    let db = nail_db();
    let facts = facts_64x48();
    let params = params_rf50();
    let defaults = LensParams::default();
    let c = oracle::lens_commit(&db, &params, &defaults, &facts).expect("commit");
    println!(
        "rf50 commit: method={} flags={} hash={:016x} v={:?} lens={} cam={} crop={} focal={} ap={} dist={} geom={} nan={} tca={} mods={:#x} autoscale={:?}",
        c.method,
        c.modify_flags,
        c.hash,
        c.v,
        c.lens_found,
        c.cam_found,
        c.crop,
        c.focal,
        c.aperture,
        c.distance,
        c.target_geom,
        c.do_nan,
        c.tca_override,
        c.mods_done,
        c.autoscale
    );
    assert!(c.lens_found && c.cam_found);
    assert_eq!(c.modify_flags, LENS_MODFLAG_ALL);
    assert_eq!(c.target_geom, LENS_GEOM_RECTILINEAR);
    assert!(!c.do_nan, "rectilinear target disables NaN guards");
    assert_eq!(
        c.mods_done & (LF_MODIFY_TCA | LF_MODIFY_VIGNETTING | LF_MODIFY_DISTORTION),
        LF_MODIFY_TCA | LF_MODIFY_VIGNETTING | LF_MODIFY_DISTORTION,
        "all three legs armed, geometry/scale off at unit scale"
    );
    assert_eq!(c.mods_done & (LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE), 0);
    assert_eq!(c.mods_done, 0x0b);
    assert_eq!(c.hash, 0xa33c35939b0286aa);
    assert_eq!(c.autoscale, 1.0027083);
    assert_eq!(c.v, [0.0, 0.5, 0.5]);
    assert_eq!(
        (c.crop, c.focal, c.aperture, c.distance),
        (1.0, 50.0, 8.0, 10.0)
    );
    assert!(!c.tca_override);
    // Second run: the hash is stable.
    let c2 = oracle::lens_commit(&db, &params, &defaults, &facts).expect("commit2");
    assert_eq!(c.hash, c2.hash, "params hash stable");
}

#[test]
fn lens_commit_unset_leg_mono_and_override() {
    let db = nail_db();
    let facts = facts_64x48();
    // Unset leg: method kept from params, everything else from defaults.
    let mut params = params_rf50();
    params.method = LENS_METHOD_ONLYVIGNETTE;
    params.has_been_set = false;
    let c = oracle::lens_commit(&db, &params, &LensParams::default(), &facts).expect("unset");
    println!(
        "unset: method={} flags={} lens={} cam={}",
        c.method, c.modify_flags, c.lens_found, c.cam_found
    );
    assert_eq!(c.method, LENS_METHOD_ONLYVIGNETTE, "method kept");
    assert!(
        !c.lens_found && !c.cam_found,
        "empty default names match nothing"
    );
    assert_eq!(c.modify_flags, LENS_MODFLAG_ALL, "flags from defaults");
    assert_eq!(c.mods_done, 0, "no modifier on the unset bypass");
    // Monochrome strips TCA at commit.
    let mono = LensFacts {
        flags: 32768,
        ..facts
    };
    let c = oracle::lens_commit(&db, &params_rf50(), &LensParams::default(), &mono).expect("mono");
    assert_eq!(c.modify_flags, LENS_MODFLAG_DIST_VIGN);
    assert_eq!(c.mods_done & LF_MODIFY_TCA, 0, "no TCA leg on mono");
    // Manual TCA override arms the custom calibration.
    let mut tca = params_rf50();
    tca.tca_override = true;
    tca.tca_r = 1.001;
    tca.tca_b = 0.999;
    let c = oracle::lens_commit(&db, &tca, &LensParams::default(), &facts).expect("tca");
    println!(
        "tca-override: tca={} mods={:#x}",
        c.tca_override, c.mods_done
    );
    assert!(c.tca_override);
    assert_ne!(c.mods_done & LF_MODIFY_TCA, 0);
    assert_eq!(c.mods_done, 0x0b);
    // Mismatch: nothing found, autoscale sentinel.
    let mut miss = params_rf50();
    miss.camera = "NoSuchMaker NoSuchModel".to_string();
    miss.lens = "NoSuch Lens 000mm".to_string();
    let c = oracle::lens_commit(&db, &miss, &LensParams::default(), &facts).expect("miss");
    println!(
        "miss: lens={} cam={} autoscale={} mods={:#x}",
        c.lens_found, c.cam_found, c.autoscale, c.mods_done
    );
    assert!(!c.lens_found && !c.cam_found);
    assert_eq!(c.autoscale, -1.0);
    assert_eq!(c.mods_done, 0, "no modifier on the bypass leg");
}

/// One pinned correction run over the full-frame ROI.
#[allow(clippy::too_many_arguments)]
fn run_leg(
    db: &NailDb,
    facts: &LensFacts,
    roi: &LensRoi,
    input: &[f32],
    name: &str,
    params: &LensParams,
    want: (u64, i32, f32, (i32, i32)),
) -> oracle::LensRun {
    let out = oracle::run_lens(db, params, facts, roi, roi, input).expect("run");
    println!(
        "{name}: hash={:016x} mods={:#x} autoscale={:?} grid={}/{} filter={}",
        hash_pixels(&out.pixels),
        out.mods_done,
        out.autoscale,
        out.grid_coords,
        out.grid_vig,
        out.filter_id
    );
    assert_eq!(out.filter_id, INTERP_BICUBIC, "{name}: warp filter");
    assert_eq!(hash_pixels(&out.pixels), want.0, "{name}: pixels");
    assert_eq!(out.mods_done, want.1, "{name}: mods");
    assert_eq!(out.autoscale, want.2, "{name}: autoscale");
    assert_eq!(
        (out.grid_coords, out.grid_vig),
        want.3,
        "{name}: grid steps"
    );
    out
}

#[test]
fn lens_correction_legs() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    let base = params_rf50();
    let all = run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "all",
        &base,
        (0x25d053c2e5ee74bd, 0x0b, 1.0027083, (8, 1)),
    );
    let dist = LensParams {
        modify_flags: LENS_MODIFY_DISTORTION,
        ..base.clone()
    };
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "dist-only",
        &dist,
        (0xcb959459fa0478bc, 0x08, 1.0017066, (8, 0)),
    );
    let tca = LensParams {
        modify_flags: LENS_MODIFY_TCA,
        ..base.clone()
    };
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "tca-only",
        &tca,
        (0x0e8763e74a30c402, 0x01, 1.001, (8, 0)),
    );
    let vig = LensParams {
        modify_flags: LENS_MODIFY_VIGNETTING,
        ..base.clone()
    };
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "vig-only",
        &vig,
        (0xf279c1b3a07371a3, 0x02, 1.0, (0, 1)),
    );
    assert_ne!(
        hash_pixels(&all.pixels),
        hash_pixels(&input),
        "correction changes pixels"
    );
}

#[test]
fn lens_correction_variants() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    let base = params_rf50();
    let inv = LensParams {
        inverse: LENS_MODE_DISTORT,
        ..base.clone()
    };
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "inverse",
        &inv,
        (0xdaf8e0b0bd3fde32, 0x0b, 0.99800295, (8, 1)),
    );
    let scaled = LensParams {
        scale: 1.2,
        ..base.clone()
    };
    let s = run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "scale-1.2",
        &scaled,
        (0x5bee462beee8a9b8, 0x2b, 1.0027083, (8, 1)),
    );
    assert_ne!(
        s.mods_done & LF_MODIFY_SCALE,
        0,
        "non-unit scale arms the scale leg"
    );
    let fisheye = LensParams {
        target_geom: LENS_GEOM_FISHEYE,
        ..base.clone()
    };
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "target-fisheye",
        &fisheye,
        (0x538424f273dc18e0, 0x1b, 1.0623456, (2, 1)),
    );
    let mut tca_ov = base.clone();
    tca_ov.tca_override = true;
    tca_ov.tca_r = 1.001;
    tca_ov.tca_b = 0.999;
    run_leg(
        &db,
        &facts,
        &roi,
        &input,
        "tca-override",
        &tca_ov,
        (0x438bd6a65914e12d, 0x0b, 1.0027083, (8, 1)),
    );
}

#[test]
fn lens_fisheye_and_compact_runs() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    // Fisheye lens on its native mount.
    let fish = LensParams {
        camera: "E-P1".to_string(),
        lens: "Samyang 7.5mm f/3.5 UMC Fish-eye MFT".to_string(),
        focal: 7.5,
        aperture: 3.5,
        distance: 10.0,
        ..LensParams::default()
    };
    let out = oracle::run_lens(&db, &fish, &facts, &roi, &roi, &input).expect("fish run");
    println!(
        "fish: hash={:016x} mods={:#x} grid={}/{} filter={}",
        hash_pixels(&out.pixels),
        out.mods_done,
        out.grid_coords,
        out.grid_vig,
        out.filter_id
    );
    // UP3-2 pin: lens.cc asks lensfun per pixel now, so the step-1 rows
    // (`_lens_grid_eval` with n > 1) move by the row/single-pixel difference.
    assert_eq!(hash_pixels(&out.pixels), 0x704ad18476f38227);
    assert_eq!(out.mods_done, 0x1b, "fisheye needs the geometry leg");
    assert_eq!((out.grid_coords, out.grid_vig), (1, 1));
    assert_eq!(out.filter_id, INTERP_BICUBIC);
    // Fixed-lens compact, empty lens name.
    let r1 = LensParams {
        camera: "DSC-R1".to_string(),
        focal: 14.0,
        aperture: 2.8,
        distance: 10.0,
        ..LensParams::default()
    };
    let out = oracle::run_lens(&db, &r1, &facts, &roi, &roi, &input).expect("r1 run");
    println!(
        "r1: hash={:016x} mods={:#x} grid={}/{}",
        hash_pixels(&out.pixels),
        out.mods_done,
        out.grid_coords,
        out.grid_vig
    );
    assert_eq!(hash_pixels(&out.pixels), 0x0837dc18c605aaaf);
    assert_eq!(
        out.pixels, input,
        "empty lens name bypasses: commit skips the lookup"
    );
    assert_eq!(out.mods_done, 0x0);
    assert_eq!((out.grid_coords, out.grid_vig), (-1, -1));
}

#[test]
fn lens_vignette_legs() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    for (strength, want) in [
        (0.0, 0x0837dc18c605aaaf),
        (0.25, 0x163286c5cd57b86e),
        (0.5, 0x04ce5038a4b8c6e5),
        (1.0, 0x35f2144f6505f446),
    ] {
        let p = LensParams {
            method: LENS_METHOD_ONLYVIGNETTE,
            v_strength: strength,
            ..LensParams::default()
        };
        let out = oracle::run_lens(&db, &p, &facts, &roi, &roi, &input).expect("vig run");
        println!(
            "vig-only s={strength}: hash={:016x} mods={:#x} grid={}/{}",
            hash_pixels(&out.pixels),
            out.mods_done,
            out.grid_coords,
            out.grid_vig
        );
        assert_eq!(hash_pixels(&out.pixels), want, "strength {strength}");
        assert_eq!(out.mods_done, 0x0);
        assert_eq!((out.grid_coords, out.grid_vig), (-1, -1));
        if strength == 0.0 {
            assert_eq!(out.pixels, input, "zero strength is the identity");
        }
    }
    // Lensfun + vignette preprocessing.
    let mut p = params_rf50();
    p.v_strength = 0.5;
    let out = oracle::run_lens(&db, &p, &facts, &roi, &roi, &input).expect("lf+vig");
    println!(
        "lf+vig: hash={:016x} mods={:#x}",
        hash_pixels(&out.pixels),
        out.mods_done
    );
    assert_eq!(hash_pixels(&out.pixels), 0xfdb0b6f4269f9e4d);
    assert_eq!(out.mods_done, 0x0b);
}

#[test]
fn lens_geometry() {
    let db = nail_db();
    let facts = facts_64x48();
    let roi = full_roi(64, 48);
    let params = params_rf50();
    // Full-frame ROI survives the warp unexpanded (expansion clamps to frame).
    let rin = oracle::lens_roi_in(&db, &params, &facts, &roi).expect("roi");
    println!("roi lf: x={} y={} w={} h={}", rin.x, rin.y, rin.w, rin.h);
    assert_eq!((rin.x, rin.y, rin.w, rin.h), (0, 0, 64, 48));
    // Sub-frame ROI expands outward for the warp.
    let sub = LensRoi {
        x: 16,
        y: 12,
        w: 32,
        h: 24,
        scale: 1.0,
    };
    let rin_sub = oracle::lens_roi_in(&db, &params, &facts, &sub).expect("roi sub");
    println!(
        "roi sub: x={} y={} w={} h={}",
        rin_sub.x, rin_sub.y, rin_sub.w, rin_sub.h
    );
    assert!(rin_sub.x <= sub.x && rin_sub.y <= sub.y, "expands outward");
    assert!(rin_sub.x + rin_sub.w >= sub.x + sub.w);
    assert!(rin_sub.y + rin_sub.h >= sub.y + sub.h);
    assert_eq!(
        (rin_sub.x, rin_sub.y, rin_sub.w, rin_sub.h),
        (14, 10, 34, 26)
    );
    let vg = LensParams {
        method: LENS_METHOD_ONLYVIGNETTE,
        ..LensParams::default()
    };
    let rin_vg = oracle::lens_roi_in(&db, &vg, &facts, &roi).expect("roi vg");
    assert_eq!(rin_vg, roi, "vignette leg keeps the roi");
    // Tiling fields per method (+1 factor with vignette preprocessing).
    let t = oracle::lens_tiling(&db, &params, &facts).expect("tiling");
    println!("tiling lf: {t:?}");
    assert_eq!(t, [4.5, 1.5, 0.0, 4.0, 1.0]);
    let mut p_vig = params.clone();
    p_vig.v_strength = 0.5;
    let t = oracle::lens_tiling(&db, &p_vig, &facts).expect("tiling vig");
    assert_eq!(t[0], 5.5, "vignette preprocessing adds one buffer");
    let t = oracle::lens_tiling(&db, &vg, &facts).expect("tiling vg");
    assert_eq!(t, [2.0, 1.0, 0.0, 4.0, 1.0]);
    // Forward/back point transforms (pinned values, not roundtrip identity).
    let mut pts = vec![0.0, 0.0, 63.0, 0.0, 0.0, 47.0, 63.0, 47.0, 32.0, 24.0];
    let ran = oracle::lens_distort(&db, &params, &facts, false, &mut pts).expect("distort");
    println!("distort fwd: ran={ran} pts={pts:?}");
    assert!(ran);
    assert_eq!(
        pts,
        vec![
            0.01724786,
            0.016569547,
            62.982754,
            0.016569547,
            0.01724786,
            46.98343,
            62.982754,
            46.98343,
            32.0033,
            24.003298
        ]
    );
    let mut back = pts.clone();
    let ran = oracle::lens_distort(&db, &params, &facts, true, &mut back).expect("back");
    println!("distort back: ran={ran} pts={back:?}");
    assert!(ran);
    assert_eq!(
        back,
        vec![
            -5.1558873e-6,
            -2.5987372e-6,
            63.000008,
            -2.5987372e-6,
            -5.1558873e-6,
            47.0,
            63.000008,
            47.0,
            31.999924,
            24.0
        ]
    );
    let mut pts_vg = vec![1.0, 2.0];
    let ran = oracle::lens_distort(&db, &vg, &facts, false, &mut pts_vg).expect("distort vg");
    assert!(!ran, "vignette method transforms nothing");
    assert_eq!(pts_vg, vec![1.0, 2.0]);
    // Mask warp over a single-channel plane.
    let mask_in: Vec<f32> = (0..64 * 48).map(|i| (i % 64) as f32 / 64.0).collect();
    let m = oracle::lens_distort_mask(&db, &params, &facts, &roi, &roi, &mask_in).expect("mask");
    println!(
        "mask: hash={:016x} filter={}",
        hash_pixels(&m.pixels),
        m.filter_id
    );
    assert_eq!(hash_pixels(&m.pixels), 0xcf4657ccd420d7d7);
    assert_eq!(m.filter_id, INTERP_BICUBIC);
}

#[test]
fn lens_mismatch_bypass() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    let mut miss = params_rf50();
    miss.camera = "NoSuchMaker NoSuchModel".to_string();
    miss.lens = "NoSuch Lens 000mm".to_string();
    let out = oracle::run_lens(&db, &miss, &facts, &roi, &roi, &input).expect("miss run");
    println!(
        "miss: mods={:#x} grid={}/{}",
        out.mods_done, out.grid_coords, out.grid_vig
    );
    assert_eq!(out.pixels, input, "missed lookup bypasses byte-identical");
    assert_eq!(out.mods_done, 0);
    assert_eq!(out.grid_coords, -1);
    assert_eq!(out.grid_vig, -1);
}

#[test]
fn lens_determinism() {
    let db = nail_db();
    let facts = facts_64x48();
    let input = synth_plane(64, 48);
    let roi = full_roi(64, 48);
    let params = params_rf50();
    let a = oracle::run_lens(&db, &params, &facts, &roi, &roi, &input).expect("run a");
    let b = oracle::run_lens(&db, &params, &facts, &roi, &roi, &input).expect("run b");
    assert_eq!(a.pixels, b.pixels, "pixels bitwise stable");
    assert_eq!(a.mods_done, b.mods_done);
    assert_eq!(a.autoscale.to_bits(), b.autoscale.to_bits());
    assert_eq!((a.grid_coords, a.grid_vig), (b.grid_coords, b.grid_vig));
}

#[test]
fn lens_rejects_bad_input() {
    let db = nail_db();
    let facts = facts_64x48();
    let roi = full_roi(64, 48);
    let params = params_rf50();
    let input = synth_plane(64, 48);
    // Empty / short buffers.
    assert!(oracle::run_lens(&db, &params, &facts, &roi, &roi, &[]).is_err());
    assert!(oracle::run_lens(&db, &params, &facts, &roi, &roi, &input[..100]).is_err());
    // Zero dims.
    let zero = LensRoi { w: 0, h: 48, ..roi };
    assert!(oracle::run_lens(&db, &params, &facts, &zero, &roi, &input).is_err());
    let zero = LensRoi { w: 64, h: 0, ..roi };
    assert!(oracle::run_lens(&db, &params, &facts, &roi, &zero, &input).is_err());
    // Out of frame.
    let oob = LensRoi { x: 60, w: 8, ..roi };
    assert!(oracle::run_lens(&db, &params, &facts, &oob, &roi, &input).is_err());
    let oob = LensRoi { x: -1, ..roi };
    assert!(oracle::run_lens(&db, &params, &facts, &oob, &roi, &input).is_err());
    let bad_full = LensFacts { full_w: 0, ..facts };
    assert!(oracle::run_lens(&db, &params, &bad_full, &roi, &roi, &input).is_err());
    // NUL strings.
    let mut nul = params.clone();
    nul.lens = "a\0b".to_string();
    assert!(oracle::run_lens(&db, &nul, &facts, &roi, &roi, &input).is_err());
    assert!(oracle::lens_sanitize("a\0b").is_err());
    // Odd point count.
    assert!(oracle::lens_distort(&db, &params, &facts, false, &mut [1.0, 2.0, 3.0]).is_err());
    // Mask legs reject the same way.
    let mask_in = vec![0.0f32; 64 * 48];
    assert!(oracle::lens_distort_mask(&db, &params, &facts, &roi, &roi, &[]).is_err());
    assert!(oracle::lens_distort_mask(&db, &params, &facts, &zero, &roi, &mask_in).is_err());
    // Bad nail dir.
    assert!(NailDb::load_dir(&nail_dir().join("no-such-dir")).is_err());
    // Defaults rejects non-positive frames (M1).
    let mut bad_exif = LensExifFacts {
        maker: "Canon".to_string(),
        model: "Canon EOS R5".to_string(),
        lens: "Canon RF 50mm F1.8 STM".to_string(),
        focal: 50.0,
        aperture: 8.0,
        focus_distance: 10.0,
        crop: 1.0,
        monochrome: false,
        correction: 0,
        full_w: 0,
        full_h: 48,
    };
    assert!(oracle::lens_defaults(&db, &bad_exif).is_err());
    bad_exif.full_w = 64;
    bad_exif.full_h = -1;
    assert!(oracle::lens_defaults(&db, &bad_exif).is_err());
}

/// Isolation child entry: runs the bare `Load()` stats and prints one
/// `ORACLE_LENS_STATS` line (or `NO_DATA`), then returns.
fn isolation_child_main() {
    match oracle::lens_default_db_stats().expect("child stats") {
        None => println!("ORACLE_LENS_STATS NO_DATA"),
        Some(s) => println!(
            "ORACLE_LENS_STATS cameras={} lenses={} mounts={} r5={} rm5={} x2d={} probe={}",
            s.cameras, s.lenses, s.mounts, s.r5, s.rm5, s.x2d, s.probe
        ),
    }
}

/// Spawns this test binary filtered to `test` with `env` extras, returning
/// the child's `ORACLE_LENS_STATS` payload line (if any).
fn spawn_self_stats(test: &str, env: &[(&str, &str)]) -> Option<String> {
    let exe = std::env::current_exe().expect("current exe");
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", test, "--nocapture", "--include-ignored"])
        .env("ORACLE_LENS_ISOLATION_CHILD", "1");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn self");
    assert!(out.status.success(), "child failed: {out:?}");
    let stdout_text = String::from_utf8_lossy(&out.stdout);
    stdout_text
        .lines()
        .find(|l| l.starts_with("ORACLE_LENS_STATS"))
        .map(str::to_string)
}

fn parse_stats(line: &str) -> (i32, i32, i32, bool, bool, bool, bool) {
    let get = |key: &str| {
        let field = line.split_whitespace().find(|f| f.starts_with(key));
        assert!(field.is_some(), "field {key} missing in {line:?}");
        field.unwrap().split('=').nth(1).unwrap()
    };
    (
        get("cameras=").parse().unwrap(),
        get("lenses=").parse().unwrap(),
        get("mounts=").parse().unwrap(),
        get("r5=").parse().unwrap(),
        get("rm5=").parse().unwrap(),
        get("x2d=").parse().unwrap(),
        get("probe=").parse().unwrap(),
    )
}

const MARKER_XML: &str = "\
<lensdatabase version=\"1\">
    <camera>
        <maker>ORACLE</maker>
        <model>ISOLATION PROBE</model>
        <mount>oracle-probe</mount>
        <cropfactor>1.0</cropfactor>
    </camera>
</lensdatabase>
";

#[test]
fn lens_isolation_nail_equivalent() {
    if std::env::var_os("ORACLE_LENS_ISOLATION_CHILD").is_some() {
        isolation_child_main();
        return;
    }
    // Plant the marker under an empty XDG tree: the child must read it.
    let t = std::env::temp_dir().join(format!("oracle-lens-iso-{}", std::process::id()));
    let user_dir = t.join("lensfun");
    std::fs::create_dir_all(&user_dir).expect("mkdir marker dir");
    std::fs::write(user_dir.join("oracle-marker.xml"), MARKER_XML).expect("write marker");
    let xdg = t.to_str().expect("tmp utf8").to_string();
    let line = spawn_self_stats("lens_isolation_nail_equivalent", &[("XDG_DATA_HOME", &xdg)]);
    std::fs::remove_dir_all(&t).ok();
    let line = line.expect("child printed no ORACLE_LENS_STATS line");
    if line == "ORACLE_LENS_STATS NO_DATA" {
        eprintln!("SKIP (coverage gap): default Load() found no data anywhere");
        return;
    }
    let (cc, cl, cm, r5, rm5, x2d, probe) = parse_stats(&line);
    let nail = oracle::lens_db_stats(&nail_db()).expect("nail stats");
    println!("child: {line}");
    println!(
        "nail: cameras={} lenses={} mounts={} r5={} rm5={} x2d={} probe={}",
        nail.cameras, nail.lenses, nail.mounts, nail.r5, nail.rm5, nail.x2d, nail.probe
    );
    assert_eq!(cc, nail.cameras + 1, "child sees the marker camera");
    assert_eq!(cl, nail.lenses, "lens count equals the nail load");
    assert_eq!(cm, nail.mounts, "mount count equals the nail load");
    assert!(r5 && rm5, "known bodies hit on both sides");
    assert!(nail.r5 && nail.rm5);
    assert!(!x2d && !nail.x2d, "X2D misses on both sides (isolation)");
    assert!(probe && !nail.probe, "marker hits only in the child");
}

/// Tower one-shot probe (NOT run in this lane): same child without the XDG
/// override, reporting only whether the real user snapshot resolves X2D.
#[test]
#[ignore = "tower one-shot probe: reports X2D resolution without isolation; never run in-lane"]
fn user_snapshot_differs() {
    if std::env::var_os("ORACLE_LENS_ISOLATION_CHILD").is_some() {
        isolation_child_main();
        return;
    }
    let line = spawn_self_stats("user_snapshot_differs", &[]);
    match line.as_deref() {
        None => eprintln!("user snapshot probe: no stats line (child failed?)"),
        Some("ORACLE_LENS_STATS NO_DATA") => eprintln!("user snapshot probe: NO_DATA"),
        Some(stats) => {
            let (_, _, _, _, _, x2d, _) = parse_stats(stats);
            eprintln!("user snapshot probe: X2D resolves = {x2d} ({stats})");
        }
    }
}
