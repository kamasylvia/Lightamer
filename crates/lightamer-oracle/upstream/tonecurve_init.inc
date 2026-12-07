void init(dt_iop_module_t *self)
{
  dt_iop_default_init(self);

  self->request_histogram |=  (DT_REQUEST_ON | DT_REQUEST_EXPANDED);

  dt_iop_tonecurve_params_t *d = self->default_params;

  d->tonecurve_nodes[0] = 2;
  d->tonecurve_nodes[1] =
  d->tonecurve_nodes[2] = 3;
  d->tonecurve[0][1].x = d->tonecurve[0][1].y =
    d->tonecurve[1][2].x = d->tonecurve[1][2].y =
    d->tonecurve[2][2].x = d->tonecurve[2][2].y = 1.0f;

  d->tonecurve[1][1].x = d->tonecurve[1][1].y =
    d->tonecurve[2][1].x = d->tonecurve[2][1].y = 0.5f;
}
