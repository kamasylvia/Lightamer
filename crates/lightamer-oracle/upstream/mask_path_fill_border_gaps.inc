/**
 * fill the gap between 2 points with an arc of circle
 * this function is here because we can have gap in border, esp. if
 * the corner is very sharp. It is used for convex and concave corners,
 * overlapping segemts are cut out later.
 *
 * @param cmax the center point of the circle
 * @param bmin starting point of border
 * @param bmax ending point of border
 * @param dpoints the dynbuf where we the points are stored
 * @param dborder the dynbuf where we the border points are stored
 * @param fill_seg_indexes store the indexes of the points
 *                         added to the dynbufs
 * @param clockwise whether to turn clockwise or anti-clockwise
 * @param dense enables dense-mask guards: sweep the shorter way and
 *              skip < ~6 deg arcs
 */
static void _path_points_fill_border_gaps(float *cmax,
                                          float *bmin,
                                          float *bmax,
                                          dt_masks_dynbuf_t *dpoints,
                                          dt_masks_dynbuf_t *dborder,
                                          dt_masks_intbuf_t *fill_seg_indexes,
                                          const gboolean clockwise,
                                          const gboolean dense)
{
  // Degenerate geometry (e.g. a freshly-added node whose control points
  // coincide with its corner) can leave a border or center point unset
  // (DT_INVALID_COORDINATE == -FLT_MAX). Computing an arc through such a point
  // yields an infinite radius and an arc length `l` that saturates to INT_MAX;
  // 2*(l-1) then overflows to a negative reserve count, defeating the dynbuf
  // growth check and driving the fill loop below into an unbounded
  // out-of-bounds write. Bail out on such input.
  if(bmin[0] == DT_INVALID_COORDINATE || bmax[0] == DT_INVALID_COORDINATE
     || cmax[0] == DT_INVALID_COORDINATE)
    return;

  // we want to find the start and end angles
  double a1 = angle_2d(bmin[0], bmin[1], cmax[0], cmax[1]);
  double a2 = angle_2d(bmax[0], bmax[1], cmax[0], cmax[1]);

  if(a1 == a2) return;

  if(dense)
  {
    // dense: sweep the shorter way and skip < ~6 deg arcs. avoids
    // phantom near-2*pi wraps at corners where local geometry disagrees
    // with the global winding, plus per-node noise bumps
    if(a2 - a1 > M_PI)
      a1 += 2.0 * M_PI;
    else if(a1 - a2 > M_PI)
      a2 += 2.0 * M_PI;
    if(fabs(a2 - a1) < 0.1) return;
  }
  else
  {
    // sparse: original clockwise-based logic; keeps concave features
    if(a2 < a1 && clockwise) a2 += 2.0 * M_PI;
    if(a2 > a1 && !clockwise) a1 += 2.0 * M_PI;
  }

  // we determine start and end radius too
  const float r1 = dt_fast_hypotf(bmin[1] - cmax[1], bmin[0] - cmax[0]);
  const float r2 = dt_fast_hypotf(bmax[1] - cmax[1], bmax[0] - cmax[0]);

  // and the max length of the circle arc
  const float radius = fmaxf(r1, r2);
  // a non-finite radius would make `arc_len` saturate to INT_MAX and overflow
  // the `2*(l-1)` reserve count below; reject it defensively
  if(!isfinite(radius)) return;
  const double arc_len = (a2 > a1 ? (a2 - a1) : (a1 - a2)) * (double)radius;
  if(arc_len < 2.0 || arc_len > (double)(INT_MAX / 4)) return;
  const int l = (int)arc_len;

  // and now we add the points
  const float incra = (a2 - a1) / l;
  const float incrr = (r2 - r1) / l;
  float rr = r1 + incrr;
  float aa = a1 + incra;

  // remember the indexes of the points we add
  const int start_pt_index = dt_masks_dynbuf_position(dpoints)/2;
  dt_masks_intbuf_add_2(fill_seg_indexes, start_pt_index, start_pt_index + 2*(l-1));

  // allocate entries in the dynbufs
  float *dpoints_ptr = dt_masks_dynbuf_reserve_n(dpoints, 2*(l-1));
  float *dborder_ptr = dborder ? dt_masks_dynbuf_reserve_n(dborder, 2*(l-1)) : NULL;
  // and fill them in: the same center pos for each point in dpoints,
  //  and the corresponding border point at successive angular
  //  positions for dborder
  if(dpoints_ptr)
  {
    for(int i = 1; i < l; i++)
    {
      *dpoints_ptr++ = cmax[0];
      *dpoints_ptr++ = cmax[1];
      if(dborder_ptr)
      {
        *dborder_ptr++ = cmax[0] + rr * cosf(aa);
        *dborder_ptr++ = cmax[1] + rr * sinf(aa);
      }
      rr += incrr;
      aa += incra;
    }
  }
}
