static inline gboolean dt_pipe_is_preview(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_PREVIEW);
}
static inline gboolean dt_pipe_is_preview2(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_PREVIEW2);
}
static inline gboolean dt_pipe_is_screen(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_SCREEN);
}
static inline gboolean dt_pipe_is_image(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_IMAGE);
}
static inline gboolean dt_pipe_is_image_final(const dt_dev_pixelpipe_t *pipe)
{
  return (pipe->type & DT_DEV_PIXELPIPE_IMAGE_FINAL);
}
