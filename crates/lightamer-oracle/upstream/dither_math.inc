static inline gboolean dt_isnan(const float val)
{
  return isnan(val);
}
DT_OMP_DECLARE_SIMD()
static inline float dt_log2f(const float f)
{
#ifdef __GLIBC__
  return log2f(f);
#else
  return logf(f) / logf(2.0f);
#endif
}
