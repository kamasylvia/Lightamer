/**
 * Find all self-intersections in a path.
 *
 * \param[in,out] inter intersections as pairs of (start, end) indexes into "border"
 * \param[in] gap_fill_segments indexes of filler arcs (start,end)
 * \param[in] nb_corners number of corners
 * \param[in] border shape border, control points first, then all points
 * \param[in] border_len number of points in "border"
 *
 * \return number of self-intersections found
 */
static int _path_find_self_intersection(dt_masks_dynbuf_t *inter,
                                        const dt_masks_intbuf_t* const gap_fill_segments,
                                        const int nb_corners,
                                        float* const border,
                                        const int border_len)
{
  if(nb_corners == 0 || border_len == 0) return 0;

  int inter_count = 0;

  const int border_first = _nb_wctrl_points(nb_corners); // index of the first non-control point
  const int nb_border_p = border_len - border_first;     // number of bp without control points

  // an invalid sample takes the place of the one before it, which for
  // the first sample is the last valid one
  int last_valid = border_len - 1;
  while(last_valid >= border_first
        && (border[last_valid * 2] == DT_INVALID_COORDINATE
            || border[last_valid * 2 + 1] == DT_INVALID_COORDINATE))
    last_valid--;
  if(last_valid < border_first) return 0;

  // we search extrema of the shape in x and y
  int xmin = INT_MAX, xmax = INT_MIN, ymin = INT_MAX, ymax = INT_MIN;
  int posextr[4] = { -1 }; // xmin,xmax,ymin,ymax
  for(int i = border_first; i < border_len; i++)
  {
    if((border[i * 2] == DT_INVALID_COORDINATE) || (border[i * 2 + 1] == DT_INVALID_COORDINATE))
    {
      const int src = i > border_first ? i - 1 : last_valid;
      border[i * 2] = border[src * 2];
      border[i * 2 + 1] = border[src * 2 + 1];
    }
    if(xmin > border[i * 2])
    {
      xmin = border[i * 2];
      posextr[0] = i;
    }
    if(xmax < border[i * 2])
    {
      xmax = border[i * 2];
      posextr[1] = i;
    }
    if(ymin > border[i * 2 + 1])
    {
      ymin = border[i * 2 + 1];
      posextr[2] = i;
    }
    if(ymax < border[i * 2 + 1])
    {
      ymax = border[i * 2 + 1];
      posextr[3] = i;
    }
  }

  // posextr[1] will be our loop start, we go from [posextr[1] to border_len) and
  // then from [border_first to posextr[1]). This makes comparing the order
  // of indexes difficult, since there is a wrap-around in the middle.
  // This is solved by introducing "_ord" variants of variables. The new
  // index range is [posextr[1] to posextr[1] + nb_border_p).
  int posextr_ord[4];
  for(int i = 0; i < 4; i++)
  {
    posextr_ord[i] = _border_index_order(posextr[i], posextr[1], nb_border_p);
  }

  const int border_last_ord = posextr_ord[1] + nb_border_p - 1;

  // *binter is a bitmap that can fit the the shape and stores ome
  // index of a point from *border per pixel. It is used to find pixels
  // that are visited twice => self-intersections.
  xmin -= 1, ymin -= 1;
  xmax += 1, ymax += 1;
  const int hb = ymax - ymin;
  const int wb = xmax - xmin;

  const size_t ss = (size_t)hb * wb;
  if(ss < 10 || hb < 0 || wb < 0) return 0;

  int *binter = dt_alloc_align_int(ss);
  if(binter == NULL) return 0;
  memset(binter, 0, sizeof(int) * ss);

  // Buffer for extra points to fill gaps between points in *border
  dt_masks_dynbuf_t *extra = dt_masks_dynbuf_init(100000, "path extra");
  if(extra == NULL)
  {
    dt_free_align(binter);
    return 0;
  }

  // We'll iterate through all border points, but we can't start at
  // border[border_first] because it may be in a self-intersected
  // section so we choose a point where we are sure there's no intersection:
  // one from border shape extrema (here x_max).
  // the border is closed: the last sample comes before the first one
  const int prev = posextr[1] > border_first ? posextr[1] - 1 : border_len - 1;
  int lastx = border[prev * 2];
  int lasty = border[prev * 2 + 1];

  for(int ii = border_first; ii < border_len; ii++)
  {
    // we want to loop from one border extremity
    // i: [posextr[1]...border_len) ... [border_first...posextr[1])
    int i = ii - border_first + posextr[1];
    if(i >= border_len) i = i - nb_border_p;

    if(inter_count >= nb_corners * 4) break;

    // we want to be sure everything is continuous
    _path_fill_gaps(lastx, lasty, border[i * 2], border[i * 2 + 1], extra);

    // extra represent all the points between the last one and the current one
    // for all the points in extra, we'll check for self-intersection
    // and "register" them in binter
    for(int j = dt_masks_dynbuf_position(extra) / 2 - 1; j >= 0; j--)
    {
      const int xx = (dt_masks_dynbuf_buffer(extra))[j * 2];
      const int yy = (dt_masks_dynbuf_buffer(extra))[j * 2 + 1];

      // check x and y: the pixel index alone can wrap into another row
      if(xx < xmin || xx >= xmax || yy < ymin || yy >= ymax)
      {
        dt_masks_dynbuf_free(extra);
        dt_free_align(binter);
        return 0;
      }
      const int pixel = (yy - ymin) * wb + (xx - xmin);
      if((xx == lastx && yy == lasty))
      {
        // we haven't move from last pixel.
        // this is not a real self-interesection, so we just update binter
        binter[pixel] = i;
        continue;
      }
      lastx = xx;
      lasty = yy;

      // we check also 2 points around to be sure catching intersection
      int v[3] = { 0 };
      v[0] = binter[pixel];
      if(xx > xmin) v[1] = binter[pixel - 1];
      if(yy > ymin) v[2] = binter[pixel - wb];

      for(int k = 0; k < 3; k++)
      {

        // Check if we have moved on from the last point
        if(v[k] == i || v[k] == i - 1) continue;

        if(v[k] == 0)
        {
          // there wasn't anything "registered" at this place in binter yet
          // we do it now
          binter[pixel] = i;
          continue;
        }

        // there's already a border point "registered" at this
        // coordinate.  so we've potentially found a
        // self-intersection portion between v[k] and i
        const int curr_start = v[k];
        const int curr_end = i;

        const int curr_start_ord = _border_index_order(curr_start, posextr[1], nb_border_p);
        const int curr_end_ord = _border_index_order(curr_end, posextr[1], nb_border_p);

        assert(curr_start != curr_end);
        assert(curr_start_ord < curr_end_ord);

        if(_check_cutable(curr_start_ord, curr_end_ord, posextr_ord, gap_fill_segments))
        {
          // we have found a self-intersection portion, between curr_start
          // and curr_end and we are sure that this portion either doesn't
          // include one of the shape extrema or it is mostly a filler
          // segment.

          if(inter_count == 0)
          {
            // we have found the first self-intersection portion

            int opt_start = curr_start;
            int opt_end = curr_end;
            // Invariant limits to keep inter consistent
            // idx1_min_ord: posextr[1] - dummy, minimum ordered index
            // idx1_max_ord: border_last_ord - dummy, maximum ordered index
            // idx2_min_ord: posextr[1] - dummy, minimum ordered index
            // idx2_max_ord: curr_end_ord - don't go beyond the current loop index
            _optimize_intersection_points(border, border_first, posextr[1], border_len, &opt_start, &opt_end,
                                          posextr[1], border_last_ord, posextr[1], curr_end_ord);

            dt_masks_dynbuf_add_2(inter, opt_start, opt_end);
            inter_count++;
            continue;
          }

          // We want to check, if the new self-intersection partially
          // or fully overlaps with any previous one.
          int prev_start;
          int prev_end;
          int prev_start_ord;
          int prev_end_ord;

          // Loop over all previously found self-intersections
          int n;
          for(n = 0; n < inter_count; n++)
          {
            prev_start = dt_masks_dynbuf_get_absolute(inter, n * 2);
            prev_end = dt_masks_dynbuf_get_absolute(inter, n * 2 + 1);

            prev_start_ord = _border_index_order(prev_start, posextr[1], nb_border_p);
            prev_end_ord = _border_index_order(prev_end, posextr[1], nb_border_p);

            assert(prev_start_ord <= prev_end_ord);
            assert(prev_end_ord <= curr_end_ord);

            if(prev_start_ord <= curr_start_ord && curr_start_ord <= prev_end_ord)
            {
              // The new self-intersection starts in a previous self-intersection,
              // there is nothing to do (the start is on a segment that does not exist,
              // so it makes no sense to cut).
              break;
            }
            if(curr_start_ord < prev_start_ord && prev_end_ord < curr_end_ord)
            {
              // The new self-intersection fully contains an old one.

              // Update the old intersection.
              // All further known intersecting segments also have to be contained
              // in this updated one.
              // Look at a segment "later" that is in the list after "prev".
              // - curr_start < prev_start < prev_end < curr_end
              // - Segment ends are monotonus: prev_end < later_end < curr_end
              // Cases for later_start:
              // if later_start < prev_start => later fully contains prev, so
              //                                prev would have been updated already
              // else "later" is contained in "curr".
              dt_masks_dynbuf_reset_position(inter, n * 2);
              inter_count = n + 1;

              int opt_start = curr_start;
              int opt_end = curr_end;

              // Invariant limits to keep inter consistent
              // idx1_min_ord: posextr[1] - dummy, minimum ordered index
              // idx1_max_ord: prev_start_ord - preserve "curr_start_ord < prev_start_ord"
              // idx2_min_ord: prev_end_ord - preserve "prev_end_ord < curr_end_ord"
              // idx2_max_ord: curr_end_ord - don't go beyond the current loop index
              _optimize_intersection_points(border, border_first, posextr[1], border_len, &opt_start, &opt_end,
                                            posextr[1], prev_start_ord, prev_end_ord, curr_end_ord);

              dt_masks_dynbuf_add_2(inter, opt_start, opt_end);

              break;
            }
          }

          if(n == inter_count // for loop did not exit with break
             && prev_end_ord < curr_start_ord)
          {
            // We have a new self-intersection that does not overlap the last one.

            int opt_start = curr_start;
            int opt_end = curr_end;

            // Invariant limits to keep inter consistent
            // idx1_min_ord: prev_end_ord - preserve "prev_end_ord < curr_start_ord"
            // idx1_max_ord: border_last_ord - dummy, maximum ordered index
            // idx2_min_ord: posextr[1] - dummy, minimum ordered index
            // idx2_max_ord: curr_end_ord - don't go beyond the current loop index
            _optimize_intersection_points(border, border_first, posextr[1], border_len, &opt_start, &opt_end,
                                          prev_end_ord, border_last_ord, posextr[1], curr_end_ord);

            dt_masks_dynbuf_add_2(inter, opt_start, opt_end);

            inter_count++;
          }
        }
      }
    }
  }

  dt_masks_dynbuf_free(extra);
  dt_free_align(binter);

  // and we return the number of self-intersection found
  return inter_count;
}
