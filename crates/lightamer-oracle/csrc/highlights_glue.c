// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: scalar fill for highlights params, so Rust never mirrors the C
// struct layout; plus an empty reload_defaults (upstream's needs the
// GUI/dev/history, so the oracle never runs it — callers always pass
// explicit params).
#include "dt_shim.h"

#include "highlights_types.inc"

void oracle_highlights_fill(void *out, int mode, float blend_l, float blend_c, float strength,
                            float clip, float noise_level, int iterations, int scales,
                            float candidating, float combine, int recovery, float solid_color)
{
  dt_iop_highlights_params_t *p = (dt_iop_highlights_params_t *)out;
  p->mode = mode;
  p->blendL = blend_l;
  p->blendC = blend_c;
  p->strength = strength;
  p->clip = clip;
  p->noise_level = noise_level;
  p->iterations = iterations;
  p->scales = scales;
  p->candidating = candidating;
  p->combine = combine;
  p->recovery = recovery;
  p->solid_color = solid_color;
}

size_t oracle_highlights_params_size(void)
{
  return sizeof(dt_iop_highlights_params_t);
}

void highlights_reload_defaults(dt_iop_module_t *self)
{
  (void)self;
}
