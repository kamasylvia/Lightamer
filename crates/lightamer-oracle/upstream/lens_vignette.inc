static void _init_vignette_spline(dt_iop_lens_data_t *d)
{
  dt_hash_t vhash = dt_hash(DT_INITHASH, &d->v_radius, 2 * sizeof(float));
  if(d->vighash == vhash) return;
  d->vighash = vhash;

  /* basic math idea from rawtherapee code */
  DT_OMP_FOR()
  for(int i = 0; i < VIGSPLINES; i++)
  {
    const double radius = (double)i / (double)(VIGSPLINES - 1);
    const double v = d->v_steepness;
    const double b = 1.0 + d->v_radius * 10.0;
    const double mul = -v / tanh (b);
    d->vigspline[i] = (float)(v + mul * tanh(b * (1.0 - radius)));
  }
}

static inline float _calc_vignette_spline(const float radius,
                                          const float *spline)
{
  if(radius >= 1.0f) return spline[VIGSPLINES-1];

  const float r = radius * (float)(VIGSPLINES - 1);
  const float frac = r - truncf(r);
  const int i = (int)r;

  const float p0 = spline[i];
  return fmaf(spline[i+1] - p0, frac, p0);
}


static void _preprocess_vignette(dt_iop_module_t *self,
                                 dt_dev_pixelpipe_iop_t *piece,
                                 const float *const data,
                                 float *vig,
                                 const dt_iop_roi_t *const roi,
                                 const gboolean mask)
{
  dt_iop_lens_data_t *d = (dt_iop_lens_data_t *)piece->data;
  _init_vignette_spline(d);

  const float w2 = 0.5f * roi->scale * piece->buf_in.width;
  const float h2 = 0.5f * roi->scale * piece->buf_in.height;
  const float inv_maxr = 1.0f / hypotf_refined(w2, h2);
  const float strength = 2.0f * d->v_strength;
  const float *spline = d->vigspline;

  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < roi->height; row++)
  {
    for(int col = 0; col < roi->width; col++)
    {
      const size_t idx = 4 * (size_t)(row * roi->width + col);
      const float dx = ((float)(roi->x + col) - w2);
      const float dy = ((float)(roi->y + row) - h2);
      const float radius = hypotf_refined(dx, dy) * inv_maxr;
      const float val = MAX(0.0f, strength * _calc_vignette_spline(radius, spline));

      for_three_channels(c)
        vig[idx + c] = (1.0f + val) * data[idx+c];

      vig[idx + 3] = mask ? val : data[idx+3];
    }
  }
}
