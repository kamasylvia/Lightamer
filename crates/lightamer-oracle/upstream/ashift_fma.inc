// normalized product of two 3x1 vectors
// dst needs to be different from v1 and v2
// same accumulation order and fma as the ashift OpenCL kernels, so both sides round identically
static inline void _mat3mulv_fma(float *dst, const float *const mat, const float *const v)
{
  for(int i = 0; i < 3; i++)
  {
    dst[i] = 0.0f;
    for(int j = 0; j < 3; j++) dst[i] = fmaf(mat[3 * i + j], v[j], dst[i]);
  }
}
