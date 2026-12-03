static int _get_dither_parameters(
        const dt_iop_dither_data_t *const data,
        const dt_dev_pixelpipe_iop_t *const piece,
        const float scale,
        unsigned int *const restrict levels)
{
  int graymode = -1;
  *levels = 65536;
  const int l1 = floorf(1.0f + dt_log2f(1.0f / scale));
  const int bds = dt_pipe_is_export(piece->pipe) ? 1 : l1 * l1;
  switch(data->dither_type)
  {
    case DITHER_FS1BIT:
      graymode = 1;
      *levels = MAX(2, MIN(bds + 1, 256));
      break;
    case DITHER_FS1BIT_COLOR:
      graymode = 0;
      *levels = MAX(2, MIN(bds + 1, 4));
      break;
    case DITHER_FS2BIT_GRAY:
      graymode = 1;
      *levels = 4;
      break;
    case DITHER_FS2BIT:
      graymode = 0;
      *levels = 4;
      break;
    case DITHER_FS4BIT_GRAY:
      graymode = 1;
      *levels = MAX(16, MIN(15 * bds + 1, 256));
      break;
    case DITHER_FS4BIT:
      graymode = 0;
      *levels = 16;
      break;
    case DITHER_FS6BIT_GRAY:
      graymode = 1;
      *levels = MAX(64, MIN(63 * bds + 1, 256));
      break;
    case DITHER_FS8BIT:
      graymode = 0;
      *levels = 256;
      break;
    case DITHER_FS16BIT:
      graymode = 0;
      *levels = 65536;
      break;
    case DITHER_FSAUTO:
      switch(piece->pipe->levels & IMAGEIO_CHANNEL_MASK)
      {
        case IMAGEIO_RGB:
          graymode = 0;
          break;
        case IMAGEIO_GRAY:
          graymode = 1;
          break;
      }

      switch(piece->pipe->levels & IMAGEIO_PREC_MASK)
      {
        case IMAGEIO_INT8:
          *levels = 256;
          break;
        case IMAGEIO_INT10:
          *levels = 1024;
          break;
        case IMAGEIO_INT12:
          *levels = 4096;
          break;
        case IMAGEIO_INT16:
          *levels = 65536;
          break;
        case IMAGEIO_BW:
          *levels = 2;
          break;
        case IMAGEIO_INT32:
        case IMAGEIO_FLOAT:
        default:
          graymode = -1;
          break;
      }
      // no automatic dithering for preview and thumbnail
      if(dt_pipe_is_preview(piece->pipe) || dt_pipe_is_thumb(piece->pipe))
      {
        graymode = -1;
      }
      break;
    default:
      // this function won't ever be called for that type
      // instead, process_random() or process_posterize() will be called
      __builtin_unreachable();
      break;
  }
  return graymode;
}
