DT_OMP_DECLARE_SIMD()
static inline float _CLAMP(const float x, const float min, const float max)
{
  return fminf(fmaxf(x, min), max);
}
