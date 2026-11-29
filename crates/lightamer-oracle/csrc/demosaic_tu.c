// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim demosaic fragments in
// dependency order (leaf statics before their callers). Upstream callback
// names collide across modules (every iop defines `process`), so the
// common names are macro-renamed to demosaic_* before the verbatim
// includes; the .inc bytes stay untouched.
//
// Untranscribed callees abort below (TU-local statics, same signatures as
// upstream): the VNG/X-Trans/LMMSE demosaicers, the capture-sharpen legs,
// and the dual blender. The process arms naming them never run here —
// tests select RCD, the passthroughs, or the monochrome leg only — and any
// future caller reaching one fails loudly instead of diverging.
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "temperature_preview_pred.inc"
#include "highlights_fast_pred.inc"
#include "demosaic_pipepred.inc"
#include "demosaic_simd.inc"
#include "demosaic_rcddefs.inc"
#include "demosaic_math.inc"
#include "demosaic_fcn.inc"
#include "demosaic_alloc.inc"
#include "demosaic_imagealloc.inc"
#include "demosaic_types.inc"
#include "demosaic_methodstr.inc"
#include "dng_gainmap_struct.inc"
#include "demosaic_monopred.inc"
#include "demosaic_variance.inc"
#include "demosaic_basics.inc"
#include "demosaic_passthrough.inc"
#include "demosaic_ppg.inc"
#include "demosaic_rcd.inc"
#include "demosaic_fullscale.inc"
#include "demosaic_gainmap.inc"
#include "demosaic_tiling.inc"

static void vng_interpolate(float *out,
                            const float *const in,
                            const int width,
                            const int height,
                            const uint32_t filters,
                            const uint8_t (*const xtrans)[6],
                            const gboolean only_vng_linear)
{
  (void)out;
  (void)in;
  (void)width;
  (void)height;
  (void)filters;
  (void)xtrans;
  (void)only_vng_linear;
  fprintf(stderr, "oracle: VNG requested, the arm stays unselected\n");
  abort();
}

static void xtrans_fdc_interpolate(float *out,
                                   const float *const in,
                                   const int width,
                                   const int height,
                                   const uint8_t (*const xtrans)[6],
                                   const int iso)
{
  (void)out;
  (void)in;
  (void)width;
  (void)height;
  (void)xtrans;
  (void)iso;
  fprintf(stderr, "oracle: X-Trans FDC requested, the arm stays unselected\n");
  abort();
}

static void xtrans_markesteijn_interpolate(float *out,
                                           const float *const in,
                                           const int width,
                                           const int height,
                                           const uint8_t (*const xtrans)[6],
                                           const int passes,
                                           const uint32_t filters)
{
  (void)out;
  (void)in;
  (void)width;
  (void)height;
  (void)xtrans;
  (void)passes;
  (void)filters;
  fprintf(stderr, "oracle: X-Trans Markesteijn requested, the arm stays unselected\n");
  abort();
}

static void lmmse_demosaic(float *const restrict out,
                           const float *const restrict in,
                           const int width,
                           const int height,
                           const uint32_t filters,
                           const dt_iop_demosaic_lmmse_t mode,
                           const float scaler)
{
  (void)out;
  (void)in;
  (void)width;
  (void)height;
  (void)filters;
  (void)mode;
  (void)scaler;
  fprintf(stderr, "oracle: LMMSE requested, the arm stays unselected\n");
  abort();
}

static float _capture_radius(dt_iop_module_t *self,
                             dt_dev_pixelpipe_iop_t *const piece,
                             float *const in,
                             const dt_iop_roi_t *const roi,
                             const uint8_t (*const xtrans)[6],
                             const uint32_t filters)
{
  (void)self;
  (void)piece;
  (void)in;
  (void)roi;
  (void)xtrans;
  (void)filters;
  fprintf(stderr, "oracle: capture-sharpen requested, the leg stays off\n");
  abort();
}

static float _capture_noise(dt_iop_module_t *self,
                            dt_dev_pixelpipe_iop_t *const piece)
{
  (void)self;
  (void)piece;
  fprintf(stderr, "oracle: capture-sharpen requested, the leg stays off\n");
  abort();
}

static void _capture_sharpen(dt_iop_module_t *self,
                             dt_dev_pixelpipe_iop_t *const piece,
                             const float *const in,
                             float *out,
                             const int width,
                             const int height,
                             const int dx,
                             const int dy,
                             const gboolean show_variance_mask,
                             const gboolean show_sigma_mask,
                             const uint8_t (*const xtrans)[6],
                             const uint32_t filters)
{
  (void)self;
  (void)piece;
  (void)in;
  (void)out;
  (void)width;
  (void)height;
  (void)dx;
  (void)dy;
  (void)show_variance_mask;
  (void)show_sigma_mask;
  (void)xtrans;
  (void)filters;
  fprintf(stderr, "oracle: capture-sharpen requested, the leg stays off\n");
  abort();
}

static void dual_demosaic(dt_dev_pixelpipe_iop_t *piece,
                          float *const restrict high_data,
                          const float *const restrict raw_data,
                          const int width,
                          const int height,
                          const uint32_t filters,
                          const uint8_t (*const xtrans)[6],
                          const gboolean dual_mask,
                          const float dual_threshold)
{
  (void)piece;
  (void)high_data;
  (void)raw_data;
  (void)width;
  (void)height;
  (void)filters;
  (void)xtrans;
  (void)dual_mask;
  (void)dual_threshold;
  fprintf(stderr, "oracle: dual demosaic requested, the leg stays off\n");
  abort();
}

#define process demosaic_process
#define commit_params demosaic_commit_params
#define reload_defaults demosaic_reload_defaults
#define init_pipe demosaic_init_pipe
#define cleanup_pipe demosaic_cleanup_pipe
#define modify_roi_out demosaic_modify_roi_out
#define modify_roi_in demosaic_modify_roi_in
#include "demosaic_process.inc"
#include "demosaic_commit.inc"
#include "demosaic_pipe.inc"
#include "demosaic_defaults.inc"
#include "demosaic_roi.inc"
#undef process
#undef commit_params
#undef reload_defaults
#undef init_pipe
#undef cleanup_pipe
#undef modify_roi_out
#undef modify_roi_in

// `dt_dev_prepare_piece_cfa` is NOT included here (the hotpixels TU
// already defines it once for the whole archive).
