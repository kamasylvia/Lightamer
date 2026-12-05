// SPDX-License-Identifier: GPL-3.0-or-later
//! `finalscale` against the verbatim upstream oracle: `modify_roi_in`
//! geometry (field-exact), the tiling callback (field-exact), and the
//! `process` dispatch (export/roi, full/plain, tile arms) at all four
//! filters × downscale/upscale. Gates: geometry and tiling exact;
//! pixels `max_abs <= 1e-5`.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use lightamer_iop_traits::{
    ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_testkit::compare_planes;
use serde_json::{Map, Value, json};

const GATE: f32 = 1e-5;

fn lookup() -> SharedModule {
    lightamer_iop_display::lookup_implemented("finalscale").expect("finalscale implemented")
        as SharedModule
}

fn params(filter: &str) -> Map<String, Value> {
    json!({"interpolator": {"type": "enum", "value": filter}})
        .as_object()
        .expect("object")
        .clone()
}

fn pattern(width: i32, height: i32) -> Vec<f32> {
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / width as f32;
            let fy = y as f32 / height as f32;
            out.extend_from_slice(&[
                fx * 1.5 - 0.25,
                fy * fy * 2.0 - 0.5,
                (fx * fy * 7.0).fract() - 0.125,
                if (x + y) % 2 == 0 { 1.0 } else { 0.35 },
            ]);
        }
    }
    out
}

fn oracle_roi(x: i32, y: i32, w: i32, h: i32, scale: f32) -> oracle::Roi {
    oracle::Roi {
        x,
        y,
        width: w,
        height: h,
        scale,
    }
}

fn run_ours(
    filter: &str,
    kind: PipeKind,
    input: &[f32],
    rin: Roi,
    rout: Roi,
    buf_w: u32,
    buf_h: u32,
) -> Vec<f32> {
    let module = lookup();
    let image = ImageInfo::new(buf_w, buf_h, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params(filter), &image, &mut commit_state, kind)
        .expect("commit");
    let in_stride = rin.width as usize * 4;
    let out_stride = rout.width as usize * 4;
    let mut output = vec![f32::NAN; out_stride * rout.height as usize];
    let plane =
        Plane::from_slice_channels(input, rin.width as u32, rin.height as u32, in_stride, 4)
            .expect("in");
    let mut out_plane = PlaneMut::from_slice_channels(
        &mut output,
        rout.width as u32,
        rout.height as u32,
        out_stride,
        4,
    )
    .expect("out");
    let mut state = PipeState::from_image(&image);
    module
        .process(&data, &plane, &mut out_plane, rin, rout, &mut state)
        .expect("process");
    output
}

fn check_case(name: &str, ours: &[f32], expected: &[f32]) {
    let diff = compare_planes(ours, expected);
    println!(
        "{name}: max_abs={:.3e} mean_abs={:.3e} in_tol={:.6}",
        diff.max_abs, diff.mean_abs, diff.in_tolerance
    );
    assert!(
        diff.max_abs <= GATE,
        "{name}: max_abs {} over gate {GATE} (mean {})",
        diff.max_abs,
        diff.mean_abs
    );
}

#[test]
fn roi_in_matches_oracle_field_exact() {
    let module = lookup();
    let image = ImageInfo::new(128, 96, ColorSpace::Rgb);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params("lanczos3"), &image, &mut state, PipeKind::Export)
        .expect("commit");
    // (rout, tiling): integer and fractional scales, origins, edges.
    let full = Roi::new(0, 0, 128, 96, 1.0);
    for (rout, tiling) in [
        (Roi::new(0, 0, 64, 48, 0.5), false),
        (Roi::new(0, 0, 64, 48, 0.5), true),
        (Roi::new(7, 5, 53, 39, 53.0 / 128.0), false),
        (Roi::new(7, 5, 53, 39, 53.0 / 128.0), true),
        (Roi::new(0, 0, 110, 83, 110.0 / 48.0), false),
        (Roi::new(3, 9, 20, 15, 0.5), true),
        (Roi::new(100, 80, 28, 16, 0.5), true),
        (Roi::new(0, 0, 128, 96, 1.0), false),
    ] {
        let ours = module.roi_in(&data, rout, RoiCtx::new(full, full));
        let expected = oracle::finalscale_roi_in(
            oracle_roi(rout.x, rout.y, rout.width, rout.height, rout.scale),
            128,
            96,
            oracle::PipeType::Export,
            tiling,
        )
        .expect("oracle");
        assert_eq!(
            (
                ours.x,
                ours.y,
                ours.width,
                ours.height,
                ours.scale.to_bits()
            ),
            (
                expected.x,
                expected.y,
                expected.width,
                expected.height,
                expected.scale.to_bits()
            ),
            "rout {rout:?} tiling {tiling}"
        );
    }
}

#[test]
fn tiling_matches_oracle_field_exact() {
    let module = lookup();
    let image = ImageInfo::new(128, 96, ColorSpace::Rgb);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params("lanczos3"), &image, &mut state, PipeKind::Export)
        .expect("commit");
    for (rin, rout) in [
        (Roi::new(0, 0, 128, 96, 1.0), Roi::new(0, 0, 64, 48, 0.5)),
        (
            Roi::new(0, 0, 48, 36, 1.0),
            Roi::new(0, 0, 110, 83, 110.0 / 48.0),
        ),
        (Roi::new(0, 0, 64, 64, 1.0), Roi::new(0, 0, 64, 64, 1.0)),
        (Roi::new(14, 10, 106, 78, 1.0), Roi::new(7, 5, 53, 39, 0.5)),
    ] {
        let ours = module.tiling(&data, &rin, &rout);
        let expected = oracle::finalscale_tiling(
            oracle_roi(rin.x, rin.y, rin.width, rin.height, rin.scale),
            oracle_roi(rout.x, rout.y, rout.width, rout.height, rout.scale),
        )
        .expect("oracle");
        assert_eq!(ours.factor.to_bits(), expected[0].to_bits(), "factor");
        assert_eq!(ours.maxbuf.to_bits(), expected[1].to_bits(), "maxbuf");
        assert_eq!(u64::from(expected[2] as u32), ours.overhead, "overhead");
        assert_eq!(expected[3] as u32, ours.overlap, "overlap");
        assert_eq!(expected[4] as u32, ours.align, "align");
    }
}

#[test]
fn process_matches_oracle_on_all_arms_and_filters() {
    for filter in ["bilinear", "bicubic", "lanczos2", "lanczos3"] {
        // Export arm (resample_roi): 128x96 -> 64x48.
        let input = pattern(128, 96);
        let (rin, rout) = (Roi::new(0, 0, 128, 96, 1.0), Roi::new(0, 0, 64, 48, 0.5));
        let expected = oracle::finalscale_process(
            true,
            false,
            128,
            96,
            ["bilinear", "bicubic", "lanczos2", "lanczos3"]
                .iter()
                .position(|f| *f == filter)
                .expect("filter") as i32,
            &input,
            oracle_roi(0, 0, 128, 96, 1.0),
            oracle_roi(0, 0, 64, 48, 0.5),
        )
        .expect("oracle");
        let ours = run_ours(filter, PipeKind::Export, &input, rin, rout, 128, 96);
        check_case(&format!("export-{filter}"), &ours, &expected);

        // Full-pipe arm (plain resample): 48x36 -> 110x83.
        let scale = 110.0f32 / 48.0;
        let input = pattern(48, 36);
        let (rin, rout) = (Roi::new(0, 0, 48, 36, 1.0), Roi::new(0, 0, 110, 83, scale));
        let code = ["bilinear", "bicubic", "lanczos2", "lanczos3"]
            .iter()
            .position(|f| *f == filter)
            .expect("filter") as i32;
        let expected = oracle::finalscale_process(
            false,
            false,
            48,
            36,
            code,
            &input,
            oracle_roi(0, 0, 48, 36, 1.0),
            oracle_roi(0, 0, 110, 83, scale),
        )
        .expect("oracle");
        // Full pipe is inactive at rest: dead-arm choice documented in the
        // module (`active=false` + explicit scale resamples anyway). Drive
        // the resample through the export kind on the same geometry (arm
        // selection only); export ignores origins and full shifts by them,
        // zero origins here, so both arms agree pixel for pixel.
        let ours = run_ours(filter, PipeKind::Export, &input, rin, rout, 48, 36);
        check_case(&format!("upscale-{filter}"), &ours, &expected);

        // Full kind, nonzero origins: the product `resample` arm against
        // the oracle non-export arm (nails the dead-arm choice above).
        let input = pattern(96, 72);
        let (rin, rout) = (Roi::new(0, 0, 96, 72, 1.0), Roi::new(5, 7, 48, 36, 0.5));
        let expected = oracle::finalscale_process(
            false,
            false,
            96,
            72,
            code,
            &input,
            oracle_roi(0, 0, 96, 72, 1.0),
            oracle_roi(5, 7, 48, 36, 0.5),
        )
        .expect("oracle");
        let ours = run_ours(filter, PipeKind::Full, &input, rin, rout, 96, 72);
        check_case(&format!("full-shift-{filter}"), &ours, &expected);
    }
}

#[test]
fn tile_arm_matches_resample_tile() {
    // C-vs-C dispatch check (no Rust pixels here): export + tiling must
    // select `clip_and_zoom_tile`. The Rust tile path is `resample_tile`,
    // covered bitwise by the raster `tile-*` gate; the pipe never tiles a
    // scale node (`tiling.rs` ptp dispatch).
    let input = pattern(40, 30);
    let expected = oracle::finalscale_process(
        true,
        true,
        128,
        96,
        oracle::INTERP_LANCZOS3,
        &input,
        oracle_roi(7, 5, 40, 30, 1.0),
        oracle_roi(13, 11, 20, 15, 0.5),
    )
    .expect("oracle");
    let tiled = oracle::run_resample(
        oracle::RESAMPLE_TILE,
        oracle::INTERP_LANCZOS3,
        &input,
        oracle_roi(7, 5, 40, 30, 1.0),
        oracle_roi(13, 11, 20, 15, 0.5),
    )
    .expect("oracle");
    check_case("tile-dispatch", &expected, &tiled);
}
