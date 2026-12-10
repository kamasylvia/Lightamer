// SPDX-License-Identifier: GPL-3.0-or-later
// Glue shim for the verbatim `_circle_get_mask_roi` /
// `_ellipse_get_mask_roi` / `_gradient_get_mask_roi` fragments. It carries
// only the type surface those functions touch plus the helper macros they
// expect; the point structs, the gradient state enum, the refinement and the
// group point come from verbatim `.inc` fragments.
//
// The two transform stubs (defined in mask_tu.c, not here) model the loader
// crop: the pipe input is the whole raw buffer and rawprepare shifts mask
// points by its left/top crop. They call the verbatim
// `distort_transform` / `distort_backtransform` fragments
// (`mask_rawprepare_transform.inc`, `mask_rawprepare_backtransform.inc`).
//
// B14-1a carried the opposite premise ("no geometry module on the modeled
// chain, so the transforms are the identity"); the 22 MP gate against the
// pinned binary refuted it: that DNG's uncropped sensor is 5920x3950 with a
// 140/96 left/top crop, and the baseline circle lands at (2820, 1879), not
// (2880, 1920). The stubs are no longer the identity.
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
// Generic pragma (`src/common/darktable.h:126`): empty without OpenMP, like
// the loop macros above. Only `blendif_lab_make_mask`'s row loops use it.
#define DT_OMP_PRAGMA(...)

// Upstream's aligned four-lane pixel vector (`src/common/dttypes.h`): the
// alignment is a codegen hint, so the shim drops it. Only the linking-only
// `_blendif_lch` / `dt_Lab_2_LCH` fragments name it.
typedef float dt_aligned_pixel_t[4];
#define DT_ALIGNED_PIXEL

#define DT_DEV_TRANSFORM_DIR_BACK_INCL 0
#define DT_DEV_TRANSFORM_DIR_ALL 1
#define DT_DEV_TRANSFORM_DIR_FORW_INCL 2
#define DT_DEV_TRANSFORM_DIR_BACK_EXCL 3

// Upstream's alignment assumption is a codegen hint; the shim's plain
// malloc/calloc storage is at least 16-byte aligned, so dropping the hint
// changes no value.
#define DT_IS_ALIGNED(x) (x)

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

// glib surface the path fragments walk: `g_list_next` is glib's
// unchecked field access (every caller guards for NULL first), and the rest
// are the two list helpers from `src/common/darktable.h` plus the length walk
// and `g_strlcpy` the dynbuf tag copy uses.
typedef unsigned int guint;
#define g_list_next(list) ((list)->next)
static inline guint g_list_length(const GList *list)
{
  guint n = 0;
  for(; list; list = g_list_next(list)) n++;
  return n;
}
static inline size_t g_strlcpy(char *dest, const char *src, size_t size)
{
  const size_t len = strlen(src);
  if(size > 0)
  {
    const size_t copy = len < size - 1 ? len : size - 1;
    memcpy(dest, src, copy);
    dest[copy] = '\0';
  }
  return len;
}

typedef struct dt_iop_roi_t
{
  int x, y, width, height;
  float scale;
} dt_iop_roi_t;

typedef struct dt_dev_pixelpipe_t
{
  int iwidth, iheight;
  // The modeled chain's single transform module: the loader crop. The
  // wrappers set these from the `MaskRegion` crop fields.
  int crop_x, crop_y;
} dt_dev_pixelpipe_t;

typedef struct dt_iop_rawprepare_data_t
{
  int left, top;
} dt_iop_rawprepare_data_t;

typedef struct dt_dev_pixelpipe_iop_t
{
  dt_dev_pixelpipe_t *pipe;
  void *data;
  dt_iop_roi_t buf_in;
  float iscale;
  // Channels per pixel of the module's output (`piece->colors`); only
  // `dt_develop_blendif_lab_make_mask` reads it (4 = Lab). Zero in the shape
  // TUs, which never touch it.
  int colors;
} dt_dev_pixelpipe_iop_t;

typedef struct dt_iop_module_t
{
  dt_develop_t *dev;
  int iop_order;
} dt_iop_module_t;

typedef struct dt_masks_form_t
{
  GList *points;
  // Clone/heal origin (dx, dy, angle); read only by the `source = TRUE`
  // branch of `_path_get_pts_border`, which the rendering chain never takes.
  float source[3];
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

static inline int *dt_alloc_align_int(const size_t n)
{
  return (int *)malloc(n * sizeof(int));
}

static inline float *dt_calloc_align_float(const size_t n)
{
  return (float *)calloc(n, sizeof(float));
}

static inline void dt_free_align(void *p)
{
  free(p);
}

#endif
