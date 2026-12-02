void init_pipe(dt_iop_module_t *self,
               dt_dev_pixelpipe_t *pipe,
               dt_dev_pixelpipe_iop_t *piece)
{
  piece->data = dt_alloc1_align_type(dt_iop_colorin_data_t);
  dt_iop_colorin_data_t *d = piece->data;
  d->output_rgb = FALSE;
  d->work_profile = NULL;
  d->input = NULL;
  d->nrgb = NULL;
  d->xform_cam_out = NULL;
  d->xform_cam_nrgb = NULL;
  d->xform_nrgb_out = NULL;
  d->clut = NULL;
  d->hsm = NULL;
}

void cleanup_pipe(dt_iop_module_t *self,
                  dt_dev_pixelpipe_t *pipe,
                  dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_colorin_data_t *d = piece->data;
  if(d->input && d->clear_input) dt_colorspaces_cleanup_profile(d->input);
  if(d->xform_cam_out)
  {
    cmsDeleteTransform(d->xform_cam_out);
    d->xform_cam_out = NULL;
  }
  if(d->xform_cam_nrgb)
  {
    cmsDeleteTransform(d->xform_cam_nrgb);
    d->xform_cam_nrgb = NULL;
  }
  if(d->xform_nrgb_out)
  {
    cmsDeleteTransform(d->xform_nrgb_out);
    d->xform_nrgb_out = NULL;
  }

  g_free(d->hsm);
  dt_free_align(d->clut);
  dt_free_align(piece->data);
  piece->data = NULL;
}
