void dt_dev_wb_set_neutral(dt_dev_wb_t *wb)
{
  wb->late_correction = FALSE;
  wb->camera_reference = FALSE;
  for_four_channels(c)
  {
    wb->coeffs[c] = 1.0f;
    wb->D65coeffs[c] = 1.0;
  }
}
