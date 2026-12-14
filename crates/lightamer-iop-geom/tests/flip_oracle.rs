// SPDX-License-Identifier: GPL-3.0-or-later
//! `flip` product module against the verbatim upstream oracle: commit
//! mapping, the roi pair, the distort pair at full and downscaled sizes,
//! eight-orientation pixels (whole frame, tiled sub-ROIs, and downscaled
//! pairs whose input is one pixel narrower than the output), and geometry
//! refusals. Every pixel gate is bitwise (`to_bits` per lane).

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

/// Scales the gates probe: full resolution plus the non-divisible downscale
/// steps the mirror axis has to place on whole scaled pixels.
const SCALES: [f32; 4] = [1.0, 0.5, 0.333_333_34, 0.25];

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

/// Oracle facts for a `w` by `h` float frame (flip reads no image fields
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

/// A deterministic pixel pattern over `w` by `h` RGBA pixels.
fn pattern(w: i32, h: i32) -> Vec<f32> {
    let mut input = vec![0.0f32; (w * h * 4) as usize];
    for (i, slot) in input.iter_mut().enumerate() {
        *slot = (i % 251) as f32 * 0.004 + (i / 251) as f32 * 0.0001;
    }
    input
}

/// The scaled extent the pipe derives for `full` at `scale`
/// (`floor(scale * full)`, at least one pixel).
fn scaled_extent(full: i32, scale: f32) -> i32 {
    ((full as f32) * scale).floor().max(1.0) as i32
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
        let input = pattern(w, h);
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
fn process_matches_oracle_for_tiles_and_downscaled_pairs() {
    // The chain only ever hands `process` an output derived from its input;
    // the direct probe feeds the `(rin, rout)` pairs a downscaled mirror
    // really produces (the input can be a pixel narrower than the output) and
    // the sub-windows a tiler produces.
    let module = FlipModule;
    let cases = [
        // Whole frame at half scale on an odd width: `_mirror_axis` rounds to
        // `w` while `_size` floors, so `roi_in` is one pixel narrower and the
        // gather replicates the last column.
        (65, 48, 2, 0.5),
        (65, 48, 5, 0.5),
        (63, 47, 2, 0.333_333_34),
        (63, 47, 7, 0.25),
        // A tiled sub-window at full resolution (non-zero x/y, buf_in wider
        // than rin).
        (64, 48, 2, 1.0),
        (64, 48, 5, 1.0),
    ];
    for (w, h, orientation, scale) in cases {
        let buf_in = Roi::new(0, 0, w, h, 1.0);
        let (rw, rh) = (scaled_extent(w, scale), scaled_extent(h, scale));
        let rout = if scale.to_bits() == 1.0f32.to_bits() {
            // A quarter window, offset so `b - rin.x` matters.
            Roi::new(8, 6, rw / 4, rh / 4, scale)
        } else {
            Roi::new(0, 0, rw, rh, scale)
        };
        let data = commit_of(orientation, 0);
        let ctx = RoiCtx::new(buf_in, module.roi_out(&data, buf_in));
        let rin = module.roi_in(&data, rout, ctx);
        assert!(rin.width > 0 && rin.height > 0, "case {w}x{h}/{scale}");
        let input = pattern(rin.width, rin.height);
        let plane = Plane::from_slice(
            &input,
            rin.width as u32,
            rin.height as u32,
            (rin.width * 4) as usize,
        )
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
        let theirs = oracle::flip_process(
            &FlipParams { orientation },
            0,
            w,
            h,
            oracle_roi_of(rin),
            oracle_roi_of(rout),
            &input,
        )
        .expect("oracle process");
        assert_bitwise(&ours, &theirs);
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
    for (w, h) in [(64, 48), (63, 47), (65, 48)] {
        let buf = Roi::new(0, 0, w, h, 1.0);
        for scale in SCALES {
            for orientation in [0, 1, 2, 3, 4, 5, 6, 7] {
                let data = commit_of(orientation, 0);
                // The buf row mirrors a dimensions row: `buf_out` is the
                // swapped (or plain) frame, like the pipe would hand it.
                let buf_out = module.roi_out(&data, buf);
                let ctx = RoiCtx::new(buf, buf_out);
                let rw = scaled_extent(w, scale);
                let rh = scaled_extent(h, scale);
                for rout in [
                    Roi::new(0, 0, rw, rh, scale),
                    Roi::new(3, 2, (rw / 2).max(1), (rh / 2).max(1), scale),
                    Roi::new(1, 1, rw, rh, scale),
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
                        "frame {w}x{h} orientation {orientation} scale {scale} rout {rout:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn distort_matches_oracle_forward_and_back() {
    let module = FlipModule;
    for (w, h) in [(64, 48), (63, 47), (65, 48)] {
        let buf = Roi::new(0, 0, w, h, 1.0);
        let points = [
            0.0,
            0.0,
            (w - 1) as f32,
            (h - 1) as f32,
            10.0,
            20.0,
            32.5,
            12.25,
            1.0,
            (h - 2) as f32,
        ];
        for scale in SCALES {
            let ctx = RoiCtx::new(buf, buf).with_scale(scale);
            for orientation in 0..=7 {
                // No rotation: identity at any scale.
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
                        w,
                        h,
                        scale,
                        back,
                        &mut theirs,
                    )
                    .expect("oracle distorts");
                    assert_eq!(
                        ran, oracle_ran,
                        "frame {w}x{h} orientation {orientation} scale {scale} back {back}"
                    );
                    assert_bitwise(&ours, &theirs);
                }
            }
        }
    }
    // An odd count refuses without touching the points.
    let data = commit_of(5, 0);
    let ctx = RoiCtx::new(Roi::new(0, 0, 64, 48, 1.0), Roi::new(0, 0, 64, 48, 1.0));
    let mut pts = vec![1.0, 2.0, 3.0];
    assert!(!module.distort_transform(&data, &mut pts, ctx));
    assert!(!module.distort_backtransform(&data, &mut pts, ctx));
    assert_eq!(pts, vec![1.0, 2.0, 3.0]);
}

#[test]
fn process_refuses_malformed_geometry() {
    let module = FlipModule;
    let data = commit_of(5, 0);
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let input = vec![0.0f32; 64 * 48 * 4];
    let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("input");
    let mut out = vec![0.0f32; 64 * 48 * 4];
    let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("output");
    // A negative-size region still refuses (the gather has nothing to write).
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
    // A plane that does not cover its roi is a frame bug, not a silent crop.
    let err = module
        .process(
            &data,
            &plane,
            &mut out_plane,
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 32, 24, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("roi/plane mismatch refuses");
    assert!(format!("{err:?}").contains("disagrees"), "{err:?}");
    // Mono planes have no flip slot (the pipe always hands RGBA).
    let mono = vec![0.0f32; 64 * 48];
    let mono_plane = Plane::from_slice_channels(&mono, 64, 48, 64, 1).expect("mono input");
    let mut mono_out = vec![0.0f32; 64 * 48];
    let mut mono_out_plane =
        PlaneMut::from_slice_channels(&mut mono_out, 64, 48, 64, 1).expect("mono output");
    let err = module
        .process(
            &data,
            &mono_plane,
            &mut mono_out_plane,
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 64, 48, 1.0),
            &mut PipeState::from_image(&image),
        )
        .expect_err("mono refuses");
    assert!(format!("{err:?}").contains("RGBA"), "{err:?}");
}
