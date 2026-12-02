// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim iop_profile.c profile-info machinery colorin's commit
// calls. Upstream compiles this file with a GCC optimize pragma that enables
// fp-contract=fast; the pragma travels with the first fragment (the oracle's
// own -ffp-contract=off does not override it).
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
#include "iopprofile_inline.inc"

#include "iopprofile_statics.inc"
#include "iopprofile_unbounded.inc"
#include "iopprofile_init.inc"
#include "iopprofile_list.inc"
#include "iopprofile_workpipe.inc"
