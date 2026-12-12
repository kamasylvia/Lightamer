// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim row functions of both blend spaces from
// `src/develop/blends/blendif_rgb_hsl.c` (display RGB) and
// `src/develop/blends/blendif_lab.c` (Lab), plus the Lab scale pair and the
// three helpers they call (`clamp_simd`, `_CLAMP`, `max3f`), with
// direct-entry probes the `blend_oracle` gate compares against the Rust
// blend. Upstream's per-file `_blend_row_func` typedefs and `_BLEND_FUNC`
// macros are not extracted (the two files spell them differently: five
// parameters for RGB, seven for Lab); the TU carries them as glue with the
// upstream values cited below, and every row function is macro-renamed to
// keep all of them in one TU.
// File-top `#pragma GCC optimize` legs (`blendif_*.c:19-26`) are not
// extracted: the verbatim build already passes `-fno-fast-math`, so both
// sides compile strict IEEE.
#include "dt_shim.h"

#include <math.h>
#include <stddef.h>
#include <stdint.h>

// Value vocabulary, upstream `src/develop/blends/blendif_rgb_hsl.c:36-37`
// and `src/develop/blends/blendif_lab.c:36-37`: four channels per pixel,
// three of them blended.
#define DT_BLENDIF_RGB_CH 4
#define DT_BLENDIF_RGB_BCH 3
#define DT_BLENDIF_LAB_CH 4
#define DT_BLENDIF_LAB_BCH 3

// `for_each_channel` without the OpenMP leg (`src/common/dttypes.h:103-104`):
// this TU compiles without `-fopenmp`, so the plain `for` is the active leg.
#define for_each_channel(_var, ...) \
  for(size_t _var = 0; _var < 4; _var++)
// Row-function ABI, upstream `src/develop/blend.h:1180`:
// `_BLEND_FUNC_PROTO(align, uni)` is the SIMD pragma plus `static void`; the
// shim's `DT_OMP_DECLARE_SIMD` is already the no-op leg, so this glue has
// the same shape with the two per-file argument lists spelled out.
#define _BLEND_FUNC_PROTO(align, uni) DT_OMP_DECLARE_SIMD(aligned align uniform uni) static void
#define _BLEND_FUNC_RGB _BLEND_FUNC_PROTO((a, b, out: 16), (stride))
#define _BLEND_FUNC_LAB _BLEND_FUNC_PROTO((a, b, out, min, max: 16), (stride, min, max))

// Upstream helpers the row functions call: `clamp_simd`
// (`src/develop/openmp_maths.h:83-87`, the RGB clamp), `_CLAMP`
// (`src/develop/blends/blendif_lab.c:48-52`, the Lab clamp) and `max3f`
// (`src/common/dttypes.h:261-264`, Lab difference2's reducer). All three
// are `static inline`, so each TU that needs them compiles its own copy.
#include "blendif_clamp_simd.inc"
#include "blendif_lab_clamp.inc"
#include "blend_max3f.inc"

// Verbatim `dt_develop_blend_mode_t` (`src/develop/blend.h:50-97`): the
// `oracle_blend_mode_codes` probe reports these enumerators, so the mode
// code table is never hand-copied.
#include "blend_mode_enum.inc"

#define _BLEND_FUNC _BLEND_FUNC_RGB
#define _blend_normal_unbounded blend_rgb_normal_row
#include "blend_rgb_normal_unbounded.inc"
#undef _blend_normal_unbounded
#define _blend_normal_bounded blend_rgb_normal_bounded_row
#include "blend_rgb_normal_bounded.inc"
#undef _blend_normal_bounded
#define _blend_lighten blend_rgb_lighten_row
#include "blend_rgb_lighten.inc"
#undef _blend_lighten
#define _blend_darken blend_rgb_darken_row
#include "blend_rgb_darken.inc"
#undef _blend_darken
#define _blend_multiply blend_rgb_multiply_row
#include "blend_rgb_multiply.inc"
#undef _blend_multiply
#define _blend_average blend_rgb_average_row
#include "blend_rgb_average.inc"
#undef _blend_average
#define _blend_add blend_rgb_add_row
#include "blend_rgb_add.inc"
#undef _blend_add
#define _blend_subtract blend_rgb_subtract_row
#include "blend_rgb_subtract.inc"
#undef _blend_subtract
#define _blend_difference blend_rgb_difference_row
#include "blend_rgb_difference.inc"
#undef _blend_difference
#define _blend_screen blend_rgb_screen_row
#include "blend_rgb_screen.inc"
#undef _blend_screen
#define _blend_overlay blend_rgb_overlay_row
#include "blend_rgb_overlay.inc"
#undef _blend_overlay
#define _blend_softlight blend_rgb_softlight_row
#include "blend_rgb_softlight.inc"
#undef _blend_softlight
#undef _BLEND_FUNC

#define _BLEND_FUNC _BLEND_FUNC_LAB
#include "blend_lab_scale.inc"
#define _blend_normal_unbounded blend_lab_normal_row
#include "blend_lab_normal_unbounded.inc"
#undef _blend_normal_unbounded
#define _blend_normal_bounded blend_lab_normal_bounded_row
#include "blend_lab_normal_bounded.inc"
#undef _blend_normal_bounded
#define _blend_lighten blend_lab_lighten_row
#include "blend_lab_lighten.inc"
#undef _blend_lighten
#define _blend_darken blend_lab_darken_row
#include "blend_lab_darken.inc"
#undef _blend_darken
#define _blend_multiply blend_lab_multiply_row
#include "blend_lab_multiply.inc"
#undef _blend_multiply
#define _blend_average blend_lab_average_row
#include "blend_lab_average.inc"
#undef _blend_average
#define _blend_add blend_lab_add_row
#include "blend_lab_add.inc"
#undef _blend_add
#define _blend_subtract blend_lab_subtract_row
#include "blend_lab_subtract.inc"
#undef _blend_subtract
#define _blend_difference2 blend_lab_difference2_row
#include "blend_lab_difference2.inc"
#undef _blend_difference2
#define _blend_screen blend_lab_screen_row
#include "blend_lab_screen.inc"
#undef _blend_screen
#define _blend_overlay blend_lab_overlay_row
#include "blend_lab_overlay.inc"
#undef _blend_overlay
#define _blend_softlight blend_lab_softlight_row
#include "blend_lab_softlight.inc"
#undef _blend_softlight
#undef _BLEND_FUNC

// The Lab entry runs its rows with these fixed bounds
// (`blendif_lab.c:1481-1482`, "minimum and maximum values after scaling");
// the doors below pass them the way `dt_develop_blendif_lab_blend` does.
#define ORACLE_BLEND_LAB_MIN { 0.0f, -1.0f, -1.0f, 0.0f }
#define ORACLE_BLEND_LAB_MAX { 1.0f, 1.0f, 1.0f, 1.0f }

// Non-static doors to the static row functions above: the Rust probes link
// against these, so the probes observe the verbatim bytes with no wrapper
// math of their own.
void oracle_blend_rgb_normal(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  blend_rgb_normal_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_bounded(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  blend_rgb_normal_bounded_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_lighten(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  blend_rgb_lighten_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_darken(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  blend_rgb_darken_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_multiply(const float *a,
                               const float *b,
                               float *out,
                               const float *mask,
                               const size_t stride)
{
  blend_rgb_multiply_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_average(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  blend_rgb_average_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_add(const float *a,
                          const float *b,
                          float *out,
                          const float *mask,
                          const size_t stride)
{
  blend_rgb_add_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_subtract(const float *a,
                               const float *b,
                               float *out,
                               const float *mask,
                               const size_t stride)
{
  blend_rgb_subtract_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_difference(const float *a,
                                 const float *b,
                                 float *out,
                                 const float *mask,
                                 const size_t stride)
{
  blend_rgb_difference_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_screen(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  blend_rgb_screen_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_overlay(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  blend_rgb_overlay_row(a, b, out, mask, stride);
}

void oracle_blend_rgb_softlight(const float *a,
                                const float *b,
                                float *out,
                                const float *mask,
                                const size_t stride)
{
  blend_rgb_softlight_row(a, b, out, mask, stride);
}

void oracle_blend_lab_normal(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_normal_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_bounded(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_normal_bounded_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_lighten(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_lighten_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_darken(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_darken_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_multiply(const float *a,
                               const float *b,
                               float *out,
                               const float *mask,
                               const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_multiply_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_average(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_average_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_add(const float *a,
                          const float *b,
                          float *out,
                          const float *mask,
                          const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_add_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_subtract(const float *a,
                               const float *b,
                               float *out,
                               const float *mask,
                               const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_subtract_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_difference2(const float *a,
                                  const float *b,
                                  float *out,
                                  const float *mask,
                                  const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_difference2_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_screen(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_screen_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_overlay(const float *a,
                              const float *b,
                              float *out,
                              const float *mask,
                              const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_overlay_row(a, b, out, mask, stride, min, max);
}

void oracle_blend_lab_softlight(const float *a,
                                const float *b,
                                float *out,
                                const float *mask,
                                const size_t stride)
{
  const dt_aligned_pixel_t min = ORACLE_BLEND_LAB_MIN;
  const dt_aligned_pixel_t max = ORACLE_BLEND_LAB_MAX;
  blend_lab_softlight_row(a, b, out, mask, stride, min, max);
}

// `max3f` (`src/common/dttypes.h:261-264`) is `static inline`; this door
// lets the Rust side pin its NaN/ordering behaviour against the verbatim
// bytes.
float oracle_blend_max3f(const float *array)
{
  return max3f(array);
}

// The twelve mode codes this wave ships, in the fixed order of the GUI
// mode table (`src/develop/blend_gui.c:59-145`) filtered to these twelve:
// normal2, average, difference2, bounded, lighten, darken, screen,
// multiply, add, subtract, overlay, softlight. The values are the verbatim
// enumerators from `blend_mode_enum.inc`, never hand-copied.
void oracle_blend_mode_codes(uint32_t *out)
{
  out[0] = (uint32_t)DEVELOP_BLEND_NORMAL2;
  out[1] = (uint32_t)DEVELOP_BLEND_AVERAGE;
  out[2] = (uint32_t)DEVELOP_BLEND_DIFFERENCE2;
  out[3] = (uint32_t)DEVELOP_BLEND_BOUNDED;
  out[4] = (uint32_t)DEVELOP_BLEND_LIGHTEN;
  out[5] = (uint32_t)DEVELOP_BLEND_DARKEN;
  out[6] = (uint32_t)DEVELOP_BLEND_SCREEN;
  out[7] = (uint32_t)DEVELOP_BLEND_MULTIPLY;
  out[8] = (uint32_t)DEVELOP_BLEND_ADD;
  out[9] = (uint32_t)DEVELOP_BLEND_SUBTRACT;
  out[10] = (uint32_t)DEVELOP_BLEND_OVERLAY;
  out[11] = (uint32_t)DEVELOP_BLEND_SOFTLIGHT;
}
