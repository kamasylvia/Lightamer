static void _get_crop_offset(dt_iop_module_t *self,
                              dt_dev_pixelpipe_iop_t *piece,
                              float *crop_left,
                              float *crop_top)
{
  dt_iop_roi_t roi_in = piece->buf_in, roi_out;
  self->modify_roi_out(self, piece, &roi_out, &roi_in);

  *crop_left = roi_out.x;
  *crop_top  = roi_out.y;
}
