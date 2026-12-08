// SPDX-License-Identifier: GPL-3.0-or-later
//! `lens` product module against the verbatim upstream oracle: defaults,
//! commit probes, correction/vignette pixels, geometry, bypass legs, and
//! determinism. Every pixel gate is bitwise (`to_bits` per lane); hashes
//! print for the report.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::excessive_precision,
    clippy::unreadable_literal,
    clippy::too_many_arguments
)]

use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use lightamer_iop_geom::modules::lens::{LensCommit, LensModule, WARP_INTERP};
use lightamer_iop_traits::{
    CfaPattern, ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo, PipeKind,
    PipeState, Plane, PlaneMut, RawFacts, RenderNotice, Roi, RoiCtx,
};
use lightamer_lensfun::LensfunDb;
use lightamer_oracle as oracle;
use lightamer_raster::interpolation::InterpolatorKind;
use oracle::{
    LENS_GEOM_FISHEYE, LENS_METHOD_LENSFUN, LENS_METHOD_ONLYVIGNETTE, LENS_MODE_DISTORT,
    LENS_MODFLAG_DIST_VIGN, LENS_MODIFY_DISTORTION, LENS_MODIFY_TCA, LENS_MODIFY_VIGNETTING,
    LF_MODIFY_TCA, LensExifFacts, LensFacts, LensParams, LensRoi, NailDb,
};
use serde_json::{Map, Value, json};

/// Nail database dir (same derivation as the seat's pins).
fn nail_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db")
}

/// Serializes database loads in this binary: lensfun parsing briefly
/// switches `LC_NUMERIC` process-wide, so the seat's single product load
/// and the per-test oracle loads must never overlap (seat convention).
static LOAD_GUARD: Mutex<()> = Mutex::new(());

/// The product database handle, loaded once and shared read-only.
static PRODUCT_NAIL: LazyLock<Arc<LensfunDb>> = LazyLock::new(|| {
    let mut db = LensfunDb::open().expect("seat db opens");
    db.load_dir(&nail_dir()).expect("nail data loads");
    Arc::new(db)
});

/// Loads both sides' nail handles under the load guard.
fn test_dbs() -> (Arc<LensfunDb>, NailDb) {
    let _guard = LOAD_GUARD.lock().unwrap();
    let product = Arc::clone(&PRODUCT_NAIL);
    let oracle = NailDb::load_dir(&nail_dir()).expect("oracle nail loads");
    (product, oracle)
}

/// Product module with the injected nail handle.
fn module_with_nail(db: &Arc<LensfunDb>) -> lightamer_iop_traits::SharedModule {
    LensModule::with_db(Arc::clone(db))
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

/// Synthetic RGBA plane: gradients + grid lines + corner blocks (B8-3 shape).
/// Pinned input bits: `midpoint` would round the blue lane differently.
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

/// Asserts bitwise equality lane by lane, printing both hashes on failure.
fn assert_gate(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_eq!(ours.len(), theirs.len(), "{label}: length");
    for (i, (a, b)) in ours.iter().zip(theirs.iter()).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{label}: lane {i} differs (ours {:016x} vs theirs {:016x})",
            hash_pixels(ours),
            hash_pixels(theirs)
        );
    }
}

/// EXIF-only image facts over a `w` x `h` frame.
#[allow(clippy::too_many_arguments)]
fn exif_image(
    maker: &str,
    model: &str,
    lens: &str,
    focal: f32,
    aperture: f32,
    focus: f32,
    crop: f32,
    w: u32,
    h: u32,
) -> ImageInfo {
    ImageInfo::new(w, h, ColorSpace::Rgb).with_exif(ExifFacts {
        maker: ExifStr::new(maker),
        model: ExifStr::new(model),
        lens: ExifStr::new(lens),
        focal_length: focal,
        aperture,
        focus_distance: focus,
        crop,
        baseline_exposure: 0.0,
        exposure_bias: EXPOSURE_BIAS_UNSET,
        highlight_preservation: 0.0,
        orientation: 0,
    })
}

/// Attaches monochrome sensor facts (the mono legs).
fn with_mono(image: &ImageInfo) -> ImageInfo {
    image.with_raw(RawFacts {
        black: [0; 4],
        white: 65535,
        wb: [1.0; 4],
        xyz_to_cam_d65: None,
        cam_to_xyz_d65: None,
        cfa: CfaPattern::None,
        crop_x: 0,
        crop_y: 0,
        p_width: image.width as i32,
        p_height: image.height as i32,
        uncropped_width: image.width as i32,
        uncropped_height: image.height as i32,
        linear_response_limit: 1.0,
        iso: 0.0,
        hdr: false,
        four_bayer: false,
        s_raw: false,
        monochrome: true,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    })
}

/// Product parameter map with identical values to one oracle param set.
fn ours_from(p: &LensParams) -> Map<String, Value> {
    let json = json!({
        "method": {"type": "int", "value": p.method},
        "modify_flags": {"type": "int", "value": p.modify_flags},
        "inverse": {"type": "int", "value": p.inverse},
        "scale": {"type": "float", "value": p.scale},
        "crop": {"type": "float", "value": p.crop},
        "focal": {"type": "float", "value": p.focal},
        "aperture": {"type": "float", "value": p.aperture},
        "distance": {"type": "float", "value": p.distance},
        "target_geom": {"type": "int", "value": p.target_geom},
        "camera": {"type": "text", "value": p.camera},
        "lens": {"type": "text", "value": p.lens},
        "tca_override": {"type": "bool", "value": p.tca_override},
        "tca_r": {"type": "float", "value": p.tca_r},
        "tca_b": {"type": "float", "value": p.tca_b},
        "cor_dist_ft": {"type": "float", "value": p.cor_dist_ft},
        "cor_vig_ft": {"type": "float", "value": p.cor_vig_ft},
        "cor_ca_r_ft": {"type": "float", "value": p.cor_ca_r_ft},
        "cor_ca_b_ft": {"type": "float", "value": p.cor_ca_b_ft},
        "scale_md_v1": {"type": "float", "value": p.scale_md_v1},
        "md_version": {"type": "int", "value": p.md_version},
        "scale_md": {"type": "float", "value": p.scale_md},
        "has_been_set": {"type": "bool", "value": p.has_been_set},
        "v_strength": {"type": "float", "value": p.v_strength},
        "v_radius": {"type": "float", "value": p.v_radius},
        "v_steepness": {"type": "float", "value": p.v_steepness},
    });
    json.as_object().cloned().expect("object literal")
}

/// Runs our module over one tight RGBA tile: commit, then process.
fn run_ours(
    module: &lightamer_iop_traits::SharedModule,
    image: &ImageInfo,
    params: &Map<String, Value>,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let rin = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let mut output = vec![0.0f32; input.len()];
    let input_plane =
        Plane::from_slice(input, width, height, width as usize * 4).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice(&mut output, width, height, width as usize * 4).expect("output plane");
    let mut state = PipeState::from_image(image);
    module
        .process(&data, &input_plane, &mut output_plane, rin, rin, &mut state)
        .expect("process");
    output
}

/// Scalar snapshot of a commit product (the owned lens copy has no `Clone`,
/// so gates read through one borrow into this).
#[derive(Debug)]
#[expect(clippy::struct_excessive_bools)]
// Four probe flags mirror four oracle booleans 1:1.
struct Probes {
    method: i32,
    modify_flags: i32,
    v: [f32; 3],
    lens_found: bool,
    cam_found: bool,
    crop: f32,
    focal: f32,
    aperture: f32,
    distance: f32,
    target_geom: i32,
    do_nan: bool,
    tca_override: bool,
    mods_done: i32,
    autoscale: f32,
}

/// Commits our module and snapshots the probes.
fn commit_ours(
    module: &lightamer_iop_traits::SharedModule,
    image: &ImageInfo,
    params: &Map<String, Value>,
) -> (lightamer_iop_traits::CommitData, Probes) {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let c = data.downcast_ref::<LensCommit>().expect("lens commit");
    let probes = Probes {
        method: c.method,
        modify_flags: c.modify_flags,
        v: [c.v_strength, c.v_radius, c.v_steepness],
        lens_found: c.lens_found,
        cam_found: c.cam_found,
        crop: c.crop,
        focal: c.focal,
        aperture: c.aperture,
        distance: c.distance,
        target_geom: c.target_geom,
        do_nan: c.do_nan_checks,
        tca_override: c.tca_override,
        mods_done: c.mods_done,
        autoscale: c.autoscale,
    };
    (data, probes)
}

#[test]
fn module_resolves_and_describes() {
    let module = lightamer_iop_geom::lookup_implemented("lens").expect("implemented");
    assert_eq!(module.id(), "lens");
    assert_eq!(module.desc().params.fields.expect("fields").len(), 25);
    assert_eq!(WARP_INTERP, InterpolatorKind::Bicubic);
    let flags = module.desc().flags.expect("flags");
    assert!(flags.contains(lightamer_iop_traits::ModuleFlags::TILING));
    assert!(flags.contains(lightamer_iop_traits::ModuleFlags::TILING_FULL_ROI));
    assert!(flags.contains(lightamer_iop_traits::ModuleFlags::DISTORT));
}

/// Reads one float cell back as exact bits (f32 survives the JSON f64 hop).
fn cell_f32(params: &Map<String, Value>, name: &str) -> f32 {
    params[name]["value"].as_f64().expect("float cell") as f32
}

/// Reads one int cell back.
fn cell_int(params: &Map<String, Value>, name: &str) -> i32 {
    i32::try_from(params[name]["value"].as_i64().expect("int cell")).expect("i32")
}

/// Reads one text cell back.
fn cell_text<'a>(params: &'a Map<String, Value>, name: &str) -> &'a str {
    params[name]["value"].as_str().expect("text cell")
}

#[test]
fn sanitize_pins_through_defaults() {
    // The sanitizer has no product entry of its own: unknown bodies keep
    // the sanitized EXIF lens name verbatim (no writeback without a hit).
    let (product, _) = test_dbs();
    let module = module_with_nail(&product);
    for (input, want) in [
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
    ] {
        let image = exif_image(
            "NoSuchMaker",
            "NoSuchModel",
            input,
            50.0,
            8.0,
            0.0,
            1.0,
            64,
            48,
        );
        let got = module.image_defaults(&image, true, PipeKind::Full);
        assert_eq!(cell_text(&got.params, "lens"), want, "input {input:?}");
        // Oracle cross-check on the same string.
        assert_eq!(oracle::lens_sanitize(input).expect("oracle"), want);
    }
}

/// Five CC0 EXIF shapes (B8-3 table; frame sizes are the bodies' specs).
fn cc0_shapes() -> Vec<(&'static str, LensExifFacts, ImageInfo)> {
    [
        (
            "A7R5",
            "SONY",
            "ILCE-7RM5",
            "FE 50mm F1.2 GM",
            50.0,
            1.2,
            1.0,
            9504,
            6336,
        ),
        (
            "Z8",
            "NIKON CORPORATION",
            "NIKON Z 8",
            "Nikkor Z 14-24mm f/2.8 S",
            24.0,
            8.0,
            1.0,
            8256,
            5504,
        ),
        (
            "5D3",
            "Canon",
            "Canon EOS 5D Mark III",
            "EF70-200mm f/2.8L IS II USM",
            70.0,
            2.8,
            1.0,
            5760,
            3840,
        ),
        (
            "GFX100S",
            "FUJIFILM",
            "GFX100S",
            "GF45mmF2.8 R WR",
            45.0,
            4.0,
            0.8,
            11648,
            8736,
        ),
        (
            "X-T5",
            "FUJIFILM",
            "X-T5",
            "XF18mmF2 R",
            18.0,
            4.0,
            1.5,
            7728,
            5152,
        ),
    ]
    .into_iter()
    .map(|(name, maker, model, lens, focal, aperture, crop, w, h)| {
        (
            name,
            LensExifFacts {
                maker: maker.to_string(),
                model: model.to_string(),
                lens: lens.to_string(),
                focal,
                aperture,
                focus_distance: 0.0,
                crop,
                monochrome: false,
                correction: 0,
                full_w: w,
                full_h: h,
            },
            exif_image(
                maker, model, lens, focal, aperture, 0.0, crop, w as u32, h as u32,
            ),
        )
    })
    .collect()
}

#[test]
fn defaults_cc0_table() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    for (name, facts, image) in cc0_shapes() {
        let want = oracle::lens_defaults(&oracle_db, &facts).expect("oracle defaults");
        let got = module.image_defaults(&image, true, PipeKind::Full);
        println!(
            "{name}: lens={:?} scale={:?} flags={}",
            cell_text(&got.params, "lens"),
            cell_f32(&got.params, "scale"),
            cell_int(&got.params, "modify_flags")
        );
        assert_eq!(cell_text(&got.params, "lens"), want.lens, "{name}: lens");
        assert_eq!(
            cell_text(&got.params, "camera"),
            want.camera,
            "{name}: camera"
        );
        assert_eq!(
            cell_f32(&got.params, "crop").to_bits(),
            want.crop.to_bits(),
            "{name}: crop"
        );
        assert_eq!(
            cell_f32(&got.params, "scale").to_bits(),
            want.scale.to_bits(),
            "{name}: scale"
        );
        assert_eq!(
            cell_int(&got.params, "modify_flags"),
            want.modify_flags,
            "{name}: flags"
        );
        assert_eq!(
            cell_f32(&got.params, "distance").to_bits(),
            want.distance.to_bits(),
            "{name}: distance"
        );
        assert_eq!(
            cell_int(&got.params, "target_geom"),
            want.target_geom,
            "{name}: geom"
        );
        assert_eq!(
            cell_int(&got.params, "method"),
            want.method,
            "{name}: method"
        );
        assert_eq!(
            cell_f32(&got.params, "aperture").to_bits(),
            want.aperture.to_bits(),
            "{name}: aperture"
        );
        assert_eq!(
            cell_f32(&got.params, "focal").to_bits(),
            want.focal.to_bits(),
            "{name}: focal"
        );
        assert!(!got.enabled, "{name}: not enabled by default");
    }
}

#[test]
fn defaults_mono_and_r1_legs() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    // Monochrome strips TCA (the `correction != 0` oracle leg has no
    // product input: this pipe carries no embedded channel).
    let (_, facts, image) = &cc0_shapes()[2];
    let mut mono_facts = facts.clone();
    mono_facts.monochrome = true;
    let want = oracle::lens_defaults(&oracle_db, &mono_facts).expect("oracle mono");
    let got = module.image_defaults(&with_mono(image), true, PipeKind::Full);
    assert_eq!(want.modify_flags, LENS_MODFLAG_DIST_VIGN);
    assert_eq!(cell_int(&got.params, "modify_flags"), want.modify_flags);
    // Fixed-lens requery writes the shortest model back.
    let r1_facts = LensExifFacts {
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
    let r1_image = exif_image("Sony", "DSC-R1", "", 14.0, 2.8, 0.0, 1.0, 3880, 2600);
    let want = oracle::lens_defaults(&oracle_db, &r1_facts).expect("oracle r1");
    let got = module.image_defaults(&r1_image, true, PipeKind::Full);
    println!(
        "R1: lens={:?} crop={:?} scale={:?}",
        cell_text(&got.params, "lens"),
        cell_f32(&got.params, "crop"),
        cell_f32(&got.params, "scale")
    );
    assert_eq!(cell_text(&got.params, "lens"), want.lens);
    assert_eq!(cell_text(&got.params, "camera"), want.camera);
    assert_eq!(cell_f32(&got.params, "crop").to_bits(), want.crop.to_bits());
    assert_eq!(
        cell_f32(&got.params, "scale").to_bits(),
        want.scale.to_bits()
    );
    assert_eq!(cell_int(&got.params, "target_geom"), want.target_geom);
}

/// Asserts every commit probe bit-for-bit (the params hash excepted: ours
/// is our own stable hash, never compared).
fn assert_commit(label: &str, ours: &Probes, theirs: &oracle::LensCommit) {
    assert_eq!(ours.method, theirs.method, "{label}: method");
    assert_eq!(ours.modify_flags, theirs.modify_flags, "{label}: flags");
    assert_eq!(
        ours.v.map(f32::to_bits),
        theirs.v.map(f32::to_bits),
        "{label}: vignette triple"
    );
    assert_eq!(ours.lens_found, theirs.lens_found, "{label}: lens hit");
    assert_eq!(ours.cam_found, theirs.cam_found, "{label}: camera hit");
    assert_eq!(ours.crop.to_bits(), theirs.crop.to_bits(), "{label}: crop");
    assert_eq!(
        ours.focal.to_bits(),
        theirs.focal.to_bits(),
        "{label}: focal"
    );
    assert_eq!(
        ours.aperture.to_bits(),
        theirs.aperture.to_bits(),
        "{label}: aperture"
    );
    assert_eq!(
        ours.distance.to_bits(),
        theirs.distance.to_bits(),
        "{label}: distance"
    );
    assert_eq!(ours.target_geom, theirs.target_geom, "{label}: geom");
    assert_eq!(ours.do_nan, theirs.do_nan, "{label}: nan guards");
    assert_eq!(
        ours.tca_override, theirs.tca_override,
        "{label}: tca switch"
    );
    assert_eq!(ours.mods_done, theirs.mods_done, "{label}: mods");
    assert_eq!(
        ours.autoscale.to_bits(),
        theirs.autoscale.to_bits(),
        "{label}: autoscale"
    );
}

/// R5 + RF 50/1.8, all corrections (the seat's known-good pair).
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

fn facts_64x48() -> LensFacts {
    LensFacts {
        flags: 0,
        correction: 0,
        full_w: 64,
        full_h: 48,
    }
}

fn image_64x48() -> ImageInfo {
    exif_image("", "", "", 0.0, 0.0, 0.0, 1.0, 64, 48)
}

#[test]
fn commit_rf50_probes() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let params = params_rf50();
    let (_, ours) = commit_ours(&module, &image_64x48(), &ours_from(&params));
    let theirs = oracle::lens_commit(&oracle_db, &params, &LensParams::default(), &facts_64x48())
        .expect("oracle commit");
    println!(
        "rf50: method={} flags={} mods={:#x} autoscale={:?}",
        ours.method, ours.modify_flags, ours.mods_done, ours.autoscale
    );
    assert_commit("rf50", &ours, &theirs);
}

#[test]
fn commit_unset_leg() {
    // Unset leg: method kept from params, everything else from defaults.
    // The oracle takes its defaults as a second set; ours computes them
    // from the image — so the oracle's set is fed back from our own
    // defaults output, pinning the leg rather than the source.
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = exif_image(
        "Canon",
        "Canon EOS R5",
        "Canon RF 50mm F1.8 STM",
        50.0,
        8.0,
        0.0,
        1.0,
        64,
        48,
    );
    let mut params = params_rf50();
    params.method = LENS_METHOD_ONLYVIGNETTE;
    params.has_been_set = false;
    let (_, ours) = commit_ours(&module, &image, &ours_from(&params));
    let d = module.image_defaults(&image, true, PipeKind::Full).params;
    // Non-D10 cells are calloc-zero in a real `default_params` (the unset
    // leg never sees `$DEFAULT`s); the feedback set mirrors that.
    let oracle_defaults = LensParams {
        method: LENS_METHOD_LENSFUN,
        modify_flags: cell_int(&d, "modify_flags"),
        scale: cell_f32(&d, "scale"),
        crop: cell_f32(&d, "crop"),
        focal: cell_f32(&d, "focal"),
        aperture: cell_f32(&d, "aperture"),
        distance: cell_f32(&d, "distance"),
        target_geom: cell_int(&d, "target_geom"),
        camera: cell_text(&d, "camera").to_string(),
        lens: cell_text(&d, "lens").to_string(),
        tca_override: false,
        tca_r: 0.0,
        tca_b: 0.0,
        v_strength: 0.0,
        v_radius: 0.0,
        v_steepness: 0.0,
        ..LensParams::default()
    };
    let theirs = oracle::lens_commit(&oracle_db, &params, &oracle_defaults, &facts_64x48())
        .expect("oracle unset");
    println!(
        "unset: method={} flags={} lens={} cam={} mods={:#x}",
        ours.method, ours.modify_flags, ours.lens_found, ours.cam_found, ours.mods_done
    );
    assert_commit("unset", &ours, &theirs);
    // Same leg into the Lensfun method: defaults names resolve and arm.
    let mut params_lf = params_rf50();
    params_lf.method = LENS_METHOD_LENSFUN;
    params_lf.has_been_set = false;
    let (_, ours_lf) = commit_ours(&module, &image, &ours_from(&params_lf));
    let theirs_lf = oracle::lens_commit(&oracle_db, &params_lf, &oracle_defaults, &facts_64x48())
        .expect("oracle unset lf");
    assert_commit("unset-lf", &ours_lf, &theirs_lf);
    assert!(ours_lf.lens_found && ours_lf.cam_found);
}

#[test]
fn commit_mono_tca_miss_legs() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let facts = facts_64x48();
    // Monochrome strips TCA at commit.
    let mono_facts = LensFacts {
        flags: 32768,
        ..facts
    };
    let (_, ours) = commit_ours(
        &module,
        &with_mono(&image_64x48()),
        &ours_from(&params_rf50()),
    );
    let theirs = oracle::lens_commit(
        &oracle_db,
        &params_rf50(),
        &LensParams::default(),
        &mono_facts,
    )
    .expect("oracle mono");
    assert_commit("mono", &ours, &theirs);
    assert_eq!(ours.modify_flags, LENS_MODFLAG_DIST_VIGN);
    assert_eq!(ours.mods_done & LF_MODIFY_TCA, 0);
    // Manual TCA override arms the custom calibration.
    let mut tca = params_rf50();
    tca.tca_override = true;
    tca.tca_r = 1.001;
    tca.tca_b = 0.999;
    let (_, ours) = commit_ours(&module, &image_64x48(), &ours_from(&tca));
    let theirs =
        oracle::lens_commit(&oracle_db, &tca, &LensParams::default(), &facts).expect("oracle tca");
    assert_commit("tca-override", &ours, &theirs);
    assert!(ours.tca_override);
    // Mismatch: nothing found, autoscale sentinel.
    let mut miss = params_rf50();
    miss.camera = "NoSuchMaker NoSuchModel".to_string();
    miss.lens = "NoSuch Lens 000mm".to_string();
    let (data, ours) = commit_ours(&module, &image_64x48(), &ours_from(&miss));
    let theirs = oracle::lens_commit(&oracle_db, &miss, &LensParams::default(), &facts)
        .expect("oracle miss");
    assert_commit("miss", &ours, &theirs);
    assert_eq!(ours.autoscale, -1.0);
    assert_eq!(
        module.notices(&data),
        vec![RenderNotice::CorrectionEntryUnmatched]
    );
}

#[test]
fn commit_partial_miss_leg() {
    // Missed camera, hitting lens: the lens leg runs unscoped (upstream's
    // twin `if`s are independent), the crop stays calloc-zero, and the
    // autoscale probe reports its sentinel.
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let facts = facts_64x48();
    let mut partial = params_rf50();
    partial.camera = "NoSuchMaker NoSuchModel".to_string();
    let (_, ours) = commit_ours(&module, &image_64x48(), &ours_from(&partial));
    let theirs = oracle::lens_commit(&oracle_db, &partial, &LensParams::default(), &facts)
        .expect("oracle partial");
    assert_commit("partial-miss", &ours, &theirs);
    assert!(ours.lens_found && !ours.cam_found);
    assert_eq!(ours.crop, 0.0);
    assert_eq!(ours.autoscale, -1.0);
    assert_eq!(ours.mods_done, 0);
}

#[test]
fn commit_method_fallback_and_range() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let facts = facts_64x48();
    // Explicit embedded normalizes to Lensfun on every leg (the oracle
    // would abort downstream, so the gate compares against method 1).
    let mut embedded = params_rf50();
    embedded.method = 0;
    let (_, ours) = commit_ours(&module, &image_64x48(), &ours_from(&embedded));
    let theirs = oracle::lens_commit(&oracle_db, &params_rf50(), &LensParams::default(), &facts)
        .expect("oracle lf");
    assert_commit("embedded-fallback", &ours, &theirs);
    assert_eq!(ours.method, LENS_METHOD_LENSFUN);
    // Out-of-range rides the vignette leg, like upstream's `else`.
    let mut oob = params_rf50();
    oob.method = 99;
    let (_, ours) = commit_ours(&module, &image_64x48(), &ours_from(&oob));
    let theirs =
        oracle::lens_commit(&oracle_db, &oob, &LensParams::default(), &facts).expect("oracle oob");
    assert_commit("method-99", &ours, &theirs);
    assert_eq!(ours.method, 99);
    assert_eq!(ours.mods_done, 0);
}

/// Runs one pixel leg both sides: bitwise gate plus a determinism rerun.
fn run_leg(
    module: &lightamer_iop_traits::SharedModule,
    oracle_db: &NailDb,
    image: &ImageInfo,
    facts: &LensFacts,
    roi: &LensRoi,
    input: &[f32],
    name: &str,
    params: &LensParams,
) {
    let ours = run_ours(module, image, &ours_from(params), input, 64, 48);
    let rerun = run_ours(module, image, &ours_from(params), input, 64, 48);
    assert_gate(&format!("{name} determinism"), &ours, &rerun);
    let theirs = oracle::run_lens(oracle_db, params, facts, roi, roi, input).expect("oracle run");
    println!(
        "{name}: ours={:016x} theirs={:016x} mods={:#x}",
        hash_pixels(&ours),
        hash_pixels(&theirs.pixels),
        theirs.mods_done
    );
    assert_gate(name, &ours, &theirs.pixels);
}

fn full_roi() -> LensRoi {
    LensRoi {
        x: 0,
        y: 0,
        w: 64,
        h: 48,
        scale: 1.0,
    }
}

#[test]
fn pixels_correction_legs() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let roi = full_roi();
    let input = synth_plane(64, 48);
    let base = params_rf50();
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "all", &base,
    );
    let dist = LensParams {
        modify_flags: LENS_MODIFY_DISTORTION,
        ..base.clone()
    };
    run_leg(
        &module,
        &oracle_db,
        &image,
        &facts,
        &roi,
        &input,
        "dist-only",
        &dist,
    );
    let tca = LensParams {
        modify_flags: LENS_MODIFY_TCA,
        ..base.clone()
    };
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "tca-only", &tca,
    );
    let vig = LensParams {
        modify_flags: LENS_MODIFY_VIGNETTING,
        ..base.clone()
    };
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "vig-only", &vig,
    );
}

#[test]
fn pixels_correction_variants() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let roi = full_roi();
    let input = synth_plane(64, 48);
    let base = params_rf50();
    let inv = LensParams {
        inverse: LENS_MODE_DISTORT,
        ..base.clone()
    };
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "inverse", &inv,
    );
    let scaled = LensParams {
        scale: 1.2,
        ..base.clone()
    };
    run_leg(
        &module,
        &oracle_db,
        &image,
        &facts,
        &roi,
        &input,
        "scale-1.2",
        &scaled,
    );
    let fisheye = LensParams {
        target_geom: LENS_GEOM_FISHEYE,
        ..base.clone()
    };
    run_leg(
        &module,
        &oracle_db,
        &image,
        &facts,
        &roi,
        &input,
        "target-fisheye",
        &fisheye,
    );
    let mut tca_ov = base.clone();
    tca_ov.tca_override = true;
    tca_ov.tca_r = 1.001;
    tca_ov.tca_b = 0.999;
    run_leg(
        &module,
        &oracle_db,
        &image,
        &facts,
        &roi,
        &input,
        "tca-override",
        &tca_ov,
    );
    // Out-of-range method renders the vignette leg.
    let mut oob = base.clone();
    oob.method = 99;
    run_leg(
        &module,
        &oracle_db,
        &image,
        &facts,
        &roi,
        &input,
        "method-99",
        &oob,
    );
}

#[test]
fn pixels_fisheye_and_compact() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let roi = full_roi();
    let input = synth_plane(64, 48);
    // Fisheye lens on its native mount (step-1 grids both legs).
    let fish = LensParams {
        camera: "E-P1".to_string(),
        lens: "Samyang 7.5mm f/3.5 UMC Fish-eye MFT".to_string(),
        focal: 7.5,
        aperture: 3.5,
        distance: 10.0,
        ..LensParams::default()
    };
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "fish", &fish,
    );
    // Fixed-lens compact, empty lens name: commit skips the lookup.
    let r1 = LensParams {
        camera: "DSC-R1".to_string(),
        focal: 14.0,
        aperture: 2.8,
        distance: 10.0,
        ..LensParams::default()
    };
    run_leg(&module, &oracle_db, &image, &facts, &roi, &input, "r1", &r1);
    assert_gate(
        "r1 bypass",
        &run_ours(&module, &image, &ours_from(&r1), &input, 64, 48),
        &input,
    );
}

#[test]
fn pixels_vignette_legs() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let roi = full_roi();
    let input = synth_plane(64, 48);
    for strength in [0.0, 0.25, 0.5, 1.0] {
        let p = LensParams {
            method: LENS_METHOD_ONLYVIGNETTE,
            v_strength: strength,
            ..LensParams::default()
        };
        run_leg(
            &module,
            &oracle_db,
            &image,
            &facts,
            &roi,
            &input,
            &format!("vig-only s={strength}"),
            &p,
        );
    }
    assert_gate(
        "vig zero strength",
        &run_ours(
            &module,
            &image,
            &ours_from(&LensParams {
                method: LENS_METHOD_ONLYVIGNETTE,
                ..LensParams::default()
            }),
            &input,
            64,
            48,
        ),
        &input,
    );
    // Lensfun + vignette preprocessing.
    let mut p = params_rf50();
    p.v_strength = 0.5;
    run_leg(
        &module, &oracle_db, &image, &facts, &roi, &input, "lf+vig", &p,
    );
}

#[test]
fn mismatch_bypass_is_identical_with_notice() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let roi = full_roi();
    let input = synth_plane(64, 48);
    let mut miss = params_rf50();
    miss.camera = "NoSuchMaker NoSuchModel".to_string();
    miss.lens = "NoSuch Lens 000mm".to_string();
    let params = ours_from(&miss);
    let ours = run_ours(&module, &image, &params, &input, 64, 48);
    let theirs = oracle::run_lens(&oracle_db, &miss, &facts, &roi, &roi, &input).expect("oracle");
    assert_gate("miss", &ours, &theirs.pixels);
    assert_gate("miss identity", &ours, &input);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    assert_eq!(
        module.notices(&data),
        vec![RenderNotice::CorrectionEntryUnmatched]
    );
}

#[test]
#[allow(unsafe_code)] // Single env mutation below; see the SAFETY comment.
fn no_database_bypass_is_identical_with_notice() {
    // The default source with no variable set: identity + typed notice.
    // This is the only test in this binary that touches the default
    // source; every other test injects explicitly, so the process-wide
    // read-once cell has no contention.
    // SAFETY: no other thread in this binary touches the environment
    // (every other test injects explicit paths; the default cell reads
    // the variable only on this thread, after this call), so the
    // mutation races with nothing.
    unsafe {
        std::env::remove_var("LIGHTAMER_LENSFUN_DB");
    }
    let module = lightamer_iop_geom::lookup_implemented("lens").expect("implemented");
    let image = image_64x48();
    let input = synth_plane(64, 48);
    let params = ours_from(&params_rf50());
    let ours = run_ours(&module, &image, &params, &input, 64, 48);
    assert_gate("no-db identity", &ours, &input);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    assert_eq!(
        module.notices(&data),
        vec![RenderNotice::CorrectionDatabaseMissing]
    );
    // The vignette leg never touches the library: it renders with no
    // database and reports no notice.
    let mut vig = params_rf50();
    vig.method = LENS_METHOD_ONLYVIGNETTE;
    vig.v_strength = 0.5;
    let vig_params = ours_from(&vig);
    let rendered = run_ours(&module, &image, &vig_params, &input, 64, 48);
    assert_ne!(hash_pixels(&rendered), hash_pixels(&input));
    let mut state = PipeState::from_image(&image);
    let vig_data = module
        .commit(&vig_params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    assert_eq!(module.notices(&vig_data), Vec::new());
}

#[test]
fn roi_and_tiling_match() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let params = params_rf50();
    let ours_params = ours_from(&params);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&ours_params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    // Full frame survives unexpanded; the sub-box expands outward.
    let full = Roi::new(0, 0, 64, 48, 1.0);
    for (x, y, w, h) in [(0, 0, 64, 48), (16, 12, 32, 24), (17, 13, 30, 22)] {
        let rout = Roi::new(x, y, w, h, 1.0);
        let ours = module.roi_in(&data, rout, RoiCtx::new(full, full));
        let oracle_roi = LensRoi {
            x,
            y,
            w,
            h,
            scale: 1.0,
        };
        let theirs = oracle::lens_roi_in(&oracle_db, &params, &facts, &oracle_roi).expect("roi");
        assert_eq!(
            (ours.x, ours.y, ours.width, ours.height),
            (theirs.x, theirs.y, theirs.w, theirs.h),
            "roi {x},{y},{w},{h}"
        );
    }
    // Tiling fields per leg.
    let rin = Roi::new(0, 0, 64, 48, 1.0);
    let rout = Roi::new(0, 0, 64, 48, 1.0);
    let tiling = module.tiling(&data, &rin, &rout);
    let theirs = oracle::lens_tiling(&oracle_db, &params, &facts).expect("tiling");
    assert_eq!(
        (
            tiling.factor.to_bits(),
            tiling.maxbuf.to_bits(),
            tiling.overhead,
            tiling.overlap,
            tiling.align
        ),
        (
            theirs[0].to_bits(),
            theirs[1].to_bits(),
            theirs[2] as u64,
            theirs[3] as u32,
            theirs[4] as u32
        )
    );
    let mut p_vig = params.clone();
    p_vig.v_strength = 0.5;
    let mut state = PipeState::from_image(&image);
    let data_vig = module
        .commit(&ours_from(&p_vig), &image, &mut state, PipeKind::Full)
        .expect("commit");
    let tiling = module.tiling(&data_vig, &rin, &rout);
    let theirs = oracle::lens_tiling(&oracle_db, &p_vig, &facts).expect("tiling vig");
    assert_eq!(tiling.factor.to_bits(), theirs[0].to_bits());
    // Vignette-only and out-of-range legs.
    for method in [LENS_METHOD_ONLYVIGNETTE, 99] {
        let p = LensParams {
            method,
            ..LensParams::default()
        };
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&ours_from(&p), &image, &mut state, PipeKind::Full)
            .expect("commit");
        let sub = Roi::new(16, 12, 32, 24, 1.0);
        assert_eq!(
            module.roi_in(&data, sub, RoiCtx::new(full, full)),
            sub,
            "method {method}: roi identity"
        );
        let tiling = module.tiling(&data, &rin, &rout);
        let theirs = oracle::lens_tiling(&oracle_db, &p, &facts).expect("tiling");
        assert_eq!(
            (
                tiling.factor.to_bits(),
                tiling.maxbuf.to_bits(),
                tiling.overhead,
                tiling.overlap,
                tiling.align
            ),
            (
                theirs[0].to_bits(),
                theirs[1].to_bits(),
                theirs[2] as u64,
                theirs[3] as u32,
                theirs[4] as u32
            ),
            "method {method}: tiling"
        );
    }
}

#[test]
fn order_sits_between_upstream_neighbors() {
    // `lens` (13.0/14, 28.0/15) sorts between `scalepixels` and
    // `cacorrectrgb` on both chains (all three live in this domain).
    let mut descs = lightamer_iop_geom::MODULES.to_vec();
    descs.sort_by(|a, b| {
        a.order
            .raw
            .priority
            .partial_cmp(&b.order.raw.priority)
            .expect("finite")
            .then(a.order.raw.tie.cmp(&b.order.raw.tie))
    });
    let pos = |id: &str| descs.iter().position(|d| d.id == id).expect("listed");
    assert_eq!(pos("lens"), pos("scalepixels") + 1);
    assert_eq!(pos("cacorrectrgb"), pos("lens") + 1);
    descs.sort_by(|a, b| {
        a.order
            .jpg
            .priority
            .partial_cmp(&b.order.jpg.priority)
            .expect("finite")
            .then(a.order.jpg.tie.cmp(&b.order.jpg.tie))
    });
    let pos = |id: &str| descs.iter().position(|d| d.id == id).expect("listed");
    assert_eq!(pos("lens"), pos("scalepixels") + 1);
    assert_eq!(pos("cacorrectrgb"), pos("lens") + 1);
}

/// Five probe points (four corners + center) over the 64x48 gate frame.
fn distort_points() -> Vec<f32> {
    vec![0.0, 0.0, 63.0, 0.0, 0.0, 47.0, 63.0, 47.0, 31.5, 23.5]
}

/// The 64x48 gate frame as a dimensions-row context (the module ignores it;
/// the value keeps the call shape honest).
fn distort_ctx() -> RoiCtx {
    let full = Roi::new(0, 0, 64, 48, 1.0);
    RoiCtx::new(full, full)
}

#[test]
fn distort_forward_and_back_match_oracle() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let params = params_rf50();
    let image = image_64x48();
    let facts = facts_64x48();
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&ours_from(&params), &image, &mut state, PipeKind::Full)
        .expect("commit");
    for back in [false, true] {
        let mut ours = distort_points();
        let mut theirs = distort_points();
        let ran_ours = if back {
            module.distort_backtransform(&data, &mut ours, distort_ctx())
        } else {
            module.distort_transform(&data, &mut ours, distort_ctx())
        };
        let ran_theirs = oracle::lens_distort(&oracle_db, &params, &facts, back, &mut theirs)
            .expect("oracle distort");
        assert_eq!(ran_ours, ran_theirs, "back={back}: ran flag");
        assert!(ran_ours, "back={back}: expected the transform to run");
        assert_gate(&format!("distort back={back}"), &ours, &theirs);
    }
    println!(
        "distort rf50 hash={:016x}",
        hash_pixels(&{
            let mut pts = distort_points();
            module.distort_transform(&data, &mut pts, distort_ctx());
            pts
        })
    );
}

#[test]
fn distort_refuses_bypass_out_of_range_and_odd() {
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    // Bypass leg (no match) and out-of-range method: no modifier, `false`.
    let mut miss = params_rf50();
    miss.camera = "NoSuchMaker NoSuchModel".to_string();
    miss.lens = "NoSuch Lens 000mm".to_string();
    let oov = LensParams {
        method: 99,
        ..params_rf50()
    };
    for (label, params) in [("miss", miss), ("method-99", oov)] {
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&ours_from(&params), &image, &mut state, PipeKind::Full)
            .expect("commit");
        for back in [false, true] {
            let mut ours = distort_points();
            let mut theirs = distort_points();
            let ran_ours = if back {
                module.distort_backtransform(&data, &mut ours, distort_ctx())
            } else {
                module.distort_transform(&data, &mut ours, distort_ctx())
            };
            let ran_theirs = oracle::lens_distort(&oracle_db, &params, &facts, back, &mut theirs)
                .expect("oracle distort");
            assert_eq!(ran_ours, ran_theirs, "{label} back={back}: ran flag");
            assert!(!ran_ours, "{label} back={back}: must not run");
            assert_gate(&format!("{label} back={back} untouched"), &ours, &theirs);
        }
    }
    // Odd slice: typed refusal, documented; the oracle errors instead.
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(
            &ours_from(&params_rf50()),
            &image,
            &mut state,
            PipeKind::Full,
        )
        .expect("commit");
    let mut odd = vec![1.0, 2.0, 3.0];
    assert!(!module.distort_transform(&data, &mut odd, distort_ctx()));
    assert!(!module.distort_backtransform(&data, &mut odd, distort_ctx()));
    assert_eq!(odd, vec![1.0, 2.0, 3.0], "odd slice untouched");
}

#[test]
fn distort_mono_matches_oracle() {
    // Monochrome strips TCA from the modifier mask on both sides.
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let params = params_rf50();
    let image = with_mono(&image_64x48());
    let facts = LensFacts {
        flags: 32768,
        ..facts_64x48()
    };
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&ours_from(&params), &image, &mut state, PipeKind::Full)
        .expect("commit");
    for back in [false, true] {
        let mut ours = distort_points();
        let mut theirs = distort_points();
        let ran_ours = if back {
            module.distort_backtransform(&data, &mut ours, distort_ctx())
        } else {
            module.distort_transform(&data, &mut ours, distort_ctx())
        };
        let ran_theirs = oracle::lens_distort(&oracle_db, &params, &facts, back, &mut theirs)
            .expect("oracle distort");
        assert_eq!(ran_ours, ran_theirs, "mono back={back}: ran flag");
        assert!(ran_ours, "mono back={back}: expected the transform to run");
        assert_gate(&format!("distort mono back={back}"), &ours, &theirs);
    }
}

#[test]
fn distort_crop_zero_with_lens_hit_refuses() {
    // Reachable (M3): camera miss zeroes the committed crop while the lens
    // still matches without camera scope — the guard refuses like upstream.
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let mut params = params_rf50();
    params.camera = "NoSuchMaker NoSuchModel".to_string();
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&ours_from(&params), &image, &mut state, PipeKind::Full)
        .expect("commit");
    for back in [false, true] {
        let mut ours = distort_points();
        let mut theirs = distort_points();
        let ran_ours = if back {
            module.distort_backtransform(&data, &mut ours, distort_ctx())
        } else {
            module.distort_transform(&data, &mut ours, distort_ctx())
        };
        let ran_theirs = oracle::lens_distort(&oracle_db, &params, &facts, back, &mut theirs)
            .expect("oracle distort");
        assert_eq!(ran_ours, ran_theirs, "crop-zero back={back}: ran flag");
        assert!(!ran_ours, "crop-zero back={back}: must not run");
        assert_gate(&format!("distort crop-zero back={back}"), &ours, &theirs);
    }
}

#[test]
fn distort_unarmed_legs_run_without_moving_points() {
    // Armed-zero (M4): no leg arms (flags NONE, rectilinear target, unit
    // scale), so the hooks report ran while leaving points untouched.
    let (product, oracle_db) = test_dbs();
    let module = module_with_nail(&product);
    let image = image_64x48();
    let facts = facts_64x48();
    let mut params = params_rf50();
    params.modify_flags = 0;
    params.scale = 1.0;
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&ours_from(&params), &image, &mut state, PipeKind::Full)
        .expect("commit");
    for back in [false, true] {
        let mut ours = distort_points();
        let mut theirs = distort_points();
        let ran_ours = if back {
            module.distort_backtransform(&data, &mut ours, distort_ctx())
        } else {
            module.distort_transform(&data, &mut ours, distort_ctx())
        };
        let ran_theirs = oracle::lens_distort(&oracle_db, &params, &facts, back, &mut theirs)
            .expect("oracle distort");
        assert_eq!(ran_ours, ran_theirs, "unarmed back={back}: ran flag");
        assert!(ran_ours, "unarmed back={back}: expected ran");
        assert_gate(&format!("distort unarmed back={back}"), &ours, &theirs);
        assert_eq!(ours, distort_points(), "unarmed back={back}: untouched");
    }
}
