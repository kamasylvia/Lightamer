// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim colorin fragments in dependency
// order. Upstream callback names collide across modules (every iop defines
// `process`), so the common names are macro-renamed before the includes;
// the .inc bytes stay untouched. OpenCL (`process_cl`, `_bake_clut`) and the
// GUI/legacy-params blocks are not extracted (see README).
#include "dt_shim.h"

#include <stdio.h>
#include <stdlib.h>

#include <lcms2.h>

// The profile machinery lives in its own TUs (colorspaces_tu.c,
// iopprofile_tu.c): this file only needs the inline conversions.
#define init_pipe colorin_init_pipe
#define cleanup_pipe colorin_cleanup_pipe
#define commit_params colorin_commit_params
#define process colorin_process
#define default_colorspace colorin_default_colorspace
#define input_colorspace colorin_input_colorspace
#define output_colorspace colorin_output_colorspace
#define default_group colorin_default_group
#define flags colorin_flags

#include "highlights_simd.inc"
#include "temperature_d65.inc"
#include "temperature_colormatrix.inc"
#include "padded_matrix.inc"
#include "vector_ops.inc"
#include "copy_pixel.inc"
#include "strlcpy_fixed.inc"
#include "estimate_exp.inc"
#include "processed_max.inc"
#include "wb_correction.inc"
#include "wb_late.inc"
#include "pipe_type_enum.inc"
#include "pipe_final_pred.inc"
#include "highlights_alloc.inc"
#include "highlights_thread.inc"
#include "colorspaces_apply.inc"
#include "colorspaces_prophoto.inc"
#include "colorspaces_hsv.inc"
#include "colorspaces_labprofile.inc"
#include "mixf.inc"
#include "iopprofile_inline.inc"

#include "colorin_types.inc"
#include "colorin_data.inc"
#include "colorin_desc.inc"
#include "colorin_hsm.inc"
#include "colorin_commit_hsm.inc"
#include "colorin_tonecurve.inc"
#include "sum3f.inc"
#include "colorin_process.inc"
#include "colorin_pipe.inc"
