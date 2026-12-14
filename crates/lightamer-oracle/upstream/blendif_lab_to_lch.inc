DT_OMP_DECLARE_SIMD()
static inline void dt_Lab_2_LCH(const dt_aligned_pixel_t Lab, dt_aligned_pixel_t LCH)
{
  float var_H = atan2f(Lab[2], Lab[1]);

  if(var_H > 0.0f)
    var_H = var_H / DT_2PI_F;
  else
    var_H = 1.0f - fabsf(var_H) / DT_2PI_F;

  LCH[0] = Lab[0];
  LCH[1] = dt_fast_hypotf(Lab[1], Lab[2]);
  LCH[2] = var_H;
}
