static void _process_random(
        dt_iop_module_t *self,
        dt_dev_pixelpipe_iop_t *piece,
        const void *const ivoid,
        void *const ovoid,
        const dt_iop_roi_t *const roi_in,
        const dt_iop_roi_t *const roi_out)
{
  const dt_iop_dither_data_t *const data = piece->data;

  const int width = roi_in->width;
  const int height = roi_in->height;
  assert(piece->colors == 4);

  const float dither = powf(2.0f, data->random.damping / 10.0f);

  DT_OMP_FOR()
  for(int j = 0; j < height; j++)
  {
    const size_t k = (size_t)4 * width * j;
    const float *const in = (const float *)ivoid + k;
    float *const out = (float *)ovoid + k;
    for(int i = 0; i < width; i++)
    {
      // seeded per pixel: the state that each thread carried from row to row
      // made the noise depend on the number of threads
      unsigned int tea_state[2] = { (unsigned int)(j * width + i), 0 };
      encrypt_tea(tea_state);
      const float dith = dither * tpdf(tea_state[0]);

      for_each_channel(c,aligned(in,out:64))
      {
        out[4*i+c] = CLIP(in[4*i+c] + dith);
      }
    }
  }
}
