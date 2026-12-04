static gboolean _nm_fit_output_to_input_roi(const dt_iop_module_t *self,
                                            const dt_dev_pixelpipe_iop_t *piece,
                                            const dt_iop_roi_t *iroi,
                                            dt_iop_roi_t *oroi,
                                            const int delta)
{
  void *rest[4] = { (void *)self, (void *)piece, (void *)iroi, (void *)oroi };
  double start[4] = { (float)oroi->x / piece->iwidth, (float)oroi->y / piece->iheight,
                      (float)oroi->width / piece->iwidth, (float)oroi->height / piece->iheight };
  const double epsilon = (double)delta / MIN(piece->iwidth, piece->iheight);
  const int maxiter = 1000;

  const int iter = _simplex(_nm_fitness, start, 4, epsilon, 1.0, maxiter, NULL, rest);

  dt_print(DT_DEBUG_TILING | DT_DEBUG_VERBOSE,
           "[_nm_fit_output_to_input_roi] _simplex: %d, delta: %d, epsilon: %f",
           iter, delta, epsilon);

  oroi->x = start[0] * piece->iwidth;
  oroi->y = start[1] * piece->iheight;
  oroi->width = start[2] * piece->iwidth;
  oroi->height = start[3] * piece->iheight;

  return (iter <= maxiter);
}
