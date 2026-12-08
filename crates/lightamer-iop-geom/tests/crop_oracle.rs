// SPDX-License-Identifier: GPL-3.0-or-later
//! `crop` product module against the verbatim upstream oracle: commit
//! clamping and ratio arms, the roi pair (plain and export-aligned), the
//! distort pair, copy pixels, and geometry refusals. Every pixel gate is
//! bitwise (`to_bits` per lane).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]

use lightamer_iop_geom::modules::crop::{CropCommit, CropModule};
use lightamer_iop_traits::{
    ColorSpace, ImageInfo, IopModule, PipeKind, PipeState, Plane, PlaneMut, RawFacts, Roi, RoiCtx,
};
use lightamer_oracle as oracle;
use oracle::{BufferType, CropParams, Facts, PipeType};
use serde_json::{Map, Value, json};

/// Our params cells for one crop box + ratio pair.
fn params_of(cx: f64, cy: f64, cw: f64, ch: f64, rn: i64, rd: i64) -> Map<String, Value> {
    json!({
        "cx": {"type": "float", "value": cx},
        "cy": {"type": "float", "value": cy},
        "cw": {"type": "float", "value": cw},
        "ch": {"type": "float", "value": ch},
        "ratio_n": {"type": "int", "value": rn},
        "ratio_d": {"type": "int", "value": rd},
    })
    .as_object()
    .expect("obj")
    .clone()
}

fn raw_image(pw: i32, ph: i32) -> ImageInfo {
    ImageInfo::new(pw as u32, ph as u32, ColorSpace::Raw).with_raw(RawFacts {
        black: [0; 4],
        white: 16383,
        wb: [1.0; 4],
        xyz_to_cam_d65: None,
        cam_to_xyz_d65: None,
        cfa: lightamer_iop_traits::CfaPattern::None,
        crop_x: 0,
        crop_y: 0,
        p_width: pw,
        p_height: ph,
        uncropped_width: pw,
        uncropped_height: ph,
        linear_response_limit: 1.0,
        iso: 0.0,
        hdr: false,
        four_bayer: false,
        s_raw: false,
        monochrome: false,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    })
}

/// Commits a crop box against `image` on `kind`.
fn commit_of(
    cx: f64,
    cy: f64,
    cw: f64,
    ch: f64,
    rn: i64,
    rd: i64,
    image: &ImageInfo,
    kind: PipeKind,
) -> lightamer_iop_traits::CommitData {
    let module = CropModule;
    let mut state = PipeState::from_image(image);
    module
        .commit(&params_of(cx, cy, cw, ch, rn, rd), image, &mut state, kind)
        .expect("commit")
}

/// Oracle params mirror.
fn oracle_params(cx: f32, cy: f32, cw: f32, ch: f32, rn: i32, rd: i32) -> CropParams {
    CropParams {
        cx,
        cy,
        cw,
        ch,
        ratio_n: rn,
        ratio_d: rd,
    }
}

/// Oracle facts for a 4-wide float frame with sensor size `pw` by `ph`.
fn facts(w: i32, h: i32, pw: i32, ph: i32) -> Facts {
    Facts {
        width: w,
        height: h,
        p_width: pw,
        p_height: ph,
        crop: [0, 0, 0, 0],
        black: [0, 0, 0, 0],
        white: 16383,
        filters: 0,
        xtrans: [0; 36],
        flags: 0,
        buf_channels: 4,
        buf_datatype: BufferType::Float,
        id: 1,
    }
}

/// Our roi for oracle shapes.
fn roi_of(r: &oracle::Roi) -> Roi {
    Roi::new(r.x, r.y, r.width, r.height, r.scale)
}

/// Oracle roi for our shapes.
fn oracle_roi_of(r: Roi) -> oracle::Roi {
    oracle::Roi {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
    }
}

/// Oracle pipe kind for ours.
fn oracle_kind(kind: PipeKind) -> PipeType {
    match kind {
        PipeKind::Full => PipeType::Full,
        PipeKind::Export => PipeType::Export,
        PipeKind::Preview => PipeType::Preview,
        PipeKind::Thumbnail => PipeType::Thumbnail,
    }
}

/// Bitwise lane comparison with a short hash for the report.
fn assert_bitwise(got: &[f32], want: &[f32]) {
    assert_eq!(got.len(), want.len(), "lane count");
    let mut hash = 0u64;
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "lane {i}");
        hash ^= u64::from(g.to_bits()).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        hash = hash.rotate_left(7);
    }
    assert_ne!(hash, 0, "non-degenerate pixels");
}

#[test]
fn commit_clamps_and_computes_all_ratio_arms() {
    let image = raw_image(6000, 4000);
    let get = |cx: f64, cy: f64, cw: f64, ch: f64, rn: i64, rd: i64, kind: PipeKind| {
        let data = commit_of(cx, cy, cw, ch, rn, rd, &image, kind);
        *data.downcast_ref::<CropCommit>().expect("crop commit")
    };
    // Clamping: edges pin to [0, 0.99] / [0.01, 1].
    let c = get(-0.5, -0.25, 1.5, 2.0, -1, -1, PipeKind::Full);
    assert_eq!((c.cx, c.cy, c.cw, c.ch), (0.0, 0.0, 1.0, 1.0));
    assert_eq!((c.ratio_n, c.ratio_d), (-1, -1));
    assert!(!c.exporting);
    // Freehand ratio: aspect 0.
    let c = get(0.0, 0.0, 1.0, 1.0, 0, 7, PipeKind::Full);
    assert_eq!(c.aspect.to_bits(), 0.0f32.to_bits());
    // Original-sensor ratio: 6000x4000 reads 1.5, sign follows rd.
    let c = get(0.0, 0.0, 1.0, 1.0, 0, 1, PipeKind::Full);
    assert_eq!(c.aspect, 1.5);
    let c = get(0.0, 0.0, 1.0, 1.0, 0, -1, PipeKind::Full);
    assert_eq!(c.aspect, -1.5);
    // Defined ratio: rd / rn.
    let c = get(0.0, 0.0, 1.0, 1.0, 2, 3, PipeKind::Full);
    assert_eq!(c.aspect, 1.5);
    // Exporting seals on export/thumbnail only.
    for (kind, want) in [
        (PipeKind::Full, false),
        (PipeKind::Preview, false),
        (PipeKind::Export, true),
        (PipeKind::Thumbnail, true),
    ] {
        assert_eq!(
            get(0.0, 0.0, 1.0, 1.0, -1, -1, kind).exporting,
            want,
            "{kind:?}"
        );
    }
    // Raster images read the frame size (600x400 reads 1.5 too).
    let raster = ImageInfo::new(600, 400, ColorSpace::Rgb);
    let data = commit_of(0.0, 0.0, 1.0, 1.0, 0, 1, &raster, PipeKind::Full);
    assert_eq!(data.downcast_ref::<CropCommit>().expect("crop").aspect, 1.5);
}

#[test]
fn image_defaults_carry_full_box_and_disabled() {
    let module = CropModule;
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let defaults = module.image_defaults(&image, true, PipeKind::Full);
    assert!(!defaults.enabled);
    for (name, value) in [("cx", 0.0), ("cy", 0.0), ("cw", 1.0), ("ch", 1.0)] {
        assert_eq!(
            defaults.params.get(name),
            Some(&json!({"type": "float", "value": value})),
            "{name}"
        );
    }
    for name in ["ratio_n", "ratio_d"] {
        assert_eq!(
            defaults.params.get(name),
            Some(&json!({"type": "int", "value": -1})),
            "{name}"
        );
    }
}

/// Eight (box, ratio, kind) cases shared by the roi gates.
fn roi_cases() -> [(f32, f32, f32, f32, i32, i32, PipeKind); 8] {
    [
        (0.0, 0.0, 1.0, 1.0, -1, -1, PipeKind::Full),
        (0.25, 0.25, 0.75, 0.75, -1, -1, PipeKind::Full),
        (0.1, 0.2, 0.9, 0.8, 0, 0, PipeKind::Full),
        (0.0, 0.0, 1.0, 1.0, 2, 3, PipeKind::Full),
        (0.125, 0.0625, 0.875, 0.9375, 2, 3, PipeKind::Export),
        (0.0, 0.0, 1.0, 1.0, 9, 16, PipeKind::Export),
        (0.2, 0.1, 0.8, 0.9, 9, 16, PipeKind::Thumbnail),
        (0.0, 0.0, 1.0, 1.0, -1, -1, PipeKind::Export),
    ]
}

#[test]
fn roi_out_matches_oracle_plain_and_export() {
    let module = CropModule;
    let image = raw_image(64, 48);
    let buf = Roi::new(0, 0, 64, 48, 1.0);
    for (cx, cy, cw, ch, rn, rd, kind) in roi_cases() {
        let data = commit_of(
            cx.into(),
            cy.into(),
            cw.into(),
            ch.into(),
            rn.into(),
            rd.into(),
            &image,
            kind,
        );
        for rin in [
            buf,
            Roi::new(8, 6, 48, 36, 1.0),
            Roi::new(0, 0, 64, 48, 0.5),
        ] {
            let ours = module.roi_out(&data, rin);
            let theirs = oracle::crop_roi_map(
                &oracle_params(cx, cy, cw, ch, rn, rd),
                oracle_kind(kind),
                64,
                48,
                oracle_roi_of(buf),
                oracle_roi_of(buf),
                true,
                oracle_roi_of(rin),
            )
            .expect("oracle maps");
            let theirs = roi_of(&theirs);
            assert_eq!(
                (
                    ours.x,
                    ours.y,
                    ours.width,
                    ours.height,
                    ours.scale.to_bits()
                ),
                (
                    theirs.x,
                    theirs.y,
                    theirs.width,
                    theirs.height,
                    theirs.scale.to_bits()
                ),
                "box ({cx},{cy},{cw},{ch}) ratio {rn}:{rd} {kind:?} rin {rin:?}"
            );
        }
    }
}

#[test]
fn roi_in_matches_oracle_forward_and_back() {
    let module = CropModule;
    let image = raw_image(64, 48);
    let buf = Roi::new(0, 0, 64, 48, 1.0);
    for (cx, cy, cw, ch, rn, rd, kind) in roi_cases() {
        let data = commit_of(
            cx.into(),
            cy.into(),
            cw.into(),
            ch.into(),
            rn.into(),
            rd.into(),
            &image,
            kind,
        );
        // Forward: push the full frame out, then pull it back in.
        let pushed = module.roi_out(&data, buf);
        let ctx = RoiCtx::new(buf, pushed);
        for rout in [
            pushed,
            Roi::new(
                pushed.x + 2,
                pushed.y + 1,
                pushed.width - 4,
                pushed.height - 2,
                1.0,
            ),
            Roi::new(0, 0, pushed.width, pushed.height, 0.5),
        ] {
            let ours = module.roi_in(&data, rout, ctx);
            let theirs = oracle::crop_roi_map(
                &oracle_params(cx, cy, cw, ch, rn, rd),
                oracle_kind(kind),
                64,
                48,
                oracle_roi_of(buf),
                oracle_roi_of(pushed),
                false,
                oracle_roi_of(rout),
            )
            .expect("oracle maps");
            let theirs = roi_of(&theirs);
            assert_eq!(
                (
                    ours.x,
                    ours.y,
                    ours.width,
                    ours.height,
                    ours.scale.to_bits()
                ),
                (
                    theirs.x,
                    theirs.y,
                    theirs.width,
                    theirs.height,
                    theirs.scale.to_bits()
                ),
                "box ({cx},{cy},{cw},{ch}) ratio {rn}:{rd} {kind:?} rout {rout:?}"
            );
        }
    }
}

#[test]
fn distort_matches_oracle_forward_and_back() {
    let module = CropModule;
    let image = raw_image(64, 48);
    let buf = Roi::new(0, 0, 64, 48, 1.0);
    let points = [0.0, 0.0, 63.0, 47.0, 20.0, 20.0, 32.5, 12.25, 1.0, 46.0];
    for (cx, cy, cw, ch, rn, rd, kind) in roi_cases() {
        let data = commit_of(
            cx.into(),
            cy.into(),
            cw.into(),
            ch.into(),
            rn.into(),
            rd.into(),
            &image,
            kind,
        );
        let ctx = RoiCtx::new(buf, buf);
        for back in [false, true] {
            let mut ours = points.to_vec();
            let ran = if back {
                module.distort_backtransform(&data, &mut ours, ctx)
            } else {
                module.distort_transform(&data, &mut ours, ctx)
            };
            let mut theirs = points.to_vec();
            let oracle_ran = oracle::crop_distort(
                &oracle_params(cx, cy, cw, ch, rn, rd),
                oracle_kind(kind),
                64,
                48,
                buf.width,
                buf.height,
                back,
                &mut theirs,
            )
            .expect("oracle distorts");
            assert_eq!(ran, oracle_ran, "box ({cx},{cy}) back {back}");
            assert_bitwise(&ours, &theirs);
        }
    }
}

#[test]
fn process_matches_oracle_copy_arms() {
    let module = CropModule;
    let image = raw_image(64, 48);
    let mut input = vec![0.0f32; 64 * 48 * 4];
    for (i, slot) in input.iter_mut().enumerate() {
        *slot = (i % 251) as f32 * 0.004 + (i / 251) as f32 * 0.0001;
    }
    for (cx, cy, cw, ch) in [
        (0.0, 0.0, 1.0, 1.0),
        (0.25, 0.25, 0.75, 0.75),
        (0.1, 0.2, 0.9, 0.8),
        (0.0625, 0.125, 0.5625, 0.875),
    ] {
        let data = commit_of(cx, cy, cw, ch, -1, -1, &image, PipeKind::Full);
        let rin = Roi::new(0, 0, 64, 48, 1.0);
        let rout = module.roi_out(&data, rin);
        let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("input");
        let mut ours = vec![0.0f32; (rout.width * rout.height * 4) as usize];
        let mut out = PlaneMut::from_slice(
            &mut ours,
            rout.width as u32,
            rout.height as u32,
            (rout.width * 4) as usize,
        )
        .expect("output");
        module
            .process(
                &data,
                &plane,
                &mut out,
                rin,
                rout,
                &mut PipeState::from_image(&image),
            )
            .expect("process");
        let (theirs, _) = oracle::run_crop(
            &facts(64, 48, 64, 48),
            &oracle_params(cx as f32, cy as f32, cw as f32, ch as f32, -1, -1),
            PipeType::Full,
            &input,
            oracle_roi_of(rin),
            oracle_roi_of(rout),
        )
        .expect("oracle runs");
        assert_bitwise(&ours, &theirs);
    }
}

#[test]
fn process_refuses_negative_and_short_planes() {
    let module = CropModule;
    let image = raw_image(64, 48);
    let data = commit_of(0.0, 0.0, 1.0, 1.0, -1, -1, &image, PipeKind::Full);
    let input = vec![0.0f32; 64 * 48 * 4];
    let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("input");
    let mut out = vec![0.0f32; 64 * 48 * 4];
    let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("output");
    // Negative-size region.
    let err = module
        .process(
            &data,
            &plane,
            &mut out_plane,
            Roi::new(0, 0, -8, 48, 1.0),
            Roi::new(0, 0, 64, 48, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("negative refuses");
    assert!(format!("{err:?}").contains("non-empty"), "{err:?}");
    // Plane narrower than its roi.
    let short = vec![0.0f32; 32 * 48 * 4];
    let short_plane = Plane::from_slice(&short, 32, 48, 32 * 4).expect("short");
    let err = module
        .process(
            &data,
            &short_plane,
            &mut out_plane,
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 64, 48, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("short plane refuses");
    assert!(format!("{err:?}").contains("disagrees"), "{err:?}");
}
