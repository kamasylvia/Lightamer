void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *p1,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  const dt_iop_temperature_params_t *const p = p1;
  dt_iop_temperature_data_t *const d = piece->data;

  dt_dev_chroma_t *const chr = &self->dev->chroma;

  const gboolean true_monochrome = self->hide_enable_button;

  if(true_monochrome)
  {
    // nothing to white balance
    piece->enabled = FALSE;
  }

  // as_shot and D65coeffs are the values read from dev->chroma here: only
  // reload_defaults() writes them, on the GTK thread at image load
  _wb_from_params(p, piece->enabled, true_monochrome,
                  chr->as_shot, chr->wb.D65coeffs, &pipe->wb);

  // process() applies the multipliers that later modules are told about; they
  // are 1.0 only for a disabled piece, which doesn't process
  for_four_channels(k)
    d->coeffs[k] = pipe->wb.coeffs[k];

  // color calibration's reload_defaults() still reads the shared copy
  for_four_channels(k)
    chr->wb.coeffs[k] = pipe->wb.coeffs[k];
  chr->wb.late_correction = pipe->wb.late_correction;

  // Always publish the module handle for channelmixerrgb _set_trouble_messages,
  // regardless of the enabled state. This lets color calibration warn about a disabled
  // white balance module while it is still doing chromatic adaptation.
  chr->temperature = self;

  // 4Bayer images not implemented in OpenCL yet
  if(self->dev->image_storage.flags & DT_IMAGE_4BAYER)
    piece->process_cl_ready = FALSE;
}
