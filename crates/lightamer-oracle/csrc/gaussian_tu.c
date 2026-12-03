// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim gaussian fragments in
// dependency order (the static coefficient ladder first, then init, the two
// blur bodies, and free). The scratch allocator links from the highlights
// TU (`dt_alloc_aligned` there); the inline wrapper arrives via
// `alloc_align_float.inc`, like the demosaic TU.
#include "dt_shim.h"

#include "gaussian_types.inc"
#include "highlights_simd.inc"
#include "gaussian_clampf.inc"
#include "copy_pixel.inc"
#include "alloc_align_float.inc"

#include "gaussian_params.inc"
#include "gaussian_init.inc"
#include "gaussian_blur.inc"
#include "gaussian_blur4c.inc"
#include "gaussian_free.inc"
