// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim interpolation + finalscale
// fragments in dependency order. Upstream callback names collide across
// modules (every iop defines `process`/`modify_roi_in`), so the common
// names are macro-renamed to finalscale_* before the verbatim includes;
// the .inc bytes stay untouched. The OpenCL path, `distort_mask`, and the
// module metadata (`name`/`flags`/`default_group`/`default_colorspace`)
// are not extracted: pixels and geometry are what the gates compare.
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include "highlights_simd.inc"
#include "alloc_align_float.inc"
#include "interpolation_types.inc"
#include "imageio_levels.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "pipe_final_pred.inc"
#include "highlights_fast_pred.inc"
#include "pipe_canvas_pred.inc"
#include "temperature_fcn.inc"
#include "demosaic_imagealloc.inc"
#include "highlights_thread.inc"
#include "copy_pixel.inc"
#include "vector_sin.inc"

#include "interpolation_border.inc"
#include "interpolation_show.inc"
#include "interpolation_clip.inc"
#include "interpolation_maketaps.inc"
#include "interpolation_table.inc"
#include "interpolation_kernels.inc"
#include "interpolation_mirror.inc"
#include "interpolation_pixel4c.inc"
#include "interpolation_new.inc"
#include "interpolation_plan.inc"
#include "interpolation_resample.inc"
#include "clip_zoom.inc"
#include "finalscale_types.inc"
#include "finalscale_gui.inc"
#include "finalscale_factor.inc"

// Tiling-needs struct (`src/develop/tiling.h:25-41` @ 0217b5f1d5): the
// callback writes the seven verbatim fields; layout copied with the
// citation, like every enumerator value in the shim.
struct dt_develop_tiling_t
{
  float factor;
  float factor_cl;
  float maxbuf;
  float maxbuf_cl;
  unsigned overhead;
  unsigned overlap;
  unsigned align;
};

#define modify_roi_in finalscale_modify_roi_in
#define process finalscale_process
#define commit_params finalscale_commit_params
#include "finalscale_roi.inc"
#include "finalscale_process.inc"
#undef modify_roi_in
#undef process
#undef commit_params

// Verbatim tiling callback body (`finalscale.c:159-173`): the extract
// carries `modify_roi_in` only, so the seven assignments land here in the
// TU-local glue style (same values the gate compares field by field).
void finalscale_tiling_callback(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out,
                                struct dt_develop_tiling_t *tiling)
{
  (void)self;
  (void)piece;
  tiling->factor = _tiling_factor(roi_in, roi_out);
  tiling->factor_cl = tiling->factor;
  tiling->maxbuf = 1.0f;
  tiling->maxbuf_cl = tiling->maxbuf;
  tiling->overhead = 0;
  tiling->overlap = 4;
  tiling->align = 1;
}

// --- vtab glue -------------------------------------------------------------
// `commit_params` and the pipe pair are verbatim below; the tiling callback
// body above replays `finalscale.c:159-173` field by field.
#define commit_params finalscale_commit_params
#define init_pipe finalscale_init_pipe
#define cleanup_pipe finalscale_cleanup_pipe
#include "finalscale_commit.inc"
#include "finalscale_pipe.inc"
#undef commit_params
#undef init_pipe
#undef cleanup_pipe

void finalscale_reload_defaults(dt_iop_module_t *self)
{
  (void)self;
}

void finalscale_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

size_t oracle_finalscale_params_size(void)
{
  return sizeof(dt_iop_finalscale_params_t);
}

void oracle_finalscale_fill(void *out, int dummy)
{
  dt_iop_finalscale_params_t *p = (dt_iop_finalscale_params_t *)out;
  p->dummy = dummy;
}
// --- direct resample entries -----------------------------------------------
// The gates call upstream's resamplers straight at explicit filters:
// `entry` selects resample/roi/tile (0/1/2), `filter` names the filter.
// The interpolator pref is pinned per call so USERPREF lookups inside
// `clip_and_zoom` agree with the direct `itor` below.
#include "oracle_abi.h"

static void fill_dt_roi(dt_iop_roi_t *dt, const oracle_roi *o);
static void fill_oracle_roi(oracle_roi *o, const dt_iop_roi_t *dt);

void oracle_resample(int entry, int filter, float *out, const oracle_roi *roi_out,
                     const float *in, const oracle_roi *roi_in, const char *pref)
{
  // The table is laid out BILINEAR/BICUBIC/LANCZOS2/LANCZOS3 in order
  // (`interpolation_table.inc`), indexed directly: `dt_interpolation_new`
  // cannot select LANCZOS2/3 explicitly because USERPREF/USERPREF_WARP
  // alias their values (2/3) in the upstream enum.
  oracle_set_interpolator_pref(pref);
  const dt_interpolation_t *itor = &dt_interpolator[filter];
  dt_iop_roi_t c_rout, c_rin;
  fill_dt_roi(&c_rout, roi_out);
  fill_dt_roi(&c_rin, roi_in);
  if(entry == 1)
    dt_interpolation_resample_roi(itor, out, &c_rout, in, &c_rin);
  else if(entry == 2)
    dt_interpolation_resample_tile(itor, out, &c_rout, in, &c_rin);
  else
    dt_interpolation_resample(itor, out, &c_rout, in, &c_rin);
}

void oracle_pixel4c(int filter, const float *in, float *out, float x, float y,
                    int width, int height)
{
  const dt_interpolation_t *itor = &dt_interpolator[filter];
  // Stride in floats (`overlay.c:699`), not bytes as the header claims.
  dt_interpolation_compute_pixel4c(itor, in, out, x, y, width, height, width * 4);
}

// --- direct finalscale entries ---------------------------------------------
// The gates call the verbatim geometry/process straight at explicit pipe
// facts: `buf_in` + `tiling` + pipe type, with the interpolator pref pinned
// per call. A zeroed dev keeps the gui-fullpipe gate off (no canvas/image
// pipe runs here anyway).

static void fill_dt_roi(dt_iop_roi_t *dt, const oracle_roi *o)
{
  dt->x = o->x;
  dt->y = o->y;
  dt->width = o->width;
  dt->height = o->height;
  dt->scale = o->scale;
}

static void fill_oracle_roi(oracle_roi *o, const dt_iop_roi_t *dt)
{
  o->x = dt->x;
  o->y = dt->y;
  o->width = dt->width;
  o->height = dt->height;
  o->scale = dt->scale;
}

void oracle_finalscale_roi(const oracle_roi *rout, oracle_roi *rin, int buf_w, int buf_h,
                           int pipe_type, int tiling)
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
  darktable.develop = &dev;
  pipe.type = pipe_type;
  pipe.tiling = tiling ? TRUE : FALSE;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.buf_in.x = 0;
  piece.buf_in.y = 0;
  piece.buf_in.width = buf_w;
  piece.buf_in.height = buf_h;
  piece.buf_in.scale = 1.0f;
  dt_iop_roi_t c_rout, c_rin;
  fill_dt_roi(&c_rout, rout);
  finalscale_modify_roi_in(&self, &piece, &c_rout, &c_rin);
  fill_oracle_roi(rin, &c_rin);
  darktable.develop = NULL;
}

void oracle_finalscale_run(int exporting, int tiling, int buf_w, int buf_h, const float *in,
                           float *out, const oracle_roi *rin, const oracle_roi *rout,
                           const char *pref)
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
  darktable.develop = &dev;
  oracle_set_interpolator_pref(pref);
  pipe.type = exporting ? DT_DEV_PIXELPIPE_EXPORT : DT_DEV_PIXELPIPE_FULL;
  pipe.tiling = tiling ? TRUE : FALSE;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = 1.0f;
  piece.colors = 4;
  piece.buf_in.x = 0;
  piece.buf_in.y = 0;
  piece.buf_in.width = buf_w;
  piece.buf_in.height = buf_h;
  piece.buf_in.scale = 1.0f;
  dt_iop_roi_t c_rin, c_rout;
  fill_dt_roi(&c_rin, rin);
  fill_dt_roi(&c_rout, rout);
  finalscale_process(&self, &piece, in, out, &c_rin, &c_rout);
  darktable.develop = NULL;
}

void oracle_finalscale_tiling(const oracle_roi *rin, const oracle_roi *rout, float *out5)
{
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  memset(&self, 0, sizeof(self));
  piece.pipe = &pipe;
  piece.module = &self;
  dt_iop_roi_t c_rin, c_rout;
  fill_dt_roi(&c_rin, rin);
  fill_dt_roi(&c_rout, rout);
  struct dt_develop_tiling_t tiling;
  finalscale_tiling_callback(&self, &piece, &c_rin, &c_rout, &tiling);
  out5[0] = tiling.factor;
  out5[1] = tiling.maxbuf;
  out5[2] = (float)tiling.overhead;
  out5[3] = (float)tiling.overlap;
  out5[4] = (float)tiling.align;
}
