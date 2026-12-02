static float lerp_lut(const float *const lut, const float v)
{
  // TODO: check if optimization is worthwhile!
  const float ft = CLAMPS(v * (LUT_SAMPLES - 1), 0, LUT_SAMPLES - 1);
  const int t = ft < LUT_SAMPLES - 2 ? ft : LUT_SAMPLES - 2;
  const float f = ft - t;
  const float l1 = lut[t];
  const float l2 = lut[t + 1];
  return l1 * (1.0f - f) + l2 * f;
}

// call only if sure that v<1.0
//TODO: dedup this and colorout.c
static inline float _lerp_lut(const float *const lut, const float v)
{
  const float z = MAX(v,0.0f);  // clip away negatives
  const float ft = z * (LUT_SAMPLES - 1);
  // because v<1.0, ft must be less than (LUT_SAMPLES-1), so truncating
  // will set t <= (LUT_SAMPLES-2) and thus we don't need to clamp it
  // to avoid an array overrun
  const int t = (int)ft;
  const float f = ft - t;
  const float l1 = lut[t];
  const float l2 = lut[t + 1];
  return l1 * (1.0f - f) + l2 * f;
}

static inline void _apply_tone_curves(dt_aligned_pixel_t pixel,
                                      const dt_iop_colorin_data_t *const d)
{
  if(d->hdr_transfer)
  {
    dt_hdr_decode(pixel, d->hdr_transfer);
  }
  else
  {
    // assures unbounded color management without extrapolation.  Should not be called
    // for linear profiles, as there is no need to apply a tone curve to them.
    for(int c = 0; c < 3; c++)
      if(d->lut[c][0] >= 0.0f)
      {
        if(__builtin_expect(pixel[c] < 1.0f, 1))
          pixel[c] = _lerp_lut(d->lut[c], pixel[c]);
        else
          pixel[c] = dt_iop_eval_exp(d->unbounded_coeffs[c], pixel[c]);
      }
  }
}
