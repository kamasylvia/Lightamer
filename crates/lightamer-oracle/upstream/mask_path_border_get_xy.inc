/**
 * Get the point of the path at pos t [0,1] AND the corresponding border point
 *
 * The border point is rad units away in the perpendicular direction. The
 * tangent used to derive that perpendicular comes from either the smoothed
 * per-corner tangent field (dense masks) or a finite-difference sample of
 * the curve (sparse masks) — see the body for the switch.
 *
 * @param seg_start segment start data, 7 floats:
 *                  [0..1] corner XY, [2..3] outgoing ctrl XY,
 *                  [4] signed border radius,
 *                  [5..6] smoothed unit tangent (0,0 if unset or rejected)
 * @param seg_end   segment end data, same layout (with incoming ctrl at [2..3])
 * @param t         position on the segment, between 0 and 1
 * @param rad       border radius at t (interpolated from the two endpoint radii)
 * @param xc        out: x coordinate of the point on the path
 * @param yc        out: y coordinate of the point on the path
 * @param xb        out: x coordinate of the point on the border
 *                  (DT_INVALID_COORDINATE if degenerate)
 * @param yb        out: y coordinate of the point on the border
 *                  (DT_INVALID_COORDINATE if degenerate)
 */
static void _path_border_get_XY(const float *seg_start,
                                const float *seg_end,
                                const float t,
                                const float rad,
                                float *xc,
                                float *yc,
                                float *xb,
                                float *yb)
{
  const float p0x = seg_start[0], p0y = seg_start[1];
  const float p1x = seg_start[2], p1y = seg_start[3];
  const float p2x = seg_end[2],   p2y = seg_end[3];
  const float p3x = seg_end[0],   p3y = seg_end[1];

  _path_get_XY(p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, t, xc, yc);

  double dx, dy;
  const gboolean have_smoothed = (seg_start[5] != 0.0f || seg_start[6] != 0.0f)
                              && (seg_end[5]   != 0.0f || seg_end[6]   != 0.0f);
  if(have_smoothed)
  {
    // slerp between smoothed per-corner tangents. keeps the vector on
    // the unit circle so the border doesn't drift mid-segment
    const double ax = (double)seg_start[5], ay = (double)seg_start[6];
    const double bx = (double)seg_end[5],   by = (double)seg_end[6];
    double dot = ax * bx + ay * by;
    if(dot > 1.0) dot = 1.0;
    else if(dot < -1.0) dot = -1.0;
    const double theta = acos(dot);
    const double sin_theta = sin(theta);
    if(sin_theta < 1e-6)
    {
      const double ti = 1.0 - (double)t;
      dx = ti * ax + (double)t * bx;
      dy = ti * ay + (double)t * by;
    }
    else
    {
      const double wa = sin((1.0 - (double)t) * theta) / sin_theta;
      const double wb = sin((double)t * theta) / sin_theta;
      dx = wa * ax + wb * bx;
      dy = wa * ay + wb * by;
    }
  }
  else if(p0x == p1x && p0y == p1y && p1x == p2x && p1y == p2y && p2x == p3x && p2y == p3y)
  {
    // a segment of zero length, as between two sharp nodes on one spot,
    // has no direction: one computed from it is rounding noise
    dx = dy = 0.0;
  }
  else
  {
    // derivative in double precision to survive rounding on sharp corners
    const double ti = 1.0 - (double)t;

    const double t_t = (double)t * t;
    const double ti_ti = ti * ti;
    const double t_ti = t * ti;

    const double a = 3.0 * ti_ti;
    const double b = 3.0 * (ti_ti - 2.0 * t_ti);
    const double c = 3.0 * (2.0 * t_ti - t_t);
    const double d = 3.0 * t_t;

    dx = -p0x * a + p1x * b + p2x * c + p3x * d;
    dy = -p0y * a + p1y * b + p2y * c + p3y * d;

    // ctrl coincides with corner (common in potrace output): fall back
    // to a finite-difference sample of the curve for a valid tangent
    if(dx == 0 && dy == 0)
    {
      const double dt = 0.1;
      float xc2, yc2;
      if((double)t + dt <= 1.0)
      {
        _path_get_XY(p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, t + (float)dt, &xc2, &yc2);
        dx = (double)xc2 - (double)*xc;
        dy = (double)yc2 - (double)*yc;
      }
      else
      {
        _path_get_XY(p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y, t - (float)dt, &xc2, &yc2);
        dx = (double)*xc - (double)xc2;
        dy = (double)*yc - (double)yc2;
      }
    }
  }

  if(dx == 0 && dy == 0)
  {
    *xb = DT_INVALID_COORDINATE;
    *yb = DT_INVALID_COORDINATE;
    return;
  }
  const double l = 1.0 / sqrt(dx * dx + dy * dy);
  *xb = (*xc) + rad * dy * l;
  *yb = (*yc) - rad * dx * l;
}
