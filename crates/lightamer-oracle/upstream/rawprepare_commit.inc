void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *params,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  const dt_iop_rawprepare_params_t *const p = (dt_iop_rawprepare_params_t *)params;
  dt_iop_rawprepare_data_t *d = piece->data;

  d->left = p->left;
  d->top = p->top;
  d->right = p->right;
  d->bottom = p->bottom;

  dt_iop_rawprepare_gui_data_t *g = self->gui_data;

  uint16_t max_black = 0;
  for(int i = 0; i < 4; i++)
    max_black = MAX(max_black, p->raw_black_level_separate[i]);

  // a white point at or below the black level would make div <= 0 and the
  // image render black or inverted; fall back to the full range instead
  const gboolean white_invalid = p->raw_white_point <= max_black;
  const uint16_t raw_white_point = white_invalid ? UINT16_MAX : p->raw_white_point;

  if(piece->pipe->dsc.filters)
  {
    const float white = (float)raw_white_point;
    for(int i = 0; i < 4; i++)
    {
      d->sub[i] = (float)p->raw_black_level_separate[i];
      d->div[i] = white - d->sub[i];
      d->rdiv[i] = 1.0f / d->div[i];
    }
  }
  else
  {
    const float normalizer =
      ((piece->pipe->image.flags & DT_IMAGE_HDR) == DT_IMAGE_HDR)
      ? 1.0f
      : 1.0f / (float)UINT16_MAX;

    const float white = (float)raw_white_point * normalizer;
    for(int i = 0; i < 4; i++)
    {
      const float sepi = (float)p->raw_black_level_separate[i] * normalizer;
      d->sub[i] = sepi;
      d->div[i] = white - sepi;
      d->rdiv[i] = 1.0f / d->div[i];
    }
  }

  uint32_t black = 2; // for rounding
  for(uint8_t i = 0; i < 4; i++)
  {
    black += p->raw_black_level_separate[i];
  }
  d->rawprepare.raw_black_level = (uint16_t)(black / 4);
  d->rawprepare.raw_white_point = raw_white_point;

  if(p->flat_field == FLAT_FIELD_EMBEDDED)
    d->apply_gainmaps = _check_gain_maps(self, d->gainmaps);
  else
    d->apply_gainmaps = FALSE;

  if(self->dev->gui_attached && g && !white_invalid)
  {
    dt_iop_gui_enter_critical_section(self);
    const gboolean had_trouble = g->white_trouble;
    g->white_trouble = FALSE;
    dt_iop_gui_leave_critical_section(self);
    if(had_trouble)
      dt_iop_clear_module_trouble_message(self);
  }

  /* OpcodeList3 is defined for demosaiced data, so for a CFA raw it belongs in
     demosaic and not here. A linear DNG never reaches a demosaicer, and this is
     the first module that sees it as three colour planes, so it is corrected
     here instead. Following the OpcodeList2 maps, it is offered under the same
     "flat field" control. */
  d->gainmap_opcode3 = (p->flat_field == FLAT_FIELD_EMBEDDED
                        && !piece->pipe->dsc.filters
                        && piece->colors == 4)
    ? dt_dng_gain_map_opcode3(&piece->pipe->image)
    : NULL;

  if(_image_set_rawcrops(self, pipe->image.id, d->left, d->right, d->top, d->bottom))
    DT_CONTROL_SIGNAL_RAISE(DT_SIGNAL_METADATA_UPDATE);

  if(!(dt_image_is_rawprepare_supported(&piece->pipe->image))
     || _image_is_normalized(&piece->pipe->image))
    piece->enabled = FALSE;

  if(piece->pipe->want_detail_mask)
    piece->process_tiling_ready = FALSE;

  if(white_invalid && piece->enabled)
  {
    dt_iop_set_module_trouble_message
      (self,
       _("invalid white point"),
       _("the white point is not above the black level.\n"
         "the maximum value is used instead, set a correct white point."),
       "white point not above black level, using maximum");
    if(self->dev->gui_attached && g)
    {
      dt_iop_gui_enter_critical_section(self);
      g->white_trouble = TRUE;
      dt_iop_gui_leave_critical_section(self);
    }
  }
}
