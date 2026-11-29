#define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
static inline gboolean feqf(const float v1,
                            const float v2,
                            const float eps)
{
  return (fabsf(v1 - v2) < eps);
}
static inline float sqrf(const float a)
{
  return a * a;
}
#ifdef __FAST_MATH__

// a faster, vectorizable version of hypotf() when we know that there
// won't be overflow, NaNs or infinities. Looses some precision for very small inputs
DT_OMP_DECLARE_SIMD()
static inline float dt_fast_hypotf(const float x, const float y)
{
  return sqrtf(x * x + y * y);
}

#else // __FAST_MATH__

static inline float dt_fast_hypotf(const float x, const float y)
{
  return hypotf(x, y);
}

#endif // __FAST_MATH__
static inline float scharr_gradient(const float *p, const int w)
{
  const float gx = 47.0f / 255.0f * (p[-w-1] - p[-w+1] + p[w-1]  - p[w+1])
                + 162.0f / 255.0f * (p[-1] - p[1]);
  const float gy = 47.0f / 255.0f * (p[-w-1] - p[w-1]  + p[-w+1] - p[w+1])
                + 162.0f / 255.0f * (p[-w] - p[w]);
  return dt_fast_hypotf(gx, gy);
}
