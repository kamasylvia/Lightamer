// SPDX-License-Identifier: GPL-3.0-or-later
//! `mask-demo`: B14-1c-d drawn-mask evidence on a CC0 RAW.
//!
//! Renders the develop-probe export chain with `exposure` (+1 EV) unblended,
//! then behind 13 drawn masks (four shapes, the seven flexi operators, the
//! output invert and a 0.6 group opacity). Every masked frame gets its own
//! full-size mask plane, rasterized here through the same public API the
//! pipeline uses, and a numerical self-check against that plane: `m == 1`
//! pixels must equal the unblended exposure frame byte for byte, `m == 0`
//! pixels the module-less frame, and partial pixels must stay between the
//! two. The numbers are the review surface, no image is ever read.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use lightamer_blend::mask::{
    CircleShape, EllipseShape, GradientShape, MaskOperator, MaskShapeSettings, PathShape, Shape,
    rasterize,
};
use lightamer_blend::path::PathNode;
use lightamer_blend::{CropSpace, MaskSpec, RoiGeometry};

use crate::cmp::Image;
use crate::develop_probe;
use crate::util::Error;

/// One `mask-demo` request.
pub struct MaskRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination directory for the 15 full frames and 13 mask planes.
    pub out_dir: PathBuf,
    /// Optional directory for the 8-bit comparison strips (created).
    pub evidence_dir: Option<PathBuf>,
}

/// What one run wrote, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct MaskReport {
    /// Full frames `(file name, width, height)` in render order.
    pub frames: Vec<(String, u32, u32)>,
    /// Mask planes `(file name, width, height)` in render order.
    pub masks: Vec<(String, u32, u32)>,
    /// Comparison strips (empty without `--evidence`).
    pub compares: Vec<PathBuf>,
    /// Every written file.
    pub files: Vec<PathBuf>,
}

/// Decoded frame facts the mask geometry needs: drawn shapes normalize
/// against the uncropped frame and the loader crop shifts them into the
/// output, exactly like the pipeline (`render.rs:1165-1213`).
struct Facts {
    width: u32,
    height: u32,
    uncropped_width: u32,
    uncropped_height: u32,
    crop_left: i32,
    crop_top: i32,
}

/// Long edge of one comparison cell: three cells stay under 1200 px wide.
const CELL_EDGE: u32 = 400;

/// Tolerance on the between check, in 1/65535 units.
const PARTIAL_TOLERANCE: u16 = 8;

/// A partial pixel whose plane predicts at least this much movement must sit
/// at least [`ENDPOINT_MARGIN`] away from the reference that side starts at;
/// an ignored mask (`F == E`) then fails instead of passing the between check.
const ENDPOINT_SPREAD: f64 = 16.0;

/// How far from the predicted-away reference a partial pixel must land.
const ENDPOINT_MARGIN: u16 = 2;

/// One control point: the label, plus the uncropped-frame fractions it is
/// printed at (the pixel is derived from the decoded metadata, so the table
/// stays valid for samples with a different crop).
struct ControlPoint {
    label: &'static str,
    norm: [f64; 2],
}

/// Inside / two outside points, as fractions of the uncropped frame.
const SHAPE_POINTS: [ControlPoint; 3] = [
    ControlPoint {
        label: "inside",
        norm: [0.5, 0.5],
    },
    ControlPoint {
        label: "outside",
        norm: [0.072_297_297_297_297_3, 0.072_911_392_405_063_3],
    },
    ControlPoint {
        label: "outside2",
        norm: [0.952_702_702_702_702_7, 0.961_012_658_227_848_1],
    },
];

/// The sigmoid's two ends and its pivot.
const GRADIENT_POINTS: [ControlPoint; 3] = [
    ControlPoint {
        label: "top",
        norm: [0.5, 0.024_303_797_468_354_43],
    },
    ControlPoint {
        label: "pivot",
        norm: [0.5, 0.5],
    },
    ControlPoint {
        label: "bottom",
        norm: [0.5, 0.996_202_531_645_569_6],
    },
];

/// The operator gate's three interior points (`mask_gate.rs:1756`): only A,
/// A ∩ B, outside both.
const OPERATOR_POINTS: [ControlPoint; 3] = [
    ControlPoint {
        label: "only-A",
        norm: [0.406_25, 0.5],
    },
    ControlPoint {
        label: "A+B",
        norm: [0.5, 0.5],
    },
    ControlPoint {
        label: "outside",
        norm: [0.072_297_297_297_297_3, 0.072_911_392_405_063_3],
    },
];

/// One masked leg: the frame stem (`<stem>.png`), its comparison strip, and
/// the mask that feeds both the probe and this demo's own plane.
struct MaskedVariant {
    stem: &'static str,
    compare: &'static str,
    spec: MaskSpec,
    points: &'static [ControlPoint],
}

/// 8-bit quantization for evidence files: the same rounded scale as the
/// 16-bit writer, one byte per channel. Copied from `blend_demo` (private
/// there, and this lane does not touch that module).
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
// The clamp bounds the value to 0..=255 and rounding makes it integral.
fn quant8(v: f32) -> u8 {
    (v * 255.0_f32).clamp(0.0, 255.0).round() as u8
}

/// Writes an 8-bit RGB PNG (evidence only).
fn write_rgb8_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), Error> {
    let file = std::fs::File::create(path).map_err(|err| crate::util::io_error(path, err))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder
        .write_header()
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    png.write_image_data(rgb)
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    Ok(())
}

/// Writes an 8-bit grayscale PNG (one mask plane, full frame).
fn write_gray8_png(path: &Path, width: u32, height: u32, gray: &[u8]) -> Result<(), Error> {
    let file = std::fs::File::create(path).map_err(|err| crate::util::io_error(path, err))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut png = encoder
        .write_header()
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    png.write_image_data(gray)
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    png.finish()
        .map_err(|err| Error(format!("mask-demo: png: {err}")))?;
    Ok(())
}

/// 8-bit per-pixel luminance from a decoded 16-bit PNG: the RGB mean through
/// the evidence quantizer.
fn luminance8(image: &Image) -> Vec<u8> {
    image
        .samples
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| {
            let [r, g, b] = *pixel;
            quant8((f32::from(r) + f32::from(g) + f32::from(b)) / 3.0 / 65535.0)
        })
        .collect()
}

/// Box-filter downsample of decoded 16-bit RGB samples to a `<= max_edge`
/// long side, 8-bit RGB. The integer factor keeps it deterministic.
#[expect(clippy::cast_possible_truncation)]
// Evidence-only downsampling: f64 box means narrowed to f32 lose ~1e-7
// relative, far below the 1/255 evidence-quantizer step, so the rounding is
// unobservable downstream.
fn thumbnail_rgb8(width: u32, height: u32, samples: &[u16], max_edge: u32) -> (u32, u32, Vec<u8>) {
    let step = width.max(height).div_ceil(max_edge).max(1);
    let (ow, oh) = (width / step, height / step);
    let pixels = samples.as_chunks::<3>().0;
    let stride = width as usize;
    let mut rgb = Vec::with_capacity((ow * oh * 3) as usize);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = [0.0f64; 3];
            let mut count = 0.0f64;
            for dy in 0..step {
                for dx in 0..step {
                    let index = (oy * step + dy) as usize * stride + (ox * step + dx) as usize;
                    if let Some(pixel) = pixels.get(index) {
                        let [r, g, b] = *pixel;
                        sum[0] += f64::from(r);
                        sum[1] += f64::from(g);
                        sum[2] += f64::from(b);
                        count += 1.0;
                    }
                }
            }
            let count = count.max(1.0);
            for &channel in &sum {
                rgb.push(quant8((channel / count / 65535.0) as f32));
            }
        }
    }
    (ow, oh, rgb)
}

/// Box-filter downsample of a mask plane to a `<= max_edge` long side, 8-bit
/// RGB with the quantized mask value in all three lanes.
#[expect(clippy::cast_possible_truncation)]
// Same evidence-only rounding note as `thumbnail_rgb8`.
fn thumbnail_gray8(width: u32, height: u32, plane: &[f32], max_edge: u32) -> (u32, u32, Vec<u8>) {
    let step = width.max(height).div_ceil(max_edge).max(1);
    let (ow, oh) = (width / step, height / step);
    let stride = width as usize;
    let mut rgb = Vec::with_capacity((ow * oh * 3) as usize);
    for oy in 0..oh {
        for ox in 0..ow {
            let mut sum = 0.0f64;
            let mut count = 0.0f64;
            for dy in 0..step {
                for dx in 0..step {
                    let index = (oy * step + dy) as usize * stride + (ox * step + dx) as usize;
                    if let Some(&value) = plane.get(index) {
                        sum += f64::from(value);
                        count += 1.0;
                    }
                }
            }
            let value = sum / count.max(1.0);
            let byte = quant8(value as f32);
            rgb.extend_from_slice(&[byte, byte, byte]);
        }
    }
    (ow, oh, rgb)
}

/// Three equal RGB cells side by side: front, back, mask.
fn compose_strip(
    cell_w: u32,
    cell_h: u32,
    front: &[u8],
    back: &[u8],
    mask: &[u8],
) -> Result<Vec<u8>, Error> {
    let row = cell_w as usize * 3;
    if front.len() != back.len()
        || front.len() != mask.len()
        || front.len() != row * cell_h as usize
    {
        return Err(Error("mask-demo: strip cells disagree".to_owned()));
    }
    let mut out = Vec::with_capacity(row * 3 * cell_h as usize);
    let cells = front
        .chunks_exact(row)
        .zip(back.chunks_exact(row))
        .zip(mask.chunks_exact(row));
    for ((front_row, back_row), mask_row) in cells {
        out.extend_from_slice(front_row);
        out.extend_from_slice(back_row);
        out.extend_from_slice(mask_row);
    }
    Ok(out)
}

/// Counters from one masked-frame self-check.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct MaskCheck {
    /// Pixels the plane says are fully masked.
    full: u64,
    /// Pixels the plane says are untouched.
    clear: u64,
    /// Pixels strictly between the two references.
    partial: u64,
    /// Clipped pixels skipped by the between check.
    skipped: u64,
    /// Largest overrun past the reference pair, in 1/65535 units.
    max_excess: u16,
}

/// One masked frame against its own plane: `m == 1` pixels must equal the
/// unblended exposure frame byte for byte, `m == 0` pixels the module-less
/// frame, and partial pixels must stay between the two.
///
/// The clipped-pixel skip applies to the between check only: at `m == 1`/`0`
/// the blend is the bit-for-bit identity (`a*0 + b*1`, `a*1 + b*0`), so a
/// clipped reference channel does not loosen those two classes.
///
/// # Errors
///
/// The three frames or the plane disagree in size, or the first violation.
#[expect(clippy::float_cmp)] // exact: the rasterizer writes the endpoints bit for bit
fn check_consistency(
    original: &Image,
    exposure: &Image,
    frame: &Image,
    mask: &[f32],
) -> Result<MaskCheck, Error> {
    let (width, height) = (frame.width, frame.height);
    if original.width != width
        || original.height != height
        || exposure.width != width
        || exposure.height != height
        || original.channels != 3
        || exposure.channels != 3
        || frame.channels != 3
    {
        return Err(Error(
            "mask-demo: consistency frames disagree in size or channels".to_owned(),
        ));
    }
    let pixels = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or_else(|| Error("mask-demo: frame size overflows".to_owned()))?;
    if mask.len() != pixels {
        return Err(Error(format!(
            "mask-demo: mask plane has {} values, frame wants {pixels}",
            mask.len()
        )));
    }
    let original_px = original.samples.as_chunks::<3>().0;
    let exposure_px = exposure.samples.as_chunks::<3>().0;
    let frame_px = frame.samples.as_chunks::<3>().0;
    if original_px.len() != pixels || exposure_px.len() != pixels || frame_px.len() != pixels {
        return Err(Error("mask-demo: frame samples disagree".to_owned()));
    }
    let mut check = MaskCheck::default();
    let cells = original_px
        .iter()
        .zip(exposure_px)
        .zip(frame_px.iter().zip(mask));
    for (index, ((original, exposure), (frame, &m))) in cells.enumerate() {
        let [or_, og, ob] = *original;
        let [er, eg, eb] = *exposure;
        let [fr, fg, fb] = *frame;
        if m == 1.0 {
            if (fr, fg, fb) != (er, eg, eb) {
                return Err(violation(
                    "full pixel differs from the unblended exposure",
                    index,
                    width,
                    &check,
                ));
            }
            check.full += 1;
            continue;
        }
        if m == 0.0 {
            if (fr, fg, fb) != (or_, og, ob) {
                return Err(violation(
                    "clear pixel differs from the module-less frame",
                    index,
                    width,
                    &check,
                ));
            }
            check.clear += 1;
            continue;
        }
        // +1 EV clipping broke the linear relation the between check relies
        // on; the two exact classes above do not need it.
        if er == u16::MAX || eg == u16::MAX || eb == u16::MAX {
            check.skipped += 1;
            continue;
        }
        check.partial += 1;
        for (fv, ov, ev) in [(fr, or_, er), (fg, og, eg), (fb, ob, eb)] {
            let (lo, hi) = (ov.min(ev), ov.max(ev));
            let excess = lo.saturating_sub(fv).max(fv.saturating_sub(hi));
            check.max_excess = check.max_excess.max(excess);
            if excess > PARTIAL_TOLERANCE {
                let what = format!(
                    "partial pixel outside the pair (frame {fv}, original {ov}, exposure {ev}, excess {excess})"
                );
                return Err(violation(&what, index, width, &check));
            }
            // An ignored mask leaves F at one reference; the between check
            // alone accepts that, so ask each side to be measurably left.
            let spread = f64::from(hi - lo);
            let m = f64::from(m);
            if m * spread >= ENDPOINT_SPREAD && fv.abs_diff(ov) < ENDPOINT_MARGIN {
                let what = format!(
                    "partial pixel stayed at the module-less reference (mask {m:.6}, pair {ov}..{ev})"
                );
                return Err(violation(&what, index, width, &check));
            }
            if (1.0 - m) * spread >= ENDPOINT_SPREAD && fv.abs_diff(ev) < ENDPOINT_MARGIN {
                let what = format!(
                    "partial pixel stayed at the exposure reference (mask {m:.6}, pair {ov}..{ev})"
                );
                return Err(violation(&what, index, width, &check));
            }
        }
    }
    Ok(check)
}

/// First-violation error: output coordinates plus the class counts so far.
fn violation(what: &str, index: usize, width: u32, check: &MaskCheck) -> Error {
    let x = index % width as usize;
    let y = index / width as usize;
    Error(format!(
        "mask-demo: {what} at ({x},{y}); full={} clear={} partial={} skipped={} max_excess={}",
        check.full, check.clear, check.partial, check.skipped, check.max_excess
    ))
}

/// One member shape with the gate's uniform fold settings.
fn single_shape(shape: Shape) -> MaskSpec {
    MaskSpec::new(vec![MaskShapeSettings {
        shape,
        opacity: 1.0,
        invert: false,
    }])
}

/// The gate's center circle (`mask_gate.rs:465`).
fn circle_spec() -> MaskSpec {
    single_shape(Shape::Circle(CircleShape {
        center: [0.5, 0.5],
        radius: 0.25,
        border: 0.05,
    }))
}

/// The gate's sigmoid gradient (`mask_gate.rs:498`).
fn gradient_spec() -> MaskSpec {
    single_shape(Shape::Gradient(GradientShape {
        anchor: [0.5, 0.5],
        rotation: 0.0,
        compression: 0.1,
        steepness: 1.0,
        curvature: 0.0,
        linear: false,
    }))
}

/// The gate's equidistant ellipse variant (`mask_gate.rs:904`).
fn ellipse_spec() -> MaskSpec {
    single_shape(Shape::Ellipse(EllipseShape {
        center: [0.5, 0.5],
        radius: [0.30, 0.18],
        rotation: 30.0,
        border: 0.05,
        proportional: false,
    }))
}

/// The gate's path blob (`mask_gate.rs:1261`).
fn path_spec() -> MaskSpec {
    single_shape(Shape::Path(PathShape {
        nodes: path_blob_nodes(),
    }))
}

/// A ring of corners around the frame center (`mask_gate.rs:1205`).
#[expect(clippy::cast_precision_loss)]
// Fixture indices and the ring count are single digits; f32 holds them exactly.
fn path_loop_corners(count: usize, radius: f32) -> Vec<[f32; 2]> {
    (0..count)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / count as f32;
            [0.5 + radius * angle.cos(), 0.5 + radius * angle.sin()]
        })
        .collect()
}

/// Control points from `_path_catmull_to_bezier` (`mask_gate.rs:1157`): the
/// same f32 expression order.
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

/// A corner loop smoothed the way `_path_init_ctrl_points` does
/// (`mask_gate.rs:1175`).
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
    if n < 2 {
        return nodes;
    }
    for i in 0..n {
        let p1 = corners.get((i + n - 1) % n).copied().unwrap_or([0.0, 0.0]);
        let p2 = corners.get(i).copied().unwrap_or([0.0, 0.0]);
        let p3 = corners.get((i + 1) % n).copied().unwrap_or([0.0, 0.0]);
        let p4 = corners.get((i + 2) % n).copied().unwrap_or([0.0, 0.0]);
        let (b1, b2) = path_catmull_to_bezier(p1, p2, p3, p4);
        if let Some(node) = nodes.get_mut(i) {
            node.ctrl2 = b1;
        }
        if let Some(node) = nodes.get_mut((i + 1) % n) {
            node.ctrl1 = b2;
        }
    }
    nodes
}

/// A smooth closed blob inside the frame (`mask_gate.rs:1261`): eight
/// Catmull nodes around the center, feathered 0.02.
fn path_blob_nodes() -> Vec<PathNode> {
    let mut nodes = path_smooth_loop(&path_loop_corners(8, 0.15));
    for node in &mut nodes {
        node.border = [0.02, 0.02];
    }
    nodes
}

/// One operator leg: the gate's circle A then ellipse B (`mask_gate.rs:1512`
/// / `:1527`, fold order matters for difference and exclusion), folded by
/// the marker's operator, invert and group opacity.
fn operator_spec(operator: MaskOperator, invert_output: bool, group_opacity: f32) -> MaskSpec {
    let circle = CircleShape {
        center: [0.44, 0.5],
        radius: 0.12,
        border: 0.04,
    };
    let ellipse = EllipseShape {
        center: [0.56, 0.5],
        radius: [0.12, 0.08],
        rotation: 20.0,
        border: 0.04,
        proportional: false,
    };
    let mut spec = MaskSpec::new(vec![
        MaskShapeSettings {
            shape: Shape::Circle(circle),
            opacity: 1.0,
            invert: false,
        },
        MaskShapeSettings {
            shape: Shape::Ellipse(ellipse),
            opacity: 1.0,
            invert: false,
        },
    ]);
    spec.operator = operator;
    spec.invert_output = invert_output;
    spec.group_opacity = group_opacity;
    spec
}

/// The 13 masked legs: four shapes, seven operators, the output invert and
/// the 0.6 group opacity.
fn masked_variants() -> Vec<MaskedVariant> {
    use MaskOperator as Op;
    vec![
        MaskedVariant {
            stem: "mask_shape_circle",
            compare: "mask_compare_circle.png",
            spec: circle_spec(),
            points: &SHAPE_POINTS,
        },
        MaskedVariant {
            stem: "mask_shape_gradient",
            compare: "mask_compare_gradient.png",
            spec: gradient_spec(),
            points: &GRADIENT_POINTS,
        },
        MaskedVariant {
            stem: "mask_shape_ellipse",
            compare: "mask_compare_ellipse.png",
            spec: ellipse_spec(),
            points: &SHAPE_POINTS,
        },
        MaskedVariant {
            stem: "mask_shape_path",
            compare: "mask_compare_path.png",
            spec: path_spec(),
            points: &SHAPE_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_maximum",
            compare: "mask_compare_op-maximum.png",
            spec: operator_spec(Op::Maximum, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_screen",
            compare: "mask_compare_op-screen.png",
            spec: operator_spec(Op::Screen, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_minimum",
            compare: "mask_compare_op-minimum.png",
            spec: operator_spec(Op::Minimum, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_product",
            compare: "mask_compare_op-product.png",
            spec: operator_spec(Op::Product, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_sum",
            compare: "mask_compare_op-sum.png",
            spec: operator_spec(Op::Sum, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_difference",
            compare: "mask_compare_op-difference.png",
            spec: operator_spec(Op::Difference, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_op_exclusion",
            compare: "mask_compare_op-exclusion.png",
            spec: operator_spec(Op::Exclusion, false, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_group_invert",
            compare: "mask_compare_group-invert.png",
            spec: operator_spec(Op::Maximum, true, 1.0),
            points: &OPERATOR_POINTS,
        },
        MaskedVariant {
            stem: "mask_group_opacity",
            compare: "mask_compare_group-opacity.png",
            spec: operator_spec(Op::Maximum, false, 0.6),
            points: &OPERATOR_POINTS,
        },
    ]
}

/// One probe leg through the shared `run()` entry: the exposure stage with
/// this blend list and, optionally, this mask.
fn render_probe(
    req: &MaskRequest,
    file: &str,
    exposure: Option<f32>,
    blends: Vec<(String, f64, lightamer_blend::BlendMode)>,
    mask: Option<MaskSpec>,
) -> Result<PathBuf, Error> {
    let path = req.out_dir.join(file);
    develop_probe::run(&develop_probe::ProbeRequest {
        input: req.input.clone(),
        out: path.clone(),
        with_gamma: false,
        with_lens: false,
        flip: None,
        crop: None,
        ashift: None,
        rgbcurve: None,
        rgblevels: None,
        tonecurve: None,
        exposure,
        blends,
        mask,
    })?;
    Ok(path)
}

/// Reads one just-written 16-bit frame back for the numerical summary.
fn read_frame(path: &Path) -> Result<Image, Error> {
    crate::cmp::read_png(path).map_err(|err| Error(format!("mask-demo: read back failed: {err}")))
}

/// Prints one frame's dimensions, 8-bit luminance mean and mean absolute
/// difference against the module-less frame.
fn print_frame(name: &str, image: &Image, baseline: &[u8]) {
    let lum = luminance8(image);
    let mut mean = 0.0f64;
    let mut mad = 0.0f64;
    let mut count = 0.0f64;
    for (&value, &base) in lum.iter().zip(baseline) {
        mean += f64::from(value);
        mad += f64::from(value.abs_diff(base));
        count += 1.0;
    }
    let count = count.max(1.0);
    println!(
        "mask-demo: frame {name} {}x{} mean={:.2} mad_vs_original={:.3}",
        image.width,
        image.height,
        mean / count,
        mad / count
    );
}

/// The mask value at one output pixel.
fn plane_value(plane: &[f32], width: u32, x: u32, y: u32) -> f32 {
    let index = y as usize * width as usize + x as usize;
    plane.get(index).copied().unwrap_or(f32::NAN)
}

/// Exact endpoint count: the rasterizer writes 1.0 and 0.0 bit for bit, so
/// the comparison is deliberately exact.
#[expect(clippy::float_cmp)]
fn count_exact(plane: &[f32], target: f32) -> usize {
    plane.iter().filter(|&&m| m == target).count()
}

/// Prints one control point: output pixel, uncropped-frame fractions, value.
fn print_point(stem: &str, point: &ControlPoint, facts: &Facts, plane: &[f32]) {
    #[expect(clippy::cast_possible_truncation)]
    // Rounding to whole output pixels: the fraction times the uncropped edge
    // stays far inside i64.
    let x = (point.norm[0] * f64::from(facts.uncropped_width)).round() as i64
        - i64::from(facts.crop_left);
    #[expect(clippy::cast_possible_truncation)]
    // Same rounding note as `x`.
    let y = (point.norm[1] * f64::from(facts.uncropped_height)).round() as i64
        - i64::from(facts.crop_top);
    match (u32::try_from(x), u32::try_from(y)) {
        (Ok(px), Ok(py)) if px < facts.width && py < facts.height => {
            let m = plane_value(plane, facts.width, px, py);
            println!(
                "mask-demo: mask {stem} point {} px=({px},{py}) norm=({:.6},{:.6}) m={m:.6}",
                point.label, point.norm[0], point.norm[1]
            );
        }
        _ => println!(
            "mask-demo: mask {stem} point {} off-frame norm=({:.6},{:.6})",
            point.label, point.norm[0], point.norm[1]
        ),
    }
}

/// Runs the demo: the two references, the 13 masked legs with their own mask
/// planes and self-checks, and the comparison strips.
///
/// # Errors
///
/// Decode, rasterize, chain-commit, render, PNG-write, read-back, evidence,
/// or self-check failures.
#[expect(clippy::too_many_lines)]
// One linear evidence sequence: the order of renders, checks and strips is
// the contract, so splitting it would scatter that order across helpers.
pub fn run(req: &MaskRequest) -> Result<MaskReport, Error> {
    std::fs::create_dir_all(&req.out_dir)
        .map_err(|err| Error(format!("mask-demo: cannot create out dir: {err}")))?;
    if let Some(dir) = &req.evidence_dir {
        std::fs::create_dir_all(dir)
            .map_err(|err| Error(format!("mask-demo: cannot create evidence dir: {err}")))?;
    }
    let decoded = lightamer_decode::decode_file(&req.input)
        .map_err(|err| Error(format!("mask-demo: decode failed: {err}")))?;
    let facts = Facts {
        width: decoded.meta.width,
        height: decoded.meta.height,
        uncropped_width: decoded.meta.uncropped_width,
        uncropped_height: decoded.meta.uncropped_height,
        crop_left: i32::try_from(decoded.meta.crop.left)
            .map_err(|_| Error("mask-demo: crop left overflows".to_owned()))?,
        crop_top: i32::try_from(decoded.meta.crop.top)
            .map_err(|_| Error("mask-demo: crop top overflows".to_owned()))?,
    };
    drop(decoded);
    println!(
        "mask-demo: decoded {}x{} uncropped {}x{} crop left={} top={}",
        facts.width,
        facts.height,
        facts.uncropped_width,
        facts.uncropped_height,
        facts.crop_left,
        facts.crop_top
    );
    let roi = RoiGeometry {
        x: 0,
        y: 0,
        width: i32::try_from(facts.width)
            .map_err(|_| Error("mask-demo: width overflows".to_owned()))?,
        height: i32::try_from(facts.height)
            .map_err(|_| Error("mask-demo: height overflows".to_owned()))?,
        scale: 1.0,
        image_width: facts.uncropped_width,
        image_height: facts.uncropped_height,
    };
    let crop = CropSpace::new(facts.crop_left, facts.crop_top);
    let space: &dyn lightamer_blend::MaskSpace = &crop;
    let mut report = MaskReport {
        frames: Vec::with_capacity(15),
        masks: Vec::with_capacity(13),
        compares: Vec::new(),
        files: Vec::with_capacity(28),
    };

    // The two references every check reads: the module-less frame and the
    // unblended exposure.
    let original_path = render_probe(req, "mask_original.png", None, Vec::new(), None)?;
    let original = read_frame(&original_path)?;
    let baseline = luminance8(&original);
    print_frame("mask_original", &original, &baseline);
    report
        .frames
        .push(("mask_original".to_owned(), original.width, original.height));
    report.files.push(original_path);
    let exposure_path = render_probe(
        req,
        "mask_exposure.png",
        Some(1.0),
        vec![(
            "exposure".to_owned(),
            100.0,
            lightamer_blend::BlendMode::Normal2,
        )],
        None,
    )?;
    let exposure = read_frame(&exposure_path)?;
    print_frame("mask_exposure", &exposure, &baseline);
    report
        .frames
        .push(("mask_exposure".to_owned(), exposure.width, exposure.height));
    report.files.push(exposure_path);
    let (cell_w, cell_h, front_cell) = thumbnail_rgb8(
        original.width,
        original.height,
        &original.samples,
        CELL_EDGE,
    );

    let pixels = usize::try_from(facts.width)
        .ok()
        .and_then(|w| {
            usize::try_from(facts.height)
                .ok()
                .and_then(|h| w.checked_mul(h))
        })
        .ok_or_else(|| Error("mask-demo: frame size overflows".to_owned()))?;
    let mut plane = vec![0.0f32; pixels];
    let mut consistent = 0u32;
    for variant in masked_variants() {
        plane.fill(0.0);
        rasterize(&variant.spec, &roi, space, &mut plane).map_err(|err| {
            Error(format!(
                "mask-demo: rasterize {} failed: {err}",
                variant.stem
            ))
        })?;
        let mask_file = format!("{}_mask.png", variant.stem);
        let mask_path = req.out_dir.join(&mask_file);
        let gray: Vec<u8> = plane.iter().map(|&m| quant8(m)).collect();
        write_gray8_png(&mask_path, facts.width, facts.height, &gray)?;
        report.masks.push((mask_file, facts.width, facts.height));
        report.files.push(mask_path);

        let frame_file = format!("{}.png", variant.stem);
        let frame_path = render_probe(
            req,
            &frame_file,
            Some(1.0),
            vec![(
                "exposure".to_owned(),
                100.0,
                lightamer_blend::BlendMode::Normal2,
            )],
            Some(variant.spec.clone()),
        )?;
        let frame = read_frame(&frame_path)?;
        if frame.width != facts.width || frame.height != facts.height {
            return Err(Error(format!(
                "mask-demo: {} is {}x{}, decoded frame is {}x{}",
                variant.stem, frame.width, frame.height, facts.width, facts.height
            )));
        }
        print_frame(variant.stem, &frame, &baseline);
        report
            .frames
            .push((variant.stem.to_owned(), frame.width, frame.height));
        report.files.push(frame_path);

        for point in variant.points {
            print_point(variant.stem, point, &facts, &plane);
        }
        let ones = count_exact(&plane, 1.0);
        let zeros = count_exact(&plane, 0.0);
        println!("mask-demo: mask {} ones={ones} zeros={zeros}", variant.stem);

        let check = check_consistency(&original, &exposure, &frame, &plane)?;
        println!(
            "mask-demo: consistent {} full={} clear={} partial={} skipped={} max_excess={}",
            variant.stem, check.full, check.clear, check.partial, check.skipped, check.max_excess
        );
        consistent += 1;

        if let Some(dir) = &req.evidence_dir {
            let (fw, fh, back_cell) =
                thumbnail_rgb8(frame.width, frame.height, &frame.samples, CELL_EDGE);
            let (mw, mh, mask_cell) = thumbnail_gray8(facts.width, facts.height, &plane, CELL_EDGE);
            if (fw, fh) != (cell_w, cell_h) || (mw, mh) != (cell_w, cell_h) {
                return Err(Error("mask-demo: strip cells disagree".to_owned()));
            }
            let strip = compose_strip(cell_w, cell_h, &front_cell, &back_cell, &mask_cell)?;
            let compare_path = dir.join(variant.compare);
            write_rgb8_png(&compare_path, cell_w * 3, cell_h, &strip)?;
            report.compares.push(compare_path.clone());
            report.files.push(compare_path);
        }
    }
    println!("mask-demo: all {consistent} masked frames consistent");
    Ok(report)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{MaskCheck, check_consistency, compose_strip, quant8};
    use crate::cmp::Image;

    fn rgb16(width: u32, height: u32, samples: Vec<u16>) -> Image {
        Image {
            width,
            height,
            bit_depth: 16,
            channels: 3,
            samples,
        }
    }

    /// Two pixels: O = 100, E = 200 | 300, masks 1 and 0.
    fn pair() -> (Image, Image) {
        let original = rgb16(2, 1, vec![100, 100, 100, 200, 200, 200]);
        let exposure = rgb16(2, 1, vec![200, 200, 200, 300, 300, 300]);
        (original, exposure)
    }

    #[test]
    fn consistent_frames_pass() {
        let (original, exposure) = pair();
        let frame = rgb16(2, 1, vec![200, 200, 200, 200, 200, 200]);
        let check = check_consistency(&original, &exposure, &frame, &[1.0, 0.0]).expect("check");
        assert_eq!(
            check,
            MaskCheck {
                full: 1,
                clear: 1,
                partial: 0,
                skipped: 0,
                max_excess: 0,
            }
        );
    }

    #[test]
    fn flipped_plane_is_caught() {
        let (original, exposure) = pair();
        let frame = rgb16(2, 1, vec![200, 200, 200, 200, 200, 200]);
        assert!(check_consistency(&original, &exposure, &frame, &[0.0, 1.0]).is_err());
    }

    #[test]
    fn broken_full_pixel_is_caught() {
        let (original, exposure) = pair();
        let frame = rgb16(2, 1, vec![200, 200, 201, 200, 200, 200]);
        assert!(check_consistency(&original, &exposure, &frame, &[1.0, 0.0]).is_err());
    }

    #[test]
    fn clipped_pixels_skip_the_between_check_only() {
        // Pixel 0 is clipped in E and partial in the plane: skipped even
        // though F is garbage. Pixel 1 is a normal partial pixel.
        let original = rgb16(2, 1, vec![100, 50, 50, 100, 100, 100]);
        let exposure = rgb16(2, 1, vec![65535, 100, 100, 300, 300, 300]);
        let frame = rgb16(2, 1, vec![0, 0, 0, 200, 200, 200]);
        check_consistency(&original, &exposure, &frame, &[0.5, 0.5])
            .expect("clipped pixel skipped");
        // Heal the clipped pixel into a full one: the same F is now a class-1
        // violation, because the clip skip must not reach that class.
        assert!(check_consistency(&original, &exposure, &frame, &[1.0, 0.5]).is_err());
        // The neighbour is still checked.
        let broken = rgb16(2, 1, vec![0, 0, 0, 400, 400, 400]);
        assert!(check_consistency(&original, &exposure, &broken, &[0.5, 0.5]).is_err());
    }

    #[test]
    fn partial_tolerance_is_eight_units() {
        let original = rgb16(1, 1, vec![0, 0, 0]);
        let exposure = rgb16(1, 1, vec![10, 10, 10]);
        let within = rgb16(1, 1, vec![18, 5, 5]);
        let check =
            check_consistency(&original, &exposure, &within, &[0.5]).expect("8 over passes");
        assert_eq!(check.max_excess, 8);
        let beyond = rgb16(1, 1, vec![19, 5, 5]);
        assert!(check_consistency(&original, &exposure, &beyond, &[0.5]).is_err());
    }

    #[test]
    fn ignored_mask_is_caught() {
        // A 0.5 mask on a wide pair must move the frame off both references;
        // an ignored mask (F == E) or an inverted one pinned to a reference
        // is the defect this probe exists for.
        let original = rgb16(1, 1, vec![100, 100, 100]);
        let exposure = rgb16(1, 1, vec![300, 300, 300]);
        let mixed = rgb16(1, 1, vec![200, 200, 200]);
        check_consistency(&original, &exposure, &mixed, &[0.5]).expect("true mixture passes");
        let ignored = rgb16(1, 1, vec![300, 300, 300]);
        assert!(check_consistency(&original, &exposure, &ignored, &[0.5]).is_err());
        let pinned = rgb16(1, 1, vec![100, 100, 100]);
        assert!(check_consistency(&original, &exposure, &pinned, &[0.5]).is_err());
    }

    #[test]
    fn strip_is_three_cells_in_order() {
        let front = vec![10, 0, 0];
        let back = vec![0, 20, 0];
        let mask = vec![0, 0, 30];
        let strip = compose_strip(1, 1, &front, &back, &mask).expect("strip");
        assert_eq!(strip, vec![10, 0, 0, 0, 20, 0, 0, 0, 30]);
        assert_eq!(strip.len(), 9);
    }

    #[test]
    fn mask_quantizes_to_gray() {
        assert_eq!(quant8(0.0), 0);
        assert_eq!(quant8(1.0), 255);
        assert_eq!(quant8(0.6), 153);
    }
}
