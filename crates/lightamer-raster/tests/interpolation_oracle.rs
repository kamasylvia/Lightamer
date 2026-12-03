// SPDX-License-Identifier: GPL-3.0-or-later
//! Interpolation engine against the verbatim upstream oracle: all four
//! filters × downscale (integer and non-integer ratios) × upscale × the
//! three resample entries (plain/roi/tile) × `compute_pixel4c` sample
//! points. Gate: `max_abs <= 1e-5` (pure f32 arithmetic; bitwise where the
//! operation order matches exactly).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use lightamer_geom::Roi;
use lightamer_oracle as oracle;
use lightamer_raster::interpolation::{
    InterpolatorKind, compute_pixel4c, resample, resample_roi, resample_tile,
};
use lightamer_testkit::compare_planes;

const GATE: f32 = 1e-5;

fn filters() -> [(InterpolatorKind, i32); 4] {
    [
        (InterpolatorKind::Bilinear, oracle::INTERP_BILINEAR),
        (InterpolatorKind::Bicubic, oracle::INTERP_BICUBIC),
        (InterpolatorKind::Lanczos2, oracle::INTERP_LANCZOS2),
        (InterpolatorKind::Lanczos3, oracle::INTERP_LANCZOS3),
    ]
}

/// Deterministic tile: ramps, edges, negatives, and overshoots (no NaNs).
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

fn geom(x: i32, y: i32, w: i32, h: i32, scale: f32) -> Roi {
    Roi::new(x, y, w, h, scale).expect("roi")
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
fn downscale_matches_oracle_on_all_filters_and_entries() {
    // 128x96 -> 64x48 at scale 0.5.
    let input = pattern(128, 96);
    for (kind, code) in filters() {
        for (entry, run) in [
            (oracle::RESAMPLE_PLAIN, "plain"),
            (oracle::RESAMPLE_ROI, "roi"),
            (oracle::RESAMPLE_TILE, "tile"),
        ] {
            let (rin, rout) = (geom(0, 0, 128, 96, 1.0), geom(0, 0, 64, 48, 0.5));
            let expected = oracle::run_resample(
                entry,
                code,
                &input,
                oracle_roi(0, 0, 128, 96, 1.0),
                oracle_roi(0, 0, 64, 48, 0.5),
            )
            .expect("oracle");
            let mut ours = vec![0.0f32; 64 * 48 * 4];
            match entry {
                oracle::RESAMPLE_ROI => {
                    resample_roi(kind, &mut ours, &rout, &input, &rin).expect("ours");
                }
                oracle::RESAMPLE_TILE => {
                    resample_tile(kind, &mut ours, &rout, &input, &rin).expect("ours");
                }
                _ => resample(kind, &mut ours, &rout, &input, &rin).expect("ours"),
            }
            check_case(
                &format!("downscale-{}-{run}", kind.name()),
                &ours,
                &expected,
            );
        }
    }
}

#[test]
fn non_integer_ratio_matches_oracle() {
    // 131x97 -> 53x39 at scale 53/131.
    let scale = 53.0f32 / 131.0;
    let input = pattern(131, 97);
    for (kind, code) in filters() {
        let (rin, rout) = (geom(0, 0, 131, 97, 1.0), geom(0, 0, 53, 39, scale));
        let expected = oracle::run_resample(
            oracle::RESAMPLE_ROI,
            code,
            &input,
            oracle_roi(0, 0, 131, 97, 1.0),
            oracle_roi(0, 0, 53, 39, scale),
        )
        .expect("oracle");
        let mut ours = vec![0.0f32; 53 * 39 * 4];
        resample_roi(kind, &mut ours, &rout, &input, &rin).expect("ours");
        check_case(&format!("noninteger-{}", kind.name()), &ours, &expected);
    }
}

#[test]
fn upscale_matches_oracle() {
    // 48x36 -> 110x83 at scale 110/48.
    let scale = 110.0f32 / 48.0;
    let input = pattern(48, 36);
    for (kind, code) in filters() {
        let (rin, rout) = (geom(0, 0, 48, 36, 1.0), geom(0, 0, 110, 83, scale));
        let expected = oracle::run_resample(
            oracle::RESAMPLE_ROI,
            code,
            &input,
            oracle_roi(0, 0, 48, 36, 1.0),
            oracle_roi(0, 0, 110, 83, scale),
        )
        .expect("oracle");
        let mut ours = vec![0.0f32; 110 * 83 * 4];
        resample_roi(kind, &mut ours, &rout, &input, &rin).expect("ours");
        check_case(&format!("upscale-{}", kind.name()), &ours, &expected);
    }
}

#[test]
fn plain_entry_honors_output_shifts() {
    // Plain resample shifts by the output origin (non-export path).
    let input = pattern(96, 72);
    for (kind, code) in filters() {
        let (rin, rout) = (geom(0, 0, 96, 72, 1.0), geom(5, 7, 48, 36, 0.5));
        let expected = oracle::run_resample(
            oracle::RESAMPLE_PLAIN,
            code,
            &input,
            oracle_roi(0, 0, 96, 72, 1.0),
            oracle_roi(5, 7, 48, 36, 0.5),
        )
        .expect("oracle");
        let mut ours = vec![0.0f32; 48 * 36 * 4];
        resample(kind, &mut ours, &rout, &input, &rin).expect("ours");
        check_case(&format!("plain-shift-{}", kind.name()), &ours, &expected);
    }
}

#[test]
fn tile_entry_samples_where_the_full_image_does() {
    // A tile placed inside a larger resampling: offsets on both rois.
    let input = pattern(40, 30);
    for (kind, code) in filters() {
        let (rin, rout) = (geom(7, 5, 40, 30, 1.0), geom(13, 11, 20, 15, 0.5));
        let expected = oracle::run_resample(
            oracle::RESAMPLE_TILE,
            code,
            &input,
            oracle_roi(7, 5, 40, 30, 1.0),
            oracle_roi(13, 11, 20, 15, 0.5),
        )
        .expect("oracle");
        let mut ours = vec![0.0f32; 20 * 15 * 4];
        resample_tile(kind, &mut ours, &rout, &input, &rin).expect("ours");
        check_case(&format!("tile-{}", kind.name()), &ours, &expected);
    }
}

#[test]
fn pixel4c_matches_oracle() {
    let input = pattern(24, 18);
    // Interior, mirror apron, and far outside (zeros).
    let points = [
        (3.25, 4.75),
        (0.0, 0.0),
        (23.0, 17.0),
        (-0.5, 8.0),
        (12.0, -1.0),
        (50.0, 50.0),
        (-3.0, -3.0),
    ];
    for (kind, code) in filters() {
        for (x, y) in points {
            let expected = oracle::run_pixel4c(code, &input, 24, 18, x, y).expect("oracle");
            let ours = compute_pixel4c(kind, &input, 24, 18, x, y).expect("ours");
            check_case(
                &format!("pixel4c-{}-{x}-{y}", kind.name()),
                &ours,
                &expected,
            );
        }
    }
}
