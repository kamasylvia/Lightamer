float dt_image_get_sensor_ratio(const dt_image_t *img)
{
  const float sw = MAX(1, img->p_width);
  const float sh = MAX(1, img->p_height);
  return sw > sh ? sw / sh : sh / sw;
}
