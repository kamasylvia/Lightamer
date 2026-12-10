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
