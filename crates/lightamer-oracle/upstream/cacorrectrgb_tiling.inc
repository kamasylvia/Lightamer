void tiling_callback(dt_iop_module_t *self,
                     dt_dev_pixelpipe_iop_t *piece,
                     const dt_iop_roi_t *roi_in,
                     const dt_iop_roi_t *roi_out,
                     dt_develop_tiling_t *tiling)
{
  const dt_iop_cacorrectrgb_params_t *d = piece->data;
  const float scale = fmaxf(piece->iscale / roi_in->scale, 1.f);
  const float sigma = fmaxf(d->radius / scale, 1.0f);
  const float downsize = fminf(3.0f, sigma);
  const float ds = 1.0f / (downsize * downsize);

  // CPU: in + out + upscaled manifolds (6 floats) + one 4-channel buffer
  // in reduce_artifacts(), and the blurs of the downscaled image.
  // OpenCL: in + out + corrected + two upscaled manifolds + the gaussian's
  // two buffers, and six downscaled images with their gaussian buffers
  tiling->factor = 2.0f + 1.5f + 2.0f + 6.0f * ds;
  tiling->factor_cl = 7.0f + 8.0f * ds;
  tiling->maxbuf = 1.0f;
  tiling->overhead = 0;
  tiling->overlap = 0;
  tiling->align = 1;
}
