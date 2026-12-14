// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim colorspaces.c profile machinery colorin's commit calls,
// in dependency order. The measured-matrix tables are not shipped (empty
// arrays below, README behavior table): for a camera absent from upstream's
// tables the lookup returns NULL exactly like upstream, which is the case for
// every sample this oracle runs.
#include "dt_shim.h"

#include <float.h>
#include <stdio.h>
#include <stdlib.h>

#include <lcms2.h>

#include "temperature_d65.inc"
#include "highlights_simd.inc"
#include "temperature_colormatrix.inc"
#include "padded_matrix.inc"
#include "vector_ops.inc"
#include "mat3inverse.inc"
#include "colorspaces_apply.inc"
#include "sum3f.inc"
#include "colorspaces_xy.inc"
#include "colorspaces_prophoto.inc"
#include "colorspaces_hsv.inc"
#include "colorspaces_labprofile.inc"

// src/common/colormatrices.c: the table type (empty tables; `_cnt` 0 keeps
// every lookup loop from reading the NULL rows).
typedef struct
{
  const char *makermodel;
  int rXYZ[3], gXYZ[3], bXYZ[3], white[3];
} dt_profiled_colormatrix_t;
static dt_profiled_colormatrix_t dt_profiled_colormatrices[1];
static const int dt_profiled_colormatrix_cnt = 0;
static dt_profiled_colormatrix_t dt_vendor_colormatrices[1];
static const int dt_vendor_colormatrix_cnt = 0;
static dt_profiled_colormatrix_t dt_alternate_colormatrices[1];
static const int dt_alternate_colormatrix_cnt = 0;

#include "colorspaces_const.inc"
#include "colorspaces_matrix.inc"
#include "colorspaces_create.inc"
#include "colorspaces_hdr.inc"
#include "colorspaces_stdprofiles.inc"
#include "colorspaces_dtprofiles.inc"
#include "colorspaces_xyzlin.inc"
#include "colorspaces_xyzmatrix.inc"
#include "colorspaces_profiles_io.inc"
#include "colorspaces_equal.inc"
#include "colorspaces_registry.inc"
#include "colorspaces_primaries.inc"

// Glue for the registry builder: reaches the file-static creators above.
cmsHPROFILE oracle_colorspaces_create_builtin(const int type)
{
  switch(type)
  {
    case DT_COLORSPACE_SRGB:
      return dt_colorspaces_create_srgb_profile();
    case DT_COLORSPACE_ADOBERGB:
      return dt_colorspaces_create_adobergb_profile();
    case DT_COLORSPACE_LIN_REC709:
      return dt_colorspaces_create_linear_rec709_rgb_profile();
    case DT_COLORSPACE_LIN_REC2020:
      return _colorspaces_create_linear_rec2020_rgb_profile();
    case DT_COLORSPACE_REC709:
      return _colorspaces_create_gamma_rec709_rgb_profile();
    case DT_COLORSPACE_PROPHOTO_RGB:
      return _colorspaces_create_linear_prophoto_rgb_profile();
    case DT_COLORSPACE_DISPLAY_P3:
      return _colorspaces_create_display_p3_rgb_profile();
    case DT_COLORSPACE_XYZ:
      return _colorspaces_create_xyz_profile();
    case DT_COLORSPACE_LAB:
      return _colorspaces_create_lab_profile();
    default:
      return NULL;
  }
}
