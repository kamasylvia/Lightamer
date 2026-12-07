float *interpolate_set(int n, float x[], float y[], unsigned int type)
{
  // the type comes from stored params
  if(type >= sizeof(spline_set) / sizeof(spline_set[0])) return NULL;
  return (*spline_set[type])(n, x, y);
}

float interpolate_val(int n, float x[], float xval, float y[], float tangents[], unsigned int type)
{
  if(type >= sizeof(spline_val) / sizeof(spline_val[0])) return 0.0f;
  return (*spline_val[type])(n, x, xval, y, tangents);
}
