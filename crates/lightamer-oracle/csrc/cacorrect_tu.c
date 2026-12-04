// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim cacorrect fragments in
// dependency order (leaf statics before their callers). Upstream callback
// names collide across modules (every iop defines `process`), so the
// common names are macro-renamed to cacorrect_* before the verbatim
// includes; the .inc bytes stay untouched.
//
// Shared fragments reused, no new lines: `pipe_type_enum.inc` (pipe bits),
// `highlights_fast_pred.inc` (`dt_pipe_is_fast`), `temperature_preview_pred.inc`
// (`dt_pipe_is_preview`), `highlights_simd.inc` (cacheline widths, `max3f`/
// `min3f`), `demosaic_alloc.inc` (aligned float alloc pair),
// `gaussian_types.inc` (`dt_gaussian_*` declarations; the bodies link from
// the gaussian TU), `gaussian_clampf.inc` (`CLAMPF`), `demosaic_math.inc`
// (`sqrf`/`mixf`, plus the harmless `feqf`), and `processed_max.inc` (`FC`
// plus the processed extrema). The roi copy links from the highlights TU
// (`dt_iop_copy_image_roi`); the scaled copy and the Bayer predicate are
// new fragments (nothing extracted them yet).
#include "dt_shim.h"

#include <sys/types.h> // ssize_t for the verbatim linear solver

#include "oracle_abi.h"
#include "pipe_type_enum.inc"
#include "highlights_fast_pred.inc"
#include "temperature_preview_pred.inc"
#include "highlights_simd.inc"
#include "demosaic_alloc.inc"
#include "gaussian_types.inc"
#include "gaussian_clampf.inc"
#include "demosaic_math.inc"
#include "cacorrect_median9.inc"
#include "processed_max.inc"
#include "cacorrect_scaled_copy.inc"
#include "cacorrect_bayer_pred.inc"
#include "cacorrect_types.inc"

#define process cacorrect_process
#define commit_params cacorrect_commit_params
#define reload_defaults cacorrect_reload_defaults
#define init_pipe cacorrect_init_pipe
#define cleanup_pipe cacorrect_cleanup_pipe
#define modify_roi_out cacorrect_modify_roi_out
#define modify_roi_in cacorrect_modify_roi_in
#define distort_mask cacorrect_distort_mask
#include "cacorrect_lineq.inc"
#include "cacorrect_process.inc"
#include "cacorrect_roi.inc"
#include "cacorrect_commit.inc"
#include "cacorrect_pipe.inc"
#include "cacorrect_defaults.inc"
#undef process
#undef commit_params
#undef reload_defaults
#undef init_pipe
#undef cleanup_pipe
#undef modify_roi_out
#undef modify_roi_in
#undef distort_mask

// --- direct entries --------------------------------------------------------
// The gates call the verbatim `process` straight at explicit params, pipe
// type, processed maxima, and CFA: like one chain stage, minus the chain.
// `fast` sets the FAST pipe bit selecting the `run_fast` leg. `bayer` marks
// the image a Bayer RAW for the commit gate (`dt_image_is_bayerRGB`).
// Disabled pieces copy through, like the pixelpipe scheduler skipping them.
int oracle_cacorrect_run(int avoidshift, int iterations, int pipe_type, int fast,
                         const float *processed_maximum, uint32_t filters, int bayer,
                         const float *in, float *out, int width, int height, float scale)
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
  dev.image_storage.flags = bayer ? DT_IMAGE_RAW : 0;
  dev.image_storage.buf_dsc.filters = filters;
  pipe.image = dev.image_storage;
  pipe.type = pipe_type | (fast ? DT_DEV_PIXELPIPE_FAST : 0);
  pipe.iscale = 1.0f;
  for(int k = 0; k < 4; k++) pipe.dsc.processed_maximum[k] = processed_maximum[k];
  pipe.dsc.filters = filters;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = 1.0f;
  piece.colors = 1;
  piece.process_tiling_ready = TRUE;
  piece.process_cl_ready = TRUE;
  piece.filters = filters;
  dt_iop_roi_t roi;
  roi.x = 0;
  roi.y = 0;
  roi.width = width;
  roi.height = height;
  roi.scale = scale;
  piece.buf_in = roi;
  dt_iop_cacorrect_params_t params;
  params.avoidshift = avoidshift;
  params.iterations = iterations;
  cacorrect_init_pipe(&self, &pipe, &piece);
  cacorrect_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  if(!piece.enabled)
  {
    const size_t n = (size_t)width * (size_t)height;
    memcpy(out, in, n * sizeof(float));
  }
  else
  {
    cacorrect_process(&self, &piece, in, out, &roi, &roi);
  }
  cacorrect_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct roi pair: `buf_in` arrives explicitly (the chain keeps it on the
// piece; the `oracle_roi_map` helper leaves it zeroed, which would answer
// a 0x0 frame here).
void oracle_cacorrect_roi_out(const oracle_roi *rin, oracle_roi *rout)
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
  piece.pipe = &pipe;
  piece.module = &self;
  dt_iop_roi_t cin, cout;
  cin.x = rin->x;
  cin.y = rin->y;
  cin.width = rin->width;
  cin.height = rin->height;
  cin.scale = rin->scale;
  cacorrect_modify_roi_out(&self, &piece, &cout, &cin);
  rout->x = cout.x;
  rout->y = cout.y;
  rout->width = cout.width;
  rout->height = cout.height;
  rout->scale = cout.scale;
}

void oracle_cacorrect_roi_in(const oracle_roi *rout, oracle_roi *rin, int buf_w, int buf_h)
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
  piece.pipe = &pipe;
  piece.module = &self;
  piece.buf_in.x = 0;
  piece.buf_in.y = 0;
  piece.buf_in.width = buf_w;
  piece.buf_in.height = buf_h;
  piece.buf_in.scale = 1.0f;
  dt_iop_roi_t cin, cout;
  cout.x = rout->x;
  cout.y = rout->y;
  cout.width = rout->width;
  cout.height = rout->height;
  cout.scale = rout->scale;
  cin = cout;
  cacorrect_modify_roi_in(&self, &piece, &cout, &cin);
  rin->x = cin.x;
  rin->y = cin.y;
  rin->width = cin.width;
  rin->height = cin.height;
  rin->scale = cin.scale;
}
