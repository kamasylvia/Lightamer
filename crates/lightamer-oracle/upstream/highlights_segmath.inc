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
#ifdef _DARKTABLE_RELEASE

// a faster, vectorizable version of hypotf() when we know that there
// won't be overflow, NaNs or infinities. Looses some precision for very small inputs
DT_OMP_DECLARE_SIMD()
static inline float dt_fast_hypotf(const float x, const float y)
{
  return sqrtf(x * x + y * y);
}

#else

static inline float dt_fast_hypotf(const float x, const float y)
{
  return hypotf(x, y);
}

#endif
static inline float scharr_gradient(const float *p, const int w)
{
  /** Use these as the compiler folding precision depends on math compiler flags
      and might not be exact.
      c47 = 47.0f / 255.0f, c162 = 162.0f / 255.0f
  */
  const float c47  = 0x1.79797ap-3f;
  const float c162 = 0x1.454546p-1f;
  const float gx = c47 * (p[-w-1] - p[-w+1] + p[w-1]  - p[w+1])
                + c162 * (p[-1] - p[1]);
  const float gy = c47 * (p[-w-1] - p[w-1]  + p[-w+1] - p[w+1])
                + c162 * (p[-w] - p[w]);
  return hypotf(gx, gy);
}
