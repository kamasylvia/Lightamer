// SPDX-License-Identifier: GPL-3.0-or-later
//! Path masks: the free-form Bézier outline, its feathered border, and the
//! ROI rasterizer.
//!
//! Upstream counterpart: `_path_get_pts_border` (`src/develop/masks/path.c:1436`)
//! and every helper it calls, including the self-intersection bitmap scan, plus
//! `_path_get_mask_roi` (`:5467`) with `_path_bounding_box_raw` (`:4881`),
//! `_path_crop_to_roi` (`:5271`) and `_path_falloff_roi` (`:5430`). The
//! transcription is line-by-line: the point order, the matrix of per-segment
//! data (`corner`, outgoing/incoming control, signed radius, smoothed unit
//! tangent), the recursive subdivision, the gap arcs, the head bookkeeping and
//! the skip zones are upstream's; so are the four crop passes, the edge-flag
//! polygon fill and the asymmetric falloff rounding.
//!
//! The gate is `crates/lightamer-pipeline/tests/path_oracle.rs`, which compares
//! the geometry and every rasterized buffer bit for bit against the verbatim
//! fragments (`crates/lightamer-oracle/`). Product wiring is in place: the
//! `MaskSpec` rasterizer in `mask.rs` reaches [`path_mask_roi`] through
//! `Shape::Path`, and the spec-level gate is
//! `crates/lightamer-pipeline/tests/mask_oracle.rs`.
//!
//! Not transcribed here:
//!
//! - the `source` branch (`source = TRUE`, clone/heal): the rendering chain
//!   always passes `FALSE`, so `dx`/`dy` stay zero and no extra transform runs.
//!
//! Shapes are stored in input-image normalized coordinates and scaled by the
//! uncropped pipe input, exactly like the other drawn shapes; `MaskSpace`
//! applies the loader crop to both output arrays at the end (`BACK_INCL`).

// The upstream array walk is index-based by construction (head offsets
// `k * 6`, interleaved pairs) and its casts are C's truncations; rewriting
// either would break the line-by-line correspondence, so this module keeps
// both and opts out of the crate-level denies for them. The remaining
// expectations are the shapes of upstream's signatures (many scalar
// arguments) and its deliberate exact float comparisons.
#![expect(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::float_cmp,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::manual_clamp,
    clippy::manual_midpoint,
    clippy::chunks_exact_to_as_chunks
)]

use serde::{Deserialize, Serialize};

use crate::BlendError;
use crate::mask::{MaskExtent, MaskSpace, RoiGeometry};

/// `DT_INVALID_COORDINATE` (`masks.h:670`): the sentinel for an unset sample.
pub const INVALID_COORDINATE: f32 = -f32::MAX;

/// One path node (`dt_masks_point_path_t`, `masks.h:266-274`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathNode {
    /// Node position `[x, y]`, fractions of the image width/height.
    pub corner: [f32; 2],
    /// Incoming Bézier control point.
    pub ctrl1: [f32; 2],
    /// Outgoing Bézier control point.
    pub ctrl2: [f32; 2],
    /// Feather radii `[incoming, outgoing]`, fractions of the smaller side.
    pub border: [f32; 2],
    /// `dt_masks_points_states_t` value; the renderer never reads it.
    pub state: u32,
}

/// The two interleaved arrays `_path_get_pts_border` produces.
///
/// Layout is upstream's: the first `3 * node_count` points are the control
/// head (per node `ctrl1 / corner / ctrl2` in `points`; six floats per node in
/// `border`, partly rewritten while the segments are drawn), then the sampled
/// outline.
#[derive(Clone, Debug, PartialEq)]
pub struct PathGeometry {
    /// Path samples, interleaved x,y.
    pub points: Vec<f32>,
    /// Border samples, interleaved x,y; `None` when the caller did not ask
    /// for the border (`border == NULL` upstream).
    pub border: Option<Vec<f32>>,
}

/// Upstream `dt_masks_dynbuf_t` over a `Vec`: values only, no growth policy.
struct DynBuf {
    buf: Vec<f32>,
}

impl DynBuf {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }

    fn position(&self) -> usize {
        self.buf.len()
    }

    fn add_2(&mut self, a: f32, b: f32) {
        self.buf.push(a);
        self.buf.push(b);
    }

    /// `dt_masks_dynbuf_reserve_n`: marks `n` slots in use and hands them to
    /// the caller. Upstream leaves them uninitialized; every caller here
    /// overwrites all of them, so zeroing changes no observable value.
    fn reserve_n(&mut self, n: usize) -> &mut [f32] {
        let start = self.buf.len();
        self.buf.resize(start + n, 0.0);
        &mut self.buf[start..]
    }

    fn add_zeros(&mut self, n: usize) {
        self.buf.resize(self.buf.len() + n, 0.0);
    }

    /// `dt_masks_dynbuf_get`: negative offset from the end. Upstream asserts
    /// `offset < 0` and `pos + offset >= 0`; the index conversion keeps that
    /// precondition (a violated one panics in every profile, not only debug
    /// builds).
    fn get(&self, offset: i32) -> f32 {
        self.buf[(self.buf.len() as i64 + i64::from(offset)) as usize]
    }

    fn set(&mut self, offset: i32, value: f32) {
        let index = (self.buf.len() as i64 + i64::from(offset)) as usize;
        self.buf[index] = value;
    }

    fn reset(&mut self) {
        self.buf.clear();
    }
}

/// Upstream `dt_masks_intbuf_t`: the fill-arc index pairs lane B14-1b′-2 reads.
struct IntBuf {
    buf: Vec<i32>,
}

impl IntBuf {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }

    fn add_2(&mut self, a: i32, b: i32) {
        self.buf.push(a);
        self.buf.push(b);
    }
}

/// C `MIN` (glib): a NaN operand passes through.
#[inline]
fn min_c(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// C `MAX` (glib): a NaN operand passes through.
#[inline]
fn max_c(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `_path_get_XY` (`path.c:115`): one cubic Bézier sample.
fn path_get_xy(
    p0x: f32,
    p0y: f32,
    p1x: f32,
    p1y: f32,
    p2x: f32,
    p2y: f32,
    p3x: f32,
    p3y: f32,
    t: f32,
    x: &mut f32,
    y: &mut f32,
) {
    let ti = 1.0 - t;
    let a = ti * ti * ti;
    let b = 3.0 * t * ti * ti;
    let c = 3.0 * t * t * ti;
    let d = t * t * t;
    *x = p0x * a + p1x * b + p2x * c + p3x * d;
    *y = p0y * a + p1y * b + p2y * c + p3y * d;
}

/// `dt_fast_hypotf` (`common/math.h:432-438`).
#[inline]
fn fast_hypot(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// `_path_border_get_XY` (`path.c:158`): the path sample plus the border
/// sample `rad` away along the segment normal.
// Upstream takes four out-pointers; splitting them into arrays would hide the
// call-order correspondence the transcription relies on.
fn path_border_get_xy(
    seg_start: &[f32; 7],
    seg_end: &[f32; 7],
    t: f32,
    rad: f32,
    xc: &mut f32,
    yc: &mut f32,
    xb: &mut f32,
    yb: &mut f32,
) {
    let p0x = seg_start[0];
    let p0y = seg_start[1];
    let p1x = seg_start[2];
    let p1y = seg_start[3];
    let p2x = seg_end[2];
    let p2y = seg_end[3];
    let p3x = seg_end[0];
    let p3y = seg_end[1];

    path_get_xy(p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, t, xc, yc);

    let dx: f64;
    let dy: f64;
    let have_smoothed =
        (seg_start[5] != 0.0 || seg_start[6] != 0.0) && (seg_end[5] != 0.0 || seg_end[6] != 0.0);
    if have_smoothed {
        // Spherical interpolation between the per-corner smoothed tangents.
        let ax = f64::from(seg_start[5]);
        let ay = f64::from(seg_start[6]);
        let bx = f64::from(seg_end[5]);
        let by = f64::from(seg_end[6]);
        let mut dot = ax * bx + ay * by;
        if dot > 1.0 {
            dot = 1.0;
        } else if dot < -1.0 {
            dot = -1.0;
        }
        let theta = dot.acos();
        let sin_theta = theta.sin();
        if sin_theta < 1e-6 {
            let ti = 1.0 - f64::from(t);
            dx = ti * ax + f64::from(t) * bx;
            dy = ti * ay + f64::from(t) * by;
        } else {
            let wa = ((1.0 - f64::from(t)) * theta).sin() / sin_theta;
            let wb = (f64::from(t) * theta).sin() / sin_theta;
            dx = wa * ax + wb * bx;
            dy = wa * ay + wb * by;
        }
    } else if p0x == p1x && p0y == p1y && p1x == p2x && p1y == p2y && p2x == p3x && p2y == p3y {
        // Zero-length segment (two sharp nodes on one spot): no direction.
        dx = 0.0;
        dy = 0.0;
    } else {
        // Derivative in double precision; sharp corners lose too much in f32.
        let ti = 1.0 - f64::from(t);
        let t_t = f64::from(t) * f64::from(t);
        let ti_ti = ti * ti;
        let t_ti = f64::from(t) * ti;

        let a = 3.0 * ti_ti;
        let b = 3.0 * (ti_ti - 2.0 * t_ti);
        let c = 3.0 * (2.0 * t_ti - t_t);
        let d = 3.0 * t_t;

        let mut dx_mut =
            -f64::from(p0x) * a + f64::from(p1x) * b + f64::from(p2x) * c + f64::from(p3x) * d;
        let mut dy_mut =
            -f64::from(p0y) * a + f64::from(p1y) * b + f64::from(p2y) * c + f64::from(p3y) * d;

        if dx_mut == 0.0 && dy_mut == 0.0 {
            // Control point on its corner (common in traced paths): sample
            // the curve instead.
            let dt = 0.1f64;
            let mut xc2 = 0.0f32;
            let mut yc2 = 0.0f32;
            if f64::from(t) + dt <= 1.0 {
                path_get_xy(
                    p0x,
                    p0y,
                    p1x,
                    p1y,
                    p2x,
                    p2y,
                    p3x,
                    p3y,
                    t + dt as f32,
                    &mut xc2,
                    &mut yc2,
                );
                dx_mut = f64::from(xc2) - f64::from(*xc);
                dy_mut = f64::from(yc2) - f64::from(*yc);
            } else {
                path_get_xy(
                    p0x,
                    p0y,
                    p1x,
                    p1y,
                    p2x,
                    p2y,
                    p3x,
                    p3y,
                    t - dt as f32,
                    &mut xc2,
                    &mut yc2,
                );
                dx_mut = f64::from(*xc) - f64::from(xc2);
                dy_mut = f64::from(*yc) - f64::from(yc2);
            }
        }
        dx = dx_mut;
        dy = dy_mut;
    }

    if dx == 0.0 && dy == 0.0 {
        *xb = INVALID_COORDINATE;
        *yb = INVALID_COORDINATE;
        return;
    }
    let l = 1.0 / (dx * dx + dy * dy).sqrt();
    *xb = (f64::from(*xc) + f64::from(rad) * dy * l) as f32;
    *yb = (f64::from(*yc) - f64::from(rad) * dx * l) as f32;
}

/// `angle_2d` (`path.c:268`).
#[inline]
fn angle_2d(x1: f32, y1: f32, x_ref: f32, y_ref: f32) -> f32 {
    (y1 - y_ref).atan2(x1 - x_ref)
}

/// `_smoothstep` (`path.c:823`).
///
/// Upstream's `3.0` and `2.0` are double literals, so `(3.0 - 2.0 * t)` is
/// computed in `f64` and the last multiply and add are promoted too; only the
/// return converts back to `f32`. With a per-node feather the two radii
/// differ and a all-`f32` form drifts by one ulp.
#[inline]
fn smoothstep(p1: f32, p2: f32, t: f32) -> f32 {
    (f64::from(p1) + f64::from((p2 - p1) * t * t) * (3.0 - 2.0 * f64::from(t))) as f32
}

/// `_path_points_recurs` (`path.c:831`): subdivide until consecutive samples
/// land within one pixel (and, with a border, their feather samples too).
fn path_points_recurs(
    p1: &[f32; 7],
    p2: &[f32; 7],
    tmin: f64,
    tmax: f64,
    path_min: &mut [f32; 2],
    path_max: &mut [f32; 2],
    border_min: &mut [f32; 2],
    border_max: &mut [f32; 2],
    rpath: &mut [f32; 2],
    rborder: &mut [f32; 2],
    dpoints: &mut DynBuf,
    dborder: &mut DynBuf,
    withborder: bool,
) {
    if path_min[0] == INVALID_COORDINATE {
        let mut xc = 0.0f32;
        let mut yc = 0.0f32;
        let mut xb = 0.0f32;
        let mut yb = 0.0f32;
        path_border_get_xy(
            p1,
            p2,
            tmin as f32,
            smoothstep(p1[4], p2[4], tmin as f32),
            &mut xc,
            &mut yc,
            &mut xb,
            &mut yb,
        );
        path_min[0] = xc;
        path_min[1] = yc;
        border_min[0] = xb;
        border_min[1] = yb;
    }
    if path_max[0] == INVALID_COORDINATE {
        let mut xc = 0.0f32;
        let mut yc = 0.0f32;
        let mut xb = 0.0f32;
        let mut yb = 0.0f32;
        path_border_get_xy(
            p1,
            p2,
            tmax as f32,
            smoothstep(p1[4], p2[4], tmax as f32),
            &mut xc,
            &mut yc,
            &mut xb,
            &mut yb,
        );
        path_max[0] = xc;
        path_max[1] = yc;
        border_max[0] = xb;
        border_max[1] = yb;
    }
    let near = tmax - tmin < 0.0001
        || ((path_min[0] as i32) - (path_max[0] as i32) < 1
            && (path_min[0] as i32) - (path_max[0] as i32) > -1
            && (path_min[1] as i32) - (path_max[1] as i32) < 1
            && (path_min[1] as i32) - (path_max[1] as i32) > -1
            && (!withborder
                || ((border_min[0] as i32) - (border_max[0] as i32) < 1
                    && (border_min[0] as i32) - (border_max[0] as i32) > -1
                    && (border_min[1] as i32) - (border_max[1] as i32) < 1
                    && (border_min[1] as i32) - (border_max[1] as i32) > -1)));
    if near {
        dpoints.add_2(path_max[0], path_max[1]);
        rpath[0] = path_max[0];
        rpath[1] = path_max[1];

        if withborder {
            dborder.add_2(border_max[0], border_max[1]);
            rborder[0] = border_max[0];
            rborder[1] = border_max[1];
        }
        return;
    }

    let tx = (tmin + tmax) / 2.0;
    let mut c = [INVALID_COORDINATE; 2];
    let mut b = [INVALID_COORDINATE; 2];
    let mut rc = [0.0f32; 2];
    let mut rb = [0.0f32; 2];
    path_points_recurs(
        p1, p2, tmin, tx, path_min, &mut c, border_min, &mut b, &mut rc, &mut rb, dpoints, dborder,
        withborder,
    );
    path_points_recurs(
        p1, p2, tx, tmax, &mut rc, path_max, &mut rb, border_max, rpath, rborder, dpoints, dborder,
        withborder,
    );
}

/// `_path_fill_gaps` (`path.c:657`): rasterize the straight line between two
/// border samples as a 4-connected run of pixel centers.
///
/// The numerator is an `int` product converted once to `f32` (upstream's
/// `(j - lastx) * (y - lasty) / (float)(x - lastx) + lasty`): it can exceed
/// 2^24 on real frames, so multiplying two `f32`s there would diverge.
fn path_fill_gaps(lastx: i32, lasty: i32, x: i32, y: i32, points: &mut DynBuf) -> i32 {
    points.reset();
    points.add_2(x as f32, y as f32);

    if x - lastx > 1 {
        let mut j = x - 1;
        while j > lastx {
            let yyy =
                (((j - lastx) * (y - lasty)) as f32 / (x - lastx) as f32 + lasty as f32) as i32;
            let lasty2 = points.get(-1) as i32;
            if lasty2 - yyy > 1 {
                let mut jj = lasty2 + 1;
                while jj < yyy {
                    points.add_2(j as f32, jj as f32);
                    jj += 1;
                }
            } else if lasty2 - yyy < -1 {
                let mut jj = lasty2 - 1;
                while jj > yyy {
                    points.add_2(j as f32, jj as f32);
                    jj -= 1;
                }
            }
            points.add_2(j as f32, yyy as f32);
            j -= 1;
        }
    } else if x - lastx < -1 {
        let mut j = x + 1;
        while j < lastx {
            let yyy =
                (((j - lastx) * (y - lasty)) as f32 / (x - lastx) as f32 + lasty as f32) as i32;
            let lasty2 = points.get(-1) as i32;
            if lasty2 - yyy > 1 {
                let mut jj = lasty2 + 1;
                while jj < yyy {
                    points.add_2(j as f32, jj as f32);
                    jj += 1;
                }
            } else if lasty2 - yyy < -1 {
                let mut jj = lasty2 - 1;
                while jj > yyy {
                    points.add_2(j as f32, jj as f32);
                    jj -= 1;
                }
            }
            points.add_2(j as f32, yyy as f32);
            j += 1;
        }
    }
    1
}

/// Sine and cosine of one `f32` angle from the system libm, in one call.
///
/// The reference TU computes `cmax + rr * cosf(aa)` and `cmax + rr * sinf(aa)`
/// next to each other; clang contracts the pair into Apple's
/// `__sincosf_stret`, and that function rounds some angles one ulp away from
/// separate `sinf`/`cosf`. The arc geometry is gated bit-exactly, so call the
/// paired function the reference is compiled to.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[expect(unsafe_code)] // one extern declaration, SAFETY note at the call
pub(crate) fn sincos_f32(x: f32) -> (f32, f32) {
    #[repr(C)]
    struct Float2 {
        sin: f32,
        cos: f32,
    }
    unsafe extern "C" {
        fn __sincosf_stret(x: f32) -> Float2;
    }
    // SAFETY: pure libm function over one `f32`; returns two floats by value.
    let pair = unsafe { __sincosf_stret(x) };
    (pair.sin, pair.cos)
}

/// Other hosts have no `__sincosf_stret`, and clang does not contract the
/// pair there either.
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub(crate) fn sincos_f32(x: f32) -> (f32, f32) {
    (x.sin(), x.cos())
}

/// `_path_points_fill_border_gaps` (`path.c:733`): close a gap between two
/// border runs with an arc around the corner center.
///
/// Upstream's `dborder == NULL` arm is unreachable from `_path_get_pts_border`
/// (the call is gated on the border being requested), so the border buffer is
/// mandatory here.
// Same argument shape as upstream: three sample pairs plus three buffers.
fn path_points_fill_border_gaps(
    cmax: [f32; 2],
    bmin: [f32; 2],
    bmax: [f32; 2],
    dpoints: &mut DynBuf,
    dborder: &mut DynBuf,
    fill_seg_indexes: &mut IntBuf,
    clockwise: bool,
    dense: bool,
) {
    // Degenerate geometry leaves a sample unset; an arc through it would
    // overflow the reserve count upstream. Bail out before any arithmetic.
    if bmin[0] == INVALID_COORDINATE
        || bmax[0] == INVALID_COORDINATE
        || cmax[0] == INVALID_COORDINATE
    {
        return;
    }

    let mut a1 = f64::from(angle_2d(bmin[0], bmin[1], cmax[0], cmax[1]));
    let mut a2 = f64::from(angle_2d(bmax[0], bmax[1], cmax[0], cmax[1]));

    if a1 == a2 {
        return;
    }

    if dense {
        // Sweep the shorter way and skip sub-6-degree arcs: avoids phantom
        // 2*pi wraps at corners where local geometry disagrees with the
        // winding.
        if a2 - a1 > std::f64::consts::PI {
            a1 += 2.0 * std::f64::consts::PI;
        } else if a1 - a2 > std::f64::consts::PI {
            a2 += 2.0 * std::f64::consts::PI;
        }
        if (a2 - a1).abs() < 0.1 {
            return;
        }
    } else {
        if a2 < a1 && clockwise {
            a2 += 2.0 * std::f64::consts::PI;
        }
        if a2 > a1 && !clockwise {
            a1 += 2.0 * std::f64::consts::PI;
        }
    }

    let r1 = fast_hypot(bmin[1] - cmax[1], bmin[0] - cmax[0]);
    let r2 = fast_hypot(bmax[1] - cmax[1], bmax[0] - cmax[0]);

    let radius = r1.max(r2);
    if !radius.is_finite() {
        return;
    }
    let arc_len = (if a2 > a1 { a2 - a1 } else { a1 - a2 }) * f64::from(radius);
    if arc_len < 2.0 || arc_len > f64::from(i32::MAX / 4) {
        return;
    }
    let l = arc_len as i32;

    let incra = ((a2 - a1) / f64::from(l)) as f32;
    let incrr = (r2 - r1) / l as f32;
    let mut rr = r1 + incrr;
    let mut aa = (a1 + f64::from(incra)) as f32;

    let start_pt_index = (dpoints.position() / 2) as i32;
    fill_seg_indexes.add_2(start_pt_index, start_pt_index + 2 * (l - 1));

    let count = 2 * (l - 1);
    if count > 0 {
        let dpoints_ptr = dpoints.reserve_n(count as usize);
        let dborder_ptr = dborder.reserve_n(count as usize);
        let mut i = 1;
        while i < l {
            let o = 2 * (i - 1) as usize;
            dpoints_ptr[o] = cmax[0];
            dpoints_ptr[o + 1] = cmax[1];
            let (sin_aa, cos_aa) = sincos_f32(aa);
            dborder_ptr[o] = cmax[0] + rr * cos_aa;
            dborder_ptr[o + 1] = cmax[1] + rr * sin_aa;
            rr += incrr;
            aa += incra;
            i += 1;
        }
    }
}

/// `_path_is_clockwise` (`path.c:633`); `TRUE` (the upstream dummy answer)
/// below three nodes.
fn path_is_clockwise(nodes: &[PathNode]) -> bool {
    if nodes.len() >= 3 {
        let mut sum = 0.0f32;
        for i in 0..nodes.len() {
            let point1 = &nodes[i];
            let point2 = &nodes[(i + 1) % nodes.len()];
            sum += (point2.corner[0] - point1.corner[0]) * (point2.corner[1] + point1.corner[1]);
        }
        return sum < 0.0;
    }
    true
}

/// `_nb_wctrl_points` (`path.c:1129`).
#[inline]
fn nb_wctrl_points(nb_point: usize) -> usize {
    nb_point * 3
}

/// `_border_index_order` (`path.c:915`).
#[inline]
fn border_index_order(index: i32, wrap_index: i32, offset: i32) -> i32 {
    if index >= wrap_index {
        index
    } else {
        index + offset
    }
}

/// `_dist_squared_2d` (`path.c:899`).
#[inline]
fn dist_squared_2d(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2)
}

/// `_border_index_wrap_around` (`path.c:907`).
///
/// C's `%` truncates toward zero, so `idx == min - 1` comes back as `min - 1`,
/// not `max - 1`: only `idx + 1` wraps. `find_closer_point` therefore reads
/// the control head for the point before the first border sample, exactly as
/// upstream does. Do not "fix" this to `rem_euclid`.
#[inline]
fn border_index_wrap_around(min: i32, max: i32, idx: i32) -> i32 {
    ((idx - min) % (max - min)) + min
}

/// `_find_closer_point` (`path.c:936`): the neighbor of `idx_optimize` that
/// sits closer to `idx_fixed`, or `idx_optimize` itself (strict `<`).
///
/// The initial distance uses `(idx_fixed, idx_optimize)`; the two neighbor
/// distances use `(neighbor, idx_fixed)`, upstream's argument order.
fn find_closer_point(
    border: &[f32],
    border_first: i32,
    border_last: i32,
    idx_fixed: i32,
    idx_optimize: i32,
) -> i32 {
    let mut min_dist = dist_squared_2d(
        border[idx_fixed as usize * 2],
        border[idx_fixed as usize * 2 + 1],
        border[idx_optimize as usize * 2],
        border[idx_optimize as usize * 2 + 1],
    );
    let mut min_idx = idx_optimize;

    let neighbors = [
        border_index_wrap_around(border_first, border_last, idx_optimize - 1),
        border_index_wrap_around(border_first, border_last, idx_optimize + 1),
    ];

    for &neighbor in &neighbors {
        let dist = dist_squared_2d(
            border[neighbor as usize * 2],
            border[neighbor as usize * 2 + 1],
            border[idx_fixed as usize * 2],
            border[idx_fixed as usize * 2 + 1],
        );
        if dist < min_dist {
            min_dist = dist;
            min_idx = neighbor;
        }
    }

    min_idx
}

/// `_optimize_intersection_points` (`path.c:983`): pull both ends of a cut
/// toward each other, one border sample at a time, without crossing
/// `border_wrap` or the caller's ordered bounds.
// The four bounds are upstream's arguments; folding them into a struct would
// hide which one feeds which call.
fn optimize_intersection_points(
    border: &[f32],
    border_first: i32,
    border_wrap: i32,
    border_last: i32,
    idx1: &mut i32,
    idx2: &mut i32,
    idx1_min_ord: i32,
    idx1_max_ord: i32,
    idx2_min_ord: i32,
    idx2_max_ord: i32,
) {
    const MAX_ITER: i32 = 20;
    let mut iter = 0;

    let nb_border_p = border_last - border_first;

    let idx1_ord = border_index_order(*idx1, border_wrap, nb_border_p);
    let idx2_ord = border_index_order(*idx2, border_wrap, nb_border_p);

    // Do not optimize segments that are very short.
    if idx1_ord + 2 * (MAX_ITER + 1) > idx2_ord {
        return;
    }

    while iter < MAX_ITER {
        let mut new_idx1 = find_closer_point(border, border_first, border_last, *idx2, *idx1);

        if (*idx1 >= border_wrap) != (new_idx1 >= border_wrap) {
            new_idx1 = *idx1; // revert, don't move a point across border_wrap
        }

        let new_idx1_ord = border_index_order(new_idx1, border_wrap, nb_border_p);
        if new_idx1_ord < idx1_min_ord || new_idx1_ord > idx1_max_ord {
            new_idx1 = *idx1; // revert, don't move a point out of bounds
        }

        let idx1_updated = if new_idx1 == *idx1 {
            false
        } else {
            *idx1 = new_idx1;
            true
        };

        let mut new_idx2 = find_closer_point(border, border_first, border_last, *idx1, *idx2);

        if (*idx2 >= border_wrap) != (new_idx2 >= border_wrap) {
            new_idx2 = *idx2; // revert, don't move a point across border_wrap
        }

        let new_idx2_ord = border_index_order(new_idx2, border_wrap, nb_border_p);
        if new_idx2_ord < idx2_min_ord || new_idx2_ord > idx2_max_ord {
            new_idx2 = *idx2; // revert, don't move a point out of bounds
        }

        if new_idx2 != *idx2 {
            *idx2 = new_idx2;
        } else if !idx1_updated {
            // Optimization tried both sides and did not find an improvement.
            break;
        }

        iter += 1;
    }
}

/// `_check_cutable` (`path.c:1085`): may this border segment be cut out?
///
/// The fill-arc table stores positions in the path-points (`dpoints`) domain
/// while `seg_start` / `seg_end` and the extrema are border-domain and already
/// ordered. Upstream compares the two as is; transcribed unchanged, do not
/// "fix" the domains.
fn check_cutable(
    seg_start: i32,
    seg_end: i32,
    extrema_ord: &[i32; 4],
    gap_fill_segments: &IntBuf,
) -> bool {
    const FILL_POINT_CUT_RATIO: f32 = 0.5;
    let seg_len = (seg_end - seg_start) as f32;
    let mut fill_len = 0.0f32;

    let mut i = 0;
    while i < gap_fill_segments.buf.len() {
        let fill_start = gap_fill_segments.buf[i];
        let fill_end = gap_fill_segments.buf[i + 1];

        if fill_end >= seg_start && fill_start <= seg_end {
            fill_len += (i32::min(seg_end, fill_end) - i32::max(seg_start, fill_start)) as f32;
        }
        i += 2;
    }
    if fill_len / seg_len > FILL_POINT_CUT_RATIO {
        return true;
    }

    // Not mostly fill points, but still cuttable if it holds no extremum.
    for &extremum in extrema_ord {
        if seg_start < extremum && extremum < seg_end {
            return false;
        }
    }

    true
}

/// `_path_find_self_intersection` (`path.c:1145`): refill the invalid border
/// samples in place, then scan the border's pixel bitmap for revisited pixels.
///
/// Returns the intersections as interleaved `(start, end)` sample indexes, the
/// content of upstream's `inter` dynbuf: empty when there is none, and also
/// empty when a filled point leaves the shape's bounding box (upstream returns
/// 0 there too, discarding the intersections found so far; the in-place refill
/// has already happened and stays).
///
/// The pairs ride in `f32` like upstream's dynbuf; both indexes stay below
/// 2^24 for any real frame, where `i32` and `f32` round-trip exactly.
fn path_find_self_intersections(
    border: &mut [f32],
    nb_corners: usize,
    gap_fill_segments: &IntBuf,
) -> Vec<f32> {
    // Everything below is upstream's `int` arithmetic; slices index later.
    let border_len = (border.len() / 2) as i32;
    if nb_corners == 0 || border_len == 0 {
        return Vec::new();
    }

    let border_first = nb_wctrl_points(nb_corners) as i32;
    let nb_border_p = border_len - border_first;

    // An invalid sample takes the place of the one before it, which for the
    // first sample is the last valid one.
    let mut last_valid = border_len - 1;
    while last_valid >= border_first
        && (border[last_valid as usize * 2] == INVALID_COORDINATE
            || border[last_valid as usize * 2 + 1] == INVALID_COORDINATE)
    {
        last_valid -= 1;
    }
    if last_valid < border_first {
        return Vec::new();
    }

    let mut xmin = i32::MAX;
    let mut xmax = i32::MIN;
    let mut ymin = i32::MAX;
    let mut ymax = i32::MIN;
    // Upstream `int posextr[4] = { -1 };`: first slot -1, the rest zero.
    let mut posextr = [-1i32, 0, 0, 0]; // xmin, xmax, ymin, ymax
    for i in border_first..border_len {
        if border[i as usize * 2] == INVALID_COORDINATE
            || border[i as usize * 2 + 1] == INVALID_COORDINATE
        {
            let src = if i > border_first { i - 1 } else { last_valid };
            border[i as usize * 2] = border[src as usize * 2];
            border[i as usize * 2 + 1] = border[src as usize * 2 + 1];
        }
        if (xmin as f32) > border[i as usize * 2] {
            xmin = border[i as usize * 2] as i32;
            posextr[0] = i;
        }
        if (xmax as f32) < border[i as usize * 2] {
            xmax = border[i as usize * 2] as i32;
            posextr[1] = i;
        }
        if (ymin as f32) > border[i as usize * 2 + 1] {
            ymin = border[i as usize * 2 + 1] as i32;
            posextr[2] = i;
        }
        if (ymax as f32) < border[i as usize * 2 + 1] {
            ymax = border[i as usize * 2 + 1] as i32;
            posextr[3] = i;
        }
    }

    // posextr[1] (x max) is the loop start: a point where no self-crossing
    // can be. The ordered index range is [posextr[1], posextr[1] + nb_border_p).
    let posextr_ord: [i32; 4] =
        std::array::from_fn(|i| border_index_order(posextr[i], posextr[1], nb_border_p));
    let border_last_ord = posextr_ord[1] + nb_border_p - 1;

    xmin -= 1;
    ymin -= 1;
    xmax += 1;
    ymax += 1;
    let hb = ymax - ymin;
    let wb = xmax - xmin;

    // C: `const size_t ss = (size_t)hb * wb;` — the cast wraps a negative side
    // to a huge value, and the sign check below returns anyway.
    let ss = (hb as usize).wrapping_mul(wb as usize);
    if ss < 10 || hb < 0 || wb < 0 {
        return Vec::new();
    }
    let mut binter = vec![0i32; ss];

    // Emptied by every `path_fill_gaps` call; the initial capacity upstream
    // passes is irrelevant to the content.
    let mut extra = DynBuf::new();

    let prev = if posextr[1] > border_first {
        posextr[1] - 1
    } else {
        border_len - 1
    };
    let mut lastx = border[prev as usize * 2] as i32;
    let mut lasty = border[prev as usize * 2 + 1] as i32;

    let mut intersections: Vec<f32> = Vec::new();
    let mut inter_count = 0i32;

    for ii in border_first..border_len {
        // Walk from the x-maximum extrema and wrap once at border_len.
        let mut i = ii - border_first + posextr[1];
        if i >= border_len {
            i -= nb_border_p;
        }

        if inter_count >= nb_corners as i32 * 4 {
            break;
        }

        path_fill_gaps(
            lastx,
            lasty,
            border[i as usize * 2] as i32,
            border[i as usize * 2 + 1] as i32,
            &mut extra,
        );

        // `extra` holds every point between the last one and the current one;
        // visit them backwards, register each, and compare with what the
        // bitmap already holds.
        let extra_points = (extra.position() / 2) as i32;
        for j in (0..extra_points).rev() {
            let xx = extra.buf[j as usize * 2] as i32;
            let yy = extra.buf[j as usize * 2 + 1] as i32;

            // The pixel index alone would wrap into another row.
            if xx < xmin || xx >= xmax || yy < ymin || yy >= ymax {
                return Vec::new();
            }
            let pixel = ((yy - ymin) * wb + (xx - xmin)) as usize;
            if xx == lastx && yy == lasty {
                // We have not moved from the last pixel: not a self-crossing.
                binter[pixel] = i;
                continue;
            }
            lastx = xx;
            lasty = yy;

            // Also check two neighbors: the samples skip pixels.
            let mut v = [0i32; 3];
            v[0] = binter[pixel];
            if xx > xmin {
                v[1] = binter[pixel - 1];
            }
            if yy > ymin {
                v[2] = binter[pixel - wb as usize];
            }

            for &vk in &v {
                if vk == i || vk == i - 1 {
                    continue;
                }

                if vk == 0 {
                    // Nothing was registered at this pixel yet.
                    binter[pixel] = i;
                    continue;
                }

                // A border point already registered here: a self-crossing
                // between vk and i.
                let curr_start = vk;
                let curr_end = i;

                let curr_start_ord = border_index_order(curr_start, posextr[1], nb_border_p);
                let curr_end_ord = border_index_order(curr_end, posextr[1], nb_border_p);

                // Upstream asserts both here; its TU is built with NDEBUG and
                // the product keeps no asserts either.

                if !check_cutable(
                    curr_start_ord,
                    curr_end_ord,
                    &posextr_ord,
                    gap_fill_segments,
                ) {
                    continue;
                }

                if inter_count == 0 {
                    // First self-crossing: no overlap to reconcile.
                    let mut opt_start = curr_start;
                    let mut opt_end = curr_end;
                    optimize_intersection_points(
                        border,
                        border_first,
                        posextr[1],
                        border_len,
                        &mut opt_start,
                        &mut opt_end,
                        posextr[1],
                        border_last_ord,
                        posextr[1],
                        curr_end_ord,
                    );
                    intersections.push(opt_start as f32);
                    intersections.push(opt_end as f32);
                    inter_count += 1;
                    continue;
                }

                // Compare against every previously found self-crossing.
                // `prev_end_ord` of the completed walk is recomputed below from
                // the last entry: upstream reads the loop variable after the
                // loop, which Rust's definite-initialization cannot express
                // without an artificial first iteration.
                let mut n = 0;
                while n < inter_count {
                    let prev_start = intersections[n as usize * 2] as i32;
                    let prev_end = intersections[n as usize * 2 + 1] as i32;

                    let prev_start_ord = border_index_order(prev_start, posextr[1], nb_border_p);
                    let prev_end_ord = border_index_order(prev_end, posextr[1], nb_border_p);

                    if prev_start_ord <= curr_start_ord && curr_start_ord <= prev_end_ord {
                        // The new one starts inside a previous one: nothing to
                        // do, its start lies on a segment already cut.
                        break;
                    }
                    if curr_start_ord < prev_start_ord && prev_end_ord < curr_end_ord {
                        // The new one fully contains an old one: drop the old
                        // tail of the list and keep the larger cut.
                        intersections.truncate(n as usize * 2);
                        inter_count = n + 1;

                        let mut opt_start = curr_start;
                        let mut opt_end = curr_end;
                        optimize_intersection_points(
                            border,
                            border_first,
                            posextr[1],
                            border_len,
                            &mut opt_start,
                            &mut opt_end,
                            posextr[1],
                            prev_start_ord,
                            prev_end_ord,
                            curr_end_ord,
                        );
                        intersections.push(opt_start as f32);
                        intersections.push(opt_end as f32);
                        break;
                    }
                    n += 1;
                }

                if n == inter_count {
                    // Walked through: the last entry is the one upstream still
                    // holds in `prev_end_ord`.
                    let prev_end_ord = if inter_count > 0 {
                        let last_end = intersections[(inter_count as usize - 1) * 2 + 1] as i32;
                        border_index_order(last_end, posextr[1], nb_border_p)
                    } else {
                        0 // unreachable: the first intersection took the branch above
                    };

                    if prev_end_ord < curr_start_ord {
                        // A new self-crossing that does not overlap the last one.
                        let mut opt_start = curr_start;
                        let mut opt_end = curr_end;
                        optimize_intersection_points(
                            border,
                            border_first,
                            posextr[1],
                            border_len,
                            &mut opt_start,
                            &mut opt_end,
                            prev_end_ord,
                            border_last_ord,
                            posextr[1],
                            curr_end_ord,
                        );
                        intersections.push(opt_start as f32);
                        intersections.push(opt_end as f32);
                        inter_count += 1;
                    }
                }
            }
        }
    }

    intersections
}

/// `_path_get_pts_border` (`path.c:1436`) with `source = FALSE`: the path and
/// (optionally) its feathered border in pipe input pixels.
#[must_use]
pub fn path_points(
    nodes: &[PathNode],
    image: (u32, u32),
    space: &dyn MaskSpace,
    with_border: bool,
) -> PathGeometry {
    let wd = image.0 as f32;
    let ht = image.1 as f32;
    let nb = nodes.len();

    let mut dpoints = DynBuf::new();
    let mut dborder = DynBuf::new();

    // The source (clone/heal) shift stays zero: `source` is FALSE on every
    // rendering path.
    let dx = 0.0f32;
    let dy = 0.0f32;

    for node in nodes {
        let buf = dpoints.reserve_n(6);
        buf[0] = node.ctrl1[0] * wd - dx;
        buf[1] = node.ctrl1[1] * ht - dy;
        buf[2] = node.corner[0] * wd - dx;
        buf[3] = node.corner[1] * ht - dy;
        buf[4] = node.ctrl2[0] * wd - dx;
        buf[5] = node.ctrl2[1] * ht - dy;
    }
    if with_border {
        dborder.add_zeros(6 * nb);
    }

    // Smoothed unit tangent per corner (chord across +/- N neighbours),
    // consumed by `path_border_get_xy`; decouples the feather from
    // per-node tangent noise on dense (AI-generated) paths. Sparse masks
    // skip it to preserve manual geometry.
    let mut smoothed_tangents: Option<Vec<f32>> = None;
    if nb >= 30 {
        let mut corner_xy = vec![0.0f32; 2 * nb];
        for (i, node) in nodes.iter().enumerate() {
            corner_xy[i * 2] = node.corner[0] * wd - dx;
            corner_xy[i * 2 + 1] = node.corner[1] * ht - dy;
        }
        let n = std::cmp::max(1, nb as i32 / 40);
        let mut tangents = vec![0.0f32; 2 * nb];
        for k in 0..nb {
            let kp = ((k as i32 - n + nb as i32) % nb as i32) as usize;
            let kn = ((k as i32 + n) % nb as i32) as usize;
            let tx = corner_xy[kn * 2] - corner_xy[kp * 2];
            let ty = corner_xy[kn * 2 + 1] - corner_xy[kp * 2 + 1];
            let len = (tx * tx + ty * ty).sqrt();

            // The wide chord is only a valid tangent while it points the way
            // the path locally runs; across a spike or notch narrower than 2N
            // corners it spans the feature instead and its normal lands on
            // the inside of one flank. Fall back to the derivative there.
            let kp1 = ((k as i32 - 1 + nb as i32) % nb as i32) as usize;
            let kn1 = ((k as i32 + 1) % nb as i32) as usize;
            let lx = corner_xy[kn1 * 2] - corner_xy[kp1 * 2];
            let ly = corner_xy[kn1 * 2 + 1] - corner_xy[kp1 * 2 + 1];
            let llen = (lx * lx + ly * ly).sqrt();
            let agrees = len > 0.0 && llen > 0.0 && (tx * lx + ty * ly) / (len * llen) >= 0.5;

            if agrees {
                tangents[k * 2] = tx / len;
                tangents[k * 2 + 1] = ty / len;
            } else {
                tangents[k * 2] = 0.0;
                tangents[k * 2 + 1] = 0.0;
            }
        }
        smoothed_tangents = Some(tangents);
    }

    let mut border_init = vec![0.0f32; 6 * nb];
    let mut gap_fill_segs = IntBuf::new();
    let cw: i32 = if path_is_clockwise(nodes) { 1 } else { -1 };

    for k in 0..nb {
        let pb = if with_border { dborder.position() } else { 0 };
        border_init[k * 6 + 2] = -(pb as f32);
        let k1 = k;
        let k2 = (k + 1) % nb;
        let k3 = (k + 2) % nb;
        let point1 = &nodes[k1];
        let point2 = &nodes[k2];
        let point3 = &nodes[k3];
        let (t1x, t1y) = match &smoothed_tangents {
            Some(t) => (t[k1 * 2], t[k1 * 2 + 1]),
            None => (0.0, 0.0),
        };
        let (t2x, t2y) = match &smoothed_tangents {
            Some(t) => (t[k2 * 2], t[k2 * 2 + 1]),
            None => (0.0, 0.0),
        };
        let (t3x, t3y) = match &smoothed_tangents {
            Some(t) => (t[k3 * 2], t[k3 * 2 + 1]),
            None => (0.0, 0.0),
        };
        let p1 = [
            point1.corner[0] * wd - dx,
            point1.corner[1] * ht - dy,
            point1.ctrl2[0] * wd - dx,
            point1.ctrl2[1] * ht - dy,
            (cw as f32) * point1.border[1] * min_c(wd, ht),
            t1x,
            t1y,
        ];
        let p2 = [
            point2.corner[0] * wd - dx,
            point2.corner[1] * ht - dy,
            point2.ctrl1[0] * wd - dx,
            point2.ctrl1[1] * ht - dy,
            (cw as f32) * point2.border[0] * min_c(wd, ht),
            t2x,
            t2y,
        ];
        let p3 = [
            point2.corner[0] * wd - dx,
            point2.corner[1] * ht - dy,
            point2.ctrl2[0] * wd - dx,
            point2.ctrl2[1] * ht - dy,
            (cw as f32) * point2.border[1] * min_c(wd, ht),
            t2x,
            t2y,
        ];
        let p4 = [
            point3.corner[0] * wd - dx,
            point3.corner[1] * ht - dy,
            point3.ctrl1[0] * wd - dx,
            point3.ctrl1[1] * ht - dy,
            (cw as f32) * point3.border[0] * min_c(wd, ht),
            t3x,
            t3y,
        ];

        let mut rc = [0.0f32; 2];
        let mut rb = [0.0f32; 2];
        let mut bmin = [INVALID_COORDINATE; 2];
        let mut bmax = [INVALID_COORDINATE; 2];
        let mut cmin = [INVALID_COORDINATE; 2];
        let mut cmax = [INVALID_COORDINATE; 2];

        path_points_recurs(
            &p1,
            &p2,
            0.0,
            1.0,
            &mut cmin,
            &mut cmax,
            &mut bmin,
            &mut bmax,
            &mut rc,
            &mut rb,
            &mut dpoints,
            &mut dborder,
            with_border && nb >= 3,
        );

        // Gaps in the border (sharp edges).
        if with_border
            && ((dborder.get(-2) - rb[0]).abs() > 1.0 || (dborder.get(-1) - rb[1]).abs() > 1.0)
        {
            bmin[0] = dborder.get(-2);
            bmin[1] = dborder.get(-1);
        }

        dpoints.add_2(rc[0], rc[1]);

        // Upstream negates a `size_t` here, so the C value wraps to
        // 2^64 - position before the float conversion; keep that bit pattern.
        border_init[k * 6 + 4] = if with_border {
            (0u64.wrapping_sub(dborder.position() as u64)) as f32
        } else {
            0.0
        };

        if with_border {
            if rb[0] == INVALID_COORDINATE {
                if dborder.get(-2) == INVALID_COORDINATE {
                    if dborder.position() >= 6 * nb + 4 {
                        dborder.set(-2, dborder.get(-4));
                        dborder.set(-1, dborder.get(-3));
                    } else {
                        // The node header (not a sample) precedes the first
                        // segment's only sample: use where the next segment's
                        // border starts.
                        let mut c0 = 0.0f32;
                        let mut c1 = 0.0f32;
                        let mut b0 = 0.0f32;
                        let mut b1 = 0.0f32;
                        path_border_get_xy(
                            &p3, &p4, 0.00001f32, p3[4], &mut c0, &mut c1, &mut b0, &mut b1,
                        );
                        dborder.set(-2, b0);
                        dborder.set(-1, b1);
                    }
                }
                rb[0] = dborder.get(-2);
                rb[1] = dborder.get(-1);
            }
            dborder.add_2(rb[0], rb[1]);

            let start = dborder.buf[pb];
            dborder.buf[k * 6] = start;
            border_init[k * 6] = start;
            let start1 = dborder.buf[pb + 1];
            dborder.buf[k * 6 + 1] = start1;
            border_init[k * 6 + 1] = start1;
        }

        // Ensure there is no gap in the border.
        if with_border && nb >= 3 {
            // The next segment's start (t = 0.00001) works around rounding
            // at a sharp control node where the curve's t = 0 is degenerate.
            let mut cx = 0.0f32;
            let mut cy = 0.0f32;
            let mut bx = 0.0f32;
            let mut by = 0.0f32;
            path_border_get_xy(
                &p3, &p4, 0.00001f32, p3[4], &mut cx, &mut cy, &mut bx, &mut by,
            );
            cmin[0] = cx;
            cmin[1] = cy;
            bmax[0] = bx;
            bmax[1] = by;
            if bmax[0] == INVALID_COORDINATE {
                let mut cx2 = 0.0f32;
                let mut cy2 = 0.0f32;
                let mut bx2 = 0.0f32;
                let mut by2 = 0.0f32;
                path_border_get_xy(
                    &p3, &p4, 0.00001f32, p3[4], &mut cx2, &mut cy2, &mut bx2, &mut by2,
                );
                cmin[0] = cx2;
                cmin[1] = cy2;
                bmax[0] = bx2;
                bmax[1] = by2;
            }
            // The last segment closes on the border's first valid sample,
            // which is past the first segment when that one has zero length.
            if bmax[0] == INVALID_COORDINATE && k == nb - 1 {
                let mut i = 6 * nb;
                while i < dborder.position() {
                    if dborder.buf[i] != INVALID_COORDINATE {
                        bmax[0] = dborder.buf[i];
                        bmax[1] = dborder.buf[i + 1];
                        break;
                    }
                    i += 2;
                }
            }
            if bmax[0] - rb[0] > 1.0
                || bmax[0] - rb[0] < -1.0
                || bmax[1] - rb[1] > 1.0
                || bmax[1] - rb[1] < -1.0
            {
                path_points_fill_border_gaps(
                    rc,
                    rb,
                    bmax,
                    &mut dpoints,
                    &mut dborder,
                    &mut gap_fill_segs,
                    path_is_clockwise(nodes),
                    smoothed_tangents.is_some(),
                );
            }
            // Upstream still writes these two sample pairs; the gap arc takes
            // `rb`, so nothing reads them afterwards (dead upstream too).
            let _ = (bmin, cmin);
        }
    }

    let points_count = dpoints.position() / 2;
    let mut points = dpoints.buf;
    let border_count = dborder.position() / 2;
    let mut border = dborder.buf;

    let intersections = if with_border {
        path_find_self_intersections(&mut border, nb, &gap_fill_segs)
    } else {
        Vec::new()
    };
    let inter_count = intersections.len() / 2;
    if with_border {
        // The search fills invalid samples in from valid ones. A border with
        // none, as when all nodes sit on one spot, goes onto the path, whose
        // samples match the border's one for one.
        if points_count == border_count {
            for i in nb_wctrl_points(nb)..border_count {
                if border[i * 2] == INVALID_COORDINATE {
                    border[i * 2] = points[i * 2];
                    border[i * 2 + 1] = points[i * 2 + 1];
                }
            }
        }

        // A feather handle copied its segment's first sample before the
        // search filled the invalid ones in.
        for k in 0..nb {
            if border[k * 6] == INVALID_COORDINATE {
                let pb = (-border_init[k * 6 + 2]) as usize;
                border[k * 6] = border[pb];
                border[k * 6 + 1] = border[pb + 1];
            }
        }
    }

    // Apply the distortion modules before the blended one (the loader crop).
    for point in points.chunks_exact_mut(2) {
        let mapped = space.input_to_roi([point[0], point[1]]);
        point[0] = mapped[0];
        point[1] = mapped[1];
    }
    if with_border {
        for point in border.chunks_exact_mut(2) {
            let mapped = space.input_to_roi([point[0], point[1]]);
            point[0] = mapped[0];
            point[1] = mapped[1];
        }

        // The falloff bookkeeping is not a coordinate: restore it after the
        // transform.
        for k in 0..nb {
            for i in 2..6 {
                border[k * 6 + i] = border_init[k * 6 + i];
            }
        }

        // Skip zones written by the self-intersection search.
        for i in 0..inter_count {
            let v = intersections[i * 2] as i32;
            let w = intersections[i * 2 + 1] as i32;
            if v <= w {
                border[v as usize * 2] = INVALID_COORDINATE;
                border[v as usize * 2 + 1] = w as f32;
            } else {
                if w > nb_wctrl_points(nb) as i32 {
                    if border[nb * 6] == INVALID_COORDINATE
                        && border[nb * 6 + 1] == INVALID_COORDINATE
                    {
                        border[nb * 6 + 1] = w as f32;
                    } else if border[nb * 6] == INVALID_COORDINATE {
                        border[nb * 6 + 1] = max_c(border[nb * 6 + 1], w as f32);
                    } else {
                        border[nb * 6 + 1] = w as f32;
                    }
                    border[nb * 6] = INVALID_COORDINATE;
                }
                border[v as usize * 2] = INVALID_COORDINATE;
                border[v as usize * 2 + 1] = INVALID_COORDINATE;
            }
        }
    }

    PathGeometry {
        points,
        border: if with_border { Some(border) } else { None },
    }
}

/// What [`path_mask_roi`] did, i.e. upstream's return value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathRoiOutcome {
    /// Upstream returned 1: the stamp (and the extent, when asked) is final.
    Drawn,
    /// `_path_get_pts_border` produced at most two samples, so upstream
    /// returned 0 and left both the buffer and the extent untouched. Any
    /// non-empty node list contributes at least the `3 * nb` control head, so
    /// this is the empty-list arm.
    NotEnoughPoints,
}

/// Rasterizes one path form over `roi` into `buffer` (row-major, one value
/// per pixel): `_path_get_mask_roi` (`path.c:5467-5827`).
///
/// `buffer` must be `roi.width * roi.height` long; its initial content is the
/// caller's (upstream's contract is an all-zero buffer, unless `extent` is
/// given). What survives, per branch:
///
/// - path and feather both outside: nothing is written, the prefill stays,
///   and `extent` becomes `{0, 0, 0, 0}`;
/// - `extent = Some`, drawn: the box `[x0, x1) x [y0, y1)` is cleared before
///   the fills, so a prefill outside that box survives unchanged;
/// - the region lies wholly inside the path: the whole buffer becomes `1.0`
///   (the prefill does not survive) and `extent` is the whole region;
/// - otherwise the path fill assigns and the feather takes a maximum inside
///   the box, the prefill outside it surviving.
///
/// The four cases of the upstream comment (both outside, feather inside, roi
/// inside the path, everything else) are all handled; the two inside tests
/// are upstream's own coarse ones (integer comparison on the path samples,
/// float comparison on the border samples), not a re-derivation.
///
/// # Errors
///
/// [`BlendError::MaskInvalid`] for a negative region size or a non-finite /
/// non-positive scale; [`BlendError::ShapeMismatch`] when `buffer` is not
/// `width * height` long.
pub fn path_mask_roi(
    nodes: &[PathNode],
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    buffer: &mut [f32],
    extent: Option<&mut MaskExtent>,
) -> Result<PathRoiOutcome, BlendError> {
    if roi.width < 0 || roi.height < 0 || !roi.scale.is_finite() || roi.scale <= 0.0 {
        return Err(BlendError::MaskInvalid);
    }
    let width = usize::try_from(roi.width).map_err(|_| BlendError::MaskInvalid)?;
    let height = usize::try_from(roi.height).map_err(|_| BlendError::MaskInvalid)?;
    let pixels = width.checked_mul(height).ok_or(BlendError::MaskInvalid)?;
    if buffer.len() != pixels {
        return Err(BlendError::ShapeMismatch);
    }
    Ok(path_get_mask_roi(nodes, roi, space, buffer, extent))
}

/// `_path_get_mask_roi` (`path.c:5467-5827`).
fn path_get_mask_roi(
    nodes: &[PathNode],
    roi: &RoiGeometry,
    space: &dyn MaskSpace,
    buffer: &mut [f32],
    mut extent: Option<&mut MaskExtent>,
) -> PathRoiOutcome {
    let px = roi.x;
    let py = roi.y;
    let width = roi.width;
    let height = roi.height;
    let scale = roi.scale;

    let mut path_in_roi = false;
    let mut feather_in_roi = false;
    let mut path_encircles_roi = false;

    // `source = FALSE`: the geometry call upstream makes with `with_border`.
    let geometry = path_points(nodes, (roi.image_width, roi.image_height), space, true);
    let mut points = geometry.points;
    let points_count = (points.len() / 2) as i32;
    if points_count <= 2 {
        return PathRoiOutcome::NotEnoughPoints;
    }
    // `with_border` is true; the fallback only keeps the shape total.
    let mut border = geometry.border.unwrap_or_default();
    let border_count = (border.len() / 2) as i32;

    let nb_corner = nodes.len();
    let head = nb_wctrl_points(nb_corner) as i32;

    // Shift and scale the border (skip zones go to their jump target, a
    // sentinel pair ends the walk), then the path points.
    let mut i = head;
    while i < border_count {
        let xx = border[(2 * i) as usize];
        let yy = border[(2 * i + 1) as usize];
        if xx == INVALID_COORDINATE {
            if yy == INVALID_COORDINATE {
                break;
            }
            // `i = yy - 1` truncates the float difference, then the C
            // for-loop's `i++` lands on `yy`.
            i = (yy - 1.0) as i32 + 1;
            continue;
        }
        border[(2 * i) as usize] = xx * scale - px as f32;
        border[(2 * i + 1) as usize] = yy * scale - py as f32;
        i += 1;
    }
    for i in head..points_count {
        let xx = points[(2 * i) as usize];
        let yy = points[(2 * i + 1) as usize];
        points[(2 * i) as usize] = xx * scale - px as f32;
        points[(2 * i + 1) as usize] = yy * scale - py as f32;
    }

    // Is the path at least partially inside the region? Integer samples, a
    // one-pixel inset. Upstream's coarse test, do not "fix".
    for i in head..points_count {
        let xx = points[(2 * i) as usize] as i32;
        let yy = points[(2 * i + 1) as usize] as i32;
        if xx > 1 && yy > 1 && xx < width - 2 && yy < height - 2 {
            path_in_roi = true;
            break;
        }
    }

    // Otherwise the path may still encircle the region: count the samples on
    // the middle row to the right of the middle column. Samples only, not
    // segments; an odd count means the region lies inside.
    if !path_in_roi {
        let mut nb = 0;
        let mut last = -9999;
        let x = width / 2;
        let y = height / 2;
        for i in head..points_count {
            let yy = points[(2 * i + 1) as usize] as i32;
            if yy != last && yy == y && points[(2 * i) as usize] > x as f32 {
                nb += 1;
            }
            last = yy;
        }
        if nb & 1 != 0 {
            path_in_roi = true;
            path_encircles_roi = true;
        }
    }

    // Is the feather at least partially inside? Float comparison here, unlike
    // the integer one above: truncation changes the answer.
    let mut i = head;
    while i < border_count {
        let xx = border[(2 * i) as usize];
        let yy = border[(2 * i + 1) as usize];
        if xx == INVALID_COORDINATE {
            if yy == INVALID_COORDINATE {
                break;
            }
            i = (yy - 1.0) as i32 + 1;
            continue;
        }
        if xx > 1.0 && yy > 1.0 && xx < (width - 2) as f32 && yy < (height - 2) as f32 {
            feather_in_roi = true;
            break;
        }
        i += 1;
    }

    // Both outside: the stamp stays empty, upstream still reports success.
    if !path_in_roi && !feather_in_roi {
        if let Some(slot) = extent.as_mut() {
            **slot = MaskExtent {
                x0: 0,
                y0: 0,
                x1: 0,
                y1: 0,
            };
        }
        return PathRoiOutcome::Drawn;
    }

    let (xmin, xmax, ymin, ymax) =
        path_bounding_box_raw(&points, &border, nb_corner, points_count, border_count);

    if let Some(slot) = extent.as_mut() {
        // What the fills below write: the path and its feather, plus the
        // pixels either side that the falloff adds against rounding gaps.
        let x0 = clamp_c(xmin.floor() - 3.0, 0.0, width as f32) as i32;
        let y0 = clamp_c(ymin.floor() - 3.0, 0.0, height as f32) as i32;
        let x1 = clamp_c(xmax.ceil() + 4.0, x0 as f32, width as f32) as i32;
        let y1 = clamp_c(ymax.ceil() + 4.0, y0 as f32, height as f32) as i32;
        for y in y0..y1 {
            let row = y as usize * width as usize;
            buffer[row + x0 as usize..row + x1 as usize].fill(0.0);
        }
        **slot = MaskExtent { x0, y0, x1, y1 };
    }

    if path_in_roi {
        let mut cpoints = points.clone();

        // Dirty trick (upstream): let the path extend one pixel past
        // `height - 1`, so the edge-flag fill needs no special case for the
        // last row. `xmax` is `width - 1`, `ymax` is `height`.
        let crop_success = path_crop_to_roi(
            &mut cpoints[(2 * head) as usize..],
            points_count - head,
            0.0,
            (width - 1) as f32,
            0.0,
            height as f32,
        );
        path_encircles_roi = path_encircles_roi || !crop_success;

        if path_encircles_roi {
            // The region lies completely inside the path: fill, no feather.
            buffer.fill(1.0);
            if let Some(slot) = extent.as_mut() {
                **slot = MaskExtent {
                    x0: 0,
                    y0: 0,
                    x1: width,
                    y1: height,
                };
            }
        } else {
            // Edge-flag polygon fill of the border samples.
            let mut xlast = cpoints[((points_count - 1) * 2) as usize];
            let mut ylast = cpoints[((points_count - 1) * 2 + 1) as usize];

            for i in head..points_count {
                let mut xstart = xlast;
                let mut ystart = ylast;

                let xend_new = cpoints[(2 * i) as usize];
                let yend_new = cpoints[(2 * i + 1) as usize];
                let mut xend = xend_new;
                let mut yend = yend_new;
                xlast = xend_new;
                ylast = yend_new;

                if ystart > yend {
                    std::mem::swap(&mut ystart, &mut yend);
                    std::mem::swap(&mut xstart, &mut xend);
                }

                // `ystart == yend` gives 0/0 or +-inf; the loop below is
                // empty for it, like upstream's comment says.
                let m = (xstart - xend) / (ystart - yend);

                let mut yy = ystart.ceil() as i32;
                while (yy as f32) < yend {
                    let xcross = xstart + m * (yy as f32 - ystart);

                    let mut xx = xcross.floor() as i32;
                    if xx as f32 + 0.5 <= xcross {
                        xx += 1;
                    }

                    if !(xx < 0 || xx >= width || yy < 0 || yy >= height) {
                        let index = yy as usize * width as usize + xx as usize;
                        buffer[index] = 1.0 - buffer[index];
                    }
                    yy += 1;
                }
            }

            // Fill the inside plain, row by row. Parts of the shape outside
            // the region need no handling: the scan is bounded by the box.
            let xxmin = max_c(xmin, 0.0) as i32;
            let xxmax = min_c(xmax, (width - 1) as f32) as i32;
            let yymin = max_c(ymin, 0.0) as i32;
            let yymax = min_c(ymax, (height - 1) as f32) as i32;

            for yy in yymin..=yymax {
                let mut state = false;
                for xx in xxmin..=xxmax {
                    let index = yy as usize * width as usize + xx as usize;
                    let v = buffer[index];
                    if v > 0.5 {
                        state = !state;
                    }
                    if state {
                        buffer[index] = 1.0;
                    }
                }
            }
        }
    }

    // The feather, unless the region is wholly inside the path.
    if !path_encircles_roi {
        let mut dpoints: Vec<[i32; 4]> = Vec::new();
        let mut last0 = [-100, -100];
        let mut last1 = [-100, -100];
        let mut next = 0i32;
        let mut pf1 = [0.0f32; 2];

        for i in head..border_count {
            // X rounds to nearest, Y up: upstream is asymmetric here.
            let p0 = [
                (points[(2 * i) as usize] + 0.5).floor() as i32,
                points[(2 * i + 1) as usize].ceil() as i32,
            ];
            let mut p1 = [0i32; 2];
            if next > 0 {
                pf1[0] = border[(2 * next) as usize];
                pf1[1] = border[(2 * next + 1) as usize];
            } else {
                pf1[0] = border[(2 * i) as usize];
                pf1[1] = border[(2 * i + 1) as usize];
            }
            p1[0] = pf1[0] as i32;
            p1[1] = pf1[1] as i32;

            // A border sample pointing at itself means "no jump".
            if next == i {
                next = 0;
            }
            while pf1[0] == INVALID_COORDINATE {
                if pf1[1] == INVALID_COORDINATE {
                    next = i - 1;
                } else {
                    // The jump target rides in the float slot; truncate it.
                    next = p1[1];
                }
                pf1[0] = border[(2 * next) as usize];
                pf1[1] = border[(2 * next + 1) as usize];
                p1[0] = pf1[0] as i32;
                p1[1] = pf1[1] as i32;
            }

            // Only a changed segment is drawn; a repeat contributes nothing
            // (`MAX` is idempotent).
            if last0[0] != p0[0] || last0[1] != p0[1] || last1[0] != p1[0] || last1[1] != p1[1] {
                dpoints.push([p0[0], p0[1], p1[0], p1[1]]);
                last0 = p0;
                last1 = p1;
            }
        }

        for segment in dpoints {
            path_falloff_roi(
                buffer,
                [segment[0], segment[1]],
                [segment[2], segment[3]],
                width,
                height,
            );
        }
    }

    PathRoiOutcome::Drawn
}

/// `_path_bounding_box_raw` (`path.c:4881-4926`): the union box of the border
/// samples (skip zones followed) and the path points, both from the head on.
fn path_bounding_box_raw(
    points: &[f32],
    border: &[f32],
    nb_corner: usize,
    num_points: i32,
    num_borders: i32,
) -> (f32, f32, f32, f32) {
    let mut xmin = f32::MAX;
    let mut ymin = f32::MAX;
    // `FLT_MIN` (`f32::MIN_POSITIVE`), not `f32::MIN`: upstream seeds the
    // maxima with the smallest positive normal. A box left of / above zero
    // keeps these positive values; the caller only reads the box when a
    // sample lies inside the region, so it never observes that.
    let mut xmax = f32::MIN_POSITIVE;
    let mut ymax = f32::MIN_POSITIVE;

    let head = nb_wctrl_points(nb_corner) as i32;
    let mut i = head;
    while i < num_borders {
        let xx = border[(2 * i) as usize];
        let yy = border[(2 * i + 1) as usize];
        if xx == INVALID_COORDINATE {
            if yy == INVALID_COORDINATE {
                // End of the border path.
                break;
            }
            i = (yy - 1.0) as i32 + 1;
            continue;
        }
        xmin = min_c(xx, xmin);
        xmax = max_c(xx, xmax);
        ymin = min_c(yy, ymin);
        ymax = max_c(yy, ymax);
        i += 1;
    }
    for i in head..num_points {
        let xx = points[(2 * i) as usize];
        let yy = points[(2 * i + 1) as usize];
        xmin = min_c(xx, xmin);
        xmax = max_c(xx, xmax);
        ymin = min_c(yy, ymin);
        ymax = max_c(yy, ymax);
    }

    (xmin, xmax, ymin, ymax)
}

/// One of `_path_crop_to_roi`'s four passes (`path.c:5273-5428`).
///
/// `axis` is the compared component, `along` the interpolated one; `low`
/// selects the `<` / `>=` pair of the left and top passes over the `>` / `<=`
/// pair of the right and bottom ones. Each pass rewrites the points that left
/// the region into an evenly spaced run on the border line, in place.
///
/// `l` / `r` are the caller's, not this pass's: upstream declares them once
/// (`path.c:5281`) and the four passes share them. A pass that ends after
/// leaving the region without re-entering leaves `l >= 0` behind, and the next
/// pass then takes its first "back inside" point as the re-entry, with
/// `count <= 0` and no rewrite. Resetting them per pass would process a leave
/// upstream swallows.
fn crop_pass(
    path: &mut [f32],
    point_count: i32,
    point_start: i32,
    axis: usize,
    limit: f32,
    low: bool,
    l: &mut i32,
    r: &mut i32,
) {
    let along = 1 - axis;
    let leaves = |v: f32| if low { v < limit } else { v > limit };
    let returns = |v: f32| if low { v >= limit } else { v <= limit };

    for k in 0..point_count {
        let kk = (k + point_start) % point_count;

        if *l < 0 && leaves(path[(2 * kk) as usize + axis]) {
            *l = k; // where we leave the region
        }
        if *l >= 0 && returns(path[(2 * kk) as usize + axis]) {
            *r = k - 1; // where we re-enter it
        }

        if *l >= 0 && *r >= 0 {
            let count = *r - *l + 1;
            let ll = (*l - 1 + point_start) % point_count;
            let rr = (*r + 1 + point_start) % point_count;
            let delta = if count == 1 {
                0.0
            } else {
                (path[(2 * rr) as usize + along] - path[(2 * ll) as usize + along])
                    / (count - 1) as f32
            };
            let start = path[(2 * ll) as usize + along];

            for n in 0..count {
                let nn = (n + *l + point_start) % point_count;
                if axis == 0 {
                    path[(2 * nn) as usize] = limit;
                    path[(2 * nn) as usize + 1] = start + n as f32 * delta;
                } else {
                    path[(2 * nn) as usize] = start + n as f32 * delta;
                    path[(2 * nn) as usize + 1] = limit;
                }
            }

            *l = -1;
            *r = -1;
        }
    }
}

/// `_path_crop_to_roi` (`path.c:5273-5428`): clip `path` (a packed `[x, y]`
/// run) to the region, replacing the outside segments by nodes on its edges.
///
/// Returns false when no node sits clearly inside the region, i.e. the region
/// lies completely within the path.
fn path_crop_to_roi(
    path: &mut [f32],
    point_count: i32,
    xmin: f32,
    xmax: f32,
    ymin: f32,
    ymax: f32,
) -> bool {
    let mut point_start = -1;
    for k in 0..point_count {
        let x = path[(2 * k) as usize];
        let y = path[(2 * k + 1) as usize];
        if x >= xmin + 1.0 && y >= ymin + 1.0 && x <= xmax - 1.0 && y <= ymax - 1.0 {
            point_start = k;
            break;
        }
    }
    if point_start < 0 {
        return false;
    }

    // Later passes see the earlier passes' rewrites, so the order is
    // upstream's and must not be merged. `l` / `r` carry across the four
    // passes (`path.c:5281`), exactly like upstream.
    let mut l = -1;
    let mut r = -1;
    crop_pass(
        path,
        point_count,
        point_start,
        0,
        xmin,
        true,
        &mut l,
        &mut r,
    );
    crop_pass(
        path,
        point_count,
        point_start,
        0,
        xmax,
        false,
        &mut l,
        &mut r,
    );
    crop_pass(
        path,
        point_count,
        point_start,
        1,
        ymin,
        true,
        &mut l,
        &mut r,
    );
    crop_pass(
        path,
        point_count,
        point_start,
        1,
        ymax,
        false,
        &mut l,
        &mut r,
    );
    true
}

/// `_path_falloff_roi` (`path.c:5431-5463`): one falloff segment, clipped to
/// the buffer. The two extra writes offset by one pixel close the gaps
/// integer rounding leaves.
fn path_falloff_roi(buffer: &mut [f32], p0: [i32; 2], p1: [i32; 2], bw: i32, bh: i32) {
    // Upstream forms each address before its own bounds check (without
    // dereferencing it); the slice has to be the whole region, so prove both
    // sides agree in debug builds instead of indexing blind.
    debug_assert_eq!(buffer.len(), bw as usize * bh as usize);

    // The squared length is integer arithmetic upstream (it can wrap for an
    // absurd segment; image sizes never get there), then one float square
    // root and a truncating assignment, `+ 1` included.
    let dx_i = p1[0] - p0[0];
    let dy_i = p1[1] - p0[1];
    let squared = dx_i
        .wrapping_mul(dx_i)
        .wrapping_add(dy_i.wrapping_mul(dy_i));
    let l = ((squared as f32).sqrt() + 1.0) as i32;

    let lx = (p1[0] - p0[0]) as f32;
    let ly = (p1[1] - p0[1]) as f32;

    let dx = if lx < 0.0 { -1 } else { 1 };
    let dy = if ly < 0.0 { -1 } else { 1 };

    for i in 0..l {
        let x = ((i as f32 * lx) / l as f32) as i32 + p0[0];
        let y = ((i as f32 * ly) / l as f32) as i32 + p0[1];
        let op = 1.0 - (i as f32) / (l as f32);

        if x >= 0 && x < bw && y >= 0 && y < bh {
            let index = y as usize * bw as usize + x as usize;
            buffer[index] = max_c(buffer[index], op);
        }
        // Same as `buf[dx]`: one column over.
        if x + dx >= 0 && x + dx < bw && y >= 0 && y < bh {
            let index = y as usize * bw as usize + (x + dx) as usize;
            buffer[index] = max_c(buffer[index], op);
        }
        // Same as `buf[dpy]`: one row down (`dpy == dy * bw`).
        if x >= 0 && x < bw && y + dy >= 0 && y + dy < bh {
            let index = (y + dy) as usize * bw as usize + x as usize;
            buffer[index] = max_c(buffer[index], op);
        }
    }
}

/// glib `CLAMP`, same as `mask.rs`'s private copy: a NaN passes through.
#[inline]
fn clamp_c(x: f32, low: f32, high: f32) -> f32 {
    if x > high {
        high
    } else if x < low {
        low
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    //! 直接门：`path_get_mask_roi` 的三个私有辅助函数。
    //!
    //! 这三个函数是私有的，集成测试够不到，所以门写成 crate 内单元测试，
    //! 对照架走 `[dev-dependencies]` 的 `lightamer-oracle`（`Cargo.lock`
    //! 只多一条边；`cargo xtask layers` 把 `lightamer-oracle` 登记为
    //! testkit，开发依赖合法）。钉住的改坏（任务书 §1）：
    //!
    //! - `clip_*`：#1（四遍共享 `l`/`r`）、#4（「上」遍缺失）、#5（遍序）；
    //! - `box_*`：#2（跳过区不跳）；
    //! - `falloff_*`：羽化段逐位（ROI 级 #6/#7/#8 由 `path_oracle.rs` 钉）。
    //!
    //! 比较一律 `to_bits` 逐位，无容差；红读数见反向对照（报告 §6）。
    use super::{
        INVALID_COORDINATE, border_index_order, border_index_wrap_around, path_bounding_box_raw,
        path_crop_to_roi, path_falloff_roi,
    };
    use lightamer_oracle::{
        probe_mask_path_bounding_box_raw, probe_mask_path_crop_to_roi, probe_mask_path_falloff_roi,
    };

    #[test]
    fn wrap_around_truncates_toward_zero() {
        // Upstream's `%` gives `min - 1` back for `idx == min - 1`; only `+1`
        // wraps to `min`. These are the values `find_closer_point` probes.
        assert_eq!(border_index_wrap_around(9, 18, 8), 8);
        assert_eq!(border_index_wrap_around(9, 18, 7), 7);
        assert_eq!(border_index_wrap_around(9, 18, 18), 9);
        assert_eq!(border_index_wrap_around(9, 18, 10), 10);
    }

    #[test]
    fn index_order_offsets_only_below_the_wrap() {
        assert_eq!(border_index_order(9, 12, 100), 109);
        assert_eq!(border_index_order(11, 12, 100), 111);
        assert_eq!(border_index_order(12, 12, 100), 12);
    }

    /// `to_bits` 逐位比：`NaN` 负载不同也算不同，无容差。
    fn assert_bits_eq(ours: &[f32], theirs: &[f32], label: &str) {
        assert_eq!(ours.len(), theirs.len(), "{label}: length");
        for (i, (&a, &b)) in ours.iter().zip(theirs.iter()).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{label}: index {i}: {a} vs {b}");
        }
    }

    /// 批量夹具的确定性 PRNG（xorshift32，固定种子；几十行，不引依赖）。
    struct XorShift32(u32);

    impl XorShift32 {
        fn next(&mut self) -> u32 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.0 = x;
            x
        }

        fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }

        /// `[lo, hi]` 内 0.5 步进的量化值（`lo <= hi` 才调）。
        fn half_in(&mut self, lo: f32, hi: f32) -> f32 {
            let steps = ((hi - lo) * 2.0).round() as u32;
            lo + (self.below(steps + 1) as f32) * 0.5
        }
    }

    /// 最小夹具（钉 #1）：8 个点，`xmin = 0, xmax = 7, ymin = 0, ymax = 6`。
    /// 断言分两层：先对照架 == 手算读数（共享 `l`/`r` 时第 4/5/6 个点是
    /// `(8,7) (0,7) (7,7)`；每遍重置时是 `(7,4) (7,6) (7,6)`），再我方 ==
    /// 对照架。对照架若跑不出手算读数，红的是第一层：停机情形（报告 §2.3），
    /// 不修门、不改断言。
    #[test]
    fn clip_minimal_matches_oracle_and_hand_readout() {
        let flat: [f32; 16] = [
            4.0, 6.0, 9.0, 4.0, -2.0, -2.0, 1.0, 4.0, 8.0, 7.0, -2.0, -3.0, 8.0, 1.0, 7.0, 6.0,
        ];
        let mut reference = flat.to_vec();
        let ok_oracle = probe_mask_path_crop_to_roi(&mut reference, 8, 0.0, 7.0, 0.0, 6.0).unwrap();
        assert_eq!(ok_oracle, 1, "oracle return");
        for (k, &[x, y]) in [[8.0, 7.0], [0.0, 7.0], [7.0, 7.0]].iter().enumerate() {
            assert_eq!(
                reference[2 * (4 + k)],
                x,
                "oracle hand readout point {}",
                4 + k
            );
            assert_eq!(
                reference[2 * (4 + k) + 1],
                y,
                "oracle hand readout point {}",
                4 + k
            );
        }

        let mut ours = flat.to_vec();
        let ok_ours = path_crop_to_roi(&mut ours, 8, 0.0, 7.0, 0.0, 6.0);
        assert_eq!(ok_ours, ok_oracle != 0, "return");
        assert_bits_eq(&ours, &reference, "minimal");
    }

    /// 确定性批量（钉 #1 #4 #5）：3000 例，逐例比返回值 + 全点数组逐位。
    /// 生成域：点数 3–16；ROI 尺寸 1–12；坐标落在 ROI 内外两侧；约每 7 例
    /// 注入重复点、约每 11 例全点共线、`count == 1` 的单点外出、
    /// `point_start == 0` 与 `!= 0` 交替、末点在外（`l` 带进下一遍，#1 机制）。
    #[test]
    fn clip_batch_matches_oracle_bitwise() {
        let mut rng = XorShift32(0x9E37_79B9);
        for case in 0..3000u32 {
            let n = 3 + rng.below(14) as usize;
            let xmin = -4.0 + rng.below(13) as f32;
            let xmax = xmin + 1.0 + rng.below(12) as f32;
            let ymin = -4.0 + rng.below(13) as f32;
            let ymax = ymin + 1.0 + rng.below(12) as f32;
            // ROI 太窄（宽/高 < 2）时内部无处落点，首点约束直接跳过：
            // 那一例只比「都返回 false + 数组不动」，同样是有效比较。
            let can_hold_inside = xmax - 1.0 >= xmin + 1.0 && ymax - 1.0 >= ymin + 1.0;
            let mut pts = Vec::with_capacity(2 * n);
            if case % 11 == 0 {
                // 共线：对角线横穿 ROI 及两侧。
                let ax = rng.half_in(xmin - 3.0, xmin);
                let ay = rng.half_in(ymax, ymax + 3.0);
                let bx = rng.half_in(xmax, xmax + 3.0);
                let by = rng.half_in(ymin - 3.0, ymin);
                for k in 0..n {
                    let t = k as f32 / (n - 1) as f32;
                    pts.push(ax + (bx - ax) * t);
                    pts.push(ay + (by - ay) * t);
                }
            } else {
                for _ in 0..n {
                    pts.push(rng.half_in(xmin - 3.0, xmax + 3.0));
                    pts.push(rng.half_in(ymin - 3.0, ymax + 3.0));
                }
                if can_hold_inside {
                    if case % 5 == 0 {
                        // 单点外出：内 → 外 → 内，`count == 1` 走 `delta = 0` 臂。
                        set_inside(&mut pts, 0, xmin, xmax, ymin, ymax, &mut rng);
                        set_outside(&mut pts, 1, xmin, xmax, ymin, ymax, &mut rng);
                        set_inside(&mut pts, 2, xmin, xmax, ymin, ymax, &mut rng);
                    } else if case % 2 == 0 {
                        set_inside(&mut pts, 0, xmin, xmax, ymin, ymax, &mut rng);
                    } else {
                        set_outside(&mut pts, 0, xmin, xmax, ymin, ymax, &mut rng);
                        set_inside(&mut pts, 1, xmin, xmax, ymin, ymax, &mut rng);
                    }
                }
                if case % 3 == 0 {
                    // 末点在外：本遍以离开收尾，`l >= 0` 带进下一遍（#1 机制）。
                    set_outside(&mut pts, n - 1, xmin, xmax, ymin, ymax, &mut rng);
                }
                if case % 7 == 0 && n > 3 {
                    // 重复点。
                    let k = 1 + rng.below((n - 1) as u32) as usize;
                    pts[2 * k] = pts[0];
                    pts[2 * k + 1] = pts[1];
                }
            }

            let mut reference = pts.clone();
            let ok_oracle =
                probe_mask_path_crop_to_roi(&mut reference, n as i32, xmin, xmax, ymin, ymax)
                    .unwrap();
            let mut ours = pts;
            let ok_ours = path_crop_to_roi(&mut ours, n as i32, xmin, xmax, ymin, ymax);
            assert_eq!(ok_ours, ok_oracle != 0, "case {case}: return");
            assert_bits_eq(&ours, &reference, &format!("case {case}"));
        }
    }

    /// 把第 `k` 个点落在 ROI 内部（调用方保证放得下）。
    fn set_inside(
        pts: &mut [f32],
        k: usize,
        xmin: f32,
        xmax: f32,
        ymin: f32,
        ymax: f32,
        rng: &mut XorShift32,
    ) {
        pts[2 * k] = rng.half_in(xmin + 1.0, xmax - 1.0);
        pts[2 * k + 1] = rng.half_in(ymin + 1.0, ymax - 1.0);
    }

    /// 把第 `k` 个点落在 ROI 外（一侧固定偏移，与另一分量无关）。
    fn set_outside(
        pts: &mut [f32],
        k: usize,
        xmin: f32,
        xmax: f32,
        ymin: f32,
        ymax: f32,
        rng: &mut XorShift32,
    ) {
        match rng.below(4) {
            0 => {
                pts[2 * k] = xmin - 1.5;
                pts[2 * k + 1] = rng.half_in(ymin - 3.0, ymax + 3.0);
            }
            1 => {
                pts[2 * k] = xmax + 1.5;
                pts[2 * k + 1] = rng.half_in(ymin - 3.0, ymax + 3.0);
            }
            2 => {
                pts[2 * k] = rng.half_in(xmin - 3.0, xmax + 3.0);
                pts[2 * k + 1] = ymin - 1.5;
            }
            _ => {
                pts[2 * k] = rng.half_in(xmin - 3.0, xmax + 3.0);
                pts[2 * k + 1] = ymax + 1.5;
            }
        }
    }

    /// 包围盒（钉 #2）：跳转哨兵盖住的区段里放着比保留点更远的坐标，
    /// 跳与不跳的结果才不同。先对照架 == 手算，再我方 == 对照架。
    #[test]
    fn box_skip_zones_match_oracle() {
        let inv = INVALID_COORDINATE;
        // `nb_corner = 2` → 头 6 个点；`num_points = 10`，`num_borders = 12`。
        let points: Vec<f32> = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0, 4.0, 1.0,
            1.0, 2.0, 2.0,
        ];
        let border: Vec<f32> = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, inv, 10.0, 500.0,
            500.0, -500.0, -500.0, 2.0, 2.0, inv, inv,
        ];
        // 跳转 `{INV, 10.0}` 落到下标 10，盖住 8/9 的 ±500；11 终止。
        // 保留样本：border (1,1),(2,2) + points (0,0),(3,4),(1,1),(2,2)。
        let expected = [0.0, 3.0, 0.0, 4.0];
        let got_oracle = probe_mask_path_bounding_box_raw(&points, &border, 2, 10, 12).unwrap();
        assert_eq!(got_oracle, expected, "oracle vs hand");
        let got_ours = path_bounding_box_raw(&points, &border, 2, 10, 12);
        assert_eq!([got_ours.0, got_ours.1, got_ours.2, got_ours.3], expected);
    }

    /// 包围盒管线：无哨兵的并集 + 终止哨兵（其后的 border 样本不计，
    /// points 照常全扫）。注：`{INV, INV}` 即使被当成跳转也会因下标越界
    /// 结束循环，此例只钉管线直通，不钉 #2。
    #[test]
    fn box_plain_and_terminated_match_oracle() {
        let inv = INVALID_COORDINATE;
        let points: Vec<f32> = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
        ];
        let border: Vec<f32> = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 3.0, 3.0,
        ];
        let expected = [0.0, 3.0, 0.0, 3.0];
        let got_oracle = probe_mask_path_bounding_box_raw(&points, &border, 2, 8, 8).unwrap();
        assert_eq!(got_oracle, expected, "oracle vs hand (plain)");
        let got_ours = path_bounding_box_raw(&points, &border, 2, 8, 8);
        assert_eq!([got_ours.0, got_ours.1, got_ours.2, got_ours.3], expected);

        let border_term: Vec<f32> = vec![
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 2.0, 3.0, 3.0, inv,
            inv, 500.0, 500.0,
        ];
        let got_oracle_term =
            probe_mask_path_bounding_box_raw(&points, &border_term, 2, 8, 10).unwrap();
        assert_eq!(got_oracle_term, expected, "oracle vs hand (terminated)");
        let got_ours_term = path_bounding_box_raw(&points, &border_term, 2, 8, 10);
        assert_eq!(
            [
                got_ours_term.0,
                got_ours_term.1,
                got_ours_term.2,
                got_ours_term.3
            ],
            expected
        );
    }

    /// 包围盒（控制头不计入）：头部的 12 个浮点放着合法但远在保留盒之外的
    /// 坐标（正负 1e5 量级，有限浮点、非哨兵），保留段落在 [10, 20] 内。
    /// 先对照架 == 手算 `[10, 20, 10, 20]`（xmin/xmax/ymin/ymax），再我方 ==
    /// 对照架。把任一循环起点改回 0，正负 1e5 都会进盒，主断言变红。
    #[test]
    fn box_ignores_the_control_head() {
        // `nb_corner = 2` → 头 6 个点（12 个浮点）；`num_points = 10`、
        // `num_borders = 10`。保留样本：points 的 (10,10)/(20,10)/
        // (10,20)/(20,20) 定出四边，border 样本全落在盒内不影响极值。
        let points: Vec<f32> = vec![
            1e5, -1e5, -1e5, 1e5, 1e5, 1e5, -1e5, -1e5, 1e5, -1e5, -1e5, 1e5, 10.0, 10.0, 20.0,
            10.0, 10.0, 20.0, 20.0, 20.0,
        ];
        let border: Vec<f32> = vec![
            -1e5, 1e5, 1e5, -1e5, -1e5, -1e5, 1e5, 1e5, 1e5, -1e5, -1e5, 1e5, 12.0, 14.0, 16.0,
            12.0, 14.0, 16.0, 18.0, 18.0,
        ];
        let expected = [10.0, 20.0, 10.0, 20.0];
        let got_oracle = probe_mask_path_bounding_box_raw(&points, &border, 2, 10, 10).unwrap();
        assert_eq!(got_oracle, expected, "oracle vs hand");
        let got_ours = path_bounding_box_raw(&points, &border, 2, 10, 10);
        assert_eq!([got_ours.0, got_ours.1, got_ours.2, got_ours.3], expected,);
    }

    /// 羽化（框内段）：预填 0 与非零（`MAX` 语义，预填保留）各一。
    #[test]
    fn falloff_inside_matches_oracle() {
        let (bw, bh) = (12, 10);
        for prefill in [0.0f32, 0.25] {
            let mut reference = vec![prefill; (bw * bh) as usize];
            probe_mask_path_falloff_roi(&mut reference, [2, 3], [8, 7], bw, bh).unwrap();
            let mut ours = vec![prefill; (bw * bh) as usize];
            path_falloff_roi(&mut ours, [2, 3], [8, 7], bw, bh);
            assert_bits_eq(&ours, &reference, "inside");
        }
    }

    /// 羽化（跨界）：起点在界外 + 往左上（`dx = dy = -1`）+ 单点段
    ///（`p0 == p1`，`l == 1`）；高预填钉 `MAX` 语义。
    #[test]
    fn falloff_crossing_matches_oracle() {
        let (bw, bh) = (12, 10);
        let cases: [([i32; 2], [i32; 2], f32); 3] = [
            ([-3, 12], [6, 4], 0.0),
            ([6, 4], [14, -2], 0.0),
            ([5, 5], [5, 5], 0.9),
        ];
        for (p0, p1, prefill) in cases {
            let mut reference = vec![prefill; (bw * bh) as usize];
            probe_mask_path_falloff_roi(&mut reference, p0, p1, bw, bh).unwrap();
            let mut ours = vec![prefill; (bw * bh) as usize];
            path_falloff_roi(&mut ours, p0, p1, bw, bh);
            assert_bits_eq(&ours, &reference, "crossing");
        }
    }
}
