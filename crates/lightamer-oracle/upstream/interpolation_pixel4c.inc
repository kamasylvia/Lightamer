/* --------------------------------------------------------------------------
 * Pixel interpolation function (see usage in ashift.c)
  using INTERPOLATION_BORDER_MODE = BORDER_MIRROR
  ---------------------------------------------------------------------------
*/

void dt_interpolation_compute_pixel4c(const dt_interpolation_t *itor,
                                      const float *in,
                                      float *out,
                                      const float x,
                                      const float y,
                                      const int width,
                                      const int height,
                                      const int linestride)
{
  assert(itor->width < (MAX_HALF_FILTER_WIDTH + 1));

  // Quite a bit of space for kernels
  float DT_ALIGNED_ARRAY kernelh[MAX_KERNEL_REQ];
  float DT_ALIGNED_ARRAY kernelv[MAX_KERNEL_REQ];

  // Compute both horizontal and vertical kernels
  const float normh = _compute_upsampling_kernel(itor, kernelh, NULL, x);
  const float normv = _compute_upsampling_kernel(itor, kernelv, NULL, y);

  // Precompute the inverse of the filter norm for later use
  const float oonorm = (1.f / (normh * normv));

  /* Now 2 cases, the pixel + filter width goes outside the image
   * in that case we have to use index clipping to keep all reads
   * in the input image (slow path) or we are sure it won't fall
   * outside and can do more simple code */
  int ix = (int)floorf(x);
  int iy = (int)floorf(y);

  if(ix >= (itor->width - 1)
    && iy >= (itor->width - 1)
    && ix < (width - itor->width)
    && iy < (height - itor->width))
  {
    // Inside image boundary case
    // Go to top left pixel
    in = (float *)in + linestride * iy + ix * 4;
    in = in - (itor->width - 1) * (4 + linestride);

    const size_t itor_width = 2 * itor->width;

    // Apply the kernel
    dt_aligned_pixel_t pixel = { 0.0f, 0.0f, 0.0f, 0.0f };
    for(size_t i = 0; i < itor_width; i++)
    {
      dt_aligned_pixel_t h = { 0.0f, 0.0f, 0.0f, 0.0f };
      for(size_t j = 0; j < itor_width; j++)
      {
        const float kern = kernelh[j];
        dt_aligned_pixel_t inpx;
        copy_pixel(inpx, in + 4*j);
        for_each_channel(c)
          h[c] = h[c] + kern * inpx[c];
      }
      for_each_channel(c)
        pixel[c] += kernelv[i] * h[c];
      in += linestride;
    }

    for_each_channel(c,aligned(out))
      out[c] = pixel[c] * oonorm;
  }
  else if(ix >= -1 && iy >= -1 && ix < width && iy < height)
  {
    // At least a valid coordinate
    // Point to the upper left pixel index wise
    iy -= itor->width - 1;
    ix -= itor->width - 1;

    // Apply the kernel
    dt_aligned_pixel_t pixel = { 0.0f, 0.0f, 0.0f, 0.0f };
    for(ssize_t i = 0; i < 2 * itor->width; i++)
    {
      const ssize_t clip_y = _mirror(iy + i, height - 1);
      dt_aligned_pixel_t h = { 0.0f, 0.0f, 0.0f, 0.0f };
      const float *ipixel = in + clip_y * linestride;
      for(ssize_t j = 0; j < 2 * itor->width; j++)
      {
        const ssize_t clip_x = _mirror(ix + j, width - 1);
        dt_aligned_pixel_t inpx;
        copy_pixel(inpx, ipixel + 4 * clip_x);
        const float kern = kernelh[j];
        for_each_channel(c)
          h[c] += kern * inpx[c];
      }
      for_each_channel(c)
        pixel[c] += kernelv[i] * h[c];
    }

    for_each_channel(c,aligned(out))
      out[c] = pixel[c] * oonorm;
  }
  else
  {
    // data for *out has no valid *in location so just set to zero.
    for_each_channel(c,aligned(out))
      out[c] = 0.0f;
  }
}
