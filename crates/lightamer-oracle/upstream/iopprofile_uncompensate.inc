DT_OMP_DECLARE_SIMD()
static inline float dt_ioppr_uncompensate_middle_grey
  (const float x,
   const dt_iop_order_iccprofile_info_t *const profile_info)
{
  // we transform the curve nodes from lab to the image colorspace
  const dt_aligned_pixel_t lab = { x * 100.f, 0.0f, 0.0f };
  dt_aligned_pixel_t rgb = { 0.0f };

  dt_aligned_pixel_t xyz, linear;
  dt_Lab_to_XYZ(lab, xyz);
  dt_apply_transposed_color_matrix(xyz, profile_info->matrix_out_transposed, linear);
  linear[3] = 0.0f;
  dt_ioppr_encode_rgb(linear, rgb, profile_info);
  return rgb[0];
}
