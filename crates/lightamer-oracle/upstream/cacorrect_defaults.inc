void reload_defaults(dt_iop_module_t *self)
{
  // can't be switched on for non bayer RGB images:
  if(!dt_image_is_bayerRGB(&self->dev->image_storage))
  {
    self->hide_enable_button = TRUE;
    self->default_enabled = FALSE;
  }
}
