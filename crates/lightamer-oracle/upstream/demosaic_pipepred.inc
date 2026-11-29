static inline gboolean dt_pipe_no_mask_display(const dt_dev_pixelpipe_t *pipe)
{
  return pipe->mask_display == DT_DEV_PIXELPIPE_DISPLAY_NONE;
}
