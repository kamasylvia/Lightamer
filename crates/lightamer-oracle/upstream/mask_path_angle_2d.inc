/**
 * Angle between the line (x_ref, y_ref) -> (x1, y1) and the x-axis.
 *
 * @param[in] x1 x coordinate of the first point
 * @param[in] y1 y coordinate of the first point
 * @param[in] x_ref x coordinate of the reference point
 * @param[in] y_ref y coordinate of the reference point
 *
 * @return The angle in radians between the two points.
 */
static inline
float angle_2d(const float x1, const float y1, const float x_ref, const float y_ref)
{
  return atan2f(y1 - y_ref, x1 - x_ref);
}
