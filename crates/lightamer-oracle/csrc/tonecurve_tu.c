// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim tonecurve params/data/nodes/legacy/commit/init-pipe/
// init/process plus the prophoto Lab wrappers, with direct-entry probes the
// `tonecurve_oracle` gate compares against the Rust module. Upstream callback
// names collide across modules, so `process`/`commit_params`/`init`/
// `init_pipe` are macro-renamed to `tonecurve_*` before the verbatim
// includes; the .inc bytes stay untouched. `legacy_params` (191-305) is
// included singly with no rename: no other TU defines that symbol, so there
// is no duplicate to guard against (`check-oracle-symbols` pins this).
// Machine presets (`preset_camera_curves`/`init_presets`), the OpenCL
// kernel, and the GUI are not extracted: defaults, commit tables,
// coefficients, and pixels are what the gates compare.
#include "dt_shim.h"

#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Node cap: `DT_IOP_TONECURVE_MAXNODES` is `MAX_ANCHORS`
// (`tonecurve.c:47`, `curve_tools.h:33`); the curve header, included below
// ahead of the params fragment, provides the value.
#define DT_IOP_TONECURVE_MAXNODES MAX_ANCHORS
#include "highlights_simd.inc"
#include "pipe_type_enum.inc"
#include "temperature_preview_pred.inc"
#include "copy_pixel.inc"
#include "curve_tools_header.inc"
#include "curves_decls.h"

#include "draw_curve_struct.inc"
#include "draw_curve_life.inc"
#include "draw_curve_points.inc"
#include "draw_curve_calc.inc"

#include "mixf.inc"
#include "colorspaces_apply.inc"
#include "colorspaces_prophoto.inc"
#include "iopprofile_inline.inc"
#include "iopprofile_luminance.inc"
#include "colorspaces_luminance.inc"
#include "sum3f.inc"
#include "rgb_norms.inc"
#include "estimate_exp.inc"
#include "tonecurve_prophoto.inc"

#include "tonecurve_params.inc"
#include "tonecurve_data.inc"
#include "tonecurve_nodes.inc"
#include "tonecurve_legacy.inc"

// The verbatim `process` resolves its RGB-arm profile through
// `dt_ioppr_add_profile_info_to_list(self->dev, PROPHOTO_RGB, ...)` (a
// session lookup, defined once in `iop_profile_tu.c`, never included here).
// The probe injects the caller's stack profile at that call site instead
// (the rgbcurve `pipe.work_profile_info` injection precedent): pixel math —
// the verbatim `process` plus the verbatim `dt_rgb_norm` leg reading the
// injected profile — stays verbatim. Upstream-leg equality is pinned by the
// 22 MP整链门 RGB联动臂 against the real baseline binary, not here.
static dt_iop_order_iccprofile_info_t *tonecurve_test_profile;
static dt_iop_order_iccprofile_info_t *tonecurve_add_profile_info_to_list(
  struct dt_develop_t *dev, dt_colorspaces_color_profile_type_t type,
  const char *filename, int intent)
{
  (void)dev;
  (void)type;
  (void)filename;
  (void)intent;
  return tonecurve_test_profile;
}
#define dt_ioppr_add_profile_info_to_list tonecurve_add_profile_info_to_list

#define process tonecurve_process
#define commit_params tonecurve_commit_params
#define init tonecurve_init
#define init_pipe tonecurve_init_pipe
#include "tonecurve_initpipe.inc"
#include "tonecurve_init.inc"
#include "tonecurve_commit.inc"
#include "tonecurve_process.inc"
#undef process
#undef commit_params
#undef init
#undef init_pipe
#undef dt_ioppr_add_profile_info_to_list

// --- direct entries --------------------------------------------------------
// The gates call the verbatim callbacks straight at explicit params and
// pixels: like one chain stage, minus the chain. The stack profile selects
// the RGB-arm `dt_rgb_norm` prophoto leg; NULL selects the unusable leg
// (the probe only passes NULL when `preserve == NONE`, which never reads it).

static void tonecurve_fill(dt_iop_tonecurve_params_t *p, const float nodes[3][20][2],
                           const int num[3], const int type[3], int autoscale, int unbound,
                           int preserve)
{
  memset(p, 0, sizeof(*p));
  for(int ch = 0; ch < ch_max; ch++)
  {
    for(int k = 0; k < num[ch]; k++)
    {
      p->tonecurve[ch][k].x = nodes[ch][k][0];
      p->tonecurve[ch][k].y = nodes[ch][k][1];
    }
    p->tonecurve_nodes[ch] = num[ch];
    p->tonecurve_type[ch] = type[ch];
  }
  p->tonecurve_autoscale_ab = autoscale;
  p->tonecurve_unbound_ab = unbound;
  p->preserve_colors = preserve;
}

static void tonecurve_install(dt_iop_order_iccprofile_info_t *profile, const float *matrix_in9,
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
void oracle_tonecurve_defaults(float nodes_out[3][20][2], int num_out[3], int type_out[3],
                               int *autoscale, int *unbound, int *preserve)
{
  dt_iop_tonecurve_params_t params;
  memset(&params, 0, sizeof(params));
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  self.default_params = &params;
  tonecurve_init(&self);
  for(int ch = 0; ch < ch_max; ch++)
  {
    num_out[ch] = params.tonecurve_nodes[ch];
    type_out[ch] = params.tonecurve_type[ch];
    for(int k = 0; k < 20; k++)
    {
      nodes_out[ch][k][0] = params.tonecurve[ch][k].x;
      nodes_out[ch][k][1] = params.tonecurve[ch][k].y;
    }
  }
  *autoscale = params.tonecurve_autoscale_ab;
  *unbound = params.tonecurve_unbound_ab;
  *preserve = params.preserve_colors;
}

// Verbatim `init` + `init_pipe` + `commit_params` over a fresh data struct
// (malloc'd, like the pipe): three 65536-float tables, three L-fit values,
// twelve ab-fit values. `init_pipe` must run verbatim first:
// `dt_draw_curve_destroy(NULL)` dereferences NULL, so a zeroed struct straight
// into commit would crash in the rebuild leg.
void oracle_tonecurve_commit(const float nodes[3][20][2], const int num[3], const int type[3],
                             int autoscale, int unbound, int preserve, float tables[3][65536],
                             float coeffs_L[3], float coeffs_ab[12])
{
  dt_iop_tonecurve_params_t params;
  tonecurve_fill(&params, nodes, num, type, autoscale, unbound, preserve);
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  self.default_params = &params;
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.pipe = &pipe;
  piece.colors = 4;
  tonecurve_init_pipe(&self, &pipe, &piece);
  tonecurve_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dt_iop_tonecurve_data_t *data = piece.data;
  for(int ch = 0; ch < ch_max; ch++)
    memcpy(tables[ch], data->table[ch], sizeof(data->table[ch]));
  memcpy(coeffs_L, data->unbounded_coeffs_L, sizeof(data->unbounded_coeffs_L));
  memcpy(coeffs_ab, data->unbounded_coeffs_ab, sizeof(data->unbounded_coeffs_ab));
  for(int ch = 0; ch < ch_max; ch++)
    if(data->curve[ch]) dt_draw_curve_destroy(data->curve[ch]);
  free(data);
  piece.data = NULL;
}

// Verbatim `commit_params` then verbatim `process` over one tight Lab plane:
// the pixel arms always read the commit's own tables, so the commit runs
// deterministically inside the probe (fresh curves via verbatim `init_pipe`,
// same as the commit probe). The injected profile selects the RGB-arm
// `dt_rgb_norm` prophoto leg; NULL is only valid with `preserve == NONE`.
void oracle_tonecurve_process(const float nodes[3][20][2], const int num[3], const int type[3],
                              int autoscale, int unbound, int preserve, const float *matrix_in9,
                              const float *lut0, const float *lut1, const float *lut2,
                              const float *coeffs9, int lutsize, int nonlinear, const float *in,
                              float *out, int w, int h)
{
  dt_iop_tonecurve_params_t params;
  tonecurve_fill(&params, nodes, num, type, autoscale, unbound, preserve);
  dt_iop_order_iccprofile_info_t profile;
  memset(&profile, 0, sizeof(profile));
  tonecurve_install(&profile, matrix_in9, lut0, lut1, lut2, coeffs9, lutsize, nonlinear);
  tonecurve_test_profile = matrix_in9 ? &profile : NULL;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  self.default_params = &params;
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  dt_iop_tonecurve_data_t *data = NULL;
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.pipe = &pipe;
  piece.colors = 4;
  tonecurve_init_pipe(&self, &pipe, &piece);
  tonecurve_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  dt_iop_roi_t roi;
  memset(&roi, 0, sizeof(roi));
  roi.width = w;
  roi.height = h;
  roi.scale = 1.0f;
  tonecurve_process(&self, &piece, in, out, &roi, &roi);
  data = piece.data;
  for(int ch = 0; ch < ch_max; ch++)
    if(data->curve[ch]) dt_draw_curve_destroy(data->curve[ch]);
  free(data);
  piece.data = NULL;
  tonecurve_test_profile = NULL;
}
