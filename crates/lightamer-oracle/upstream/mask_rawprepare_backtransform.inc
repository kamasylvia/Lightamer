gboolean distort_backtransform(dt_iop_module_t *self,
                               dt_dev_pixelpipe_iop_t *piece,
                               float *const restrict points,
                               size_t points_count)
{
  dt_iop_rawprepare_data_t *d = piece->data;

  // nothing to be done if parameters are set to neutral values (no top/left crop)
  if(d->left == 0 && d->top == 0) return TRUE;

  const float scale = piece->buf_in.scale / piece->iscale;

  const float x = (float)d->left * scale;
  const float y = (float)d->top * scale;

  DT_OMP_FOR_SIMD(aligned(points:64) if(points_count > 100))
  for(size_t i = 0; i < points_count * 2; i += 2)
  {
    points[i] += x;
    points[i + 1] += y;
  }

  return TRUE;
}
