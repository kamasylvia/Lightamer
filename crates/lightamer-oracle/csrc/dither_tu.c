// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim tea + dither fragments in
// dependency order. Upstream callback names collide across modules (every
// iop defines `process`/`commit_params`), so the common names are
// macro-renamed to dither_* before the verbatim includes; the .inc bytes
// stay untouched. The OpenCL path, presets, legacy params, and the GUI are
// not extracted: pixels and commit are what the gates compare.
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include "highlights_simd.inc"
#include "imageio_levels.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "pipe_final_pred.inc"
#include "highlights_fast_pred.inc"
#include "copy_pixel.inc"
#include "dither_math.inc"
#include "tea.inc"

#include "dither_types.inc"
#include "dither_quant.inc"
#include "dither_poster_levels.inc"
#include "dither_parameters.inc"
#include "dither_fs.inc"
#include "dither_random.inc"
#include "dither_posterize.inc"

#define process dither_process
#define commit_params dither_commit_params
#define init_pipe dither_init_pipe
#define cleanup_pipe dither_cleanup_pipe
#include "dither_process.inc"
#include "dither_commit.inc"
#include "dither_pipe.inc"
#undef process
#undef commit_params
#undef init_pipe
#undef cleanup_pipe

// --- vtab glue -------------------------------------------------------------
void dither_reload_defaults(dt_iop_module_t *self)
{
  (void)self;
}

void dither_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                           dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

void dither_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

int dither_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                       dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

size_t oracle_dither_params_size(void)
{
  return sizeof(dt_iop_dither_params_t);
}

void oracle_dither_fill(void *out, int dither_type, float damping)
{
  dt_iop_dither_params_t *p = (dt_iop_dither_params_t *)out;
  memset(p, 0, sizeof(*p));
  p->dither_type = (dt_iop_dither_type_t)dither_type;
  p->random.damping = damping;
}

// --- direct process entries ------------------------------------------------
// The gates call the verbatim `process` straight at explicit params, pipe
// type, and levels: like one chain stage, minus the chain. `levels` is the
// `dt_imageio_levels_t` bits `pipe->levels` carries. `fast` sets the FAST
// pipe bit selecting the fast Floyd-Steinberg arm.
int oracle_dither_run(int dither_type, float damping, int pipe_type, int levels,
                      const float *in, float *out, int width, int height, float scale,
                      int fast)
{
  static _Thread_local dt_develop_t dev;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  self.dev = &dev;
  pipe.type = pipe_type | (fast ? DT_DEV_PIXELPIPE_FAST : 0);
  pipe.iscale = 1.0f;
  pipe.levels = levels;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = 1.0f;
  piece.colors = 4;
  piece.process_tiling_ready = TRUE;
  piece.process_cl_ready = TRUE;
  dt_iop_roi_t roi;
  roi.x = 0;
  roi.y = 0;
  roi.width = width;
  roi.height = height;
  roi.scale = scale;
  piece.buf_in = roi;
  dt_iop_dither_params_t params;
  oracle_dither_fill(&params, dither_type, damping);
  dither_init_pipe(&self, &pipe, &piece);
  dither_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dither_process(&self, &piece, in, out, &roi, &roi);
  dither_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}
