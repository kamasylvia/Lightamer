// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim overexposed + RGB conversion
// fragments in dependency order. Upstream callback names collide across
// modules (every iop defines `process`/`commit_params`), so the common
// names are macro-renamed to overexposed_* before the verbatim includes;
// the .inc bytes stay untouched. The OpenCL path and the GUI are not
// extracted: pixels, the Full-pipe gate, and tiling are what the gates
// compare.
#include "dt_shim.h"
#include "oracle_abi.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#include "highlights_simd.inc"
#include "highlights_alloc.inc"
#include "temperature_d65.inc"
#include "temperature_colormatrix.inc"
#include "padded_matrix.inc"
#include "vector_ops.inc"
#include "copy_pixel.inc"
#include "estimate_exp.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "pipe_final_pred.inc"
#include "highlights_thread.inc"
#include "colorspaces_apply.inc"
#include "colorspaces_encoding.inc"
#include "mixf.inc"
#include "alloc1_align_type.inc"
#include "iopprofile_inline.inc"
#include "iopprofile_hdr.inc"

#include "iopprofile_statics.inc"
#include "iopprofile_unbounded.inc"
// The init/list pair (`init`/`cleanup`/`free`/`add_to_list`) already links
// from iop_profile_tu.c; this TU only declares them (see dt_shim.h) and
// keeps its own output setter below.
#include "iopprofile_outpipe.inc"

// Tiling-needs struct (`src/develop/tiling.h:25-41` @ 0217b5f1d5): the
// callback writes the seven verbatim fields; layout copied with the
// citation, like every enumerator value in the shim.
typedef struct dt_develop_tiling_t
{
  float factor;
  float factor_cl;
  float maxbuf;
  float maxbuf_cl;
  unsigned overhead;
  unsigned overlap;
  unsigned align;
} dt_develop_tiling_t;

// CPU RGB <-> RGB conversion (`dt_ioppr_transform_image_colorspace_rgb`)
// plus the device-to-output indicator conversion and their helpers.
#include "iopprofile_pipeget.inc"
#include "iopprofile_current.inc"
#include "iopprofile_matrixrgb.inc"
#include "iopprofile_rgb2rgb.inc"
#include "iopprofile_rgb.inc"

#include "overexposed_colors.inc"
#include "overexposed_devtypes.inc"

#define default_group overexposed_default_group
#define flags overexposed_flags
#define default_colorspace overexposed_default_colorspace
#include "overexposed_desc.inc"
#undef default_group
#undef flags
#undef default_colorspace

// The scope (histogram) profile for this run: what
// `dt_ioppr_get_scope_profile_info` would return in normal display mode
// (the histogram registry entry, sRGB by default; proof-mode legs stay
// out — the registry this TU builds carries no proof state). Pinned per
// call by `oracle_overexposed_run`, which builds the info before `process`.
static _Thread_local dt_iop_order_iccprofile_info_t *overexposed_scope_info = NULL;

dt_iop_order_iccprofile_info_t *dt_ioppr_get_scope_profile_info(
    struct dt_develop_t *dev, const dt_color_encoding_t *rendered)
{
  (void)dev;
  (void)rendered;
  return overexposed_scope_info;
}

#define process overexposed_process
#define commit_params overexposed_commit_params
#define tiling_callback overexposed_tiling_callback
#include "overexposed_process.inc"
#include "overexposed_commit.inc"
#include "overexposed_tiling.inc"
#undef process
#undef commit_params
#undef tiling_callback

// --- vtab glue -------------------------------------------------------------
void overexposed_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  piece->data = NULL;
}

void overexposed_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                              dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
}

void overexposed_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

void overexposed_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

// --- direct process entries ------------------------------------------------
// The gates call the verbatim `process` straight at explicit settings: the
// clipping mode, scheme, thresholds, switch, scope (histogram) profile, and
// the pipe's output profile. The module's chain position pins past
// colorout, like the real order list, so the current-profile lookup takes
// the output arm. `pipe_type`/`enabled` feed the verbatim `commit_params`,
// which only writes `piece->enabled`: upstream's `process` never reads it
// (the enable gate lives in the pixelpipe scheduler, which this direct
// entry bypasses), so every C run here takes the active path regardless of
// the gate inputs. The non-Full/disabled copy-through is a product-side
// assertion (commit `active=false` → copy), not an oracle cross-check.
// Returns 0 on the verbatim path (both profiles resolved).
int oracle_overexposed_run(int mode, int colorscheme, float lower, float upper, int enabled,
                           int scope_type, int output_type, int pipe_type,
                           const float *in, float *out, int width, int height)
{
  // Thread-local: the four gate tests run in parallel threads, and each
  // call owns its profile-info list (dither/finalscale keep process-static
  // state because they allocate nothing per call).
  static _Thread_local dt_develop_t dev;
  static _Thread_local dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  self.dev = &dev;
  self.op = "overexposed";
  self.iop_order = INT_MAX;
  dev.gui_attached = TRUE;
  dev.overexposed.enabled = enabled ? TRUE : FALSE;
  dev.overexposed.colorscheme = colorscheme;
  dev.overexposed.lower = lower;
  dev.overexposed.upper = upper;
  dev.overexposed.mode = mode;
  pipe.type = pipe_type;
  pipe.iscale = 1.0f;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = 1.0f;
  piece.colors = 4;
  piece.process_tiling_ready = TRUE;
  piece.process_cl_ready = TRUE;
  dt_iop_roi_t roi;
  roi.x = 0;
  roi.y = 0;
  roi.width = width;
  roi.height = height;
  roi.scale = 1.0f;
  piece.buf_in = roi;
  if(oracle_colorspaces_init()) return 2;
  // The output arm: what colorout's commit published (profile info for the
  // current-profile lookup, encoding for the device conversion).
  dt_iop_order_iccprofile_info_t *output_info =
    dt_ioppr_set_pipe_output_profile_info(&dev, &pipe,
                                          (dt_colorspaces_color_profile_type_t)output_type,
                                          "", NULL, DT_INTENT_PERCEPTUAL);
  if(!output_info) return 2;
  pipe.output_encoding.type = (dt_colorspaces_color_profile_type_t)output_type;
  pipe.output_encoding.filename[0] = '\0';
  pipe.output_encoding.profile = output_info->profile;
  pipe.output_encoding.intent = DT_INTENT_PERCEPTUAL;
  pipe.output_encoding.headroom = 1.0f;
  // The window device: this headless run has no window, and the product
  // pins the device end to sRGB (see the module docs), so the indicator
  // conversion reads sRGB → output on both sides.
  pipe.output.device.type = DT_COLORSPACE_SRGB;
  pipe.output.device.filename[0] = '\0';
  pipe.output.device.profile = NULL;
  pipe.output.device.intent = DT_INTENT_PERCEPTUAL;
  pipe.output.device.headroom = 1.0f;
  // The scope (histogram) profile: built per call and pinned for the
  // getter above, like the cached registry entry it stands in for.
  overexposed_scope_info =
    dt_ioppr_add_profile_info_to_list(&dev,
                                      (dt_colorspaces_color_profile_type_t)scope_type,
                                      "", DT_INTENT_RELATIVE_COLORIMETRIC);
  if(!overexposed_scope_info) return 2;
  dt_iop_overexposed_t params = { 0 };
  overexposed_init_pipe(&self, &pipe, &piece);
  // The Full-pipe enable gate: the verbatim `commit_params` (switch &&
  // Full pipe && attached GUI) writes the piece switch the process gates on.
  overexposed_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  overexposed_process(&self, &piece, in, out, &roi, &roi);
  overexposed_cleanup_pipe(&self, &pipe, &piece);
  // The verbatim path converted (both infos resolve with built-ins); the
  // copy-through legs only trigger on missing profiles.
  for(GList *l = dev.allprofile_info; l; l = g_list_next(l))
    dt_ioppr_free_profile_info(l->data);
  g_list_free(dev.allprofile_info);
  return 0;
}

// Tiling callback replay: the verbatim function writes the seven fields;
// the gate compares factor/maxbuf/overhead/overlap/align.
void oracle_overexposed_tiling(const oracle_roi *rin, const oracle_roi *rout, float *out5)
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
  dt_iop_roi_t c_rin = { rin->x, rin->y, rin->width, rin->height, rin->scale };
  dt_iop_roi_t c_rout = { rout->x, rout->y, rout->width, rout->height, rout->scale };
  struct dt_develop_tiling_t tiling;
  memset(&tiling, 0, sizeof(tiling));
  overexposed_tiling_callback(&self, &piece, &c_rin, &c_rout, &tiling);
  out5[0] = tiling.factor;
  out5[1] = tiling.maxbuf;
  out5[2] = (float)tiling.overhead;
  out5[3] = (float)tiling.overlap;
  out5[4] = (float)tiling.align;
}
