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
    clippy::assert_is_empty
)]

use lightamer_blend::mask::{CropSpace, IdentitySpace, MaskSpace};
use lightamer_blend::path::{INVALID_COORDINATE, PathNode, path_points};
use lightamer_oracle::probe_mask_path_pts;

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
