void modify_roi_out(dt_iop_module_t *self,
                    dt_dev_pixelpipe_iop_t *piece,
                    dt_iop_roi_t *roi_out,
                    const dt_iop_roi_t *const roi_in)
{
  *roi_out = *roi_in;
  roi_out->x = 0;
  roi_out->y = 0;
}

void modify_roi_in(dt_iop_module_t *self,
                   dt_dev_pixelpipe_iop_t *piece,
                   const dt_iop_roi_t *roi_out,
                   dt_iop_roi_t *roi_in)
{
  *roi_in = *roi_out;
  roi_in->x = MAX(0, roi_out->x / roi_out->scale);
  roi_in->y = MAX(0, roi_out->y / roi_out->scale);

  roi_in->width = MAX(8, roi_out->width / roi_out->scale);
  roi_in->height = MAX(8, roi_out->height / roi_out->scale);
  roi_in->scale = 1.0f;
}
