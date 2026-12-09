static void _fill_mask(const size_t numpoints,
                       float *const bufptr,
                       const float *const points,
                       const float *const center,
                       const float a,
                       const float b,
                       const float ta,
                       const float tb,
                       const float alpha,
                       const size_t out_scale)
{
  const float a2 = a * a;
  const float b2 = b * b;
  const float ta2 = ta * ta;
  const float tb2 = tb * tb;
  const float cos_alpha = cosf(alpha);
  const float sin_alpha = sinf(alpha);

  // Determine the strength of the mask for each of the distorted
  // points.  If inside the border of the ellipse, the strength is
  // always 1.0; if outside the falloff region, it is 0.0, and in
  // between it falls off quadratically.  To compute this, we need to
  // do the equivalent of projecting the vector from the center of the
  // ellipse to the given point until it intersect the ellipse and the
  // outer edge of the falloff, respectively.  The ellipse can be
  // rotated, but we can compensate for that by applying a rotation
  // matrix for the same rotation in the opposite direction before
  // projecting the vector.
  DT_OMP_FOR()
  for(size_t i = 0; i < numpoints; i++)
    {
      const float x = points[2 * i] - center[0];
      const float y = points[2 * i + 1] - center[1];
      // find the square of the distance from the center
      const float l2 = x * x + y * y;
      const float l = sqrtf(l2);
      // normalize the point's coordinate to form a unit vector,
      // taking care not to divide by zero
      const float x_norm = l ? x / l : 0.0f;
      const float y_norm = l ? y / l : 1.0f;  // ensure we don't get 0
                                              // for both sine and
                                              // cosine below
      // apply the rotation matrix
      const float x_rot = x_norm * cos_alpha + y_norm * sin_alpha;
      const float y_rot = -x_norm * sin_alpha + y_norm * cos_alpha;
      // at this point, x_rot = cos(v) and y_rot = sin(v) since they
      // are on the unit circle; we need the squared values
      const float cosv2 = x_rot * x_rot;
      const float sinv2 = y_rot * y_rot;

      // project the rotated unit vector out to the ellipse and the
      // outer border
      const float radius2 = a2 * b2 / (a2 * sinv2 + b2 * cosv2);
      const float total2 = ta2 * tb2 / (ta2 * sinv2 + tb2 * cosv2);

      // quadratic falloff between the ellipses's radius and the
      // radius of the outside of the feathering ratio = 0.0 at the
      // outer border, >= 1.0 within the ellipse, negative outside the
      // falloff
      const float ratio = (total2 - l2) / (total2 - radius2);
      // enforce 1.0 inside the ellipse and 0.0 outside the feathering
      const float f = CLIP(ratio);
      bufptr[i << out_scale] = f * f;
    }
}

