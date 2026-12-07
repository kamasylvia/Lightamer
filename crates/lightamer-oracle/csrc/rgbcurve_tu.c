// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim rgbcurve params/commit/lut/process plus the forward
// middle-grey compensation, with direct-entry probes the `rgbcurve_oracle`
// gate compares against the Rust module. Upstream callback names collide
// across modules, so `process`/`commit_params`/`init` are macro-renamed to
// `rgbcurve_*` before the verbatim includes; the .inc bytes stay untouched.
// `init_presets` (body-specific presets), the OpenCL kernel, and the GUI
// are not extracted: defaults, commit, tables, coefficients, and pixels
// are what the gates compare.
#include "dt_shim.h"

#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Node cap: `DT_IOP_RGBCURVE_MAXNODES` is `MAX_ANCHORS`
// (`rgbcurve.c:36`, `curve_tools.h:33`); the curve header, included below
// ahead of the params fragment, provides the value.
#define DT_IOP_RGBCURVE_MAXNODES MAX_ANCHORS
#include "highlights_simd.inc"
#include "pipe_type_enum.inc"
#include "temperature_preview_pred.inc"
#include "iopprofile_pipeget.inc"
#include "copy_pixel.inc"
#include "mixf.inc"
#include "colorspaces_apply.inc"
#include "iopprofile_inline.inc"
#include "estimate_exp.inc"
#include "curve_tools_header.inc"
#include "curve_tools_solve.inc"
#include "curve_tools_cubic.inc"
#include "curve_tools_monotone.inc"
#include "curve_tools_catmull.inc"
#include "curve_tools_dispatch.inc"
#include "curve_tools_hermite_val.inc"
#include "curve_tools_cubic_val.inc"
#include "curve_tools_sample.inc"

#include "draw_curve_struct.inc"
#include "draw_curve_life.inc"
#include "draw_curve_points.inc"
#include "draw_curve_calc.inc"

#include "iopprofile_luminance.inc"
#include "colorspaces_luminance.inc"
#include "rgb_norms.inc"
#include "iopprofile_uncompensate.inc"
#include "iopprofile_compensate.inc"

#include "rgbcurve_params.inc"
#include "rgbcurve_data.inc"
#include "rgbcurve_nodes.inc"

#define process rgbcurve_process
#define commit_params rgbcurve_commit_params
#define init rgbcurve_init
#include "rgbcurve_init.inc"
#include "rgbcurve_lut.inc"
#include "rgbcurve_commit.inc"
#include "rgbcurve_process.inc"
#undef process
#undef commit_params
#undef init

// --- direct entries --------------------------------------------------------
// The gates call the verbatim callbacks straight at explicit params and
// pixels: like one chain stage, minus the chain. A NULL matrix selects the
// memcpy/NULL legs; otherwise the stack profile carries the caller's legs
// (input leg for `dt_rgb_norm`, output leg for the middle-grey pair).

static void rgbcurve_fill(dt_iop_rgbcurve_params_t *p, const float nodes[3][20][2],
                          const int num[3], const int type[3], int autoscale, int comp,
                          int preserve)
{
  memset(p, 0, sizeof(*p));
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
  {
    p->curve_num_nodes[ch] = num[ch];
    p->curve_type[ch] = type[ch];
    for(int k = 0; k < 20; k++)
    {
      p->curve_nodes[ch][k].x = nodes[ch][k][0];
      p->curve_nodes[ch][k].y = nodes[ch][k][1];
    }
  }
  p->curve_autoscale = autoscale;
  p->compensate_middle_grey = comp;
  p->preserve_colors = preserve;
}

static void rgbcurve_install_in(dt_iop_order_iccprofile_info_t *profile, const float *matrix_in9,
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

static void rgbcurve_install_out(dt_iop_order_iccprofile_info_t *profile,
                                 const float *matrix_out_t16, const float *lut0,
                                 const float *lut1, const float *lut2, const float *coeffs9,
                                 int lutsize)
{
  if(matrix_out_t16)
    for(int r = 0; r < 4; r++)
      for(int c = 0; c < 4; c++)
        profile->matrix_out_transposed[r][c] = matrix_out_t16[r * 4 + c];
  profile->lut_out[0] = (float *)lut0;
  profile->lut_out[1] = (float *)lut1;
  profile->lut_out[2] = (float *)lut2;
  if(coeffs9)
    for(int k = 0; k < 3; k++)
      for(int j = 0; j < 3; j++) profile->unbounded_coeffs_out[k][j] = coeffs9[k * 3 + j];
  profile->lutsize = lutsize;
}

// Verbatim `init` over a stack module whose `default_params` points at a
// stack params struct: the shipped defaults the Rust side must match.
void oracle_rgbcurve_defaults(float nodes_out[3][20][2], int num_out[3], int type_out[3],
                              int *autoscale, int *comp, int *preserve)
{
  dt_iop_rgbcurve_params_t params;
  memset(&params, 0, sizeof(params));
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  self.default_params = &params;
  rgbcurve_init(&self);
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
  {
    num_out[ch] = params.curve_num_nodes[ch];
    type_out[ch] = params.curve_type[ch];
    for(int k = 0; k < 20; k++)
    {
      nodes_out[ch][k][0] = params.curve_nodes[ch][k].x;
      nodes_out[ch][k][1] = params.curve_nodes[ch][k].y;
    }
  }
  *autoscale = params.curve_autoscale;
  *comp = params.compensate_middle_grey;
  *preserve = params.preserve_colors;
}

// Verbatim `commit_params` + `_generate_curve_lut` over a fresh data struct
// (zeroed, so every `curve_changed` starts TRUE, exactly like the first
// commit on a new piece): three float tables plus three fit triples.
void oracle_rgbcurve_commit(const float nodes[3][20][2], const int num[3], const int type[3],
                            int autoscale, int comp, int preserve, const float *matrix_out_t16,
                            const float *lut0, const float *lut1, const float *lut2,
                            const float *coeffs9, int lutsize, float tables[3][65536],
                            float coeffs[3][3])
{
  dt_iop_rgbcurve_params_t params;
  rgbcurve_fill(&params, nodes, num, type, autoscale, comp, preserve);
  dt_iop_order_iccprofile_info_t profile;
  dt_iop_order_iccprofile_info_t *work = NULL;
  if(matrix_out_t16)
  {
    memset(&profile, 0, sizeof(profile));
    rgbcurve_install_out(&profile, matrix_out_t16, lut0, lut1, lut2, coeffs9, lutsize);
    work = &profile;
  }
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  pipe.work_profile_info = work;
  dt_iop_rgbcurve_data_t data;
  memset(&data, 0, sizeof(data));
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.data = &data;
  piece.pipe = &pipe;
  piece.colors = 4;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  rgbcurve_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  // Fresh-piece curves (`init_pipe` builds one per channel before the first
  // commit; the zeroed struct has none): pre-create with the committed
  // types and force the rebuild leg, which destroys and recreates them.
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
  {
    data.curve[ch] = dt_draw_curve_new(0.0f, 1.0f, (unsigned int)params.curve_type[ch]);
    data.curve_changed[ch] = 1;
  }
  _generate_curve_lut(&pipe, &data);
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
  {
    memcpy(tables[ch], data.table[ch], sizeof(data.table[ch]));
    memcpy(coeffs[ch], data.unbounded_coeffs[ch], sizeof(data.unbounded_coeffs[ch]));
    if(data.curve[ch]) dt_draw_curve_destroy(data.curve[ch]);
  }
}

// Verbatim `process` over caller-supplied tables and fits: the data struct
// carries fresh-piece curves (`init_pipe` builds one per channel; the
// rebuild leg destroys and recreates them), so `_generate_curve_lut`
// re-derives the same tables deterministically and the pixel arms run over
// the caller's bytes. `w`/`h` size both rois; the pipe carries `work` (or
// NULL for the memcpy/NULL legs).
void oracle_rgbcurve_process(const float tables[3][65536], const float coeffs[3][3],
                             const float nodes[3][20][2], const int num[3], const int type[3],
                             int autoscale, int comp, int preserve, const float *matrix_in9,
                             const float *lut_in0, const float *lut_in1, const float *lut_in2,
                             const float *coeffs_in9, int lutsize_in, int nonlinear,
                             const float *matrix_out_t16, const float *lut_out0,
                             const float *lut_out1, const float *lut_out2,
                             const float *coeffs_out9, int lutsize_out, const float *in, float *out,
                             int w, int h)
{
  dt_iop_rgbcurve_params_t params;
  rgbcurve_fill(&params, nodes, num, type, autoscale, comp, preserve);
  dt_iop_order_iccprofile_info_t profile;
  dt_iop_order_iccprofile_info_t *work = NULL;
  if(matrix_in9 || matrix_out_t16)
  {
    memset(&profile, 0, sizeof(profile));
    rgbcurve_install_in(&profile, matrix_in9, lut_in0, lut_in1, lut_in2, coeffs_in9, lutsize_in,
                        nonlinear);
    rgbcurve_install_out(&profile, matrix_out_t16, lut_out0, lut_out1, lut_out2, coeffs_out9,
                         lutsize_out);
    work = &profile;
  }
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  pipe.work_profile_info = work;
  dt_iop_rgbcurve_data_t data;
  memset(&data, 0, sizeof(data));
  memcpy(&data.params, &params, sizeof(params));
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
  {
    memcpy(data.table[ch], tables[ch], sizeof(data.table[ch]));
    memcpy(data.unbounded_coeffs[ch], coeffs[ch], sizeof(data.unbounded_coeffs[ch]));
    data.curve[ch] = dt_draw_curve_new(0.0f, 1.0f, (unsigned int)params.curve_type[ch]);
    data.curve_changed[ch] = 1;
  }
  dt_dev_pixelpipe_iop_t piece;
  memset(&piece, 0, sizeof(piece));
  piece.data = &data;
  piece.pipe = &pipe;
  piece.colors = 4;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  dt_iop_roi_t roi;
  memset(&roi, 0, sizeof(roi));
  roi.width = w;
  roi.height = h;
  roi.scale = 1.0f;
  rgbcurve_process(&self, &piece, in, out, &roi, &roi);
  for(int ch = 0; ch < DT_IOP_RGBCURVE_MAX_CHANNELS; ch++)
    if(data.curve[ch]) dt_draw_curve_destroy(data.curve[ch]);
}

// Verbatim `dt_iop_estimate_exp`: four sample pairs in, one fit triple out.
void oracle_estimate_exp(const float x[4], const float y[4], float coeff_out[3])
{
  float fit[3];
  dt_iop_estimate_exp(x, y, 4, fit);
  memcpy(coeff_out, fit, sizeof(fit));
}

// Verbatim `dt_ioppr_compensate_middle_grey` against the output leg of a
// stack profile: the GUI-histogram direction (RGB -> Lab), kept as a gate
// for the Rust forward function. The pipe direction uses the reverse leg
// (`oracle_uncompensate` in the curves TU).
float oracle_compensate(float x, const float *matrix_in_t16, const float *lut0,
                        const float *lut1, const float *lut2, const float *coeffs9, int lutsize)
{
  dt_iop_order_iccprofile_info_t profile;
  memset(&profile, 0, sizeof(profile));
  for(int r = 0; r < 4; r++)
    for(int c = 0; c < 4; c++) profile.matrix_in_transposed[r][c] = matrix_in_t16[r * 4 + c];
  profile.lut_in[0] = (float *)lut0;
  profile.lut_in[1] = (float *)lut1;
  profile.lut_in[2] = (float *)lut2;
  for(int k = 0; k < 3; k++)
    for(int j = 0; j < 3; j++) profile.unbounded_coeffs_in[k][j] = coeffs9[k * 3 + j];
  profile.lutsize = lutsize;
  return dt_ioppr_compensate_middle_grey(x, &profile);
}
