static inline void dt_vector_min(dt_aligned_pixel_t min,
                                 const dt_aligned_pixel_t v1,
                                 const dt_aligned_pixel_t v2)
{
#ifdef __SSE__
  *((__m128*)min) = _mm_min_ps(*((__m128*)v1), *((__m128*)v2));
#else
  for_four_channels(c)
    min[c] = MIN(v1[c], v2[c]);
#endif
}

static inline void dt_vector_max(dt_aligned_pixel_t max,
                                 const dt_aligned_pixel_t v1,
                                 const dt_aligned_pixel_t v2)
{
#ifdef __SSE__
  *((__m128*)max) = _mm_max_ps(*((__m128*)v1), *((__m128*)v2));
#else
  for_four_channels(c)
    max[c] = MAX(v1[c], v2[c]);
#endif
}

static inline void dt_vector_max_nan(dt_aligned_pixel_t max,
                                     const dt_aligned_pixel_t v1,
                                     const dt_aligned_pixel_t v2)
{
  for_four_channels(c)
    max[c] = fmaxf(v1[c], v2[c]);
}
static inline void dt_vector_mul(dt_aligned_pixel_t result,
                                 const dt_aligned_pixel_t v1,
                                 const dt_aligned_pixel_t v2)
{
  for_four_channels(c, aligned(result,v1,v2))
    result[c] = v1[c] * v2[c];
}

static inline void dt_vector_mul1(dt_aligned_pixel_t result,
                                  const dt_aligned_pixel_t in,
                                  const float scale)
{
  for_four_channels(c, aligned(result,in))
    result[c] = in[c] * scale;
}

static inline void dt_vector_div(dt_aligned_pixel_t result,
                                 const dt_aligned_pixel_t v1,
                                 const dt_aligned_pixel_t v2)
{
  for_four_channels(c, aligned(result,v1,v2))
    result[c] = v1[c] / v2[c];
}

static inline void dt_vector_div1(dt_aligned_pixel_t result,
                                  const dt_aligned_pixel_t in,
                                  const float divisor)
{
  for_four_channels(c, aligned(result,in))
    result[c] = in[c] / divisor;
}

static inline float dt_vector_channel_max(const dt_aligned_pixel_t pixel)
{
  const dt_aligned_pixel_t swapRG = { pixel[1], pixel[0], pixel[2], pixel[3] };
  const dt_aligned_pixel_t swapRB = { pixel[2], pixel[1], pixel[0], pixel[3] };
  dt_aligned_pixel_t maximum;
  for_each_channel(c)
    maximum[c] = MAX(MAX(pixel[c], swapRG[c]), swapRB[c]);
  return maximum[0];
}

static inline void dt_vector_clip(dt_aligned_pixel_t values)
{
  static const dt_aligned_pixel_t zero = { 0.0f, 0.0f, 0.0f, 0.0f };
  static const dt_aligned_pixel_t one = { 1.0f, 1.0f, 1.0f, 1.0f };
  dt_vector_max(values, values, zero);
  dt_vector_min(values, values, one);
}

static inline void dt_vector_clipneg(dt_aligned_pixel_t values)
{
  static const dt_aligned_pixel_t zero = { 0.0f, 0.0f, 0.0f, 0.0f };
  dt_vector_max(values, values, zero);
}

static inline void dt_vector_clipneg_nan(dt_aligned_pixel_t values)
{
  static const dt_aligned_pixel_t zero = { 0.0f, 0.0f, 0.0f, 0.0f };
  dt_vector_max_nan(values, values, zero);
}
