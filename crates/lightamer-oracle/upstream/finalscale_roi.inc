void modify_roi_in(dt_iop_module_t *self,
                   dt_dev_pixelpipe_iop_t *piece,
                   const dt_iop_roi_t *const roi_out,
                   dt_iop_roi_t *roi_in)
{
  *roi_in = *roi_out;

  roi_in->x /= roi_out->scale;
  roi_in->y /= roi_out->scale;
/*
  Keep <= v4.2 code here as reference

  That lead to rounded-down width&height so if in case of a scale of 1
  both would be one less than roi_out dimensions. This is bad because
  we have to fight the missing data by adopting either scale or size
  in dt_imageio_export_with_flags() leading to either reduced size or
  some slight upscale of the output image.

  // out = in * scale + .5f to more precisely round to user input in
  // export module:

  roi_in->width  = (roi_out->width  - .5f)/roi_out->scale;
  roi_in->height = (roi_out->height - .5f)/roi_out->scale;
*/

  // always avoid
  // - expanding roi_in dimensions to more than what is provided
  // - processing micro-sizes
  roi_in->width  = MAX(16, MIN(ceilf(roi_out->width / roi_out->scale),
                               piece->buf_in.width));
  roi_in->height = MAX(16, MIN(ceilf(roi_out->height / roi_out->scale),
                               piece->buf_in.height));

  // a tile must reach the input row and column under its last output pixel;
  // the truncated x/y above can leave its far edge one short of that, and
  // at the image border no overlap makes up for it
  if(piece->pipe->tiling)
  {
    const int x_end = ceilf((roi_out->x + roi_out->width) / roi_out->scale);
    const int y_end = ceilf((roi_out->y + roi_out->height) / roi_out->scale);
    roi_in->width = MAX(roi_in->width,
                        MIN(x_end, piece->buf_in.width) - roi_in->x);
    roi_in->height = MAX(roi_in->height,
                         MIN(y_end, piece->buf_in.height) - roi_in->y);
  }

  roi_in->scale = 1.0f;

  if(_gui_fullpipe(piece))
  {
    roi_in->x = 0;
    roi_in->y = 0;
    roi_in->width = piece->buf_in.width;
    roi_in->height = piece->buf_in.height;
  }

#ifdef HAVE_OPENCL
  if(roi_out->scale > 1.0f && !piece->pipe->tiling
     && !_upscale_fits_device(piece, roi_in, roi_out))
    piece->process_cl_ready = FALSE;
#endif
}
