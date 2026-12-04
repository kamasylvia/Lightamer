// the black and scale that process() applies for a given total exposure (in EV)
static void _black_and_scale(const float exposure, const float black_param,
                             float *black, float *scale)
{
  const float white = exposure2white(exposure);
  *black = black_param >= white ? white - 0.01f : black_param;
  *scale = 1.0f / (white - *black);
}

static void _process_common_setup(dt_iop_module_t *self,
                                  dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_exposure_gui_data_t *g = self->gui_data;
  dt_iop_exposure_data_t *d = piece->data;

  // the default is also the fallback for _compute_deflicker_correction below
  float exposure = d->params.exposure;

  if(d->deflicker)
  {
    if(!d->deflicker_histogram)
      _deflicker_prepare_histogram(self, &d->deflicker_histogram,
                                   &d->deflicker_histogram_stats);
    _compute_deflicker_correction(&d->params, piece->pipe,
                                  d->deflicker_histogram, &d->deflicker_histogram_stats,
                                  &exposure);

    // second, show computed correction in UI.
    if(g && dt_pipe_is_preview(piece->pipe))
    {
      dt_iop_gui_enter_critical_section(self);
      g->deflicker_computed_exposure = exposure;
      dt_iop_gui_leave_critical_section(self);

      g_idle_add(_show_computed, self);
    }
  }

  _black_and_scale(exposure, d->params.black, &d->black, &d->scale);
}
