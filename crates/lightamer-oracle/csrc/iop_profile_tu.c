// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim iop_profile.c profile-info machinery colorin's commit
// calls. Upstream dropped the GCC optimize pragma at the 0217b5f1d5 pin, so
// the oracle's own -ffp-contract=off / -fno-fast-math apply here as well.
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include <lcms2.h>

#include "highlights_simd.inc"
#include "temperature_colormatrix.inc"
#include "padded_matrix.inc"
#include "vector_ops.inc"
#include "copy_pixel.inc"
#include "estimate_exp.inc"
#include "highlights_alloc.inc"
#include "pipe_type_enum.inc"
#include "pipe_final_pred.inc"
#include "colorspaces_apply.inc"
#include "mixf.inc"
#include "highlights_thread.inc"
#include "iopprofile_inline.inc"

#include "iopprofile_statics.inc"
#include "iopprofile_unbounded.inc"
#include "iopprofile_init.inc"
#include "iopprofile_list.inc"
#include "iopprofile_workpipe.inc"

// CPU RGB <-> Lab conversion (`dt_ioppr_transform_image_colorspace`): the
// matrix fast path and the lcms2 fallback, plus the name/id helpers its log
// gates call.
#include "iopprofile_hdr.inc"
#include "iopprofile_lcms2rgb.inc"
#include "iopprofile_lcms2.inc"
#include "iopprofile_matrix.inc"
#include "iopprofile_matrixdispatch.inc"
#include "iopprofile_transform.inc"
#include "iop_instance_id.inc"
#include "iop_colorspace_name.inc"
