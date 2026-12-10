// SPDX-License-Identifier: GPL-3.0-or-later
//! Bit-exact gate: our drawn-mask rasterizer against the verbatim upstream
//! `_circle_get_mask_roi` / `_gradient_get_mask_roi` / `_ellipse_get_mask_roi`
//! (B14-1a, ellipse B14-1b).
//!
//! The C side is the extracted function run through `mask_tu.c`'s crop
//! stubs: the modeled chain has exactly one transform, the loader crop, and
//! the stubs call the verbatim rawprepare `distort_*` fragments. Every sample
//! compares by `to_bits`: an off-by-one in the sparse-grid math shows up as a
//! different interpolation weight, so no tolerance is meaningful here.
//!
//! B14-1a assumed the transforms were the identity; the 22 MP gate refuted
//! that premise for the cropped DNG (uncropped 5920x3950, crop 140/96), so
//! the last test covers the uncropped frame plus the crop shift.
//!
//! Covered: grid steps 4/3/2/1 (scale 1.0/0.7/0.5/0.25), region offsets,
//! shapes fully inside / partly outside / fully outside, circle `border = 0`
//! (the 0/0 rim), gradient linear and sigmoidal, rotation and curvature, and
//! the compression floor (0.0005 behaves as 0.001). The fold gate composes
//! two single-shape oracle outputs with the upstream group expressions and
//! compares them to our two-member rasterization, including a first member
//! drawn fully outside the region and member inversion.

#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation
)]

use lightamer_blend::mask::{
    CircleShape, CropSpace, EllipseShape, GradientShape, IdentitySpace, MaskShapeSettings,
    MaskSpace, MaskSpec, RoiGeometry, Shape, rasterize,
};
use lightamer_oracle::{
    MaskRegion, probe_mask_circle_roi, probe_mask_ellipse_roi, probe_mask_gradient_roi,
};

const IMAGE_W: u32 = 5760;
const IMAGE_H: u32 = 3840;

/// The 22 MP gate sample's uncropped sensor size (`decode --dump`).
const UNCROPPED_W: u32 = 5920;
const UNCROPPED_H: u32 = 3950;
/// Its loader crop (`rawprepare` `left`/`top`).
const CROP: [i32; 2] = [140, 96];

fn roi(x: i32, y: i32, width: i32, height: i32, scale: f32) -> RoiGeometry {
    RoiGeometry {
        x,
        y,
        width,
        height,
        scale,
        image_width: IMAGE_W,
        image_height: IMAGE_H,
    }
}

fn region(r: &RoiGeometry) -> MaskRegion {
    region_with_crop(r, [0, 0])
}

fn region_with_crop(r: &RoiGeometry, crop: [i32; 2]) -> MaskRegion {
    MaskRegion {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
        image_width: i32::try_from(r.image_width).unwrap(),
        image_height: i32::try_from(r.image_height).unwrap(),
        crop_x: crop[0],
        crop_y: crop[1],
    }
}

/// Like [`roi`], but over the uncropped sensor frame.
fn roi_uncropped(x: i32, y: i32, width: i32, height: i32, scale: f32) -> RoiGeometry {
    RoiGeometry {
        x,
        y,
        width,
        height,
        scale,
        image_width: UNCROPPED_W,
        image_height: UNCROPPED_H,
    }
}

fn member(shape: Shape) -> MaskShapeSettings {
    MaskShapeSettings {
        shape,
        opacity: 1.0,
        invert: false,
    }
}

/// Asserts bit equality and names the first differing pixel with both bit
/// patterns, so a failure points at the math, not at "not equal".
fn assert_bits_eq(ours: &[f32], theirs: &[f32], label: &str) {
    assert_eq!(ours.len(), theirs.len(), "{label}: length");
    for (index, (a, b)) in ours.iter().zip(theirs).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{label}: pixel {index} differs (ours {:#010x} = {a}, oracle {:#010x} = {b})",
            a.to_bits(),
            b.to_bits()
        );
    }
}

#[test]
fn circle_matches_oracle_bitwise() {
    // The circle sits at the image center (rim at input x = 2880+960 and an
    // outer edge at +1152); each region straddles the feather band so the
    // grid interpolation is actually exercised, not an all-zero corner.
    let cases: [(RoiGeometry, [f32; 2], f32, f32, &str); 7] = [
        (
            roi(3820, 1890, 64, 48, 1.0),
            [0.5, 0.5],
            0.25,
            0.05,
            "inside-grid4",
        ),
        (
            roi(3830, 1900, 40, 30, 1.0),
            [0.5, 0.5],
            0.25,
            0.05,
            "offset-grid4",
        ),
        (
            roi(5370, 3440, 16, 12, 1.0),
            [0.9, 0.9],
            0.05,
            0.02,
            "corner-grid4",
        ),
        (
            roi(2670, 1340, 32, 24, 0.7),
            [0.5, 0.5],
            0.25,
            0.05,
            "half-grid3",
        ),
        (
            roi(1900, 950, 32, 24, 0.5),
            [0.5, 0.5],
            0.25,
            0.05,
            "half-grid2",
        ),
        (
            roi(945, 470, 16, 12, 0.25),
            [0.5, 0.5],
            0.25,
            0.05,
            "quarter-grid1",
        ),
        (roi(0, 0, 16, 12, 1.0), [-1.0, 0.2], 0.1, 0.01, "outside"),
    ];
    for (r, center, radius, border, label) in cases {
        let circle = CircleShape {
            center,
            radius,
            border,
        };
        let spec = MaskSpec::new(vec![member(Shape::Circle(circle))]);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        let extent = probe_mask_circle_roi(center, radius, border, &region(&r), &mut theirs)
            .expect("oracle accepts the region");
        eprintln!("mask-oracle: circle {label} extent {extent:?}");
        if label != "outside" {
            // A region that only saw the flat interior (or the flat outside)
            // would let "both do nothing" pass: require the falloff band.
            assert!(
                theirs.iter().any(|v| *v > 0.0 && *v < 1.0),
                "{label}: the region misses the feather band, gate is vacuous"
            );
            assert!(
                extent[2] > extent[0] && extent[3] > extent[1],
                "{label}: the shape drew nothing"
            );
        }
        assert_bits_eq(&ours, &theirs, label);
    }
    // border = 0: a grid point exactly on the rim divides 0/0. Upstream's
    // glib CLAMP passes the NaN through (both comparisons false), so a
    // Rust f32::clamp (which returns NaN too) matches, but a CLIP-style
    // clamp (NaN -> 0) does not. The ROI's y offset makes y == 1920 a grid
    // node (grid 4), which is where the NaN is born.
    let r = roi(3820, 1888, 64, 48, 1.0);
    let circle = CircleShape {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.0,
    };
    let spec = MaskSpec::new(vec![member(Shape::Circle(circle))]);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    probe_mask_circle_roi(circle.center, circle.radius, 0.0, &region(&r), &mut theirs).unwrap();
    assert!(
        theirs.iter().any(|v| v.is_nan()),
        "border-zero: the rim's 0/0 NaN path was not exercised"
    );
    assert_bits_eq(&ours, &theirs, "border-zero");
}

#[test]
fn gradient_matches_oracle_bitwise() {
    // Gradient distances are normalized by the image diagonal, so a small
    // region sees a nearly constant slice: these regions are wide enough
    // (1200 px and more, or a tiny compression) for the falloff to sweep.
    let cases: [(RoiGeometry, GradientShape, &str); 6] = [
        (
            roi(2600, 1700, 1200, 800, 1.0),
            GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.1,
                steepness: 1.0,
                curvature: 0.0,
                linear: false,
            },
            "sigmoid-grid4",
        ),
        (
            roi(2000, 1200, 1200, 800, 1.0),
            GradientShape {
                anchor: [0.3, 0.7],
                rotation: 30.0,
                compression: 0.5,
                steepness: 1.0,
                curvature: 0.4,
                linear: true,
            },
            "linear-rotated-curved",
        ),
        (
            roi(650, 425, 300, 200, 0.25),
            GradientShape {
                anchor: [0.3, 0.7],
                rotation: 30.0,
                compression: 0.5,
                steepness: 1.0,
                curvature: 0.4,
                linear: false,
            },
            "sigmoid-grid1",
        ),
        (
            roi(0, 0, 1440, 960, 0.25),
            GradientShape {
                anchor: [0.5, 0.5],
                rotation: -70.0,
                compression: 0.2,
                steepness: 1.0,
                curvature: -1.0,
                linear: false,
            },
            "rotated-curved-full",
        ),
        (
            roi(2600, 1700, 1200, 800, 1.0),
            GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.0005,
                steepness: 1.0,
                curvature: 0.0,
                linear: false,
            },
            "compression-floor",
        ),
        (
            roi(1300, 850, 600, 400, 0.5),
            GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.0005,
                steepness: 1.0,
                curvature: 0.0,
                linear: false,
            },
            "compression-floor-grid2",
        ),
    ];
    for (r, gradient, label) in cases {
        let spec = MaskSpec::new(vec![member(Shape::Gradient(gradient))]);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        let extent = probe_mask_gradient_roi(
            gradient.anchor,
            gradient.rotation,
            gradient.compression,
            gradient.steepness,
            gradient.curvature,
            gradient.linear,
            &region(&r),
            &mut theirs,
        )
        .expect("oracle accepts the region");
        eprintln!("mask-oracle: gradient {label} extent {extent:?}");
        assert!(
            theirs.iter().any(|v| v.to_bits() != theirs[0].to_bits()),
            "{label}: the plane is uniform ({} at 0..3, min {:?} max {:?}), gate is vacuous",
            theirs[0],
            theirs.iter().copied().reduce(f32::min),
            theirs.iter().copied().reduce(f32::max)
        );
        assert_bits_eq(&ours, &theirs, label);
    }
}

/// The loader-crop frame: shapes normalize against the uncropped sensor and
/// the crop shift runs through the verbatim rawprepare transforms.
///
/// The windows straddle the feather band in module coordinates (the circle
/// sits at (2820, 1879) after the 140/96 shift). Every case also runs the
/// B14-1a wrong model (active-area size, no crop) and requires a different
/// plane, so a rasterizer that skipped the shift cannot pass by accident.
#[test]
fn cropped_circle_matches_oracle_bitwise() {
    let circle_cases: [(RoiGeometry, &str); 3] = [
        (roi_uncropped(3820, 1890, 64, 48, 1.0), "crop-grid4"),
        (roi_uncropped(1900, 950, 32, 24, 0.5), "crop-grid2"),
        (roi_uncropped(945, 470, 16, 12, 0.25), "crop-grid1"),
    ];
    let circle = CircleShape {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
    };
    for (r, label) in circle_cases {
        let spec = MaskSpec::new(vec![member(Shape::Circle(circle))]);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &CropSpace::new(CROP[0], CROP[1]), &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        let extent = probe_mask_circle_roi(
            circle.center,
            circle.radius,
            circle.border,
            &region_with_crop(&r, CROP),
            &mut theirs,
        )
        .expect("oracle accepts the region");
        eprintln!("mask-oracle: {label} extent {extent:?}");
        assert!(
            ours.iter().any(|v| *v > 0.0 && *v < 1.0),
            "{label}: the region misses the feather band, gate is vacuous"
        );
        assert_bits_eq(&ours, &theirs, label);

        // Positive control: B14-1a's active-area frame with no shift.
        let control_roi = roi(r.x, r.y, r.width, r.height, r.scale);
        let mut control = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &control_roi, &IdentitySpace, &mut control).unwrap();
        let mut control_theirs = vec![0.0f32; (r.width * r.height) as usize];
        probe_mask_circle_roi(
            circle.center,
            circle.radius,
            circle.border,
            &region(&control_roi),
            &mut control_theirs,
        )
        .expect("oracle accepts the control region");
        assert_bits_eq(&control, &control_theirs, label);
        assert_shift_matters(&ours, &control, label);
    }
}

fn assert_shift_matters(shifted: &[f32], control: &[f32], label: &str) {
    assert!(
        shifted
            .iter()
            .zip(control)
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "{label}: the crop shift left the plane unchanged (control is not a control)"
    );
}

/// The gradient half of the loader-crop gate: the same two-frame comparison
/// with a sigmoid whose falloff sweeps the window.
#[test]
fn cropped_gradient_matches_oracle_bitwise() {
    let gradient = GradientShape {
        anchor: [0.5, 0.5],
        rotation: 0.0,
        compression: 0.1,
        steepness: 1.0,
        curvature: 0.0,
        linear: false,
    };
    let gradient_cases: [(RoiGeometry, &str); 3] = [
        (roi_uncropped(2600, 1700, 1200, 800, 1.0), "crop-sigmoid"),
        (
            roi_uncropped(1300, 850, 600, 400, 0.5),
            "crop-sigmoid-grid2",
        ),
        (
            roi_uncropped(650, 425, 300, 200, 0.25),
            "crop-sigmoid-grid1",
        ),
    ];
    for (r, label) in gradient_cases {
        let spec = MaskSpec::new(vec![member(Shape::Gradient(gradient))]);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &CropSpace::new(CROP[0], CROP[1]), &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        probe_mask_gradient_roi(
            gradient.anchor,
            gradient.rotation,
            gradient.compression,
            gradient.steepness,
            gradient.curvature,
            gradient.linear,
            &region_with_crop(&r, CROP),
            &mut theirs,
        )
        .expect("oracle accepts the region");
        assert!(
            theirs.iter().any(|v| v.to_bits() != theirs[0].to_bits()),
            "{label}: the plane is uniform, gate is vacuous"
        );
        assert_bits_eq(&ours, &theirs, label);

        let control_roi = roi(r.x, r.y, r.width, r.height, r.scale);
        let mut control = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &control_roi, &IdentitySpace, &mut control).unwrap();
        let mut control_theirs = vec![0.0f32; (r.width * r.height) as usize];
        probe_mask_gradient_roi(
            gradient.anchor,
            gradient.rotation,
            gradient.compression,
            gradient.steepness,
            gradient.curvature,
            gradient.linear,
            &region(&control_roi),
            &mut control_theirs,
        )
        .expect("oracle accepts the control region");
        assert_bits_eq(&control, &control_theirs, label);
        assert!(
            ours.iter()
                .zip(&control)
                .any(|(a, b)| a.to_bits() != b.to_bits()),
            "{label}: the crop shift left the plane unchanged (control is not a control)"
        );
    }
}

/// The flexi group's maximum fold, written independently from the upstream
/// expressions (`_fold_first_maximum` and `dt_masks_combine_maximum`).
fn fold(first: &[f32], second: &[f32], op0: f32, inv0: bool, op1: f32, inv1: bool) -> Vec<f32> {
    let mut out = Vec::with_capacity(first.len());
    for (a, b) in first.iter().zip(second) {
        let m0 = if inv0 { op0 * (1.0 - a) } else { op0 * a };
        let mut value = if 0.0 > m0 { 0.0 } else { m0 };
        let m1 = if inv1 { op1 * (1.0 - b) } else { op1 * b };
        if m1 > value {
            value = m1;
        }
        out.push(value);
    }
    out
}

#[test]
fn multi_shape_fold_matches_the_group_expressions() {
    // Two configurations: a first member drawn fully outside (so only the
    // second folds onto the zero seed, and dropping it would leave a zero
    // plane) and two overlapping members (so the in-place first fold and the
    // later maximum both matter).
    let area = roi(2600, 1700, 1200, 800, 1.0);
    let pixels = (area.width * area.height) as usize;
    let gradient = GradientShape {
        anchor: [0.4, 0.6],
        rotation: 12.0,
        compression: 0.1,
        steepness: 1.0,
        curvature: 0.3,
        linear: false,
    };
    let mut gradient_raw = vec![0.0f32; pixels];
    probe_mask_gradient_roi(
        gradient.anchor,
        gradient.rotation,
        gradient.compression,
        gradient.steepness,
        gradient.curvature,
        gradient.linear,
        &region(&area),
        &mut gradient_raw,
    )
    .unwrap();
    assert!(
        gradient_raw.iter().any(|v| *v > 0.0 && *v < 1.0),
        "the gradient must vary for the fold to be discriminating"
    );

    // (a) First member fully outside the region; second member inverted.
    let outside = CircleShape {
        center: [-1.0, 0.2],
        radius: 0.1,
        border: 0.01,
    };
    let mut outside_raw = vec![0.0f32; pixels];
    probe_mask_circle_roi(
        outside.center,
        outside.radius,
        outside.border,
        &region(&area),
        &mut outside_raw,
    )
    .unwrap();
    assert!(
        outside_raw.iter().all(|v| *v == 0.0),
        "first member is outside"
    );
    let expected = fold(&outside_raw, &gradient_raw, 0.7, false, 0.4, true);
    let spec = MaskSpec::new(vec![
        MaskShapeSettings {
            shape: Shape::Circle(outside),
            opacity: 0.7,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Gradient(gradient),
            opacity: 0.4,
            invert: true,
        },
    ]);
    let mut ours = vec![0.0f32; pixels];
    rasterize(&spec, &area, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(&ours, &expected, "fold-second-only");

    // (b) Both members overlap the region; the rim-crossing circle keeps the
    // first-fold in-place path live.
    let circle = CircleShape {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
    };
    let mut circle_raw = vec![0.0f32; pixels];
    probe_mask_circle_roi(
        circle.center,
        circle.radius,
        circle.border,
        &region(&area),
        &mut circle_raw,
    )
    .unwrap();
    assert!(
        circle_raw.iter().any(|v| *v > 0.0 && *v < 1.0),
        "the circle must cross its feather band inside the region"
    );
    let expected = fold(&circle_raw, &gradient_raw, 0.7, true, 0.4, false);
    let spec = MaskSpec::new(vec![
        MaskShapeSettings {
            shape: Shape::Circle(circle),
            opacity: 0.7,
            invert: true,
        },
        MaskShapeSettings {
            shape: Shape::Gradient(gradient),
            opacity: 0.4,
            invert: false,
        },
    ]);
    let mut ours = vec![0.0f32; pixels];
    rasterize(&spec, &area, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(&ours, &expected, "fold-overlapping");
}

// ---------------------------------------------------------------------------
// Ellipse (B14-1b): the same bit-exact contract, plus the loader-crop frame
// and the `CLIP` (NaN -> 0) rim.
// ---------------------------------------------------------------------------

/// The 61 MP sample's frames: the shape normalizes against the uncropped
/// sensor while the region covers the active area (borders cropped, no
/// left/top offset), so a wrong normalization shows up as a different plane.
const A7R5_UNCROPPED: (u32, u32) = (9728, 6656);
const A7R5_ACTIVE: (u32, u32) = (9568, 6376);

/// A region straddling the ellipse's feather band on its longer axis: the
/// midpoint between the hard ellipse and the outer edge, converted to region
/// pixels (`(input - crop) * scale`), minus half the window.
fn ellipse_window(
    shape: &EllipseShape,
    image: (u32, u32),
    crop: [i32; 2],
    scale: f32,
    width: i32,
    height: i32,
) -> RoiGeometry {
    let (wi, hi) = (image.0 as f32, image.1 as f32);
    let mindim = wi.min(hi);
    let center = [shape.center[0] * wi, shape.center[1] * hi];
    let hard = [shape.radius[0] * mindim, shape.radius[1] * mindim];
    let total = |radius: f32| {
        (if shape.proportional {
            radius * (1.0 + shape.border)
        } else {
            radius + shape.border
        }) * mindim
    };
    let ta = total(shape.radius[0]);
    let tb = total(shape.radius[1]);
    let alpha = shape.rotation.to_radians();
    let (direction, mid) = if ta >= tb {
        ([alpha.cos(), alpha.sin()], f32::midpoint(hard[0], ta))
    } else {
        ([-alpha.sin(), alpha.cos()], f32::midpoint(hard[1], tb))
    };
    let x = (center[0] + mid * direction[0] - crop[0] as f32) * scale;
    let y = (center[1] + mid * direction[1] - crop[1] as f32) * scale;
    RoiGeometry {
        x: x as i32 - width / 2,
        y: y as i32 - height / 2,
        width,
        height,
        scale,
        image_width: image.0,
        image_height: image.1,
    }
}

fn ellipse_spec(shape: EllipseShape) -> MaskSpec {
    MaskSpec::new(vec![member(Shape::Ellipse(shape))])
}

/// One ellipse case: our rasterizer against the verbatim function, with the
/// band/extent non-triviality checks (the "both planes are constant" trap).
fn assert_ellipse_matches(
    shape: &EllipseShape,
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    crop: [i32; 2],
    label: &str,
    expect_band: bool,
) {
    let spec = ellipse_spec(*shape);
    let mut ours = vec![0.0f32; (roi.width * roi.height) as usize];
    rasterize(&spec, roi, space, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (roi.width * roi.height) as usize];
    let extent = probe_mask_ellipse_roi(
        shape.center,
        shape.radius,
        shape.rotation,
        shape.border,
        shape.proportional,
        &region_with_crop(roi, crop),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    eprintln!("mask-oracle: ellipse {label} extent {extent:?}");
    if expect_band {
        assert!(
            theirs.iter().any(|v| *v > 0.0 && *v < 1.0),
            "{label}: the region misses the feather band, gate is vacuous"
        );
        assert!(
            extent[2] > extent[0] && extent[3] > extent[1],
            "{label}: the ellipse drew nothing"
        );
    }
    assert_bits_eq(&ours, &theirs, label);
}

#[test]
fn ellipse_matches_oracle_bitwise() {
    let base = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.25, 0.15],
        rotation: 0.0,
        border: 0.05,
        proportional: false,
    };
    // Grid steps 4/3/2/1: the same scale sweep as the circle gate.
    for (scale, width, height) in [(1.0, 64, 48), (0.7, 46, 34), (0.5, 32, 24), (0.25, 16, 12)] {
        let r = ellipse_window(&base, (IMAGE_W, IMAGE_H), [0, 0], scale, width, height);
        assert_ellipse_matches(
            &base,
            &r,
            &IdentitySpace,
            [0, 0],
            &format!("axis-major-grid{scale}"),
            true,
        );
    }
    // Rotation moves the band; the sign is pinned by the verbatim function.
    let rotated = EllipseShape {
        rotation: 30.0,
        ..base
    };
    let r = ellipse_window(&rotated, (IMAGE_W, IMAGE_H), [0, 0], 1.0, 64, 48);
    assert_ellipse_matches(&rotated, &r, &IdentitySpace, [0, 0], "rotation-30", true);
    // radius[0] < radius[1]: the ROI leg does not swap axes or shift 90°.
    let tall = EllipseShape {
        radius: [0.15, 0.25],
        rotation: -75.0,
        ..base
    };
    let r = ellipse_window(&tall, (IMAGE_W, IMAGE_H), [0, 0], 1.0, 64, 48);
    assert_ellipse_matches(&tall, &r, &IdentitySpace, [0, 0], "rotation--75-tall", true);
    // Proportional: the border scales with the radius instead of the side.
    let proportional = EllipseShape {
        radius: [0.18, 0.30],
        border: 0.05,
        proportional: true,
        ..base
    };
    let r = ellipse_window(&proportional, (IMAGE_W, IMAGE_H), [0, 0], 1.0, 64, 48);
    assert_ellipse_matches(
        &proportional,
        &r,
        &IdentitySpace,
        [0, 0],
        "proportional",
        true,
    );
    // A window off the grid alignment (the bbox `-1`/`+2` clamp is exercised).
    let mut r = ellipse_window(&base, (IMAGE_W, IMAGE_H), [0, 0], 1.0, 64, 48);
    r.x += 3;
    r.y += 3;
    assert_ellipse_matches(&base, &r, &IdentitySpace, [0, 0], "offset-3", true);
    // Partly outside: the outline has negative coordinates, the bbox clamps.
    let corner = EllipseShape {
        center: [0.0, 0.0],
        radius: [0.01, 0.01],
        border: 0.01,
        ..base
    };
    let r = roi(0, 0, 64, 48, 1.0);
    assert_ellipse_matches(&corner, &r, &IdentitySpace, [0, 0], "part-outside", true);
    // Fully outside: both planes are zero; no extent/band claim is made.
    let outside = EllipseShape {
        center: [-1.0, 0.2],
        radius: [0.1, 0.05],
        border: 0.01,
        ..base
    };
    let r = roi(0, 0, 16, 12, 1.0);
    assert_ellipse_matches(&outside, &r, &IdentitySpace, [0, 0], "outside", false);

    // border = 0 with equal radii: the grid node (3840, 1920) sits exactly on
    // the rim, so `(total2 - l2) / (total2 - radius2)` is 0/0. Upstream's
    // `CLIP` sends NaN to 0; a NaN-passthrough clamp would poison the
    // bilinear neighbors instead. The window's y offset makes y == 1920 a
    // grid node (grid 4).
    let rim = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.25, 0.25],
        rotation: 0.0,
        border: 0.0,
        proportional: false,
    };
    let r = roi(3820, 1888, 64, 48, 1.0);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&ellipse_spec(rim), &r, &IdentitySpace, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    probe_mask_ellipse_roi(
        rim.center,
        rim.radius,
        rim.rotation,
        rim.border,
        rim.proportional,
        &region(&r),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    assert!(
        theirs.iter().all(|v| v.is_finite()),
        "border-zero: CLIP should have zeroed the rim's 0/0"
    );
    assert_eq!(
        theirs[32 * 64 + 20].to_bits(),
        0.0f32.to_bits(),
        "border-zero: the rim node must read 0"
    );
    assert_bits_eq(&ours, &theirs, "border-zero");
}

#[test]
fn cropped_ellipse_matches_oracle_bitwise() {
    let shape = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.30, 0.18],
        rotation: 30.0,
        border: 0.05,
        proportional: false,
    };
    let crop_space = CropSpace::new(CROP[0], CROP[1]);
    for (scale, width, height) in [(1.0, 64, 48), (0.5, 32, 24), (0.25, 16, 12)] {
        let r = ellipse_window(
            &shape,
            (UNCROPPED_W, UNCROPPED_H),
            CROP,
            scale,
            width,
            height,
        );
        let label = format!("crop-grid{scale}");
        assert_ellipse_matches(&shape, &r, &crop_space, CROP, &label, true);

        // Positive control: B14-1a's active-area frame with no shift. It is
        // checked against the oracle in its own right, then must differ.
        let control_roi = RoiGeometry {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            scale: r.scale,
            image_width: IMAGE_W,
            image_height: IMAGE_H,
        };
        assert_ellipse_matches(
            &shape,
            &control_roi,
            &IdentitySpace,
            [0, 0],
            &format!("{label}-control"),
            true,
        );
        let spec = ellipse_spec(shape);
        let mut shifted = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &crop_space, &mut shifted).unwrap();
        let mut control = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &control_roi, &IdentitySpace, &mut control).unwrap();
        assert_shift_matters(&shifted, &control, &label);
    }

    // Crop zero but uncropped != active (the 61 MP sample): only a wrong
    // normalization frame makes this case differ.
    let a7r5 = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.25, 0.25],
        rotation: 0.0,
        border: 0.05,
        proportional: false,
    };
    let r = ellipse_window(&a7r5, A7R5_UNCROPPED, [0, 0], 1.0, 64, 48);
    assert_ellipse_matches(&a7r5, &r, &IdentitySpace, [0, 0], "a7r5-uncropped", true);
    let control_roi = RoiGeometry {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
        image_width: A7R5_ACTIVE.0,
        image_height: A7R5_ACTIVE.1,
    };
    assert_ellipse_matches(
        &a7r5,
        &control_roi,
        &IdentitySpace,
        [0, 0],
        "a7r5-active-control",
        true,
    );
    let spec = ellipse_spec(a7r5);
    let mut correct = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut correct).unwrap();
    let mut control = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &control_roi, &IdentitySpace, &mut control).unwrap();
    assert_shift_matters(&correct, &control, "a7r5-normalization");
}

/// The outer-edge bands of the cropped frame. Every earlier cropped gate sits
/// inside the shape's bounding box, where the outline points only widen a bbox
/// that the window already clamps away; here the window starts at the bbox
/// origin itself, so the outline transform is the one thing that decides
/// which pixels get filled. Dropping `input_to_roi` on the outline (upstream
/// `dt_dev_distort_transform_plus`) shifts the bbox right/down by the crop and
/// leaves the whole band at zero while the grid-point transform still matches.
///
/// The bbox origin is `floor(edge / grid) * grid - grid` over the cropped
/// frame (`grid = 4` at scale 1):
///
/// - circle: total = `(0.25 + 0.05) * min(5920, 3950)` = 1185, center
///   (2960, 1975). Leftmost outline point `2820 - 1185` = 1635 and topmost
///   `1879 - 1185` = 694 after the 140/96 shift → origin (1628, 688).
/// - ellipse: `total_x = 0.35 * 3950` = 1382.5, `total_y = 0.23 * 3950` =
///   908.5, rotation 30°. The 360-point outline's leftmost point lands at
///   1679.45 (input) = 1539.45 (cropped) and topmost at 927.71 = 831.71 →
///   origin (1532, 824).
#[test]
fn cropped_edge_bands_match_oracle_bitwise() {
    let crop_space = CropSpace::new(CROP[0], CROP[1]);
    let circle = CircleShape {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
    };
    let circle_cases: [(RoiGeometry, &str); 2] = [
        (roi_uncropped(1628, 1856, 152, 48, 1.0), "circle-left-band"),
        (roi_uncropped(2744, 688, 152, 48, 1.0), "circle-top-band"),
    ];
    for (r, label) in circle_cases {
        let spec = MaskSpec::new(vec![member(Shape::Circle(circle))]);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &crop_space, &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        probe_mask_circle_roi(
            circle.center,
            circle.radius,
            circle.border,
            &region_with_crop(&r, CROP),
            &mut theirs,
        )
        .expect("oracle accepts the region");
        let nonzero = theirs.iter().filter(|v| **v > 0.0).count();
        eprintln!("mask-oracle: {label} nonzero {nonzero}/{}", theirs.len());
        assert!(
            nonzero * 2 > theirs.len(),
            "{label}: the window misses the filled band, gate is vacuous"
        );
        assert_bits_eq(&ours, &theirs, label);
    }

    let ellipse = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.30, 0.18],
        rotation: 30.0,
        border: 0.05,
        proportional: false,
    };
    let ellipse_cases: [(RoiGeometry, &str); 2] = [
        (roi_uncropped(1532, 1488, 152, 48, 1.0), "ellipse-left-band"),
        (roi_uncropped(2292, 824, 152, 48, 1.0), "ellipse-top-band"),
    ];
    for (r, label) in ellipse_cases {
        let spec = ellipse_spec(ellipse);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &crop_space, &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        probe_mask_ellipse_roi(
            ellipse.center,
            ellipse.radius,
            ellipse.rotation,
            ellipse.border,
            ellipse.proportional,
            &region_with_crop(&r, CROP),
            &mut theirs,
        )
        .expect("oracle accepts the region");
        let nonzero = theirs.iter().filter(|v| **v > 0.0).count();
        eprintln!("mask-oracle: {label} nonzero {nonzero}/{}", theirs.len());
        assert!(
            nonzero * 2 > theirs.len(),
            "{label}: the window misses the filled band, gate is vacuous"
        );
        assert_bits_eq(&ours, &theirs, label);
    }
}

/// One degenerate case: ours against the verbatim function, plus the
/// qualitative shape of the oracle plane (empty mask / drawn line).
/// Exact 1.0 compares by bits: the plane holds computed floats, and the
/// gate is bit-exact by contract.
fn check_degenerate_case(
    shape: &EllipseShape,
    r: &RoiGeometry,
    label: &str,
) -> (Vec<f32>, [i32; 4]) {
    let spec = ellipse_spec(*shape);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, r, &IdentitySpace, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    let extent = probe_mask_ellipse_roi(
        shape.center,
        shape.radius,
        shape.rotation,
        shape.border,
        shape.proportional,
        &region(r),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    let one = 1.0f32.to_bits();
    let nonzero = theirs.iter().filter(|v| **v > 0.0).count();
    let band = theirs.iter().filter(|v| **v > 0.0 && **v < 1.0).count();
    let ones = theirs.iter().filter(|v| v.to_bits() == one).count();
    eprintln!("mask-oracle: {label} extent={extent:?} nonzero={nonzero} band={band} ones={ones}");
    assert_bits_eq(&ours, &theirs, label);
    (theirs, extent)
}

/// Row span of the nonzero samples, for the thin-line coverage claim.
fn degenerate_row_span(plane: &[f32], width: usize, label: &str) -> (i32, i32) {
    let mut minrow = i32::try_from(width).expect("window width fits");
    let mut maxrow = -1i32;
    for (idx, v) in plane.iter().enumerate() {
        if *v > 0.0 {
            let row = i32::try_from(idx / width).expect("row fits");
            minrow = minrow.min(row);
            maxrow = maxrow.max(row);
        }
    }
    eprintln!("mask-oracle: {label} rows={minrow}..={maxrow}");
    (minrow, maxrow)
}

#[test]
fn ellipse_degenerate_axis_matches_oracle_bitwise() {
    // One axis exactly zero, equidistant, no feather: the dead axis makes
    // `total2 - l2` and `total2 - radius2` funnel through `CLIP`, and the
    // oracle leaves the whole 96x96 center window at zero.
    let zero_eq = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.25, 0.0],
        rotation: 0.0,
        border: 0.0,
        proportional: false,
    };
    let r = roi(2832, 1872, 96, 96, 1.0);
    let spec = ellipse_spec(zero_eq);
    let mut ours = vec![0.0f32; 96 * 96];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    let (theirs, extent) = check_degenerate_case(&zero_eq, &r, "degenerate-zero-eq");
    assert_eq!(extent, [0, 44, 96, 56], "degenerate-zero-eq: oracle extent");
    assert!(
        theirs.iter().all(|v| *v == 0.0),
        "degenerate-zero-eq: the oracle plane must be all zero"
    );
    assert!(
        ours.iter().all(|v| *v == 0.0),
        "degenerate-zero-eq: our plane must be all zero too"
    );
    // Positive control in the same test: the same shape with `radius[1]`
    // at 0.02 draws interior ones plus rim partials, so the all-zero gate
    // above cannot pass on two empty planes. The window straddles the top
    // rim (hard edge at row 1843.2 in full-frame pixels).
    let control = EllipseShape {
        radius: [0.25, 0.02],
        ..zero_eq
    };
    let rc = roi(2832, 1795, 96, 96, 1.0);
    let (theirs, _) = check_degenerate_case(&control, &rc, "degenerate-zero-control");
    let one = 1.0f32.to_bits();
    let ones = theirs.iter().filter(|v| v.to_bits() == one).count();
    let band = theirs.iter().filter(|v| **v > 0.0 && **v < 1.0).count();
    assert_eq!(
        (ones, band),
        (4224, 288),
        "degenerate-zero-control: ones/band"
    );
    // Near-zero axis with a feather: the hard core is a thin line (the
    // whole center row reads 1.0) inside a wide feathered band.
    let tiny = EllipseShape {
        radius: [0.25, 1e-6],
        border: 0.05,
        ..zero_eq
    };
    let (theirs, _) = check_degenerate_case(&tiny, &r, "degenerate-tiny");
    assert_eq!(
        theirs.iter().filter(|v| **v > 0.0).count(),
        9216,
        "degenerate-tiny: the feather covers the window"
    );
    assert_eq!(
        theirs.iter().filter(|v| v.to_bits() == one).count(),
        96,
        "degenerate-tiny: the 1.0 core is one row"
    );
    assert!(
        theirs[48 * 96..49 * 96].iter().all(|v| v.to_bits() == one),
        "degenerate-tiny: the core is the center row"
    );
    let (minrow, maxrow) = degenerate_row_span(&theirs, 96, "degenerate-tiny");
    assert!(
        minrow <= 48 && 48 <= maxrow,
        "degenerate-tiny: rows must cover the center row"
    );
    // Zero axis under proportional feathering: `total = 0 * 1.5` stays
    // zero, so the oracle plane is empty exactly like the equidistant one.
    let zero_prop = EllipseShape {
        border: 0.5,
        proportional: true,
        ..zero_eq
    };
    let (theirs, extent) = check_degenerate_case(&zero_prop, &r, "degenerate-zero-prop");
    assert_eq!(
        extent,
        [0, 44, 96, 56],
        "degenerate-zero-prop: oracle extent"
    );
    assert!(
        theirs.iter().all(|v| *v == 0.0),
        "degenerate-zero-prop: the oracle plane must be all zero"
    );
}

// ---------------------------------------------------------------------------
// Path wiring (B141BP4A nail): the pre-path wire spelling.
// ---------------------------------------------------------------------------

/// The same five members the blend crate pins by hash (`mask.rs`
/// `five_member_snapshot_hash_is_pinned`): circle, linear gradient,
/// sigmoidal gradient, equidistant ellipse, proportional ellipse, with two
/// non-default opacity/invert pairs.
fn five_member_spec() -> MaskSpec {
    MaskSpec::new(vec![
        MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius: 0.2,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.1,
                steepness: 1.0,
                curvature: 0.0,
                linear: true,
            }),
            opacity: 0.5,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.4, 0.6],
                rotation: 10.0,
                compression: 0.2,
                steepness: 1.0,
                curvature: 0.1,
                linear: false,
            }),
            opacity: 1.0,
            invert: true,
        },
        MaskShapeSettings {
            shape: Shape::Ellipse(EllipseShape {
                center: [0.5, 0.5],
                radius: [0.3, 0.2],
                rotation: 30.0,
                border: 0.05,
                proportional: false,
            }),
            opacity: 1.0,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Ellipse(EllipseShape {
                center: [0.5, 0.5],
                radius: [0.18, 0.3],
                rotation: -20.0,
                border: 0.05,
                proportional: true,
            }),
            opacity: 0.75,
            invert: true,
        },
    ])
}

/// The pre-path JSON spelling, pinned before `Shape::Path` lands: the full
/// string must read back to the same spec, so a later shape addition can
/// only extend it.
#[test]
fn five_member_json_spelling_is_pinned() {
    let spec = five_member_spec();
    let json = serde_json::to_string(&spec).expect("mask serializes");
    assert_eq!(
        json,
        "{\"shapes\":[{\"kind\":\"circle\",\"center\":[0.5,0.5],\"radius\":0.2,\"border\":0.05,\"opacity\":1.0,\"invert\":false},{\"kind\":\"gradient\",\"anchor\":[0.5,0.5],\"rotation\":0.0,\"compression\":0.1,\"steepness\":1.0,\"curvature\":0.0,\"linear\":true,\"opacity\":0.5,\"invert\":false},{\"kind\":\"gradient\",\"anchor\":[0.4,0.6],\"rotation\":10.0,\"compression\":0.2,\"steepness\":1.0,\"curvature\":0.1,\"linear\":false,\"opacity\":1.0,\"invert\":true},{\"kind\":\"ellipse\",\"center\":[0.5,0.5],\"radius\":[0.3,0.2],\"rotation\":30.0,\"border\":0.05,\"proportional\":false,\"opacity\":1.0,\"invert\":false},{\"kind\":\"ellipse\",\"center\":[0.5,0.5],\"radius\":[0.18,0.3],\"rotation\":-20.0,\"border\":0.05,\"proportional\":true,\"opacity\":0.75,\"invert\":true}]}"
    );
    let back: MaskSpec = serde_json::from_str(&json).expect("mask round-trips");
    assert_eq!(back, spec, "the pinned spelling must read back");
}

/// The path wire spelling, pinned next to the five-member nail: the full
/// string must read back to the same spec, so the B14-1c group fields can
/// only extend it.
#[test]
fn path_member_json_spelling_is_pinned() {
    let spec = path_spec(path_with_border(
        path_square(&[[0.3, 0.3], [0.7, 0.3], [0.5, 0.7]]),
        0.01,
    ));
    let json = serde_json::to_string(&spec).expect("mask serializes");
    assert_eq!(
        json,
        "{\"shapes\":[{\"kind\":\"path\",\"nodes\":[{\"corner\":[0.3,0.3],\"ctrl1\":[0.3,0.3],\"ctrl2\":[0.3,0.3],\"border\":[0.01,0.01],\"state\":1},{\"corner\":[0.7,0.3],\"ctrl1\":[0.7,0.3],\"ctrl2\":[0.7,0.3],\"border\":[0.01,0.01],\"state\":1},{\"corner\":[0.5,0.7],\"ctrl1\":[0.5,0.7],\"ctrl2\":[0.5,0.7],\"border\":[0.01,0.01],\"state\":1}],\"opacity\":1.0,\"invert\":false}]}"
    );
    let back: MaskSpec = serde_json::from_str(&json).expect("mask round-trips");
    assert_eq!(back, spec, "the pinned spelling must read back");
}

// ---------------------------------------------------------------------------
// Path shapes through `MaskSpec` (B141BP4A §2.3): bit-exact against
// `probe_mask_path_roi`, reusing the `path_oracle` node fixtures.
// ---------------------------------------------------------------------------

use lightamer_blend::mask::PathShape;
use lightamer_blend::path::{INVALID_COORDINATE, PathNode, path_points};
use lightamer_oracle::probe_mask_path_roi;

/// Sharp (polygonal) node: controls coincide with the corner.
fn path_sharp(corner: [f32; 2]) -> PathNode {
    PathNode {
        corner,
        ctrl1: corner,
        ctrl2: corner,
        border: [0.0, 0.0],
        state: 1,
    }
}

fn path_square(corners: &[[f32; 2]]) -> Vec<PathNode> {
    corners.iter().map(|&c| path_sharp(c)).collect()
}

/// Control points from `_path_catmull_to_bezier`, the same f32 order.
fn path_catmull_to_bezier(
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

/// The same corner loop smoothed the way `_path_init_ctrl_points` does.
fn path_smooth_loop(corners: &[[f32; 2]]) -> Vec<PathNode> {
    let n = corners.len();
    let mut nodes: Vec<PathNode> = corners
        .iter()
        .map(|&corner| PathNode {
            corner,
            ctrl1: corner,
            ctrl2: corner,
            border: [0.0, 0.0],
            state: 1,
        })
        .collect();
    for i in 0..n {
        let p1 = corners[(i + n - 1) % n];
        let p2 = corners[i];
        let p3 = corners[(i + 1) % n];
        let p4 = corners[(i + 2) % n];
        let (b1, b2) = path_catmull_to_bezier(p1, p2, p3, p4);
        nodes[i].ctrl2 = b1;
        nodes[(i + 1) % n].ctrl1 = b2;
    }
    nodes
}

fn path_with_border(mut nodes: Vec<PathNode>, border: f32) -> Vec<PathNode> {
    for node in &mut nodes {
        node.border = [border, border];
    }
    nodes
}

fn path_with_border_per_node(mut nodes: Vec<PathNode>, radius: &[f32]) -> Vec<PathNode> {
    assert_eq!(nodes.len(), radius.len(), "one radius per node");
    for (node, &r) in nodes.iter_mut().zip(radius) {
        node.border = [r, r];
    }
    nodes
}

/// Nine floats per node: corner, ctrl1, ctrl2, border, state.
fn flat_path_nodes(nodes: &[PathNode]) -> Vec<f32> {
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

fn path_spec(nodes: Vec<PathNode>) -> MaskSpec {
    MaskSpec::new(vec![member(Shape::Path(PathShape { nodes }))])
}

/// Our `rasterize` against the verbatim probe over the same zeroed plane.
fn assert_path_matches(nodes: &[PathNode], r: &RoiGeometry, space: &dyn MaskSpace, label: &str) {
    let spec = path_spec(nodes.to_vec());
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, r, space, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    let region = MaskRegion {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
        image_width: i32::try_from(r.image_width).unwrap(),
        image_height: i32::try_from(r.image_height).unwrap(),
        crop_x: 0,
        crop_y: 0,
    };
    probe_mask_path_roi(&flat_path_nodes(nodes), &region, &mut theirs)
        .expect("oracle accepts the region");
    assert_bits_eq(&ours, &theirs, label);
}

/// The smooth closed loop with per-node feathers.
fn smooth_feathered_loop() -> Vec<PathNode> {
    path_with_border_per_node(
        path_smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]]),
        &[0.02, 0.03, 0.025, 0.035],
    )
}

/// The sharp quadrilateral (controls coincide with the corners).
fn sharp_quad() -> Vec<PathNode> {
    path_with_border(
        path_square(&[[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]]),
        0.01,
    )
}

/// The sharp triangle with a feather wide enough to open skip zones.
fn skip_triangle() -> Vec<PathNode> {
    path_with_border(
        path_square(&[[0.5, 0.15], [0.85, 0.75], [0.15, 0.75]]),
        0.05,
    )
}

#[test]
fn path_inside_fills_the_whole_roi() {
    // A small region wholly inside the loop: the coarse middle-row scan sees
    // an odd sample count, so upstream fills the stamp and skips the feather.
    let nodes = path_smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]]);
    let r = roi(2800, 1800, 200, 200, 1.0);
    assert_path_matches(&nodes, &r, &IdentitySpace, "path-inside");
    let spec = path_spec(nodes);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    assert!(
        ours.iter().all(|v| v.to_bits() == 1.0f32.to_bits()),
        "path-inside: the encircled region must read all ones"
    );
}

#[test]
fn path_edge_crossing_matches_oracle() {
    // The smooth loop with per-node feathers, the sharp quad, and the
    // self-intersecting triangle, each over a window that straddles its rim
    // so the feather band is actually exercised.
    let cases: [(Vec<PathNode>, RoiGeometry, &str); 3] = [
        (
            smooth_feathered_loop(),
            roi(1500, 800, 500, 400, 1.0),
            "path-edge-smooth",
        ),
        (
            sharp_quad(),
            roi(1000, 700, 500, 400, 1.0),
            "path-edge-polygon",
        ),
        (
            skip_triangle(),
            roi(2000, 1000, 1800, 1800, 1.0),
            "path-edge-skip",
        ),
    ];
    for (nodes, r, label) in &cases {
        if *label == "path-edge-skip" {
            let head = 3 * nodes.len();
            let border = path_points(nodes, (IMAGE_W, IMAGE_H), &IdentitySpace, true)
                .border
                .unwrap();
            assert!(
                (head..border.len() / 2)
                    .any(|i| border[i * 2].to_bits() == INVALID_COORDINATE.to_bits()),
                "{label}: the fixture must carry a skip zone"
            );
        }
        assert_path_matches(nodes, r, &IdentitySpace, label);
        let spec = path_spec(nodes.clone());
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, r, &IdentitySpace, &mut ours).unwrap();
        assert!(
            ours.iter().any(|v| *v > 0.0 && *v < 1.0),
            "{label}: the window misses the feather band, gate is vacuous"
        );
        let shifted = RoiGeometry { x: r.x + 40, ..*r };
        let mut moved = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &shifted, &IdentitySpace, &mut moved).unwrap();
        assert!(
            ours.iter()
                .zip(&moved)
                .any(|(a, b)| a.to_bits() != b.to_bits()),
            "{label}: shifting the window changed nothing (control is not a control)"
        );
    }
}

#[test]
fn path_feather_only_matches_oracle() {
    // Above the loop's topmost path sample but inside the feather's reach:
    // no pixel reaches 1, some lift off 0.
    let nodes = path_with_border(
        path_smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]]),
        0.03,
    );
    let r = roi(2700, 710, 400, 110, 1.0);
    assert_path_matches(&nodes, &r, &IdentitySpace, "path-feather");
    let spec = path_spec(nodes);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    assert!(
        ours.iter().all(|v| *v < 1.0),
        "path-feather: no hard fill this far out"
    );
    assert!(
        ours.iter().any(|v| *v > 0.0),
        "path-feather: the falloff must reach the window"
    );
}

#[test]
fn path_scaled_offset_matches_oracle() {
    // Half and quarter resolution with a nonzero origin: the quad crosses the
    // window after the shift/scale.
    for (x, y, width, height, scale, label) in [
        (100, 80, 2000, 1500, 0.5, "path-scale05"),
        (50, 40, 1000, 750, 0.25, "path-scale025"),
    ] {
        let r = roi(x, y, width, height, scale);
        let nodes = sharp_quad();
        assert_path_matches(&nodes, &r, &IdentitySpace, label);
        let spec = path_spec(nodes);
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
        assert!(
            ours.iter().any(|v| *v > 0.0 && *v < 1.0),
            "{label}: the window misses the feather band, gate is vacuous"
        );
    }
}

#[test]
fn path_crop_matches_oracle_and_differs_from_uncropped() {
    // The 22 MP gate sample's loader crop (140/96 over 5920x3950). The
    // window straddles the loop's left/top rim in uncropped input pixels.
    let nodes = smooth_feathered_loop();
    let r = roi_uncropped(1400, 800, 500, 400, 1.0);
    let crop_space = CropSpace::new(CROP[0], CROP[1]);
    let spec = path_spec(nodes.clone());
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &crop_space, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    probe_mask_path_roi(
        &flat_path_nodes(&nodes),
        &region_with_crop(&r, CROP),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    assert_bits_eq(&ours, &theirs, "path-crop");
    assert!(
        ours.iter().any(|v| *v > 0.0 && *v < 1.0),
        "path-crop: the window misses the feather band, gate is vacuous"
    );
    // Positive control: the active-area frame with no shift. It is checked
    // against the oracle in its own right, then must differ.
    let control_roi = roi(r.x, r.y, r.width, r.height, r.scale);
    assert_path_matches(&nodes, &control_roi, &IdentitySpace, "path-crop-control");
    let mut control = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &control_roi, &IdentitySpace, &mut control).unwrap();
    assert!(
        ours.iter()
            .zip(&control)
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "path-crop: the crop shift left the plane unchanged (control is not a control)"
    );
}

#[test]
fn path_full_frame_matches_oracle() {
    // Two full-frame arms, 88 MB per side, each freed before the next.
    let strides = [
        (
            path_smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]]),
            RoiGeometry {
                x: 0,
                y: 0,
                width: i32::try_from(IMAGE_W).unwrap(),
                height: i32::try_from(IMAGE_H).unwrap(),
                scale: 1.0,
                image_width: IMAGE_W,
                image_height: IMAGE_H,
            },
            "path-full-uncropped",
        ),
        (
            path_with_border(
                path_smooth_loop(&[[0.3, 0.3], [0.7, 0.25], [0.75, 0.7], [0.35, 0.75]]),
                0.03,
            ),
            RoiGeometry {
                x: 0,
                y: 0,
                width: i32::try_from(UNCROPPED_W).unwrap(),
                height: i32::try_from(UNCROPPED_H).unwrap(),
                scale: 1.0,
                image_width: UNCROPPED_W,
                image_height: UNCROPPED_H,
            },
            "path-full-cropped",
        ),
    ];
    for (nodes, r, label) in strides {
        let space: Box<dyn MaskSpace> = if label == "path-full-cropped" {
            Box::new(CropSpace::new(CROP[0], CROP[1]))
        } else {
            Box::new(IdentitySpace)
        };
        let spec = path_spec(nodes.clone());
        let mut ours = vec![0.0f32; (r.width * r.height) as usize];
        rasterize(&spec, &r, space.as_ref(), &mut ours).unwrap();
        let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
        let region = MaskRegion {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            scale: r.scale,
            image_width: i32::try_from(r.image_width).unwrap(),
            image_height: i32::try_from(r.image_height).unwrap(),
            crop_x: if label == "path-full-cropped" {
                CROP[0]
            } else {
                0
            },
            crop_y: if label == "path-full-cropped" {
                CROP[1]
            } else {
                0
            },
        };
        probe_mask_path_roi(&flat_path_nodes(&nodes), &region, &mut theirs)
            .expect("oracle accepts the region");
        assert_bits_eq(&ours, &theirs, label);
        if label == "path-full-cropped" {
            assert!(
                ours.iter().any(|v| *v > 0.0 && *v < 1.0),
                "{label}: the frame misses the feather band, gate is vacuous"
            );
        } else {
            // No feather requested: the hard rim still cuts the frame, so
            // both sides must be present instead of a partial band.
            assert!(
                ours.iter().any(|v| v.to_bits() == 1.0f32.to_bits()),
                "{label}: the loop must fill the frame's interior"
            );
            assert!(
                ours.iter().any(|v| v.to_bits() == 0.0f32.to_bits()),
                "{label}: the loop must leave the frame's corners empty"
            );
        }
    }
}

#[test]
fn path_fold_matches_group_expressions() {
    // The flexi group's maximum fold over a path plus a circle, written
    // independently from the upstream expressions.
    let area = roi(2600, 1700, 1200, 800, 1.0);
    let pixels = (area.width * area.height) as usize;
    let nodes = sharp_quad();
    let circle = CircleShape {
        center: [0.6, 0.55],
        radius: 0.15,
        border: 0.03,
    };
    let mut path_raw = vec![0.0f32; pixels];
    probe_mask_path_roi(&flat_path_nodes(&nodes), &region(&area), &mut path_raw)
        .expect("oracle accepts the region");
    let mut circle_raw = vec![0.0f32; pixels];
    probe_mask_circle_roi(
        circle.center,
        circle.radius,
        circle.border,
        &region(&area),
        &mut circle_raw,
    )
    .expect("oracle accepts the region");
    assert!(
        path_raw.iter().any(|v| *v > 0.0),
        "path-fold-overlap: the path must reach the window"
    );
    assert!(
        circle_raw.iter().any(|v| *v > 0.0),
        "path-fold-overlap: the circle must reach the window"
    );
    let expected = fold(&path_raw, &circle_raw, 1.0, false, 0.7, false);
    let spec = MaskSpec::new(vec![
        member(Shape::Path(PathShape {
            nodes: nodes.clone(),
        })),
        MaskShapeSettings {
            shape: Shape::Circle(circle),
            opacity: 0.7,
            invert: false,
        },
    ]);
    let mut ours = vec![0.0f32; pixels];
    rasterize(&spec, &area, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(&ours, &expected, "path-fold-overlap");

    // A path drawn fully outside the region, followed by a circle: the
    // maximum fold over an all-zero first plane.
    let corner = roi(0, 0, 64, 48, 1.0);
    let corner_pixels = (corner.width * corner.height) as usize;
    let mut outside_raw = vec![0.0f32; corner_pixels];
    probe_mask_path_roi(&flat_path_nodes(&nodes), &region(&corner), &mut outside_raw)
        .expect("oracle accepts the region");
    assert!(
        outside_raw.iter().all(|v| v.to_bits() == 0.0f32.to_bits()),
        "path-fold-outside: the path must miss the corner window"
    );
    let near = CircleShape {
        center: [0.01, 0.01],
        radius: 0.005,
        border: 0.002,
    };
    let mut near_raw = vec![0.0f32; corner_pixels];
    probe_mask_circle_roi(
        near.center,
        near.radius,
        near.border,
        &region(&corner),
        &mut near_raw,
    )
    .expect("oracle accepts the region");
    assert!(
        near_raw.iter().any(|v| *v > 0.0),
        "path-fold-outside: the circle must draw in the corner window"
    );
    let expected = fold(&outside_raw, &near_raw, 1.0, false, 1.0, false);
    let spec = MaskSpec::new(vec![
        member(Shape::Path(PathShape { nodes })),
        member(Shape::Circle(near)),
    ]);
    let mut ours = vec![0.0f32; corner_pixels];
    rasterize(&spec, &corner, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(&ours, &expected, "path-fold-outside");
}

/// The fused-`sincosf` pin (B141BP4A §2.5): at these configs the verbatim
/// TU's contracted `__sincosf_stret` rounds one angle 1 ulp away from
/// separate `sinf`/`cosf`, which flips rim samples. Separate calls fail this
/// gate; the single `sincos_f32` call passes it.
#[test]
fn fused_sincos_matches_oracle_bitwise() {
    // Ellipse, rotation 7 degrees: the fill pair lands on a fused angle.
    // Separate calls read pixel 1173 as 0x3f7f3798, the oracle as 0x3f7f3797.
    let ellipse = EllipseShape {
        center: [0.5, 0.5],
        radius: [0.3, 0.2],
        rotation: 7.0,
        border: 0.05,
        proportional: false,
    };
    let r = roi(2300, 1300, 1200, 800, 1.0);
    let spec = MaskSpec::new(vec![member(Shape::Ellipse(ellipse))]);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    probe_mask_ellipse_roi(
        ellipse.center,
        ellipse.radius,
        ellipse.rotation,
        ellipse.border,
        ellipse.proportional,
        &region(&r),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    assert!(
        theirs.iter().any(|v| *v > 0.0 && *v < 1.0),
        "fused-ellipse: the window misses the feather band, gate is vacuous"
    );
    assert_bits_eq(&ours, &theirs, "fused-ellipse");
    // Gradient, rotation -141.5 degrees: the single rotation pair lands on
    // a fused angle. Separate calls read pixel 0 as 0x3e7547b7, the oracle
    // as 0x3e7547ab.
    let gradient = GradientShape {
        anchor: [0.5, 0.5],
        rotation: -141.5,
        compression: 0.1,
        steepness: 1.0,
        curvature: 0.0,
        linear: false,
    };
    let r = roi(2600, 1700, 1200, 800, 1.0);
    let spec = MaskSpec::new(vec![member(Shape::Gradient(gradient))]);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    let mut theirs = vec![0.0f32; (r.width * r.height) as usize];
    probe_mask_gradient_roi(
        gradient.anchor,
        gradient.rotation,
        gradient.compression,
        gradient.steepness,
        gradient.curvature,
        gradient.linear,
        &region(&r),
        &mut theirs,
    )
    .expect("oracle accepts the region");
    assert!(
        theirs.iter().any(|v| v.to_bits() != theirs[0].to_bits()),
        "fused-gradient: the plane is uniform, gate is vacuous"
    );
    assert_bits_eq(&ours, &theirs, "fused-gradient");
}

/// The negative-feather pin: a negative border mirrors upstream instead of
/// breaking it (the C border math is linear in the radius), so `validate`
/// accepts it. This gate keeps that accept arm honest against the oracle.
#[test]
fn path_negative_border_matches_oracle() {
    let mut nodes = sharp_quad();
    for node in &mut nodes {
        node.border = [-0.02, -0.02];
    }
    let r = roi(1100, 750, 300, 200, 1.0);
    assert_path_matches(&nodes, &r, &IdentitySpace, "path-negative-border");
    let spec = path_spec(nodes);
    let mut ours = vec![0.0f32; (r.width * r.height) as usize];
    rasterize(&spec, &r, &IdentitySpace, &mut ours).unwrap();
    // The mirrored feather can collapse to a hard step on the grid (no
    // partials); the oracle agreement above is the gate, this only proves
    // the rim cuts the window both ways.
    assert!(
        ours.iter().any(|v| v.to_bits() == 1.0f32.to_bits()),
        "path-negative-border: the loop must fill part of the window"
    );
    assert!(
        ours.iter().any(|v| v.to_bits() == 0.0f32.to_bits()),
        "path-negative-border: the loop must leave part of the window empty"
    );
}

// ---------------------------------------------------------------------------
// Flexi group settings (B14-1c-a): the seven operators, the output invert and
// the group opacity, against `_group_get_mask_roi_flexi` step by step.
// ---------------------------------------------------------------------------

use lightamer_blend::mask::MaskOperator;
use lightamer_oracle::{
    probe_mask_combine_difference, probe_mask_combine_exclusion, probe_mask_combine_maximum,
    probe_mask_combine_minimum, probe_mask_combine_product, probe_mask_combine_screen,
    probe_mask_combine_sum, probe_mask_fill, probe_mask_fold_first, probe_mask_invert,
    probe_mask_mul_const,
};

/// Replays `_group_get_mask_roi_flexi` (`group.c:1001-1199`) through the
/// verbatim probes, one upstream step at a time, and returns the plane the
/// Rust rasterizer must match bit for bit.
///
/// This is a second transcription of the loop, not a proof of it: if the
/// driver and the implementation misread the seed / in-place / finishing
/// order the same way, nothing here turns red. The structural other leg is
/// the hand-computed operator test in `lightamer-blend`'s `mask.rs`, whose
/// expected values never touch this loop.
fn oracle_group_plane(spec: &MaskSpec, area: &RoiGeometry) -> Vec<f32> {
    let width = usize::try_from(area.width).unwrap();
    let height = usize::try_from(area.height).unwrap();
    let pixels = width * height;
    // group.c:1048-1050
    let first_in_place = !matches!(
        spec.operator,
        MaskOperator::Minimum
            | MaskOperator::Product
            | MaskOperator::Screen
            | MaskOperator::Sum
            | MaskOperator::Exclusion
    );
    let mut buffer = vec![0.0f32; pixels];
    if !first_in_place {
        let seed = if matches!(spec.operator, MaskOperator::Minimum | MaskOperator::Product) {
            1.0
        } else {
            0.0
        };
        probe_mask_fill(&mut buffer, seed, width, height).unwrap();
    }
    let mut bufs = vec![0.0f32; pixels];
    // Every member renders here (no hidden/disabled/gone forms), so the loop
    // index is upstream's `nb_folded` (`group.c:1061`).
    for (folded, member) in spec.shapes.iter().enumerate() {
        let in_place = first_in_place && folded == 0;
        if in_place {
            draw_member(&member.shape, area, &mut buffer);
            // group.c:1137-1138
            probe_mask_fold_first(&mut buffer, width, height, member.opacity, member.invert)
                .unwrap();
        } else {
            // group.c:1096, then the operator branch of :1139-1153
            probe_mask_fill(&mut bufs, 0.0, width, height).unwrap();
            draw_member(&member.shape, area, &mut bufs);
            fold_probe(
                spec.operator,
                &mut buffer,
                &bufs,
                member.opacity,
                member.invert,
            );
        }
    }
    // group.c:1187-1188
    if spec.invert_output {
        probe_mask_invert(&mut buffer, 1.0, width, height).unwrap();
    }
    // group.c:1195-1196 (`!= 1.0f`; the bits are the same test for every
    // value `validate` lets through)
    if spec.group_opacity.to_bits() != 1.0f32.to_bits() {
        probe_mask_mul_const(&mut buffer, spec.group_opacity, width, height).unwrap();
    }
    buffer
}

/// Renders one member's raw mask through the same shape probes the other
/// gates use.
fn draw_member(shape: &Shape, area: &RoiGeometry, plane: &mut [f32]) {
    match shape {
        Shape::Circle(circle) => {
            probe_mask_circle_roi(
                circle.center,
                circle.radius,
                circle.border,
                &region(area),
                plane,
            )
            .unwrap();
        }
        Shape::Gradient(gradient) => {
            probe_mask_gradient_roi(
                gradient.anchor,
                gradient.rotation,
                gradient.compression,
                gradient.steepness,
                gradient.curvature,
                gradient.linear,
                &region(area),
                plane,
            )
            .unwrap();
        }
        Shape::Ellipse(ellipse) => {
            probe_mask_ellipse_roi(
                ellipse.center,
                ellipse.radius,
                ellipse.rotation,
                ellipse.border,
                ellipse.proportional,
                &region(area),
                plane,
            )
            .unwrap();
        }
        Shape::Path(path) => {
            probe_mask_path_roi(&flat_path_nodes(&path.nodes), &region(area), plane).unwrap();
        }
        // A parametric member has no geometry: the guide-carrying driver
        // (`oracle_parametric_plane`) draws it through the blendif probe.
        #[expect(clippy::panic, reason = "parametric members have no shape probe")]
        Shape::Parametric(_) => panic!("parametric members need the guide-carrying driver"),
    }
}

fn fold_probe(
    operator: MaskOperator,
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    invert: bool,
) {
    let result = match operator {
        MaskOperator::Maximum => probe_mask_combine_maximum(dest, member, opacity, invert),
        MaskOperator::Minimum => probe_mask_combine_minimum(dest, member, opacity, invert),
        MaskOperator::Product => probe_mask_combine_product(dest, member, opacity, invert),
        MaskOperator::Screen => probe_mask_combine_screen(dest, member, opacity, invert),
        MaskOperator::Sum => probe_mask_combine_sum(dest, member, opacity, invert),
        MaskOperator::Difference => probe_mask_combine_difference(dest, member, opacity, invert),
        MaskOperator::Exclusion => probe_mask_combine_exclusion(dest, member, opacity, invert),
    };
    result.unwrap();
}

/// Every gate case must vary: at least three distinct bit patterns and one
/// sample strictly inside (0, 1). The literal "has both 0 and 1" of the task
/// book does not hold for every operator on one member set (minimum flattens
/// toward its seed, exclusion of equal plates is 0) or for `group_opacity =
/// 0.7` (nothing can reach 1); the distinctness plus the interior sample is
/// what makes each case discriminating.
fn assert_nontrivial(plane: &[f32], label: &str) {
    let mut distinct = std::collections::HashSet::new();
    let mut interior = false;
    for value in plane {
        assert!(value.is_finite(), "{label}: non-finite output");
        distinct.insert(value.to_bits());
        if *value > 0.0 && *value < 1.0 {
            interior = true;
        }
    }
    assert!(
        distinct.len() >= 3,
        "{label}: only {} distinct values",
        distinct.len()
    );
    assert!(interior, "{label}: no sample strictly inside (0, 1)");
}

fn group_spec(
    operator: MaskOperator,
    shapes: Vec<MaskShapeSettings>,
    invert_output: bool,
    group_opacity: f32,
) -> MaskSpec {
    let mut spec = MaskSpec::new(shapes);
    spec.operator = operator;
    spec.invert_output = invert_output;
    spec.group_opacity = group_opacity;
    spec
}

fn operator_members() -> [MaskShapeSettings; 3] {
    [
        MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.45, 0.5],
                radius: 0.08,
                border: 0.02,
            }),
            opacity: 0.4,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Ellipse(EllipseShape {
                center: [0.55, 0.5],
                radius: [0.08, 0.12],
                rotation: 25.0,
                border: 0.3,
                proportional: true,
            }),
            opacity: 0.3,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Gradient(GradientShape {
                anchor: [0.5, 0.5],
                rotation: 0.0,
                compression: 0.2,
                steepness: 1.0,
                curvature: 0.1,
                linear: false,
            }),
            opacity: 0.2,
            invert: true,
        },
    ]
}

#[test]
fn group_operators_match_the_oracle_loop() {
    // A window straddling both feather bands: the circle's right rim around
    // input x 2899-2976, the ellipse's left rim around 2570-2708, so partial
    // members reach the fold (see `operator_members`).
    let area = roi(2600, 1800, 320, 180, 1.0);
    let pixels = (area.width * area.height) as usize;
    let members = operator_members();
    for operator in [
        MaskOperator::Maximum,
        MaskOperator::Screen,
        MaskOperator::Minimum,
        MaskOperator::Product,
        MaskOperator::Sum,
        MaskOperator::Difference,
        MaskOperator::Exclusion,
    ] {
        for members_used in [2usize, 3] {
            let shapes: Vec<MaskShapeSettings> = members[..members_used].to_vec();
            let mut plain = vec![0.0f32; pixels];
            let plain_spec = group_spec(operator, shapes.clone(), false, 1.0);
            let plain_oracle = oracle_group_plane(&plain_spec, &area);
            rasterize(&plain_spec, &area, &IdentitySpace, &mut plain).unwrap();
            assert_bits_eq(
                &plain,
                &plain_oracle,
                &format!("{operator:?}-{members_used}"),
            );
            assert_nontrivial(&plain, &format!("{operator:?}-{members_used}"));

            // Output invert plus group opacity: `0.7 * (1 - x)`, and the two
            // settings actually reach the oracle probe legs.
            let mut settings = vec![0.0f32; pixels];
            let settings_spec = group_spec(operator, shapes, true, 0.7);
            let settings_oracle = oracle_group_plane(&settings_spec, &area);
            rasterize(&settings_spec, &area, &IdentitySpace, &mut settings).unwrap();
            assert_bits_eq(
                &settings,
                &settings_oracle,
                &format!("{operator:?}-{members_used}-settings"),
            );
            assert_nontrivial(&settings, &format!("{operator:?}-{members_used}-settings"));
            assert!(
                plain
                    .iter()
                    .zip(&settings)
                    .any(|(a, b)| a.to_bits() != b.to_bits()),
                "{operator:?}-{members_used}: the settings changed nothing"
            );
        }
    }
}

#[test]
fn difference_and_exclusion_put_the_first_member_first() {
    let area = roi(2600, 1800, 320, 180, 1.0);
    let pixels = (area.width * area.height) as usize;
    let members = operator_members();
    let ab = vec![members[0].clone(), members[1].clone()];
    let ba = vec![members[1].clone(), members[0].clone()];
    // Difference: the first member is the base, the second subtracts, so the
    // swapped order must change every differing pixel.
    let diff_ab = group_spec(MaskOperator::Difference, ab.clone(), false, 1.0);
    let diff_ba = group_spec(MaskOperator::Difference, ba.clone(), false, 1.0);
    let mut ours_ab = vec![0.0f32; pixels];
    let mut ours_ba = vec![0.0f32; pixels];
    rasterize(&diff_ab, &area, &IdentitySpace, &mut ours_ab).unwrap();
    rasterize(&diff_ba, &area, &IdentitySpace, &mut ours_ba).unwrap();
    assert_bits_eq(
        &ours_ab,
        &oracle_group_plane(&diff_ab, &area),
        "difference-ab",
    );
    assert_bits_eq(
        &ours_ba,
        &oracle_group_plane(&diff_ba, &area),
        "difference-ba",
    );
    assert!(
        ours_ab
            .iter()
            .zip(&ours_ba)
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "difference must depend on member order"
    );
    // Exclusion is commutative over two members (design review I6): the swap
    // is bit-identical, which documents the operator, not a missing base.
    let excl_ab = group_spec(MaskOperator::Exclusion, ab, false, 1.0);
    let excl_ba = group_spec(MaskOperator::Exclusion, ba, false, 1.0);
    let mut ours_ab = vec![0.0f32; pixels];
    let mut ours_ba = vec![0.0f32; pixels];
    rasterize(&excl_ab, &area, &IdentitySpace, &mut ours_ab).unwrap();
    rasterize(&excl_ba, &area, &IdentitySpace, &mut ours_ba).unwrap();
    assert_bits_eq(
        &ours_ab,
        &oracle_group_plane(&excl_ab, &area),
        "exclusion-ab",
    );
    assert_bits_eq(
        &ours_ba,
        &oracle_group_plane(&excl_ba, &area),
        "exclusion-ba",
    );
    assert_bits_eq(&ours_ab, &ours_ba, "exclusion-commutes");
}

/// The seven combine probes share one signature, so the direct gate can walk
/// them from a table.
type CombineProbe = fn(&mut [f32], &[f32], f32, bool) -> Result<(), lightamer_oracle::OracleError>;

/// The direct probe gate (§2.2): hand-computed values, no Rust rasterizer in
/// the loop, so the C side's own transcription is checked, both invert arms
/// and opacity 0 / 0.5 / 1.
#[test]
fn combine_probes_match_hand_computed_values() {
    let dest = [0.0f32, 1.0, 0.4, -0.2, 0.75];
    let newmask = [0.8f32, 0.5, 0.0, 0.7, 0.25];
    for inverted in [false, true] {
        for opacity in [1.0f32, 0.5, 0.0] {
            let mask_of = |raw: f32| {
                if inverted {
                    opacity * (1.0 - raw)
                } else {
                    opacity * raw
                }
            };
            let mut expected = vec![Vec::new(); 7];
            for (index, raw) in newmask.iter().enumerate() {
                let d = dest[index];
                let m = mask_of(*raw);
                let pos = if d > 0.0 && m > 0.0 { 1.0f32 } else { 0.0 };
                let neg = 1.0f32 - pos;
                expected[0].push(if d > m { d } else { m });
                let max_d = if d > 0.0 { d } else { 0.0 };
                let max_m = if m > 0.0 { m } else { 0.0 };
                expected[1].push(if max_d < max_m { max_d } else { max_m });
                expected[2].push(d * m);
                expected[3].push(d + m - d * m);
                let sum = d + m;
                expected[4].push(if 1.0 < sum { 1.0 } else { sum });
                expected[5].push(d * (1.0 - m * pos));
                let left = (1.0 - d) * m;
                let right = d * (1.0 - m);
                let larger = if left > right { left } else { right };
                let base = if d > m { d } else { m };
                expected[6].push(pos * larger + neg * base);
            }
            let mut probes: Vec<Vec<f32>> = vec![dest.to_vec(); 7];
            let fns: [CombineProbe; 7] = [
                probe_mask_combine_maximum,
                probe_mask_combine_minimum,
                probe_mask_combine_product,
                probe_mask_combine_screen,
                probe_mask_combine_sum,
                probe_mask_combine_difference,
                probe_mask_combine_exclusion,
            ];
            for (plane, combine) in probes.iter_mut().zip(fns) {
                combine(plane, &newmask, opacity, inverted).unwrap();
            }
            for (index, (plane, want)) in probes.iter().zip(&expected).enumerate() {
                let label = format!("probe-{index}-inv{inverted}-op{opacity}");
                assert_bits_eq(plane, want, &label);
            }
            // `_fold_first_maximum`: MAX(0, opacity * (inverted ? 1 - x : x)).
            let mut folded = dest.to_vec();
            probe_mask_fold_first(&mut folded, dest.len(), 1, opacity, inverted).unwrap();
            let want: Vec<f32> = dest
                .iter()
                .map(|raw| {
                    let m = mask_of(*raw);
                    if 0.0 > m { 0.0 } else { m }
                })
                .collect();
            assert_bits_eq(
                &folded,
                &want,
                &format!("probe-fold-first-inv{inverted}-op{opacity}"),
            );
        }
    }
}

#[test]
fn image_helpers_match_hand_computed_values() {
    let mut filled = [1.0f32; 4];
    probe_mask_fill(&mut filled, 0.3, 2, 2).unwrap();
    assert_bits_eq(&filled, &[0.3f32; 4], "image-fill");
    let mut zeroed = [1.0f32; 4];
    probe_mask_fill(&mut zeroed, 0.0, 2, 2).unwrap();
    assert_bits_eq(&zeroed, &[0.0f32; 4], "image-fill-zero");
    let source = [0.0f32, 0.25, 1.0, 0.125];
    let mut inverted = source;
    probe_mask_invert(&mut inverted, 1.0, 2, 2).unwrap();
    let want: Vec<f32> = source.iter().map(|value| 1.0 - value).collect();
    assert_bits_eq(&inverted, &want, "image-invert");
    let mut scaled = source;
    probe_mask_mul_const(&mut scaled, 0.7, 2, 2).unwrap();
    let want: Vec<f32> = source.iter().map(|value| value * 0.7).collect();
    assert_bits_eq(&scaled, &want, "image-mul-const");
    // Length guards: a mis-shaped buffer never reaches the C side.
    assert!(probe_mask_fold_first(&mut [0.0f32; 3], 2, 2, 1.0, false).is_err());
    assert!(probe_mask_invert(&mut [0.0f32; 3], 1.0, 2, 2).is_err());
}

#[test]
fn group_fields_serialize_only_when_non_default() {
    let spec = five_member_spec();
    let json = serde_json::to_string(&spec).unwrap();
    assert!(!json.contains("\"operator\""), "default operator written");
    assert!(
        !json.contains("\"invert_output\""),
        "default invert written"
    );
    assert!(
        !json.contains("\"group_opacity\""),
        "default opacity written"
    );
    let mut spec = five_member_spec();
    spec.operator = MaskOperator::Screen;
    spec.invert_output = true;
    spec.group_opacity = 0.7;
    let json = serde_json::to_string(&spec).unwrap();
    assert!(json.contains("\"operator\":\"screen\""), "{json}");
    assert!(json.contains("\"invert_output\":true"), "{json}");
    assert!(json.contains("\"group_opacity\":0.7"), "{json}");
    let back: MaskSpec = serde_json::from_str(&json).unwrap();
    assert_eq!(back, spec, "the group fields must read back");
}

// ---------------------------------------------------------------------------
// Lab L parametric members (B14-1c-c-1): the blendif transcription against
// the verbatim `dt_develop_blendif_process_parameters`,
// `_blendif_compute_factor` and `dt_develop_blendif_lab_make_mask`, then the
// group fold with guide images through the probe driver.
// ---------------------------------------------------------------------------

use lightamer_blend::mask::{
    ParametricColorspace, ParametricGuides, ParametricShape, compute_factor, make_mask_lab,
    process_parameters, rasterize_with_guides,
};
use lightamer_oracle::{
    probe_blendif_lab_factor, probe_blendif_lab_make_mask, probe_blendif_process_parameters,
};

/// Deterministic ranges in 0..1, the same on both sides.
fn ramp_ranges() -> [f32; 64] {
    let mut parameters = [0.0f32; 64];
    for (index, value) in parameters.iter_mut().enumerate() {
        *value = ((index * 37) % 101) as f32 / 100.0;
    }
    parameters
}

fn set_channel(parameters: &mut [f32; 64], channel: usize, values: [f32; 4]) {
    parameters[4 * channel..4 * channel + 4].copy_from_slice(&values);
}

#[test]
fn blendif_process_parameters_matches_the_oracle() {
    let boost = [0.0f32; 16];
    let mut mixed = ramp_ranges();
    // Mix the interesting shapes into the same array: an inactive channel, an
    // open low end, an open high end and the two A/B blocks.
    set_channel(&mut mixed, 0, [0.2, 0.4, 0.8, 0.9]);
    set_channel(&mut mixed, 1, [0.2, 0.4, 0.8, 1.0]);
    set_channel(&mut mixed, 2, [0.0, 0.0, 0.6, 0.8]);
    set_channel(&mut mixed, 3, [0.2, 0.4, 1.0, 1.0]);
    set_channel(&mut mixed, 4, [0.6, 0.7, 0.9, 1.0]);
    set_channel(&mut mixed, 5, [0.0, 0.0, 1.0, 1.0]);
    set_channel(&mut mixed, 6, [0.1, 0.1, 0.1, 0.1]);
    for blendif in [
        0u32,
        1,
        1 << 0,
        1 << 4,
        (1 << 1) | (1 << 5),
        1 | (1 << 4),
        (1 << 0) | (1 << 1) | (1 << 2),
        (1 << 4) | (1 << 5) | (1 << 6),
        0xffff,
    ] {
        let ours = process_parameters(blendif, &mixed, &boost);
        let mut theirs = [0.0f32; 96];
        probe_blendif_process_parameters(blendif, &mixed, &boost, &mut theirs).unwrap();
        assert_bits_eq(&ours, &theirs, &format!("process-parameters-{blendif:#x}"));
    }
}

#[test]
fn blendif_factor_matches_the_oracle() {
    let boost = [0.0f32; 16];
    let mut parameters = ramp_ranges();
    set_channel(&mut parameters, 0, [0.25, 0.5, 0.75, 0.9]);
    set_channel(&mut parameters, 1, [0.6, 0.7, 0.9, 1.0]);
    let processed = process_parameters((1 << 0) | (1 << 1), &parameters, &boost);
    for block in [0usize, 1] {
        let six: &[f32; 6] = processed[6 * block..6 * block + 6]
            .try_into()
            .expect("process_parameters yields six-wide channel blocks");
        for value in [0.0f32, 0.15, 0.25, 0.5, 0.6, 0.75, 0.9, 0.95] {
            for invert in [false, true] {
                let ours = compute_factor(value, invert, six);
                let theirs = probe_blendif_lab_factor(value, invert, six).unwrap();
                assert_eq!(
                    ours.to_bits(),
                    theirs.to_bits(),
                    "factor block {block} value {value} invert {invert}"
                );
            }
        }
    }
}

/// Four-channel guides over `96 x 64`: the L lane is a ramp 0..100 with
/// explicit breakpoint plateaus, the a/b lanes are small constants. The
/// output L is the input L squared, so the output range selects a different
/// set of pixels.
fn blendif_guides() -> (Vec<f32>, Vec<f32>) {
    let width = 96usize;
    let height = 64usize;
    let mut input = vec![0.0f32; width * height * 4];
    let mut output = vec![0.0f32; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let index = 4 * (y * width + x);
            let l = match x {
                0..=15 => 20.0f32,
                16..=63 => 30.0 + (x - 16) as f32 * (60.0 / 48.0),
                _ => 90.0f32,
            };
            input[index] = l;
            input[index + 1] = 5.0;
            input[index + 2] = -3.0;
            output[index] = l * l / 100.0;
            output[index + 1] = 5.0;
            output[index + 2] = -3.0;
        }
    }
    // Breakpoint plateaus: a few columns carry exactly the range limits the
    // make-mask matrix uses.
    for (column, value) in [
        (2usize, 0.0f32),
        (4, 30.0),
        (6, 50.0),
        (8, 70.0),
        (10, 90.0),
    ] {
        for y in 0..height {
            input[4 * (y * width + column)] = value;
            output[4 * (y * width + column)] = value * value / 100.0;
        }
    }
    (input, output)
}

#[test]
fn blendif_make_mask_matches_the_oracle() {
    let (input, output) = blendif_guides();
    let width = 96usize;
    let height = 64usize;
    let pixels = width * height;
    let boost = [0.0f32; 16];
    let mut parameters = ramp_ranges();
    set_channel(&mut parameters, 0, [0.2, 0.4, 0.7, 0.9]);
    set_channel(&mut parameters, 4, [0.1, 0.2, 0.6, 0.85]);
    let narrow = {
        let mut narrowed = parameters;
        // Zero-width slopes: `1 / fmaxf(0.001f, 0)` caps at 1000.
        set_channel(&mut narrowed, 0, [0.4, 0.4, 0.7, 0.7]);
        narrowed
    };
    let prefills: [&dyn Fn(usize) -> f32; 3] = [&|_| 0.0, &|_| 1.0, &|index| {
        index as f32 / (pixels - 1) as f32
    }];
    let mut cases = 0usize;
    for ranges in [&parameters, &narrow] {
        for blendif in [
            1u32,
            1 << 4,
            (1 << 0) | (1 << 4),
            1 | (1 << 16),
            (1 << 4) | (1 << 20),
            (1 << 0) | (1 << 4) | (1 << 16) | (1 << 20),
        ] {
            for combine in [0u32, 1, 2, 3] {
                for opacity in [0.0f32, 60.0, 100.0] {
                    let prefill = prefills[cases % 3];
                    let mut ours: Vec<f32> = (0..pixels).map(prefill).collect();
                    let mut theirs = ours.clone();
                    make_mask_lab(
                        blendif,
                        ranges,
                        &boost,
                        1 | (1 << 2),
                        combine,
                        opacity,
                        &input,
                        &output,
                        width,
                        height,
                        &mut ours,
                    )
                    .unwrap();
                    probe_blendif_lab_make_mask(
                        blendif,
                        ranges,
                        &boost,
                        1 | (1 << 2),
                        combine,
                        opacity,
                        &input,
                        &output,
                        width,
                        height,
                        &mut theirs,
                    )
                    .unwrap();
                    assert_bits_eq(
                        &ours,
                        &theirs,
                        &format!("make-mask b{blendif:#x} c{combine} o{opacity}"),
                    );
                    cases += 1;
                }
            }
        }
    }
    assert!(cases >= 100, "the matrix must actually run");
}

/// Draws a parametric member through the make-mask probe, the way
/// `_parametric_get_mask_roi` (`parametric.c:166-269`) assembles it: cleared
/// `disabled` bits, the member's ranges, opacity 100, `ENABLED |
/// CONDITIONAL` and the module's `mask_combine` (0 here).
fn oracle_parametric_plane(
    parametric: &ParametricShape,
    guides: &ParametricGuides<'_>,
    plane: &mut [f32],
) {
    plane.fill(1.0);
    let mut blendif = parametric.blendif;
    if parametric.disabled & 1 != 0 {
        blendif &= !(1 << 0);
    }
    if parametric.disabled & 2 != 0 {
        blendif &= !(1 << 4);
    }
    probe_blendif_lab_make_mask(
        blendif,
        &parametric.parameters,
        &parametric.boost,
        1 | (1 << 2),
        0,
        100.0,
        guides.input,
        guides.output,
        guides.width,
        guides.height,
        plane,
    )
    .unwrap();
}

#[expect(clippy::float_cmp)] // upstream's `!= 0.0f` / `!= 1.0f` tests: -0.0 is neutral there and here
fn neutral_range(range: &[f32]) -> bool {
    range[0] == 0.0 && range[1] == 0.0 && range[2] == 1.0 && range[3] == 1.0
}

/// `dt_masks_parametric_is_noop` (`parametric.c:62-77`) on the test side:
/// both Lab L ranges neutral and no polarity bit. Used only for the driver's
/// `nb_members`, exactly like `group.c:1161`.
fn parametric_noop(shape: &Shape, invert: bool) -> bool {
    let Shape::Parametric(parametric) = shape else {
        return false;
    };
    if invert {
        return false;
    }
    for channel in [0usize, 4] {
        if parametric.blendif & (1 << (channel + 16)) != 0 {
            return false;
        }
        if !neutral_range(&parametric.parameters[4 * channel..4 * channel + 4]) {
            return false;
        }
    }
    true
}

/// `_group_get_mask_roi_flexi` (`group.c:1001-1199`) replayed through the
/// probes, with a guide-carrying leg for parametric members. Same contract as
/// [`oracle_group_plane`]: a second transcription, the structural other leg
/// is the hand-computed unit tests.
fn oracle_group_plane_guided(
    spec: &MaskSpec,
    area: &RoiGeometry,
    guides: Option<&ParametricGuides<'_>>,
) -> Vec<f32> {
    let width = usize::try_from(area.width).unwrap();
    let height = usize::try_from(area.height).unwrap();
    let pixels = width * height;
    let first_in_place = !matches!(
        spec.operator,
        MaskOperator::Minimum
            | MaskOperator::Product
            | MaskOperator::Screen
            | MaskOperator::Sum
            | MaskOperator::Exclusion
    );
    let mut buffer = vec![0.0f32; pixels];
    if !first_in_place {
        let seed = if matches!(spec.operator, MaskOperator::Minimum | MaskOperator::Product) {
            1.0
        } else {
            0.0
        };
        probe_mask_fill(&mut buffer, seed, width, height).unwrap();
    }
    let mut bufs = vec![0.0f32; pixels];
    let mut members = 0usize;
    for (folded, member) in spec.shapes.iter().enumerate() {
        let in_place = first_in_place && folded == 0;
        if in_place {
            draw_guided(&member.shape, area, guides, &mut buffer);
            probe_mask_fold_first(&mut buffer, width, height, member.opacity, member.invert)
                .unwrap();
        } else {
            probe_mask_fill(&mut bufs, 0.0, width, height).unwrap();
            draw_guided(&member.shape, area, guides, &mut bufs);
            fold_probe(
                spec.operator,
                &mut buffer,
                &bufs,
                member.opacity,
                member.invert,
            );
        }
        if !parametric_noop(&member.shape, member.invert) {
            members += 1;
        }
    }
    if members == 0 {
        // group.c:1165-1174, before the group invert and opacity.
        probe_mask_fill(&mut buffer, 1.0, width, height).unwrap();
        return buffer;
    }
    if spec.invert_output {
        probe_mask_invert(&mut buffer, 1.0, width, height).unwrap();
    }
    if spec.group_opacity.to_bits() != 1.0f32.to_bits() {
        probe_mask_mul_const(&mut buffer, spec.group_opacity, width, height).unwrap();
    }
    buffer
}

fn draw_guided(
    shape: &Shape,
    area: &RoiGeometry,
    guides: Option<&ParametricGuides<'_>>,
    plane: &mut [f32],
) {
    match shape {
        Shape::Parametric(parametric) => match guides {
            // `parametric.c:184-189`: no guide image, mask = 1.
            None => plane.fill(1.0),
            Some(guides) => oracle_parametric_plane(parametric, guides, plane),
        },
        other => draw_member(other, area, plane),
    }
}

fn parametric_shape(blendif: u32, input: [f32; 4], output: [f32; 4]) -> ParametricShape {
    let mut parameters = [0.0f32; 64];
    parameters[0..4].copy_from_slice(&input);
    parameters[16..20].copy_from_slice(&output);
    ParametricShape {
        blendif,
        parameters,
        boost: [0.0; 16],
        colorspace: ParametricColorspace::Lab,
        channel: 0,
        in_out: 0,
        disabled: 0,
    }
}

fn parametric_member(shape: &ParametricShape, opacity: f32, invert: bool) -> MaskShapeSettings {
    MaskShapeSettings {
        shape: Shape::Parametric(*shape),
        opacity,
        invert,
    }
}

fn blendif_area() -> RoiGeometry {
    RoiGeometry {
        x: 0,
        y: 0,
        width: 96,
        height: 64,
        scale: 1.0,
        image_width: 96,
        image_height: 64,
    }
}

fn circle_member() -> MaskShapeSettings {
    MaskShapeSettings {
        shape: Shape::Circle(CircleShape {
            center: [0.5, 0.5],
            radius: 0.12,
            border: 0.08,
        }),
        opacity: 1.0,
        invert: false,
    }
}

#[test]
fn parametric_group_fold_matches_the_oracle() {
    let area = blendif_area();
    let (input, output) = blendif_guides();
    let guides = ParametricGuides {
        input: &input,
        output: &output,
        width: 96,
        height: 64,
    };
    let pixels = 96 * 64;
    let parametric = parametric_member(
        &parametric_shape(
            (1 << 0) | (1 << 4),
            [0.2, 0.4, 0.7, 0.85],
            [0.1, 0.2, 0.5, 0.75],
        ),
        1.0,
        false,
    );
    // Single parametric member.
    let single = MaskSpec::new(vec![parametric.clone()]);
    let mut ours = vec![0.0f32; pixels];
    rasterize_with_guides(&single, &area, &IdentitySpace, Some(&guides), &mut ours).unwrap();
    assert_bits_eq(
        &ours,
        &oracle_group_plane_guided(&single, &area, Some(&guides)),
        "single",
    );
    assert_nontrivial(&ours, "single-parametric");
    // With a feathered circle under three operators.
    for operator in [
        MaskOperator::Maximum,
        MaskOperator::Minimum,
        MaskOperator::Product,
    ] {
        let spec = group_spec(
            operator,
            vec![parametric.clone(), circle_member()],
            false,
            1.0,
        );
        let mut ours = vec![0.0f32; pixels];
        rasterize_with_guides(&spec, &area, &IdentitySpace, Some(&guides), &mut ours).unwrap();
        assert_bits_eq(
            &ours,
            &oracle_group_plane_guided(&spec, &area, Some(&guides)),
            &format!("parametric-circle-{operator:?}"),
        );
        assert_nontrivial(&ours, &format!("parametric-circle-{operator:?}"));
    }
    // Member inversion and half opacity.
    for (invert, opacity) in [(true, 1.0f32), (false, 0.5)] {
        let spec = MaskSpec::new(vec![parametric_member(
            &parametric_shape(
                (1 << 0) | (1 << 4),
                [0.2, 0.4, 0.7, 0.85],
                [0.1, 0.2, 0.5, 0.75],
            ),
            opacity,
            invert,
        )]);
        let mut ours = vec![0.0f32; pixels];
        rasterize_with_guides(&spec, &area, &IdentitySpace, Some(&guides), &mut ours).unwrap();
        assert_bits_eq(
            &ours,
            &oracle_group_plane_guided(&spec, &area, Some(&guides)),
            &format!("parametric-inv{invert}-op{opacity}"),
        );
    }
}

#[test]
fn parametric_without_guides_is_the_drawn_member_plus_one() {
    let area = blendif_area();
    let pixels = 96 * 64;
    let parametric = parametric_member(
        &parametric_shape(1, [0.2, 0.4, 0.7, 0.85], [0.0, 0.0, 1.0, 1.0]),
        1.0,
        false,
    );
    let circle = MaskSpec::new(vec![circle_member()]);
    let mut circle_plane = vec![0.0f32; pixels];
    rasterize(&circle, &area, &IdentitySpace, &mut circle_plane).unwrap();
    assert!(
        circle_plane
            .iter()
            .any(|value| value.to_bits() != 0x3f80_0000),
        "the circle must leave part of the region below 1"
    );
    // Maximum: the parametric plane of 1.0 wins everywhere.
    let maximum = group_spec(
        MaskOperator::Maximum,
        vec![circle_member(), parametric.clone()],
        false,
        1.0,
    );
    let mut ours = vec![0.0f32; pixels];
    rasterize(&maximum, &area, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(
        &ours,
        &oracle_group_plane_guided(&maximum, &area, None),
        "no-guides-max",
    );
    assert!(ours.iter().all(|value| value.to_bits() == 0x3f80_0000));
    assert!(
        ours.iter()
            .zip(&circle_plane)
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "maximum must differ from the circle alone"
    );
    // Minimum: 1.0 is the operator's identity, so the circle decides.
    let minimum = group_spec(
        MaskOperator::Minimum,
        vec![circle_member(), parametric],
        false,
        1.0,
    );
    let mut minimum_circle = vec![0.0f32; pixels];
    let circle_minimum = group_spec(MaskOperator::Minimum, vec![circle_member()], false, 1.0);
    rasterize(&circle_minimum, &area, &IdentitySpace, &mut minimum_circle).unwrap();
    let mut ours = vec![0.0f32; pixels];
    rasterize(&minimum, &area, &IdentitySpace, &mut ours).unwrap();
    assert_bits_eq(
        &ours,
        &oracle_group_plane_guided(&minimum, &area, None),
        "no-guides-min",
    );
    assert_bits_eq(&ours, &minimum_circle, "no-guides-min-is-circle");
}

#[test]
fn all_neutral_parametric_members_fall_back_to_opaque() {
    let area = blendif_area();
    let (input, output) = blendif_guides();
    let guides = ParametricGuides {
        input: &input,
        output: &output,
        width: 96,
        height: 64,
    };
    let pixels = 96 * 64;
    let neutral = parametric_shape(1, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let spec = MaskSpec::new(vec![parametric_member(&neutral, 0.5, false)]);
    let mut ours = vec![0.0f32; pixels];
    rasterize_with_guides(&spec, &area, &IdentitySpace, Some(&guides), &mut ours).unwrap();
    assert!(ours.iter().all(|value| value.to_bits() == 0x3f80_0000));
    assert_bits_eq(
        &ours,
        &oracle_group_plane_guided(&spec, &area, Some(&guides)),
        "all-neutral",
    );
    // The early return sits before the group invert and opacity
    // (`group.c:1165-1174`): neither reaches the 1.0 plane.
    let mut settings = MaskSpec::new(vec![parametric_member(&neutral, 1.0, false)]);
    settings.invert_output = true;
    settings.group_opacity = 0.5;
    let mut ours = vec![0.0f32; pixels];
    rasterize_with_guides(&settings, &area, &IdentitySpace, Some(&guides), &mut ours).unwrap();
    assert!(ours.iter().all(|value| value.to_bits() == 0x3f80_0000));
    assert_bits_eq(
        &ours,
        &oracle_group_plane_guided(&settings, &area, Some(&guides)),
        "all-neutral-settings",
    );
}

#[test]
fn parametric_member_json_round_trips() {
    let spec = MaskSpec::new(vec![parametric_member(
        &parametric_shape(
            (1 << 0) | (1 << 4),
            [0.2, 0.4, 0.6, 0.8],
            [0.0, 0.0, 0.45, 0.6],
        ),
        0.5,
        true,
    )]);
    let json = serde_json::to_string(&spec).unwrap();
    assert!(json.contains("\"kind\":\"parametric\""), "{json}");
    assert!(json.contains("\"colorspace\":\"lab\""), "{json}");
    let back: MaskSpec = serde_json::from_str(&json).unwrap();
    assert_eq!(back, spec);
}

#[test]
fn parametric_fixed_arrays_refuse_wrong_lengths() {
    let spec = MaskSpec::new(vec![parametric_member(
        &parametric_shape(
            (1 << 0) | (1 << 4),
            [0.2, 0.4, 0.6, 0.8],
            [0.0, 0.0, 0.45, 0.6],
        ),
        0.5,
        true,
    )]);
    let good = serde_json::to_value(&spec).unwrap();
    for (field, good_len) in [("parameters", 64usize), ("boost", 16)] {
        for len in [good_len - 1, good_len + 1] {
            let mut bad = good.clone();
            let array = bad["shapes"][0][field].as_array_mut().unwrap();
            assert_eq!(array.len(), good_len, "{field}");
            if len < good_len {
                array.pop();
            } else {
                array.push(serde_json::json!(0.0));
            }
            assert_eq!(array.len(), len, "{field}");
            let err = serde_json::from_value::<MaskSpec>(bad)
                .expect_err("a wrong-length array must not decode");
            assert!(
                err.to_string().contains("invalid length"),
                "{field} len {len}: {err}"
            );
        }
    }
}

#[test]
fn blendif_process_parameters_shifts_the_a_and_b_blocks() {
    let boost = [0.0f32; 16];
    let mut parameters = ramp_ranges();
    for channel in [2usize, 5, 6] {
        set_channel(&mut parameters, channel, [0.2, 0.4, 0.8, 1.0]);
    }
    // Channel 5 alone, then the B_in / A_out / B_out trio, all with
    // non-degenerate ranges so the 0.5 shift reaches the slopes.
    for blendif in [1u32 << 5, (1 << 2) | (1 << 5) | (1 << 6)] {
        let ours = process_parameters(blendif, &parameters, &boost);
        let mut theirs = [0.0f32; 96];
        probe_blendif_process_parameters(blendif, &parameters, &boost, &mut theirs).unwrap();
        assert_bits_eq(&ours, &theirs, &format!("shifted-blocks-{blendif:#x}"));
    }
}

/// `a` / `b` lanes that sweep most of the stored range, so the `/ 256`
/// row multipliers sit on their slopes for many pixels.
fn ab_guides(width: usize, height: usize) -> (Vec<f32>, Vec<f32>) {
    let pixels = width * height;
    let mut input = vec![0.0f32; pixels * 4];
    let mut output = vec![0.0f32; pixels * 4];
    let (input_pixels, _) = input.as_chunks_mut::<4>();
    let (output_pixels, _) = output.as_chunks_mut::<4>();
    for (index, (pixel_in, pixel_out)) in input_pixels.iter_mut().zip(output_pixels).enumerate() {
        let t = index as f32 / (pixels - 1) as f32;
        pixel_in[0] = 50.0;
        pixel_in[1] = -128.0 + 256.0 * t;
        pixel_in[2] = 100.0 - 200.0 * t;
        pixel_out[0] = 50.0;
        pixel_out[1] = 120.0 - 240.0 * t;
        pixel_out[2] = -100.0 + 200.0 * t;
    }
    (input, output)
}

#[test]
fn blendif_make_mask_covers_the_a_and_b_rows() {
    let width = 16usize;
    let height = 4usize;
    let (input, output) = ab_guides(width, height);
    let mut parameters = ramp_ranges();
    set_channel(&mut parameters, 1, [0.2, 0.4, 0.8, 1.0]);
    set_channel(&mut parameters, 2, [0.1, 0.3, 0.7, 0.9]);
    set_channel(&mut parameters, 5, [0.25, 0.45, 0.75, 0.95]);
    set_channel(&mut parameters, 6, [0.05, 0.2, 0.6, 0.85]);
    let boost = [0.0f32; 16];
    for blendif in [(1u32 << 1) | (1 << 2), (1 << 5) | (1 << 6)] {
        let mut ours = vec![1.0f32; width * height];
        make_mask_lab(
            blendif,
            &parameters,
            &boost,
            1 | (1 << 2),
            0,
            100.0,
            &input,
            &output,
            width,
            height,
            &mut ours,
        )
        .unwrap();
        let mut theirs = vec![1.0f32; width * height];
        probe_blendif_lab_make_mask(
            blendif,
            &parameters,
            &boost,
            1 | (1 << 2),
            0,
            100.0,
            &input,
            &output,
            width,
            height,
            &mut theirs,
        )
        .unwrap();
        assert_bits_eq(&ours, &theirs, &format!("ab-rows-{blendif:#x}"));
    }
}
