// SPDX-License-Identifier: GPL-3.0-or-later
//! demosaic against the verbatim upstream oracle: true ARW tiles plus
//! synthetic tiles run both sides and compare pixels plus chain state.
//!
//! One decode per binary: the true-tile tests hold a single `RawSample`
//! and slice regions out of it; synthetic tests allocate kilobytes.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (tile sizes, share ratios): values are small
// and exact, so the casts below cannot lose anything.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeKind, PipeState, Plane, PlaneMut, RawFacts,
    RenderNotice, Roi, SharedModule,
};
use lightamer_oracle as oracle;
use lightamer_raster::FrameExtent;
use lightamer_testkit::{IN_TOLERANCE_GATE, MEAN_ABS_GATE, RawSample, compare_planes, skip};
use serde_json::{Map, Value, json};

const SAMPLE: &str = "7RM5-LosslessCompressedLarge.ARW";
const XSAMPLE: &str = "DSCF0021.RAF";
const TILE: u32 = 256;
/// RCD halo: tiles carry this margin on every in-frame side.
const MARGIN: u32 = 10;

/// Test-side params: the fifteen upstream settings.
struct CaseParams {
    green_eq: i32,
    median_thrs: f32,
    color_smoothing: i32,
    method: i32,
    lmmse_refine: i32,
    dual_thrs: f32,
    cs_radius: f32,
    cs_thrs: f32,
    cs_boost: f32,
    cs_iter: i32,
    cs_center: f32,
    cs_enabled: bool,
    moire_thrs: f32,
    moire_mix: f32,
    dng_gainmap: bool,
}

impl CaseParams {
    fn defaults() -> Self {
        Self {
            green_eq: 0,
            median_thrs: 0.0,
            color_smoothing: 0,
            method: oracle::DEMOSAIC_RCD,
            lmmse_refine: 1,
            dual_thrs: 0.2,
            cs_radius: 0.5,
            cs_thrs: 0.4,
            cs_boost: 0.0,
            cs_iter: 8,
            cs_center: 0.0,
            cs_enabled: false,
            moire_thrs: 0.0,
            moire_mix: 0.0,
            dng_gainmap: true,
        }
    }

    fn json(&self) -> Map<String, Value> {
        json!({
            "green_eq": {"type": "int", "value": self.green_eq},
            "median_thrs": {"type": "float", "value": self.median_thrs},
            "color_smoothing": {"type": "int", "value": self.color_smoothing},
            "demosaicing_method": {"type": "int", "value": self.method},
            "lmmse_refine": {"type": "int", "value": self.lmmse_refine},
            "dual_thrs": {"type": "float", "value": self.dual_thrs},
            "cs_radius": {"type": "float", "value": self.cs_radius},
            "cs_thrs": {"type": "float", "value": self.cs_thrs},
            "cs_boost": {"type": "float", "value": self.cs_boost},
            "cs_iter": {"type": "int", "value": self.cs_iter},
            "cs_center": {"type": "float", "value": self.cs_center},
            "cs_enabled": {"type": "bool", "value": self.cs_enabled},
            "moire_thrs": {"type": "float", "value": self.moire_thrs},
            "moire_mix": {"type": "float", "value": self.moire_mix},
            "dng_gainmap": {"type": "bool", "value": self.dng_gainmap},
        })
        .as_object()
        .cloned()
        .expect("object literal")
    }

    fn oracle(&self) -> oracle::DemoParams {
        oracle::DemoParams {
            green_eq: self.green_eq,
            median_thrs: self.median_thrs,
            color_smoothing: self.color_smoothing,
            method: self.method,
            lmmse_refine: self.lmmse_refine,
            dual_thrs: self.dual_thrs,
            cs_radius: self.cs_radius,
            cs_thrs: self.cs_thrs,
            cs_boost: self.cs_boost,
            cs_iter: self.cs_iter,
            cs_center: self.cs_center,
            cs_enabled: self.cs_enabled,
            moire_thrs: self.moire_thrs,
            moire_mix: self.moire_mix,
            dng_gainmap: self.dng_gainmap,
        }
    }
}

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

/// Maps decoded facts to oracle demosaic facts (base plus EXIF ISO).
fn facts_for_oracle(image: &ImageInfo, stored_is_u16: bool) -> oracle::DemoFacts {
    let raw = image.raw.expect("mosaic facts");
    let black = [
        u16::try_from(raw.black[0]).expect("black fits u16"),
        u16::try_from(raw.black[1]).expect("black fits u16"),
        u16::try_from(raw.black[2]).expect("black fits u16"),
        u16::try_from(raw.black[3]).expect("black fits u16"),
    ];
    let (filters, xtrans) = match raw.cfa {
        CfaPattern::Bayer(cells) => (bayer_filters(cells), [0; 36]),
        CfaPattern::XTrans(cells) => {
            let mut table = [0u8; 36];
            for (slot, cell) in table.iter_mut().zip(cells.iter()) {
                *slot = match cell {
                    CfaColor::Red => 0,
                    CfaColor::Green => 1,
                    CfaColor::Blue => 2,
                    CfaColor::Cyan => 3,
                    CfaColor::Magenta => 4,
                    CfaColor::Yellow => 5,
                    CfaColor::White => 6,
                    CfaColor::FujiGreen => 7,
                    CfaColor::Unknown => 255,
                };
            }
            (9, table)
        }
        CfaPattern::None => (0, [0; 36]),
    };
    let pure_mono = raw.s_raw && raw.monochrome;
    let mut flags = 0;
    if !pure_mono {
        flags |= oracle::DT_IMAGE_RAW;
    }
    if raw.hdr {
        flags |= oracle::DT_IMAGE_HDR;
    }
    if raw.s_raw {
        flags |= oracle::DT_IMAGE_S_RAW;
    }
    if raw.monochrome {
        flags |= oracle::DT_IMAGE_MONOCHROME;
    }
    if raw.monochrome_bayer {
        flags |= oracle::DT_IMAGE_MONOCHROME_BAYER;
    }
    oracle::DemoFacts {
        base: oracle::Facts {
            width: i32::try_from(image.width).expect("width fits"),
            height: i32::try_from(image.height).expect("height fits"),
            p_width: raw.p_width,
            p_height: raw.p_height,
            crop: [raw.crop_x, raw.crop_y, 0, 0],
            black,
            white: raw.white,
            filters,
            xtrans,
            flags,
            buf_channels: if pure_mono { 4 } else { 1 },
            buf_datatype: if stored_is_u16 {
                oracle::BufferType::Uint16
            } else {
                oracle::BufferType::Float
            },
            id: 1,
        },
        iso: raw.iso,
    }
}

/// Runs our module over one tile: commit, roi, process. Output is always
/// 4-wide; input is 4-wide for the mono arm, 1-wide otherwise.
fn run_ours(
    module: &SharedModule,
    params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    rin: Roi,
    kind: PipeKind,
    in_channels: u32,
) -> (Vec<f32>, PipeState, Roi) {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, kind)
        .expect("commit");
    let rout = module.roi_out(&data, rin);
    let pixels = usize::try_from(
        u64::from(u32::try_from(rout.width).expect("rout width"))
            * u64::from(u32::try_from(rout.height).expect("rout height")),
    )
    .expect("rout area");
    let mut output = vec![0.0; pixels * 4];
    let stride =
        usize::try_from(rin.width).expect("rin stride") * usize::try_from(in_channels).expect("ch");
    let input_plane = Plane::from_slice_channels(
        input,
        u32::try_from(rin.width).expect("rin width"),
        u32::try_from(rin.height).expect("rin height"),
        stride,
        in_channels,
    )
    .expect("input plane");
    let out_stride = usize::try_from(rout.width).expect("rout stride") * 4;
    let mut output_plane = PlaneMut::from_slice_channels(
        &mut output,
        u32::try_from(rout.width).expect("rout width"),
        u32::try_from(rout.height).expect("rout height"),
        out_stride,
        4,
    )
    .expect("output plane");
    let mut state = PipeState::from_image(image);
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
    (output, state, rout)
}

/// Runs the oracle over one tile; returns pixels and state. The oracle
/// zeroes the output origin (verbatim `modify_roi_out`), so the caller
/// passes the zeroed `rout` while we keep the input origin.
fn run_oracle(
    facts: &oracle::DemoFacts,
    params: &oracle::DemoParams,
    input: &[f32],
    rin: oracle::Roi,
    kind: oracle::PipeType,
) -> (Vec<f32>, oracle::StateOut) {
    let rout = oracle::Roi {
        x: 0,
        y: 0,
        width: rin.width,
        height: rin.height,
        scale: rin.scale,
    };
    oracle::run_demosaic(facts, params, kind, input, rin, rout).expect("oracle run")
}

/// Asserts the gate triple and prints the numbers (plus the bitwise share)
/// for the report. RCD computes through the same libm in the same order on
/// both sides, so near-bitwise agreement is expected; the gate stays the
/// plan's golden gate either way.
fn assert_gate(label: &str, ours: &[f32], theirs: &[f32]) {
    let diff = compare_planes(ours, theirs);
    let total = ours.len().max(theirs.len()).max(1) as f64;
    let bitwise = ours
        .iter()
        .zip(theirs.iter())
        .filter(|(a, b)| a.to_bits() == b.to_bits())
        .count() as f64
        / total;
    eprintln!(
        "{label}: mean_abs={:.3e} max_abs={:.3e} in_tol={:.6} bitwise={:.6}",
        diff.mean_abs, diff.max_abs, diff.in_tolerance, bitwise
    );
    assert!(
        diff.mean_abs < f64::from(MEAN_ABS_GATE),
        "{label}: mean_abs {} over gate",
        diff.mean_abs
    );
    assert!(
        diff.in_tolerance > IN_TOLERANCE_GATE,
        "{label}: in_tol {} under gate",
        diff.in_tolerance
    );
}

/// Asserts bitwise equality (passthrough/mono legs: copies and scatters only).
fn assert_bitwise(label: &str, ours: &[f32], theirs: &[f32]) {
    assert_gate(label, ours, theirs);
    let diff = compare_planes(ours, theirs);
    assert_eq!(diff.max_abs, 0.0, "{label}: not bitwise");
}

fn to_oracle_roi(roi: Roi) -> oracle::Roi {
    oracle::Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

/// Synthetic mosaic facts: 64x64 (or the given edge), given pattern, unit
/// white balance, the given ISO.
fn synth_image(edge: u32, cfa: CfaPattern, iso: f32) -> ImageInfo {
    let edge_i = i32::try_from(edge).expect("edge fits");
    ImageInfo::new(edge, edge, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(RawFacts {
            black: [0, 0, 0, 0],
            white: 16383,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa,
            crop_x: 0,
            crop_y: 0,
            p_width: edge_i,
            p_height: edge_i,
            uncropped_width: edge_i,
            uncropped_height: edge_i,
            linear_response_limit: 1.0,
            iso,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        })
}

fn rggb() -> CfaPattern {
    CfaPattern::Bayer([
        CfaColor::Red,
        CfaColor::Green,
        CfaColor::Green,
        CfaColor::Blue,
    ])
}

/// Expands a tile rect by the halo on every in-frame side.
fn with_margin(x: u32, y: u32, w: u32, h: u32, fw: u32, fh: u32) -> (u32, u32, u32, u32) {
    let x0 = x.saturating_sub(MARGIN);
    let y0 = y.saturating_sub(MARGIN);
    let x1 = (x + w + MARGIN).min(fw);
    let y1 = (y + h + MARGIN).min(fh);
    (x0, y0, x1 - x0, y1 - y0)
}

/// Fetches a margined tile: the frame pixels plus the input roi (origin in
/// frame coordinates, for the CFA phase on both sides).
fn fetch_tile(sample: &RawSample, x: u32, y: u32, w: u32, h: u32) -> Option<(Vec<f32>, Roi)> {
    let extent = FrameExtent::new(i32::try_from(x).ok()?, i32::try_from(y).ok()?, w, h);
    let (frame, _) = sample.region(extent)?;
    let rin = Roi::new(
        extent.x,
        extent.y,
        i32::try_from(w).ok()?,
        i32::try_from(h).ok()?,
        1.0,
    );
    Some((frame.as_slice().to_vec(), rin))
}

/// Small index as a float, exactly (synthetic fields stay below 256).
fn unit(n: usize) -> f32 {
    f32::from(u8::try_from(n).unwrap_or(u8::MAX))
}

#[test]
fn lookup_and_tables_cover_demosaic() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    assert_eq!(module.id(), "demosaic");
    assert!(
        lightamer_iop_raw::MODULES
            .iter()
            .any(|desc| desc.id == "demosaic"),
        "descriptor table holds demosaic"
    );
    assert!(
        lightamer_iop_raw::IMPLEMENTED
            .iter()
            .any(|(id, _)| *id == "demosaic"),
        "implemented table holds demosaic"
    );
    assert_eq!(module.desc().params.fields.expect("fields").len(), 15);
}

#[test]
fn rcd_defaults_match_oracle_on_six_true_tiles() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let (fw, fh) = sample.size();
    assert!(
        fw > TILE + 2 * MARGIN && fh > TILE + 2 * MARGIN,
        "room for tiles"
    );
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let params = CaseParams::defaults();
    let json = params.json();
    let oracle_params = params.oracle();
    let facts = facts_for_oracle(&image, sample.stored_is_u16());

    // Six tiles: center, four corners, brightest block.
    let means = sample.block_means(TILE);
    let stride = fw.div_ceil(TILE) as usize;
    let mut brightest = (0u32, 0u32, f32::MIN);
    for (k, mean) in means.iter().enumerate() {
        let r = k as u32 / stride as u32;
        let c = k as u32 % stride as u32;
        if *mean > brightest.2 {
            brightest = (c * TILE, r * TILE, *mean);
        }
    }
    let tiles = [
        ("center", (fw - TILE) / 2, (fh - TILE) / 2),
        ("top-left", 0, 0),
        ("top-right", fw - TILE, 0),
        ("bottom-left", 0, fh - TILE),
        ("bottom-right", fw - TILE, fh - TILE),
        (
            "brightest",
            brightest.0.min(fw - TILE),
            brightest.1.min(fh - TILE),
        ),
    ];
    for (label, tx, ty) in tiles {
        let (x, y, w, h) = with_margin(tx, ty, TILE, TILE, fw, fh);
        let Some((input, rin)) = fetch_tile(&sample, x, y, w, h) else {
            skip!(Corpus, "no pipe input for {label} tile");
            return;
        };
        let (ours, _, _) = run_ours(&module, &json, &image, &input, rin, PipeKind::Full, 1);
        let (theirs, state) = run_oracle(
            &facts,
            &oracle_params,
            &input,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert!(state.enabled, "{label}: oracle piece stays enabled");
        assert_gate(&format!("rcd-default/{label}"), &ours, &theirs);
    }
}

/// One true tile (center, with halo) through RCD under every green-eq and
/// smoothing setting. The halo sides are in-frame on all four sides here,
/// so the whole fed buffer compares.
fn center_tile(sample: &RawSample) -> (u32, u32, u32, u32) {
    let (fw, fh) = sample.size();
    with_margin((fw - TILE) / 2, (fh - TILE) / 2, TILE, TILE, fw, fh)
}

#[test]
fn rcd_green_variants_match_oracle_on_a_true_tile() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let facts = facts_for_oracle(&image, sample.stored_is_u16());
    let (x, y, w, h) = center_tile(&sample);
    let Some((input, rin)) = fetch_tile(&sample, x, y, w, h) else {
        skip!(Corpus, "no pipe input for the center tile");
        return;
    };
    for green_eq in [1, 2, 3] {
        let mut params = CaseParams::defaults();
        params.green_eq = green_eq;
        let (ours, _, _) = run_ours(
            &module,
            &params.json(),
            &image,
            &input,
            rin,
            PipeKind::Full,
            1,
        );
        let (theirs, _) = run_oracle(
            &facts,
            &params.oracle(),
            &input,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert_gate(&format!("rcd-green{green_eq}/center"), &ours, &theirs);
    }
}

#[test]
fn rcd_smoothing_passes_match_oracle_on_a_true_tile() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let facts = facts_for_oracle(&image, sample.stored_is_u16());
    let (x, y, w, h) = center_tile(&sample);
    let Some((input, rin)) = fetch_tile(&sample, x, y, w, h) else {
        skip!(Corpus, "no pipe input for the center tile");
        return;
    };
    for passes in [1, 2, 3, 4, 5] {
        let mut params = CaseParams::defaults();
        params.color_smoothing = passes;
        let (ours, _, _) = run_ours(
            &module,
            &params.json(),
            &image,
            &input,
            rin,
            PipeKind::Full,
            1,
        );
        let (theirs, _) = run_oracle(
            &facts,
            &params.oracle(),
            &input,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert_gate(&format!("rcd-smooth{passes}/center"), &ours, &theirs);
    }
}

/// Synthetic mosaics, 96x96, unit-scale floats: vertical/horizontal/two
/// diagonal stripes, checkerboard, flat, gradient, lone hot pixel, and a
/// sharp step edge.
fn synthetic_fields(edge: usize) -> Vec<(&'static str, Vec<f32>)> {
    let mut fields: Vec<(&'static str, Vec<f32>)> = Vec::new();
    let mut push = |name: &'static str, f: &dyn Fn(usize, usize) -> f32| {
        let mut v = vec![0.0; edge * edge];
        for r in 0..edge {
            for c in 0..edge {
                v[r * edge + c] = f(r, c);
            }
        }
        fields.push((name, v));
    };
    push("vstripes", &|_, c| if c % 8 < 4 { 0.2 } else { 0.8 });
    push("hstripes", &|r, _| if r % 8 < 4 { 0.2 } else { 0.8 });
    push("diag45", &|r, c| if (r + c) % 8 < 4 { 0.2 } else { 0.8 });
    push("diag135", &|r, c| {
        if (r + edge - c) % 8 < 4 { 0.2 } else { 0.8 }
    });
    push("checker", &|r, c| {
        if (r / 4 + c / 4) % 2 == 0 { 0.25 } else { 0.75 }
    });
    push("flat", &|_, _| 0.5);
    push("gradient", &|r, c| {
        (unit(r) / unit(edge)) * 0.5 + (unit(c) / unit(edge)) * 0.5
    });
    push("hotpixel", &|r, c| {
        if r == edge / 2 && c == edge / 2 {
            4.0
        } else {
            0.3
        }
    });
    push("step", &|_, c| if c < edge / 2 { 0.1 } else { 0.9 });
    fields
}

#[test]
fn rcd_matches_oracle_on_synthetic_fields() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let image = synth_image(96, rggb(), 100.0);
    let facts = facts_for_oracle(&image, false);
    // The oracle reads `stored` words only through the u16 flag; synthetic
    // floats arrive as f32 on both sides either way.
    let rin = Roi::new(0, 0, 96, 96, 1.0);
    let params = CaseParams::defaults();
    for (label, input) in synthetic_fields(96) {
        let (ours, _, _) = run_ours(
            &module,
            &params.json(),
            &image,
            &input,
            rin,
            PipeKind::Full,
            1,
        );
        let (theirs, _) = run_oracle(
            &facts,
            &params.oracle(),
            &input,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert_gate(&format!("rcd-synth/{label}"), &ours, &theirs);
    }
}

#[test]
fn green_variants_fire_and_match_on_synthetic_fields() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let image = synth_image(96, rggb(), 100.0);
    let facts = facts_for_oracle(&image, false);
    let rin = Roi::new(0, 0, 96, 96, 1.0);
    // Gentle slope: neighbor differences sit under the ISO-100 threshold,
    // so local equilibration must change pixels (firing proof), and both
    // sides must agree on the change.
    let mut slope = vec![0.0f32; 96 * 96];
    for r in 0..96 {
        for c in 0..96 {
            slope[r * 96 + c] = 0.4 + 0.00002 * (unit(r) * 96.0 + unit(c));
        }
    }
    let plain = CaseParams::defaults();
    let (baseline, _, _) = run_ours(
        &module,
        &plain.json(),
        &image,
        &slope,
        rin,
        PipeKind::Full,
        1,
    );
    for green_eq in [1, 2, 3] {
        let mut params = CaseParams::defaults();
        params.green_eq = green_eq;
        let (ours, _, _) = run_ours(
            &module,
            &params.json(),
            &image,
            &slope,
            rin,
            PipeKind::Full,
            1,
        );
        assert!(
            ours.iter()
                .zip(baseline.iter())
                .any(|(a, b)| a.to_bits() != b.to_bits()),
            "green_eq {green_eq} changes no pixel"
        );
        let (theirs, _) = run_oracle(
            &facts,
            &params.oracle(),
            &slope,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert_gate(&format!("rcd-green{green_eq}/slope"), &ours, &theirs);
    }
}

#[test]
fn passthrough_legs_match_oracle_bitwise() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let image = synth_image(96, rggb(), 100.0);
    let facts = facts_for_oracle(&image, false);
    let rin = Roi::new(0, 0, 96, 96, 1.0);
    for (label, input) in synthetic_fields(96) {
        for (method, name) in [
            (oracle::DEMOSAIC_PASSTHROUGH_MONOCHROME, "mono"),
            (oracle::DEMOSAIC_PASSTHROUGH_COLOR, "color"),
        ] {
            let mut params = CaseParams::defaults();
            params.method = method;
            let (ours, _, _) = run_ours(
                &module,
                &params.json(),
                &image,
                &input,
                rin,
                PipeKind::Full,
                1,
            );
            let (theirs, _) = run_oracle(
                &facts,
                &params.oracle(),
                &input,
                to_oracle_roi(rin),
                oracle::PipeType::Full,
            );
            assert_bitwise(&format!("pass-{name}/{label}"), &ours, &theirs);
        }
    }
}

#[test]
fn boundary_tiles_match_oracle() {
    let Some(sample) = RawSample::open(SAMPLE) else {
        skip!(Corpus, "missing {SAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {SAMPLE}");
        return;
    };
    let (fw, fh) = sample.size();
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let params = CaseParams::defaults();
    let json = params.json();
    let oracle_params = params.oracle();
    let facts = facts_for_oracle(&image, sample.stored_is_u16());
    // Four edges flush with the frame, four corners, odd width, odd height.
    let edge = TILE;
    let regions = [
        ("top", (fw - edge) / 2, 0, edge, edge),
        ("bottom", (fw - edge) / 2, fh - edge, edge, edge),
        ("left", 0, (fh - edge) / 2, edge, edge),
        ("right", fw - edge, (fh - edge) / 2, edge, edge),
        ("corner-tl", 0, 0, edge, edge),
        ("corner-tr", fw - edge, 0, edge, edge),
        ("corner-bl", 0, fh - edge, edge, edge),
        ("corner-br", fw - edge, fh - edge, edge, edge),
        ("odd-w", 100, 100, 255, 256),
        ("odd-h", 100, 100, 256, 255),
    ];
    for (label, tx, ty, w, h) in regions {
        let (x, y, fw_, fh_) = with_margin(tx, ty, w, h, fw, fh);
        let Some((input, rin)) = fetch_tile(&sample, x, y, fw_, fh_) else {
            skip!(Corpus, "no pipe input for {label}");
            return;
        };
        let (ours, _, _) = run_ours(&module, &json, &image, &input, rin, PipeKind::Full, 1);
        let (theirs, _) = run_oracle(
            &facts,
            &oracle_params,
            &input,
            to_oracle_roi(rin),
            oracle::PipeType::Full,
        );
        assert_gate(&format!("rcd-edge/{label}"), &ours, &theirs);
    }
}

#[test]
fn xtrans_falls_back_to_passthrough_with_a_notice() {
    let Some(sample) = RawSample::open(XSAMPLE) else {
        skip!(Corpus, "missing {XSAMPLE}");
        return;
    };
    let Some(image) = sample.facts() else {
        skip!(Corpus, "no pipe facts for {XSAMPLE}");
        return;
    };
    assert!(
        matches!(image.raw.expect("raw").cfa, CfaPattern::XTrans(_)),
        "RAF fixture carries X-Trans"
    );
    let (fw, fh) = sample.size();
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    // Ours: default RCD params. The commit falls back to passthrough mono
    // and reports it; the oracle runs the X-Trans passthrough alias, which
    // upstream maps onto the same arm.
    let params = CaseParams::defaults();
    let mut oracle_params = params.oracle();
    oracle_params.method = oracle::DEMOSAIC_PASSTHR_MONOX;
    let facts = facts_for_oracle(&image, sample.stored_is_u16());
    let (x, y, w, h) = with_margin((fw - TILE) / 2, (fh - TILE) / 2, TILE, TILE, fw, fh);
    let Some((input, rin)) = fetch_tile(&sample, x, y, w, h) else {
        skip!(Corpus, "no pipe input for the X-Trans tile");
        return;
    };
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params.json(), &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    assert_eq!(
        module.notices(&data),
        vec![RenderNotice::XTransDemosaicFallback {
            requested: oracle::DEMOSAIC_RCD,
            applied: oracle::DEMOSAIC_PASSTHROUGH_MONOCHROME,
        }]
    );
    let (ours, _, _) = run_ours(
        &module,
        &params.json(),
        &image,
        &input,
        rin,
        PipeKind::Full,
        1,
    );
    let (theirs, _) = run_oracle(
        &facts,
        &oracle_params,
        &input,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_bitwise("xtrans-fallback/center", &ours, &theirs);
}

#[test]
fn mono_small_raw_copies_4wide_bitwise() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let mut raw = synth_image(64, CfaPattern::None, 100.0).raw.expect("raw");
    raw.s_raw = true;
    raw.monochrome = true;
    let image = ImageInfo::new(64, 64, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(raw);
    let facts = facts_for_oracle(&image, false);
    let rin = Roi::new(0, 0, 64, 64, 1.0);
    // Deterministic 4-wide mosaic: ramp plus a hot quad.
    let mut input = vec![0.0f32; 64 * 64 * 4];
    for r in 0..64 {
        for c in 0..64 {
            let base = (r * 64 + c) * 4;
            input[base] = unit(r) / 64.0;
            input[base + 1] = unit(c) / 64.0;
            input[base + 2] = 0.5;
            input[base + 3] = 0.25;
        }
    }
    input[10 * 64 * 4 + 10 * 4] = 5.0;
    let params = CaseParams::defaults();
    let (ours, _, _) = run_ours(
        &module,
        &params.json(),
        &image,
        &input,
        rin,
        PipeKind::Full,
        4,
    );
    let (theirs, _) = run_oracle(
        &facts,
        &params.oracle(),
        &input,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_bitwise("mono/64", &ours, &theirs);
}

#[test]
fn patternless_rcd_runs_on_zero_filters() {
    // Mono-Bayer-shaped capture (no CFA, not small-RAW): upstream keeps RCD
    // and runs it with a zero filter word; both sides take the same leg.
    // B8-3b: this path reads two uninitialized upstream buffers (the PPG
    // `color[2]` lane, `demosaic_ppg.inc:111-112`, and the RCD `rgb` odd
    // columns, `demosaic_rcd.inc:259-268/301-314`); the reference is
    // deterministic only because the oracle defines uninitialized memory
    // as zero (see the oracle README).
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let mut raw = synth_image(64, CfaPattern::None, 100.0).raw.expect("raw");
    raw.monochrome_bayer = true;
    let image = ImageInfo::new(64, 64, ColorSpace::Raw)
        .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
        .with_raw(raw);
    let facts = facts_for_oracle(&image, false);
    let rin = Roi::new(0, 0, 64, 64, 1.0);
    let mut input = vec![0.0f32; 64 * 64];
    for r in 0..64 {
        for c in 0..64 {
            input[r * 64 + c] = 0.3 + 0.001 * unit(r + c);
        }
    }
    let params = CaseParams::defaults();
    let (ours, _, _) = run_ours(
        &module,
        &params.json(),
        &image,
        &input,
        rin,
        PipeKind::Full,
        1,
    );
    let (theirs, _) = run_oracle(
        &facts,
        &params.oracle(),
        &input,
        to_oracle_roi(rin),
        oracle::PipeType::Full,
    );
    assert_gate("rcd-nocfa/64", &ours, &theirs);
}

#[test]
fn preview_skips_greens_and_smoothing_on_both_sides() {
    let module = lightamer_iop_raw::lookup_implemented("demosaic").expect("implemented");
    let image = synth_image(96, rggb(), 100.0);
    let facts = facts_for_oracle(&image, false);
    let rin = Roi::new(0, 0, 96, 96, 1.0);
    let fields = synthetic_fields(96);
    let input = &fields
        .iter()
        .find(|(name, _)| *name == "gradient")
        .expect("field")
        .1;
    let mut params = CaseParams::defaults();
    params.green_eq = 2;
    params.color_smoothing = 3;
    let (ours, _, _) = run_ours(
        &module,
        &params.json(),
        &image,
        input,
        rin,
        PipeKind::Preview,
        1,
    );
    let (theirs, _) = run_oracle(
        &facts,
        &params.oracle(),
        input,
        to_oracle_roi(rin),
        oracle::PipeType::Preview,
    );
    assert_gate("rcd-preview/gradient", &ours, &theirs);
    // Preview with everything on equals Full with everything off: both
    // skip greens and smoothing, by kind on one side and by params on
    // the other.
    let plain = CaseParams::defaults();
    let (baseline, _, _) = run_ours(
        &module,
        &plain.json(),
        &image,
        input,
        rin,
        PipeKind::Full,
        1,
    );
    assert_bitwise("rcd-preview-equals-plain/gradient", &ours, &baseline);
}
