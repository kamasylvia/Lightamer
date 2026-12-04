void reload_defaults(dt_iop_module_t *self)
{
  dt_iop_exposure_params_t *d = self->default_params;

  const gboolean scene_raw =
     dt_image_is_rawprepare_supported(&self->dev->image_storage)
     && dt_is_scene_referred();

  d->mode = EXPOSURE_MODE_MANUAL;

  if(scene_raw && self->multi_priority == 0)
  {
    const gboolean mono = dt_image_is_monochrome(&self->dev->image_storage);
    // DNG BaselineExposure states how much the raw data has to be pushed
    // relative to a typical camera, so it adds to the generic boost
    d->exposure = (mono ? 0.0f : 0.7f) + self->dev->image_storage.dng_baseline_exposure;
    d->black =    mono ? 0.0f : -0.000244140625f;
    d->compensate_exposure_bias = TRUE;
  }
  else
  {
    d->exposure = 0.0f;
    d->black = 0.0f;
    d->compensate_exposure_bias = FALSE;
  }
  // the new default is to compensate for highlight preservation mode,
  // but ONLY if we're the first instance (to avoid multiple application)
  d->compensate_hilite_pres = dt_iop_is_first_instance(self->dev->iop, self);

  // both defaults above depend on the image and on the instance, so the
  // widgets have to be told about them again, as for sliders and comboboxes
  dt_iop_exposure_gui_data_t *g = self->gui_data;
  if(g)
  {
    dt_bauhaus_toggle_set_default(g->compensate_exposure_bias,
                                  d->compensate_exposure_bias);
    dt_bauhaus_toggle_set_default(g->compensate_hilite_preserv,
                                  d->compensate_hilite_pres);
  }
}
