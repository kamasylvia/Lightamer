// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim path-mask geometry (`_path_get_pts_border` and every
// helper it calls) and the ROI rasterizer (`_path_get_mask_roi` with its
// bounding-box, crop and falloff helpers; B14-1b'-3).
//
// The .inc fragments are byte-for-byte upstream (`0217b5f1d5`): the path.c
// geometry slices listed in tools/extract.sh, the dynbuf/intbuf inline API
// and the path point struct from masks.h, `feqf` from common/math.h, and the
// two glib list helpers from common/darktable.h.
//
// The loader-crop transform (`distort_transform`) is compiled once, in
// mask_tu.c; this TU links that definition instead of including the bytes a
// second time (duplicate global symbol otherwise).
#include <assert.h>
#include <limits.h>
#include <stddef.h>
#include <stdint.h>

#include "mask_shim.h"

// Types the fragments below name, all verbatim.
#include "mask_path_point.inc"
#include "mask_dynbuf.inc"
#include "mask_intbuf.inc"
#include "mask_feqf.inc"
#include "mask_glist.inc"

#include "mask_fast_hypot.inc"

_Static_assert(sizeof(dt_masks_point_path_t) == 36, "path point size drift");
_Static_assert(offsetof(dt_masks_point_path_t, state) == 32, "path state offset");

// The loader-crop fragment is compiled once, in mask_tu.c; this TU links its
// definition instead of including the bytes a second time (duplicate global
// symbol otherwise).
gboolean distort_transform(dt_iop_module_t *self,
                           dt_dev_pixelpipe_iop_t *piece,
                           float *points,
                           size_t points_count);

// Same single-transform model as mask_tu.c: rawprepare with the loader crop,
// pipeline scaling 1 (`buf_in.scale / iscale`).
static inline gboolean dt_dev_distort_transform_plus(dt_develop_t *dev,
                                                     dt_dev_pixelpipe_t *pipe,
                                                     const int iop_order,
                                                     const int dir,
                                                     float *points,
                                                     const size_t points_count)
{
  (void)dev;
  (void)iop_order;
  (void)dir;
  dt_iop_rawprepare_data_t data = { pipe->crop_x, pipe->crop_y };
  dt_dev_pixelpipe_iop_t piece = {
    .pipe = pipe,
    .data = &data,
    .buf_in = { .x = 0, .y = 0, .width = 0, .height = 0, .scale = 1.0f },
    .iscale = 1.0f,
  };
  return distort_transform(NULL, &piece, points, points_count);
}

#include "mask_path_centroid.inc"
#include "mask_path_get_xy.inc"
#include "mask_path_border_get_xy.inc"
#include "mask_path_angle_2d.inc"
#include "mask_path_is_clockwise.inc"
#include "mask_path_fill_gaps.inc"
#include "mask_path_fill_border_gaps.inc"
#include "mask_path_recurs.inc"
#include "mask_path_intersection_helpers.inc"
#include "mask_path_nb_wctrl.inc"
#include "mask_path_self_intersection.inc"
#include "mask_path_pts_border.inc"
#include "mask_path_bounding_box.inc"
#include "mask_path_crop_roi.inc"
#include "mask_path_falloff_roi.inc"
#include "mask_path_get_mask_roi.inc"

// One node list unpacked into the structures the path fragments walk: the
// point array, the GList the form points at, and the module/piece/pipe trio
// the ROI entry takes. Shared by both probes so the unpacking cannot drift
// between them.
typedef struct path_world_t
{
  dt_masks_point_path_t *pts;
  GList *list;
  dt_masks_form_t form;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  dt_iop_module_t module;
} path_world_t;

static void path_world_init(path_world_t *w,
                            const float *nodes,
                            const int nb,
                            const int iwidth,
                            const int iheight,
                            const int crop_x,
                            const int crop_y)
{
  w->pts = NULL;
  w->list = NULL;
  if(nb > 0)
  {
    w->pts = (dt_masks_point_path_t *)calloc((size_t)nb, sizeof(*w->pts));
    w->list = (GList *)calloc((size_t)nb, sizeof(*w->list));
  }
  for(int i = 0; i < nb; i++)
  {
    const float *src = nodes + (size_t)i * 9;
    w->pts[i].corner[0] = src[0];
    w->pts[i].corner[1] = src[1];
    w->pts[i].ctrl1[0] = src[2];
    w->pts[i].ctrl1[1] = src[3];
    w->pts[i].ctrl2[0] = src[4];
    w->pts[i].ctrl2[1] = src[5];
    w->pts[i].border[0] = src[6];
    w->pts[i].border[1] = src[7];
    w->pts[i].state = (dt_masks_points_states_t)(int)src[8];
    w->list[i].data = &w->pts[i];
    w->list[i].next = (i + 1 < nb) ? &w->list[i + 1] : NULL;
  }

  memset(&w->form, 0, sizeof(w->form));
  w->form.points = (nb > 0) ? &w->list[0] : NULL;
  strcpy(w->form.name, "path");

  w->pipe.iwidth = iwidth;
  w->pipe.iheight = iheight;
  w->pipe.crop_x = crop_x;
  w->pipe.crop_y = crop_y;

  w->piece.pipe = &w->pipe;
  w->piece.data = NULL;
  w->piece.buf_in.x = 0;
  w->piece.buf_in.y = 0;
  w->piece.buf_in.width = 0;
  w->piece.buf_in.height = 0;
  w->piece.buf_in.scale = 1.0f;
  w->piece.iscale = 1.0f;

  w->module.dev = NULL;
  w->module.iop_order = 0;
}

static void path_world_clear(path_world_t *w)
{
  free(w->pts);
  free(w->list);
}

// Runs the geometry for one node list. The upstream source branch (`source =
// TRUE`, clone/heal) stays compiled but never executes: `source` is FALSE.
static void run_path(const float *nodes,
                     const int nb,
                     const int iwidth,
                     const int iheight,
                     const int crop_x,
                     const int crop_y,
                     const int with_border,
                     float **points_out,
                     int *points_count_out,
                     float **border_out,
                     int *border_count_out)
{
  path_world_t w;
  path_world_init(&w, nodes, nb, iwidth, iheight, crop_x, crop_y);

  float *points = NULL;
  int points_count = 0;
  float *border = NULL;
  int border_count = 0;
  _path_get_pts_border(w.module.dev, &w.form, w.module.iop_order,
                       DT_DEV_TRANSFORM_DIR_BACK_INCL, &w.pipe,
                       &points, &points_count,
                       with_border ? &border : NULL,
                       with_border ? &border_count : NULL, FALSE);

  *points_out = points;
  *points_count_out = points_count;
  *border_out = border;
  *border_count_out = border_count;

  path_world_clear(&w);
}

// The buffer keeps whatever the caller prefilled: upstream's contract is
// "all zeros, unless extent is given", and this probe always passes one so
// the extent-bounded clear is part of the comparison.
static int run_path_roi(const float *nodes,
                        const int nb,
                        const int iwidth,
                        const int iheight,
                        const int crop_x,
                        const int crop_y,
                        const int roi_x,
                        const int roi_y,
                        const int roi_w,
                        const int roi_h,
                        const float roi_scale,
                        float *const buffer,
                        int extent_out[4])
{
  path_world_t w;
  path_world_init(&w, nodes, nb, iwidth, iheight, crop_x, crop_y);

  const dt_iop_roi_t roi = {roi_x, roi_y, roi_w, roi_h, roi_scale};
  dt_masks_extent_t extent = {0, 0, 0, 0};
  const int ok = _path_get_mask_roi(&w.module, &w.piece, &w.form, &roi, buffer,
                                    &extent);
  extent_out[0] = extent.x0;
  extent_out[1] = extent.y0;
  extent_out[2] = extent.x1;
  extent_out[3] = extent.y1;

  path_world_clear(&w);
  return ok;
}

int oracle_mask_path_roi(const float *nodes,
                         const int nb,
                         const int iwidth,
                         const int iheight,
                         const int crop_x,
                         const int crop_y,
                         const int roi_x,
                         const int roi_y,
                         const int roi_w,
                         const int roi_h,
                         const float roi_scale,
                         float *const buffer,
                         int extent_out[4])
{
  return run_path_roi(nodes, nb, iwidth, iheight, crop_x, crop_y, roi_x, roi_y,
                      roi_w, roi_h, roi_scale, buffer, extent_out);
}

int oracle_mask_path_pts(const float *nodes,
                         const int nb,
                         const int iwidth,
                         const int iheight,
                         const int crop_x,
                         const int crop_y,
                         const int with_border,
                         float *const points_out,
                         const int points_cap,
                         float *const border_out,
                         const int border_cap,
                         int *const counts_out)
{
  float *points = NULL;
  float *border = NULL;
  int points_count = 0;
  int border_count = 0;
  run_path(nodes, nb, iwidth, iheight, crop_x, crop_y, with_border, &points,
           &points_count, &border, &border_count);

  counts_out[0] = points_count * 2;
  counts_out[1] = border_count * 2;
  const int fits = points_count * 2 <= points_cap && border_count * 2 <= border_cap;
  if(fits)
  {
    if(points_count > 0) memcpy(points_out, points, sizeof(float) * (size_t)points_count * 2);
    if(border_count > 0) memcpy(border_out, border, sizeof(float) * (size_t)border_count * 2);
  }

  dt_free_align(points);
  dt_free_align(border);
  return fits;
}
// B14-1b'-3g: direct probes for the three `_path_get_mask_roi` helpers.
// Each wrapper only forwards to the verbatim fragment function in this TU;
// no logic is copied here. `oracle_mask_path_pts` / `oracle_mask_path_roi`
// above are untouched.
int oracle_mask_path_crop_to_roi(float *path,
                                 const int point_count,
                                 const float xmin,
                                 const float xmax,
                                 const float ymin,
                                 const float ymax)
{
  return _path_crop_to_roi(path, point_count, xmin, xmax, ymin, ymax);
}

void oracle_mask_path_bounding_box_raw(const float *points,
                                       const float *border,
                                       const int nb_corner,
                                       const int num_points,
                                       const int num_borders,
                                       float out[4])
{
  _path_bounding_box_raw(points, border, nb_corner, num_points, num_borders,
                         &out[0], &out[1], &out[2], &out[3]);
}

void oracle_mask_path_falloff_roi(float *buffer, int *p0, int *p1,
                                  const int bw, const int bh)
{
  _path_falloff_roi(buffer, p0, p1, bw, bh);
}

// Same as `run_path_roi` but with a NULL extent: upstream guards every extent
// write with `if(extent)`, so this is the contract-external input (prefill
// kept, no clear) used only to pin the `v > 0.5` comparator. Not routed
// through `run_path_roi`, whose tail writes `extent_out` unconditionally.
int oracle_mask_path_roi_no_extent(const float *nodes,
                                   const int nb,
                                   const int iwidth,
                                   const int iheight,
                                   const int crop_x,
                                   const int crop_y,
                                   const int roi_x,
                                   const int roi_y,
                                   const int roi_w,
                                   const int roi_h,
                                   const float roi_scale,
                                   float *const buffer)
{
  path_world_t w;
  path_world_init(&w, nodes, nb, iwidth, iheight, crop_x, crop_y);

  const dt_iop_roi_t roi = {roi_x, roi_y, roi_w, roi_h, roi_scale};
  const int ok = _path_get_mask_roi(&w.module, &w.piece, &w.form, &roi, buffer,
                                    NULL);

  path_world_clear(&w);
  return ok;
}
