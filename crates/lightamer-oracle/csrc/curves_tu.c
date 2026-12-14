// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim curve evaluator (`curve_tools.c` + `draw.h`) and the
// RGB norms (`rgb_norms.h`) the B11 curve modules sample through, plus
// direct-entry probes the `curves_oracle` gate compares against. No chain
// stage: sampling and norms are pure functions, so the probes call the
// verbatim code straight at explicit inputs. The `.inc` bytes stay
// untouched; every name here is already globally unique, so no macro
// renames are needed.
#include "dt_shim.h"

#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "highlights_simd.inc"
#include "copy_pixel.inc"
#include "mixf.inc"
#include "colorspaces_apply.inc"
#include "iopprofile_inline.inc"
#include "curve_tools_header.inc"
#include "curve_tools_solve.inc"
#include "curve_tools_cubic.inc"
#include "curve_tools_monotone.inc"
#include "curve_tools_catmull.inc"
#include "curve_tools_dispatch.inc"
#include "curve_tools_hermite_val.inc"
#include "curve_tools_cubic_val.inc"
#include "curve_tools_sample.inc"
// Declarations of the verbatim externals above, checked against the
// definitions: a mismatched hand-written prototype fails here.
#include "curves_decls.h"

#include "draw_curve_struct.inc"
#include "draw_curve_life.inc"
#include "draw_curve_points.inc"
#include "draw_curve_calc.inc"

#include "iopprofile_luminance.inc"
#include "colorspaces_luminance.inc"
#include "sum3f.inc"
#include "rgb_norms.inc"
#include "iopprofile_uncompensate.inc"

// --- direct entries --------------------------------------------------------
// Full verbatim chain for one curve: new + add_point + CurveDataSample +
// smaple_values + destroy. Returns the `CurveDataSample` code; `y_out`
// (0x10000 floats) is only written when it is `CT_SUCCESS`.
int oracle_curve_table(unsigned int type, int n, const float *xs, const float *ys, float *y_out)
{
  if(n < 0 || n > MAX_ANCHORS) return CT_ERROR;
  dt_draw_curve_t *c = dt_draw_curve_new(0.0f, 1.0f, type);
  for(int i = 0; i < n; i++) dt_draw_curve_add_point(c, xs[i], ys[i]);
  c->csample.m_samplingRes = 0x10000;
  c->csample.m_outputRes = 0x10000;
  const int rc = CurveDataSample(&c->c, &c->csample);
  if(rc == CT_SUCCESS) dt_draw_curve_smaple_values(c, 0.0f, 1.0f, 0x10000, NULL, y_out);
  dt_draw_curve_destroy(c);
  return rc;
}

// Bare verbatim direct evaluation (`interpolate_set` + `interpolate_val`,
// no `dt_draw_curve_calc_value` clamp: that clamp is a GUI-picker concern).
// A failed set (n <= 1, non-increasing x, bad type) reads as 0.0, exactly
// like the picker path.
float oracle_curve_eval(unsigned int type, int n, const float *xs, const float *ys, float xval)
{
  if(n <= 0 || n > MAX_ANCHORS) return 0.0f;
  float xc[MAX_ANCHORS], yc[MAX_ANCHORS];
  for(int i = 0; i < n; i++)
  {
    xc[i] = xs[i];
    yc[i] = ys[i];
  }
  float *tangents = interpolate_set(n, xc, yc, type);
  float v = 0.0f;
  if(tangents)
  {
    v = interpolate_val(n, xc, xval, yc, tangents, type);
    free(tangents);
  }
  return v;
}

// Verbatim `dt_rgb_norm`. A NULL matrix runs the NULL-profile leg; otherwise
// the stack profile carries the caller's matrix row, LUTs, unbounded fits,
// size, and nonlinear flag (linear channels arrive as non-NULL LUTs with
// `[0] == -1.0f`, upstream's `_clear_lut_curves` marker).
float oracle_rgb_norm(const float in[4], int norm, const float *matrix9, const float *lut0,
                      const float *lut1, const float *lut2, const float *coeffs9, int lutsize,
                      int nonlinear)
{
  if(!matrix9) return dt_rgb_norm(in, norm, NULL);
  dt_iop_order_iccprofile_info_t profile;
  memset(&profile, 0, sizeof(profile));
  for(int r = 0; r < 3; r++)
    for(int c = 0; c < 4; c++) profile.matrix_in[r][c] = (c < 3) ? matrix9[r * 3 + c] : 0.0f;
  profile.lut_in[0] = (float *)lut0;
  profile.lut_in[1] = (float *)lut1;
  profile.lut_in[2] = (float *)lut2;
  for(int k = 0; k < 3; k++)
    for(int j = 0; j < 3; j++) profile.unbounded_coeffs_in[k][j] = coeffs9[k * 3 + j];
  profile.lutsize = lutsize;
  profile.nonlinearlut = nonlinear;
  return dt_rgb_norm(in, norm, &profile);
}

// Verbatim `dt_ioppr_uncompensate_middle_grey` against a stack output
// profile (transposed matrix, output TRCs + fits): the rgbcurve
// `compensate_middle_grey` leg.
float oracle_uncompensate(float x, const float *matrix_out_t16, const float *lut0,
                          const float *lut1, const float *lut2, const float *coeffs9, int lutsize)
{
  dt_iop_order_iccprofile_info_t profile;
  memset(&profile, 0, sizeof(profile));
  for(int r = 0; r < 4; r++)
    for(int c = 0; c < 4; c++) profile.matrix_out_transposed[r][c] = matrix_out_t16[r * 4 + c];
  profile.lut_out[0] = (float *)lut0;
  profile.lut_out[1] = (float *)lut1;
  profile.lut_out[2] = (float *)lut2;
  for(int k = 0; k < 3; k++)
    for(int j = 0; j < 3; j++) profile.unbounded_coeffs_out[k][j] = coeffs9[k * 3 + j];
  profile.lutsize = lutsize;
  return dt_ioppr_uncompensate_middle_grey(x, &profile);
}
