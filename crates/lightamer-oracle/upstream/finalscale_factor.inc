static float _tiling_factor(const dt_iop_roi_t *const roi_in,
                            const dt_iop_roi_t *const roi_out)
{
  const float ioratio
      = (float)(roi_out->width * roi_out->height) / (float)(roi_in->width * roi_in->height);

  // approximate extra requirements for interpolation
  return 1.0f + ioratio + (ioratio != 1.0f ? 0.5f : 0.0f);
}
