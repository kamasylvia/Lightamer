static gboolean _path_is_clockwise(dt_masks_form_t *form)
{
  if(!g_list_shorter_than(form->points,3)) // if we have at least three points...
  {
    float sum = 0.0f;
    for(const GList *form_points = form->points;
        form_points;
        form_points = g_list_next(form_points))
    {
      // next, wrapping around if on last elt
      const GList *next = g_list_next_wraparound(form_points, form->points);
      // kth element of form->points
      dt_masks_point_path_t *point1 = form_points->data;
      dt_masks_point_path_t *point2 = next->data;
      sum += (point2->corner[0] - point1->corner[0])
        * (point2->corner[1] + point1->corner[1]);
    }
    return (sum < 0);
  }
  // return dummy answer
  return TRUE;
}
