// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim circle/gradient ROI rasterizers plus the direct-entry
// probes the `mask_oracle` gate compares against the Rust rasterizer.
//
// The .inc fragments are byte-for-byte upstream (`0217b5f1d5`):
// `_circle_get_mask_roi` (masks/circle.c), `dt_gradient_lookup` and
// `_gradient_get_mask_roi` (masks/gradient.c), and the helpers they call
// (`dt_masks_roundup`, `CLIP`, `sqf`, `dt_fast_hypotf`, `deg2radf`,
// `dt_isnormal`). File-top `#pragma GCC optimize` legs are not extracted: the
// verbatim build already compiles strict IEEE (`-fno-fast-math`).
//
// The two distort helpers are identity stubs; the premise (no geometry module
// on the chain) is stated in mask_shim.h and proven by the 22 MP full-chain
// gate. The wrappers zero the whole buffer before the call and pass the
// extent pointer, which is exactly what the flexi group's first-member fold
// does (`_fold_extent(..., _EXTENT_FIRST, ...)`: clear outside the drawn
// rectangle, `MAX(0, opacity * value)` inside; opacity 1 here).
#include <stddef.h>
#include <stdint.h>

// Types the fragments below name, all verbatim.
#include "blend_mask_id_type.inc" // typedef int32_t dt_mask_id_t
#include "mask_gradient_state.inc"
#include "mask_circle_point.inc"
#include "mask_gradient_point.inc"
#include "mask_refinement.inc"
#include "mask_group_point.inc"

// The XMP writer's blend tail stores group points at masks version 7: their
// current 240-byte layout. A drift here means the fixture bytes would be
// misread by the baseline.
_Static_assert(sizeof(dt_mask_id_t) == 4, "mask id width drift");
_Static_assert(sizeof(dt_masks_point_circle_t) == 16, "circle point size drift");
_Static_assert(sizeof(dt_masks_point_gradient_t) == 28, "gradient point size drift");
_Static_assert(sizeof(dt_masks_refinement_t) == 28, "refinement size drift");
_Static_assert(sizeof(dt_masks_point_group_t) == 240, "group point size drift");
_Static_assert(offsetof(dt_masks_point_group_t, opacity) == 12, "group opacity offset");
_Static_assert(offsetof(dt_masks_point_group_t, refinement) == 16, "group refinement offset");
_Static_assert(offsetof(dt_masks_point_group_t, name) == 44, "group name offset");
_Static_assert(offsetof(dt_masks_point_group_t, group_opacity) == 172,
               "group opacity field offset");
_Static_assert(offsetof(dt_masks_point_group_t, preset_note) == 176,
               "group preset note offset");

#include "mask_shim.h"

#include "mask_clip.inc"
#include "mask_isnormal.inc"
#include "mask_sqf.inc"
#include "mask_fast_hypot.inc"
#include "mask_deg2rad.inc"
#include "mask_roundup.inc"

static inline gboolean dt_dev_distort_transform_plus(dt_develop_t *dev,
                                                     dt_dev_pixelpipe_t *pipe,
                                                     const int iop_order,
                                                     const int dir,
                                                     float *points,
                                                     const size_t points_count)
{
  (void)dev;
  (void)pipe;
  (void)iop_order;
  (void)dir;
  (void)points;
  (void)points_count;
  return TRUE;
}

static inline gboolean dt_dev_distort_backtransform_plus(dt_develop_t *dev,
                                                         dt_dev_pixelpipe_t *pipe,
                                                         const int iop_order,
                                                         const int dir,
                                                         float *points,
                                                         const size_t points_count)
{
  (void)dev;
  (void)pipe;
  (void)iop_order;
  (void)dir;
  (void)points;
  (void)points_count;
  return TRUE;
}

#include "mask_circle_roi.inc"
#include "mask_gradient_lookup.inc"
#include "mask_gradient_roi.inc"

static void run_circle(const float center[2],
                       const float radius,
                       const float border,
                       const int iwidth,
                       const int iheight,
                       const dt_iop_roi_t *roi,
                       float *buffer,
                       int extent_out[4])
{
  dt_masks_point_circle_t point;
  point.center[0] = center[0];
  point.center[1] = center[1];
  point.radius = radius;
  point.border = border;

  GList node;
  node.data = &point;
  node.next = NULL;

  dt_masks_form_t form;
  memset(&form, 0, sizeof(form));
  form.points = &node;
  strcpy(form.name, "circle");

  dt_dev_pixelpipe_t pipe;
  pipe.iwidth = iwidth;
  pipe.iheight = iheight;
  dt_dev_pixelpipe_iop_t piece;
  piece.pipe = &pipe;
  dt_iop_module_t module;
  module.dev = NULL;
  module.iop_order = 0;

  dt_masks_extent_t extent = {0, 0, -1, -1};
  memset(buffer, 0, sizeof(float) * (size_t)roi->width * (size_t)roi->height);
  _circle_get_mask_roi(&module, &piece, &form, roi, buffer, &extent);
  extent_out[0] = extent.x0;
  extent_out[1] = extent.y0;
  extent_out[2] = extent.x1;
  extent_out[3] = extent.y1;
}

static void run_gradient(const float anchor[2],
                         const float rotation,
                         const float compression,
                         const float steepness,
                         const float curvature,
                         const int state,
                         const int iwidth,
                         const int iheight,
                         const dt_iop_roi_t *roi,
                         float *buffer,
                         int extent_out[4])
{
  dt_masks_point_gradient_t point;
  point.anchor[0] = anchor[0];
  point.anchor[1] = anchor[1];
  point.rotation = rotation;
  point.compression = compression;
  point.steepness = steepness;
  point.curvature = curvature;
  point.state = state;

  GList node;
  node.data = &point;
  node.next = NULL;

  dt_masks_form_t form;
  memset(&form, 0, sizeof(form));
  form.points = &node;
  strcpy(form.name, "gradient");

  dt_dev_pixelpipe_t pipe;
  pipe.iwidth = iwidth;
  pipe.iheight = iheight;
  dt_dev_pixelpipe_iop_t piece;
  piece.pipe = &pipe;
  dt_iop_module_t module;
  module.dev = NULL;
  module.iop_order = 0;

  dt_masks_extent_t extent = {0, 0, -1, -1};
  memset(buffer, 0, sizeof(float) * (size_t)roi->width * (size_t)roi->height);
  _gradient_get_mask_roi(&module, &piece, &form, roi, buffer, &extent);
  extent_out[0] = extent.x0;
  extent_out[1] = extent.y0;
  extent_out[2] = extent.x1;
  extent_out[3] = extent.y1;
}

int oracle_mask_circle_roi(const float center[2],
                           const float radius,
                           const float border,
                           const int iwidth,
                           const int iheight,
                           const int roi_x,
                           const int roi_y,
                           const int roi_w,
                           const int roi_h,
                           const float roi_scale,
                           float *const buffer,
                           int extent_out[4])
{
  const dt_iop_roi_t roi = {roi_x, roi_y, roi_w, roi_h, roi_scale};
  run_circle(center, radius, border, iwidth, iheight, &roi, buffer, extent_out);
  return 1;
}

int oracle_mask_gradient_roi(const float anchor[2],
                             const float rotation,
                             const float compression,
                             const float steepness,
                             const float curvature,
                             const int state,
                             const int iwidth,
                             const int iheight,
                             const int roi_x,
                             const int roi_y,
                             const int roi_w,
                             const int roi_h,
                             const float roi_scale,
                             float *const buffer,
                             int extent_out[4])
{
  const dt_iop_roi_t roi = {roi_x, roi_y, roi_w, roi_h, roi_scale};
  run_gradient(anchor, rotation, compression, steepness, curvature, state, iwidth,
               iheight, &roi, buffer, extent_out);
  return 1;
}
