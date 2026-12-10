// SPDX-License-Identifier: GPL-3.0-or-later
//! Bit-exact gate: our path-mask geometry against the verbatim upstream
//! `_path_get_pts_border` (B14-1b′-1).
//!
//! The C side is the extracted path geometry run through `mask_path_tu.c`'s
//! loader-crop stub (the verbatim rawprepare `distort_transform`). Every
//! sample compares by `to_bits`, including the per-node control head.
//!
//! Not covered here: nothing. Self-intersection runs in two tiers. The
//! original fixtures assert their border has no `INVALID_COORDINATE` sample
//! (the plain geometry path); the `skip zones` fixtures assert the opposite
//! up front — the oracle border must carry at least one skip-zone sample —
//! before comparing bitwise, so a fixture that silently leaves the
//! self-intersection domain fails on the assertion instead of passing empty.
//! Shapes that self-intersect in the pinned upstream: sharp polygons across
//! most feather sizes, the raw reversed node order, the coincident-node
//! shapes and the sharp pentagram; `B141BP2-REPORT.md` records the probe
//! readouts.
//!
//! Every fixture runs on the uncropped frame and with the 22 MP sample's
//! loader crop (140/96 over 5920x3950); the crop arm's output must differ from
//! the uncropped one, which is the positive control that the last transform
//! actually runs.

#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::assert_is_empty,
    clippy::float_cmp
)]

use lightamer_blend::mask::{CropSpace, IdentitySpace, MaskExtent, MaskSpace, RoiGeometry};
use lightamer_blend::path::{
    INVALID_COORDINATE, PathNode, PathRoiOutcome, path_mask_roi, path_points,
};
use lightamer_oracle::{
    MaskRegion, probe_mask_path_pts, probe_mask_path_roi, probe_mask_path_roi_no_extent,
};

const IMAGE_W: u32 = 5760;
const IMAGE_H: u32 = 3840;
/// The 22 MP gate sample: uncropped sensor and loader crop.
const UNCROPPED: (u32, u32) = (5920, 3950);
const CROP: [i32; 2] = [140, 96];

fn sharp(corner: [f32; 2]) -> PathNode {
    PathNode {
        corner,
        ctrl1: corner,
        ctrl2: corner,
        border: [0.0, 0.0],
        state: 1, // DT_MASKS_POINT_STATE_NORMAL
    }
}

fn smooth(corner: [f32; 2], ctrl1: [f32; 2], ctrl2: [f32; 2]) -> PathNode {
    PathNode {
        corner,
        ctrl1,
        ctrl2,
        border: [0.0, 0.0],
        state: 1,
    }
}

/// Control points from `_path_catmull_to_bezier` (`path.c:546-563`), the
/// same f32 expression order.
fn catmull_to_bezier(
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    p4: [f32; 2],
) -> ([f32; 2], [f32; 2]) {
    let b1 = [
        (-p1[0] + 6.0 * p2[0] + p3[0]) / 6.0,
        (-p1[1] + 6.0 * p2[1] + p3[1]) / 6.0,
    ];
    let b2 = [
        (p2[0] + 6.0 * p3[0] - p4[0]) / 6.0,
        (p2[1] + 6.0 * p3[1] - p4[1]) / 6.0,
    ];
    (b1, b2)
}

/// Turns a corner loop into a smooth path the way `_path_init_ctrl_points`
/// does: node i's outgoing control and node i+1's incoming control come from
/// the catmull segment i -> i+1.
fn smooth_loop(corners: &[[f32; 2]]) -> Vec<PathNode> {
    let n = corners.len();
    let mut nodes: Vec<PathNode> = corners
        .iter()
        .map(|&corner| smooth(corner, corner, corner))
        .collect();
    for i in 0..n {
        let p1 = corners[(i + n - 1) % n];
        let p2 = corners[i];
        let p3 = corners[(i + 1) % n];
        let p4 = corners[(i + 2) % n];
        let (b1, b2) = catmull_to_bezier(p1, p2, p3, p4);
        nodes[i].ctrl2 = b1;
        nodes[(i + 1) % n].ctrl1 = b2;
    }
    nodes
}

/// The same shape traversed backwards: reverse the corner order and swap
/// each node's controls. A bare reversal keeps controls attached to the
/// wrong end and produces a different (self-intersecting) shape.
fn reverse_path(nodes: &[PathNode]) -> Vec<PathNode> {
    let mut reversed: Vec<PathNode> = nodes.iter().rev().copied().collect();
    for node in &mut reversed {
        std::mem::swap(&mut node.ctrl1, &mut node.ctrl2);
    }
    reversed
}

fn with_border(mut nodes: Vec<PathNode>, border: f32) -> Vec<PathNode> {
    for node in &mut nodes {
        node.border = [border, border];
    }
    nodes
}

/// One feather radius per node, incoming == outgoing: the segment ends differ
/// in radius, which is what exercises the double-precision part of
/// `_smoothstep`.
fn with_border_per_node(mut nodes: Vec<PathNode>, radius: &[f32]) -> Vec<PathNode> {
    assert_eq!(nodes.len(), radius.len(), "one radius per node");
    for (node, &r) in nodes.iter_mut().zip(radius) {
        node.border = [r, r];
    }
    nodes
}

fn square(corners: &[[f32; 2]]) -> Vec<PathNode> {
    corners.iter().map(|&c| sharp(c)).collect()
}

/// F1: sharp quadrilateral, no feather, no border array requested (the
/// border's zero-radius arithmetic still runs inside the recursion).
fn f1() -> Vec<PathNode> {
    square(&[[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]])
}

/// F2: smooth loop, zero feather.
fn f2() -> Vec<PathNode> {
    smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]])
}

/// F3: sharp triangle, small feather; the sharp corners open border gaps the
/// arc fill closes.
fn f3() -> Vec<PathNode> {
    with_border(square(&[[0.5, 0.15], [0.85, 0.75], [0.15, 0.75]]), 0.0015)
}

/// F6: sharp/smooth mix, five nodes.
fn f6() -> Vec<PathNode> {
    let corners = [[0.25, 0.3], [0.55, 0.2], [0.8, 0.5], [0.6, 0.8], [0.3, 0.7]];
    let mut nodes = smooth_loop(&corners);
    for i in [0usize, 3] {
        nodes[i].ctrl1 = nodes[i].corner;
        nodes[i].ctrl2 = nodes[i].corner;
    }
    with_border(nodes, 0.01)
}

/// F7: two coincident sharp nodes (zero-length segment) inside a five-node
/// path. Requested without the border array: this shape always writes a skip
/// zone upstream, but the degenerate segment's border arithmetic still runs.
fn f7() -> Vec<PathNode> {
    with_border(
        square(&[[0.3, 0.3], [0.3, 0.3], [0.6, 0.25], [0.7, 0.6], [0.4, 0.75]]),
        0.005,
    )
}

fn loop_corners(count: usize, radius: f32) -> Vec<[f32; 2]> {
    (0..count)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / count as f32;
            [0.5 + radius * angle.cos(), 0.5 + radius * angle.sin()]
        })
        .collect()
}

/// F8a: 40-node smooth loop (N = 1).
fn f8a() -> Vec<PathNode> {
    with_border(smooth_loop(&loop_corners(40, 0.3)), 0.005)
}

/// F8b: 80-node smooth loop (N = 2) with a one-corner-wide spike tall
/// enough that the wide tangent disagrees with the local one.
fn f8b() -> Vec<PathNode> {
    let mut corners = loop_corners(80, 0.3);
    let spike = 10;
    let angle = std::f32::consts::TAU * spike as f32 / 80.0;
    corners[spike] = [0.5 + 0.6 * angle.cos(), 0.5 + 0.6 * angle.sin()];
    with_border(smooth_loop(&corners), 0.001)
}

/// F9: two nodes (below the border recursion's three-node threshold).
fn f9() -> Vec<PathNode> {
    with_border(square(&[[0.3, 0.4], [0.7, 0.6]]), 0.01)
}

/// F10: three nodes with a feather; the smallest border recursion.
fn f10() -> Vec<PathNode> {
    with_border(square(&[[0.3, 0.25], [0.7, 0.4], [0.55, 0.8]]), 0.015)
}

/// F11: smooth loop with a per-node feather. Every segment ends in two
/// different radii, which is where `_smoothstep`'s promoted multiply and add
/// shows: an all-`f32` form drifts by one ulp.
fn f11() -> Vec<PathNode> {
    with_border_per_node(f2(), &[0.02, 0.03, 0.025, 0.035])
}

/// F12: six-node smooth ring, per-node feather (same promotion, other shape).
fn f12() -> Vec<PathNode> {
    with_border_per_node(
        smooth_loop(&loop_corners(6, 0.28)),
        &[0.01, 0.02, 0.03, 0.02, 0.015, 0.025],
    )
}

/// F14: F2's node order reversed with the controls left in place (a bare
/// reversal, unlike `reverse_path`'s control swap). The border crosses itself
/// heavily: this is the shape that drives the scan past the wrap point.
fn f14() -> Vec<PathNode> {
    with_border(f2(), 0.03).into_iter().rev().collect()
}

/// F15: sharp triangle with a feather wide enough for skip zones.
fn f15() -> Vec<PathNode> {
    with_border(square(&[[0.5, 0.15], [0.85, 0.75], [0.15, 0.75]]), 0.05)
}

/// F16: sharp pentagram (star traversal order): two crossings, one skip zone.
fn f16() -> Vec<PathNode> {
    with_border(
        square(&[[0.5, 0.1], [0.2, 0.85], [0.9, 0.4], [0.1, 0.4], [0.8, 0.85]]),
        0.01,
    )
}

/// F17: two coincident sharp nodes at the head of the list, feathered: the
/// first segment degenerates and takes the segment-tail repair's else arm.
fn f17() -> Vec<PathNode> {
    with_border(
        square(&[[0.3, 0.3], [0.3, 0.3], [0.6, 0.25], [0.7, 0.6], [0.4, 0.75]]),
        0.02,
    )
}

/// F18: the same coincident pair in the middle of the list (the
/// `position >= 6 * nb + 4` arm of the segment-tail repair).
fn f18() -> Vec<PathNode> {
    with_border(
        square(&[
            [0.3, 0.3],
            [0.6, 0.25],
            [0.6, 0.25],
            [0.7, 0.6],
            [0.4, 0.75],
        ]),
        0.02,
    )
}

/// F19: the F8b 80-node spike loop at a feather that self-intersects; the
/// optimization pass runs on a long border here.
fn f19() -> Vec<PathNode> {
    let mut corners = loop_corners(80, 0.3);
    let spike = 10;
    let angle = std::f32::consts::TAU * spike as f32 / 80.0;
    corners[spike] = [0.5 + 0.6 * angle.cos(), 0.5 + 0.6 * angle.sin()];
    with_border(smooth_loop(&corners), 0.004)
}

/// F20: three nodes on one spot: every border sample is unset, the search
/// bails out, and the path samples are copied onto the border.
fn f20() -> Vec<PathNode> {
    with_border(square(&[[0.4, 0.4], [0.4, 0.4], [0.4, 0.4]]), 0.01)
}

fn flat(nodes: &[PathNode]) -> Vec<f32> {
    let mut out = Vec::with_capacity(nodes.len() * 9);
    for node in nodes {
        out.extend_from_slice(&node.corner);
        out.extend_from_slice(&node.ctrl1);
        out.extend_from_slice(&node.ctrl2);
        out.extend_from_slice(&node.border);
        out.push(node.state as f32);
    }
    out
}

fn assert_bits_eq(ours: &[f32], theirs: &[f32], label: &str) {
    assert_eq!(ours.len(), theirs.len(), "{label}: length");
    for (i, (a, b)) in ours.iter().zip(theirs.iter()).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "{label}: sample {i}: {a} != {b}");
    }
}

fn space_for(crop: [i32; 2]) -> Box<dyn MaskSpace> {
    if crop == [0, 0] {
        Box::new(IdentitySpace)
    } else {
        Box::new(CropSpace::new(crop[0], crop[1]))
    }
}

/// Runs one fixture in one space; asserts the oracle and our output agree
/// bitwise and that every feather fixture sits in the no-skip-zone domain.
fn check(nodes: &[PathNode], image: (u32, u32), crop: [i32; 2], label: &str, with_border: bool) {
    let space = space_for(crop);
    let ours = path_points(nodes, image, space.as_ref(), with_border);
    let (theirs_points, theirs_border) = probe_mask_path_pts(
        &flat(nodes),
        (image.0 as i32, image.1 as i32),
        (crop[0], crop[1]),
        with_border,
    )
    .unwrap();

    assert_bits_eq(&ours.points, &theirs_points, &format!("{label} points"));
    if !with_border {
        assert!(ours.border.is_none());
        assert!(theirs_border.is_empty());
        return;
    }
    let border = ours.border.as_ref().unwrap();
    assert_bits_eq(border, &theirs_border, &format!("{label} border"));

    // Domain guard: no self-intersection means no skip zone, and the refill
    // prefix runs before any skip zone could be written.
    let head = 3 * nodes.len();
    for i in head..theirs_border.len() / 2 {
        assert_ne!(
            theirs_border[i * 2],
            INVALID_COORDINATE,
            "{label}: border sample {i} is a skip zone; fixture is out of domain"
        );
        assert_ne!(
            border[i * 2],
            INVALID_COORDINATE,
            "{label}: our border sample {i} is a skip zone"
        );
    }
}

fn check_pair(nodes: &[PathNode], label: &str, with_border: bool) {
    check(
        nodes,
        (IMAGE_W, IMAGE_H),
        [0, 0],
        &format!("{label} identity"),
        with_border,
    );
    check(
        nodes,
        UNCROPPED,
        CROP,
        &format!("{label} crop"),
        with_border,
    );

    // Positive control: the loader crop must move the output.
    let uncropped = path_points(nodes, UNCROPPED, &IdentitySpace, with_border);
    let cropped = path_points(
        nodes,
        UNCROPPED,
        &CropSpace::new(CROP[0], CROP[1]),
        with_border,
    );
    let (u, c) = match (uncropped.border.as_ref(), cropped.border.as_ref()) {
        (Some(u), Some(c)) => (u, c),
        _ => (&uncropped.points, &cropped.points),
    };
    assert_ne!(
        c[0].to_bits(),
        u[0].to_bits(),
        "{label}: crop positive control did not move the output"
    );
}

#[test]
fn path_geometry_matches_oracle_bitwise() {
    check_pair(&f1(), "F1 sharp square", false);
    check_pair(&f2(), "F2 smooth loop", true);
    check_pair(&f3(), "F3 sharp feather", true);
    check_pair(&with_border(f2(), 0.03), "F4 smooth feather", true);
    check_pair(&f6(), "F6 mixed", true);
    check_pair(&f7(), "F7 coincident sharp", false);
    check_pair(&f8a(), "F8a dense 40", true);
    check_pair(&f8b(), "F8b dense 80 spike", true);
    check_pair(&f9(), "F9 two nodes", true);
    check_pair(&f10(), "F10 three nodes", true);
}

#[test]
fn reversed_order_moves_the_feather() {
    let forward = with_border(f2(), 0.03);
    let reversed = reverse_path(&forward);
    check_pair(&reversed, "F5 reversed", true);
    let a = path_points(&forward, (IMAGE_W, IMAGE_H), &IdentitySpace, true);
    let b = path_points(&reversed, (IMAGE_W, IMAGE_H), &IdentitySpace, true);
    assert_ne!(
        a.border.unwrap()[0].to_bits(),
        b.border.unwrap()[0].to_bits(),
        "F5: reversing the nodes must flip the feather side"
    );
}

#[test]
fn points_without_border_match_oracle() {
    let nodes = with_border(f1(), 0.03);
    let ours = path_points(&nodes, (IMAGE_W, IMAGE_H), &IdentitySpace, false);
    assert!(ours.border.is_none());
    let (theirs_points, theirs_border) = probe_mask_path_pts(
        &flat(&nodes),
        (IMAGE_W as i32, IMAGE_H as i32),
        (0, 0),
        false,
    )
    .unwrap();
    assert!(theirs_border.is_empty());
    assert_bits_eq(&ours.points, &theirs_points, "no-border points");
}

#[test]
fn varying_feather_matches_oracle_bitwise() {
    // Task 0 gate: a per-node feather makes the two radii of a segment
    // differ, so `_smoothstep`'s last multiply/add must be promoted to f64
    // like upstream's double literals. An all-f32 form misses by one ulp.
    check_pair(&f11(), "F11 varying feather loop", true);
    check_pair(&f12(), "F12 varying feather ring", true);
}

/// Runs one self-intersecting fixture on both frames. Each arm must show at
/// least one skip zone on the oracle side — proof the fixture really is in the
/// self-intersection domain — and every sample must match bitwise, the head
/// skip-zone registers included.
fn check_skip_zones(nodes: &[PathNode], label: &str) {
    let head = 3 * nodes.len();
    for (arm, image, crop) in [
        ("identity", (IMAGE_W, IMAGE_H), [0, 0]),
        ("cropped", UNCROPPED, CROP),
    ] {
        let space = space_for(crop);
        let ours = path_points(nodes, image, space.as_ref(), true);
        let (theirs_points, theirs_border) = probe_mask_path_pts(
            &flat(nodes),
            (image.0 as i32, image.1 as i32),
            (crop[0], crop[1]),
            true,
        )
        .unwrap();

        assert_bits_eq(
            &ours.points,
            &theirs_points,
            &format!("{label} {arm} points"),
        );
        let border = ours.border.as_ref().unwrap();
        assert!(
            (head..theirs_border.len() / 2)
                .any(|i| theirs_border[i * 2].to_bits() == INVALID_COORDINATE.to_bits()),
            "{label} {arm}: oracle border has no skip zone; fixture left the self-intersection domain"
        );
        assert_bits_eq(border, &theirs_border, &format!("{label} {arm} border"));
    }
    assert_crop_moves(nodes, label);
}

/// The collapsed shape: every node on one spot. The search bails out before
/// the scan, the copy loop puts the path samples onto the border, and the
/// oracle's border sampling equals its path samples with no skip zone.
fn check_collapsed(nodes: &[PathNode], label: &str) {
    let head = 3 * nodes.len();
    for (arm, image, crop) in [
        ("identity", (IMAGE_W, IMAGE_H), [0, 0]),
        ("cropped", UNCROPPED, CROP),
    ] {
        let space = space_for(crop);
        let ours = path_points(nodes, image, space.as_ref(), true);
        let (theirs_points, theirs_border) = probe_mask_path_pts(
            &flat(nodes),
            (image.0 as i32, image.1 as i32),
            (crop[0], crop[1]),
            true,
        )
        .unwrap();

        assert_bits_eq(
            &ours.points,
            &theirs_points,
            &format!("{label} {arm} points"),
        );
        let border = ours.border.as_ref().unwrap();
        assert_eq!(
            border.len(),
            theirs_border.len(),
            "{label} {arm}: border length"
        );
        assert_eq!(
            ours.points.len(),
            border.len(),
            "{label} {arm}: border and path sample counts differ; fixture is not the collapsed shape"
        );
        assert_bits_eq(border, &theirs_border, &format!("{label} {arm} border"));
        for i in head..border.len() / 2 {
            assert_ne!(
                theirs_border[i * 2].to_bits(),
                INVALID_COORDINATE.to_bits(),
                "{label} {arm}: oracle border sample {i} is a skip zone"
            );
            assert_eq!(
                theirs_border[i * 2].to_bits(),
                theirs_points[i * 2].to_bits(),
                "{label} {arm}: oracle border sample {i} x differs from the path sample"
            );
            assert_eq!(
                theirs_border[i * 2 + 1].to_bits(),
                theirs_points[i * 2 + 1].to_bits(),
                "{label} {arm}: oracle border sample {i} y differs from the path sample"
            );
        }
    }
    assert_crop_moves(nodes, label);
}

/// The loader crop must move the output: same positive control `check_pair`
/// asserts, needed here because those fixtures cannot use `check`.
fn assert_crop_moves(nodes: &[PathNode], label: &str) {
    let uncropped = path_points(nodes, UNCROPPED, &IdentitySpace, true);
    let cropped = path_points(nodes, UNCROPPED, &CropSpace::new(CROP[0], CROP[1]), true);
    let (u, c) = match (uncropped.border.as_ref(), cropped.border.as_ref()) {
        (Some(u), Some(c)) => (u, c),
        _ => (&uncropped.points, &cropped.points),
    };
    assert_ne!(
        c[0].to_bits(),
        u[0].to_bits(),
        "{label}: crop positive control did not move the output"
    );
}

#[test]
fn self_intersection_skip_zones_match_oracle_bitwise() {
    // F1 without a feather still self-intersects at the sharp corners.
    check_skip_zones(&f1(), "F13 sharp square skip zones");
    check_skip_zones(&f14(), "F14 bare reversed feather");
    check_skip_zones(&f15(), "F15 sharp feather 0.05");
    check_skip_zones(&f16(), "F16 sharp pentagram");
    check_skip_zones(&f17(), "F17 coincident at the head");
    check_skip_zones(&f18(), "F18 coincident in the middle");
    check_skip_zones(&f19(), "F19 dense spike feather");
    check_collapsed(&f20(), "F20 all nodes on one spot");
}

#[test]
fn wrapped_skip_zone_uses_the_head_registers() {
    // F14's crossings wrap past the scan start; a `v > w` pair whose end lies
    // beyond the control head is the only path that writes the first sample
    // pair to `(INVALID, w)`.
    let nodes = f14();
    let head = 6 * nodes.len();
    for (arm, image, crop) in [
        ("identity", (IMAGE_W, IMAGE_H), [0, 0]),
        ("cropped", UNCROPPED, CROP),
    ] {
        let space = space_for(crop);
        let border = path_points(&nodes, image, space.as_ref(), true)
            .border
            .unwrap();
        assert_eq!(
            border[head].to_bits(),
            INVALID_COORDINATE.to_bits(),
            "{arm}: first sample x should be the wrapped skip-zone register"
        );
        assert_ne!(
            border[head + 1].to_bits(),
            INVALID_COORDINATE.to_bits(),
            "{arm}: first sample y should hold the wrapped end index"
        );
    }
}

// ---------------------------------------------------------------------------
// B14-1b′-3: the ROI rasterizer, `_path_get_mask_roi`
// ---------------------------------------------------------------------------

/// One ROI over one frame: upstream's `dt_iop_roi_t` fields plus the frame
/// and loader crop the mask space needs.
#[derive(Clone, Copy)]
struct RoiSpec {
    image: (u32, u32),
    crop: [i32; 2],
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f32,
}

impl RoiSpec {
    fn geometry(self) -> RoiGeometry {
        RoiGeometry {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            scale: self.scale,
            image_width: self.image.0,
            image_height: self.image.1,
        }
    }

    fn region(self) -> MaskRegion {
        MaskRegion {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            scale: self.scale,
            image_width: self.image.0 as i32,
            image_height: self.image.1 as i32,
            crop_x: self.crop[0],
            crop_y: self.crop[1],
        }
    }

    fn pixels(self) -> usize {
        (self.width * self.height) as usize
    }
}

/// Runs our rasterizer and the oracle over the same prefill.
fn run_roi(
    nodes: &[PathNode],
    roi: RoiSpec,
    prefill: f32,
) -> (PathRoiOutcome, [i32; 4], [i32; 4], Vec<f32>, Vec<f32>) {
    let space = space_for(roi.crop);
    let mut ours = vec![prefill; roi.pixels()];
    let mut extent = MaskExtent {
        x0: -7,
        y0: -7,
        x1: -7,
        y1: -7,
    };
    let outcome = path_mask_roi(
        nodes,
        &roi.geometry(),
        space.as_ref(),
        &mut ours,
        Some(&mut extent),
    )
    .unwrap();

    let mut theirs = vec![prefill; roi.pixels()];
    let (theirs_ok, theirs_extent) =
        probe_mask_path_roi(&flat(nodes), &roi.region(), &mut theirs).unwrap();

    match outcome {
        PathRoiOutcome::Drawn => assert_eq!(theirs_ok, 1, "return value"),
        PathRoiOutcome::NotEnoughPoints => assert_eq!(theirs_ok, 0, "return value"),
    }
    (
        outcome,
        [extent.x0, extent.y0, extent.x1, extent.y1],
        theirs_extent,
        ours,
        theirs,
    )
}

/// Compares one fixture over one ROI, whole buffer included: the bits outside
/// the drawn area are part of the contract.
fn check_roi(
    nodes: &[PathNode],
    roi: RoiSpec,
    prefill: f32,
    label: &str,
) -> (PathRoiOutcome, [i32; 4]) {
    let (outcome, extent, theirs_extent, ours, theirs) = run_roi(nodes, roi, prefill);
    assert_eq!(extent, theirs_extent, "{label}: extent");
    assert_bits_eq(&ours, &theirs, label);
    (outcome, extent)
}

/// The positive control: shifting the ROI must move the rasterized output
/// (or its extent). Same fixture, same buffer size.
fn assert_roi_moves(nodes: &[PathNode], roi: RoiSpec, shift: i32, label: &str) {
    let moved = RoiSpec {
        x: roi.x + shift,
        ..roi
    };
    let (_, extent_a, _, ours_a, _) = run_roi(nodes, roi, 0.0);
    let (_, extent_b, _, ours_b, _) = run_roi(nodes, moved, 0.0);
    let moved_buffer = ours_a
        .iter()
        .zip(ours_b.iter())
        .any(|(a, b)| a.to_bits() != b.to_bits());
    assert!(
        extent_a != extent_b || moved_buffer,
        "{label}: shifting the ROI by {shift} changed nothing"
    );
}

fn big_square() -> Vec<PathNode> {
    with_border(
        square(&[[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]]),
        0.02,
    )
}

fn full_frame() -> RoiSpec {
    RoiSpec {
        image: (IMAGE_W, IMAGE_H),
        crop: [0, 0],
        x: 0,
        y: 0,
        width: IMAGE_W as i32,
        height: IMAGE_H as i32,
        scale: 1.0,
    }
}

/// A small region the F2 loop crosses, so shifting it must change the
/// rasterized edge. Used as the positive control where the case's own region
/// sits wholly inside (or wholly outside) the shape and a shift would not
/// move a single pixel.
fn boundary_roi() -> RoiSpec {
    RoiSpec {
        x: 1500,
        y: 800,
        width: 500,
        height: 400,
        ..full_frame()
    }
}

#[test]
fn roi_full_frame_matches_oracle() {
    // Only two full-frame arms: 88 MB per side, each freed before the next.
    let roi = full_frame();
    check_roi(&f2(), roi, 0.0, "full frame smooth loop");
    check_roi(
        &with_border(f2(), 0.03),
        roi,
        0.0,
        "full frame feathered loop",
    );

    // Positive control: a region the loop crosses must react to the ROI.
    assert_roi_moves(&f2(), boundary_roi(), 40, "full frame control");
}

#[test]
fn roi_scaled_offset_matches_oracle() {
    // Half resolution and a nonzero origin: the path crosses the right and
    // bottom edges after the shift/scale (the two upper passes rewrite 0
    // points, the two lower ones 17406 / 12605).
    let roi = RoiSpec {
        x: 100,
        y: 80,
        width: 2000,
        height: 1500,
        scale: 0.5,
        ..full_frame()
    };
    let (_, extent) = check_roi(&big_square(), roi, 0.0, "scaled offset");
    assert_eq!(extent, [146, 70, 2000, 1500], "scaled offset: clipped box");
    assert_roi_moves(&big_square(), roi, 40, "scaled offset control");
}

#[test]
fn roi_crop_all_four_edges_matches_oracle() {
    // Boxes the path on all four sides: each crop pass rewrites points
    // (9569 / 4494 / 8082 / 8669 on the identity frame).
    let roi = RoiSpec {
        x: 2000,
        y: 1000,
        width: 2400,
        height: 1800,
        ..full_frame()
    };
    let (outcome, extent) = check_roi(&f2(), roi, 0.0, "crop four edges");
    assert_eq!(outcome, PathRoiOutcome::Drawn);
    assert_eq!(extent, [0, 0, 2400, 1800], "path covers the whole region");
    assert_roi_moves(&f2(), roi, 40, "crop four edges control");
}

#[test]
fn roi_inside_path_matches_oracle() {
    // A small region wholly inside the loop: no node lands in it, and the
    // coarse middle-row scan sees an odd number of samples, so upstream
    // fills the stamp and skips the feather.
    let roi = RoiSpec {
        x: 2800,
        y: 1800,
        width: 200,
        height: 200,
        ..full_frame()
    };
    let (outcome, extent) = check_roi(&f2(), roi, 0.0, "inside path");
    assert_eq!(outcome, PathRoiOutcome::Drawn);
    assert_eq!(extent, [0, 0, 200, 200], "encircled: the whole region");
    let (_, _, _, ours, _) = run_roi(&f2(), roi, 0.0);
    assert!(
        ours.iter().all(|v| *v == 1.0),
        "encircled: every pixel is 1"
    );
    assert_roi_moves(&f2(), boundary_roi(), 40, "inside path control");
}

#[test]
fn roi_outside_path_leaves_the_buffer_alone() {
    // Neither the path nor its feather reaches the corner; the nonzero
    // prefill proves not a single byte moved.
    let roi = RoiSpec {
        x: 0,
        y: 0,
        width: 100,
        height: 100,
        ..full_frame()
    };
    let (outcome, extent) = check_roi(&f2(), roi, 0.25, "outside path");
    assert_eq!(outcome, PathRoiOutcome::Drawn);
    assert_eq!(extent, [0, 0, 0, 0]);
    let (_, _, _, ours, _) = run_roi(&f2(), roi, 0.25);
    assert!(
        ours.iter().all(|v| *v == 0.25),
        "outside path: buffer untouched"
    );

    // Positive control: a region the path does reach is not empty.
    let inside = RoiSpec {
        x: 2400,
        y: 1200,
        width: 600,
        height: 400,
        ..full_frame()
    };
    let (_, _, _, reached, _) = run_roi(&f2(), inside, 0.0);
    assert!(reached.iter().any(|v| *v != 0.0), "control region is empty");
}

#[test]
fn roi_feather_only_matches_oracle() {
    // Above the loop's topmost path sample (y >= 823.8) but inside the
    // feather's reach (y >= 708.6): only the falloff writes, so no pixel
    // reaches 1.
    let roi = RoiSpec {
        x: 2700,
        y: 710,
        width: 400,
        height: 110,
        ..full_frame()
    };
    let (outcome, extent) = check_roi(&with_border(f2(), 0.03), roi, 0.0, "feather only");
    assert_eq!(outcome, PathRoiOutcome::Drawn);
    assert_ne!(extent, [0, 0, 0, 0]);
    let (_, _, _, ours, _) = run_roi(&with_border(f2(), 0.03), roi, 0.0);
    assert!(ours.iter().all(|v| *v < 1.0), "feather only: no hard fill");
    assert!(ours.iter().any(|v| *v > 0.0), "feather only: some falloff");
    assert_roi_moves(&with_border(f2(), 0.03), roi, 10, "feather only control");
}

#[test]
fn roi_skip_zones_match_oracle() {
    // Both sentinel kinds of the border array: the pentagram's skip zones
    // jump to a target (F15: "jump to ..."), and its truncated tail lands on
    // the "end of the border path" pair (F15: "end sentinel at i=46929").
    for (label, nodes) in [("F15 sharp feather", f15()), ("F16 pentagram", f16())] {
        let head = 3 * nodes.len();
        let border = path_points(&nodes, (IMAGE_W, IMAGE_H), &IdentitySpace, true)
            .border
            .unwrap();
        assert!(
            (head..border.len() / 2)
                .any(|i| border[i * 2].to_bits() == INVALID_COORDINATE.to_bits()),
            "{label}: fixture has no skip zone"
        );

        let roi = RoiSpec {
            x: 2000,
            y: 1000,
            width: 1800,
            height: 1800,
            ..full_frame()
        };
        check_roi(&nodes, roi, 0.0, label);
        assert_roi_moves(&nodes, roi, 40, label);
    }
}

#[test]
fn roi_prefilled_buffer_keeps_the_outside() {
    // The extent-bounded clear must leave the prefill outside `[x0,x1) x
    // [y0,y1)` alone; inside, the falloff's MAX keeps the larger of prefill
    // and falloff, which the oracle sees too.
    let roi = RoiSpec {
        x: 2000,
        y: 1000,
        width: 2400,
        height: 1800,
        ..full_frame()
    };
    let (_, extent) = check_roi(&f2(), roi, 0.25, "prefilled extent");
    assert_eq!(extent, [0, 0, 2400, 1800], "this arm covers the buffer");

    // The half-scale arm's box starts at (146, 70): a band of prefill outside
    // it must survive, which the whole-buffer arm above cannot show.
    let scaled = RoiSpec {
        x: 100,
        y: 80,
        width: 2000,
        height: 1500,
        scale: 0.5,
        ..full_frame()
    };
    let (_, extent) = check_roi(&big_square(), scaled, 0.25, "prefilled scaled");
    let (x0, y0, x1, y1) = (extent[0], extent[1], extent[2], extent[3]);
    assert!(
        x0 > 0 || y0 > 0 || x1 < scaled.width || y1 < scaled.height,
        "extent covers the whole buffer; the margin cannot be observed"
    );
    let (_, _, _, ours, _) = run_roi(&big_square(), scaled, 0.25);
    let width = scaled.width as usize;
    let mut outside = 0;
    for y in 0..scaled.height as usize {
        for x in 0..width {
            let v = ours[y * width + x];
            let inside = (x as i32) >= x0 && (x as i32) < x1 && (y as i32) >= y0 && (y as i32) < y1;
            if !inside {
                assert_eq!(
                    v.to_bits(),
                    0.25f32.to_bits(),
                    "prefill kept outside the extent"
                );
                outside += 1;
            }
        }
    }
    assert!(
        outside > 0,
        "no pixel outside the extent; assertion was vacuous"
    );
}

#[test]
fn roi_loader_crop_matches_oracle() {
    // The same geometry through `CropSpace` on the uncropped frame; the crop
    // arm must differ from the identity arm, which is the positive control
    // that the space really ran.
    let roi = RoiSpec {
        image: UNCROPPED,
        crop: CROP,
        x: 2000,
        y: 1000,
        width: 2400,
        height: 1800,
        scale: 1.0,
    };
    check_roi(&with_border(f2(), 0.03), roi, 0.0, "loader crop");
    assert_roi_moves(&with_border(f2(), 0.03), roi, 40, "loader crop control");

    let identity = RoiSpec {
        crop: [0, 0],
        ..roi
    };
    let (_, _, _, cropped, _) = run_roi(&with_border(f2(), 0.03), roi, 0.0);
    let (_, _, _, uncropped, _) = run_roi(&with_border(f2(), 0.03), identity, 0.0);
    assert!(
        cropped
            .iter()
            .zip(uncropped.iter())
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "loader crop: the space changed nothing"
    );
}

#[test]
fn roi_without_extent_skips_the_clear() {
    // A nonzero prefill and a region whose extent starts at (146, 70): the
    // `Some` arm clears the box (pixels inside it that the falloff never
    // touches go to 0), while `None` has no clear and keeps the prefill there.
    let nodes = big_square();
    let roi = RoiSpec {
        x: 100,
        y: 80,
        width: 2000,
        height: 1500,
        scale: 0.5,
        ..full_frame()
    };
    let space = IdentitySpace;
    let mut without = vec![0.25f32; roi.pixels()];
    let outcome = path_mask_roi(&nodes, &roi.geometry(), &space, &mut without, None).unwrap();
    assert_eq!(outcome, PathRoiOutcome::Drawn);

    let (_, extent, _, with, _) = run_roi(&nodes, roi, 0.25);
    let (x0, y0, x1, y1) = (extent[0], extent[1], extent[2], extent[3]);
    assert!(
        x0 > 0 || y0 > 0 || x1 < roi.width || y1 < roi.height,
        "extent covers the whole buffer; the clear would be indistinguishable"
    );

    let row_stride = roi.width as usize;
    let mut cleared = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let index = y as usize * row_stride + x as usize;
            if with[index] == 0.0 {
                assert_eq!(
                    without[index].to_bits(),
                    0.25f32.to_bits(),
                    "no-extent arm must keep the prefill where the extent arm cleared"
                );
                cleared += 1;
            }
        }
    }
    assert!(
        cleared > 0,
        "the extent arm cleared no pixel inside the box"
    );
}

#[test]
fn roi_too_few_points() {
    // An empty node list: the geometry has no sample at all, so upstream's
    // `points_count <= 2` arm returns 0 before touching the buffer. Any node
    // list contributes at least the `3 * nb` control head, so this is the
    // only way into the arm.
    let nodes: [PathNode; 0] = [];
    let roi = RoiSpec {
        x: 2400,
        y: 1200,
        width: 400,
        height: 300,
        ..full_frame()
    };
    let space = IdentitySpace;
    let mut ours = vec![0.125f32; roi.pixels()];
    let mut extent = MaskExtent {
        x0: -7,
        y0: -7,
        x1: -7,
        y1: -7,
    };
    let outcome = path_mask_roi(
        &nodes,
        &roi.geometry(),
        &space,
        &mut ours,
        Some(&mut extent),
    )
    .unwrap();
    assert_eq!(outcome, PathRoiOutcome::NotEnoughPoints);
    // Upstream returns before the extent write; both sides must leave it be.
    assert_eq!(
        [extent.x0, extent.y0, extent.x1, extent.y1],
        [-7, -7, -7, -7]
    );
    assert!(
        ours.iter().all(|v| *v == 0.125),
        "no points: buffer untouched"
    );

    let mut theirs = vec![0.125f32; roi.pixels()];
    let (ok, _) = probe_mask_path_roi(&flat(&nodes), &roi.region(), &mut theirs).unwrap();
    assert_eq!(ok, 0, "upstream return value");
    assert_bits_eq(&ours, &theirs, "empty node list");
}

/// B14-1b'-3g #3: `path_in_roi` 的整数判定是 `xx > 1`（一像素内缩的整数
/// 采样环）。改成 `xx > 0` 会把截断落在 {0, 1} 的采样也算进来，本用例即红。
/// 搜索读数：8 形 × {1, 0.5} × {identity, [4,2]} × {8,16,32}² × 全位置共
/// 144480 候选的首个不同（`shape=0`：`[(0.30,0.30),(0.70,0.30),(0.50,0.72)]`
/// 无羽化；ROI `(21,13,8,8)`，scale 1，identity）。
#[test]
fn roi_edge_inset_matches_oracle() {
    let nodes = square(&[[0.30, 0.30], [0.70, 0.30], [0.50, 0.72]]);
    let roi = RoiSpec {
        image: (64, 48),
        crop: [0, 0],
        x: 21,
        y: 13,
        width: 8,
        height: 8,
        scale: 1.0,
    };
    check_roi(&nodes, roi, 0.0, "edge inset");
    // Positive control: the triangle's top edge is flat, so an x shift moves
    // nothing; shifting down must change the buffer (the empty top row drops
    // out). A covering region is also non-empty, so the shape itself renders.
    let (_, _, _, ours_a, _) = run_roi(&nodes, roi, 0.0);
    let down = RoiSpec {
        y: roi.y + 8,
        ..roi
    };
    let (_, _, _, ours_b, _) = run_roi(&nodes, down, 0.0);
    assert!(
        ours_a
            .iter()
            .zip(ours_b.iter())
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "edge inset control: shifting the ROI down changed nothing"
    );
    let covering = RoiSpec {
        x: 8,
        y: 8,
        width: 48,
        height: 32,
        ..roi
    };
    let (_, _, _, reached, _) = run_roi(&nodes, covering, 0.0);
    assert!(
        reached.iter().any(|v| *v != 0.0),
        "edge inset control: covering region is empty"
    );
}

/// B14-1b'-3g #8: 填实扫描的翻转条件是 `v > 0.5`。`extent = None` 时盒内不
/// 清零，0.5 预填保留，扫描读到恰好 0.5 的格子才翻转；改成 `v >= 0.5` 即红。
/// 这是上游合同（「缓冲区全零，除非给 extent」）之外的输入，只为钉比较符：
/// 对照架侧走 `probe_mask_path_roi_no_extent`（NULL extent；与
/// `probe_mask_path_roi` 同形但不传 extent，上游三处 extent 写全有守卫）。
#[test]
fn roi_half_prefill_no_extent_matches_oracle() {
    let nodes = square(&[[0.30, 0.30], [0.70, 0.30], [0.50, 0.72]]);
    let roi = RoiSpec {
        image: (64, 48),
        crop: [0, 0],
        x: 16,
        y: 12,
        width: 32,
        height: 24,
        scale: 1.0,
    };
    let space = space_for(roi.crop);
    let mut ours = vec![0.5f32; roi.pixels()];
    let outcome = path_mask_roi(&nodes, &roi.geometry(), space.as_ref(), &mut ours, None).unwrap();
    let mut theirs = vec![0.5f32; roi.pixels()];
    let ok = probe_mask_path_roi_no_extent(&flat(&nodes), &roi.region(), &mut theirs).unwrap();
    match outcome {
        PathRoiOutcome::Drawn => assert_eq!(ok, 1, "no extent return"),
        PathRoiOutcome::NotEnoughPoints => assert_eq!(ok, 0, "no extent return"),
    }
    assert_bits_eq(&ours, &theirs, "half prefill no extent");

    // Positive control 1: shifting the ROI must move the stamp.
    let shifted = RoiSpec {
        x: roi.x + 8,
        ..roi
    };
    let mut moved = vec![0.5f32; shifted.pixels()];
    path_mask_roi(
        &nodes,
        &shifted.geometry(),
        space.as_ref(),
        &mut moved,
        None,
    )
    .unwrap();
    assert!(
        ours.iter()
            .zip(moved.iter())
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "no extent control: shifting the ROI changed nothing"
    );
    // Positive control 2: `Some` clears the box to zero, `None` keeps the
    // 0.5 prefill (B14-1b'-3 #10 已有形）；同 ROI 下两者必不同。
    let mut ext = MaskExtent {
        x0: -7,
        y0: -7,
        x1: -7,
        y1: -7,
    };
    let mut cleared = vec![0.5f32; roi.pixels()];
    path_mask_roi(
        &nodes,
        &roi.geometry(),
        space.as_ref(),
        &mut cleared,
        Some(&mut ext),
    )
    .unwrap();
    assert!(
        ours.iter()
            .zip(cleared.iter())
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "no extent control: Some and None agree"
    );
}

/// B14-1b'-3g #7: 填实扫描含末列（`for xx in xxmin..=xxmax`）。改成不含末列，
/// 末列为内部的行即红。搜索读数：12 形 × 4 scale × 2 空间 × {8,16,32}² ×
/// 全位置共 433440 候选的首个不同（`shape=8` 缺口四边形；ROI `(44,38,8,8)`，
/// scale 2，crop `[4,2]`）。
#[test]
fn roi_fill_last_column_matches_oracle() {
    let nodes = square(&[
        [0.20, 0.20],
        [0.80, 0.20],
        [0.80, 0.80],
        [0.50, 0.80],
        [0.50, 0.50],
        [0.20, 0.50],
    ]);
    let roi = RoiSpec {
        image: (64, 48),
        crop: [4, 2],
        x: 44,
        y: 38,
        width: 8,
        height: 8,
        scale: 2.0,
    };
    check_roi(&nodes, roi, 0.0, "last column");
    // Positive control: shifting down must change the buffer; a covering
    // region is also non-empty, so the shape itself renders. (An x shift
    // moves nothing on this edge, same as the #3 fixture's flat top.)
    let (_, _, _, ours_a, _) = run_roi(&nodes, roi, 0.0);
    let down = RoiSpec {
        y: roi.y + 8,
        ..roi
    };
    let (_, _, _, ours_b, _) = run_roi(&nodes, down, 0.0);
    assert!(
        ours_a
            .iter()
            .zip(ours_b.iter())
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "last column control: shifting the ROI down changed nothing"
    );
    let covering = RoiSpec {
        x: 36,
        y: 30,
        width: 24,
        height: 16,
        ..roi
    };
    let (_, _, _, reached, _) = run_roi(&nodes, covering, 0.0);
    assert!(
        reached.iter().any(|v| *v != 0.0),
        "last column control: covering region is empty"
    );
}
