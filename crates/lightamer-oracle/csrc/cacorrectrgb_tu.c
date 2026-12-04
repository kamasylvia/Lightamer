// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim cacorrectrgb fragments in
// dependency order (leaf statics before their callers). Upstream callback
// names collide across modules (every iop defines `process`), so the
// common names are macro-renamed to cacorrectrgb_* before the verbatim
// includes; the .inc bytes stay untouched.
//
// Shared fragments reused, no new lines: `highlights_simd.inc`
// (`for_each_channel`/`for_four_channels`), `demosaic_alloc.inc` (the
// aligned float alloc pair; the bodies link from the highlights TU),
// `gaussian_types.inc` (`dt_gaussian_*` declarations; the bodies link from
// the gaussian TU), and `highlights_bilinear.inc` (`interpolate_bilinear`,
// `static inline`). The input-format gate links from stubs.c
// (`dt_iop_have_required_input_format`, exact for 4-channel runs).
//
// Upstream defines no `init_pipe`/`cleanup_pipe` here and no roi callbacks:
// the pipe glue below allocates `piece->data` for the verbatim commit
// (gamma-TU precedent), and the chain row answers identity rois (colorin
// precedent).
#include "dt_shim.h"

#include <float.h>

#include "oracle_abi.h"
#include "highlights_simd.inc"
#include "demosaic_alloc.inc"
#include "gaussian_types.inc"
#include "highlights_bilinear.inc"
#include "cacorrectrgb_types.inc"

// Tiling-needs struct (`src/develop/tiling.h:25-41` @ 0217b5f1d5): the
// callback writes the seven verbatim fields; layout copied with the
// citation, like every enumerator value in the shim (overexposed-TU shape).
typedef struct dt_develop_tiling_t
{
  float factor;
  float factor_cl;
  float maxbuf;
  float maxbuf_cl;
  unsigned overhead;
  unsigned overlap;
  unsigned align;
} dt_develop_tiling_t;

#define process cacorrectrgb_process
#define reload_defaults cacorrectrgb_reload_defaults
#define tiling_callback cacorrectrgb_tiling_callback
#include "cacorrectrgb_fcn.inc"
#include "cacorrectrgb_process.inc"
#include "cacorrectrgb_tiling.inc"
#include "cacorrectrgb_defaults.inc"
#undef process
#undef reload_defaults
#undef tiling_callback

// Verbatim `commit_params` (`cacorrectrgb.c:202-205`) is
// `memcpy(piece->data, p1, self->params_size)` with `params_size` always
// the introspected struct size (`imageop.c:237-241`), so the glue below
// copies `sizeof` bytes: the shim carries no `params_size` (no TU does),
// and wiring one through the chain buys nothing over the equivalent copy.
void cacorrectrgb_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                                dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  memcpy(piece->data, params, sizeof(dt_iop_cacorrectrgb_params_t));
}

// --- vtab glue (no upstream counterpart) -----------------------------------
void cacorrectrgb_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  free(piece->data);
  piece->data = malloc(sizeof(dt_iop_cacorrectrgb_params_t));
}

void cacorrectrgb_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                               dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  free(piece->data);
  piece->data = NULL;
}

// Identity rois (upstream implements neither callback: identity defaults,
// `src/develop/imageop.c:108-125`) and the RGB colorspace both callbacks
// answer (`default_colorspace`, `cacorrectrgb.c:195-200`).
void cacorrectrgb_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                 dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

void cacorrectrgb_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

int cacorrectrgb_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

// --- direct entries --------------------------------------------------------
// The gates call the verbatim `process` straight at explicit params,
// iscale, and roi scale: like one chain stage, minus the chain. Buffers
// are tight 4-channel float planes over the whole frame.
int oracle_cacorrectrgb_run(int guide, float radius, float strength, int mode, int refine,
                            float iscale, const float *in, float *out, int width, int height,
                            float scale)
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
  pipe.iscale = iscale;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = iscale;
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
  dt_iop_cacorrectrgb_params_t params;
  params.guide_channel = guide;
  params.radius = radius;
  params.strength = strength;
  params.mode = mode;
  params.refine_manifolds = refine;
  cacorrectrgb_init_pipe(&self, &pipe, &piece);
  cacorrectrgb_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  cacorrectrgb_process(&self, &piece, in, out, &roi, &roi);
  cacorrectrgb_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct tiling callback: verbatim `tiling_callback` at explicit params,
// iscale, and rois, answering the same five floats the other tiling
// entries do (factor, maxbuf, overhead, overlap, align).
void oracle_cacorrectrgb_tiling(int guide, float radius, float strength, int mode, int refine,
                                float iscale, const oracle_roi *rin, const oracle_roi *rout,
                                float *out5)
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
  piece.iscale = iscale;
  dt_iop_cacorrectrgb_params_t params;
  params.guide_channel = guide;
  params.radius = radius;
  params.strength = strength;
  params.mode = mode;
  params.refine_manifolds = refine;
  piece.data = &params;
  dt_iop_roi_t c_rin = { rin->x, rin->y, rin->width, rin->height, rin->scale };
  dt_iop_roi_t c_rout = { rout->x, rout->y, rout->width, rout->height, rout->scale };
  dt_develop_tiling_t tiling;
  memset(&tiling, 0, sizeof(tiling));
  cacorrectrgb_tiling_callback(&self, &piece, &c_rin, &c_rout, &tiling);
  out5[0] = tiling.factor;
  out5[1] = tiling.maxbuf;
  out5[2] = (float)tiling.overhead;
  out5[3] = (float)tiling.overlap;
  out5[4] = (float)tiling.align;
}
