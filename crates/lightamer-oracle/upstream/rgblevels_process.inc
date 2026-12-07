void process(dt_iop_module_t *self,
             dt_dev_pixelpipe_iop_t *piece,
             const void *const ivoid,
             void *const ovoid,
             const dt_iop_roi_t *const roi_in,
             const dt_iop_roi_t *const roi_out)
{
  if(!dt_iop_have_required_input_format(4 /*we need full-color pixels*/,
                                        self, piece->colors,
                                        ivoid, ovoid, roi_in, roi_out))
    return; // image has been copied through to output and module's
            // trouble flag has been updated

  const dt_iop_rgblevels_data_t *const d = (dt_iop_rgblevels_data_t *)piece->data;
  dt_iop_rgblevels_params_t *p = (dt_iop_rgblevels_params_t *)&d->params;
  dt_iop_rgblevels_gui_data_t *g = self->gui_data;
  const dt_iop_order_iccprofile_info_t *const work_profile =
    dt_ioppr_get_pipe_work_profile_info(piece->pipe);

  // process auto levels
  if(g && dt_pipe_is_preview(piece->pipe))
  {
    dt_iop_gui_enter_critical_section(self);
    if(g->call_auto_levels == 1 && !DT_IN_GUI_UPDATE())
    {
      g->call_auto_levels = -1;

      dt_iop_gui_leave_critical_section(self);

      memcpy(&g->params, p, sizeof(dt_iop_rgblevels_params_t));

      int box[4] = { 0 };
      _get_selected_area(self, piece, g, roi_in, box);
      _auto_levels((const float *const)ivoid, roi_in->width, roi_in->height, box,
                   &(g->params), g->channel, work_profile);

      dt_iop_gui_enter_critical_section(self);
      g->call_auto_levels = 2;
      dt_iop_gui_leave_critical_section(self);
    }
    else
    {
      dt_iop_gui_leave_critical_section(self);
    }
  }

  const dt_aligned_pixel_t mult =
    { 1.f / (d->params.levels[0][2] - d->params.levels[0][0]),
      1.f / (d->params.levels[1][2] - d->params.levels[1][0]),
      1.f / (d->params.levels[2][2] - d->params.levels[2][0]) };

  const size_t npixels = (size_t)roi_out->width * roi_out->height;
  const float *const restrict in = (const float*)ivoid;
  float *const restrict out = (float*)ovoid;
  if(d->params.autoscale == DT_IOP_RGBLEVELS_INDEPENDENT_CHANNELS
     || d->params.preserve_colors == DT_RGB_NORM_NONE)
  {
    const dt_aligned_pixel_t min_levels
      = { d->params.levels[0][0], d->params.levels[1][0], d->params.levels[2][0], 0.0f };
    const dt_aligned_pixel_t max_levels
      = { d->params.levels[0][2], d->params.levels[1][2], d->params.levels[2][2], 1.0f };
    DT_OMP_FOR()
    for(size_t k = 0; k < 4U*npixels; k += 4)
    {
      for(int c = 0; c < 3; c++)
      {
        const float L_in = in[k+c];

        if(L_in <= min_levels[c])
        {
          // Anything below the lower threshold just clips to zero
          out[k+c] = 0.0f;
        }
        else if(L_in >= max_levels[c])
        {
          // above the upper limit we extrapolate using the gamma value
          const float percentage = (L_in - min_levels[c]) * mult[c];
          out[k+c] = powf(percentage, d->inv_gamma[c]);
        }
        else
        {
          // Within the expected input range we can use the lookup table
          const float percentage = (L_in - min_levels[c]) * mult[c];
          out[k+c] = d->lut[c][CLAMP((int)(percentage * 0x10000ul), 0, 0xffff)];
        }
      }
    }
  }
  else
  {
    const int ch_levels = 0;
    const float mult_ch = mult[ch_levels];
    const float *const restrict levels = d->params.levels[ch_levels];
    const float min_level = levels[0];
    const float max_level = levels[2];
    static const dt_aligned_pixel_t zero = { 0.0f, 0.0f, 0.0f, 0.0f };
    DT_OMP_FOR()
    for(size_t k = 0; k < 4U*npixels; k += 4)
    {
      const float lum = dt_rgb_norm(in+k, d->params.preserve_colors, work_profile);
      if(lum > min_level)
      {
        float curve_lum;
        const float percentage = (lum - min_level) * mult_ch;
        if(lum >= max_level)
        {
          curve_lum = powf(percentage, d->inv_gamma[ch_levels]);
        }
        else
        {
          // Within the expected input range we can use the lookup table
          curve_lum = d->lut[ch_levels][CLAMP((int)(percentage * 0x10000ul), 0, 0xffff)];
        }

        const float ratio = curve_lum / lum;
        dt_aligned_pixel_t res;

        for_each_channel(c,aligned(in,out:16))
        {
          res[c] = (ratio * in[k+c]);
        }
        copy_pixel_nontemporal(out + k, res);
      }
      else
      {
        copy_pixel_nontemporal(out + k, zero);
      }
    }
    dt_omploop_sfence(); // ensure nontemporal writes are flushed before continuing
  }
}
