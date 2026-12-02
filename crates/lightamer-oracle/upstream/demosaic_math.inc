static inline gboolean feqf(const float v1,
                            const float v2,
                            const float eps)
{
  return (fabsf(v1 - v2) < eps);
}
// We don't want to use the SIMD version sqf() in cases we might access unaligned memory
static inline float sqrf(const float a)
{
  return a * a;
}
static inline float mixf(const float x,
                         const float y,
                         const float a)
{
  if(a == 0.0f) return x;
  if(a == 1.0f) return y;
  return fmaf(y - x, a, x);
}
