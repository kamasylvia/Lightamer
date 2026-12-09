// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim path-mask geometry (`_path_get_pts_border` and every
// helper it calls except the self-intersection bitmap scan, which still runs
// verbatim here but whose Rust counterpart is lane B14-1b'-2).
//
// The .inc fragments are byte-for-byte upstream (`0217b5f1d5`):
// `src/develop/masks/path.c` geometry (`:55-1937` in the slices listed in
// tools/extract.sh), the dynbuf/intbuf inline API and the path point struct
// from `src/develop/masks.h`, `feqf` from `src/common/math.h`, and the two
// glib list helpers from `src/common/darktable.h`.
//
// The single transform stub models the loader crop exactly like mask_tu.c:
// the pipe input is the whole raw buffer and rawprepare shifts mask points by
// its left/top crop. It calls the verbatim `distort_transform` fragment.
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
  dt_masks_point_path_t *pts = NULL;
  GList *list = NULL;
  if(nb > 0)
  {
    pts = (dt_masks_point_path_t *)calloc((size_t)nb, sizeof(*pts));
    list = (GList *)calloc((size_t)nb, sizeof(*list));
  }
  for(int i = 0; i < nb; i++)
  {
    const float *src = nodes + (size_t)i * 9;
    pts[i].corner[0] = src[0];
    pts[i].corner[1] = src[1];
    pts[i].ctrl1[0] = src[2];
    pts[i].ctrl1[1] = src[3];
    pts[i].ctrl2[0] = src[4];
    pts[i].ctrl2[1] = src[5];
    pts[i].border[0] = src[6];
    pts[i].border[1] = src[7];
    pts[i].state = (dt_masks_points_states_t)(int)src[8];
    list[i].data = &pts[i];
    list[i].next = (i + 1 < nb) ? &list[i + 1] : NULL;
  }

  dt_masks_form_t form;
  memset(&form, 0, sizeof(form));
  form.points = (nb > 0) ? &list[0] : NULL;
  strcpy(form.name, "path");

  dt_dev_pixelpipe_t pipe;
  pipe.iwidth = iwidth;
  pipe.iheight = iheight;
  pipe.crop_x = crop_x;
  pipe.crop_y = crop_y;

  float *points = NULL;
  int points_count = 0;
  float *border = NULL;
  int border_count = 0;
  _path_get_pts_border(NULL, &form, 0, DT_DEV_TRANSFORM_DIR_BACK_INCL, &pipe,
                       &points, &points_count,
                       with_border ? &border : NULL,
                       with_border ? &border_count : NULL, FALSE);

  *points_out = points;
  *points_count_out = points_count;
  *border_out = border;
  *border_count_out = border_count;

  free(pts);
  free(list);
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
