static inline void mat3mulv(float *const __restrict__ dest,
                            const float *const mat,
                            const float *const __restrict__ v)
{
  for(int k = 0; k < 3; k++)
  {
    float x = 0.0f;
    for(int i = 0; i < 3; i++)
      x += mat[3 * k + i] * v[i];

    dest[k] = x;
  }
}

// multiply two 3x3 matrices
// dest needs to be different from m1 and m2
// dest = m1 * m2 in this order
DT_OMP_DECLARE_SIMD()
static inline void mat3mul(float *const __restrict__ dest,
                           const float *const __restrict__ m1,
                           const float *const __restrict__ m2)
{
  for(int k = 0; k < 3; k++)
  {
    for(int i = 0; i < 3; i++)
    {
      float x = 0.0f;
      for(int j = 0; j < 3; j++)
        x += m1[3 * k + j] * m2[3 * j + i];

      dest[3 * k + i] = x;
    }
  }
}
static inline float deg2radf(const float deg)
{
  return deg * M_PI_F / 180.f;
}
