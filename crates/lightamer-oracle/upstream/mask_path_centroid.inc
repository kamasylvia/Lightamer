// Polygon area centroid (shoelace) of `n` points stored with the given stride
// (number of floats between consecutive points; 2 for a packed x,y array). The
// area centroid is rotation-invariant (rotating the shape about it leaves it
// fixed), which is exactly what the clone/heal source rotation needs: a
// bounding-box center would shift every time the shape is re-rotated and make
// the source drift. Falls back to the arithmetic mean for a degenerate
// (near-zero-area) polygon.
static void _path_centroid(const float *const pts,
                           const int n,
                           const int stride,
                           float *const ox,
                           float *const oy)
{
  double a = 0.0, cx = 0.0, cy = 0.0, mx = 0.0, my = 0.0;
  for(int i = 0; i < n; i++)
  {
    const int j = (i + 1) % n;
    const double xi = pts[i * stride], yi = pts[i * stride + 1];
    const double xj = pts[j * stride], yj = pts[j * stride + 1];
    const double cr = xi * yj - xj * yi;
    a += cr;
    cx += (xi + xj) * cr;
    cy += (yi + yj) * cr;
    mx += xi;
    my += yi;
  }
  if(fabs(a) > 1e-9)
  {
    *ox = (float)(cx / (3.0 * a));
    *oy = (float)(cy / (3.0 * a));
  }
  else if(n > 0)
  {
    *ox = (float)(mx / n);
    *oy = (float)(my / n);
  }
}
