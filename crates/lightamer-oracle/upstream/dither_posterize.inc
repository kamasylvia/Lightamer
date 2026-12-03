static void _process_posterize(
        dt_iop_module_t *self,
        dt_dev_pixelpipe_iop_t *piece,
        const void *const ivoid,
        void *const ovoid,
        const dt_iop_roi_t *const roi_in,
        const dt_iop_roi_t *const roi_out)
{
  const dt_iop_dither_data_t *const data = piece->data;

  const size_t width = roi_in->width;
  const size_t height = roi_in->height;
  assert(piece->colors == 4);

  const float *const restrict in = (float*)ivoid;
  float *const restrict out = (float*)ovoid;
  const size_t npixels = width * height;

  const int levels = _get_posterize_levels(data);
  const float f = levels - 1;
  const float rf = 1.0f / f;

  DT_OMP_FOR()
  for(size_t k = 0; k < npixels; k++)
  {
    dt_aligned_pixel_t pixel;
    // quantize the pixel into the desired number of levels per color channel
    for_each_channel(c)
      pixel[c] = _quantize(in[4*k + c], f, rf);
    // and write the quantized result to the output buffer
    copy_pixel_nontemporal(out + 4*k, pixel);
  }
  dt_omploop_sfence(); // ensure that all nontemporal write complete before proceeding
}
