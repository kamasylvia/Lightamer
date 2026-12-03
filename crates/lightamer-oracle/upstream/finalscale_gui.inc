static inline gboolean _gui_fullpipe(dt_dev_pixelpipe_iop_t *piece)
{
  return (dt_pipe_is_canvas(piece->pipe) || dt_pipe_is_image(piece->pipe))
     && darktable.develop->late_scaling.enabled;
}
