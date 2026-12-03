// SPDX-License-Identifier: GPL-3.0-or-later
//! Cacorrectrgb timing and memory probes (ignored by default): the full A7R5
//! frame (61 MP) through the real RAW-head chain to demosaic, then this
//! module at default params, at `radius = 50`, with `refine_manifolds` on,
//! and single-threaded, so the report can read wall time against the 300 ms
//! plan gate and `/usr/bin/time -l` can read peak RSS.
//!
//! Peak estimate at 61 MP (9568x6376 = 61.01 Mpx), decimal GB, by upstream
//! allocation order: input 0.98 + output 0.98 + full-res 6-lane manifolds
//! (1.46) + artifact pair 1.95 + artifact gaussian scratch 0.98 +
//! downsampled input 0.11 + downsampled manifolds 0.16 + five manifold bufs
//! at 0.11 each (0.54; the downsampled plane is 3189x2125) + manifold
//! gaussian scratch 0.11. The peak live set is the artifact pass (~6.4 GB:
//! output + manifolds + pair + scratch, input held by the caller); the
//! measured whole-run 7.8 GB adds decode/chain setup residue. The
//! half-frame probe (4752x3210 ~= 15 MP) peaks near 1.7 GB.
//!
//! Memory rule (this 16 GB machine has watchdog-restarted on exhaustion):
//! run the 61 MP probe only with System-wide memory free >= 55% and swap
//! used < 8.5 GB (`memory_pressure | tail -n 1`, `sysctl vm.swapusage`);
//! otherwise run the half-frame probe and report 61 MP unmeasured. Never
//! loop-retry, never kill anything to make room.
//!
//! Run alone and serially on a quiet machine:
//! `/usr/bin/time -l cargo test --release -p lightamer-iop-geom --test
//! cacorrectrgb_mem -- --exact <name> --ignored --nocapture`.
#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
#![allow(clippy::cast_sign_loss)]
// Downsampled extents truncate a positive float ratio, mirroring the C
// `size_t` conversion exactly; the value cannot be negative.
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, Roi,
    SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{RawSample, skip};
use serde_json::{Map, Value, json};
use std::time::Instant;

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";

/// Dcraw color number of one Bayer cell (R=0, G=1, B=2).
fn bayer_number(cell: CfaColor) -> Option<u32> {
    match cell {
        CfaColor::Red => Some(0),
        CfaColor::Green => Some(1),
        CfaColor::Blue => Some(2),
        _ => None,
    }
}

/// Encodes four Bayer cells as a dcraw filter word (2x2 block repeated).
fn bayer_filters(cells: [CfaColor; 4]) -> u32 {
    let number = |index: usize| bayer_number(cells[index]).expect("RGB Bayer cell");
    let low = number(0) | number(1) << 2 | number(2) << 4 | number(3) << 6;
    low | low << 8 | low << 16 | low << 24
}

/// Maps decoded facts to oracle demosaic-plus-temperature facts (Bayer only).
fn facts_for_oracle(image: &ImageInfo) -> oracle::DemoTempFacts {
    let raw = image.raw.expect("mosaic facts");
    let black = [
        u16::try_from(raw.black[0]).expect("black fits u16"),
        u16::try_from(raw.black[1]).expect("black fits u16"),
        u16::try_from(raw.black[2]).expect("black fits u16"),
        u16::try_from(raw.black[3]).expect("black fits u16"),
    ];
    let cells = match raw.cfa {
        CfaPattern::Bayer(cells) => Some(cells),
        CfaPattern::XTrans(_) | CfaPattern::None => None,
    }
    .expect("probe runs Bayer only");
    oracle::DemoTempFacts {
        base: oracle::Facts {
            width: i32::try_from(image.width).expect("width fits"),
            height: i32::try_from(image.height).expect("height fits"),
            p_width: raw.p_width,
            p_height: raw.p_height,
            crop: [raw.crop_x, raw.crop_y, 0, 0],
            black,
            white: raw.white,
            filters: bayer_filters(cells),
            xtrans: [0; 36],
            flags: oracle::DT_IMAGE_RAW,
            buf_channels: 1,
            buf_datatype: oracle::BufferType::Uint16,
            id: 1,
        },
        wb: raw.wb,
        xyz_to_cam: raw.xyz_to_cam_d65,
        iso: raw.iso,
    }
}

/// Rect-sized facts over a real capture: same levels and CFA, frame box
/// shrunk to the region with zero loader crop (each region compares as its
/// own image).
fn region_image(full: &ImageInfo, width: u32, height: u32) -> ImageInfo {
    let mut raw = full.raw.expect("mosaic facts");
    raw.crop_x = 0;
    raw.crop_y = 0;
    raw.p_width = i32::try_from(width).expect("width fits");
    raw.p_height = i32::try_from(height).expect("height fits");
    ImageInfo::new(width, height, full.input_space).with_raw(raw)
}

/// Renders one region through the verbatim 5-module RAW-head chain
/// (rawprepare -> temperature (as-shot) -> highlights (clip) -> hotpixels
/// -> demosaic (RCD)) into the 4-channel input this probe times. The chain
/// runs once per probe; its cost is setup, not the measurement.
fn chain_input(
    sample: &RawSample,
    full: &ImageInfo,
    width: u32,
    height: u32,
    ox: u32,
    oy: u32,
) -> Option<Vec<f32>> {
    let image = region_image(full, width, height);
    let facts = facts_for_oracle(&image);
    let extent = FrameExtent::new(
        i32::try_from(ox).expect("ox fits"),
        i32::try_from(oy).expect("oy fits"),
        width,
        height,
    );
    let (frame, _) = sample.region(extent)?;
    let tile = frame.as_slice().to_vec();
    let w = i32::try_from(width).expect("width fits");
    let h = i32::try_from(height).expect("height fits");
    // Fixed user multipliers (preset 2): the probe input needs realistic
    // demosaic output, not true as-shot white balance, and the as-shot
    // coefficients live in a same-layer crate this test may not import.
    let (output, _, _) = oracle::run_rawprepare_temperature_highlights_hotpixels_demosaic(
        &facts,
        &oracle::rawprepare_defaults(&facts.base).expect("oracle defaults"),
        &oracle::TempParams {
            red: 2.0,
            green: 1.0,
            blue: 1.5,
            various: 1.0,
            preset: 2,
            late_correction: false,
        },
        &oracle::HlParams {
            mode: 0,
            strength: 0.0,
            clip: 1.0,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        },
        &oracle::HotParams {
            strength: 0.25,
            threshold: 0.05,
            markfixed: false,
            permissive: false,
        },
        &oracle::DemoParams::defaults(),
        oracle::PipeType::Full,
        oracle::TileInput::F32(&tile),
        oracle::Roi {
            x: 0,
            y: 0,
            width: w,
            height: h,
            scale: 1.0,
        },
    )
    .expect("oracle chain runs");
    Some(output)
}

fn params_for(
    guide: &str,
    radius: f32,
    strength: f32,
    mode: &str,
    refine: bool,
) -> Map<String, Value> {
    json!({
        "guide_channel": {"type": "enum", "value": guide},
        "radius": {"type": "float", "value": radius},
        "strength": {"type": "float", "value": strength},
        "mode": {"type": "enum", "value": mode},
        "refine_manifolds": {"type": "bool", "value": refine},
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

fn run_once(
    module: &SharedModule,
    params: &Map<String, Value>,
    input: &[f32],
    width: u32,
    height: u32,
) -> Vec<f32> {
    let image = ImageInfo::new(width, height, ColorSpace::Rgb);
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let rin = Roi::new(
        0,
        0,
        i32::try_from(width).expect("width fits"),
        i32::try_from(height).expect("height fits"),
        1.0,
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

fn report(output: &[f32], pixels: u64, walls: &[std::time::Duration], threads: usize, label: &str) {
    let mut acc = 0.0f64;
    for v in output.iter().step_by(10007) {
        acc += f64::from(*v);
    }
    let mut ms: Vec<f64> = walls.iter().map(|w| w.as_secs_f64() * 1000.0).collect();
    ms.sort_by(f64::total_cmp);
    let min = ms.first().copied().unwrap_or(f64::NAN);
    let median = ms.get(ms.len() / 2).copied().unwrap_or(f64::NAN);
    let mp = pixels as f64 / 1_000_000.0;
    eprintln!(
        "{label}: min={min:.1}ms median={median:.1}ms pixels={pixels} ({mp:.2} MP) threads={threads} checksum={acc:.6e}"
    );
}

fn timed_runs(
    module: &SharedModule,
    params: &Map<String, Value>,
    input: &[f32],
    width: u32,
    height: u32,
    repeats: usize,
) -> (Vec<f32>, Vec<std::time::Duration>) {
    let _ = run_once(module, params, input, width, height);
    let mut walls = Vec::with_capacity(repeats);
    let mut output = Vec::new();
    for _ in 0..repeats {
        let start = Instant::now();
        output = run_once(module, params, input, width, height);
        walls.push(start.elapsed());
    }
    (output, walls)
}

fn probe_at(width: u32, height: u32, ox: u32, oy: u32, tag: &str) {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(full) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let setup_started = Instant::now();
    let Some(input) = chain_input(&sample, &full, width, height, ox, oy) else {
        skip!(Corpus, "no chain input for {SAMPLE} {width}x{height}");
        return;
    };
    eprintln!(
        "{tag}: chain setup {:.1}s, input {} floats",
        setup_started.elapsed().as_secs_f64(),
        input.len()
    );
    assert_eq!(input.len(), width as usize * height as usize * 4);
    let module = lightamer_iop_geom::lookup_implemented("cacorrectrgb").expect("implemented");
    let pixels = u64::from(width) * u64::from(height);
    let threads = rayon::current_num_threads();
    for (params, label) in [
        (params_for("green", 5.0, 0.5, "standard", false), "default"),
        (
            params_for("green", 50.0, 0.5, "standard", false),
            "radius50",
        ),
        (params_for("green", 5.0, 0.5, "standard", true), "refine"),
    ] {
        let (output, walls) = timed_runs(&module, &params, &input, width, height, 5);
        report(&output, pixels, &walls, threads, &format!("{tag} {label}"));
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .expect("pool");
    let params = params_for("green", 5.0, 0.5, "standard", false);
    let (output, walls) = pool.install(|| timed_runs(&module, &params, &input, width, height, 5));
    report(&output, pixels, &walls, 1, &format!("{tag} default-single"));
    sections(&input, width, height, tag);
}

/// Times `work` three times, printing the best.
fn best_of_3(label: &str, tag: &str, mut work: impl FnMut()) {
    let mut best = f64::INFINITY;
    for _ in 0..3 {
        let start = Instant::now();
        work();
        best = best.min(start.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!("{tag} section {label}: best-of-3 {best:.1}ms");
}

/// Section estimates at default params: the separable components (both
/// resamples, the downsampled blurs, the full-frame artifact blur) timed
/// directly through the public raster APIs with the exact shapes the
/// module calls; the per-pixel passes (manifold build/normalize,
/// correction, artifact blend, packing) are the residual against the
/// default median above. 3 reps each, no warmup games.
fn sections(input: &[f32], width: u32, height: u32, tag: &str) {
    use lightamer_raster::gaussian::{GaussianBlur, GaussianOrder};
    use lightamer_raster::interpolation::interpolate_bilinear;
    let sigma = 5.0f32;
    let downsize = 3.0f32.min(sigma);
    let ds_w = (width as f32 / downsize) as usize;
    let ds_h = (height as f32 / downsize) as usize;
    let ds = (
        u32::try_from(ds_w).expect("ds width fits"),
        u32::try_from(ds_h).expect("ds height fits"),
    );
    let mut ds_in = vec![0.0f32; ds_w * ds_h * 4];
    best_of_3("downsample-bilinear-4ch", tag, || {
        interpolate_bilinear(input, width, height, &mut ds_in, ds.0, ds.1, 4).expect("down");
    });
    let max = [f32::MAX; 4];
    let min = [-f32::MAX, -f32::MAX, -f32::MAX, 0.0];
    let mut tmp = vec![0.0f32; ds_w * ds_h * 4];
    best_of_3("ds-blur-x3", tag, || {
        let mut blur = GaussianBlur::new(
            ds.0,
            ds.1,
            4,
            &max,
            &min,
            sigma / downsize,
            GaussianOrder::Zero,
        )
        .expect("ds blur");
        for _ in 0..3 {
            blur.blur_4c(&ds_in, &mut tmp).expect("blur");
        }
    });
    let mut ds_man = vec![0.0f32; ds_w * ds_h * 6];
    let mut manifolds = vec![0.0f32; width as usize * height as usize * 6];
    best_of_3("upscale-bilinear-6ch", tag, || {
        interpolate_bilinear(&ds_man, ds.0, ds.1, &mut manifolds, width, height, 6).expect("up");
    });
    let mut packed = vec![0.0f32; width as usize * height as usize * 4];
    let mut blurred = vec![0.0f32; width as usize * height as usize * 4];
    best_of_3("full-blur-artifacts", tag, || {
        let mut blur = GaussianBlur::new(
            width,
            height,
            4,
            &[f32::MAX; 4],
            &[0.0; 4],
            sigma,
            GaussianOrder::Zero,
        )
        .expect("full blur");
        blur.blur_4c(&packed, &mut blurred).expect("blur");
    });
    let _ = (&mut ds_man, &mut manifolds, &mut packed);
}

#[test]
#[ignore = "61 MP serial timing probe; run alone with --release"]
fn cacorrectrgb_full_frame_probe() {
    // Full-frame dims come from the decode, never hardcoded (the cropped
    // frame is 9568x6376 here; a hardcoded guess skipped the probe once).
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let (width, height) = sample.size();
    drop(sample);
    probe_at(width, height, 0, 0, "full-frame");
}

#[test]
#[ignore = "15 MP fallback timing probe; run alone with --release"]
fn cacorrectrgb_half_frame_probe() {
    probe_at(4752, 3210, 0, 0, "half-frame");
}
