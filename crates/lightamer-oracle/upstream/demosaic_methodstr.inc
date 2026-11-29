static const char *_method_str(const int method)
{
  switch(method)
  {
    case DT_IOP_DEMOSAIC_PPG:
      return "PPG";
    case DT_IOP_DEMOSAIC_AMAZE:
      return "AMAZE";
    case DT_IOP_DEMOSAIC_VNG4:
      return "VNG4";
    case DT_IOP_DEMOSAIC_RCD:
      return "RCD";
    case DT_IOP_DEMOSAIC_LMMSE:
      return "LMMSE";
    case DT_IOP_DEMOSAIC_PASSTHROUGH_MONOCHROME:
      return "PASSTHROUGH_MONOCHROME";
    case DT_IOP_DEMOSAIC_PASSTHROUGH_COLOR:
      return "PASSTHROUGH_COLOR";
    case DT_IOP_DEMOSAIC_VNG:
      return "VNG";
    case DT_IOP_DEMOSAIC_MARKESTEIJN:
      return "MARKESTEIJN";
    case DT_IOP_DEMOSAIC_MARKESTEIJN_3:
      return "MARKESTEIJN_3";
    case DT_IOP_DEMOSAIC_FDC:
      return "FDC";
    case DT_IOP_DEMOSAIC_PASSTHR_MONOX:
      return "PASSTHROUGH_MONOCHROME";
    case DT_IOP_DEMOSAIC_PASSTHR_COLORX:
      return "PASSTHROUGH_COLOR";
    case DT_IOP_DEMOSAIC_MONO:
      return "DT_IOP_DEMOSAIC_MONO";
    default:
      return "UNKNOWN";
  }
}
