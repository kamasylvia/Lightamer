// SPDX-License-Identifier: GPL-3.0-or-later
//! `flip` product module against the verbatim upstream oracle: commit
//! mapping, the roi pair, the distort pair, eight-orientation pixels, and
//! geometry refusals. Every pixel gate is bitwise (`to_bits` per lane).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use lightamer_iop_geom::modules::flip::{
    FlipCommit, FlipModule, ORIENTATION_NONE, ORIENTATION_NULL,
};
use lightamer_iop_traits::{
    ColorSpace, ImageInfo, IopModule, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx,
};
use lightamer_oracle as oracle;
use oracle::{BufferType, Facts, FlipParams};
use serde_json::{Map, Value, json};

/// Our params cells for one orientation value.
fn params_of(orientation: i32) -> Map<String, Value> {
    json!({"orientation": {"type": "int", "value": orientation}})
        .as_object()
        .expect("obj")
        .clone()
}

/// Commits `orientation` against an image carrying `img_orientation`.
fn commit_of(orientation: i32, img_orientation: i32) -> lightamer_iop_traits::CommitData {
    let module = FlipModule;
    let mut image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    image.exif.orientation = img_orientation;
    let mut state = PipeState::from_image(&image);
    module
        .commit(&params_of(orientation), &image, &mut state, PipeKind::Full)
        .expect("commit")
}

/// Resolved orientation bits of committed data.
fn orientation_of(data: &lightamer_iop_traits::CommitData) -> i32 {
    data.downcast_ref::<FlipCommit>()
        .expect("flip commit")
        .orientation
}

/// Oracle facts for a 4-wide float frame (flip reads no image fields
/// except through NULL params, which these gates never pass).
fn facts(w: i32, h: i32) -> Facts {
    Facts {
        width: w,
        height: h,
        p_width: w,
        p_height: h,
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
fn commit_maps_null_through_the_image() {
    // NULL reads the image (`dt_image_orientation`); -1 maps to 0.
    for img in -1..=7 {
        let commit = commit_of(ORIENTATION_NULL, img);
        let want = if img == ORIENTATION_NULL { 0 } else { img };
        assert_eq!(orientation_of(&commit), want, "img {img}");
    }
    // Explicit values pass through; a missing cell means NULL.
    for o in -1..=7 {
        assert_eq!(
            orientation_of(&commit_of(o, 5)),
            if o == -1 { 5 } else { o }
        );
    }
    let module = FlipModule;
    let mut image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    image.exif.orientation = 3;
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&Map::new(), &image, &mut state, PipeKind::Full)
        .expect("missing cell commits");
    assert_eq!(
        data.downcast_ref::<FlipCommit>().expect("flip").orientation,
        3
    );
}

#[test]
fn image_defaults_carry_null_and_follow_orientation() {
    let module = FlipModule;
    // Untagged (-1) and NONE (0) resolve to no rotation: off. Anything else
    // resolves to real geometry: on.
    for (tag, enabled) in [
        (ORIENTATION_NULL, false),
        (ORIENTATION_NONE, false),
        (1, true),
        (6, true),
    ] {
        let mut image = ImageInfo::new(64, 48, ColorSpace::Rgb);
        image.exif.orientation = tag;
        let defaults = module.image_defaults(&image, true, PipeKind::Full);
        assert_eq!(defaults.enabled, enabled, "tag {tag}");
        assert_eq!(
            defaults.params.get("orientation"),
            Some(&json!({"type": "int", "value": ORIENTATION_NULL}))
        );
    }
}

#[test]
fn process_matches_oracle_all_orientations_odd_and_even() {
    let module = FlipModule;
    for (w, h) in [(64, 48), (63, 47), (65, 48), (64, 47)] {
        let mut input = vec![0.0f32; (w * h * 4) as usize];
        for (i, slot) in input.iter_mut().enumerate() {
            let lane = (i % 251) as f32 * 0.004 + (i / 251) as f32 * 0.0001;
            *slot = lane;
        }
        for orientation in 0..=7 {
            let data = commit_of(orientation, 0);
            let rin = Roi::new(0, 0, w, h, 1.0);
            let rout = module.roi_out(&data, rin);
            let plane = Plane::from_slice(&input, w as u32, h as u32, (w * 4) as usize)
                .expect("input plane");
            let mut ours = vec![0.0f32; (rout.width * rout.height * 4) as usize];
            let mut out = PlaneMut::from_slice(
                &mut ours,
                rout.width as u32,
                rout.height as u32,
                (rout.width * 4) as usize,
            )
            .expect("output plane");
            let image = ImageInfo::new(w as u32, h as u32, ColorSpace::Rgb);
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
            let (theirs, _) = oracle::run_flip(
                &facts(w, h),
                &FlipParams { orientation },
                &input,
                oracle_roi_of(rin),
                oracle_roi_of(rout),
            )
            .expect("oracle runs");
            assert_bitwise(&ours, &theirs);
        }
    }
}

#[test]
fn roi_out_matches_oracle_whole_sub_and_scaled() {
    let module = FlipModule;
    let full = Roi::new(0, 0, 64, 48, 1.0);
    for orientation in [0, 1, 2, 3, 4, 5, 6, 7] {
        let data = commit_of(orientation, 0);
        for rin in [
            full,
            Roi::new(8, 6, 32, 24, 1.0),
            Roi::new(0, 0, 64, 48, 0.5),
            Roi::new(7, 5, 31, 23, 0.5),
        ] {
            let ours = module.roi_out(&data, rin);
            let theirs = oracle::flip_roi_map(
                &FlipParams { orientation },
                0,
                oracle_roi_of(full),
                oracle_roi_of(full),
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
                "orientation {orientation} rin {rin:?}"
            );
        }
    }
}

#[test]
fn roi_in_matches_oracle_whole_sub_and_scaled() {
    let module = FlipModule;
    let buf = Roi::new(0, 0, 64, 48, 1.0);
    for orientation in [0, 1, 2, 3, 4, 5, 6, 7] {
        let data = commit_of(orientation, 0);
        // The buf row mirrors a dimensions row: buf_out is the swapped
        // (or plain) frame, like the pipe would hand it.
        let buf_out = module.roi_out(&data, buf);
        let ctx = RoiCtx::new(buf, buf_out);
        for rout in [
            buf_out,
            Roi::new(4, 4, 16, 12, 1.0),
            Roi::new(0, 0, buf_out.width, buf_out.height, 0.5),
            Roi::new(3, 2, 15, 11, 0.5),
        ] {
            let ours = module.roi_in(&data, rout, ctx);
            let theirs = oracle::flip_roi_map(
                &FlipParams { orientation },
                0,
                oracle_roi_of(buf),
                oracle_roi_of(buf_out),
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
                "orientation {orientation} rout {rout:?}"
            );
        }
    }
}

#[test]
fn distort_matches_oracle_forward_and_back() {
    let module = FlipModule;
    let buf = Roi::new(0, 0, 64, 48, 1.0);
    let ctx = RoiCtx::new(buf, buf);
    let points = [0.0, 0.0, 63.0, 47.0, 10.0, 20.0, 32.5, 12.25, 1.0, 46.0];
    for orientation in 0..=7 {
        let data = commit_of(orientation, 0);
        for back in [false, true] {
            let mut ours = points.to_vec();
            let ran = if back {
                module.distort_backtransform(&data, &mut ours, ctx)
            } else {
                module.distort_transform(&data, &mut ours, ctx)
            };
            let mut theirs = points.to_vec();
            let oracle_ran = oracle::flip_distort(
                &FlipParams { orientation },
                0,
                buf.width,
                buf.height,
                back,
                &mut theirs,
            )
            .expect("oracle distorts");
            assert_eq!(ran, oracle_ran, "orientation {orientation} back {back}");
            assert_bitwise(&ours, &theirs);
        }
    }
    // An odd count refuses without touching the points.
    let data = commit_of(5, 0);
    let mut pts = vec![1.0, 2.0, 3.0];
    assert!(!module.distort_transform(&data, &mut pts, ctx));
    assert!(!module.distort_backtransform(&data, &mut pts, ctx));
    assert_eq!(pts, vec![1.0, 2.0, 3.0]);
}

#[test]
fn process_refuses_mismatched_and_negative_geometry() {
    let module = FlipModule;
    // SWAP orientation with untransposed regions.
    let data = commit_of(5, 0);
    let input = vec![0.0f32; 64 * 48 * 4];
    let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("input");
    let mut out = vec![0.0f32; 64 * 48 * 4];
    let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("output");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let err = module
        .process(
            &data,
            &plane,
            &mut out_plane,
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 64, 48, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("swap mismatch refuses");
    assert!(format!("{err:?}").contains("transpose"), "{err:?}");
    // Negative-size region.
    let data = commit_of(0, 0);
    let err = module
        .process(
            &data,
            &plane,
            &mut out_plane,
            Roi::new(0, 0, -8, 48, 1.0),
            Roi::new(0, 0, -8, 48, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("negative refuses");
    assert!(format!("{err:?}").contains("non-empty"), "{err:?}");
}
