// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim ashift manual-path fragments in
// dependency order (types before their readers, the matrix helpers before
// the homography). Upstream callback names collide across modules, so the
// common names are macro-renamed to ashift_* before the verbatim includes;
// the .inc bytes stay untouched.
//
// Not extracted: the LSD/NMS solver and automatic cropping, `distort_mask`
// (no chain/trait slot), and the GUI preview cache block inside `process`
// (gui_data is NULL in every oracle run). `reload_defaults` is the
// default-value half only; this file closes it after the fill.
//
// `mat3inv` and the two interpolation entry points are declared extern: they
// are defined once in the colorspaces and finalscale TUs, and including
// their fragments here would duplicate non-static symbols.
#include "dt_shim.h"

#include <float.h>

#include "oracle_abi.h"
#include "highlights_simd.inc"
#include "temperature_feqf.inc"
#include "dither_math.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "flip_orientation.inc"
#include "interpolation_types.inc"

#include "ashift_types.inc"
#include "ashift_math.inc"
#include "ashift_fma.inc"

// `mat3inv` (`src/common/matrices.c:85-88` @ 0217b5f1d5), defined in the
// colorspaces TU through `mat3inverse.inc`.
extern int mat3inv(float *const dst, const float *const src);
// Interpolation entry points (`src/common/interpolation.h:100-108`), defined
// in the finalscale TU.
extern void dt_interpolation_compute_pixel4c(const dt_interpolation_t *itor, const float *in,
                                             float *out, const float x, const float y,
                                             const int width, const int height,
                                             const int linestride);
extern const dt_interpolation_t *dt_interpolation_new(enum dt_interpolation_type type);

#include "ashift_homography.inc"
#include "ashift_neutral.inc"

#define distort_transform ashift_distort_transform
#define distort_backtransform ashift_distort_backtransform
#define modify_roi_out ashift_modify_roi_out
#define modify_roi_in ashift_modify_roi_in
#define process ashift_process
#define commit_params ashift_commit_params
#define init_pipe ashift_init_pipe
#define cleanup_pipe ashift_cleanup_pipe
#define reload_defaults ashift_reload_defaults
#include "ashift_distort.inc"
#include "ashift_roi.inc"
#include "ashift_process.inc"
#include "ashift_commit.inc"
#include "ashift_pipe.inc"
// The default-value half: upstream continues with the GUI reset, which has
// no oracle counterpart; close the function here.
#include "ashift_defaults.inc"
}
#undef distort_transform
#undef distort_backtransform
#undef modify_roi_out
#undef modify_roi_in
#undef process
#undef commit_params
#undef init_pipe
#undef cleanup_pipe
#undef reload_defaults

size_t oracle_ashift_params_size(void)
{
  return sizeof(dt_iop_ashift_params_t);
}

void oracle_ashift_fill(void *out, float rotation, float lensshift_v, float lensshift_h,
                        float shear, float f_length, float crop_factor, float orthocorr,
                        float aspect, int mode, float cl, float cr, float ct, float cb)
{
  dt_iop_ashift_params_t *p = (dt_iop_ashift_params_t *)out;
  memset(p, 0, sizeof(*p));
  p->rotation = rotation;
  p->lensshift_v = lensshift_v;
  p->lensshift_h = lensshift_h;
  p->shear = shear;
  p->f_length = f_length;
  p->crop_factor = crop_factor;
  p->orthocorr = orthocorr;
  p->aspect = aspect;
  p->mode = (dt_iop_ashift_mode_t)mode;
  p->cl = cl;
  p->cr = cr;
  p->ct = ct;
  p->cb = cb;
}

dt_iop_colorspace_type_t ashift_default_colorspace(dt_iop_module_t *self,
                                                   dt_dev_pixelpipe_t *pipe,
                                                   dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

// Direct homography probe: the file-static `_homography` is reachable only
// from this TU (the highlights segmentize-probe precedent).
int oracle_ashift_homography(float *out9, float angle, float shift_v, float shift_h,
                             float shear, float f_length_kb, float orthocorr, float aspect,
                             int width, int height, int dir)
{
  if(!out9) return 1;
  _homography(out9, angle, shift_v, shift_h, shear, f_length_kb, orthocorr, aspect, width,
              height, (dt_iop_ashift_homodir_t)dir);
  return 0;
}

// Direct commit probe: the eleven data fields the Rust commit must mirror.
int oracle_ashift_commit(const void *params, float *out11)
{
  if(!params || !out11) return 1;
  dt_dev_pixelpipe_t pipe;
  dt_iop_module_t self;
  dt_dev_pixelpipe_iop_t piece;
  memset(&pipe, 0, sizeof(pipe));
  memset(&self, 0, sizeof(self));
  memset(&piece, 0, sizeof(piece));
  self.name = oracle_module_name;
  piece.pipe = &pipe;
  piece.module = &self;
  ashift_init_pipe(&self, &pipe, &piece);
  ashift_commit_params(&self, (dt_iop_params_t *)params, &pipe, &piece);
  const dt_iop_ashift_data_t *d = (const dt_iop_ashift_data_t *)piece.data;
  out11[0] = d->rotation;
  out11[1] = d->lensshift_v;
  out11[2] = d->lensshift_h;
  out11[3] = d->shear;
  out11[4] = d->f_length_kb;
  out11[5] = d->orthocorr;
  out11[6] = d->aspect;
  out11[7] = d->cl;
  out11[8] = d->cr;
  out11[9] = d->ct;
  out11[10] = d->cb;
  ashift_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct defaults probe over explicit EXIF facts (the base `Facts` struct is
// frozen and carries no focus/crop/orientation, so the facts ride scalars).
int oracle_ashift_defaults(float focal, float crop, int orientation, float *out_f_length,
                           float *out_crop_factor, int *out_enabled)
{
  if(!out_f_length || !out_crop_factor || !out_enabled) return 1;
  static _Thread_local dt_develop_t dev;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  dev.image_storage.exif_focal_length = focal;
  dev.image_storage.exif_crop = crop;
  dev.image_storage.orientation = orientation;
  self.dev = &dev;
  self.name = oracle_module_name;
  self.default_params = calloc(1, sizeof(dt_iop_ashift_params_t));
  piece.pipe = &pipe;
  piece.module = &self;
  ashift_init_pipe(&self, &pipe, &piece);
  ashift_reload_defaults(&self);
  const dt_iop_ashift_params_t *d = (const dt_iop_ashift_params_t *)self.default_params;
  *out_f_length = d->f_length;
  *out_crop_factor = d->crop_factor;
  *out_enabled = self.default_enabled ? 1 : 0;
  ashift_cleanup_pipe(&self, &pipe, &piece);
  free(self.default_params);
  return 0;
}

// Direct roi probe: explicit params and both buf anchors (ashift reads
// piece->buf_in for the homography, unlike crop). `out_enabled` reports the
// piece flag the insane-data branch clears (upstream's skip signal).
int oracle_ashift_roi(int want_out, const void *params, const oracle_roi *buf_in,
                      const oracle_roi *buf_out, const oracle_roi *in, oracle_roi *out,
                      int *out_enabled)
{
  if(!params || !buf_in || !in || !out) return 1;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&self, 0, sizeof(self));
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  self.name = oracle_module_name;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.buf_in = (dt_iop_roi_t){buf_in->x, buf_in->y, buf_in->width, buf_in->height,
                                buf_in->scale};
  if(buf_out)
    piece.buf_out = (dt_iop_roi_t){buf_out->x, buf_out->y, buf_out->width, buf_out->height,
                                   buf_out->scale};
  ashift_init_pipe(&self, &pipe, &piece);
  ashift_commit_params(&self, (dt_iop_params_t *)params, &pipe, &piece);
  dt_iop_roi_t cin;
  dt_iop_roi_t cout;
  cin.x = in->x;
  cin.y = in->y;
  cin.width = in->width;
  cin.height = in->height;
  cin.scale = in->scale;
  if(want_out)
    ashift_modify_roi_out(&self, &piece, &cout, &cin);
  else
  {
    cout = cin;
    ashift_modify_roi_in(&self, &piece, &cin, &cout);
  }
  out->x = cout.x;
  out->y = cout.y;
  out->width = cout.width;
  out->height = cout.height;
  out->scale = cout.scale;
  if(out_enabled) *out_enabled = piece.enabled ? 1 : 0;
  ashift_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

int oracle_ashift_distort(const void *params, const oracle_roi *buf_in,
                          const oracle_roi *buf_out, int back, float *pts, int n,
                          int *out_ran)
{
  if(!params || !buf_in || !pts || !out_ran || n < 0) return 1;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&self, 0, sizeof(self));
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  self.name = oracle_module_name;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.buf_in = (dt_iop_roi_t){buf_in->x, buf_in->y, buf_in->width, buf_in->height,
                                buf_in->scale};
  if(buf_out)
    piece.buf_out = (dt_iop_roi_t){buf_out->x, buf_out->y, buf_out->width, buf_out->height,
                                   buf_out->scale};
  ashift_init_pipe(&self, &pipe, &piece);
  ashift_commit_params(&self, (dt_iop_params_t *)params, &pipe, &piece);
  gboolean ran = back ? ashift_distort_backtransform(&self, &piece, pts, (size_t)n)
                      : ashift_distort_transform(&self, &piece, pts, (size_t)n);
  *out_ran = ran ? 1 : 0;
  ashift_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Direct process probe: both buf anchors and both regions explicit, so a
// sub-window render compares against the sealed full-frame anchors the Rust
// process relies on.
int oracle_ashift_process(const void *params, const oracle_roi *buf_in,
                          const oracle_roi *buf_out, const oracle_roi *rin,
                          const oracle_roi *rout, const float *input, float *out)
{
  if(!params || !buf_in || !rin || !rout || !input || !out) return 1;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&self, 0, sizeof(self));
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  self.name = oracle_module_name;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.colors = 4;
  piece.buf_in = (dt_iop_roi_t){buf_in->x, buf_in->y, buf_in->width, buf_in->height,
                                buf_in->scale};
  if(buf_out)
    piece.buf_out = (dt_iop_roi_t){buf_out->x, buf_out->y, buf_out->width, buf_out->height,
                                   buf_out->scale};
  ashift_init_pipe(&self, &pipe, &piece);
  ashift_commit_params(&self, (dt_iop_params_t *)params, &pipe, &piece);
  dt_iop_roi_t cin;
  dt_iop_roi_t cout;
  cin.x = rin->x;
  cin.y = rin->y;
  cin.width = rin->width;
  cin.height = rin->height;
  cin.scale = rin->scale;
  cout.x = rout->x;
  cout.y = rout->y;
  cout.width = rout->width;
  cout.height = rout->height;
  cout.scale = rout->scale;
  ashift_process(&self, &piece, input, out, &cin, &cout);
  ashift_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}
