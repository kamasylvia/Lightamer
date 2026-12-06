static inline gboolean _isneutral(const dt_iop_ashift_data_t *data)
{
  // values lower than this have no visible effect
  const float eps = 1.0e-4f;

  return(feqf(data->rotation, 0.0f, eps) &&
         feqf(data->lensshift_v, 0.0f, eps) &&
         feqf(data->lensshift_h, 0.0f, eps) &&
         feqf(data->shear, 0, eps) &&
         feqf(data->aspect, 1.0f, eps) &&
         feqf(data->cl, 0.0f, eps) &&
         feqf(data->cr, 1.0f, eps) &&
         feqf(data->ct, 0.0f, eps) &&
         feqf(data->cb, 1.0f, eps));
}
