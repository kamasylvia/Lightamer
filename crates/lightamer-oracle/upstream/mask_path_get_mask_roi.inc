// build a stamp which can be combined with other shapes in the same group
// prerequisite: 'buffer' is all zeros, unless extent is given
static int _path_get_mask_roi(const dt_iop_module_t *const module,
                              const dt_dev_pixelpipe_iop_t *const piece,
                              dt_masks_form_t *const form,
                              const dt_iop_roi_t *roi,
                              float *buffer,
                              dt_masks_extent_t *const extent)
{
  if(!module) return 0;
  double start = dt_get_debug_wtime();
  double start2 = 0.0;

  const int px = roi->x;
  const int py = roi->y;
  const int width = roi->width;
  const int height = roi->height;
  const float scale = roi->scale;

  // we need to take care of four different cases:
  // 1) path and feather are outside of roi
  // 2) path is outside of roi, feather reaches into roi
  // 3) roi lies completely within path
  // 4) all other situations :)
  int path_in_roi = 0;
  int feather_in_roi = 0;
  int path_encircles_roi = 0;

  // we get buffers for all points
  float *points = NULL, *border = NULL;
  int points_count = 0, border_count = 0;
  if(!_path_get_pts_border(module->dev, form, module->iop_order,
                           DT_DEV_TRANSFORM_DIR_BACK_INCL, piece->pipe,
                           &points, &points_count,
                           &border, &border_count, FALSE) || (points_count <= 2))
  {
    dt_free_align(points);
    dt_free_align(border);
    return 0;
  }

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path points took %0.04f sec",
           form->name, dt_get_lap_time(&start));
  start2 = start;

  const guint nb_corner = g_list_length(form->points);

  // we shift and scale down path and border
  for(int i = _nb_wctrl_points(nb_corner); i < border_count; i++)
  {
    const float xx = border[2 * i];
    const float yy = border[2 * i + 1];
    if(xx == DT_INVALID_COORDINATE)
    {
      if(yy == DT_INVALID_COORDINATE) break; // that means we have to skip the end of the border path
      i = yy - 1;
      continue;
    }
    border[2 * i] = xx * scale - px;
    border[2 * i + 1] = yy * scale - py;
  }
  for(int i = _nb_wctrl_points(nb_corner); i < points_count; i++)
  {
    const float xx = points[2 * i];
    const float yy = points[2 * i + 1];
    points[2 * i] = xx * scale - px;
    points[2 * i + 1] = yy * scale - py;
  }

  // now check if path is at least partially within roi
  for(int i = _nb_wctrl_points(nb_corner); i < points_count; i++)
  {
    const int xx = points[i * 2];
    const int yy = points[i * 2 + 1];

    if(xx > 1 && yy > 1 && xx < width - 2 && yy < height - 2)
    {
      path_in_roi = 1;
      break;
    }
  }

  // if not this still might mean that path fully encircles roi -> we
  // need to check that
  if(!path_in_roi)
  {
    int nb = 0;
    int last = -9999;
    const int x = width / 2;
    const int y = height / 2;

    for(int i = _nb_wctrl_points(nb_corner); i < points_count; i++)
    {
      const int yy = (int)points[2 * i + 1];
      if(yy != last && yy == y)
      {
        if(points[2 * i] > x) nb++;
      }
      last = yy;
    }
    // if there is an uneven number of intersection points roi lies
    // within path
    if(nb & 1)
    {
      path_in_roi = 1;
      path_encircles_roi = 1;
    }
  }

  // now check if feather is at least partially within roi
  for(int i = _nb_wctrl_points(nb_corner); i < border_count; i++)
  {
    const float xx = border[i * 2];
    const float yy = border[i * 2 + 1];
    if(xx == DT_INVALID_COORDINATE)
    {
      if(yy == DT_INVALID_COORDINATE) break; // that means we have to skip the end of the border path
      i = yy - 1;
      continue;
    }
    if(xx > 1 && yy > 1 && xx < width - 2 && yy < height - 2)
    {
      feather_in_roi = 1;
      break;
    }
  }

  // if path and feather completely lie outside of roi -> we're
  // done/mask remains empty
  if(!path_in_roi && !feather_in_roi)
  {
    dt_free_align(points);
    dt_free_align(border);
    if(extent) *extent = (dt_masks_extent_t){ 0, 0, 0, 0 };
    return 1;
  }

  // now get min/max values
  float xmin, xmax, ymin, ymax;
  _path_bounding_box_raw(points, border, nb_corner, points_count, border_count,
                         &xmin, &xmax, &ymin, &ymax);

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path_fill min max took %0.04f sec", form->name,
           dt_get_lap_time(&start2));

  if(extent)
  {
    // what the fills below write: the path and its feather, plus the pixel
    // either side that the falloff adds against rounding gaps
    const int x0 = CLAMP(floorf(xmin) - 3.0f, 0.0f, (float)width);
    const int y0 = CLAMP(floorf(ymin) - 3.0f, 0.0f, (float)height);
    const int x1 = CLAMP(ceilf(xmax) + 4.0f, (float)x0, (float)width);
    const int y1 = CLAMP(ceilf(ymax) + 4.0f, (float)y0, (float)height);
    DT_OMP_FOR()
    for(int y = y0; y < y1; y++)
      memset(buffer + (size_t)y * width + x0, 0, sizeof(float) * (x1 - x0));
    *extent = (dt_masks_extent_t){ x0, y0, x1, y1 };
  }

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path_fill clear mask took %0.04f sec", form->name,
           dt_get_lap_time(&start2));

  // deal with path if it does not lie outside of roi
  if(path_in_roi)
  {
    // second copy of path which we can modify when cropping to roi
    float *cpoints = dt_alloc_align_float((size_t)2 * points_count);
    if(cpoints == NULL)
    {
      dt_free_align(points);
      dt_free_align(border);
      return 0;
    }
    memcpy(cpoints, points, sizeof(float) * 2 * points_count);

    // now we clip cpoints to roi -> catch special case when roi lies
    // completely within path.  dirty trick: we allow path to extend
    // one pixel beyond height-1. this avoids need of special handling
    // of the last roi line in the following edge-flag polygon fill
    // algorithm.
    const int crop_success = _path_crop_to_roi(cpoints + 2 * _nb_wctrl_points(nb_corner),
                                               points_count - _nb_wctrl_points(nb_corner),
                                               0,
                                               width - 1,
                                               0,
                                               height);
    path_encircles_roi = path_encircles_roi || !crop_success;

    dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
             "[masks %s] path_fill crop to roi took %0.04f sec", form->name,
             dt_get_lap_time(&start2));

    if(path_encircles_roi)
    {
      // roi lies completely within path
      for(size_t k = 0; k < (size_t)width * height; k++)
        buffer[k] = 1.0f;
      if(extent) *extent = (dt_masks_extent_t){ 0, 0, width, height };
    }
    else
    {
      // all other cases

      // edge-flag polygon fill: we write all the point around the path into the buffer
      float xlast = cpoints[(points_count - 1) * 2];
      float ylast = cpoints[(points_count - 1) * 2 + 1];

      for(int i = _nb_wctrl_points(nb_corner); i < points_count; i++)
      {
        float xstart = xlast;
        float ystart = ylast;

        float xend = xlast = cpoints[i * 2];
        float yend = ylast = cpoints[i * 2 + 1];

        if(ystart > yend)
        {
          float tmp;
          tmp = ystart, ystart = yend, yend = tmp;
          tmp = xstart, xstart = xend, xend = tmp;
        }

        // we don't need special handling of ystart==yend
        // as following loop will take care
        const float m = (xstart - xend) / (ystart - yend);

        for(int yy = (int)ceilf(ystart);
            (float)yy < yend;
            yy++) // this would normally never touch the last roi line
                  // => see comment further above
        {
          const float xcross = xstart + m * (yy - ystart);

          int xx = floorf(xcross);
          if((float)xx + 0.5f <= xcross)
            xx++;

          if(xx < 0 || xx >= width || yy < 0 || yy >= height)
            continue; // sanity check just to be on the safe side

          const size_t index = (size_t)yy * width + xx;

          buffer[index] = 1.0f - buffer[index];
        }
      }

      dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
               "[masks %s] path_fill draw path took %0.04f sec", form->name,
               dt_get_lap_time(&start2));

      // we fill the inside plain
      // we don't need to deal with parts of shape outside of roi
      const int xxmin = MAX(xmin, 0);
      const int xxmax = MIN(xmax, width - 1);
      const int yymin = MAX(ymin, 0);
      const int yymax = MIN(ymax, height - 1);

      DT_OMP_FOR_CAP_THREADS(MIN(8, dt_get_num_threads()), )
      for(int yy = yymin; yy <= yymax; yy++)
      {
        int state = 0;
        for(int xx = xxmin; xx <= xxmax; xx++)
        {
          const size_t index = (size_t)yy * width + xx;
          const float v = buffer[index];
          if(v > 0.5f) state = !state;
          if(state) buffer[index] = 1.0f;
        }
      }

      dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
               "[masks %s] path_fill fill plain took %0.04f sec", form->name,
               dt_get_lap_time(&start2));
    }
    dt_free_align(cpoints);
  }

  // deal with feather if it does not lie outside of roi
  if(!path_encircles_roi)
  {
    int *dpoints = dt_alloc_align_int(4 * border_count);
    if(dpoints == NULL)
    {
      dt_free_align(points);
      dt_free_align(border);
      return 0;
    }

    int dindex = 0;
    int p0[2], p1[2];
    float pf1[2];
    int last0[2] = { -100, -100 };
    int last1[2] = { -100, -100 };
    int next = 0;
    for(int i = _nb_wctrl_points(nb_corner); i < border_count; i++)
    {
      p0[0] = floorf(points[i * 2] + 0.5f);
      p0[1] = ceilf(points[i * 2 + 1]);
      if(next > 0)
      {
        p1[0] = pf1[0] = border[next * 2];
        p1[1] = pf1[1] = border[next * 2 + 1];
      }
      else
      {
        p1[0] = pf1[0] = border[i * 2];
        p1[1] = pf1[1] = border[i * 2 + 1];
      }

      // now we check p1 value to know if we have to skip a part
      if(next == i) next = 0;
      while(pf1[0] == DT_INVALID_COORDINATE)
      {
        if(pf1[1] == DT_INVALID_COORDINATE)
          next = i - 1;
        else
          next = p1[1];
        p1[0] = pf1[0] = border[next * 2];
        p1[1] = pf1[1] = border[next * 2 + 1];
      }

      // and we draw the falloff
      if(last0[0] != p0[0]
         || last0[1] != p0[1]
         || last1[0] != p1[0]
         || last1[1] != p1[1])
      {
        dpoints[dindex] = p0[0];
        dpoints[dindex + 1] = p0[1];
        dpoints[dindex + 2] = p1[0];
        dpoints[dindex + 3] = p1[1];
        dindex += 4;

        last0[0] = p0[0];
        last0[1] = p0[1];
        last1[0] = p1[0];
        last1[1] = p1[1];
      }
    }

    DT_OMP_FOR()
    for(int n = 0; n < dindex; n += 4)
      _path_falloff_roi(buffer, dpoints + n, dpoints + n + 2, width, height);

    dt_free_align(dpoints);

    dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
             "[masks %s] path_fill fill falloff took %0.04f sec", form->name,
             dt_get_lap_time(&start2));
  }

  dt_free_align(points);
  dt_free_align(border);

  dt_print(DT_DEBUG_MASKS | DT_DEBUG_PERF,
           "[masks %s] path fill buffer took %0.04f sec", form->name,
           dt_get_lap_time(&start));

  return 1;
}
