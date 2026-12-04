const dt_iop_lens_method_t _get_method(dt_iop_module_t *self,
                                       dt_iop_lens_method_t method)
{
  // currently we have only two methods. If new methods will be added
  // a default order of fallback methods should be defined to keeps
  // reproducibilty

  // prefer provided method if available
  if(method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA
     && !_have_embedded_metadata(self))
  {
    // fallback to Lensfun method
    method = DT_IOP_LENS_METHOD_LENSFUN;
  }

  // FIXME: do we want to fallback to vignette only?
  return method;
}

void commit_params(dt_iop_module_t *self,
                   dt_iop_params_t *p1,
                   dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece)
{
  dt_iop_lens_params_t *p = (dt_iop_lens_params_t *)p1;
  dt_iop_lens_data_t *d = (dt_iop_lens_data_t *)piece->data;

  if(!p->has_been_set)
  {
    /*
     * user did not modify anything in gui after autodetection - let's
     * use current default_params as params with the exception of the
     * method that must be kept for presets and mass-export
     */
    const dt_iop_lens_method_t method = p->method;
    p = (dt_iop_lens_params_t *)self->default_params;
    p->method = _get_method(self, method);
  }

  // stored params need not terminate the camera and lens names
  p->camera[sizeof(p->camera) - 1] = '\0';
  p->lens[sizeof(p->lens) - 1] = '\0';

  d->method = p->method;
  d->modify_flags = p->modify_flags;

  if(dt_image_is_monochrome(&self->dev->image_storage))
    d->modify_flags &= ~DT_IOP_LENS_MODIFY_FLAG_TCA;

  d->params_hash = dt_hash(DT_INITHASH, p, sizeof(dt_iop_lens_params_t));
  d->params_hash = dt_hash(d->params_hash, &d->modify_flags, sizeof(d->modify_flags));

  d->v_strength = p->v_strength;
  d->v_radius = p->v_radius;
  d->v_steepness = p->v_steepness;

  piece->process_cl_ready = TRUE;

  if(d->method == DT_IOP_LENS_METHOD_LENSFUN)
  {
    _commit_params_lf(self, p, pipe, piece);
  }
  else if(d->method == DT_IOP_LENS_METHOD_EMBEDDED_METADATA)
  {
    _commit_params_md(self, p, pipe, piece);
  }
  else
   _commit_params_vig(self, p, pipe, piece);
}
