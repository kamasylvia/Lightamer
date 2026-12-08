DT_OMP_DECLARE_SIMD(aligned(i, o: 16))
static inline void _blend_Lab_scale(const float *i, float *o)
{
  const dt_aligned_pixel_t scale = { 1/100.0f, 1/128.0f, 1/128.0f, 1.0f };
  for_each_channel(c)
    o[c] = i[c] * scale[c];
}

DT_OMP_DECLARE_SIMD(aligned(i, o: 16))
static inline void _blend_Lab_rescale(const float *i, float *o)
{
  const dt_aligned_pixel_t scale = { 100.0f, 128.0f, 128.0f, 1.0f };
  for_each_channel(c)
    o[c] = i[c] * scale[c];
}
