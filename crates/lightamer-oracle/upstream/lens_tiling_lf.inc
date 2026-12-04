static void _tiling_callback_lf(dt_iop_module_t *self,
                                dt_dev_pixelpipe_iop_t *piece,
                                const dt_iop_roi_t *roi_in,
                                const dt_iop_roi_t *roi_out,
                                dt_develop_tiling_t *tiling)
{
  tiling->factor = 4.5f; // in + out + tmp + tmpbuf
  tiling->maxbuf = 1.5f;
  tiling->overhead = 0;
  tiling->overlap = 4;
  tiling->align = 1;
  dt_iop_lens_data_t *d = (dt_iop_lens_data_t *)piece->data;
  if(d->v_strength != 0.0f) tiling->factor += 1.0f;
}
