static const dt_dng_gain_map_t *_gain_map(dt_iop_module_t *self,
                                          dt_dev_pixelpipe_iop_t *const piece)
{
  const dt_iop_demosaic_data_t *d = piece->data;
  if(!d->dng_gainmap || piece->filters == 0) return NULL;
  return dt_dng_gain_map_opcode3(&self->dev->image_storage);
}

/* Apply the map to a 4-channel float buffer covering roi, in raw sensor
   coordinates. step is how many raw pixels one buffer pixel spans. */
static void _apply_gain_map(dt_iop_module_t *self,
                            dt_dev_pixelpipe_iop_t *const piece,
                            const dt_dng_gain_map_t *gm,
                            float *const buf,
                            const dt_iop_roi_t *const roi,
                            const int devid)
{
  const dt_image_t *const image = &self->dev->image_storage;
  const float x0 = (float)image->crop_x + roi->x / roi->scale;
  const float y0 = (float)image->crop_y + roi->y / roi->scale;
  const float step = 1.0f / roi->scale;
  dt_print_pipe(DT_DEBUG_PIPE, "dng gainmap", piece->pipe, self, devid, roi, NULL,
                "OpcodeList3 %ux%u map, %u planes; raw origin=%.1f,%.1f step=%.3f",
                gm->map_points_h, gm->map_points_v, gm->map_planes, x0, y0, step);
  dt_dng_gain_map_apply(gm, image, buf, buf, roi->width, roi->height, x0, y0, step);
}
