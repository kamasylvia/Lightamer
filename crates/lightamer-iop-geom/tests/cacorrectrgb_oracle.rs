// SPDX-License-Identifier: GPL-3.0-or-later
//! cacorrectrgb against the verbatim upstream oracle: synthetic RGBA scenes
//! with subpixel R/B shifts run both sides and compare bitwise.
//!
//! Grid: one-dimension-at-a-time sweeps around the defaults (guide {R,G,B},
//! radius {1,5,50,500}, strength {0,0.5,1,2,4}, mode {standard, darken only,
//! brighten only}, refine {off,on}) x sizes {16x16, 64x48, 257x131, 640x360}
//! x scales {1.0, 0.5} x all four pipe kinds x two scenes (x-shifted with a
//! blurrier blue, y-shifted with a blurrier red), plus a shift grid
//! (0.5/1/2 px on each axis), pairwise combos, thread-count determinism,
//! the tiling callback, and typed refusals (wrong channels, tiled calls,
//! sub-3 edges, out-of-range params, foreign commits).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
// Test-side narrowing only (small exact extents and pixel math): values
// stay far from every wrap/sign/precision edge, like the cacorrect gate.
#![allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]

use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi};
use lightamer_oracle as oracle;
use lightamer_testkit::compare_planes;
use serde_json::{Map, Value, json};

/// Upstream `$DESCRIPTION` names in enum order.
const GUIDE_NAMES: [&str; 3] = ["red", "green", "blue"];
const MODE_NAMES: [&str; 3] = ["standard", "darken only", "brighten only"];

/// One RGB channel of the synthetic scene at subpixel `(x, y)`: gradient
/// plus sharp step edges (vertical and horizontal), thin bright/dark lines,
/// a ring, fine deterministic texture, an overexposed blob, and a negative
/// strip, so the frame spans below 0 and above 1 with real fringes.
fn scene_value(channel: usize, x: f32, y: f32, w: f32, h: f32) -> f32 {
    let base = 0.15 + 0.5 * (x / w) + 0.25 * (y / h);
    let step_v = if x > w * 0.4 { 0.6 } else { 0.0 };
    let step_h = if y > h * 0.6 { -0.3 } else { 0.0 };
    let thin_v = if x % 23.0 < 1.0 { 0.8 } else { 0.0 };
    let thin_h = if y % 29.0 < 1.0 { -0.2 } else { 0.0 };
    let dist = ((x - w * 0.5).powi(2) + (y - h * 0.5).powi(2)).sqrt();
    let ring = if dist % 20.0 < 3.0 { 0.4 } else { 0.0 };
    let hash = (x as u32)
        .wrapping_mul(2_654_435_761)
        .wrapping_add((y as u32).wrapping_mul(97))
        .wrapping_add(channel as u32 * 13)
        % 1000;
    let tex = hash as f32 / 1000.0 * 0.12 - 0.06;
    let hot = if (x - w * 0.7).powi(2) + (y - h * 0.3).powi(2) < 900.0 {
        1.2
    } else {
        0.0
    };
    let neg = if y > h * 0.85 { -0.5 } else { 0.0 };
    base + step_v + step_h + thin_v + thin_h + ring + tex + hot + neg
}

/// Synthetic RGBA frame: R and B shift against G by `(shift_x, shift_y)`
/// (opposite directions), `blur` (if any) samples its channel through a
/// 3x3 box (the blurrier-channel case), and alpha cycles 0/0.5/1.
fn synth_rgba(width: u32, height: u32, shift: (f32, f32), blur: Option<usize>) -> Vec<f32> {
    let (w, h) = (width as usize, height as usize);
    let mut out = Vec::with_capacity(w * h * 4);
    let shifts = [(shift.0, shift.1), (0.0, 0.0), (-shift.0, -shift.1)];
    for y in 0..h {
        for x in 0..w {
            for (c, &(dx, dy)) in shifts.iter().enumerate() {
                let v = if blur == Some(c) {
                    let mut acc = 0.0;
                    for oy in -1..=1 {
                        for ox in -1..=1 {
                            acc += scene_value(
                                c,
                                x as f32 + dx + ox as f32,
                                y as f32 + dy + oy as f32,
                                w as f32,
                                h as f32,
                            );
                        }
                    }
                    acc / 9.0
                } else {
                    scene_value(c, x as f32 + dx, y as f32 + dy, w as f32, h as f32)
                };
                out.push(v);
            }
            out.push([0.0, 0.5, 1.0][(x + y) % 3]);
        }
    }
    out
}

/// Two scenes: x-shifted 1px with a blurrier blue, y-shifted 2px with a
/// blurrier red.
const SCENES: [(f32, f32, Option<usize>); 2] = [(1.0, 0.0, Some(2)), (0.0, 2.0, Some(0))];

/// One parameter set both sides take: JSON for ours, scalars for the oracle.
struct Case {
    json: Map<String, Value>,
    params: oracle::CaRgbParams,
    label: String,
}

fn case(guide: usize, radius: f32, strength: f32, mode: usize, refine: bool) -> Case {
    let json = json!({
        "guide_channel": {"type": "enum", "value": GUIDE_NAMES[guide]},
        "radius": {"type": "float", "value": radius},
        "strength": {"type": "float", "value": strength},
        "mode": {"type": "enum", "value": MODE_NAMES[mode]},
        "refine_manifolds": {"type": "bool", "value": refine},
    });
    Case {
        json: json.as_object().cloned().expect("object literal"),
        params: oracle::CaRgbParams {
            guide: guide as i32,
            radius,
            strength,
            mode: mode as i32,
            refine_manifolds: refine,
        },
        label: format!(
            "guide={} radius={} strength={} mode={} refine={}",
            GUIDE_NAMES[guide], radius, strength, MODE_NAMES[mode], refine
        ),
    }
}

/// Default params, then each dimension swept alone.
fn sweep_cases() -> Vec<Case> {
    let mut cases = vec![case(1, 5.0, 0.5, 0, false)];
    for guide in [0, 2] {
        cases.push(case(guide, 5.0, 0.5, 0, false));
    }
    for radius in [1.0, 50.0, 500.0] {
        cases.push(case(1, radius, 0.5, 0, false));
    }
    for strength in [0.0, 1.0, 2.0, 4.0] {
        cases.push(case(1, 5.0, strength, 0, false));
    }
    for mode in [1, 2] {
        cases.push(case(1, 5.0, 0.5, mode, false));
    }
    cases.push(case(1, 5.0, 0.5, 0, true));
    cases
}

/// Pairwise combos off the defaults.
fn pair_cases() -> Vec<Case> {
    vec![
        case(0, 50.0, 0.5, 0, false),
        case(2, 5.0, 2.0, 0, false),
        case(1, 1.0, 4.0, 1, false),
        case(0, 500.0, 0.0, 2, false),
        case(2, 50.0, 1.0, 1, true),
        case(1, 20.0, 2.0, 2, true),
        case(0, 5.0, 0.5, 0, true),
        case(2, 1.0, 0.0, 2, true),
    ]
}

/// Runs our module over one tight RGBA frame at `kind` and `scale`.
fn run_ours(
    params: &Map<String, Value>,
    kind: PipeKind,
    input: &[f32],
    width: u32,
    height: u32,
    scale: f32,
) -> Vec<f32> {
    let module = lightamer_iop_geom::lookup_implemented("cacorrectrgb").expect("implemented");
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(params, &image, &mut commit_state, kind)
        .expect("commit");
    let rin = Roi::new(
        0,
        0,
        i32::try_from(width).expect("width fits"),
        i32::try_from(height).expect("height fits"),
        scale,
    );
    let rout = module.roi_out(&data, rin);
    let mut output = vec![0.0f32; input.len()];
    let stride = width as usize * 4;
    let input_plane =
        Plane::from_slice_channels(input, width, height, stride, 4).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, width, height, stride, 4).expect("output plane");
    let mut state = PipeState::from_image(&image);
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

/// One group: both sides at the same params over the same frame, bitwise.
#[allow(clippy::too_many_arguments)]
// Nine grid coordinates plus three tallies; bundling them would hide the
// sweep structure the gate reports.
fn check_group(
    case: &Case,
    scene: usize,
    width: u32,
    height: u32,
    scale: f32,
    kind: PipeKind,
    worst: &mut f32,
    changed: &mut usize,
    groups: &mut usize,
) {
    let (sx, sy, blur) = SCENES[scene];
    let input = synth_rgba(width, height, (sx, sy), blur);
    let ours = run_ours(&case.json, kind, &input, width, height, scale);
    let expected = oracle::run_cacorrectrgb(
        &case.params,
        1.0,
        &input,
        width as i32,
        height as i32,
        scale,
    )
    .expect("oracle runs");
    let name = format!(
        "{} scene={scene} {width}x{height} scale={scale} kind={kind:?}",
        case.label
    );
    assert_eq!(ours.len(), expected.len(), "{name}: length drift");
    for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "{name}: float {i} ({a} vs {b})");
    }
    let diff = compare_planes(&ours, &expected);
    if diff.max_abs > *worst {
        *worst = diff.max_abs;
    }
    if ours
        .iter()
        .zip(input.iter())
        .any(|(a, b)| a.to_bits() != b.to_bits())
    {
        *changed += 1;
    }
    *groups += 1;
}

#[test]
fn process_matches_oracle_bitwise() {
    let mut worst = 0.0f32;
    let mut changed = 0usize;
    let mut groups = 0usize;
    // Full sweep at Full kind and scale 1 over all four sizes and scenes.
    for case in sweep_cases() {
        for (width, height) in [(16, 16), (64, 48), (257, 131), (640, 360)] {
            for scene in 0..SCENES.len() {
                check_group(
                    &case,
                    scene,
                    width,
                    height,
                    1.0,
                    PipeKind::Full,
                    &mut worst,
                    &mut changed,
                    &mut groups,
                );
            }
        }
    }
    // Scale 0.5 (halved sigmas) on two sizes, one scene.
    for case in sweep_cases() {
        for (width, height) in [(16, 16), (257, 131)] {
            check_group(
                &case,
                0,
                width,
                height,
                0.5,
                PipeKind::Full,
                &mut worst,
                &mut changed,
                &mut groups,
            );
        }
    }
    // Every other pipe kind on two sizes, one scene (the commit ignores
    // kind, like upstream, which never reads `pipe->type` here).
    for case in sweep_cases() {
        for (width, height) in [(64, 48), (257, 131)] {
            for kind in [PipeKind::Export, PipeKind::Thumbnail, PipeKind::Preview] {
                check_group(
                    &case,
                    1,
                    width,
                    height,
                    1.0,
                    kind,
                    &mut worst,
                    &mut changed,
                    &mut groups,
                );
            }
        }
    }
    // Pairwise combos on two sizes.
    for case in pair_cases() {
        for (width, height) in [(64, 48), (257, 131)] {
            check_group(
                &case,
                0,
                width,
                height,
                1.0,
                PipeKind::Full,
                &mut worst,
                &mut changed,
                &mut groups,
            );
        }
    }
    // Shift grid: 0.5/1/2 px on each axis at default params.
    let defaults = case(1, 5.0, 0.5, 0, false);
    for (sx, sy) in [
        (0.5, 0.0),
        (1.0, 0.0),
        (2.0, 0.0),
        (0.0, 0.5),
        (0.0, 1.0),
        (0.0, 2.0),
    ] {
        let input = synth_rgba(64, 48, (sx, sy), None);
        let ours = run_ours(&defaults.json, PipeKind::Full, &input, 64, 48, 1.0);
        let expected =
            oracle::run_cacorrectrgb(&defaults.params, 1.0, &input, 64, 48, 1.0).expect("oracle");
        assert_eq!(ours.len(), expected.len(), "shift {sx},{sy}: length drift");
        for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
            assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "shift {sx},{sy}: float {i} ({a} vs {b})"
            );
        }
        let diff = compare_planes(&ours, &expected);
        if diff.max_abs > worst {
            worst = diff.max_abs;
        }
        groups += 1;
    }
    println!("cacorrectrgb: {groups} groups bitwise, worst max_abs={worst:.3e}, changed={changed}");
    assert_eq!(worst, 0.0);
    // The correction engages on 224 of 230 groups (not a silent
    // passthrough); a changed count means the scene or the leg drifted —
    // investigate first, never renumber blindly.
    assert_eq!(changed, 224, "changed {changed}/{groups}");
}

/// Thread-count determinism: 1/2/8/default pools render bitwise-identical
/// pixels through the refine path (two gaussian generations plus the
/// per-pixel reweighting, all over rayon).
#[test]
fn render_is_thread_count_deterministic() {
    let input = synth_rgba(257, 131, (1.0, 0.0), Some(2));
    let params = case(2, 20.0, 2.0, 2, true).json;
    let run = || run_ours(&params, PipeKind::Full, &input, 257, 131, 1.0);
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
            assert_eq!(a.to_bits(), b.to_bits(), "{name}: float {i} drifted");
        }
    }
    let default = run();
    for (i, (a, b)) in one.iter().zip(default.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "default pool: float {i} drifted");
    }
    println!("determinism: 1/2/8/default pools bitwise identical");
}

/// The tiling callback matches upstream field-exact (unreachable in
/// practice — no `ALLOW_TILING` — but the values still mirror `:696-718`).
#[test]
fn tiling_matches_oracle_field_exact() {
    let module = lightamer_iop_geom::lookup_implemented("cacorrectrgb").expect("implemented");
    let image = ImageInfo::new(257, 131, ColorSpace::Rgb);
    for params in [
        case(1, 5.0, 0.5, 0, false),
        case(0, 1.0, 0.0, 1, false),
        case(2, 500.0, 4.0, 2, true),
        case(1, 50.0, 1.0, 0, true),
    ] {
        let mut state = PipeState::from_image(&image);
        let data = module
            .commit(&params.json, &image, &mut state, PipeKind::Full)
            .expect("commit");
        for scale in [1.0, 0.5] {
            let rin = Roi::new(0, 0, 257, 131, scale);
            let rout = Roi::new(0, 0, 257, 131, scale);
            let ours = module.tiling(&data, &rin, &rout);
            let expected = oracle::cacorrectrgb_tiling(
                &params.params,
                1.0,
                oracle::Roi {
                    x: rin.x,
                    y: rin.y,
                    width: rin.width,
                    height: rin.height,
                    scale: rin.scale,
                },
                oracle::Roi {
                    x: rout.x,
                    y: rout.y,
                    width: rout.width,
                    height: rout.height,
                    scale: rout.scale,
                },
            )
            .expect("oracle");
            assert_eq!(ours.factor.to_bits(), expected[0].to_bits(), "factor");
            assert_eq!(ours.maxbuf.to_bits(), expected[1].to_bits(), "maxbuf");
            assert_eq!(u64::from(expected[2] as u32), ours.overhead, "overhead");
            assert_eq!(expected[3] as u32, ours.overlap, "overlap");
            assert_eq!(expected[4] as u32, ours.align, "align");
        }
    }
    println!("tiling: 4 params x 2 scales field-exact");
}

/// Strided whole-frame planes render bitwise-identical pixels to tight
/// ones (the gather/scatter legs are exact copies, M4).
#[test]
fn strided_planes_match_tight_planes_bitwise() {
    let params = case(2, 20.0, 2.0, 2, true);
    let tight = synth_rgba(64, 48, (1.0, 0.0), Some(2));
    let expected = run_ours(&params.json, PipeKind::Full, &tight, 64, 48, 1.0);
    let module = lightamer_iop_geom::lookup_implemented("cacorrectrgb").expect("implemented");
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params.json, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    // One dead column of padding per row, poisoned so a stride mix-up
    // cannot hide.
    let stride = 64 * 4 + 4;
    let mut wide_in = vec![f32::from_bits(0xDEAD_BEEF); 48 * stride];
    let mut wide_out = vec![f32::from_bits(0xDEAD_BEEF); 48 * stride];
    for (row, chunk) in tight.as_chunks::<{ 64 * 4 }>().0.iter().enumerate() {
        wide_in[row * stride..row * stride + 64 * 4].copy_from_slice(chunk);
    }
    let input_plane = Plane::from_slice_channels(&wide_in, 64, 48, stride, 4).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut wide_out, 64, 48, stride, 4).expect("output plane");
    let mut state = PipeState::from_image(&image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 64, 48, 1.0),
            &mut state,
        )
        .expect("process");
    for (row, chunk) in expected.as_chunks::<{ 64 * 4 }>().0.iter().enumerate() {
        assert_eq!(
            &wide_out[row * stride..row * stride + 64 * 4],
            &chunk[..],
            "row {row} drifted"
        );
        assert_eq!(
            wide_out[row * stride + 64 * 4..(row + 1) * stride]
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            vec![0xDEAD_BEEF; 4],
            "row {row} padding touched"
        );
    }
    println!("strided: 64x48 padded planes bitwise vs tight");
}

/// Shared refusal harness: default commit over a 64x48 RGB frame plus
/// scratch planes. Each refusal leg below takes what it needs.
struct RefusalKit {
    module: lightamer_iop_traits::SharedModule,
    params: Map<String, Value>,
    image: ImageInfo,
    data: lightamer_iop_traits::CommitData,
    input: Vec<f32>,
    output: Vec<f32>,
}

fn refusal_kit() -> RefusalKit {
    let module = lightamer_iop_geom::lookup_implemented("cacorrectrgb").expect("implemented");
    let params = case(1, 5.0, 0.5, 0, false).json;
    let image = ImageInfo::new(64, 48, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    RefusalKit {
        module,
        params,
        image,
        data,
        input: vec![0.25f32; 64 * 48 * 4],
        output: vec![0.0f32; 64 * 48 * 4],
    }
}

/// Tiled calls and bad scales refuse typed (the whole-frame gate).
#[test]
fn tiled_calls_refuse_typed() {
    use lightamer_iop_traits::PipeError;
    let kit = refusal_kit();
    let mut output = kit.output;
    let mut run = |rin: Roi, rout: Roi| {
        let input_plane =
            Plane::from_slice_channels(&kit.input, 64, 48, 64 * 4, 4).expect("input plane");
        let mut output_plane =
            PlaneMut::from_slice_channels(&mut output, 64, 48, 64 * 4, 4).expect("output plane");
        let mut state = PipeState::from_image(&kit.image);
        kit.module.process(
            &kit.data,
            &input_plane,
            &mut output_plane,
            rin,
            rout,
            &mut state,
        )
    };
    // Tiled calls refuse.
    for (rin, rout, what) in [
        (
            Roi::new(8, 0, 56, 48, 1.0),
            Roi::new(8, 0, 56, 48, 1.0),
            "offset origin",
        ),
        (
            Roi::new(0, 0, 32, 48, 1.0),
            Roi::new(0, 0, 32, 48, 1.0),
            "narrow tile",
        ),
        (
            Roi::new(0, 0, 64, 48, 1.0),
            Roi::new(0, 0, 32, 48, 1.0),
            "short output",
        ),
    ] {
        assert!(
            matches!(run(rin, rout), Err(PipeError::RoiMismatch(_))),
            "{what} must refuse typed"
        );
    }
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            matches!(
                run(Roi::new(0, 0, 64, 48, scale), Roi::new(0, 0, 64, 48, scale)),
                Err(PipeError::RoiMismatch(_))
            ),
            "scale {scale} must refuse typed"
        );
    }
}

/// Wrong channels and sub-3 edges refuse typed.
#[test]
fn channels_and_edges_refuse_typed() {
    use lightamer_iop_traits::PipeError;
    let kit = refusal_kit();
    // One channel refuses typed (three cannot even build a plane: lanes
    // are 1 or 4 by construction).
    let mono_in = vec![0.25f32; 64 * 48];
    let mut mono_out = vec![0.0f32; 64 * 48];
    let mono_plane = Plane::from_slice_channels(&mono_in, 64, 48, 64, 1).expect("mono plane");
    let mut mono_plane_out =
        PlaneMut::from_slice_channels(&mut mono_out, 64, 48, 64, 1).expect("mono plane out");
    let mut state = PipeState::from_image(&kit.image);
    assert!(
        matches!(
            kit.module.process(
                &kit.data,
                &mono_plane,
                &mut mono_plane_out,
                Roi::new(0, 0, 64, 48, 1.0),
                Roi::new(0, 0, 64, 48, 1.0),
                &mut state,
            ),
            Err(PipeError::UnsupportedFormat(_))
        ),
        "mono input must refuse typed"
    );
    assert!(
        Plane::from_slice_channels(&kit.input, 64, 48, 64 * 3, 3).is_err(),
        "3 lanes cannot build a plane"
    );
    // Sub-3 edges refuse (the downsample would truncate to 0 wide).
    for (w, h) in [(2, 16), (16, 1)] {
        let tiny = ImageInfo::new(w, h, ColorSpace::Rgb);
        let mut tiny_state = PipeState::from_image(&tiny);
        let tiny_data = kit
            .module
            .commit(&kit.params, &tiny, &mut tiny_state, PipeKind::Full)
            .expect("tiny commits");
        let tiny_in = vec![0.25f32; w as usize * h as usize * 4];
        let mut tiny_out = vec![0.0f32; w as usize * h as usize * 4];
        let in_plane =
            Plane::from_slice_channels(&tiny_in, w, h, w as usize * 4, 4).expect("tiny in");
        let mut out_plane = PlaneMut::from_slice_channels(&mut tiny_out, w, h, w as usize * 4, 4)
            .expect("tiny out");
        let mut state = PipeState::from_image(&tiny);
        assert!(
            matches!(
                kit.module.process(
                    &tiny_data,
                    &in_plane,
                    &mut out_plane,
                    Roi::new(0, 0, w as i32, h as i32, 1.0),
                    Roi::new(0, 0, w as i32, h as i32, 1.0),
                    &mut state,
                ),
                Err(PipeError::RoiMismatch(_))
            ),
            "{w}x{h} must refuse typed"
        );
    }
}

/// Out-of-range and mistyped params refuse at commit.
#[test]
fn bad_params_refuse_typed() {
    use lightamer_iop_traits::PipeError;
    let kit = refusal_kit();
    // Out-of-range and mistyped params refuse at commit.
    let bad_params: Vec<Map<String, Value>> = [
        json!({"radius": {"type": "float", "value": 0.5}}),
        json!({"radius": {"type": "float", "value": 501.0}}),
        json!({"strength": {"type": "float", "value": -1.0}}),
        json!({"strength": {"type": "float", "value": 5.0}}),
        json!({"guide_channel": {"type": "enum", "value": "yellow"}}),
        json!({"mode": {"type": "enum", "value": "darken"}}),
        json!({"mode": {"type": "enum", "value": "DARKEN ONLY"}}),
        json!({"radius": {"type": "int", "value": 5}}),
        json!({"refine_manifolds": {"type": "float", "value": 1.0}}),
    ]
    .into_iter()
    .map(|v| v.as_object().cloned().expect("object"))
    .collect();
    for bad in &bad_params {
        let mut state = PipeState::from_image(&kit.image);
        assert!(
            matches!(
                kit.module
                    .commit(bad, &kit.image, &mut state, PipeKind::Full),
                Err(PipeError::InvalidParams(_))
            ),
            "bad params {bad:?} must refuse typed"
        );
    }
    // Null payloads refuse too (JSON numbers cannot spell NaN/inf, so a
    // non-number `value` is the closest unrepresentable shape).
    for key in ["radius", "strength"] {
        let mut bad = Map::new();
        bad.insert(key.to_owned(), json!({"type": "float", "value": null}));
        let mut state = PipeState::from_image(&kit.image);
        assert!(
            matches!(
                kit.module
                    .commit(&bad, &kit.image, &mut state, PipeKind::Full),
                Err(PipeError::InvalidParams(_))
            ),
            "{key}=null must refuse typed"
        );
    }
}

/// A foreign commit refuses at process.
#[test]
fn foreign_commit_refuses_typed() {
    use lightamer_iop_traits::PipeError;
    let kit = refusal_kit();
    let mut output = kit.output;
    // A foreign commit refuses at process.
    let sibling = lightamer_iop_geom::lookup_implemented("cacorrect").expect("sibling");
    let mut sibling_state = PipeState::from_image(&kit.image);
    let foreign = sibling
        .commit(&Map::new(), &kit.image, &mut sibling_state, PipeKind::Full)
        .expect("sibling commits");
    let input_plane =
        Plane::from_slice_channels(&kit.input, 64, 48, 64 * 4, 4).expect("input plane");
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, 64, 48, 64 * 4, 4).expect("output plane");
    let mut state = PipeState::from_image(&kit.image);
    assert!(
        matches!(
            kit.module.process(
                &foreign,
                &input_plane,
                &mut output_plane,
                Roi::new(0, 0, 64, 48, 1.0),
                Roi::new(0, 0, 64, 48, 1.0),
                &mut state,
            ),
            Err(PipeError::Backend(_))
        ),
        "foreign commit must refuse typed"
    );
    println!("foreign commit refuses typed");
}
