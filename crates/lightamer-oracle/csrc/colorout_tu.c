// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim colorout fragments in dependency
// order. Upstream callback names collide across modules (every iop defines
// `flags`/`default_colorspace`), so the common names are macro-renamed to
// colorout_* before the verbatim includes; the .inc bytes stay untouched.
// OpenCL (`process_cl`, `_bake_clut`), the GUI and the export-profile
// request/publication blocks are not extracted: the commit below pins the
// normal export arm (no proof, no gamut check, no HDR), which is what the
// oracle compares.
#include "dt_shim.h"

#include <lcms2.h>
#include <stdio.h>
#include <stdlib.h>

#include "highlights_simd.inc"
#include "temperature_d65.inc"
#include "temperature_colormatrix.inc"
#include "padded_matrix.inc"
#include "vector_ops.inc"
#include "copy_pixel.inc"
#include "estimate_exp.inc"
#include "pipe_type_enum.inc"
#include "pipe_final_pred.inc"
#include "highlights_thread.inc"
#include "colorspaces_apply.inc"
#include "colorspaces_lablinear.inc"
#include "colorspaces_prophoto.inc"
#include "colorspaces_labprofile.inc"
#include "mixf.inc"
#include "iopprofile_inline.inc"

#include "colorout_defs.inc"
#include "colorout_data.inc"
#include "colorout_types.inc"

#define default_group colorout_default_group
#define flags colorout_flags
#define default_colorspace colorout_default_colorspace
#define input_colorspace colorout_input_colorspace
#define output_colorspace colorout_output_colorspace
#include "colorout_desc.inc"
#undef default_group
#undef flags
#undef default_colorspace
#undef input_colorspace
#undef output_colorspace

#include "colorout_lerp.inc"
#include "colorout_process.inc"
#include "colorout_tooutput.inc"
#include "colorout_build.inc"

// --- glue commit (test entry) ---------------------------------------------
// Upstream `_build_transforms()` mixed the export request, the display
// window, soft proofing and the gamut check. The oracle pins the export
// arm: request type/filename/intent in, the same profile lookup, matrix
// fast path / lcms2 fallback, sRGB substitution on a missing or unsupported
// profile, and the unbounded fits. Returns 0 when process() has an arm.
int oracle_colorout_commit(void *data, int type, const char *filename, int intent)
{
  dt_iop_colorout_data_t *d = (dt_iop_colorout_data_t *)data;
  const dt_colorspaces_color_profile_type_t req_type = (dt_colorspaces_color_profile_type_t)type;
  d->type = req_type;
  d->hdr_transfer = DT_HDR_NONE;
  d->mode = DT_PROFILE_NORMAL;
  d->clip = FALSE;
  dt_mark_colormatrix_invalid(&d->cmatrix[0][0]);
  d->lut[0][0] = d->lut[1][0] = d->lut[2][0] = -1.0f;
  if(req_type == DT_COLORSPACE_NONE || req_type == DT_COLORSPACE_LAB) return 0;

  const cmsHPROFILE Lab =
    dt_colorspaces_get_profile(DT_COLORSPACE_LAB, "", DT_PROFILE_DIRECTION_ANY)->profile;
  cmsUInt32Number output_format = TYPE_RGBA_FLT;
  const dt_colorspaces_color_profile_t *out_profile =
    dt_colorspaces_get_profile(req_type, filename, DT_PROFILE_DIRECTION_OUT);
  cmsHPROFILE output = out_profile ? out_profile->profile : NULL;
  if(output && req_type == DT_COLORSPACE_XYZ) output_format = TYPE_XYZA_FLT;
  if(!output)
    output = dt_colorspaces_get_profile(DT_COLORSPACE_SRGB, "", DT_PROFILE_DIRECTION_OUT)->profile;

  if(!_matrix_path(d, output, FALSE, (dt_iop_color_intent_t)intent, FALSE, FALSE))
    _create_transforms(d, Lab, output, output_format, NULL, (dt_iop_color_intent_t)intent,
                       FALSE, FALSE);

  if(!d->xform && !dt_is_valid_colormatrix(d->cmatrix[0][0]))
  {
    output = dt_colorspaces_get_profile(DT_COLORSPACE_SRGB, "",
                                        DT_PROFILE_DIRECTION_OUT)->profile;
    if(!_matrix_path(d, output, FALSE, (dt_iop_color_intent_t)intent, FALSE, FALSE))
      _create_transforms(d, Lab, output, output_format, NULL, (dt_iop_color_intent_t)intent,
                         FALSE, FALSE);
  }

  // verbatim from `_build_transforms()` (`colorout.c:1302-1320`)
#include "colorout_unbounded.inc"

  return (d->xform || dt_is_valid_colormatrix(d->cmatrix[0][0])) ? 0 : 1;
}

// Upstream `process()` minus the mask/gamut display arms: the normal export
// path is `_to_output()` (verbatim), and the leave-out arm copies the input
// because the oracle never disables a stage.
void colorout_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                      const void *const ivoid, void *const ovoid,
                      const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  (void)self;
  const dt_iop_colorout_data_t *const d = piece->data;
  if(piece->colors != 4) return;
  if(roi_in->width != roi_out->width || roi_in->height != roi_out->height) return;
  const size_t npixels = (size_t)roi_out->width * (size_t)roi_out->height;
  if(d->type == DT_COLORSPACE_NONE)
  {
    DT_OMP_FOR_SIMD()
    for(size_t j = 0; j < 4 * npixels; j++) ((float *)ovoid)[j] = ((const float *)ivoid)[j];
    return;
  }
  if(!_to_output(d, ovoid, ivoid, npixels, NULL))
  {
    // an export without a transform fails upstream; the commit tests keep
    // that unreachable, so leave the output untouched instead of aborting.
  }
}

// --- vtab glue -------------------------------------------------------------
void colorout_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  piece->data = calloc(1, sizeof(dt_iop_colorout_data_t));
}

void colorout_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  dt_iop_colorout_data_t *d = piece->data;
  if(!d) return;
  _delete_transforms(d);
  free(d);
  piece->data = NULL;
}

void colorout_reload_defaults(dt_iop_module_t *self)
{
  (void)self;
}

void colorout_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  const dt_iop_colorout_params_t *p = (const dt_iop_colorout_params_t *)params;
  (void)oracle_colorout_commit(piece->data, (int)p->type, p->filename, (int)p->intent);
}

void colorout_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

void colorout_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                            const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

size_t oracle_colorout_params_size(void)
{
  return sizeof(dt_iop_colorout_params_t);
}

void oracle_colorout_fill(void *out, int type, const char *filename, int intent)
{
  dt_iop_colorout_params_t *p = (dt_iop_colorout_params_t *)out;
  memset(p, 0, sizeof(*p));
  p->type = (dt_colorspaces_color_profile_type_t)type;
  if(filename)
    dt_strlcpy_fixed_to_fixed(p->filename, sizeof(p->filename), filename, strlen(filename) + 1);
  p->intent = (dt_iop_color_intent_t)intent;
}
