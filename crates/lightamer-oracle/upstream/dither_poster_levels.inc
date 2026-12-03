static int _get_posterize_levels(const dt_iop_dither_data_t *const data)
{
  int levels = 65536;
  switch(data->dither_type)
  {
    case POSTER_2:
      levels = 2;
      break;
    case POSTER_3:
      levels = 3;
      break;
    case POSTER_4:
      levels = 4;
      break;
    case POSTER_5:
      levels = 5;
      break;
    case POSTER_6:
      levels = 6;
      break;
    case POSTER_7:
      levels = 7;
      break;
    case POSTER_8:
      levels = 8;
      break;
    default:
      // this function won't ever be called for FS or random-noise dithering
      __builtin_unreachable();
      break;
  }
  return levels;
}
