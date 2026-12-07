// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::identity_op,
    clippy::manual_midpoint,
    clippy::large_stack_arrays,
    clippy::doc_markdown,
    clippy::excessive_precision,
    clippy::unreadable_literal
)]
// Verbatim upstream arithmetic and docs: indices are constant-bounded
// loops and the casts are the exact ones the C code makes.
// Shared curve sampler, transcribed from darktable's
// `src/common/curve_tools.c` + the `dt_draw_curve_*` inline helpers in
// `src/gui/draw.h` @ 0217b5f1d5 (Copyright (C) 2011-2020 darktable
// developers). Modified for Lightamer: 2026-12-07 transcribed to Rust for
// the B11 curve modules (`rgbcurve` / `rgblevels` / `tonecurve`), which all
// sample their tone curves through this evaluator.
//
// Two deliberate deviations from the C, both documented here:
// - The box is always `[0, 1] x [0, 1]` (what `dt_draw_curve_new(0, 1)`
//   builds; the only shape the B11 modules use). A general box is not
//   supported.
// - Sampling is infallible-typed: `sample` returns `Result` (upstream
//   returns `CT_ERROR` and leaves the caller's buffer untouched), and a
//   `double`-to-`int` conversion that overflows saturates in Rust
//   (`as` semantics) where the C is undefined behavior. Module node values
//   stay near `[0, 1]`, so that leg is unreachable in practice.

/// Node cap (`MAX_ANCHORS`, `curve_tools.h:33`).
pub const MAX_CURVE_NODES: usize = 20;
/// Sample count (`MAX_RESOLUTION`, `curve_tools.h:32`).
pub const CURVE_TABLE_LEN: usize = 65536;

/// Spline kinds (`curve_tools.h:27-29`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SplineType {
    /// `CUBIC_SPLINE`.
    CubicSpline = 0,
    /// `CATMULL_ROM`.
    CatmullRom = 1,
    /// `MONOTONE_HERMITE`.
    MonotoneHermite = 2,
}

impl SplineType {
    /// Maps a stored type code, `None` on an unknown code (upstream's
    /// `interpolate_set` returns NULL there, which `CurveDataSample`
    /// reports as `CT_ERROR`).
    #[must_use]
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::CubicSpline),
            1 => Some(Self::CatmullRom),
            2 => Some(Self::MonotoneHermite),
            _ => None,
        }
    }
}

/// Sampling failures: upstream's `CT_ERROR` returns, typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurveError {
    /// More than [`MAX_CURVE_NODES`] nodes.
    TooManyNodes,
    /// Exactly one node (no spline is defined; `interpolate_set` refuses
    /// `n <= 1`).
    TooFewNodes,
    /// Nodes not strictly increasing (`spline_cubic_set_internal` /
    /// `monotone_hermite_set` / `catmull_rom_set` refuse `x[i+1] <= x[i]`).
    NotStrictlyIncreasing,
    /// The tridiagonal solve failed (`d3_np_fs` hit a zero diagonal).
    SolveFailed,
}

impl std::fmt::Display for CurveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyNodes => write!(f, "curve has more than 20 nodes"),
            Self::TooFewNodes => write!(f, "curve has fewer than 2 nodes"),
            Self::NotStrictlyIncreasing => write!(f, "curve x values are not strictly increasing"),
            Self::SolveFailed => write!(f, "curve spline solve failed"),
        }
    }
}

impl std::error::Error for CurveError {}

/// One tone curve: spline kind plus up to [`MAX_CURVE_NODES`] nodes.
#[derive(Debug, Clone)]
pub struct Curve {
    kind: SplineType,
    len: usize,
    xs: [f32; MAX_CURVE_NODES],
    ys: [f32; MAX_CURVE_NODES],
}

impl Curve {
    /// Builds a curve; only the length is checked here (upstream stores
    /// anchors unchecked and reports shape errors at sample time).
    ///
    /// # Errors
    ///
    /// [`CurveError::TooManyNodes`] when `nodes` exceeds
    /// [`MAX_CURVE_NODES`].
    pub fn new(kind: SplineType, nodes: &[(f32, f32)]) -> Result<Self, CurveError> {
        if nodes.len() > MAX_CURVE_NODES {
            return Err(CurveError::TooManyNodes);
        }
        let mut xs = [0.0f32; MAX_CURVE_NODES];
        let mut ys = [0.0f32; MAX_CURVE_NODES];
        for (i, &(x, y)) in nodes.iter().enumerate() {
            xs[i] = x;
            ys[i] = y;
        }
        Ok(Self {
            kind,
            len: nodes.len(),
            xs,
            ys,
        })
    }

    /// Samples the curve into a boxed 65536-entry `u16` table (`CurveDataSample`,
    /// `curve_tools.c:667-743`, with the `[0, 1]` box `dt_draw_curve_new`
    /// builds). Entry `i` holds the curve at `i / 65535`, truncated toward
    /// zero after `+ 0.5` and clamped to `[minY, maxY]`, exactly like the C;
    /// indices below the first node read the first node value, above the
    /// last read the last (`<` / `>` legs; `==` samples the spline).
    ///
    /// # Errors
    ///
    /// [`CurveError::TooFewNodes`] for a single node,
    /// [`CurveError::NotStrictlyIncreasing`] for non-increasing x,
    /// [`CurveError::SolveFailed`] when the spline solve fails.
    pub fn sample(&self) -> Result<Box<[u16; CURVE_TABLE_LEN]>, CurveError> {
        // `m_numAnchors == 0`: the box corners, a straight line.
        let (n, mut xs, mut ys) = if self.len == 0 {
            (2usize, [0.0f32; MAX_CURVE_NODES], [0.0f32; MAX_CURVE_NODES])
        } else {
            (self.len, self.xs, self.ys)
        };
        if self.len == 0 {
            xs[1] = 1.0;
            ys[1] = 1.0;
        }
        if self.len == 1 {
            return Err(CurveError::TooFewNodes);
        }
        for i in 0..n - 1 {
            if xs[i + 1] <= xs[i] {
                return Err(CurveError::NotStrictlyIncreasing);
            }
        }
        // `res = 1.0 / (float)(m_samplingRes - 1)`: the division runs in
        // double, narrowed once on store.
        let res = (1.0f64 / f64::from(CURVE_TABLE_LEN as u32 - 1)) as f32;
        // Float-to-int assignments truncate toward zero, like the C.
        let width = (CURVE_TABLE_LEN - 1) as f32;
        let first_x = (xs[0] * width) as i32;
        let first_y = (ys[0] * width) as i32;
        let last_x = (xs[n - 1] * width) as i32;
        let last_y = (ys[n - 1] * width) as i32;
        // Box `[0, 1]`, so `minY = 0`, `maxY = outputRes - 1`.
        let min_y = 0i32;
        let max_y = (CURVE_TABLE_LEN - 1) as i32;
        let tangents = interpolate_set(self.kind, n, &xs, &ys).ok_or(CurveError::SolveFailed)?;
        // Boxed: the 128 KB table lives on the heap (the C `malloc`s its
        // `uint16_t[0x10000]` too).
        let mut out = Box::new([0u16; CURVE_TABLE_LEN]);
        for (i, slot) in out.iter_mut().enumerate() {
            let i32_ = i as i32;
            if i32_ < first_x {
                *slot = first_y as u16;
            } else if i32_ > last_x {
                *slot = last_y as u16;
            } else {
                // `int val = f * (outputRes - 1) + 0.5`: the multiply runs
                // in float, the `+ 0.5` in double, narrowed by truncation.
                let v = f64::from(
                    interpolate_val(self.kind, n, &xs, i as f32 * res, &ys, &tangents)
                        * ((CURVE_TABLE_LEN - 1) as f32),
                ) + 0.5;
                // Saturates where the C is undefined behavior (unreachable
                // for module node ranges); the clamp below is the verbatim
                // `[minY, maxY]` leg.
                let mut val = v as i32;
                if val > max_y {
                    val = max_y;
                }
                if val < min_y {
                    val = min_y;
                }
                *slot = val as u16;
            }
        }
        Ok(out)
    }

    /// Bare direct evaluation (`interpolate_set` + `interpolate_val`,
    /// `curve_tools.c:501-512`): the `dt_draw_curve_calc_value`
    /// (`draw.h:713-734`) computation without its GUI clamp. A failed set
    /// reads as `0.0`, exactly like the picker path.
    #[must_use]
    pub fn evaluate(&self, x: f32) -> f32 {
        if self.len == 0 || self.len > MAX_CURVE_NODES {
            return 0.0;
        }
        interpolate_set(self.kind, self.len, &self.xs, &self.ys).map_or(0.0, |tangents| {
            interpolate_val(self.kind, self.len, &self.xs, x, &self.ys, &tangents)
        })
    }
}

/// `d3_np_fs` (`curve_tools.c:95-132`): factor + solve, all `float`.
fn d3_np_fs(n: usize, a: &mut [f32], b: &[f32]) -> Option<Vec<f32>> {
    if n == 0 || n > MAX_CURVE_NODES {
        return None;
    }
    for i in 0..n {
        if a[1 + i * 3] == 0.0 {
            return None;
        }
    }
    let mut x = b[..n].to_vec();
    for i in 1..n {
        let xmult = a[2 + (i - 1) * 3] / a[1 + (i - 1) * 3];
        a[1 + i * 3] -= xmult * a[i * 3];
        x[i] -= xmult * x[i - 1];
    }
    x[n - 1] /= a[1 + (n - 1) * 3];
    for i in (0..n - 1).rev() {
        x[i] = (x[i] - a[(i + 1) * 3] * x[i + 1]) / a[1 + i * 3];
    }
    Some(x)
}

/// `spline_cubic_set_internal` (`curve_tools.c:245-370`). Divisions by the
/// `3.0E+00` / `6.0E+00` literals run in double, narrowed once per store.
fn spline_cubic_set_internal(
    n: usize,
    t: &[f32],
    y: &[f32],
    ibcbeg: i32,
    ybcbeg: f32,
    ibcend: i32,
    ybcend: f32,
) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if t[i + 1] <= t[i] {
            return None;
        }
    }
    let mut a = vec![0.0f32; 3 * n];
    let mut b = vec![0.0f32; n];
    if ibcbeg == 0 {
        b[0] = 0.0;
        a[1] = 1.0;
        a[3] = -1.0;
    } else if ibcbeg == 1 {
        b[0] = (y[1] - y[0]) / (t[1] - t[0]) - ybcbeg;
        a[1] = (f64::from(t[1] - t[0]) / 3.0) as f32;
        a[3] = (f64::from(t[1] - t[0]) / 6.0) as f32;
    } else if ibcbeg == 2 {
        b[0] = ybcbeg;
        a[1] = 1.0;
        a[3] = 0.0;
    } else {
        return None;
    }
    for i in 1..n - 1 {
        b[i] = (y[i + 1] - y[i]) / (t[i + 1] - t[i]) - (y[i] - y[i - 1]) / (t[i] - t[i - 1]);
        a[2 + (i - 1) * 3] = (f64::from(t[i] - t[i - 1]) / 6.0) as f32;
        a[1 + i * 3] = (f64::from(t[i + 1] - t[i - 1]) / 3.0) as f32;
        a[(i + 1) * 3] = (f64::from(t[i + 1] - t[i]) / 6.0) as f32;
    }
    if ibcend == 0 {
        b[n - 1] = 0.0;
        a[2 + (n - 2) * 3] = -1.0;
        a[1 + (n - 1) * 3] = 1.0;
    } else if ibcend == 1 {
        b[n - 1] = ybcend - (y[n - 1] - y[n - 2]) / (t[n - 1] - t[n - 2]);
        a[2 + (n - 2) * 3] = (f64::from(t[n - 1] - t[n - 2]) / 6.0) as f32;
        a[1 + (n - 1) * 3] = (f64::from(t[n - 1] - t[n - 2]) / 3.0) as f32;
    } else if ibcend == 2 {
        b[n - 1] = ybcend;
        a[2 + (n - 2) * 3] = 0.0;
        a[1 + (n - 1) * 3] = 1.0;
    } else {
        return None;
    }
    if n == 2 && ibcbeg == 0 && ibcend == 0 {
        return Some(vec![0.0, 0.0]);
    }
    d3_np_fs(n, &mut a, &b)
}

/// `spline_cubic_set` (`curve_tools.c:376-379`).
fn spline_cubic_set(n: usize, t: &[f32], y: &[f32]) -> Option<Vec<f32>> {
    spline_cubic_set_internal(n, t, y, 2, 0.0, 2, 0.0)
}

/// `monotone_hermite_set` (`curve_tools.c:393-452`): `n + 1` tangents, the
/// `fabsf(delta) < EPSILON` (`2 * FLT_MIN`) comparison in double, the
/// `3.0f / 9.0f / sqrtf` rescale in float.
fn monotone_hermite_set(n: usize, x: &[f32], y: &[f32]) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if x[i + 1] <= x[i] {
            return None;
        }
    }
    let mut delta = vec![0.0f32; n];
    let mut m = vec![0.0f32; n + 1];
    for i in 0..n - 1 {
        delta[i] = (y[i + 1] - y[i]) / (x[i + 1] - x[i]);
    }
    delta[n - 1] = delta[n - 2];
    m[0] = delta[0];
    m[n - 1] = delta[n - 1];
    for i in 1..n - 1 {
        m[i] = (delta[i - 1] + delta[i]) * 0.5;
    }
    for i in 0..n {
        if f64::from(delta[i].abs()) < 2.0 * f64::from(f32::MIN_POSITIVE) {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let alpha = m[i] / delta[i];
            let beta = m[i + 1] / delta[i];
            let tau = alpha * alpha + beta * beta;
            if tau > 9.0 {
                m[i] = 3.0 * alpha * delta[i] / tau.sqrt();
                m[i + 1] = 3.0 * beta * delta[i] / tau.sqrt();
            }
        }
    }
    Some(m)
}

/// `catmull_rom_set` (`curve_tools.c:467-499`), all `float`.
fn catmull_rom_set(n: usize, x: &[f32], y: &[f32]) -> Option<Vec<f32>> {
    if n <= 1 {
        return None;
    }
    for i in 0..n - 1 {
        if x[i + 1] <= x[i] {
            return None;
        }
    }
    let mut m = vec![0.0f32; n];
    m[0] = (y[1] - y[0]) / (x[1] - x[0]);
    for i in 1..n - 1 {
        m[i] = (y[i + 1] - y[i - 1]) / (x[i + 1] - x[i - 1]);
    }
    m[n - 1] = (y[n - 1] - y[n - 2]) / (x[n - 1] - x[n - 2]);
    Some(m)
}

/// `interpolate_set` (`curve_tools.c:501-506`) as an option: unknown kinds
/// cannot happen (typed `SplineType`), so only set failures surface.
fn interpolate_set(kind: SplineType, n: usize, x: &[f32], y: &[f32]) -> Option<Vec<f32>> {
    match kind {
        SplineType::CubicSpline => spline_cubic_set(n, x, y),
        SplineType::CatmullRom => catmull_rom_set(n, x, y),
        SplineType::MonotoneHermite => monotone_hermite_set(n, x, y),
    }
}

/// Hermite basis shared by `CATMULL_ROM` and `MONOTONE_HERMITE`
/// (`catmull_rom_val`, `curve_tools.c:527-561`). The four basis weights run
/// in double, narrowed once per store; the final blend is `float`.
fn hermite_val(n: usize, x: &[f32], xval: f32, y: &[f32], tangents: &[f32]) -> f32 {
    let mut ival = n - 2;
    for i in 0..n - 2 {
        if xval < x[i + 1] {
            ival = i;
            break;
        }
    }
    let m0 = tangents[ival];
    let m1 = tangents[ival + 1];
    let h = x[ival + 1] - x[ival];
    let dx = (xval - x[ival]) / h;
    let dx2 = dx * dx;
    let dx3 = dx * dx2;
    let h00 = (2.0f64 * f64::from(dx3) - 3.0 * f64::from(dx2) + 1.0) as f32;
    let h10 = (f64::from(dx3) - 2.0 * f64::from(dx2) + f64::from(dx)) as f32;
    let h01 = (-2.0f64 * f64::from(dx3) + 3.0 * f64::from(dx2)) as f32;
    let h11 = (f64::from(dx3) - f64::from(dx2)) as f32;
    h00 * y[ival] + h10 * h * m0 + h01 * y[ival + 1] + h11 * h * m1
}

/// `spline_cubic_val` (`curve_tools.c:619-656`). The `yval` polynomial runs
/// in double, narrowed once on return.
fn cubic_val(n: usize, t: &[f32], tval: f32, y: &[f32], ypp: &[f32]) -> f32 {
    let mut ival = n - 2;
    for i in 0..n - 1 {
        if tval < t[i + 1] {
            ival = i;
            break;
        }
    }
    let dt = tval - t[ival];
    let h = t[ival + 1] - t[ival];
    let yval = f64::from(y[ival])
        + f64::from(dt)
            * (f64::from((y[ival + 1] - y[ival]) / h)
                - (f64::from(ypp[ival + 1]) / 6.0 + f64::from(ypp[ival]) / 3.0) * f64::from(h)
                + f64::from(dt)
                    * (0.5 * f64::from(ypp[ival])
                        + f64::from(dt)
                            * (f64::from(ypp[ival + 1] - ypp[ival]) / (6.0 * f64::from(h)))));
    yval as f32
}

/// `interpolate_val` (`curve_tools.c:508-512`): unknown kinds cannot happen
/// (typed `SplineType`).
fn interpolate_val(
    kind: SplineType,
    n: usize,
    x: &[f32],
    xval: f32,
    y: &[f32],
    tangents: &[f32],
) -> f32 {
    match kind {
        SplineType::CubicSpline => cubic_val(n, x, xval, y, tangents),
        SplineType::CatmullRom | SplineType::MonotoneHermite => {
            hermite_val(n, x, xval, y, tangents)
        }
    }
}
