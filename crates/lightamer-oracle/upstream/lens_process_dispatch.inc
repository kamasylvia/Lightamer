void process(dt_iop_module_t *self,
             dt_dev_pixelpipe_iop_t *piece,
             const void *const ivoid,
             void *const ovoid,
             const dt_iop_roi_t *const roi_in,
             const dt_iop_roi_t *const roi_out)
{
  dt_iop_lens_data_t *d = (dt_iop_lens_data_t *)piece->data;
  dt_iop_lens_gui_data_t *g = (dt_iop_lens_gui_data_t *)self->gui_data;
  gboolean mask = FALSE;
  if(g && dt_pipe_is_full(piece->pipe))
  {
    dt_iop_gui_enter_critical_section(self);
    mask = g->vig_masking;
    dt_iop_gui_leave_critical_section(self);
  }

  const gboolean pre_vignette = mask || (d->v_strength > 0.0f);
  const gboolean pass_mode = piece->pipe->mask_display == DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU;
  float *data = (float *)ivoid;

  if(mask)
    piece->pipe->mask_display =  DT_DEV_PIXELPIPE_DISPLAY_MASK;

  if(pre_vignette && !pass_mode)
  {
    data = dt_alloc_align_float((size_t) 4 * roi_in->width * roi_in->height);
    if(data)
      _preprocess_vignette(self, piece, (float *)ivoid, data, roi_in, mask);
    else
      data = (float *)ivoid;
  }

  if(d->method == DT_IOP_LENS_METHOD_LENSFUN)
  {
    _process_lf(self, piece, data, ovoid, roi_in, roi_out);
  }
  else if(d->method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA)
  {
    _process_md(self, piece, data, ovoid, roi_in, roi_out, pre_vignette);
  }
  else
    dt_iop_copy_image_roi((float *)ovoid, data, 4, roi_in, roi_out);

  if(data != (float *)ivoid)
    dt_free_align(data);
}
