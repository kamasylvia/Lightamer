float dt_interpolation_compute_sample(const dt_interpolation_t *itor,
                                      const float *in,
                                      const float x,
                                      const float y,
                                      const int width,
                                      const int height,
                                      const int samplestride,
                                      const int linestride)
{
  assert(itor->width < (MAX_HALF_FILTER_WIDTH + 1));

  float DT_ALIGNED_ARRAY kernelh[MAX_KERNEL_REQ];
  float DT_ALIGNED_ARRAY kernelv[MAX_KERNEL_REQ];

  // Compute both horizontal and vertical kernels
  const float normh = _compute_upsampling_kernel(itor, kernelh, NULL, x);
  const float normv = _compute_upsampling_kernel(itor, kernelv, NULL, y);
  // Precompute the inverse of the filter norm for later use
  const float oonorm = (1.f / (normh * normv));

  int ix = (int)floorf(x);
  int iy = (int)floorf(y);

  float s = 0.0f;
  /* Now 2 cases, the pixel + filter width goes outside the image
   * in that case we have to use index clipping to keep all reads
   * in the input image (slow path) or we are sure it won't fall
   * outside and can do more simple code */
  if(ix >= (itor->width - 1)
      && iy >= (itor->width - 1)
      && ix < (width - itor->width)
      && iy < (height - itor->width))
  {
    // Inside image boundary case
    // Go to top left pixel
    in = (float *)in + linestride * iy + ix * samplestride;
    in = in - (itor->width - 1) * (samplestride + linestride);

    // Apply the kernel
    for(int i = 0; i < 2 * itor->width; i++)
    {
      float h = 0.0f;
      for(int j = 0; j < 2 * itor->width; j++)
      {
        h += kernelh[j] * in[j * samplestride];
      }
      s += kernelv[i] * h;
      in += linestride;
    }
  }
  else if(ix >= -1 && iy >= -1 && ix < width && iy < height)
  {
    // At least a valid coordinate
    // Point to the upper left pixel index wise
    iy -= itor->width - 1;
    ix -= itor->width - 1;

    // Apply the kernel
    for(ssize_t i = 0; i < 2 * itor->width; i++)
    {
      const ssize_t clip_y = _mirror(iy + i, height - 1);
      float h = 0.0f;
      for(ssize_t j = 0; j < 2 * itor->width; j++)
      {
        const ssize_t clip_x = _mirror(ix + j, width - 1);
        const float *ipixel = in + clip_y * linestride + clip_x * samplestride;
        h += kernelh[j] * ipixel[0];
      }
      s += kernelv[i] * h;
    }
  }
  return s * oonorm; // if called for masks make sure to CLIP to avoid interpolator under/overshoots
}
