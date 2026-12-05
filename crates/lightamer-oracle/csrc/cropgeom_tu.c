// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim crop fragments in dependency
// order (params before their readers, the reduce helper before roi_out).
// Upstream callback names collide across modules, so the common names are
// macro-renamed to cropgeom_* before the verbatim includes; the .inc bytes
// stay untouched. The file is cropgeom_*, not crop_*: `csrc/crop_tu.cpp`
// already holds the rawspeed CFA crop helper. `reload_defaults` is glue
// (the usercrop preload and the camera-ratio auto-enable stay out, B9-1);
// the pixel copy calls `dt_iop_copy_image_roi` through the shim
// declaration (defined verbatim in the highlights TU). Pipe predicates
// come from the shared fragments (no new lines).
#include "dt_shim.h"

#include "oracle_abi.h"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "pipe_canvas_pred.inc"
#include "highlights_simd.inc"
#include "cropgeom_types.inc"
#include "cropgeom_sensor.inc"
// The offset helper calls back through the module's `modify_roi_out`
// member, so it compiles outside the rename block below (the rename
// would rewrite the member access into a nonexistent slot).
#include "cropgeom_offset.inc"

#define distort_transform cropgeom_distort_transform
#define distort_backtransform cropgeom_distort_backtransform
#define modify_roi_out cropgeom_modify_roi_out
#define modify_roi_in cropgeom_modify_roi_in
#define process cropgeom_process
#define commit_params cropgeom_commit_params
#define init_pipe cropgeom_init_pipe
#define cleanup_pipe cropgeom_cleanup_pipe
#include "cropgeom_reduce.inc"
#include "cropgeom_distort.inc"
#include "cropgeom_roi_out.inc"
#include "cropgeom_roi_in.inc"
#include "cropgeom_process.inc"
#include "cropgeom_commit.inc"
#include "cropgeom_pipe.inc"
#undef distort_transform
#undef distort_backtransform
#undef modify_roi_out
#undef modify_roi_in
#undef process
#undef commit_params
#undef init_pipe
#undef cleanup_pipe

size_t oracle_cropgeom_params_size(void)
{
  return sizeof(dt_iop_crop_params_t);
}

void oracle_cropgeom_fill(void *out, float cx, float cy, float cw, float ch, int ratio_n,
                          int ratio_d)
{
  dt_iop_crop_params_t *p = (dt_iop_crop_params_t *)out;
  p->cx = cx;
  p->cy = cy;
  p->cw = cw;
  p->ch = ch;
  p->ratio_n = ratio_n;
  p->ratio_d = ratio_d;
}

void cropgeom_reload_defaults(dt_iop_module_t *self)
{
  dt_iop_crop_params_t *d = (dt_iop_crop_params_t *)self->default_params;
  d->cx = 0.0f;
  d->cy = 0.0f;
  d->cw = 1.0f;
  d->ch = 1.0f;
  d->ratio_n = -1;
  d->ratio_d = -1;
  self->default_enabled = FALSE;
}

dt_iop_colorspace_type_t cropgeom_default_colorspace(dt_iop_module_t *self,
                                                     dt_dev_pixelpipe_t *pipe,
                                                     dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

// Direct roi probe: explicit params + pipe type (the export-alignment arm
// of `modify_roi_out` and the basic-pipe focus shortcut of `commit` both
// read it) + sensor size (the original-ratio arm reads `p_width/p_height`)
// + both buf anchors. Commits first, like the chain does before sizing.
int oracle_cropgeom_roi(int want_out, float cx, float cy, float cw, float ch, int ratio_n,
                        int ratio_d, int pipe_type, int32_t sensor_w, int32_t sensor_h,
                        const oracle_roi *buf_in, const oracle_roi *buf_out,
                        const oracle_roi *in, oracle_roi *out)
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
  // The distort pair replays sizing through this member.
  self.modify_roi_out = cropgeom_modify_roi_out;
  pipe.type = pipe_type;
  dev.image_storage.p_width = sensor_w;
  dev.image_storage.p_height = sensor_h;
  piece.buf_in.x = buf_in->x;
  piece.buf_in.y = buf_in->y;
  piece.buf_in.width = buf_in->width;
  piece.buf_in.height = buf_in->height;
  piece.buf_in.scale = buf_in->scale;
  piece.buf_out.x = buf_out->x;
  piece.buf_out.y = buf_out->y;
  piece.buf_out.width = buf_out->width;
  piece.buf_out.height = buf_out->height;
  piece.buf_out.scale = buf_out->scale;
  dt_iop_crop_params_t params;
  params.cx = cx;
  params.cy = cy;
  params.cw = cw;
  params.ch = ch;
  params.ratio_n = ratio_n;
  params.ratio_d = ratio_d;
  cropgeom_init_pipe(&self, &pipe, &piece);
  cropgeom_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dt_iop_roi_t cin, cout;
  cin.x = in->x;
  cin.y = in->y;
  cin.width = in->width;
  cin.height = in->height;
  cin.scale = in->scale;
  if(want_out)
    cropgeom_modify_roi_out(&self, &piece, &cout, &cin);
  else
  {
    cout = cin;
    cropgeom_modify_roi_in(&self, &piece, &cin, &cout);
  }
  out->x = cout.x;
  out->y = cout.y;
  out->width = cout.width;
  out->height = cout.height;
  out->scale = cout.scale;
  cropgeom_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct distort probe over `n` xy pairs, transformed in place; `out_ran`
// reports the verbatim return. The offset leg replays `modify_roi_out`
// over the full-frame `buf_in`, so the pipe type rides along for the
// export-alignment arm.
int oracle_cropgeom_distort(float cx, float cy, float cw, float ch, int ratio_n, int ratio_d,
                            int pipe_type, int32_t sensor_w, int32_t sensor_h, int32_t buf_w,
                            int32_t buf_h, int back, float *pts, int n, int *out_ran)
{
  if(!pts || !out_ran || n < 0) return 1;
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
  // The distort pair replays sizing through this member.
  self.modify_roi_out = cropgeom_modify_roi_out;
  pipe.type = pipe_type;
  dev.image_storage.p_width = sensor_w;
  dev.image_storage.p_height = sensor_h;
  piece.buf_in.x = 0;
  piece.buf_in.y = 0;
  piece.buf_in.width = buf_w;
  piece.buf_in.height = buf_h;
  piece.buf_in.scale = 1.0f;
  dt_iop_crop_params_t params;
  params.cx = cx;
  params.cy = cy;
  params.cw = cw;
  params.ch = ch;
  params.ratio_n = ratio_n;
  params.ratio_d = ratio_d;
  cropgeom_init_pipe(&self, &pipe, &piece);
  cropgeom_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  gboolean ran = back ? cropgeom_distort_backtransform(&self, &piece, pts, (size_t)n)
                      : cropgeom_distort_transform(&self, &piece, pts, (size_t)n);
  *out_ran = ran ? 1 : 0;
  cropgeom_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}
