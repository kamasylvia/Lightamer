// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim `dt_develop_blend_params_t` (v15) and
// `dt_masks_point_parametric_t` (a group member's 340-byte point), with
// compile-time size/offset pins and layout probes the XMP writer's
// `BlendParams::encode_le` / `ParametricMask::encode_le` mirror byte for
// byte.
//
// The six fragments arrive in dependency order: the blend version line,
// the blendif channel enum (carries DEVELOP_BLENDIF_SIZE), the two scalar
// typedefs, then the two structs. `gboolean` is the shim's `typedef int
// gboolean` (glib's width, pinned below); `uint32_t`/`int32_t` come from
// <stdint.h>. No blend math lives here: uniform blending is probed from
// blend_tu.c.
#include "dt_shim.h"

#include <stddef.h>
#include <stdint.h>

#include "blend_version.inc"
#include "blend_mask_id_type.inc"
#include "blend_operation_type.inc"
#include "blend_blendif_channels.inc"
#include "blend_params_struct.inc"
#include "blend_parametric_point.inc"

// The XMP writer's 420-byte blob: hand count 68 + 256 + 64 + 20 + 12,
// no padding (all members 4-byte aligned, LP64 clang).
_Static_assert(DEVELOP_BLEND_VERSION == 15, "blend params version drift");
_Static_assert(sizeof(gboolean) == 4, "gboolean width drift");
_Static_assert(sizeof(dt_develop_blend_params_t) == 420, "blend params size drift");
_Static_assert(offsetof(dt_develop_blend_params_t, mask_mode) == 0, "mask_mode offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blend_cst) == 4, "blend_cst offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blend_mode) == 8, "blend_mode offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blend_parameter) == 12,
              "blend_parameter offset");
_Static_assert(offsetof(dt_develop_blend_params_t, opacity) == 16, "opacity offset");
_Static_assert(offsetof(dt_develop_blend_params_t, mask_combine) == 20, "mask_combine offset");
_Static_assert(offsetof(dt_develop_blend_params_t, mask_id) == 24, "mask_id offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blendif) == 28, "blendif offset");
_Static_assert(offsetof(dt_develop_blend_params_t, feathering_radius) == 32,
              "feathering_radius offset");
_Static_assert(offsetof(dt_develop_blend_params_t, feathering_guide) == 36,
              "feathering_guide offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blur_radius) == 40, "blur_radius offset");
_Static_assert(offsetof(dt_develop_blend_params_t, contrast) == 44, "contrast offset");
_Static_assert(offsetof(dt_develop_blend_params_t, brightness) == 48, "brightness offset");
_Static_assert(offsetof(dt_develop_blend_params_t, details) == 52, "details offset");
_Static_assert(offsetof(dt_develop_blend_params_t, feather_version) == 56,
              "feather_version offset");
_Static_assert(offsetof(dt_develop_blend_params_t, mask_lock) == 60, "mask_lock offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blend_mask_id) == 64,
              "blend_mask_id offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blendif_parameters) == 68,
              "blendif_parameters offset");
_Static_assert(offsetof(dt_develop_blend_params_t, blendif_boost_factors) == 324,
              "blendif_boost_factors offset");
_Static_assert(offsetof(dt_develop_blend_params_t, raster_mask_source) == 388,
              "raster_mask_source offset");
_Static_assert(offsetof(dt_develop_blend_params_t, raster_mask_instance) == 408,
              "raster_mask_instance offset");
_Static_assert(offsetof(dt_develop_blend_params_t, raster_mask_id) == 412,
              "raster_mask_id offset");
_Static_assert(offsetof(dt_develop_blend_params_t, raster_mask_invert) == 416,
              "raster_mask_invert offset");

// Size of the verbatim blob the XMP writer mirrors.
size_t oracle_blend_params_size(void)
{
  return sizeof(dt_develop_blend_params_t);
}

// Verbatim layout for the Rust mirror: slot 0 is the size, then the 23
// field offsets in struct order (mask_mode .. raster_mask_invert).
// The caller provides 24 slots.
void oracle_blend_params_layout(size_t *out)
{
  out[0] = sizeof(dt_develop_blend_params_t);
  out[1] = offsetof(dt_develop_blend_params_t, mask_mode);
  out[2] = offsetof(dt_develop_blend_params_t, blend_cst);
  out[3] = offsetof(dt_develop_blend_params_t, blend_mode);
  out[4] = offsetof(dt_develop_blend_params_t, blend_parameter);
  out[5] = offsetof(dt_develop_blend_params_t, opacity);
  out[6] = offsetof(dt_develop_blend_params_t, mask_combine);
  out[7] = offsetof(dt_develop_blend_params_t, mask_id);
  out[8] = offsetof(dt_develop_blend_params_t, blendif);
  out[9] = offsetof(dt_develop_blend_params_t, feathering_radius);
  out[10] = offsetof(dt_develop_blend_params_t, feathering_guide);
  out[11] = offsetof(dt_develop_blend_params_t, blur_radius);
  out[12] = offsetof(dt_develop_blend_params_t, contrast);
  out[13] = offsetof(dt_develop_blend_params_t, brightness);
  out[14] = offsetof(dt_develop_blend_params_t, details);
  out[15] = offsetof(dt_develop_blend_params_t, feather_version);
  out[16] = offsetof(dt_develop_blend_params_t, mask_lock);
  out[17] = offsetof(dt_develop_blend_params_t, blend_mask_id);
  out[18] = offsetof(dt_develop_blend_params_t, blendif_parameters);
  out[19] = offsetof(dt_develop_blend_params_t, blendif_boost_factors);
  out[20] = offsetof(dt_develop_blend_params_t, raster_mask_source);
  out[21] = offsetof(dt_develop_blend_params_t, raster_mask_instance);
  out[22] = offsetof(dt_develop_blend_params_t, raster_mask_id);
  out[23] = offsetof(dt_develop_blend_params_t, raster_mask_invert);
}

// The parametric member's point struct (`blend.h:241-254`): the XMP
// writer's member row mirrors 340 bytes, one point per form.
_Static_assert(sizeof(dt_masks_point_parametric_t) == 340,
               "parametric point size drift");
_Static_assert(offsetof(dt_masks_point_parametric_t, blendif) == 0, "parametric blendif offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, blendif_parameters) == 4,
               "parametric blendif_parameters offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, blendif_boost_factors) == 260,
               "parametric blendif_boost_factors offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, colorspace) == 324,
               "parametric colorspace offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, channel) == 328,
               "parametric channel offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, in_out) == 332,
               "parametric in_out offset");
_Static_assert(offsetof(dt_masks_point_parametric_t, disabled) == 336,
               "parametric disabled offset");

// Size of the verbatim point struct the XMP member row mirrors.
size_t oracle_parametric_point_size(void)
{
  return sizeof(dt_masks_point_parametric_t);
}

// Verbatim layout for the Rust mirror: slot 0 is the size, then the seven
// field offsets in struct order (blendif .. disabled). The caller provides
// 8 slots.
void oracle_parametric_point_layout(size_t *out)
{
  out[0] = sizeof(dt_masks_point_parametric_t);
  out[1] = offsetof(dt_masks_point_parametric_t, blendif);
  out[2] = offsetof(dt_masks_point_parametric_t, blendif_parameters);
  out[3] = offsetof(dt_masks_point_parametric_t, blendif_boost_factors);
  out[4] = offsetof(dt_masks_point_parametric_t, colorspace);
  out[5] = offsetof(dt_masks_point_parametric_t, channel);
  out[6] = offsetof(dt_masks_point_parametric_t, in_out);
  out[7] = offsetof(dt_masks_point_parametric_t, disabled);
}
