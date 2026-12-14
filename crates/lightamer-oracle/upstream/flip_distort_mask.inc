void distort_mask(dt_iop_module_t *self,
                  dt_dev_pixelpipe_iop_t *piece,
                  const float *const in,
                  float *const out,
                  const dt_iop_roi_t *const roi_in,
                  const dt_iop_roi_t *const roi_out)
{
  const dt_iop_flip_data_t *d = piece->data;

  _flip_axis_t ax, ay;
  _axis(piece, d->orientation, roi_out, TRUE, &ax);
  _axis(piece, d->orientation, roi_out, FALSE, &ay);

  _gather(out, in, 1, roi_in, roi_out,
          (d->orientation & ORIENTATION_SWAP_XY) != 0, &ax, &ay);
}
