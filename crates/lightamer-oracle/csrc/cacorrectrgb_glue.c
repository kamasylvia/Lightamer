// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: scalar fill for cacorrectrgb params, so Rust never mirrors the C
// struct layout; plus the params-size helper, same shape as
// `cacorrect_glue.c`.
#include "dt_shim.h"

#include "cacorrectrgb_types.inc"

void oracle_cacorrectrgb_fill(void *out, int guide, float radius, float strength, int mode,
                              int refine)
{
  dt_iop_cacorrectrgb_params_t *p = (dt_iop_cacorrectrgb_params_t *)out;
  p->guide_channel = guide;
  p->radius = radius;
  p->strength = strength;
  p->mode = mode;
  p->refine_manifolds = refine;
}

size_t oracle_cacorrectrgb_params_size(void)
{
  return sizeof(dt_iop_cacorrectrgb_params_t);
}
