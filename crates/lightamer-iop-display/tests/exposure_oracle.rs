// SPDX-License-Identifier: GPL-3.0-or-later
//! `exposure` against the verbatim upstream oracle: manual mode over
//! exposure/black grids (bitwise), both compensation switches over EXIF
//! shapes (bitwise), deflicker over synthetic + DNG + 61 MP ARW mosaics
//! (bins, correction path, pixels bitwise), per-image defaults (bitwise),
//! and the non-RAW / non-u16 deflicker-off legs.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only: widths and offsets are small and exact.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, EXPOSURE_BIAS_UNSET, ExifFacts, ExifStr, ImageInfo,
    LinearPass, PipeKind, PipeState, Plane, PlaneMut, RawFacts, Roi, SensorLevels, SharedModule,
};
use lightamer_oracle as oracle;
use serde_json::{Map, Value, json};

fn lookup() -> SharedModule {
    lightamer_iop_display::lookup_implemented("exposure").expect("exposure implemented")
        as SharedModule
}

fn params(
    mode: &str,
    black: f32,
    exposure: f32,
    percentile: f32,
    target: f32,
    comp_bias: bool,
    comp_hilite: bool,
) -> Map<String, Value> {
    json!({
        "mode": {"type": "enum", "value": mode},
        "black": {"type": "float", "value": black},
        "exposure": {"type": "float", "value": exposure},
        "deflicker_percentile": {"type": "float", "value": percentile},
        "deflicker_target_level": {"type": "float", "value": target},
        "compensate_exposure_bias": {"type": "bool", "value": comp_bias},
        "compensate_hilite_pres": {"type": "bool", "value": comp_hilite},
    })
    .as_object()
    .expect("object")
    .clone()
}

/// Deterministic RGBA tile: ramps, exact 0/1 anchors, out-of-range values,
/// NaN/Inf probes.
fn tile(width: u32, height: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / width as f32;
            let fy = y as f32 / height as f32;
            let mut px = [
                fx * 1.5 - 0.25,
                fy * fy * 2.0 - 0.5,
                (fx * fy * 7.0).fract() - 0.125,
                if (x + y) % 2 == 0 { 1.0 } else { 0.35 },
            ];
            if x == 0 && y == 0 {
                px = [0.0, 0.0, 0.0, 1.0];
            }
            if x == 1 && y == 0 {
                px = [1.0, 1.0, 1.0, 1.0];
            }
            if x == 2 && y == 0 {
                px[0] = f32::NAN;
            }
            if x == 3 && y == 0 {
                px[1] = f32::INFINITY;
            }
            if x == 4 && y == 0 {
                px[2] = f32::NEG_INFINITY;
            }
            out.extend_from_slice(&px);
        }
    }
    out
}

fn raw_facts(monochrome: bool, hdr: bool) -> RawFacts {
    RawFacts {
        black: [256, 256, 256, 256],
        white: 16383,
        wb: [1.0; 4],
        xyz_to_cam_d65: None,
        cam_to_xyz_d65: None,
        cfa: CfaPattern::Bayer([
            CfaColor::Red,
            CfaColor::Green,
            CfaColor::Green,
            CfaColor::Blue,
        ]),
        crop_x: 0,
        crop_y: 0,
        p_width: 64,
        p_height: 64,
        uncropped_width: 64,
        uncropped_height: 64,
        linear_response_limit: 1.0,
        iso: 100.0,
        hdr,
        four_bayer: false,
        s_raw: false,
        monochrome,
        monochrome_bayer: false,
        load_ok: true,
        camera_missing_sample: false,
    }
}

fn exif_facts(bias: f32, hilite: f32, baseline: f32) -> ExifFacts {
    ExifFacts {
        maker: ExifStr::empty(),
        model: ExifStr::empty(),
        lens: ExifStr::empty(),
        focal_length: 0.0,
        aperture: 0.0,
        focus_distance: 0.0,
        crop: 1.0,
        baseline_exposure: baseline,
        exposure_bias: bias,
        highlight_preservation: hilite,
        orientation: -1,
    }
}

/// Rawprepare's level publication, mirrored for the gates (integer mean
/// black + the at-or-below-black white fallback): both sides read the
/// same pair, so the formula itself is rawprepare's gate business.
fn levels_from_facts(raw: &RawFacts) -> (u16, u16) {
    let blacks: Vec<u16> = raw
        .black
        .iter()
        .map(|&b| u16::try_from(b).expect("black fits u16"))
        .collect();
    let white = u16::try_from(raw.white).expect("white fits u16");
    let max_black = blacks.iter().copied().max().expect("four blacks");
    let white = if white <= max_black { u16::MAX } else { white };
    let sum: u32 = blacks.iter().map(|&b| u32::from(b)).sum();
    (((sum + 2) / 4) as u16, white)
}

#[allow(clippy::too_many_arguments)]
fn oracle_facts(
    width: i32,
    height: i32,
    crop: [i32; 4],
    flags: i32,
    exif: &ExifFacts,
    levels: (u16, u16),
    buf_channels: i32,
    buf_datatype: oracle::BufferType,
) -> oracle::ExposureFacts {
    oracle::ExposureFacts {
        width,
        height,
        crop,
        flags,
        exif_bias: exif.exposure_bias,
        exif_hilite: exif.highlight_preservation,
        baseline: exif.baseline_exposure,
        raw_black: levels.0,
        raw_white: levels.1,
        scene_referred: true,
        first_instance: true,
        multi_priority: 0,
        buf_channels,
        buf_datatype,
    }
}

fn oracle_params(
    mode: i32,
    black: f32,
    exposure: f32,
    percentile: f32,
    target: f32,
    comp_bias: bool,
    comp_hilite: bool,
) -> oracle::ExposureParams {
    oracle::ExposureParams {
        mode,
        black,
        exposure,
        percentile,
        target,
        comp_bias,
        comp_hilite,
    }
}

struct OursOut {
    pixels: Vec<f32>,
    linear: LinearPass,
    pmax: [f32; 4],
}

/// Ours, mirroring the pipeline: commit, then the stats hook over the
/// chain-input plane (called for every `WholeImage` node, both modes),
/// then the tile process.
#[allow(clippy::too_many_arguments)]
fn run_ours(
    ours: &Map<String, Value>,
    image: &ImageInfo,
    sensor: Option<SensorLevels>,
    stats_samples: &[f32],
    stats_dims: (u32, u32, usize, u32),
    tile_pixels: &[f32],
    width: u32,
    height: u32,
) -> OursOut {
    let module = lookup();
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(ours, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let linear = commit_state.linear_pass;
    let mut state = PipeState::from_image(image);
    state.sensor_levels = sensor;
    let (sw, sh, sstride, sch) = stats_dims;
    let full = Plane::from_slice_channels(stats_samples, sw, sh, sstride, sch).expect("stats");
    module
        .prepare_full_stats(&data, &full, image, &state)
        .expect("prepare");
    let roi = Roi::new(0, 0, width as i32, height as i32, 1.0);
    let tile_stride = width as usize * 4;
    let mut output = vec![0.0f32; tile_stride * height as usize];
    let plane = Plane::from_slice(tile_pixels, width, height, tile_stride).expect("in");
    let mut out_plane = PlaneMut::from_slice(&mut output, width, height, tile_stride).expect("out");
    module
        .process(&data, &plane, &mut out_plane, roi, roi, &mut state)
        .expect("process");
    OursOut {
        pixels: output,
        linear,
        pmax: state.processed_maximum,
    }
}

fn check_bitwise(name: &str, ours: &[f32], expected: &[f32]) {
    assert_eq!(ours.len(), expected.len(), "{name}: length");
    let mut worst = 0u32;
    for (i, (a, b)) in ours.iter().zip(expected.iter()).enumerate() {
        let (x, y) = (a.to_bits(), b.to_bits());
        if x != y {
            // NaN payloads: both NaN counts as equal (C and Rust write
            // different quiet-NaN payloads through different paths).
            if a.is_nan() && b.is_nan() {
                continue;
            }
            let ulps = x.abs_diff(y);
            worst = worst.max(ulps);
            if worst == ulps {
                println!("{name}: first diff at {i}: ours {a} ({x:#x}) oracle {b} ({y:#x})");
            }
        }
    }
    println!("{name}: worst {worst} ulps");
    assert_eq!(worst, 0, "{name}: not bitwise");
}

fn check_linear(name: &str, ours: &LinearPass, valid: bool, offset: f32, scale: f32, comp: f32) {
    assert_eq!(ours.valid, valid, "{name}: linear valid");
    assert_eq!(
        ours.offset.to_bits(),
        offset.to_bits(),
        "{name}: linear offset"
    );
    assert_eq!(
        ours.scale.to_bits(),
        scale.to_bits(),
        "{name}: linear scale"
    );
    assert_eq!(
        ours.compensation.to_bits(),
        comp.to_bits(),
        "{name}: linear comp"
    );
}

fn check_pmax(name: &str, ours: &[f32; 4], expected: &[f32; 4]) {
    for (lane, (&a, &b)) in ours.iter().zip(expected.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "{name}: pmax lane {lane}");
    }
}

fn check_bins(name: &str, ours: &[u32], expected: &[u32]) {
    assert_eq!(ours.len(), expected.len(), "{name}: bin count");
    for (i, (&a, &b)) in ours.iter().zip(expected.iter()).enumerate() {
        assert_eq!(a, b, "{name}: bin {i}");
    }
}

/// Manual mode over an exposure/black/compensation grid: pixels, linear
/// record, and processed maxima, all bitwise.
#[test]
fn manual_matches_oracle_bitwise() {
    let raw = raw_facts(false, false);
    let levels = levels_from_facts(&raw);
    let sensor = Some(SensorLevels {
        black: levels.0,
        white: levels.1,
    });
    // (exposure, black, bias switch, hilite switch, bias, hilite, baseline)
    let cases = [
        (
            0.0f32,
            0.0f32,
            false,
            false,
            EXPOSURE_BIAS_UNSET,
            0.0f32,
            0.0f32,
        ),
        (1.5, -0.25, true, true, 1.0 / 3.0, 2.0, 0.0),
        (-2.0, 0.0, true, false, -8.0, 0.0, 0.0),
        (0.0, 1.5, false, false, 0.0, 0.0, 0.0),
        (0.0, 40.0, true, false, 8.0, 0.0, 0.0),
        (1.0, 0.0, false, true, 0.0, 9.0, 0.0),
        (1.0, 0.0, false, true, 0.0, -3.0, 0.0),
        (0.7, -0.000244140625, true, true, 1.0 / 3.0, 1.5, 0.5),
    ];
    for (case, &(exposure, black, cb, ch, bias, hilite, baseline)) in cases.iter().enumerate() {
        let name = format!("manual{case}");
        let exif = exif_facts(bias, hilite, baseline);
        let image = ImageInfo::new(4, 4, ColorSpace::Raw)
            .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
            .with_raw(raw)
            .with_exif(exif);
        let mosaic = vec![1000.0f32; 16];
        let tile_pixels = tile(8, 8);
        let ours = run_ours(
            &params("manual", black, exposure, 50.0, -4.0, cb, ch),
            &image,
            sensor,
            &mosaic,
            (4, 4, 4, 1),
            &tile_pixels,
            8,
            8,
        );
        let raw_u16 = vec![1000u16; 16];
        let expected = oracle::run_exposure(
            &oracle_params(oracle::EXPOSURE_MANUAL, black, exposure, 50.0, -4.0, cb, ch),
            &oracle_facts(
                4,
                4,
                [0, 0, 0, 0],
                oracle::DT_IMAGE_RAW as i32,
                &exif,
                levels,
                1,
                oracle::BufferType::Uint16,
            ),
            &raw_u16,
            &tile_pixels,
            8,
            8,
            false,
        )
        .expect("oracle run");
        check_bitwise(&name, &ours.pixels, &expected.pixels);
        check_linear(
            &name,
            &ours.linear,
            expected.valid,
            expected.offset,
            expected.lscale,
            expected.comp,
        );
        check_pmax(&name, &ours.pmax, &expected.pmax);
    }
}

/// Manual mode on a raster capture: EXIF compensation still applies, the
/// stats hook sees the RGBA plane and stands down.
#[test]
fn manual_raster_matches_oracle_bitwise() {
    let exif = exif_facts(2.0, 1.0, 0.0);
    let image = ImageInfo::new(8, 8, ColorSpace::Rgb).with_exif(exif);
    let tile_pixels = tile(8, 8);
    let ours = run_ours(
        &params("manual", 0.0, 0.5, 50.0, -4.0, true, true),
        &image,
        None,
        &tile_pixels,
        (8, 8, 32, 4),
        &tile_pixels,
        8,
        8,
    );
    let raw_u16 = vec![0u16; 64];
    let expected = oracle::run_exposure(
        &oracle_params(oracle::EXPOSURE_MANUAL, 0.0, 0.5, 50.0, -4.0, true, true),
        &oracle_facts(
            8,
            8,
            [0, 0, 0, 0],
            0,
            &exif,
            (0, 0),
            4,
            oracle::BufferType::Float,
        ),
        &raw_u16,
        &tile_pixels,
        8,
        8,
        false,
    )
    .expect("oracle run");
    check_bitwise("manual-raster", &ours.pixels, &expected.pixels);
    check_linear(
        "manual-raster",
        &ours.linear,
        expected.valid,
        expected.offset,
        expected.lscale,
        expected.comp,
    );
    check_pmax("manual-raster", &ours.pmax, &expected.pmax);
}

/// Synthetic deflicker: bins, pixel count, pixels, and the invalid linear
/// record, all bitwise; nonzero EXIF proves the mode ignores compensation.
#[test]
fn deflicker_synthetic_matches_oracle_bitwise() {
    let raw = raw_facts(false, false);
    let levels = levels_from_facts(&raw);
    let sensor = Some(SensorLevels {
        black: levels.0,
        white: levels.1,
    });
    let mut mosaic_u16 = Vec::with_capacity(256);
    for i in 0..256u32 {
        mosaic_u16.push((i.wrapping_mul(257) % 65536) as u16);
    }
    mosaic_u16[0] = 0;
    mosaic_u16[1] = 65535;
    mosaic_u16[2] = 255;
    mosaic_u16[3] = 256;
    mosaic_u16[4] = 16383;
    mosaic_u16[5] = 16384;
    let mosaic: Vec<f32> = mosaic_u16.iter().map(|&v| f32::from(v)).collect();
    // nonzero bias/hilite with both switches on: deflicker ignores them.
    let exif = exif_facts(2.0, 1.5, 0.0);
    let image = ImageInfo::new(16, 16, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(raw)
        .with_exif(exif);
    for (case, &(percentile, target)) in [(50.0f32, -4.0f32), (0.0, 0.0), (100.0, -4.0)]
        .iter()
        .enumerate()
    {
        let name = format!("deflicker-synth{case}");
        let tile_pixels = tile(8, 8);
        let ours = run_ours(
            &params("automatic", 0.0, 0.0, percentile, target, true, true),
            &image,
            sensor,
            &mosaic,
            (16, 16, 16, 1),
            &tile_pixels,
            8,
            8,
        );
        let expected = oracle::run_exposure(
            &oracle_params(
                oracle::EXPOSURE_DEFLICKER,
                0.0,
                0.0,
                percentile,
                target,
                true,
                true,
            ),
            &oracle_facts(
                16,
                16,
                [0, 0, 0, 0],
                oracle::DT_IMAGE_RAW as i32,
                &exif,
                levels,
                1,
                oracle::BufferType::Uint16,
            ),
            &mosaic_u16,
            &tile_pixels,
            8,
            8,
            true,
        )
        .expect("oracle run");
        let bins = expected.bins.expect("bins");
        let ours_bins = lightamer_raster::histogram::histogram_raw(&mosaic).expect("histogram");
        check_bins(&name, &ours_bins.bins, &bins);
        assert_eq!(ours_bins.pixels, expected.pixels_sampled, "{name}: pixels");
        assert_eq!(expected.pixels_sampled, 256, "{name}: area");
        check_bitwise(&name, &ours.pixels, &expected.pixels);
        assert!(!ours.linear.valid, "{name}: linear invalid");
        assert!(!expected.valid, "{name}: oracle linear invalid");
        check_pmax(&name, &ours.pmax, &expected.pmax);
    }
}

/// Crop mapping: the C side bins a crop rectangle of an uncropped buffer,
/// ours bins the same pixels as a pre-cropped plane.
#[test]
fn deflicker_crop_rectangle_matches_oracle_bitwise() {
    let raw = raw_facts(false, false);
    let levels = levels_from_facts(&raw);
    let sensor = Some(SensorLevels {
        black: levels.0,
        white: levels.1,
    });
    let (w, h) = (20u32, 12u32);
    let uncropped: Vec<u16> = (0..w * h)
        .map(|i| (i.wrapping_mul(997) % 65536) as u16)
        .collect();
    let (cx, cy, cr, cb) = (2u32, 1u32, 3u32, 2u32);
    let (cw, ch) = (w - cx - cr, h - cy - cb);
    let mut cropped = Vec::with_capacity((cw * ch) as usize);
    for y in cy..h - cb {
        for x in cx..w - cr {
            cropped.push(uncropped[(y * w + x) as usize]);
        }
    }
    let cropped_f32: Vec<f32> = cropped.iter().map(|&v| f32::from(v)).collect();
    let exif = exif_facts(0.0, 0.0, 0.0);
    let image = ImageInfo::new(cw, ch, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(raw)
        .with_exif(exif);
    let tile_pixels = tile(8, 8);
    let ours = run_ours(
        &params("automatic", 0.0, 0.0, 50.0, -4.0, false, true),
        &image,
        sensor,
        &cropped_f32,
        (cw, ch, cw as usize, 1),
        &tile_pixels,
        8,
        8,
    );
    let expected = oracle::run_exposure(
        &oracle_params(
            oracle::EXPOSURE_DEFLICKER,
            0.0,
            0.0,
            50.0,
            -4.0,
            false,
            true,
        ),
        &oracle_facts(
            w as i32,
            h as i32,
            [cx as i32, cy as i32, cr as i32, cb as i32],
            oracle::DT_IMAGE_RAW as i32,
            &exif,
            levels,
            1,
            oracle::BufferType::Uint16,
        ),
        &uncropped,
        &tile_pixels,
        8,
        8,
        true,
    )
    .expect("oracle run");
    let bins = expected.bins.expect("bins");
    let ours_bins = lightamer_raster::histogram::histogram_raw(&cropped_f32).expect("histogram");
    check_bins("deflicker-crop", &ours_bins.bins, &bins);
    assert_eq!(ours_bins.pixels, cw * ch, "deflicker-crop: pixels");
    assert_eq!(
        expected.pixels_sampled,
        cw * ch,
        "deflicker-crop: oracle pixels"
    );
    check_bitwise("deflicker-crop", &ours.pixels, &expected.pixels);
    check_pmax("deflicker-crop", &ours.pmax, &expected.pmax);
}

/// Deflicker stays off without a 16-bit mono chain input: non-RAW flags,
/// float (HDR) buffers, and RAW-with-RGBA-input (preview-raster reuse, an
/// impossible chain shape) all render the manual total, with an invalid
/// linear record (mode-based, like upstream).
#[test]
#[allow(clippy::too_many_lines)]
fn deflicker_off_legs_match_oracle_bitwise() {
    let tile_pixels = tile(8, 8);
    // Non-RAW capture.
    let exif = exif_facts(1.0, 0.0, 0.0);
    let raster = ImageInfo::new(8, 8, ColorSpace::Rgb).with_exif(exif);
    let ours = run_ours(
        &params("automatic", 0.0, 1.0, 50.0, -4.0, true, true),
        &raster,
        None,
        &tile_pixels,
        (8, 8, 32, 4),
        &tile_pixels,
        8,
        8,
    );
    let raw_u16 = vec![0u16; 64];
    let expected = oracle::run_exposure(
        &oracle_params(oracle::EXPOSURE_DEFLICKER, 0.0, 1.0, 50.0, -4.0, true, true),
        &oracle_facts(
            8,
            8,
            [0, 0, 0, 0],
            0,
            &exif,
            (0, 0),
            4,
            oracle::BufferType::Float,
        ),
        &raw_u16,
        &tile_pixels,
        8,
        8,
        true,
    )
    .expect("oracle run");
    check_bitwise("deflicker-off-raster", &ours.pixels, &expected.pixels);
    assert!(!ours.linear.valid, "deflicker-off-raster: linear invalid");
    assert!(
        !expected.valid,
        "deflicker-off-raster: oracle linear invalid"
    );
    assert_eq!(
        expected.pixels_sampled, 0,
        "deflicker-off-raster: no histogram"
    );
    check_pmax("deflicker-off-raster", &ours.pmax, &expected.pmax);
    // HDR float mosaic: RAW facts with the float flag.
    let hdr = raw_facts(false, true);
    let hdr_levels = levels_from_facts(&hdr);
    let hdr_image = ImageInfo::new(4, 4, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(hdr)
        .with_exif(exif);
    let mosaic = vec![0.5f32; 16];
    let ours = run_ours(
        &params("automatic", 0.0, 1.0, 50.0, -4.0, true, true),
        &hdr_image,
        Some(SensorLevels {
            black: hdr_levels.0,
            white: hdr_levels.1,
        }),
        &mosaic,
        (4, 4, 4, 1),
        &tile_pixels,
        8,
        8,
    );
    let expected = oracle::run_exposure(
        &oracle_params(oracle::EXPOSURE_DEFLICKER, 0.0, 1.0, 50.0, -4.0, true, true),
        &oracle_facts(
            4,
            4,
            [0, 0, 0, 0],
            oracle::DT_IMAGE_RAW as i32,
            &exif,
            hdr_levels,
            1,
            oracle::BufferType::Float,
        ),
        &[0u16; 16],
        &tile_pixels,
        8,
        8,
        true,
    )
    .expect("oracle run");
    check_bitwise("deflicker-off-hdr", &ours.pixels, &expected.pixels);
    assert!(!ours.linear.valid, "deflicker-off-hdr: linear invalid");
    assert!(!expected.valid, "deflicker-off-hdr: oracle linear invalid");
    assert_eq!(
        expected.pixels_sampled, 0,
        "deflicker-off-hdr: no histogram"
    );
    check_pmax("deflicker-off-hdr", &ours.pmax, &expected.pmax);
    // RAW facts but an RGBA chain input: the stats channel gate stands the
    // hook down, like upstream's buffer-descriptor gate.
    let chain_image = ImageInfo::new(8, 8, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::RgbaF32Premul)
        .with_raw(raw_facts(false, false))
        .with_exif(exif);
    let ours = run_ours(
        &params("automatic", 0.0, 1.0, 50.0, -4.0, true, true),
        &chain_image,
        None,
        &tile_pixels,
        (8, 8, 32, 4),
        &tile_pixels,
        8,
        8,
    );
    let expected = oracle::run_exposure(
        &oracle_params(oracle::EXPOSURE_DEFLICKER, 0.0, 1.0, 50.0, -4.0, true, true),
        &oracle_facts(
            8,
            8,
            [0, 0, 0, 0],
            oracle::DT_IMAGE_RAW as i32,
            &exif,
            (0, 0),
            4,
            oracle::BufferType::Float,
        ),
        &[0u16; 64],
        &tile_pixels,
        8,
        8,
        true,
    )
    .expect("oracle run");
    check_bitwise("deflicker-off-rgba", &ours.pixels, &expected.pixels);
    assert!(!ours.linear.valid, "deflicker-off-rgba: linear invalid");
    assert!(!expected.valid, "deflicker-off-rgba: oracle linear invalid");
    assert_eq!(
        expected.pixels_sampled, 0,
        "deflicker-off-rgba: no histogram"
    );
    check_pmax("deflicker-off-rgba", &ours.pmax, &expected.pmax);
}

/// Real-file deflicker over a full mosaic: bins, pixels, correction path,
/// and linear/pmax probes, all bitwise.
fn real_file_deflicker(name: &str, file: &str) {
    let Some((frame, image)) = lightamer_testkit::load_raw_sample(file) else {
        return;
    };
    let raw = image.raw.expect("mosaic facts");
    assert!(!raw.hdr, "{name}: u16 mosaic expected");
    let levels = levels_from_facts(&raw);
    let sensor = Some(SensorLevels {
        black: levels.0,
        white: levels.1,
    });
    let mosaic = frame.as_slice();
    let raw_u16: Vec<u16> = mosaic.iter().map(|&v| v as u16).collect();
    let tile_pixels = tile(8, 8);
    let ours = run_ours(
        &params("automatic", 0.0, 0.0, 50.0, -4.0, true, true),
        &image,
        sensor,
        mosaic,
        (image.width, image.height, image.width as usize, 1),
        &tile_pixels,
        8,
        8,
    );
    let expected = oracle::run_exposure(
        &oracle_params(oracle::EXPOSURE_DEFLICKER, 0.0, 0.0, 50.0, -4.0, true, true),
        &oracle_facts(
            image.width as i32,
            image.height as i32,
            [0, 0, 0, 0],
            oracle::DT_IMAGE_RAW as i32,
            &image.exif,
            levels,
            1,
            oracle::BufferType::Uint16,
        ),
        &raw_u16,
        &tile_pixels,
        8,
        8,
        true,
    )
    .expect("oracle run");
    let bins = expected.bins.expect("bins");
    let ours_bins = lightamer_raster::histogram::histogram_raw(mosaic).expect("histogram");
    check_bins(name, &ours_bins.bins, &bins);
    assert_eq!(ours_bins.pixels, expected.pixels_sampled, "{name}: pixels");
    println!("{name}: sampled {} pixels", expected.pixels_sampled);
    check_bitwise(name, &ours.pixels, &expected.pixels);
    assert!(!ours.linear.valid, "{name}: linear invalid");
    assert!(!expected.valid, "{name}: oracle linear invalid");
    check_pmax(name, &ours.pmax, &expected.pmax);
}

#[test]
fn deflicker_dng_matches_oracle_bitwise() {
    real_file_deflicker("deflicker-dng", "5G4A9394-compressed-lossless.DNG");
}

#[test]
fn deflicker_61mp_arw_matches_oracle_bitwise() {
    real_file_deflicker("deflicker-61mp", "7RM5-LosslessCompressedLarge.ARW");
}

/// Per-image defaults against verbatim `reload_defaults`: RAW first and
/// non-first, non-RAW, and monochrome, all bitwise.
#[test]
fn defaults_match_oracle_bitwise() {
    let module = lookup();
    // (name, flags, mono, baseline, scene, first, multi)
    let cases = [
        (
            "defaults-raw-first",
            oracle::DT_IMAGE_RAW,
            false,
            0.25f32,
            true,
            true,
            0,
        ),
        (
            // Second instance in creation order (multi 1, not chain-first):
            // both sides withhold the boost.
            "defaults-raw-later",
            oracle::DT_IMAGE_RAW,
            false,
            0.25,
            true,
            false,
            1,
        ),
        ("defaults-raster", 0, false, 0.0, true, true, 0),
        (
            "defaults-mono",
            oracle::DT_IMAGE_RAW | oracle::DT_IMAGE_MONOCHROME,
            true,
            0.25,
            true,
            true,
            0,
        ),
    ];
    for (name, flags, mono, baseline, scene, first, multi) in cases {
        let raw = if flags == 0 {
            None
        } else {
            Some(raw_facts(mono, false))
        };
        let mut image = ImageInfo::new(64, 64, ColorSpace::Raw);
        if let Some(raw) = raw {
            image = image.with_raw(raw);
        }
        image = image.with_exif(exif_facts(EXPOSURE_BIAS_UNSET, 0.0, baseline));
        let ours = module.image_defaults(&image, first, PipeKind::Full);
        let expected = oracle::exposure_defaults(flags as i32, baseline, scene, first, multi);
        assert_eq!(expected.mode, oracle::EXPOSURE_MANUAL, "{name}: mode");
        let cell_float = |key: &str| {
            ours.params
                .get(key)
                .and_then(|cell| cell.get("value"))
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(f64::NAN) as f32
        };
        let cell_bool = |key: &str| {
            ours.params
                .get(key)
                .and_then(|cell| cell.get("value"))
                .and_then(serde_json::Value::as_bool)
                .expect("bool cell")
        };
        assert_eq!(
            cell_float("exposure").to_bits(),
            expected.exposure.to_bits(),
            "{name}: exposure"
        );
        assert_eq!(
            cell_float("black").to_bits(),
            expected.black.to_bits(),
            "{name}: black"
        );
        assert_eq!(
            cell_bool("compensate_exposure_bias"),
            expected.comp_bias,
            "{name}: bias"
        );
        assert_eq!(
            cell_bool("compensate_hilite_pres"),
            expected.comp_hilite,
            "{name}: hilite"
        );
        assert_eq!(expected.percentile, 111.0, "{name}: percentile untouched");
        assert_eq!(expected.target, 222.0, "{name}: target untouched");
        assert!(!ours.enabled, "{name}: not enabled by default");
        assert!(
            !ours.params.contains_key("mode"),
            "{name}: mode not emitted"
        );
        assert!(
            !ours.params.contains_key("deflicker_percentile"),
            "{name}: percentile not emitted"
        );
        assert!(
            !ours.params.contains_key("deflicker_target_level"),
            "{name}: target not emitted"
        );
    }
}

/// Documented deviations, pinned: the hook merges `multi_priority == 0`
/// and chain-first into `first_instance` and treats the pipe as always
/// scene-referred, where upstream distinguishes both.
#[test]
fn defaults_documented_deviations_pinned() {
    let module = lookup();
    let raw = raw_facts(false, false);
    let image = ImageInfo::new(64, 64, ColorSpace::Raw)
        .with_raw(raw)
        .with_exif(exif_facts(EXPOSURE_BIAS_UNSET, 0.0, 0.25));
    // Reordered multi-instance, chain-first latecomer: upstream withholds
    // the boost (multi 1), the hook grants it (chain-first). Hilite agrees.
    let upstream = oracle::exposure_defaults(oracle::DT_IMAGE_RAW as i32, 0.25, true, true, 1);
    assert_eq!(upstream.exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(upstream.black.to_bits(), 0.0f32.to_bits());
    assert!(!upstream.comp_bias);
    assert!(upstream.comp_hilite);
    let ours = module.image_defaults(&image, true, PipeKind::Full);
    let ours_exposure = ours.params["exposure"]["value"].as_f64().unwrap() as f32;
    assert_eq!(ours_exposure.to_bits(), (0.7f32 + 0.25f32).to_bits());
    // Reordered multi-instance, demoted firstborn: upstream grants the boost
    // (multi 0), the hook withholds it (not chain-first). Hilite agrees.
    let upstream = oracle::exposure_defaults(oracle::DT_IMAGE_RAW as i32, 0.25, true, false, 0);
    assert_eq!(upstream.exposure.to_bits(), (0.7f32 + 0.25f32).to_bits());
    assert!(!upstream.comp_hilite);
    let ours = module.image_defaults(&image, false, PipeKind::Full);
    let ours_exposure = ours.params["exposure"]["value"].as_f64().unwrap() as f32;
    assert_eq!(ours_exposure.to_bits(), 0.0f32.to_bits());
    // Display-referred workflow: upstream withholds the boost, the hook
    // (scene-referred pipe) grants it.
    let upstream = oracle::exposure_defaults(oracle::DT_IMAGE_RAW as i32, 0.25, false, true, 0);
    assert_eq!(upstream.exposure.to_bits(), 0.0f32.to_bits());
    assert_eq!(upstream.black.to_bits(), 0.0f32.to_bits());
}
