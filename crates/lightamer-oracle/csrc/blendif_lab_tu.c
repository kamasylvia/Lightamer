// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim parametric-mask (Lab) mask builder plus the direct
// probes the `mask_oracle` gate compares against `lightamer-blend`'s
// `blendif` transcription.
//
// Fragments (byte-for-byte upstream `932be3daa`):
// `dt_develop_blendif_process_parameters` (`src/develop/blend.c:162-217`),
// `_blendif_compute_factor` / `_blendif_lab_l` / `_lab_a` / `_lab_b` /
// `_blendif_lch` / `_blendif_combine_channels` / `dt_develop_blendif_lab_make_mask`
// (`src/develop/blends/blendif_lab.c:60-324`), `clamp_simd`
// (`src/develop/openmp_maths.h:83-87`), and the `_blendif_lch` link
// dependency `dt_Lab_2_LCH` (`src/common/colorspaces_inline_conversions.h:689-702`).
//
// `_blendif_lch` and `dt_Lab_2_LCH` are compiled **only so the TU links**:
// this wave transcribes the L channel, and an edit that activates C or h is
// refused typed on the Rust side (the C side is the linker's problem only).
// They are not probed.
//
// `blendif_lab.c:19-27` carries a file-top `#pragma GCC optimize(... "fast-math" ...)`;
// that block is not extracted (the verbatim build already passes
// `-fno-fast-math -ffp-contract=off`, so both sides compile strict IEEE).
// The `dt_mm_enable_flush_zero()` / `dt_mm_restore_flush_zero()` pair inside
// `make_mask` is a no-op on arm64 (`src/common/darktable.h:1160-1181` sets
// MXCSR only on x86): the no-op stubs below reproduce that arm.
//
// Shared shim additions (`mask_shim.h`) are append-only: `DT_OMP_PRAGMA`,
// `dt_aligned_pixel_t` / `DT_ALIGNED_PIXEL`, and the `piece->colors` field.
#include <float.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "mask_shim.h"

// Type surface in dependency order, the same order `blend_params_tu.c` uses.
#include "blend_version.inc"
#include "blendif_mask_modes.inc"
#include "blend_blendif_channels.inc"
#include "blend_mask_id_type.inc"
#include "blend_operation_type.inc"
#include "blend_params_struct.inc"

// `blendif_lab.c:36-37` (not extracted: above the function ranges).
#define DT_BLENDIF_LAB_CH 4
// Upstream `src/common/math.h:69`; only `_blendif_lch` reads it.
#define M_SQRT2_F 1.41421356237309504880f
// Upstream `src/common/dttypes.h:56`; dropped like the shim's other hints.
#define DT_ALIGNED_ARRAY

// arm64 leg of `src/common/darktable.h:1160-1181`: the flush-zero request and
// its restore are no-ops, so the transcription has nothing to mirror.
static inline int dt_mm_enable_flush_zero(void)
{
  return 0;
}
static inline void dt_mm_restore_flush_zero(const int old)
{
  (void)old;
}

// `dt_iop_image_fill` is compiled once, in `highlights_tu.c`
// (`upstream/highlights_fill.inc`, imagebuf.c:273-313 at the same pin);
// `dt_iop_image_mul_const` once, in `mask_group_tu.c`
// (`mask_image_mul_const.inc`). This TU only declares them.
void dt_iop_image_fill(float *const buf, const float fill_value, const size_t width,
                       const size_t height, const size_t ch);
void dt_iop_image_mul_const(float *buf, const float mul_value, const size_t width,
                            const size_t height, const size_t ch);

#include "blendif_process_parameters.inc"
#include "blendif_clamp_simd.inc"
#include "mask_fast_hypot.inc"
#include "blendif_lab_to_lch.inc"
#include "blendif_lab_factor.inc"
#include "blendif_lab_l.inc"
#include "blendif_lab_a.inc"
#include "blendif_lab_b.inc"
#include "blendif_lab_lch.inc"
#include "blendif_lab_combine_channels.inc"
#include "blendif_lab_make_mask.inc"

// `process_parameters` is upstream-global; the probe fixes the blend
// colorspace at Lab (2), the only one this wave reaches (it selects the A/B
// `offset = 0.5`).
void oracle_blendif_process_parameters(const uint32_t blendif,
                                       const float *parameters_in,
                                       const float *boost,
                                       float *out)
{
  dt_develop_blend_params_t params = {0};
  params.blend_cst = DEVELOP_BLEND_CS_LAB;
  params.blendif = blendif;
  memcpy(params.blendif_parameters, parameters_in,
         sizeof(params.blendif_parameters));
  memcpy(params.blendif_boost_factors, boost, sizeof(params.blendif_boost_factors));
  dt_develop_blendif_process_parameters(out, &params);
}

// `_blendif_compute_factor` is `static inline`: this wrapper only forwards.
float oracle_blendif_lab_factor(const float value, const unsigned int invert_mask,
                                const float *parameters)
{
  return _blendif_compute_factor(value, invert_mask, parameters);
}

// `make_mask` with `roi_in == roi_out` (the model's identity region:
// `xoffs = yoffs = 0`, `iwidth = owidth`), which is what the pipeline hands
// the rasterizer. `mask_io` is the caller's prefilled plane, in and out.
void oracle_blendif_lab_make_mask(const uint32_t blendif,
                                  const float *parameters_in,
                                  const float *boost,
                                  const uint32_t mask_mode,
                                  const uint32_t mask_combine,
                                  const float opacity,
                                  const float *guide_in,
                                  const float *guide_out,
                                  const int width,
                                  const int height,
                                  float *mask_io)
{
  dt_develop_blend_params_t params = {0};
  params.blend_cst = DEVELOP_BLEND_CS_LAB;
  params.blendif = blendif;
  params.mask_mode = mask_mode;
  params.mask_combine = mask_combine;
  params.opacity = opacity;
  memcpy(params.blendif_parameters, parameters_in,
         sizeof(params.blendif_parameters));
  memcpy(params.blendif_boost_factors, boost, sizeof(params.blendif_boost_factors));

  dt_dev_pixelpipe_iop_t piece = {0};
  piece.colors = DT_BLENDIF_LAB_CH;

  dt_iop_roi_t roi = {0, 0, width, height, 1.0f};
  dt_develop_blendif_lab_make_mask(&piece, &params, guide_in, guide_out, &roi, &roi,
                                   mask_io);
}
