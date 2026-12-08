// SPDX-License-Identifier: GPL-3.0-or-later
// Glue shim for the verbatim `_circle_get_mask_roi` / `_gradient_get_mask_roi`
// fragments. It carries only the type surface those functions touch plus the
// helper macros they expect; the point structs, the gradient state enum, the
// refinement and the group point come from verbatim `.inc` fragments.
//
// PREMISE for the two transform stubs (defined in mask_tu.c, not here): the
// oracle chain the gate models has no geometry module (flip/crop/ashift/lens)
// between the decoded image and the drawn mask, so upstream's
// `dt_dev_distort_transform_plus` / `dt_dev_distort_backtransform_plus` are
// the identity there. The stubs return success and leave the points alone.
// The 22 MP full-chain gate against the real baseline binary proves that
// premise end to end; this shim only serves the synthetic bit-exact gate.
#ifndef LIGHTAMER_MASK_SHIM_H
#define LIGHTAMER_MASK_SHIM_H

#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef int gboolean;
#define TRUE 1
#define FALSE 0

// glib's macros, verbatim semantics (arguments may be evaluated twice).
#define MAX(a, b) (((a) > (b)) ? (a) : (b))
#define MIN(a, b) (((a) < (b)) ? (a) : (b))
#define CLAMP(x, low, high) (((x) > (high)) ? (high) : (((x) < (low)) ? (low) : (x)))

#define DT_2PI_F 6.28318530717958647693f
#define M_PI_F 3.14159265358979323846f

// The oracle build has no OpenMP: upstream's pragma macros are no-ops.
#define DT_OMP_DECLARE_SIMD(...)
#define DT_OMP_FOR(...)
#define DT_OMP_FOR_CAP_THREADS(...)
#define DT_OMP_FOR_SIMD(...)

#define DT_DEV_TRANSFORM_DIR_BACK_INCL 0

// Only referenced from `dt_print(...)` arguments, which the macro drops.
static inline double dt_get_debug_wtime(void)
{
  return 0.0;
}
static inline double dt_get_lap_time(const double *start)
{
  (void)start;
  return 0.0;
}
#define dt_print(...) ((void)0)

typedef struct dt_develop_t dt_develop_t;
typedef struct dt_g_list_t
{
  void *data;
  struct dt_g_list_t *next;
} GList;

typedef struct dt_dev_pixelpipe_t
{
  int iwidth, iheight;
} dt_dev_pixelpipe_t;

typedef struct dt_dev_pixelpipe_iop_t
{
  dt_dev_pixelpipe_t *pipe;
} dt_dev_pixelpipe_iop_t;

typedef struct dt_iop_module_t
{
  dt_develop_t *dev;
  int iop_order;
} dt_iop_module_t;

typedef struct dt_iop_roi_t
{
  int x, y, width, height;
  float scale;
} dt_iop_roi_t;

typedef struct dt_masks_form_t
{
  GList *points;
  char name[128];
} dt_masks_form_t;

typedef struct dt_masks_extent_t
{
  int x0, y0, x1, y1;
} dt_masks_extent_t;

static inline float *dt_alloc_align_float(const size_t n)
{
  return (float *)malloc(n * sizeof(float));
}

static inline void dt_free_align(void *p)
{
  free(p);
}

#endif
