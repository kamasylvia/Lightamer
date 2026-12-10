DT_OMP_DECLARE_SIMD(aligned(pixels, invert_mask: 16) uniform(parameters, invert_mask, stride))
static inline void _blendif_lch(const float *const restrict pixels,
                                float *const restrict mask,
                                const size_t stride,
                                const float *const restrict parameters,
                                const unsigned int *const restrict invert_mask)
{
  const float c_scale = 1.0f / (128.0f * M_SQRT2_F);
  for(size_t x = 0, j = 0; x < stride; x++, j += DT_BLENDIF_LAB_CH)
  {
    dt_aligned_pixel_t LCH;
    dt_Lab_2_LCH(pixels + j, LCH);
    float factor = 1.0f;
    factor *= _blendif_compute_factor(LCH[1] * c_scale, invert_mask[0], parameters);
    factor *= _blendif_compute_factor(LCH[2], invert_mask[1], parameters + DEVELOP_BLENDIF_PARAMETER_ITEMS);
    mask[x] *= factor;
  }
}
