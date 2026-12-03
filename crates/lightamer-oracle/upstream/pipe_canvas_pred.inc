static inline gboolean dt_pipe_is_basic(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_BASIC);
}
static inline gboolean dt_pipe_is_canvas(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_CANVAS);
}
