// whether a module after temperature must complete its late correction on
// this buffer. pipe->wb is set by temperature's commit_params(), but raw
// restore (_run_demosaic_pipe()) and export filters
// (dt_imageio_export_with_flags()) disable temperature after that commit,
// so only dsc->temperature.enabled, set by its process(), tells that this
// buffer was white balanced
static inline gboolean dt_dev_wb_late_correction(const dt_dev_wb_t *wb,
                                                 const dt_iop_buffer_dsc_t *dsc)
{
  return dsc->temperature.enabled && wb->late_correction;
}
