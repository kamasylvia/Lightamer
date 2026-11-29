void reload_defaults(dt_iop_module_t *self)
{
  dt_iop_demosaic_params_t *d = self->default_params;
  const dt_image_t *img = &self->dev->image_storage;

  if(dt_image_is_monochrome(img))
    d->demosaicing_method = dt_image_is_mono_sraw(img) ? DT_IOP_DEMOSAIC_MONO : DT_IOP_DEMOSAIC_PASSTHROUGH_MONOCHROME;
  else if(img->buf_dsc.filters == 9u)
    d->demosaicing_method = DT_IOP_DEMOSAIC_MARKESTEIJN;
  else if(img->flags & DT_IMAGE_4BAYER)
    d->demosaicing_method = DT_IOP_DEMOSAIC_VNG4;
  else
    d->demosaicing_method = DT_IOP_DEMOSAIC_RCD;

  d->cs_thrs = _get_variance_threshold(self);

  self->hide_enable_button = TRUE;

  self->default_enabled = dt_image_is_raw(img) || dt_image_is_mono_sraw(img);
  if(self->widget)
    gtk_stack_set_visible_child_name(GTK_STACK(self->widget), self->default_enabled ? "raw" : "non_raw");

  dt_iop_demosaic_gui_data_t *g = self->gui_data;
  if(g)
  {
    dt_iop_gui_enter_critical_section(self);
    g->autotune_result = FALSE;
    g->new_radius = 0.0f;
    g->new_thrs = 0.0f;
    dt_iop_gui_leave_critical_section(self);
  }
}
