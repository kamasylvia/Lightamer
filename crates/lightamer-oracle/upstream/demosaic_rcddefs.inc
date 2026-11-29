#ifndef DT_RCD_TILESIZE
#define DT_RCD_TILESIZE 112
#endif
#ifdef FP_FAST_FMAF
  #define DT_FMA(x, y, z) fmaf(x, y, z)
#else
  #define DT_FMA(x, y, z) ((x) * (y) + (z))
#endif
