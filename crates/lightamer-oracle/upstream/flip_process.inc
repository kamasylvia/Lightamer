void process(dt_iop_module_t *self,
             dt_dev_pixelpipe_iop_t *piece,
             const void *const ivoid,
             void *const ovoid,
             const dt_iop_roi_t *const roi_in,
             const dt_iop_roi_t *const roi_out)
{
  const dt_iop_flip_data_t *d = piece->data;

  _flip_axis_t ax, ay;
  _axis(piece, d->orientation, roi_out, TRUE, &ax);
  _axis(piece, d->orientation, roi_out, FALSE, &ay);

  _gather((float *)ovoid, (const float *)ivoid, piece->colors, roi_in, roi_out,
          (d->orientation & ORIENTATION_SWAP_XY) != 0, &ax, &ay);
}
