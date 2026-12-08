// a faster, vectorizable version of hypotf() when we know that there
// won't be overflow, NaNs or infinities. Looses some precision for very small inputs
DT_OMP_DECLARE_SIMD()
static inline float dt_fast_hypotf(const float x, const float y)
{
  return sqrtf(x * x + y * y);
}
