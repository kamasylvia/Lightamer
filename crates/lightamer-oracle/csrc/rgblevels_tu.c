// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim rgblevels params/data/compute/commit/init/process plus
// direct-entry probes the `rgblevels_oracle` gate compares against the Rust
// module. Upstream callback names collide across modules, so
// `process`/`commit_params`/`init` are macro-renamed to `rgblevels_*` before
// the verbatim includes; the .inc bytes stay untouched.
// `legacy_params` does not exist upstream (no v1 branch); the OpenCL kernel,
// the GUI, and the auto-levels/region picker legs are not extracted: defaults,
// commit tables, coefficients, and pixels are what the gates compare.
#include "dt_shim.h"

#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Value vocabulary: `RGBLEVELS_MIN/MID/MAX` (`rgblevels.c:36-38`) sit above
// the extracted params range, so the TU carries them as glue (upstream
// values, cited here).
#define RGBLEVELS_MIN 0.f
#define RGBLEVELS_MID 0.5f
#define RGBLEVELS_MAX 1.f

#include "highlights_simd.inc"
#include "pipe_type_enum.inc"
#include "temperature_preview_pred.inc"
#include "copy_pixel.inc"
#include "curve_tools_header.inc"
#include "curves_decls.h"

#include "mixf.inc"
#include "colorspaces_apply.inc"
#include "iopprofile_inline.inc"
#include "iopprofile_luminance.inc"
#include "colorspaces_luminance.inc"
#include "sum3f.inc"
#include "rgb_norms.inc"

#include "rgblevels_params.inc"
#include "rgblevels_data.inc"

// Minimal GUI shape (exposure precedent): the verbatim `process` names
// `dt_iop_rgblevels_gui_data_t` (a GTK struct, not extracted) and touches
// only `call_auto_levels`, `channel`, and `params`; every probe passes NULL
// `gui_data`, so the shape is never observed beyond compiling the guarded legs.
typedef struct dt_iop_rgblevels_gui_data_t
{
  dt_iop_rgblevels_params_t params;
  int call_auto_levels;
  int channel;
} dt_iop_rgblevels_gui_data_t;

// Unreached with NULL `gui_data` (the probes never set it): the verbatim
// `process` calls these inside its `if(g && ...)` preview block, so the
// linker needs same-signature definitions.
static void _get_selected_area(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               dt_iop_rgblevels_gui_data_t *g, const dt_iop_roi_t *const roi_in,
                               int *box_out)
{
  (void)self;
  (void)piece;
  (void)g;
  (void)roi_in;
  (void)box_out;
  abort();
}

static void _auto_levels(const float *const img, const int width, const int height, int *box_area,
                         dt_iop_rgblevels_params_t *p, const int _channel,
                         const dt_iop_order_iccprofile_info_t *const work_profile)
{
  (void)img;
  (void)width;
  (void)height;
  (void)box_area;
  (void)p;
  (void)_channel;
  (void)work_profile;
  abort();
}

// Unreached with NULL `gui_data` for the same reason (it only runs inside
// the `if(g && ...)` block): upstream reads the live GUI-update flag here.
#define DT_IN_GUI_UPDATE() 0

#define process rgblevels_process
#define commit_params rgblevels_commit_params
#define init rgblevels_init
#include "rgblevels_compute.inc"
#include "rgblevels_commit.inc"
#include "rgblevels_init.inc"
#include "rgblevels_process.inc"
#undef process
#undef commit_params
#undef init

// --- direct entries --------------------------------------------------------
// The gates call the verbatim callbacks straight at explicit params and
// pixels: like one chain stage, minus the chain. A NULL matrix selects the
// NULL-profile leg; otherwise the stack profile carries the caller's input
// leg for the linked-arm `dt_rgb_norm` (`_compute_lut` reads no profile).

static void rgblevels_fill(dt_iop_rgblevels_params_t *p, int autoscale, int preserve,
                           const float levels[3][3])
{
  memset(p, 0, sizeof(*p));
  p->autoscale = autoscale;
  p->preserve_colors = preserve;
  for(int c = 0; c < DT_IOP_RGBLEVELS_MAX_CHANNELS; c++)
    for(int k = 0; k < 3; k++) p->levels[c][k] = levels[c][k];
}

static void rgblevels_install_in(dt_iop_order_iccprofile_info_t *profile, const float *matrix_in9,
                                 const float *lut0, const float *lut1, const float *lut2,
                                 const float *coeffs9, int lutsize, int nonlinear)
{
  if(matrix_in9)
    for(int r = 0; r < 3; r++)
      for(int c = 0; c < 4; c++) profile->matrix_in[r][c] = (c < 3) ? matrix_in9[r * 3 + c] : 0.0f;
  profile->lut_in[0] = (float *)lut0;
  profile->lut_in[1] = (float *)lut1;
  profile->lut_in[2] = (float *)lut2;
  if(coeffs9)
    for(int k = 0; k < 3; k++)
      for(int j = 0; j < 3; j++) profile->unbounded_coeffs_in[k][j] = coeffs9[k * 3 + j];
  profile->lutsize = lutsize;
  profile->nonlinearlut = nonlinear;
}

// Verbatim `init` over a stack module whose `default_params` points at a
// stack params struct: the shipped defaults the Rust side must match.
void oracle_rgblevels_defaults(float levels_out[3][3], int *autoscale, int *preserve)
{
  dt_iop_rgblevels_params_t params;
  memset(&params, 0, sizeof(params));
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  self.default_params = &params;
  rgblevels_init(&self);
  for(int c = 0; c < DT_IOP_RGBLEVELS_MAX_CHANNELS; c++)
    for(int k = 0; k < 3; k++) levels_out[c][k] = params.levels[c][k];
  *autoscale = params.autoscale;
  *preserve = params.preserve_colors;
}

// Verbatim `commit_params` over a fresh data struct (malloc'd, like
// `init_pipe`): three 65536-float tables plus three `inv_gamma` values.
void oracle_rgblevels_commit(int autoscale, int preserve, const float levels[3][3],
                             float tables[3][65536], float inv_gamma[3])
{
  dt_iop_rgblevels_params_t params;
  rgblevels_fill(&params, autoscale, preserve, levels);
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  dt_iop_rgblevels_data_t *data = malloc(sizeof(*data));
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.data = data;
  piece.pipe = &pipe;
  piece.colors = 4;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  rgblevels_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  for(int c = 0; c < DT_IOP_RGBLEVELS_MAX_CHANNELS; c++)
  {
    memcpy(tables[c], data->lut[c], sizeof(data->lut[c]));
    inv_gamma[c] = data->inv_gamma[c];
  }
  free(data);
}

// Verbatim `commit_params` then verbatim `process` over one tight RGBA
// plane: the pixel arms always read the commit's own tables, so the LUT
// derivation re-runs deterministically inside the probe. `matrix_in9` (plus
// the input-leg LUTs) selects the linked-arm `dt_rgb_norm` profile;
// NULL selects the NULL-profile leg.
void oracle_rgblevels_process(int autoscale, int preserve, const float levels[3][3],
                              const float *matrix_in9, const float *lut_in0, const float *lut_in1,
                              const float *lut_in2, const float *coeffs_in9, int lutsize_in,
                              int nonlinear, const float *in, float *out, int w, int h)
{
  dt_iop_rgblevels_params_t params;
  rgblevels_fill(&params, autoscale, preserve, levels);
  dt_iop_order_iccprofile_info_t profile;
  dt_iop_order_iccprofile_info_t *work = NULL;
  if(matrix_in9)
  {
    memset(&profile, 0, sizeof(profile));
    rgblevels_install_in(&profile, matrix_in9, lut_in0, lut_in1, lut_in2, coeffs_in9, lutsize_in,
                         nonlinear);
    work = &profile;
  }
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  pipe.work_profile_info = work;
  dt_iop_rgblevels_data_t *data = malloc(sizeof(*data));
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.data = data;
  piece.pipe = &pipe;
  piece.colors = 4;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  rgblevels_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dt_iop_roi_t roi;
  memset(&roi, 0, sizeof(roi));
  roi.width = w;
  roi.height = h;
  roi.scale = 1.0f;
  rgblevels_process(&self, &piece, in, out, &roi, &roi);
  free(data);
}
