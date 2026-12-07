static inline void dt_draw_curve_smaple_values(dt_draw_curve_t *c,
                                               const float min,
                                               const float max,
                                               const int res,
                                               float *x,
                                               float *y)
{
  if(x)
  {
    DT_OMP_FOR()
    for(int k = 0; k < res; k++)
      x[k] = k * (1.0f / res);
  }
  if(y)
  {
    DT_OMP_FOR()
    for(int k = 0; k < res; k++)
      y[k] = min + (max - min) * c->csample.m_Samples[k] * (1.0f / 0x10000);
  }
}

static inline void dt_draw_curve_calc_values(dt_draw_curve_t *c,
                                             const float min,
                                             const float max,
                                             const int res,
                                             float *x,
                                             float *y)
{
  c->csample.m_samplingRes = res;
  c->csample.m_outputRes = 0x10000;
  CurveDataSample(&c->c, &c->csample);
  dt_draw_curve_smaple_values(c, min, max, res, x, y);
}
