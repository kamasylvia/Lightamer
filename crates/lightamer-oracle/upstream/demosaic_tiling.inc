static gboolean _tiling_requirements(dt_iop_module_t *self,
                                     dt_dev_pixelpipe_iop_t *const piece,
                                     const dt_iop_roi_t *const roi_in,
                                     const dt_iop_roi_t *const roi_out,
                                     const gboolean dual,
                                     const gboolean greens,
                                     const gboolean direct,
                                     const gboolean capture,
                                     const gboolean gpu,
                                     const dt_iop_demosaic_method_t method,
                                     int *overlap,
                                     int *valid_rows,
                                     int *tile_height,
                                     int *num_tiles)
{
  dt_dev_pixelpipe_t *const pipe = piece->pipe;
  const int devid = pipe->devid;
  const int width = roi_in->width;
  const int height = roi_in->height;

  const int64_t allmem = gpu ? dt_opencl_get_device_available(devid) : dt_get_available_mem();
  const int64_t psize = sizeof(float) * width * height;
  const int64_t opsize = sizeof(float) * roi_out->width * roi_out->height * 4;
  // in & out buffers
  int64_t avail = allmem - psize - opsize;
  // for temporary output if not direct
  if(!direct) avail -= psize * 4;
  // green equilibration
  if(greens) avail -= psize;

  // the OpenCL Markesteijn code works in internal bands using about this much for its buffers
  if(gpu && (method == DT_IOP_DEMOSAIC_MARKESTEIJN || method == DT_IOP_DEMOSAIC_MARKESTEIJN_3))
    avail -= (int64_t)256 * DT_MEGA;

  int64_t untiled_avail = avail;
  if(dual) untiled_avail -= psize * 5;

  int perpix = 4;
  int border = 8;
  switch(method)
  {
    case DT_IOP_DEMOSAIC_MARKESTEIJN_3:
      // the OpenCL code bands internally, see process_markesteijn_cl()
      perpix = gpu ? 4 : 48;
      border = 18;
      break;
    case DT_IOP_DEMOSAIC_MARKESTEIJN:
      perpix = gpu ? 4 : 25;
      border = 12;
      break;
    case DT_IOP_DEMOSAIC_FDC:
      perpix = 25;
      border = 12;
      break;
    case DT_IOP_DEMOSAIC_RCD:
      perpix = gpu ? 10 : 2;
      border = 10;
      break;
    case DT_IOP_DEMOSAIC_LMMSE:
      // the OpenCL code keeps 6 planes with the 4 pixel border of the CPU
      // tiles, and its passes reach 25 pixels from a tile edge in refine mode
      perpix = gpu ? 8 : 2;
      border = gpu ? 26 : 10;
      break;
    case DT_IOP_DEMOSAIC_PPG:
      perpix = 4;
      border = 8;
      break;
    case DT_IOP_DEMOSAIC_AMAZE:
      // the OpenCL code keeps 12 planes, each CPU tile stored on its own
      // (160x160 per 128x128 pixels), plus input and output
      perpix = gpu ? 21 : 2;
      border = gpu ? 16 : 6;
      break;
    case DT_IOP_DEMOSAIC_VNG4:
      perpix = 4;
      border = 6;
      break;
    case DT_IOP_DEMOSAIC_VNG:
      perpix = 4;
      border = 6;
      break;
    case DT_IOP_DEMOSAIC_MONO:
      perpix = 1;
      border = 0;
      break;
    case DT_IOP_DEMOSAIC_PASSTHROUGH_MONOCHROME:
    case DT_IOP_DEMOSAIC_PASSTHROUGH_COLOR:
    case DT_IOP_DEMOSAIC_PASSTHR_MONOX:
    case DT_IOP_DEMOSAIC_PASSTHR_COLORX:
      perpix = 1;
      border = 0;
      break;

    default:
      perpix = 4;
      border = 8;
  }

  if(capture)
  {
    perpix = MAX(perpix, 6);
    border = border + 6;
  }

  const int per_row = perpix * sizeof(float) * width;
  const int max_rows = avail / per_row / (gpu ? 5 : 4);
  const int untiled_max_rows = untiled_avail / per_row;

  dt_print(DT_DEBUG_PIPE | DT_DEBUG_TILING | DT_DEBUG_VERBOSE,
            "%s requirements: allmem=%dMB avail=%dMB untiled_avail=%dMB perpix=%d max_row=%d tile_max_row=%d",
            gpu ? "OpenCL" : "CPU", (int)(allmem / DT_MEGA), (int)(untiled_avail / DT_MEGA), (int)(avail / DT_MEGA),
            perpix, untiled_max_rows, max_rows);

  if(untiled_max_rows >= height) return FALSE;

  const int vsnapper = piece->filters == 9 ? 6 : 2;
  const int t_height = vsnapper * (max_rows / vsnapper);
  const int v_height = t_height - 2*border;
  const int n_tiles = (height + v_height - 1) / v_height;

  *overlap = border;
  *valid_rows = v_height;
  *tile_height = t_height;
  *num_tiles = n_tiles;
  return TRUE;
}
