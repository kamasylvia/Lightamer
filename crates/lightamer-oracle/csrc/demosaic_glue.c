// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: scalar fill for demosaic params, so Rust never mirrors the C
// struct layout. The roi pair is verbatim (demosaic implements its own),
// renamed to demosaic_* in demosaic_tu.c like the other callbacks.
#include "dt_shim.h"

#include "demosaic_types.inc"

void oracle_demosaic_fill(void *out, int green_eq, float median_thrs, int color_smoothing,
                          int method, int lmmse_refine, float dual_thrs, float cs_radius,
                          float cs_thrs, float cs_boost, int cs_iter, float cs_center,
                          int cs_enabled, float moire_thrs, float moire_mix, int dng_gainmap)
{
  dt_iop_demosaic_params_t *p = (dt_iop_demosaic_params_t *)out;
  p->green_eq = green_eq;
  p->median_thrs = median_thrs;
  p->color_smoothing = color_smoothing;
  p->demosaicing_method = method;
  p->lmmse_refine = lmmse_refine;
  p->dual_thrs = dual_thrs;
  p->cs_radius = cs_radius;
  p->cs_thrs = cs_thrs;
  p->cs_boost = cs_boost;
  p->cs_iter = cs_iter;
  p->cs_center = cs_center;
  p->cs_enabled = cs_enabled;
  p->moire_thrs = moire_thrs;
  p->moire_mix = moire_mix;
  p->dng_gainmap = dng_gainmap;
}

size_t oracle_demosaic_params_size(void)
{
  return sizeof(dt_iop_demosaic_params_t);
}
