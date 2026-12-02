
static void _transform_hdr_lcms(cmsHTRANSFORM xform,
                                const float *const image_in,
                                float *const image_out,
                                const int width, const int height,
                                const int hdr_from, const int hdr_to)
{
  size_t padded_size = 0;
  float *scratchlines = hdr_from ? dt_alloc_perthread_float(4 * width, &padded_size) : NULL;
  if(hdr_from && !scratchlines) return;
  DT_OMP_FOR()
  for(int y = 0; y < height; y++)
  {
    const size_t offset = (size_t)4 * y * width;
    const float *in = image_in + offset;
    float *const out = image_out + offset;
    if(hdr_from)
    {
      float *const scratch = dt_get_perthread(scratchlines, padded_size);
      for(int x = 0; x < width; x++)
      {
        copy_pixel(scratch + 4*x, in + 4*x);
        dt_hdr_decode(scratch + 4*x, hdr_from);
      }
      in = scratch;
    }
    cmsDoTransform(xform, in, out, width);
    if(hdr_to)
      for(int x = 0; x < width; x++) dt_hdr_encode(out + 4*x, hdr_to);
  }
  dt_free_align(scratchlines);
}
