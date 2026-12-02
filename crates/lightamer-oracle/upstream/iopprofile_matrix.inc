static inline void _transform_rgb_to_lab_matrix
  (const float *const image_in, float *const image_out,
   const int width, const int height,
   const dt_iop_order_iccprofile_info_t *const profile_info)
{
  const size_t npixels = (size_t)width * height;
  DT_OMP_FOR()
  for(size_t k = 0; k < npixels; k++)
  {
    dt_aligned_pixel_t rgb, xyz;
    const float alpha = image_in[4*k+3];
    dt_ioppr_decode_rgb(image_in + 4*k, rgb, profile_info);
    dt_apply_transposed_color_matrix(rgb, profile_info->matrix_in_transposed, xyz);
    dt_XYZ_to_Lab(xyz, image_out + 4*k);
    image_out[4*k+3] = alpha;
  }
}

static inline void _transform_lab_to_rgb_matrix
  (const float *const image_in, float *const image_out,
   const int width, const int height,
   const dt_iop_order_iccprofile_info_t *const profile_info)
{
  const size_t npixels = (size_t)width * height;
  DT_OMP_FOR()
  for(size_t k = 0; k < npixels; k++)
  {
    dt_aligned_pixel_t xyz, rgb;
    const float alpha = image_in[4*k+3];
    dt_Lab_to_XYZ(image_in + 4*k, xyz);
    dt_apply_transposed_color_matrix(xyz, profile_info->matrix_out_transposed, rgb);
    rgb[3] = alpha;
    dt_ioppr_encode_rgb(rgb, image_out + 4*k, profile_info);
  }
}
