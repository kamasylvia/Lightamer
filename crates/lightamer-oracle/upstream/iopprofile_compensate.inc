static inline float dt_ioppr_compensate_middle_grey
  (const float x,
   const dt_iop_order_iccprofile_info_t *const profile_info)
{
  // we transform the curve nodes from the image colorspace to lab
  dt_aligned_pixel_t lab = { 0.0f };
  const dt_aligned_pixel_t rgb = { x, x, x };
  dt_aligned_pixel_t linear, xyz;
  dt_ioppr_decode_rgb(rgb, linear, profile_info);
  dt_apply_transposed_color_matrix(linear, profile_info->matrix_in_transposed, xyz);
  dt_XYZ_to_Lab(xyz, lab);
  return lab[0] * .01f;
}
