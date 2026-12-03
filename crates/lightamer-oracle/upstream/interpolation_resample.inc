static uint32_t _roundToNextPowerOfTwo(uint32_t x)
{
  x--;
  x |= x >> 1;
  x |= x >> 2;
  x |= x >> 4;
  x |= x >> 8;
  x |= x >> 16;
  x++;
  return x;
}

// xshift and yshift are the position of the first output pixel in the
// output image, the input buffer starts at input position 0
static void _resample(const dt_interpolation_t *itor,
                      float *out,
                      const dt_iop_roi_t *const roi_out,
                      const float *const in,
                      const dt_iop_roi_t *const roi_in,
                      const float xshift,
                      const float yshift)
{
  if(out == NULL)
  {
    dt_print(DT_DEBUG_ALWAYS, "[dt_interpolation_resample] no valid output buffer");
    return;
  }

  int *hindex = NULL;
  int *hlength = NULL;
  float *hkernel = NULL;
  int *vindex = NULL;
  int *vlength = NULL;
  float *vkernel = NULL;
  int *vmeta = NULL;
  dt_aligned_pixel_t *scratch = NULL;

  const size_t in_stride_floats = roi_in->width * 4;
  const size_t out_stride_floats = roi_out->width * 4;

  const int dx = MAX(0, roi_out->x);
  const int dy = MAX(0, roi_out->y);
  const gboolean wd_fit = roi_in->width >= (roi_out->width - dx);
  const gboolean ht_fit = roi_in->height >= (roi_out->height - dy);
  const gboolean copymode = roi_out->scale == 1.0f;

  dt_print_pipe(DT_DEBUG_PIPE | DT_DEBUG_VERBOSE,
                copymode ? "resample_plain 1:1" : "resample_plain",
                NULL, NULL, DT_DEVICE_CPU, roi_in, roi_out, "%s",
                !copymode ? itor->name : (wd_fit && ht_fit) ? "inside" : "expanded");

  dt_times_t start = { 0 }, mid = { 0 };
  dt_get_perf_times(&start);

  // Fast code path for 1:1 copy, only cropping area can change
  if(copymode)
  {
    const size_t x0 = sizeof(float) * dx * 4;
    const size_t cp_width = sizeof(float) * 4 * MAX(0, MIN(roi_out->width, roi_in->width - dx));
    const size_t owidth = out_stride_floats * sizeof(float);

    DT_OMP_FOR()
    for(int row = 0; row < roi_out->height; row++)
    {
      uint8_t *o = (uint8_t *)out + owidth * row;
      if((row + dy) < roi_in->height)
      {
        memcpy(o, (uint8_t *)in + in_stride_floats * sizeof(float) * (row + dy) + x0, cp_width);
        if(!wd_fit)
          memset(o + cp_width, 0, owidth - cp_width);
      }
      else
        memset(o, 0, owidth);
    }

    dt_show_times_f(&start, "[resample_plain]", "1:1 copy/crop of %dx%d pixels",
                    roi_in->width, roi_in->height);
    // All done, so easy case
    return;
  }

  // Generic non 1:1 case... much more complicated :D

  // Prepare resampling plans once and for all
  if(_prepare_resampling_plan(itor, roi_in->width, roi_out->width, xshift, roi_out->scale,
                              &hlength, &hkernel, &hindex, NULL))
    goto exit;

  if(_prepare_resampling_plan(itor, roi_in->height, roi_out->height, yshift, roi_out->scale,
                              &vlength, &vkernel, &vindex, &vmeta))
    goto exit;

  int vmaxtaps = 0;
  for(int oy = 0; oy < roi_out->height; oy++)
    vmaxtaps = MAX(vmaxtaps, vlength[oy]);
  const uint32_t vtaps = _roundToNextPowerOfTwo((uint32_t)MAX(1, vmaxtaps));
  const size_t nthreads = dt_get_num_threads();
  size_t padded_size = 0;
  if((size_t)vtaps > (SIZE_MAX / nthreads - (DT_CACHELINE_BYTES - 1)) / sizeof(dt_aligned_pixel_t)
     || !(scratch = dt_alloc_perthread(vtaps, sizeof(dt_aligned_pixel_t), &padded_size)))
    dt_print(DT_DEBUG_ALWAYS, "[dt_interpolation_resample] failed to allocate reduction buffer");

  dt_get_perf_times(&mid);

  // Process each output line
  DT_OMP_FOR_CAP_THREADS(nthreads, )
  for(size_t oy = 0; oy < (size_t)roi_out->height; oy++)
  {
    dt_aligned_pixel_t *const buffer = scratch ? dt_get_perthread(scratch, padded_size) : NULL;
    // Initialize column resampling indexes
    int vlidx = vmeta[3 * oy + 0]; // V(ertical) L(ength) I(n)d(e)x
    int vkidx = vmeta[3 * oy + 1]; // V(ertical) K(ernel) I(n)d(e)x
    int viidx = vmeta[3 * oy + 2]; // V(ertical) I(ndex) I(n)d(e)x

    // Initialize row resampling indexes
    int hlidx = 0; // H(orizontal) L(ength) I(n)d(e)x
    int hkidx = 0; // H(orizontal) K(ernel) I(n)d(e)x

    // Number of lines contributing to the output line
    const int vl = vlength[vlidx++]; // V(ertical) L(ength)

    // Process each output column
    for(size_t ox = 0; ox < (size_t)roi_out->width; ox++)
    {
      dt_aligned_pixel_t vs = { 0.0f };
      // Number of horizontal samples contributing to the output
      const int hl = hlength[hlidx++]; // H(orizontal) L(ength)

      for(size_t iy = 0; iy < vl; iy++)
      {
        // This is our input line
        const size_t baseidx_vindex = (size_t)vindex[viidx++] * in_stride_floats;

        dt_aligned_pixel_t vhs = { 0.0f, 0.0f, 0.0f, 0.0f };

        for(size_t ix = 0; ix < hl; ix++)
        {
          // Apply the precomputed filter kernel
          const size_t baseidx = baseidx_vindex + (size_t)hindex[hkidx] * 4;
          const float htap = hkernel[hkidx++];
          dt_aligned_pixel_t tmp;
          copy_pixel(tmp, in + baseidx);
          for_each_channel(c, aligned(tmp,vhs:16))
            vhs[c] += tmp[c] * htap;
        }

        const float vtap = vkernel[vkidx++];
        if(buffer)
        {
          for_each_channel(c, aligned(vhs:16))
            buffer[iy][c] = vhs[c] * vtap;
        }
        else
        {
          for_each_channel(c, aligned(vhs,vs:16))
            vs[c] += vhs[c] * vtap;
        }

        // Reset horizontal resampling context
        hkidx -= hl;
      }
      // Use the same power-of-two reduction tree as interpolation_resample.
      for(uint32_t iy = vl; iy < vtaps; iy++)
        for_each_channel(c)
          buffer[iy][c] = 0.0f;

      for(uint32_t offset = vtaps / 2; offset > 0; offset >>= 1)
        for(uint32_t iy = 0; iy < offset; iy++)
          for_each_channel(c)
            buffer[iy][c] += buffer[iy + offset][c];


      // Output pixel is ready
      const size_t baseidx = (size_t)oy * out_stride_floats + (size_t)ox * 4;
      copy_pixel_nontemporal(out + baseidx, buffer[0]);
      // Reset vertical resampling context
      viidx -= vl;
      vkidx -= vl;

      // Progress in horizontal context
      hkidx += hl;
    }
  }
  dt_omploop_sfence();

exit:
  /* Free the resampling plans. It's nasty to optimize allocs like that, but
   * it simplifies the code :-D. The length array is in fact the only memory
   * allocated. */
  dt_free_align(hlength);
  dt_free_align(vlength);
  dt_free_align(scratch);
  _show_2_times(&start, &mid, "resample_plain");
}

/** Applies resampling (re-scaling) on *full* input and output buffers.
 *  roi_in and roi_out define the part of the buffers that is affected.
 */
void dt_interpolation_resample(const dt_interpolation_t *itor,
                               float *out,
                               const dt_iop_roi_t *const roi_out,
                               const float *const in,
                               const dt_iop_roi_t *const roi_in)
{
  _resample(itor, out, roi_out, in, roi_in, MAX(0, roi_out->x), MAX(0, roi_out->y));
}

/** Applies resampling (re-scaling) on a specific region-of-interest
 *  of an image. The input and output buffers hold exactly those
 *  roi's. roi_in and roi_out define the relative positions of the
 *  roi's within the full input and output image, respectively.
 */
void dt_interpolation_resample_roi(const dt_interpolation_t *itor,
                                   float *out,
                                   const dt_iop_roi_t *const roi_out,
                                   const float *const in,
                                   const dt_iop_roi_t *const roi_in)
{
  dt_iop_roi_t oroi = *roi_out;
  oroi.x = oroi.y = 0;

  dt_iop_roi_t iroi = *roi_in;
  iroi.x = iroi.y = 0;

  dt_interpolation_resample(itor, out, &oroi, in, &iroi);
}

void dt_interpolation_resample_tile(const dt_interpolation_t *itor,
                                    float *out,
                                    const dt_iop_roi_t *const roi_out,
                                    const float *const in,
                                    const dt_iop_roi_t *const roi_in)
{
  dt_iop_roi_t oroi = *roi_out;
  oroi.x = oroi.y = 0;

  dt_iop_roi_t iroi = *roi_in;
  iroi.x = iroi.y = 0;

  _resample(itor, out, &oroi, in, &iroi,
            roi_out->x - roi_in->x * roi_out->scale,
            roi_out->y - roi_in->y * roi_out->scale);
}
