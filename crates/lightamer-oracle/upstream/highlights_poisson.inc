DT_OMP_DECLARE_SIMD(uniform(sigma) aligned(state:64))
static inline float poisson_noise(const float mu,
                                  const float sigma,
                                  const int flip,
                                  uint32_t state[4])
{
  // Create poissonian noise - it's just gaussian noise with Anscombe transform applied.
  const float u1 = fmaxf(xoshiro128plus(state), FLT_MIN);
  const float u2 = xoshiro128plus(state);
  const float noise = (flip) ? sqrtf(-2.0f * logf(u1)) * cosf(DT_2PI_F * u2) :
                               sqrtf(-2.0f * logf(u1)) * sinf(DT_2PI_F * u2);
  const float r = noise * sigma + 2.0f * sqrtf(fmaxf(mu + 3.f / 8.f, 0.0f));
  return (r * r - sigma * sigma) / 4.f - 3.f / 8.f;
}
