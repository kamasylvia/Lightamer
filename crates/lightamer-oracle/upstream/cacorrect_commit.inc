/** commit is the synch point between core and gui, so it copies params to pipe data. */
void commit_params(dt_iop_module_t *self, dt_iop_params_t *params, dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_cacorrect_params_t *p = (dt_iop_cacorrect_params_t *)params;
  dt_iop_cacorrect_data_t *d =  piece->data;

  if(!dt_image_is_bayerRGB(&self->dev->image_storage)) piece->enabled = FALSE;

  d->iterations = p->iterations;
  d->avoidshift = p->avoidshift;
}
