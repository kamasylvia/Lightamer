void process(
        dt_iop_module_t *self,
        dt_dev_pixelpipe_iop_t *piece,
        const void *const ivoid,
        void *const ovoid,
        const dt_iop_roi_t *const roi_in,
        const dt_iop_roi_t *const roi_out)
{
  if(!dt_iop_have_required_input_format(4 /*we need full-color pixels*/, self, piece->colors,
                                         ivoid, ovoid, roi_in, roi_out))
    return;

  dt_iop_dither_data_t *data = piece->data;

  if(data->dither_type == DITHER_RANDOM)
    _process_random(self, piece, ivoid, ovoid, roi_in, roi_out);
  else if(data->dither_type & POSTERIZE_FLAG)
    _process_posterize(self, piece, ivoid, ovoid, roi_in, roi_out);
  else
  {
    const gboolean fastmode = dt_pipe_is_fast(piece->pipe);
    _process_floyd_steinberg(self, piece, ivoid, ovoid, roi_in, roi_out, fastmode);
  }
}
