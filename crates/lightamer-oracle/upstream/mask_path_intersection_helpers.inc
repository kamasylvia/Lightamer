static inline
float _dist_squared_2d(const float x1, const float y1, const float x2, const float y2)
{
  return (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2);
}

/* Border point indexes are in range [min, max), indexes >= max are
   wrapped around */
static inline
int _border_index_wrap_around(const int min, const int max, const int idx)
{
  return ((idx - min) % (max - min)) + min;
}

/* Bring border point indexes into a consistent order for comparison,
   despite the wrap-around. */
static inline
int _border_index_order(const int index, const int wrap_index, const int offset)
{
  return index >= wrap_index ? index : index + offset;
}

/**
 * Part of intersection point optimization.
 * Check if one of the neighbors of idx_target is closer to idx_source
 * than idx_target itself.
 *
 * @param border array of points which make up the border
 * @param border_first start index of the border
 * @param border_last end index of the border
 * @param idx_fixed index of the fixed point
 * @param idx_optimize index of the point to optimize
 *
 * @return index of the point in the border which is closer to idx_fixed
 *
 * This function does not optimize across border_wrap.
 */
static inline
int _find_closer_point(const float* const border,
                       const int border_first,
                       const int border_last,
                       const int idx_fixed,
                       const int idx_optimize)
{
  float min_dist = _dist_squared_2d(border[idx_fixed * 2], border[idx_fixed * 2 + 1],
                                   border[idx_optimize * 2], border[idx_optimize * 2 + 1]);
  int min_idx = idx_optimize;

  int neighbors[] = { _border_index_wrap_around(border_first, border_last, idx_optimize - 1),
                      _border_index_wrap_around(border_first, border_last, idx_optimize + 1) };

  for(int i = 0; i < 2; i++)
  {
    const float dist = _dist_squared_2d(border[neighbors[i] * 2], border[neighbors[i] * 2 + 1],
                                  border[idx_fixed * 2], border[idx_fixed * 2 + 1]);
    if(dist < min_dist)
    {
      min_dist = dist;
      min_idx = neighbors[i];
    }
  }

  return min_idx;
}


/**
 * Optimize to find closer intersection points.
 *
 * Does not optimize acress border_wrap.
 * Preserves bounds on both sides, so the order of intersections in
 * find_intersection will not be messed up.
 *
 * @param border the border array
 * @param border_first the first point index in the border array
 * @param border_wrap the rightmost point in the shape (start of find_intersection)
 * @param border_last the last index in the border array
 * @param idx1 a pointer to the index of the first intersection point
 * @param idx2 a pointer to the index of the second intersection point
 * @param idx1_min_ord the ordered minimum index for the first intersection point
 * @param idx1_max_ord the ordered maximum index for the first intersection point
 * @param idx2_min_ord the ordered minimum index for the second intersection point
 * @param idx2_max_ord the ordered maximum index for the second intersection point
 */
static void _optimize_intersection_points(const float* const border,
                                          const int border_first,
                                          const int border_wrap,
                                          const int border_last,
                                          int *idx1,
                                          int *idx2,
                                          const int idx1_min_ord,
                                          const int idx1_max_ord,
                                          const int idx2_min_ord,
                                          const int idx2_max_ord)
{
  const int MAX_ITER = 20;
  int iter = 0;
  int new_idx1, new_idx2, new_idx1_ord, new_idx2_ord;
  gboolean idx1_updated;

  const int nb_border_p = border_last - border_first;

  // idx1, idx2 may have been wrapped around, ensure correct order
  const int idx1_ord = _border_index_order(*idx1, border_wrap, nb_border_p);
  const int idx2_ord = _border_index_order(*idx2, border_wrap, nb_border_p);

  // Don't optimize segments that are very short.
  // Also make sure the resulting intersection is not length <= 0.
  // (We move at most by 1 point per iteration on each side.)
  if(idx1_ord + 2 * (MAX_ITER + 1) > idx2_ord) return;

  // In the optimization loop, we take turns, trying to move point 1
  // and then point 2. We stop, if we make no progress during an
  // iteration, or when we have reached MAX_ITER.
  while(iter < MAX_ITER)
  {

    // Optimize point 1
    new_idx1 = _find_closer_point(border, border_first, border_last, *idx2, *idx1);

    if((*idx1 >= border_wrap) != (new_idx1 >= border_wrap))
    {
      new_idx1 = *idx1; // revert, don't move a point across border_wrap
    }

    new_idx1_ord = _border_index_order(new_idx1, border_wrap, nb_border_p);
    if((new_idx1_ord < idx1_min_ord) || (new_idx1_ord > idx1_max_ord))
    {
      new_idx1 = *idx1; // revert, don't move a point out of bounds
    }

    if(new_idx1 != *idx1)
    {
      *idx1 = new_idx1;
      idx1_updated = TRUE;
    }
    else
    {
      idx1_updated = FALSE;
    }

    // Optimize point 2
    new_idx2 = _find_closer_point(border, border_first, border_last, *idx1, *idx2);

    if((*idx2 >= border_wrap) != (new_idx2 >= border_wrap))
    {
      new_idx2 = *idx2; // revert, don't move a point across border_wrap
    }

    new_idx2_ord = _border_index_order(new_idx2, border_wrap, nb_border_p);
    if((new_idx2_ord < idx2_min_ord) || (new_idx2_ord > idx2_max_ord))
    {
      new_idx2 = *idx2; // revert, don't move a point out of bounds
    }

    if(new_idx2 != *idx2)
    {
      *idx2 = new_idx2;
    }
    else
    {
      if(!idx1_updated) break; // Optimization tried both sides and did not find an improvement.
    };

    iter++;
  }
}


/**
 * In general we don't want to cut out intersecting segments that
 * go "outside" of the shape, only loops that go "inside". We test
 * for this by making sure that the segment does not contain the
 * index of any extremum.
 * However the circles created by _path_points_fill_border_gaps
 * may weirdly loop around concave control points, so we make an
 * exception and cut them, even if they contain an extremum.
 *
 * @param seg_start the start of the potential segment to cut
 * @param seg_end the end of the segment
 * @param extrema_ord the 4 extrema of the shape in order
 * @param gap_fill_segments filler segments that can be cut,
 *                          even if containing extrema
 *
 * @return true if the segment can be cut out
 */
static gboolean _check_cutable(const int seg_start,
                               const int seg_end,
                               const int* const extrema_ord,
                               const dt_masks_intbuf_t* const gap_fill_segments)
{

  // Relative amount of fill points that make it acceptable
  // to cut out the segment. This parameter can be tweaked.
  const float FILL_POINT_CUT_RATIO = 0.5f;
  const float seg_len = seg_end - seg_start;
  float fill_len = 0.0f;

  for(int i=0; i < gap_fill_segments->pos; i+=2)
  {
    const int fill_start = gap_fill_segments->buffer[i];
    const int fill_end   = gap_fill_segments->buffer[i+1];

    if(fill_end >= seg_start && fill_start <= seg_end)
    {
      fill_len += MIN(seg_end, fill_end) - MAX(seg_start, fill_start);
    }
  }
  if((fill_len / seg_len) > FILL_POINT_CUT_RATIO)
  {
    return TRUE;
  }

  // This is not a segment that mostly consists of fill points, but it
  // can still be cut, if it does not contain an extremum.
  for(int i=0; i<4; i++)
  {
    if(seg_start < extrema_ord[i] && extrema_ord[i] < seg_end)
    {
      return FALSE;
    }
  }

  return TRUE;
}
