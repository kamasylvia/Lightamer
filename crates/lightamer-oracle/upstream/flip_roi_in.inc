void modify_roi_in(dt_iop_module_t *self,
                   dt_dev_pixelpipe_iop_t *piece,
                   const dt_iop_roi_t *roi_out,
                   dt_iop_roi_t *roi_in)
{
  const dt_iop_flip_data_t *d = piece->data;
  *roi_in = *roi_out;

  _flip_axis_t ax, ay;
  _axis(piece, d->orientation, roi_out, TRUE, &ax);
  _axis(piece, d->orientation, roi_out, FALSE, &ay);

  roi_in->x = ax.lo;
  roi_in->y = ay.lo;
  roi_in->width = ax.hi - ax.lo + 1;
  roi_in->height = ay.hi - ay.lo + 1;
}
