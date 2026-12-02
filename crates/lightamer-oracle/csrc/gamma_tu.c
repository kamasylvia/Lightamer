// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim gamma fragments in dependency
// order. Upstream callback names collide across modules (every iop defines
// `flags`/`default_colorspace`), so the common names are macro-renamed to
// gamma_* before the verbatim includes; the .inc bytes stay untouched. The
// mask/channel display arms (`_channel_display_*`, `_mask_display`) and
// `dt_ioppr_device_to_output` are not extracted: normal mode is
// `_copy_output()`, and the oracle never enables a mask display.
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include "highlights_simd.inc"
#include "pipe_type_enum.inc"

#include "gamma_types.inc"

#define default_group gamma_default_group
#define flags gamma_flags
#define default_colorspace gamma_default_colorspace
#include "gamma_desc.inc"
#undef default_group
#undef flags
#undef default_colorspace

#include "gamma_copy.inc"

// Upstream `process()` normal arm: the 4-channel / equal-shape gate then
// `_copy_output()`; mask displays are out of scope (B14).
void gamma_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                   const void *const ivoid, void *const ovoid,
                   const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  (void)self;
  if(piece->colors != 4) return;
  if(roi_in->width != roi_out->width || roi_in->height != roi_out->height) return;
  const size_t buffsize = (size_t)roi_out->width * (size_t)roi_out->height * 4;
  _copy_output(ivoid, ovoid, buffsize);
}

// --- vtab glue -------------------------------------------------------------
void gamma_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                     dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
}

void gamma_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
}

void gamma_reload_defaults(dt_iop_module_t *self)
{
  (void)self;
}

void gamma_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                         dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)params;
  (void)pipe;
  (void)piece;
}

void gamma_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

void gamma_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

size_t oracle_gamma_params_size(void)
{
  return sizeof(dt_iop_gamma_params_t);
}

void oracle_gamma_fill(void *out, float gamma, float linear)
{
  dt_iop_gamma_params_t *p = (dt_iop_gamma_params_t *)out;
  p->gamma = gamma;
  p->linear = linear;
}
