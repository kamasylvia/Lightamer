/** get all points of the path and the border */
/** this take care of gaps and self-intersection and iop distortions */
static int _path_get_pts_border(dt_develop_t *dev,
                                dt_masks_form_t *form,
                                const int iop_order,
                                const int transf_direction,
                                dt_dev_pixelpipe_t *pipe,
                                float **points,
                                int *points_count,
                                float **border,
                                int *border_count,
                                const gboolean source)
{
  double start2 = dt_get_debug_wtime();

  const float wd = pipe->iwidth, ht = pipe->iheight;
  const guint nb = g_list_length(form->points);

  dt_masks_dynbuf_t *dpoints = NULL, *dborder = NULL, *intersections = NULL;
  dt_masks_intbuf_t *gap_fill_segs = NULL;

  *points = NULL;
  *points_count = 0;
  if(border) *border = NULL;
  if(border) *border_count = 0;

  dpoints = dt_masks_dynbuf_init(1000000, "path dpoints");
  if(dpoints == NULL) return 0;

  if(border)
  {
    dborder = dt_masks_dynbuf_init(1000000, "path dborder");
    if(dborder == NULL)
    {
      dt_masks_dynbuf_free(dpoints);
      return 0;
    }
  }

  intersections = dt_masks_dynbuf_init(10 * MAX(nb, 1), "path intersections");
  gap_fill_segs = dt_masks_intbuf_init(10 * MAX(nb, 1), "path gap_fill_segs");

  if(intersections == NULL || gap_fill_segs == NULL)
  {
    dt_masks_dynbuf_free(dpoints);
    dt_masks_dynbuf_free(dborder);

    if(intersections) dt_masks_dynbuf_free(intersections);
    if(gap_fill_segs) dt_masks_intbuf_free(gap_fill_segs);
    return 0;
  }

  // we store all points
  float dx = 0.0f, dy = 0.0f;

  if(source && nb > 0 && transf_direction != DT_DEV_TRANSFORM_DIR_ALL)
  {
    dt_masks_point_path_t *pt = form->points->data;
    dx = (pt->corner[0] - form->source[0]) * wd;
    dy = (pt->corner[1] - form->source[1]) * ht;
  }
  for(const GList *l = form->points; l; l = g_list_next(l))
  {
    const dt_masks_point_path_t *const pt = l->data;
    float *const buf = dt_masks_dynbuf_reserve_n(dpoints, 6);
    if(buf)
    {
      buf[0] = pt->ctrl1[0] * wd - dx;
      buf[1] = pt->ctrl1[1] * ht - dy;
      buf[2] = pt->corner[0] * wd - dx;
      buf[3] = pt->corner[1] * ht - dy;
      buf[4] = pt->ctrl2[0] * wd - dx;
      buf[5] = pt->ctrl2[1] * ht - dy;
    }
  }
  // for the border, we store value too
  if(dborder)
  {
    dt_masks_dynbuf_add_zeros(dborder, 6 * nb);  // need six zeros for each border point
  }

  // smoothed unit tangent per corner (chord across +/- N neighbours),
  // consumed by _path_border_get_XY. decouples the feather from local
  // per-node tangent noise on dense (AI-generated) paths. sparse masks
  // skip it to preserve manual geometry
  float *smoothed_tangents = NULL;
  if(nb >= 30)
  {
    smoothed_tangents = dt_alloc_align_float(2 * nb);
    if(smoothed_tangents)
    {
      float *corner_xy = dt_alloc_align_float(2 * nb);
      if(corner_xy)
      {
        int i = 0;
        for(const GList *l = form->points; l; l = g_list_next(l), i++)
        {
          const dt_masks_point_path_t *pt = l->data;
          corner_xy[i * 2]     = pt->corner[0] * wd - dx;
          corner_xy[i * 2 + 1] = pt->corner[1] * ht - dy;
        }
        const int N = MAX(1, (int)nb / 40);
        for(int k = 0; k < (int)nb; k++)
        {
          const int kp = (k - N + (int)nb) % (int)nb;
          const int kn = (k + N) % (int)nb;
          const float tx = corner_xy[kn * 2]     - corner_xy[kp * 2];
          const float ty = corner_xy[kn * 2 + 1] - corner_xy[kp * 2 + 1];
          const float len = sqrtf(tx * tx + ty * ty);

          // the wide chord is only a valid tangent while it still points the
          // way the path locally runs. Across a spike or notch narrower than
          // 2N corners it spans the whole feature instead, and its normal
          // then falls on the inside of one flank, dragging the border into
          // the shape. Compare it with the immediate chord and drop it there;
          // the segment falls back to the exact derivative in
          // _path_border_get_XY, which is what happened before smoothing.
          const int kp1 = (k - 1 + (int)nb) % (int)nb;
          const int kn1 = (k + 1) % (int)nb;
          const float lx = corner_xy[kn1 * 2]     - corner_xy[kp1 * 2];
          const float ly = corner_xy[kn1 * 2 + 1] - corner_xy[kp1 * 2 + 1];
          const float llen = sqrtf(lx * lx + ly * ly);
          const gboolean agrees = len > 0.0f && llen > 0.0f
            && (tx * lx + ty * ly) / (len * llen) >= 0.5f;  // within ~60 degrees

          if(agrees)
          {
            smoothed_tangents[k * 2]     = tx / len;
            smoothed_tangents[k * 2 + 1] = ty / len;
          }
          else
          {
            smoothed_tangents[k * 2]     = 0.0f;
            smoothed_tangents[k * 2 + 1] = 0.0f;
          }
        }
        dt_free_align(corner_xy);
      }
      else
      {
        dt_free_align(smoothed_tangents);
        smoothed_tangents = NULL;
      }
    }
  }

  float *border_init = dt_calloc_align_float((size_t)6 * nb);
  int cw = _path_is_clockwise(form);
  if(cw == 0) cw = -1;

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path_points init took %0.04f sec", form->name,
           dt_get_lap_time(&start2));

  // we render all segments
  const GList *form_points = form->points;
  for(int k = 0; k < nb; k++)
  {
    const int pb = dborder ? dt_masks_dynbuf_position(dborder) : 0;
    border_init[k * 6 + 2] = -pb;
    // next, wrapping around if on last element
    const GList *pt2 = g_list_next_wraparound(form_points, form->points);
    const GList *pt3 = g_list_next_wraparound(pt2, form->points);
    // kth element of form->points
    dt_masks_point_path_t *point1 = form_points->data;
    dt_masks_point_path_t *point2 = pt2->data;
    dt_masks_point_path_t *point3 = pt3->data;
    const int k1 = k;
    const int k2 = (k + 1) % (int)nb;
    const int k3 = (k + 2) % (int)nb;
    float p1[7] = { point1->corner[0] * wd - dx,
                    point1->corner[1] * ht - dy,
                    point1->ctrl2[0] * wd - dx,
                    point1->ctrl2[1] * ht - dy,
                    cw * point1->border[1] * MIN(wd, ht),
                    smoothed_tangents ? smoothed_tangents[k1 * 2]     : 0.0f,
                    smoothed_tangents ? smoothed_tangents[k1 * 2 + 1] : 0.0f };
    float p2[7] = { point2->corner[0] * wd - dx,
                    point2->corner[1] * ht - dy,
                    point2->ctrl1[0] * wd - dx,
                    point2->ctrl1[1] * ht - dy,
                    cw * point2->border[0] * MIN(wd, ht),
                    smoothed_tangents ? smoothed_tangents[k2 * 2]     : 0.0f,
                    smoothed_tangents ? smoothed_tangents[k2 * 2 + 1] : 0.0f };
    float p3[7] = { point2->corner[0] * wd - dx,
                    point2->corner[1] * ht - dy,
                    point2->ctrl2[0] * wd - dx,
                    point2->ctrl2[1] * ht - dy,
                    cw * point2->border[1] * MIN(wd, ht),
                    smoothed_tangents ? smoothed_tangents[k2 * 2]     : 0.0f,
                    smoothed_tangents ? smoothed_tangents[k2 * 2 + 1] : 0.0f };
    float p4[7] = { point3->corner[0] * wd - dx,
                    point3->corner[1] * ht - dy,
                    point3->ctrl1[0] * wd - dx,
                    point3->ctrl1[1] * ht - dy,
                    cw * point3->border[0] * MIN(wd, ht),
                    smoothed_tangents ? smoothed_tangents[k3 * 2]     : 0.0f,
                    smoothed_tangents ? smoothed_tangents[k3 * 2 + 1] : 0.0f };

    // advance form_points for next iteration so that it tracks the
    // kth element of form->points
    form_points = g_list_next(form_points);

    // and we determine all points by recursion (to be sure the
    // distance between 2 points is <=1)
    float rc[2] = { 0 }, rb[2] = { 0 };
    float bmin[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };
    float bmax[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };
    float cmin[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };
    float cmax[2] = { DT_INVALID_COORDINATE, DT_INVALID_COORDINATE };

    _path_points_recurs(p1, p2, 0.0, 1.0, cmin, cmax, bmin, bmax,
                        rc, rb, dpoints, dborder, border && (nb >= 3));

    // we check gaps in the border (sharp edges)
    if(dborder && (fabs(dt_masks_dynbuf_get(dborder, -2) - rb[0]) > 1.0f
                   || fabs(dt_masks_dynbuf_get(dborder, -1) - rb[1]) > 1.0f))
    {
      bmin[0] = dt_masks_dynbuf_get(dborder, -2);
      bmin[1] = dt_masks_dynbuf_get(dborder, -1);
    }

    dt_masks_dynbuf_add_2(dpoints, rc[0], rc[1]);

    border_init[k * 6 + 4] = dborder ? -dt_masks_dynbuf_position(dborder) : 0;

    if(dborder)
    {
      if(rb[0] == DT_INVALID_COORDINATE)
      {
        if(dt_masks_dynbuf_get(dborder, - 2) == DT_INVALID_COORDINATE)
        {
          if(dt_masks_dynbuf_position(dborder) >= 6 * nb + 4)
          {
            dt_masks_dynbuf_set(dborder, -2, dt_masks_dynbuf_get(dborder, -4));
            dt_masks_dynbuf_set(dborder, -1, dt_masks_dynbuf_get(dborder, -3));
          }
          else
          {
            // the node header, not a sample, precedes the first segment's
            // only sample: use where the next segment's border starts
            float next_c[2], next_b[2];
            _path_border_get_XY(p3, p4, 0.00001f, p3[4], next_c, next_c + 1, next_b, next_b + 1);
            dt_masks_dynbuf_set(dborder, -2, next_b[0]);
            dt_masks_dynbuf_set(dborder, -1, next_b[1]);
          }
        }
        rb[0] = dt_masks_dynbuf_get(dborder, -2);
        rb[1] = dt_masks_dynbuf_get(dborder, -1);
      }
      dt_masks_dynbuf_add_2(dborder, rb[0], rb[1]);

      (dt_masks_dynbuf_buffer(dborder))[k * 6] =
        border_init[k * 6] = (dt_masks_dynbuf_buffer(dborder))[pb];
      (dt_masks_dynbuf_buffer(dborder))[k * 6 + 1] =
        border_init[k * 6 + 1] = (dt_masks_dynbuf_buffer(dborder))[pb + 1];
    }

    // we first want to be sure that there are no gaps in border
    if(dborder && nb >= 3)
    {
      // we get the next point (start of the next segment) t=0.00001f
      // to workaround rounding effects with full optimization that
      // result in bmax[0] NOT being set to DT_INVALID_COORDINATE when
      // t=0 and the two points in p3 are identical (as is the case on
      // a control node set to sharp corner)
      _path_border_get_XY(p3, p4, 0.00001f, p3[4], cmin, cmin + 1, bmax, bmax + 1);
      if(bmax[0] == DT_INVALID_COORDINATE)
      {
        _path_border_get_XY(p3, p4, 0.00001f, p3[4], cmin, cmin + 1, bmax, bmax + 1);
      }
      // the last segment closes on the border's first valid sample,
      // which is past the first segment when that one has zero length
      if(bmax[0] == DT_INVALID_COORDINATE && k == nb - 1)
      {
        const float *const db = dt_masks_dynbuf_buffer(dborder);
        for(size_t i = 6 * nb; i < dt_masks_dynbuf_position(dborder); i += 2)
        {
          if(db[i] != DT_INVALID_COORDINATE)
          {
            bmax[0] = db[i];
            bmax[1] = db[i + 1];
            break;
          }
        }
      }
      if(bmax[0] - rb[0] > 1
         || bmax[0] - rb[0] < -1
         || bmax[1] - rb[1] > 1
         || bmax[1] - rb[1] < -1)
      {

        _path_points_fill_border_gaps(rc, rb, bmax,
                                      dpoints, dborder, gap_fill_segs,
                                      _path_is_clockwise(form),
                                      smoothed_tangents != NULL);
      }
    }
  }

  *points_count = dt_masks_dynbuf_position(dpoints) / 2;
  *points = dt_masks_dynbuf_harvest(dpoints);
  dt_masks_dynbuf_free(dpoints);

  if(dborder)
  {
    *border_count = dt_masks_dynbuf_position(dborder) / 2;
    *border = dt_masks_dynbuf_harvest(dborder);
    dt_masks_dynbuf_free(dborder);
  }

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path_points point recurs %0.04f sec",
           form->name, dt_get_lap_time(&start2));

  // we don't want the border to self-intersect
  int inter_count = 0;
  if(border)
  {

    inter_count = _path_find_self_intersection(intersections, gap_fill_segs, nb, *border, *border_count);

    // the search fills invalid samples in from valid ones. A border with
    // none, as when all nodes sit on one spot, goes onto the path, whose
    // samples match the border's one for one
    if(*points_count == *border_count)
    {
      for(int i = _nb_wctrl_points(nb); i < *border_count; i++)
      {
        if((*border)[i * 2] == DT_INVALID_COORDINATE)
        {
          (*border)[i * 2] = (*points)[i * 2];
          (*border)[i * 2 + 1] = (*points)[i * 2 + 1];
        }
      }
    }

    // a feather handle copied its segment's first sample before the
    // search filled the invalid ones in
    for(int k = 0; k < nb; k++)
    {
      if((*border)[k * 6] == DT_INVALID_COORDINATE)
      {
        const int pb = -border_init[k * 6 + 2];
        (*border)[k * 6] = (*border)[pb];
        (*border)[k * 6 + 1] = (*border)[pb + 1];
      }
    }

    dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
             "[masks %s] path_points self-intersect took %0.04f sec", form->name,
             dt_get_lap_time(&start2));
  }

  // and we transform them with all distorted modules
  if(source && transf_direction == DT_DEV_TRANSFORM_DIR_ALL)
  {
    // we transform with all distortion that happen *before* the module
    // so we have now the TARGET points in module input reference
    if(dt_dev_distort_transform_plus(dev, pipe, iop_order,
                                     DT_DEV_TRANSFORM_DIR_BACK_EXCL,
                                     *points, *points_count))
    {
      // now we move all the points by the shift
      // so we have now the SOURCE points in module input reference
      float pts[2] = { form->source[0] * wd, form->source[1] * ht };
      if(!dt_dev_distort_transform_plus(dev, pipe, iop_order,
                                        DT_DEV_TRANSFORM_DIR_BACK_EXCL, pts, 1))
        goto fail;

      dx = pts[0] - (*points)[2];
      dy = pts[1] - (*points)[3];
      float *const ptsbuf = DT_IS_ALIGNED(*points);

      DT_OMP_FOR(if(*points_count > 100))
      for(int i = 0; i < *points_count; i++)
      {
        ptsbuf[i * 2]     += dx;
        ptsbuf[i * 2 + 1] += dy;
      }

      // rotate the source outline by form->source[2] around its area centroid.
      // The centroid is rotation-invariant, so re-rotating (or rotating the
      // target, which the source geometry inherits) keeps the source in place;
      // retouch.c rotates the cloned/healed source around the centroid of the
      // rasterized mask, which approximates this outline centroid (they differ
      // only by the feather), so the overlay tracks the sampled region.
      if(!feqf(form->source[2], 0.0f, 0.01f))
      {
        // area centroid of the source = rotation pivot. The buffer starts with
        // nb*3 control-point entries (ctrl1/corner/ctrl2 per node) that are NOT
        // in boundary order, so only the dense outline that follows is a valid
        // polygon for the shoelace centroid.
        float cx = 0.0f, cy = 0.0f;
        const int off = _nb_wctrl_points(nb);
        if(*points_count - off >= 3)
          _path_centroid(&ptsbuf[off * 2], *points_count - off, 2, &cx, &cy);
        else
          _path_centroid(ptsbuf, *points_count, 2, &cx, &cy);

        const float rc = cosf(form->source[2]);
        const float rs = sinf(form->source[2]);

        DT_OMP_FOR(if(*points_count > 100))
        for(int i = 0; i < *points_count; i++)
        {
          const float rx = ptsbuf[i * 2]     - cx;
          const float ry = ptsbuf[i * 2 + 1] - cy;
          ptsbuf[i * 2]     = cx + rx * rc - ry * rs;
          ptsbuf[i * 2 + 1] = cy + rx * rs + ry * rc;
        }
      }

      // we apply the rest of the distortions (those after the module)
      // so we have now the SOURCE points in final image reference
      if(!dt_dev_distort_transform_plus(dev, pipe, iop_order,
                                        DT_DEV_TRANSFORM_DIR_FORW_INCL, *points,
                                        *points_count))
        goto fail;
    }

    dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
             "[masks %s] path_points end took %0.04f sec",
             form->name, dt_get_lap_time(&start2));

    dt_masks_dynbuf_free(intersections);
    dt_masks_intbuf_free(gap_fill_segs);

    dt_free_align(border_init);
    dt_free_align(smoothed_tangents);
    return 1;
  }
  // Note: the if(source) branch above always returns, so this is not really an else-if.
  if(dt_dev_distort_transform_plus(dev, pipe, iop_order, transf_direction,
                                        *points, *points_count))
  {
    if(!border
       || dt_dev_distort_transform_plus(dev, pipe, iop_order,
                                        transf_direction, *border, *border_count))
    {
      dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
               "[masks %s] path_points transform took %0.04f sec", form->name,
               dt_get_lap_time(&start2));

      if(border)
      {
        // we don't want to copy the falloff points
        for(int k = 0; k < nb; k++)
          for(int i = 2; i < 6; i++) (*border)[k * 6 + i] = border_init[k * 6 + i];

        // now we want to write the skipping zones
        for(int i = 0; i < inter_count; i++)
        {
          const int v = (dt_masks_dynbuf_buffer(intersections))[i * 2];
          const int w = (dt_masks_dynbuf_buffer(intersections))[ i * 2 + 1];
          if(v <= w)
          {
            (*border)[v * 2] = DT_INVALID_COORDINATE;
            (*border)[v * 2 + 1] = w;
          }
          else
          {
            if(w > _nb_wctrl_points(nb))
            {
              if(((*border)[nb * 6] == DT_INVALID_COORDINATE) && ((*border)[nb * 6 + 1] == DT_INVALID_COORDINATE))
                (*border)[nb * 6 + 1] = w;
              else if((*border)[nb * 6] == DT_INVALID_COORDINATE)
                (*border)[nb * 6 + 1] = MAX((*border)[nb * 6 + 1], w);
              else
                (*border)[nb * 6 + 1] = w;
              (*border)[nb * 6] = DT_INVALID_COORDINATE;
            }
            (*border)[v * 2] = DT_INVALID_COORDINATE;
            (*border)[v * 2 + 1] = DT_INVALID_COORDINATE;
          }
        }
      }

      dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
               "[masks %s] path_points end took %0.04f sec", form->name,
               dt_get_lap_time(&start2));

      dt_masks_dynbuf_free(intersections);
      dt_masks_intbuf_free(gap_fill_segs);
      dt_free_align(border_init);
      dt_free_align(smoothed_tangents);
      return 1;
    }
  }

  // if we failed, then free all and return
fail:
  dt_masks_dynbuf_free(intersections);
  dt_masks_intbuf_free(gap_fill_segs);
  dt_free_align(border_init);
  dt_free_align(smoothed_tangents);
  dt_free_align(*points);
  *points = NULL;
  *points_count = 0;
  if(border) dt_free_align(*border);
  if(border) *border = NULL;
  if(border) *border_count = 0;
  return 0;
}
