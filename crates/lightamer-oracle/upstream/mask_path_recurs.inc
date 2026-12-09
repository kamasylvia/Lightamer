static inline
float _smoothstep(const float p1, const float p2, const float t)
{
  return p1 + (p2 - p1) * t * t * (3.0 - 2.0 * t);
}

/** recursive function to get all points of the path AND all point of the border */
/** the function take care to avoid big gaps between points */
static void _path_points_recurs(float *p1,
                                float *p2,
                                const double tmin,
                                const double tmax,
                                float *path_min,
                                float *path_max,
                                float *border_min,
                                float *border_max,
                                float *rpath,
                                float *rborder,
                                dt_masks_dynbuf_t *dpoints,
                                dt_masks_dynbuf_t *dborder,
                                const int withborder)
{
  // we calculate points if needed
  // Caveat: When the border distance changes by a lot, the resulting border
  //         that is offset from the bezier curve can make strange bends.
  if(path_min[0] == DT_INVALID_COORDINATE)
  {
    _path_border_get_XY(p1, p2, tmin,
                        _smoothstep(p1[4], p2[4], tmin),
                        path_min, path_min + 1,
                        border_min, border_min + 1);
  }
  if(path_max[0] == DT_INVALID_COORDINATE)
  {
    _path_border_get_XY(p1, p2, tmax,
                        _smoothstep(p1[4], p2[4], tmax),
                        path_max, path_max + 1,
                        border_max, border_max + 1);
  }
  // are the points near ?
  if((tmax - tmin < 0.0001)
     || ((int)path_min[0] - (int)path_max[0] < 1
         && (int)path_min[0] - (int)path_max[0] > -1
         && (int)path_min[1] - (int)path_max[1] < 1
         && (int)path_min[1] - (int)path_max[1] > -1
         && (!withborder
             || ((int)border_min[0] - (int)border_max[0] < 1
                 && (int)border_min[0] - (int)border_max[0] > -1
                 && (int)border_min[1] - (int)border_max[1] < 1
                 && (int)border_min[1] - (int)border_max[1] > -1))))
  {
    dt_masks_dynbuf_add_2(dpoints, path_max[0], path_max[1]);
    rpath[0] = path_max[0];
    rpath[1] = path_max[1];

    if(withborder)
    {
      dt_masks_dynbuf_add_2(dborder, border_max[0], border_max[1]);
      rborder[0] = border_max[0];
      rborder[1] = border_max[1];
    }
    return;
  }

  // we split in two part
  double tx = (tmin + tmax) / 2.0;
  float c[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };
  float b[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };
  float rc[2] = { 0 }, rb[2] = { 0 };
  _path_points_recurs(p1, p2, tmin, tx, path_min, c, border_min, b, rc, rb,
                      dpoints, dborder, withborder);
  _path_points_recurs(p1, p2, tx, tmax, rc, path_max, rb,
                      border_max, rpath, rborder, dpoints, dborder, withborder);
}
