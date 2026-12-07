// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: declarations of the `curve_tools.c` externals, written by hand.
// The definitions live verbatim in `curves_tu.c` (one translation unit);
// any other TU needing the curve evaluator (B11-1 `rgbcurve_tu.c`, later
// `tonecurve`) includes the type header plus this file instead of the
// verbatim bodies. `curves_tu.c` includes this file AFTER the verbatim
// definitions, so a mismatched prototype is a compile error at the
// definition site. Signatures mirror upstream `src/common/curve_tools.c`
// at the pinned rev (`*_tu.c` provenance in `upstream/MANIFEST.md`).
//
// Prerequisite: include `curve_tools_header.inc` (CurveData/CurveSample)
// and <stdint.h> first. This header does NOT include them: the header
// fragment has no include guard, so a second inclusion in one TU would
// redefine the structs.
#pragma once

float *d3_np_fs(int n, float a[], float b[]);

float *spline_cubic_set(int n, float t[], float y[]);
float spline_cubic_val(int n, float t[], float tval, float y[], float ypp[]);

float *catmull_rom_set(int n, float x[], float y[]);
float catmull_rom_val(int n, float x[], float xval, float y[], float tangents[]);

float *monotone_hermite_set(int n, float x[], float y[]);

float *interpolate_set(int n, float x[], float y[], unsigned int type);
float interpolate_val(int n, float x[], float xval, float y[], float tangents[],
                      unsigned int type);

int CurveDataSample(CurveData *curve, CurveSample *sample);

extern float (*spline_val[])(int, float[], float, float[], float[]);
extern float *(*spline_set[])(int, float[], float[]);
