// SPDX-License-Identifier: GPL-3.0-or-later
//! highlights windowed output: opposed/segments take the whole frame in and
//! write only the `roi_out` window (`opposed.c:432-459`, `segbased.c:715-764`).
//! Each window run must match the full run's window slice bitwise (same full-
//! frame statistics, per-pixel independent output), and out-of-frame windows
//! refuse typed. The C side of the window path lives in `highlights_oracle`.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (frame edges, window origins): small and exact.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, ImageInfo, PipeError, PipeKind, PipeState, Plane, PlaneMut,
    RawFacts, Roi, SharedModule,
};
use serde_json::{Map, Value, json};

const EDGE: usize = 48;
const MODE_SEGMENTS: i32 = 4;
const MODE_OPPOSED: i32 = 5;

fn rggb() -> CfaPattern {
    CfaPattern::Bayer([
        CfaColor::Red,
        CfaColor::Green,
        CfaColor::Green,
        CfaColor::Blue,
    ])
}

fn synth_image(cfa: CfaPattern) -> ImageInfo {
    let edge = u32::try_from(EDGE).expect("edge fits");
    let edge_i = i32::try_from(EDGE).expect("edge fits");
    ImageInfo::new(edge, edge, ColorSpace::Raw).with_raw(RawFacts {
        black: [0, 0, 0, 0],
        white: 65535,
        wb: [2.5273, 1.0, 1.7344, 0.0],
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

fn params_for(mode: i32, clip: f32) -> Map<String, Value> {
    json!({
        "mode": {"type": "int", "value": mode},
        "clip": {"type": "float", "value": clip},
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

fn lane_of(r: usize, c: usize) -> usize {
    match (r % 2, c % 2) {
        (0, 0) => 0,
        (1, 1) => 2,
        _ => 1,
    }
}

/// Paints an overexposed block: `lanes` selects which sensel colors exceed
/// the clip line inside the block.
fn paint_block(tile: &mut [f32], at: (usize, usize), size: usize, level: f32, lanes: &[usize]) {
    for r in at.0..(at.0 + size).min(EDGE) {
        for c in at.1..(at.1 + size).min(EDGE) {
            if lanes.contains(&lane_of(r, c)) {
                tile[r * EDGE + c] = level;
            }
        }
    }
}

/// Runs one committed module over an explicit input/output region pair.
fn run_region(
    module: &SharedModule,
    params: &Map<String, Value>,
    image: &ImageInfo,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Vec<f32> {
    let mut commit_state = PipeState::from_image(image);
    let data = module
        .commit(params, image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let pixels = usize::try_from(rout.width).expect("rout width")
        * usize::try_from(rout.height).expect("rout height");
    let mut output = vec![0.0; pixels];
    let input_plane = Plane::from_slice_channels(
        input,
        u32::try_from(rin.width).expect("rin width"),
        u32::try_from(rin.height).expect("rin height"),
        usize::try_from(rin.width).expect("rin stride"),
        1,
    )
    .expect("input plane");
    let mut output_plane = PlaneMut::from_slice_channels(
        &mut output,
        u32::try_from(rout.width).expect("rout width"),
        u32::try_from(rout.height).expect("rout height"),
        usize::try_from(rout.width).expect("rout stride"),
        1,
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
    output
}

fn full_slice(full: &[f32], win: Roi) -> Vec<f32> {
    let (x, y, w, h) = (
        usize::try_from(win.x).expect("win x"),
        usize::try_from(win.y).expect("win y"),
        usize::try_from(win.width).expect("win w"),
        usize::try_from(win.height).expect("win h"),
    );
    let mut out = Vec::with_capacity(w * h);
    for r in 0..h {
        out.extend_from_slice(&full[(y + r) * EDGE + x..(y + r) * EDGE + x + w]);
    }
    out
}

fn assert_bitwise(label: &str, ours: &[f32], expected: &[f32]) {
    assert_eq!(ours.len(), expected.len(), "{label}: same pixel count");
    let mismatches = ours
        .iter()
        .zip(expected.iter())
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    assert_eq!(mismatches, 0, "{label}: not bitwise");
}

/// Interior odd/even plus one window per edge (48-frame coordinates).
fn windows() -> [(&'static str, Roi); 6] {
    [
        ("interior-odd", Roi::new(5, 7, 20, 18, 1.0)),
        ("interior-even", Roi::new(6, 8, 20, 18, 1.0)),
        ("left-edge", Roi::new(0, 5, 24, 20, 1.0)),
        ("top-edge", Roi::new(7, 0, 20, 24, 1.0)),
        ("right-edge", Roi::new(24, 9, 24, 20, 1.0)),
        ("bottom-edge", Roi::new(9, 28, 20, 20, 1.0)),
    ]
}

fn windowed_run_matches_full_slice(mode: i32, clip: f32, label: &str, assert_touched: bool) {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = synth_image(rggb());
    let params = params_for(mode, clip);
    // Three highlight blocks: one fully inside most windows, one straddling
    // window edges, one cropped away by the tighter windows. At clip 0.5 the
    // 0.5 base sits on the clip line, so the reconstruction legs rewrite
    // pixels everywhere (strongly clipped sensels keep `max(input, …)` =
    // input, which is why the clip=1 leg carries no rewrite assertion).
    let mut tile = vec![0.5f32; EDGE * EDGE];
    paint_block(&mut tile, (4, 4), 12, 1.02, &[0, 1, 2]);
    paint_block(&mut tile, (20, 16), 16, 5.0, &[0, 2]);
    paint_block(&mut tile, (36, 36), 8, 1.02, &[1]);
    let edge_i = i32::try_from(EDGE).expect("edge fits");
    let full_roi = Roi::new(0, 0, edge_i, edge_i, 1.0);
    let full = run_region(&module, &params, &image, &tile, full_roi, full_roi);
    let touched = full
        .iter()
        .zip(tile.iter())
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    if assert_touched {
        assert!(
            touched > 0,
            "{label}: reconstruction rewrote {touched} pixels"
        );
    }
    for (name, win) in windows() {
        let out = run_region(&module, &params, &image, &tile, full_roi, win);
        let expected = full_slice(&full, win);
        assert_bitwise(&format!("{label} {name}"), &out, &expected);
    }
}

#[test]
fn opposed_window_matches_full_slice_bitwise() {
    windowed_run_matches_full_slice(MODE_OPPOSED, 0.5, "opposed", true);
    windowed_run_matches_full_slice(MODE_OPPOSED, 1.0, "opposed clip=1", false);
}

#[test]
fn segments_window_matches_full_slice_bitwise() {
    windowed_run_matches_full_slice(MODE_SEGMENTS, 0.5, "segments", true);
    windowed_run_matches_full_slice(MODE_SEGMENTS, 1.0, "segments clip=1", false);
}

#[test]
fn out_of_frame_window_refuses_typed() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = synth_image(rggb());
    let tile = vec![0.5f32; EDGE * EDGE];
    let edge_i = i32::try_from(EDGE).expect("edge fits");
    let edge_u = u32::try_from(EDGE).expect("edge fits");
    let full_roi = Roi::new(0, 0, edge_i, edge_i, 1.0);
    let input_plane =
        Plane::from_slice_channels(&tile, edge_u, edge_u, EDGE, 1).expect("input plane");
    // Overhanging the right/bottom edges, a negative origin, a negative size,
    // and an i32-overflow far corner. The window gate fires before any plane
    // is touched, so one dummy output plane serves all four.
    let wins = [
        Roi::new(40, 40, 16, 16, 1.0),
        Roi::new(-4, 0, 16, 16, 1.0),
        Roi::new(0, 0, -8, 16, 1.0),
        Roi::new(i32::MAX - 10, 0, 16, 16, 1.0),
    ];
    for mode in [MODE_OPPOSED, MODE_SEGMENTS] {
        let params = params_for(mode, 1.0);
        let mut commit_state = PipeState::from_image(&image);
        let data = module
            .commit(&params, &image, &mut commit_state, PipeKind::Full)
            .expect("commit");
        for win in wins {
            let mut output = vec![0.0f32; 16];
            let mut output_plane =
                PlaneMut::from_slice_channels(&mut output, 4, 4, 4, 1).expect("output plane");
            let mut state = PipeState::from_image(&image);
            let err = module
                .process(
                    &data,
                    &input_plane,
                    &mut output_plane,
                    full_roi,
                    win,
                    &mut state,
                )
                .expect_err("window outside the frame refuses");
            assert!(
                matches!(err, PipeError::RoiMismatch(_)),
                "mode {mode} win {win:?}: typed refusal, got {err:?}"
            );
        }
    }
}

/// A strided input plane renders the window bitwise-equal to the packed run
/// (opposed threads `src_stride` through the windowed output loop).
#[test]
fn opposed_strided_window_matches_packed_bitwise() {
    let module = lightamer_iop_display::lookup_implemented("highlights").expect("implemented");
    let image = synth_image(rggb());
    let params = params_for(MODE_OPPOSED, 0.5);
    let mut tile = vec![0.5f32; EDGE * EDGE];
    paint_block(&mut tile, (4, 4), 12, 1.02, &[0, 1, 2]);
    paint_block(&mut tile, (20, 16), 16, 5.0, &[0, 2]);
    let edge_i = i32::try_from(EDGE).expect("edge fits");
    let edge_u = u32::try_from(EDGE).expect("edge fits");
    let full_roi = Roi::new(0, 0, edge_i, edge_i, 1.0);
    let win = Roi::new(5, 7, 20, 18, 1.0);
    let packed = run_region(&module, &params, &image, &tile, full_roi, win);
    // Same pixels on a wider stride (padding reads never happen: the window
    // loop only touches the frame columns).
    let stride = EDGE + 16;
    let mut wide = vec![0.0f32; EDGE * stride];
    let (rows, _) = tile.as_chunks::<EDGE>();
    for (r, row) in rows.iter().enumerate() {
        wide[r * stride..r * stride + EDGE].copy_from_slice(row);
    }
    let mut commit_state = PipeState::from_image(&image);
    let data = module
        .commit(&params, &image, &mut commit_state, PipeKind::Full)
        .expect("commit");
    let input_plane =
        Plane::from_slice_channels(&wide, edge_u, edge_u, stride, 1).expect("input plane");
    let mut output = vec![0.0f32; 20 * 18];
    let mut output_plane =
        PlaneMut::from_slice_channels(&mut output, 20, 18, 20, 1).expect("output plane");
    let mut state = PipeState::from_image(&image);
    module
        .process(
            &data,
            &input_plane,
            &mut output_plane,
            full_roi,
            win,
            &mut state,
        )
        .expect("process");
    assert_bitwise("opposed strided window", &output, &packed);
}
