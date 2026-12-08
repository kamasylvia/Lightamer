// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim uniform-normal row functions from
// `src/develop/blends/blendif_rgb_hsl.c` (display RGB) and
// `src/develop/blends/blendif_lab.c` (Lab), plus the Lab scale pair, with
// direct-entry probes the `blend_oracle` gate compares against the Rust
// blend. Upstream's per-file `_blend_row_func` typedefs and `_BLEND_FUNC`
// macros are not extracted (the two files spell them differently: five
// parameters for RGB, seven for Lab); the TU carries them as glue with the
// upstream values cited below, and the two row functions are macro-renamed
// to keep both in one TU. The scale pair and the unbounded rows use no other
// upstream helpers (`_CLAMP`, `CLIP`, blendif parameter blocks stay out).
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

#define _BLEND_FUNC _BLEND_FUNC_RGB
#define _blend_normal_unbounded blend_rgb_normal_row
#include "blend_rgb_normal_unbounded.inc"
#undef _blend_normal_unbounded
#undef _BLEND_FUNC

#define _BLEND_FUNC _BLEND_FUNC_LAB
#include "blend_lab_scale.inc"
#define _blend_normal_unbounded blend_lab_normal_row
#include "blend_lab_normal_unbounded.inc"
#undef _blend_normal_unbounded
#undef _BLEND_FUNC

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

void oracle_blend_lab_normal(const float *a,
                             const float *b,
                             float *out,
                             const float *mask,
                             const size_t stride,
                             const float *min,
                             const float *max)
{
  blend_lab_normal_row(a, b, out, mask, stride, min, max);
}
