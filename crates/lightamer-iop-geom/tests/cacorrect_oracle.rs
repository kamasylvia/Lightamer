// SPDX-License-Identifier: GPL-3.0-or-later
//! cacorrect against the verbatim upstream oracle: synthetic Bayer mosaics
//! with subpixel R/B radial shifts run both sides and compare bitwise.
//!
//! Grid: sizes {256 (9 interior blocks: always skips), 448 (25 blocks:
//! linear fit or skip), 1200x900 (99 blocks: quartic fit expected)} x
//! scenes {no shift, 1.5px shift} x iterations 1..=5 x avoidshift on/off x
//! kinds {Full, Export, Thumbnail, Preview} x maxima {1.0, 4.3} x the four
//! Bayer phases (the large size runs a reduced parameter grid for time).
//! Plus: thread-count determinism, the roi pair, typed refusals (tiled
//! calls, sub-17 edges), the fast-path roundtrip identity, and
//! non-Bayer passthrough.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
// Test-side narrowing only (small exact extents and pixel math): values
// stay far from every wrap/sign/precision edge, like the demosaic chain
// test's header.
#![allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind, PipeState, PixelFormat, Plane, PlaneMut,
    RawFacts, Roi, RoiCtx,
};
use lightamer_oracle as oracle;
use serde_json::{Map, Value, json};

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2).
fn bayer_number(cell: CfaColor) -> u32 {
    match cell {
        CfaColor::Red => 0,
        CfaColor::Blue => 2,
        CfaColor::Green
        | CfaColor::Cyan
        | CfaColor::Magenta
        | CfaColor::Yellow
        | CfaColor::White
        | CfaColor::FujiGreen
        | CfaColor::Unknown => 1,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated).
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let low = bayer_number(cells[0])
        | bayer_number(cells[1]) << 2
        | bayer_number(cells[2]) << 4
        | bayer_number(cells[3]) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// The four Bayer phases, row-major 2x2.
const PHASES: [(&str, [CfaColor; 4]); 4] = [
    (
        "RGGB",
        [
            CfaColor::Red,
            CfaColor::Green,
            CfaColor::Green,
            CfaColor::Blue,
        ],
    ),
    (
        "BGGR",
        [
            CfaColor::Blue,
            CfaColor::Green,
            CfaColor::Green,
            CfaColor::Red,
        ],
    ),
    (
        "GRBG",
        [
            CfaColor::Green,
            CfaColor::Red,
            CfaColor::Blue,
            CfaColor::Green,
        ],
    ),
    (
        "GBRG",
        [
            CfaColor::Green,
            CfaColor::Blue,
            CfaColor::Red,
            CfaColor::Green,
        ],
    ),
];

/// Iteration enum names in upstream `$DESCRIPTION` order.
const ITER_NAMES: [&str; 5] = ["once", "twice", "three times", "four times", "five times"];

/// One channel of the synthetic scene at subpixel `(x, y)`: gradient plus
/// dense sharp edges (rings, grid, diagonals) plus fine deterministic
/// texture plus one overexposed blob, so every 112px tile carries
/// measurable color fringes and the mosaic spans 0..~1 with hot pixels.
fn scene_value(channel: usize, x: f32, y: f32, w: f32, h: f32) -> f32 {
    let base = 0.2 + 0.3 * (x / w) + 0.2 * (y / h);
    let dist = ((x - w * 0.5).powi(2) + (y - h * 0.5).powi(2)).sqrt();
    let ring = if dist % 20.0 < 3.0 { 0.5 } else { 0.0 };
    let grid = if x % 31.0 < 2.0 || y % 37.0 < 2.0 {
        0.35
    } else {
        0.0
    };
    let diag = if (x * 0.6 + y) % 43.0 < 21.0 {
        0.18
    } else {
        0.0
    };
    let hash = (x as u32)
        .wrapping_mul(2_654_435_761)
        .wrapping_add((y as u32).wrapping_mul(97))
        .wrapping_add(channel as u32 * 13)
        % 1000;
    let tex = hash as f32 / 1000.0 - 0.5;
    let hot = if (x - w * 0.7).powi(2) + (y - h * 0.3).powi(2) < 900.0 {
        0.9
    } else {
        0.0
    };
    base + ring + grid + diag + tex * 0.12 + hot
}
/// Bilinear sample of one scene channel, edges clamped.
#[allow(clippy::many_single_char_names)]
fn sample_channel(channel: usize, x: f32, y: f32, w: f32, h: f32) -> f32 {
    let x0 = x.floor().clamp(0.0, w - 1.0);
    let y0 = y.floor().clamp(0.0, h - 1.0);
    let x1 = (x0 + 1.0).min(w - 1.0);
    let y1 = (y0 + 1.0).min(h - 1.0);
    let fx = (x - x0).clamp(0.0, 1.0);
    let fy = (y - y0).clamp(0.0, 1.0);
    let a = scene_value(channel, x0, y0, w, h);
    let b = scene_value(channel, x1, y0, w, h);
    let c = scene_value(channel, x0, y1, w, h);
    let d = scene_value(channel, x1, y1, w, h);
    a * (1.0 - fx) * (1.0 - fy) + b * fx * (1.0 - fy) + c * (1.0 - fx) * fy + d * fx * fy
}

/// Builds one mosaic: per-channel radial subpixel shifts (R outward, B
/// inward, `shift` px at the corners, green unshifted), then Bayer sampling.
#[allow(clippy::many_single_char_names)]
fn synth_mosaic(width: u32, height: u32, cells: [CfaColor; 4], shift: f32) -> Vec<f32> {
    let (w, h) = (width as usize, height as usize);
    let (wf, hf) = (width as f32, height as f32);
    let (cr, cc) = (hf / 2.0, wf / 2.0);
    let maxd = (cr * cr + cc * cc).sqrt();
    let mut out = vec![0.0f32; w * h];
    for r in 0..h {
        for c in 0..w {
            let color = cells[(r % 2) * 2 + (c % 2)];
            let channel = match color {
                CfaColor::Red => 0,
                CfaColor::Blue => 2,
                _ => 1,
            };
            let (mut x, mut y) = (c as f32, r as f32);
            if channel != 1 && shift != 0.0 {
                let dr = r as f32 - cr;
                let dc = c as f32 - cc;
                let dist = (dr * dr + dc * dc).sqrt().max(1e-6);
                let dir = if channel == 0 { 1.0 } else { -1.0 };
                let m = dir * shift * dist / maxd / dist;
                x += m * dc;
                y += m * dr;
            }
            out[r * w + c] = sample_channel(channel, x, y, wf, hf);
        }
    }
    out
}

/// Synthetic Bayer image facts over an edge-sized frame.
fn synth_image(width: u32, height: u32, cells: [CfaColor; 4]) -> ImageInfo {
    ImageInfo::new(width, height, ColorSpace::Raw)
        .with_format(PixelFormat::MonoF32)
        .with_raw(RawFacts {
            black: [0, 0, 0, 0],
            white: 65535,
            wb: [2.5273, 1.0, 1.7344, 0.0],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer(cells),
            crop_x: 0,
            crop_y: 0,
            p_width: width as i32,
            p_height: height as i32,
            uncropped_width: width as i32,
            uncropped_height: height as i32,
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

/// Params both sides take: the switch plus one of five iteration names.
fn case_params(iter: &str, avoidshift: bool) -> (Map<String, Value>, oracle::CaParams) {
    let json = json!({
        "avoidshift": {"type": "bool", "value": avoidshift},
        "iterations": {"type": "enum", "value": iter},
    });
    let iterations = ITER_NAMES.iter().position(|name| *name == iter).unwrap() as i32 + 1;
    let params = json.as_object().cloned().expect("object literal");
    (
        params,
        oracle::CaParams {
            avoidshift,
            iterations,
        },
    )
}

/// Runs our module over one tight tile: commit, then process.
fn run_ours(
    image: &ImageInfo,
    params: &Map<String, Value>,
    kind: PipeKind,
    maxima: [f32; 4],
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, kind)
        .expect("commit");
    let rin = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; input.len()];
    let input_plane =
        Plane::from_slice_channels(input, width, height, width as usize, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, width, height, width as usize, 1)
            .expect("output plane");
    let mut state = PipeState::from_image(image);
    state.processed_maximum = maxima;
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
        .expect("process");
    output
}

/// Runs one grid cell both sides and asserts bitwise equality, folding the
/// worst difference into the shared accumulator.
#[allow(clippy::too_many_arguments)]
fn run_cell(
    width: u32,
    height: u32,
    cells: [CfaColor; 4],
    input: &[f32],
    iter: &str,
    avoidshift: bool,
    kind: PipeKind,
    maxima: [f32; 4],
    worst: &mut f32,
) {
    let image = synth_image(width, height, cells);
    let (params, oparams) = case_params(iter, avoidshift);
    let ours = run_ours(&image, &params, kind, maxima, input, width, height);
    let okind = match kind {
        PipeKind::Full => oracle::PipeType::Full,
        PipeKind::Export => oracle::PipeType::Export,
        PipeKind::Preview => oracle::PipeType::Preview,
        PipeKind::Thumbnail => oracle::PipeType::Thumbnail,
    };
    let fast = matches!(kind, PipeKind::Preview);
    let theirs = oracle::run_cacorrect(
        &oparams,
        okind,
        fast,
        maxima,
        bayer_filters(cells),
        true,
        input,
        width as i32,
        height as i32,
        1.0,
    )
    .expect("oracle runs");
    assert_eq!(ours.len(), theirs.len(), "length drift");
    for (i, (a, b)) in ours.iter().zip(theirs.iter()).enumerate() {
        let diff = (a - b).abs();
        if diff > *worst {
            *worst = diff;
        }
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "pixel {i} differs ({a} vs {b}) at {width}x{height} {iter} avoid={avoidshift} {kind:?}"
        );
    }
}

const MAXIMA: [[f32; 4]; 2] = [[1.0, 1.0, 1.0, 1.0], [4.3, 4.3, 4.3, 1.0]];
const KINDS: [PipeKind; 4] = [
    PipeKind::Full,
    PipeKind::Export,
    PipeKind::Thumbnail,
    PipeKind::Preview,
];

/// Small grid (256px, 9 interior blocks): the fit always skips. Every cell
/// cross-checks the oracle bitwise; one spot cell additionally asserts the
/// scaled roundtrip identity (9 blocks < 10 makes the skip analytic).
#[test]
fn small_grid_matches_oracle_and_skips() {
    let mut worst = 0.0f32;
    let mut groups = 0u32;
    for (_, cells) in PHASES {
        for shift in [0.0, 1.5] {
            let input = synth_mosaic(256, 256, cells, shift);
            for iter in ITER_NAMES {
                for avoidshift in [false, true] {
                    for kind in KINDS {
                        for maxima in MAXIMA {
                            run_cell(
                                256, 256, cells, &input, iter, avoidshift, kind, maxima, &mut worst,
                            );
                            groups += 1;
                        }
                    }
                }
            }
        }
    }
    // Skip identity: with 9 interior blocks `numblox < 10` always holds,
    // so the output is the scaled roundtrip on every cell. Spot-check one.
    let input = synth_mosaic(256, 256, PHASES[0].1, 1.5);
    let image = synth_image(256, 256, PHASES[0].1);
    let (params, _) = case_params("five times", true);
    let out = run_ours(&image, &params, PipeKind::Full, MAXIMA[1], &input, 256, 256);
    let inv = 1.0f32 / 4.3;
    for (i, (o, v)) in out.iter().zip(input.iter()).enumerate() {
        let expect = (inv * v) * 4.3;
        assert_eq!(o.to_bits(), expect.to_bits(), "skip-path pixel {i} drifted");
    }
    println!("small grid: {groups} groups, worst max_abs = {worst}");
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
}

/// Medium grid (448px, 25 interior blocks): the linear fit or the skip.
#[test]
fn medium_grid_matches_oracle() {
    let mut worst = 0.0f32;
    let mut groups = 0u32;
    let mut corrected = 0u32;
    for (_, cells) in PHASES {
        for shift in [0.0, 1.5] {
            let input = synth_mosaic(448, 448, cells, shift);
            for iter in ITER_NAMES {
                for avoidshift in [false, true] {
                    for kind in KINDS {
                        for maxima in MAXIMA {
                            let image = synth_image(448, 448, cells);
                            let (params, _) = case_params(iter, avoidshift);
                            let out = run_ours(&image, &params, kind, maxima, &input, 448, 448);
                            let inv = 1.0f32 / maxima[0];
                            if out
                                .iter()
                                .zip(input.iter())
                                .any(|(o, v)| o.to_bits() != (inv * v * maxima[0]).to_bits())
                            {
                                corrected += 1;
                            }
                            run_cell(
                                448, 448, cells, &input, iter, avoidshift, kind, maxima, &mut worst,
                            );
                            groups += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "medium grid: {groups} groups, worst max_abs = {worst}, corrected cells = {corrected}"
    );
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
    // Engagement pin (review M4): every non-Preview cell corrects (Preview
    // is the fast roundtrip by design). A drift here means the scene or the
    // fit path changed shape — investigate, do not just update the number.
    assert_eq!(corrected, 480, "engagement drift");
}

/// Large grid (1200x900, 99 interior blocks): reduced parameter sweep for
/// time; the quartic fit is expected to engage on shifted scenes.
#[test]
fn large_grid_matches_oracle() {
    let mut worst = 0.0f32;
    let mut groups = 0u32;
    let mut corrected = 0u32;
    for (_, cells) in [PHASES[0], PHASES[1]] {
        for shift in [0.0, 1.5] {
            let input = synth_mosaic(1200, 900, cells, shift);
            for iter in ["once", "twice", "five times"] {
                for avoidshift in [false, true] {
                    for kind in [PipeKind::Full, PipeKind::Preview] {
                        for maxima in MAXIMA {
                            let image = synth_image(1200, 900, cells);
                            let (params, oparams) = case_params(iter, avoidshift);
                            let ours = run_ours(&image, &params, kind, maxima, &input, 1200, 900);
                            let okind = match kind {
                                PipeKind::Full => oracle::PipeType::Full,
                                _ => oracle::PipeType::Preview,
                            };
                            let theirs = oracle::run_cacorrect(
                                &oparams,
                                okind,
                                matches!(kind, PipeKind::Preview),
                                maxima,
                                bayer_filters(cells),
                                true,
                                &input,
                                1200,
                                900,
                                1.0,
                            )
                            .expect("oracle runs");
                            assert_eq!(ours.len(), theirs.len(), "length drift");
                            let mut same_as_roundtrip = true;
                            let inv = 1.0f32 / maxima[0];
                            for (i, (a, b)) in ours.iter().zip(theirs.iter()).enumerate() {
                                let diff = (a - b).abs();
                                if diff > worst {
                                    worst = diff;
                                }
                                assert_eq!(
                                    a.to_bits(),
                                    b.to_bits(),
                                    "pixel {i} differs ({a} vs {b}) at shift={shift} {iter} avoid={avoidshift} {kind:?} max={}",
                                    maxima[0]
                                );
                                if a.to_bits() != (inv * input[i] * maxima[0]).to_bits() {
                                    same_as_roundtrip = false;
                                }
                            }
                            if !same_as_roundtrip && !matches!(kind, PipeKind::Preview) {
                                corrected += 1;
                            }
                            groups += 1;
                        }
                    }
                }
            }
        }
    }
    println!(
        "large grid: {groups} groups, worst max_abs = {worst}, corrected non-preview cells = {corrected}"
    );
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
    // Engagement pin (review M4): every Full cell corrects. See the medium
    // grid pin for the drift policy.
    assert_eq!(corrected, 48, "engagement drift");
}

/// Thread-count determinism: 1/2/8/default pools render bitwise-identical
/// pixels on a correcting cell spanning two tile chunks (1024x768 holds
/// 70 tiles against the 64-tile chunk, so the barrier discipline is live).
#[test]
fn render_is_thread_count_deterministic() {
    let cells = PHASES[0].1;
    let input = synth_mosaic(1024, 768, cells, 1.5);
    let image = synth_image(1024, 768, cells);
    let (params, _) = case_params("five times", true);
    let run = || {
        run_ours(
            &image,
            &params,
            PipeKind::Full,
            MAXIMA[1],
            &input,
            1024,
            768,
        )
    };
    let run_pooled = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("pool");
        pool.install(run)
    };
    let one = run_pooled(1);
    for (name, other) in [("2 threads", run_pooled(2)), ("8 threads", run_pooled(8))] {
        assert_eq!(one.len(), other.len(), "{name}: length drift");
        for (i, (a, b)) in one.iter().zip(other.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: pixel {i} drifted");
        }
    }
    let default = run();
    for (i, (a, b)) in one.iter().zip(default.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "default pool: pixel {i} drifted");
    }
    println!("determinism: 1/2/8/default pools bitwise identical");
}

/// The roi pair matches upstream over origins, shapes, and buffer sizes.
#[test]
fn roi_pair_matches_oracle() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let params = case_params("twice", false).0;
    for rin in [
        Roi::new(0, 0, 448, 448, 1.0),
        Roi::new(-5, 3, 100, 60, 1.0),
        Roi::new(7, -9, 33, 21, 1.0),
        Roi::new(0, 0, 17, 17, 1.0),
    ] {
        let image = synth_image(448, 448, PHASES[0].1);
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("commit");
        let ours = module.roi_out(&data, rin);
        let theirs = oracle::cacorrect_roi_out(oracle::Roi {
            x: rin.x,
            y: rin.y,
            width: rin.width,
            height: rin.height,
            scale: rin.scale,
        })
        .expect("oracle roi_out");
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
            "roi_out drift at {rin:?}"
        );
    }
    for (rout, buf_w, buf_h) in [
        (Roi::new(0, 0, 448, 448, 1.0), 448, 448),
        (Roi::new(10, 20, 64, 32, 1.0), 448, 448),
        (Roi::new(0, 0, 1200, 900, 1.0), 1200, 900),
    ] {
        let image = synth_image(buf_w as u32, buf_h as u32, PHASES[0].1);
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("commit");
        let buf_roi = Roi::new(0, 0, buf_w, buf_h, 1.0);
        let ours = module.roi_in(&data, rout, RoiCtx::new(buf_roi, buf_roi));
        let theirs = oracle::cacorrect_roi_in(
            oracle::Roi {
                x: rout.x,
                y: rout.y,
                width: rout.width,
                height: rout.height,
                scale: rout.scale,
            },
            buf_w,
            buf_h,
        )
        .expect("oracle roi_in");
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
            "roi_in drift at {rout:?}"
        );
    }
    println!("roi pair: 4 out + 3 in cases match");
}

/// Tiled calls refuse typed (never a seamed partial render).
#[test]
fn tiled_calls_refuse_typed() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let image = synth_image(448, 448, PHASES[0].1);
    let params = case_params("twice", false).0;
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut state, PipeKind::Full)
        .expect("commit");
    let input = vec![0.5f32; 448 * 448];
    let mut output = vec![0.0f32; 448 * 448];
    let input_plane = Plane::from_slice_channels(&input, 448, 448, 448, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, 448, 448, 448, 1).expect("output plane");
    for rin in [
        Roi::new(8, 0, 448, 448, 1.0),
        Roi::new(0, 0, 224, 448, 1.0),
        Roi::new(0, 0, 448, 448, 0.5),
    ] {
        let rout = Roi::new(0, 0, 448, 448, 1.0);
        let mut state = PipeState::from_image(&image);
        let err = module
            .process(
                &data,
                &input_plane,
                &mut output_plane,
                rin,
                rout,
                &mut state,
            )
            .expect_err("tiled call refuses");
        assert!(
            format!("{err}").contains("whole frame"),
            "typed refusal, got {err}"
        );
    }
    println!("tiled calls: 3 refusals typed");
}

/// Sub-17 edges refuse typed (upstream reads past the frame there).
#[test]
fn tiny_frames_refuse_typed() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    for edge in [8u32, 16] {
        let image = synth_image(edge, edge, PHASES[0].1);
        let params = case_params("twice", false).0;
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut state, PipeKind::Full)
            .expect("commit");
        let input = vec![0.5f32; (edge * edge) as usize];
        let mut output = vec![0.0f32; (edge * edge) as usize];
        let input_plane =
            Plane::from_slice_channels(&input, edge, edge, edge as usize, 1).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, edge, edge, edge as usize, 1)
                .expect("output plane");
        let roi = Roi::new(0, 0, edge as i32, edge as i32, 1.0);
        let mut state = PipeState::from_image(&image);
        let err = module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect_err("tiny frame refuses");
        assert!(
            format!("{err}").contains("at least 17"),
            "typed refusal, got {err}"
        );
    }
    // The 17px edge renders (and matches the oracle on one cell).
    let mut worst = 0.0f32;
    let input = synth_mosaic(17, 17, PHASES[0].1, 1.5);
    run_cell(
        17,
        17,
        PHASES[0].1,
        &input,
        "twice",
        false,
        PipeKind::Full,
        MAXIMA[0],
        &mut worst,
    );
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
    println!("tiny frames: 2 refusals typed, 17px renders bitwise");
}

/// Preview runs the fast roundtrip (`input * (1/s) * s`, not a copy) and
/// ignores `avoidshift`; Thumbnail keeps the shift avoidance.
#[test]
fn preview_fast_path_matches_oracle_and_roundtrip() {
    let cells = PHASES[2].1;
    let input = synth_mosaic(448, 448, cells, 1.5);
    let image = synth_image(448, 448, cells);
    for avoidshift in [false, true] {
        let (params, oparams) = case_params("five times", avoidshift);
        let ours = run_ours(
            &image,
            &params,
            PipeKind::Preview,
            MAXIMA[1],
            &input,
            448,
            448,
        );
        let theirs = oracle::run_cacorrect(
            &oparams,
            oracle::PipeType::Preview,
            true,
            MAXIMA[1],
            bayer_filters(cells),
            true,
            &input,
            448,
            448,
            1.0,
        )
        .expect("oracle runs");
        assert_eq!(ours.len(), theirs.len());
        let inv = 1.0f32 / 4.3;
        for (i, ((o, t), v)) in ours.iter().zip(theirs.iter()).zip(input.iter()).enumerate() {
            assert_eq!(o.to_bits(), t.to_bits(), "oracle drift at pixel {i}");
            assert_eq!(
                o.to_bits(),
                (inv * v * 4.3).to_bits(),
                "not the roundtrip at pixel {i}"
            );
        }
    }
    // Thumbnail with avoidshift on must match the oracle too (the
    // avoidance leg is live there, unlike Preview).
    let mut worst = 0.0f32;
    run_cell(
        448,
        448,
        cells,
        &input,
        "twice",
        true,
        PipeKind::Thumbnail,
        MAXIMA[0],
        &mut worst,
    );
    assert_eq!(worst.to_bits(), 0.0f32.to_bits());
    println!("preview: roundtrip bitwise on both avoidshift settings; thumbnail cross-checked");
}

/// Non-Bayer input passes through untouched (bitwise input copy).
#[test]
fn non_bayer_passes_through() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let run_case = |image: &ImageInfo, input: &[f32]| {
        let params = case_params("five times", true).0;
        let mut commit_state = PipeState::from_image(image);
        let data = module
            .commit(&params, image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        let (w, h) = (image.width, image.height);
        let roi = Roi::new(0, 0, w as i32, h as i32, 1.0);
        let input_plane =
            Plane::from_slice_channels(input, w, h, w as usize, 1).expect("input plane");
        let mut output = vec![0.0f32; input.len()];
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, w, h, w as usize, 1).expect("output plane");
        let mut state = PipeState::from_image(image);
        module
            .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
            .expect("process");
        output
    };
    // X-Trans RAW (also cross-checked against the oracle's disabled path).
    let mut xt = synth_image(256, 256, PHASES[0].1);
    xt.raw.as_mut().expect("raw").cfa = CfaPattern::XTrans([CfaColor::Green; 36]);
    let input = synth_mosaic(256, 256, PHASES[0].1, 1.5);
    let out = run_case(&xt, &input);
    for (i, (o, v)) in out.iter().zip(input.iter()).enumerate() {
        assert_eq!(o.to_bits(), v.to_bits(), "xtrans pixel {i} moved");
    }
    let theirs = oracle::run_cacorrect(
        &oracle::CaParams {
            avoidshift: true,
            iterations: 5,
        },
        oracle::PipeType::Full,
        false,
        MAXIMA[0],
        9,
        false,
        &input,
        256,
        256,
        1.0,
    )
    .expect("oracle runs");
    for (i, (o, t)) in out.iter().zip(theirs.iter()).enumerate() {
        assert_eq!(o.to_bits(), t.to_bits(), "xtrans oracle drift at {i}");
    }
    // Patternless RAW, mono-flagged Bayer, 4Bayer, and plain non-RAW.
    let mut none = synth_image(256, 256, PHASES[0].1);
    none.raw.as_mut().expect("raw").cfa = CfaPattern::None;
    let out = run_case(&none, &input);
    assert!(
        out.iter()
            .zip(input.iter())
            .all(|(o, v)| o.to_bits() == v.to_bits())
    );
    let mut mono = synth_image(256, 256, PHASES[0].1);
    mono.raw.as_mut().expect("raw").monochrome = true;
    let out = run_case(&mono, &input);
    assert!(
        out.iter()
            .zip(input.iter())
            .all(|(o, v)| o.to_bits() == v.to_bits())
    );
    let mut four = synth_image(256, 256, PHASES[0].1);
    four.raw.as_mut().expect("raw").four_bayer = true;
    let out = run_case(&four, &input);
    assert!(
        out.iter()
            .zip(input.iter())
            .all(|(o, v)| o.to_bits() == v.to_bits())
    );
    let plain = ImageInfo::new(256, 256, ColorSpace::Raw).with_format(PixelFormat::MonoF32);
    let out = run_case(&plain, &input);
    assert!(
        out.iter()
            .zip(input.iter())
            .all(|(o, v)| o.to_bits() == v.to_bits())
    );
    println!("non-bayer: 5 passthrough cases bitwise");
}

/// Strided planes render what tight planes render.
#[test]
fn strided_planes_match_tight() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrect").expect("implemented");
    let cells = PHASES[1].1;
    let (w, h) = (448u32, 448u32);
    let tight = synth_mosaic(w, h, cells, 1.5);
    let image = synth_image(w, h, cells);
    let params = case_params("three times", true).0;
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let roi = Roi::new(0, 0, w as i32, h as i32, 1.0);
    let stride = w as usize + 8;
    let mut sinput = vec![0.0f32; stride * h as usize];
    let mut soutput = vec![0.0f32; stride * h as usize];
    for r in 0..h as usize {
        sinput[r * stride..r * stride + w as usize]
            .copy_from_slice(&tight[r * w as usize..(r + 1) * w as usize]);
    }
    let input_plane = Plane::from_slice_channels(&sinput, w, h, stride, 1).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut soutput, w, h, stride, 1).expect("output plane");
    let mut state = PipeState::from_image(&image);
    state.processed_maximum = MAXIMA[1];
    module
        .process(&data, &input_plane, &mut output_plane, roi, roi, &mut state)
        .expect("process");
    let mut sflat = Vec::with_capacity(tight.len());
    for r in 0..h as usize {
        sflat.extend_from_slice(&soutput[r * stride..r * stride + w as usize]);
    }
    let oparams = case_params("three times", true).1;
    let theirs = oracle::run_cacorrect(
        &oparams,
        oracle::PipeType::Full,
        false,
        MAXIMA[1],
        bayer_filters(cells),
        true,
        &tight,
        w as i32,
        h as i32,
        1.0,
    )
    .expect("oracle runs");
    assert_eq!(sflat.len(), theirs.len());
    for (i, (o, t)) in sflat.iter().zip(theirs.iter()).enumerate() {
        assert_eq!(o.to_bits(), t.to_bits(), "strided drift at pixel {i}");
    }
    println!("strided planes: bitwise vs oracle");
}
