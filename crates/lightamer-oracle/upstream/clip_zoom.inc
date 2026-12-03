/* apply clip and zoom on parts of a supplied full image, roi_in and roi_out define which part to work on.
    gamma correction around scaling supported.
    We don't do full RGB->linear and transformation but only use a gamma as that is fully sufficient
    for scaling.
*/
void dt_iop_clip_and_zoom(float *out,
                          const float *const in,
                          const dt_iop_roi_t *const roi_out,
                          const dt_iop_roi_t *const roi_in,
                          const gboolean gamma)
{
  const dt_interpolation_t *itor = dt_interpolation_new(DT_INTERPOLATION_USERPREF);
  float *linear = gamma ? dt_alloc_align_float((size_t)roi_in->width * roi_in->height * 4) : NULL;
  if(!linear)
    return dt_interpolation_resample(itor, out, roi_out, in, roi_in);

  DT_OMP_SIMD(aligned(in, linear : 16))
  for(size_t k = 0; k < (size_t)roi_in->width * roi_in->height*4; k += 4)
    for_each_channel(c)
    {
      const float value = fmaxf(in[k+c], -1e6f);
      linear[k+c] = copysignf(powf(fabsf(value), 2.4f), value);
    }

  dt_interpolation_resample(itor, out, roi_out, linear, roi_in);
  dt_free_align(linear);

  DT_OMP_SIMD(aligned(out : 16))
  for(size_t k = 0; k < (size_t)roi_out->width * roi_out->height * 4; k += 4)
    for_each_channel(c)
    {
      const float value = fmaxf(out[k+c], -1e6f);
      out[k+c] = copysignf(powf(fabsf(value), 1.0f / 2.4f), value);
    }
}

// apply clip and zoom on the image region supplied in the input buffer.
// roi_in and roi_out describe which part of the full image this relates to but shifts are ignored.
void dt_iop_clip_and_zoom_roi(float *out,
                              const float *const in,
                              const dt_iop_roi_t *const roi_out,
                              const dt_iop_roi_t *const roi_in)
{
  const dt_interpolation_t *itor = dt_interpolation_new(DT_INTERPOLATION_USERPREF);
  dt_interpolation_resample_roi(itor, out, roi_out, in, roi_in);
}

// as dt_iop_clip_and_zoom_roi() for one tile of a larger image: the roi
// offsets place the tile, see dt_interpolation_resample_tile()
void dt_iop_clip_and_zoom_tile(float *out,
                               const float *const in,
                               const dt_iop_roi_t *const roi_out,
                               const dt_iop_roi_t *const roi_in)
{
  const dt_interpolation_t *itor = dt_interpolation_new(DT_INTERPOLATION_USERPREF);
  dt_interpolation_resample_tile(itor, out, roi_out, in, roi_in);
}
