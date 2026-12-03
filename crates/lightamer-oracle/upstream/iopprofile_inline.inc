DT_OMP_DECLARE_SIMD(aligned(lut:64))
static inline float extrapolate_lut(const float *const lut,
                                    const float v,
                                    const int lutsize)
{
  // TODO: check if optimization is worthwhile!
  const float ft = CLAMPS(v * (lutsize - 1), 0, lutsize - 1);
  const int t = (ft < lutsize - 2) ? ft : lutsize - 2;
  const float f = ft - t;
  const float l1 = lut[t];
  const float l2 = lut[t + 1];
  return mixf(l1, l2, f);
}


DT_OMP_DECLARE_SIMD()
static inline float eval_exp(const float coeff[3],
                             const float x)
{
  return coeff[1] * powf(x * coeff[0], coeff[2]);
}


DT_OMP_DECLARE_SIMD(
  aligned(rgb_in, rgb_out, unbounded_coeffs:16)
  aligned(lut:64)
  uniform(rgb_in, rgb_out, unbounded_coeffs, lut))
static inline void dt_ioppr_apply_trc(const dt_aligned_pixel_t rgb_in,
                                      dt_aligned_pixel_t rgb_out,
                                      float *const lut[3],
                                      const float unbounded_coeffs[3][3],
                                      const int lutsize)
{
  for(int c = 0; c < 3; c++)
  {
    rgb_out[c] = (lut[c][0] >= 0.0f)
      ? ((rgb_in[c] < 1.0f)
         ? extrapolate_lut(lut[c], rgb_in[c], lutsize)
         : eval_exp(unbounded_coeffs[c], rgb_in[c]))
      : rgb_in[c];
  }
}

/* Apply the transfer at an RGB boundary, before/after the gamut matrix. */
static inline void dt_ioppr_decode_rgb(const float *const in,
                                      float *const out,
                                      const dt_iop_order_iccprofile_info_t *const profile)
{
  const int hdr = dt_colorspaces_hdr_transfer(profile->type);
  if(hdr)
  {
    copy_pixel(out, in);
    dt_hdr_decode(out, hdr);
  }
  else
  {
    dt_ioppr_apply_trc(in, out, profile->lut_in,
                       profile->unbounded_coeffs_in, profile->lutsize);
    out[3] = in[3];
  }
}

static inline void dt_ioppr_encode_rgb(const float *const in,
                                      float *const out,
                                      const dt_iop_order_iccprofile_info_t *const profile)
{
  const int hdr = dt_colorspaces_hdr_transfer(profile->type);
  if(hdr)
  {
    copy_pixel(out, in);
    dt_hdr_encode(out, hdr);
  }
  else
  {
    dt_ioppr_apply_trc(in, out, profile->lut_out,
                       profile->unbounded_coeffs_out, profile->lutsize);
    out[3] = in[3];
  }
}

static inline void dt_ioppr_rgb_to_xyz(const float *const rgb,
                                      float *const xyz,
                                      const dt_iop_order_iccprofile_info_t *const profile)
{
  dt_aligned_pixel_t linear;
  dt_ioppr_decode_rgb(rgb, linear, profile);
  dt_apply_transposed_color_matrix(linear, profile->matrix_in_transposed, xyz);
}

static inline float dt_ioppr_rgb_luminance(const float *const rgb,
                                          const dt_iop_order_iccprofile_info_t *const profile)
{
  dt_aligned_pixel_t linear;
  dt_ioppr_decode_rgb(rgb, linear, profile);
  return profile->matrix_in[1][0] * linear[0]
       + profile->matrix_in[1][1] * linear[1]
       + profile->matrix_in[1][2] * linear[2];
}
