void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *p1,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_exposure_params_t *p = (dt_iop_exposure_params_t *)p1;
  dt_iop_exposure_data_t *d = piece->data;

  d->params.black = p->black;
  d->params.exposure = _total_adjustment_ev(self, p);
  d->params.deflicker_percentile = p->deflicker_percentile;
  d->params.deflicker_target_level = p->deflicker_target_level;

  d->deflicker = FALSE;

  if(p->mode == EXPOSURE_MODE_DEFLICKER
     && dt_image_is_raw(&self->dev->image_storage)
     && self->dev->image_storage.buf_dsc.channels == 1
     && self->dev->image_storage.buf_dsc.datatype == TYPE_UINT16)
  {
    d->deflicker = TRUE;
  }

  // other modules of this pipe read this to undo exposure. Automatic (deflicker) mode
  // has no exposure slider to report, so the record is only published in manual mode
  piece->linear.valid = p->mode != EXPOSURE_MODE_DEFLICKER;
  if(piece->linear.valid)
  {
    _black_and_scale(d->params.exposure, d->params.black,
                     &piece->linear.offset, &piece->linear.scale);
    piece->linear.compensation = _exposure_compensation_ev(self, p);
  }
}
