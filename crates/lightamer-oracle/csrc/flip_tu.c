// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim flip fragments in dependency
// order (orientation enum before the params type, leaf statics before their
// callers). Upstream callback names collide across modules, so the common
// names are macro-renamed to flip_* before the verbatim includes; the .inc
// bytes stay untouched. `reload_defaults` is glue (verbatim's second half
// migrates a database legacy-flip row, untranscribed); `default_params` only
// ever carries the NULL orientation below.
#include "dt_shim.h"

#include "oracle_abi.h"

#include "flip_orientation.inc"
#include "flip_types.inc"

#define distort_transform flip_distort_transform
#define distort_backtransform flip_distort_backtransform
#define distort_mask flip_distort_mask
#define modify_roi_out flip_modify_roi_out
#define modify_roi_in flip_modify_roi_in
#define process flip_process
#define commit_params flip_commit_params
#define init_pipe flip_init_pipe
#define cleanup_pipe flip_cleanup_pipe
#include "flip_helpers.inc"
#include "flip_distort.inc"
#include "flip_distort_mask.inc"
#include "flip_roi_out.inc"
#include "flip_roi_in.inc"
#include "flip_process.inc"
#include "flip_commit.inc"
#include "flip_pipe.inc"
#undef distort_transform
#undef distort_backtransform
#undef distort_mask
#undef modify_roi_out
#undef modify_roi_in
#undef process
#undef commit_params
#undef init_pipe
#undef cleanup_pipe

size_t oracle_flip_params_size(void)
{
  return sizeof(dt_iop_flip_params_t);
}

void oracle_flip_fill(void *out, int orientation)
{
  dt_iop_flip_params_t *p = (dt_iop_flip_params_t *)out;
  p->orientation = (dt_image_orientation_t)orientation;
}

void flip_reload_defaults(dt_iop_module_t *self)
{
  dt_iop_flip_params_t *d = (dt_iop_flip_params_t *)self->default_params;
  d->orientation = ORIENTATION_NULL;
  self->default_enabled = TRUE;
}

dt_iop_colorspace_type_t flip_default_colorspace(dt_iop_module_t *self,
                                                 dt_dev_pixelpipe_t *pipe,
                                                 dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

// Direct roi probe: explicit params + image orientation + both buf anchors
// (the `oracle_roi_map` helper leaves buf zeroed and the image at 0, which
// would answer a 0x0 frame and a NONE image here). Commits first, like the
// chain does before sizing.
int oracle_flip_roi(int want_out, int orientation, int img_orientation,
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
  dev.image_storage.orientation = img_orientation;
  // `iscale` stays at the full-resolution value the chain sets (`chain.c`):
  // a zeroed piece would take `_mirror`'s v1-migration arm (`flip.c:236-242`)
  // instead of the real `buf_in` mirror. `processed_roi_out.scale` is only
  // read by `_mirror`; the roi pair reads `roi_out->scale`.
  piece.iscale = 1.0f;
  piece.processed_roi_out.scale = 1.0f;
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
  dt_iop_flip_params_t params;
  params.orientation = (dt_image_orientation_t)orientation;
  flip_init_pipe(&self, &pipe, &piece);
  flip_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dt_iop_roi_t cin, cout;
  cin.x = in->x;
  cin.y = in->y;
  cin.width = in->width;
  cin.height = in->height;
  cin.scale = in->scale;
  if(want_out)
    flip_modify_roi_out(&self, &piece, &cout, &cin);
  else
  {
    cout = cin;
    flip_modify_roi_in(&self, &piece, &cin, &cout);
  }
  out->x = cout.x;
  out->y = cout.y;
  out->width = cout.width;
  out->height = cout.height;
  out->scale = cout.scale;
  flip_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct distort probe over `n` xy pairs, transformed in place; `out_ran`
// reports the verbatim return. The full-frame width/height anchor the flip
// math (`flip.c:259-260` read `buf_in`), and `processed_scale` lands in
// `processed_roi_out.scale` (`flip.c:258`), so both the `scale == 1.0` and
// the downscaled mirror axes can be probed.
int oracle_flip_distort(int orientation, int img_orientation, int32_t buf_w, int32_t buf_h,
                        float processed_scale, int back, float *pts, int n, int *out_ran)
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
  dev.image_storage.orientation = img_orientation;
  // Full-resolution piece, like the chain; a zeroed `iscale` would divert
  // `_mirror` to its v1-migration arm (`flip.c:236-242`).
  piece.iscale = 1.0f;
  piece.processed_roi_out.scale = processed_scale;
  piece.buf_in.x = 0;
  piece.buf_in.y = 0;
  piece.buf_in.width = buf_w;
  piece.buf_in.height = buf_h;
  piece.buf_in.scale = 1.0f;
  dt_iop_flip_params_t params;
  params.orientation = (dt_image_orientation_t)orientation;
  flip_init_pipe(&self, &pipe, &piece);
  flip_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  gboolean ran = back ? flip_distort_backtransform(&self, &piece, pts, (size_t)n)
                      : flip_distort_transform(&self, &piece, pts, (size_t)n);
  *out_ran = ran ? 1 : 0;
  flip_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct process probe: one RGBA tile fed explicit `rin`/`rout` regions while
// `buf_in` stays the full frame, i.e. exactly what the tiler hands a piece.
// `run_flip` sizes through the chain, which derives `rout` from `rin` and so
// cannot express the narrower input region the new `modify_roi_in` returns
// (or a transposed `rout` at all); this entry calls the verbatim `process`
// with the regions as given.
int oracle_flip_process(int orientation, int img_orientation, int32_t buf_w, int32_t buf_h,
                        const oracle_roi *rin, const oracle_roi *rout,
                        const float *in, float *out)
{
  if(!rin || !rout || !in || !out) return 1;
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
  dev.image_storage.orientation = img_orientation;
  // Full-resolution piece (the chain's value); a zeroed `iscale` is only read
  // by `_mirror`, never by `process`, but keep the piece well-formed.
  piece.iscale = 1.0f;
  piece.processed_roi_out.scale = rout->scale;
  piece.buf_in = (dt_iop_roi_t){0, 0, buf_w, buf_h, 1.0f};
  dt_iop_flip_params_t params;
  params.orientation = (dt_image_orientation_t)orientation;
  flip_init_pipe(&self, &pipe, &piece);
  piece.colors = 4;
  flip_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  const dt_iop_roi_t cin = {rin->x, rin->y, rin->width, rin->height, rin->scale};
  const dt_iop_roi_t cout = {rout->x, rout->y, rout->width, rout->height, rout->scale};
  flip_process(&self, &piece, in, out, &cin, &cout);
  flip_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}
