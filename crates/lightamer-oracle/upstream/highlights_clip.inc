static void process_clip(dt_iop_module_t *self,
                         dt_dev_pixelpipe_iop_t *piece,
                         const void *const ivoid,
                         void *const ovoid,
                         const dt_iop_roi_t *const roi_in,
                         const dt_iop_roi_t *const roi_out,
                         const float clip)
{
  const float *const in = (const float *const)ivoid;
  float *const out = (float *const)ovoid;

  const uint32_t filters = piece->filters;
  const int ch = filters ? 1 : 4;
  if(ch == 4)
  {
    const size_t msize = (size_t)roi_out->width * roi_out->height * ch;
    DT_OMP_FOR()
    for(size_t k = 0; k < msize; k++)
      out[k] = fminf(clip, in[k]);
  }
  else
  {
    const uint8_t(*const xtrans)[6] = piece->xtrans;
    dt_aligned_pixel_t clips = { clip, clip, clip, clip};
    dt_dev_pixelpipe_t *pipe = piece->pipe;
    const dt_dev_wb_t *wb = &pipe->wb;
    if(dt_dev_wb_late_correction(wb, &pipe->dsc))
    {
      clips[0] *= wb->coeffs[0] / wb->D65coeffs[0];
      clips[1] *= wb->coeffs[1] / wb->D65coeffs[1];
      clips[2] *= wb->coeffs[2] / wb->D65coeffs[2];
    }
    for(int row = 0; row < roi_out->height; row++)
    {
      for(int col = 0; col < roi_out->width; col++)
      {
        const size_t ox = (size_t)row * roi_out->width + col;
        const int irow = row + roi_out->y - roi_in->y;
        const int icol = col + roi_out->x - roi_in->x;
        const size_t ix = (size_t)irow * roi_in->width + icol;

        if((icol >= 0) && (irow >= 0) && (irow < roi_in->height) && (icol < roi_in->width))
        {
          const int c = fcol(irow, icol, filters, xtrans);
          out[ox] = fminf(in[ix], clips[c]);
        }
        else
          out[ox] = 0.0f;
      }
    }
  }
}
