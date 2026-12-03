static inline void _transform_matrix_rgb
  (const float *const image_in, float *const image_out,
   const int width, const int height,
   const dt_iop_order_iccprofile_info_t *const profile_info_from,
   const dt_iop_order_iccprofile_info_t *const profile_info_to)
{
  const size_t npixels = (size_t)width * height;
  dt_colormatrix_t product, matrix;
  dt_colormatrix_mul(product, profile_info_to->matrix_out, profile_info_from->matrix_in);
  transpose_3xSSE(product, matrix);
  DT_OMP_FOR(shared(matrix))
  for(size_t k = 0; k < npixels; k++)
  {
    dt_aligned_pixel_t rgb, converted;
    dt_ioppr_decode_rgb(image_in + 4*k, rgb, profile_info_from);
    dt_apply_transposed_color_matrix(rgb, matrix, converted);
    converted[3] = rgb[3];
    dt_ioppr_encode_rgb(converted, image_out + 4*k, profile_info_to);
  }
}

