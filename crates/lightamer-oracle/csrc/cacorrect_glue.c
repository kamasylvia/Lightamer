// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: scalar fill for cacorrect params, so Rust never mirrors the C
// struct layout; plus the params-size helper, same shape as
// `hotpixels_glue.c`.
#include "dt_shim.h"

#include "cacorrect_types.inc"

void oracle_cacorrect_fill(void *out, int avoidshift, int iterations)
{
  dt_iop_cacorrect_params_t *p = (dt_iop_cacorrect_params_t *)out;
  p->avoidshift = avoidshift;
  p->iterations = iterations;
}

size_t oracle_cacorrect_params_size(void)
{
  return sizeof(dt_iop_cacorrect_params_t);
}
