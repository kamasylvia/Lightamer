// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: direct entries for the raster gaussian and bilinear gates. The blur
// entries call the extern `dt_gaussian_*` bodies from the gaussian TU; the
// coefficient entry needs the static `_compute_gauss_params`, so this TU
// includes `gaussian_params.inc` for its own `static` copy (internal
// linkage, no clash with the verbatim TU). Same for the `static inline`
// `interpolate_bilinear`: each TU holds its own copy by design.
#include "dt_shim.h"

#include "gaussian_types.inc"
#include "gaussian_params.inc"
#include "highlights_bilinear.inc"

void oracle_gaussian_params(float sigma, int order, float *out8)
{
  float a0, a1, a2, a3, b1, b2, coefp, coefn;
  _compute_gauss_params(sigma, (dt_gaussian_order_t)order, &a0, &a1, &a2, &a3, &b1, &b2,
                        &coefp, &coefn);
  out8[0] = a0;
  out8[1] = a1;
  out8[2] = a2;
  out8[3] = a3;
  out8[4] = b1;
  out8[5] = b2;
  out8[6] = coefp;
  out8[7] = coefn;
}

int oracle_gaussian_blur(int width, int height, int channels, const float *max, const float *min,
                         float sigma, int order, const float *in, float *out)
{
  dt_gaussian_t *g =
      dt_gaussian_init(width, height, channels, max, min, sigma, (dt_gaussian_order_t)order);
  if(!g) return 1;
  dt_gaussian_blur(g, in, out);
  dt_gaussian_free(g);
  return 0;
}

int oracle_gaussian_blur_4c(int width, int height, int channels, const float *max, const float *min,
                            float sigma, int order, const float *in, float *out)
{
  dt_gaussian_t *g =
      dt_gaussian_init(width, height, channels, max, min, sigma, (dt_gaussian_order_t)order);
  if(!g) return 1;
  dt_gaussian_blur_4c(g, in, out);
  dt_gaussian_free(g);
  return 0;
}

void oracle_interpolate_bilinear(const float *in, int w_in, int h_in, float *out, int w_out,
                                 int h_out, int ch)
{
  interpolate_bilinear(in, (size_t)w_in, (size_t)h_in, out, (size_t)w_out, (size_t)h_out,
                       (size_t)ch);
}
