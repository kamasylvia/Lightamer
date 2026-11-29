void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *p1,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_highlights_params_t *p = (dt_iop_highlights_params_t *)p1;
  dt_iop_highlights_data_t *d = piece->data;

  memcpy(d, p, sizeof(*p));

  const dt_image_t *img = &piece->pipe->image;
  const uint32_t filters = img->buf_dsc.filters;
  const gboolean rawprep = dt_image_is_rawprepare_supported(img);
  const gboolean linear = filters == 0;
  const gboolean is_4bayer = img->flags & DT_IMAGE_4BAYER;

  // for non-raws always use clip; an unknown stored mode would index
  // highlights_clip_magics[] out of bounds, and processing treats it as clip anyway
  if(!rawprep || is_4bayer || (unsigned)d->mode > DT_IOP_HIGHLIGHTS_OPPOSED)
    d->mode = DT_IOP_HIGHLIGHTS_CLIP;

  // no OpenCL for DT_IOP_HIGHLIGHTS_INPAINT and DT_IOP_HIGHLIGHTS_SEGMENTS
  const gboolean use_opposed = d->mode == DT_IOP_HIGHLIGHTS_OPPOSED;

  piece->process_cl_ready = ((d->mode == DT_IOP_HIGHLIGHTS_INPAINT) || (d->mode == DT_IOP_HIGHLIGHTS_SEGMENTS)) ? FALSE : TRUE;

  if((d->mode == DT_IOP_HIGHLIGHTS_SEGMENTS) || use_opposed)
    piece->process_tiling_ready = FALSE;

  dt_iop_highlights_gui_data_t *g = self->gui_data;
  if(self->dev->gui_attached && g)
  {
    const gboolean fullpipe = dt_pipe_is_full(piece->pipe);
    const gboolean fresh_raw = dt_image_is_raw(img) && !dt_image_altered(img->id);
    dt_iop_gui_enter_critical_section(self);
    if(linear && fullpipe)
    {
      if(g->hlr_mask_mode == DT_HIGHLIGHTS_MASK_CLIPPED)
        piece->process_cl_ready = FALSE;
    }

    /** Please note that as dt_image_altered() uses hash from the database this might
        report an image as not altered until first edits are written to it.
    */
    if(fullpipe && !g->oppresult && fresh_raw && use_opposed)
      g->opprequest = TRUE;
    dt_iop_gui_leave_critical_section(self);
  }
}
