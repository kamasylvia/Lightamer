// SPDX-License-Identifier: GPL-3.0-or-later
// The mini pipe: builds one dt stack per run and walks the module table in
// upstream order — init_pipe, reload_defaults, commit_params (reading the
// image snapshot), then process per stage with pipe->dsc evolving like
// pixelpipe_hb.c. Adding a module = one table row + its params fill/read
// helpers (see rawprepare_glue.c); the loop below stays untouched.
#include "oracle_abi.h"

#include "dt_shim.h"

#include "colorin_types.inc"
#include "colorin_data.inc"
#include "pipe_type_enum.inc"

#include <stdlib.h>
#include <string.h>

typedef struct oracle_vtab
{
  const char *name;
  size_t (*params_size)(void);
  void (*init_pipe)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
  void (*cleanup_pipe)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
  void (*reload_defaults)(dt_iop_module_t *);
  void (*commit)(dt_iop_module_t *, dt_iop_params_t *, dt_dev_pixelpipe_t *,
                 dt_dev_pixelpipe_iop_t *);
  void (*process)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const void *, void *,
                  const dt_iop_roi_t *, const dt_iop_roi_t *);
  void (*modify_roi_out)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, dt_iop_roi_t *,
                         const dt_iop_roi_t *);
  void (*modify_roi_in)(dt_iop_module_t *, dt_dev_pixelpipe_iop_t *, const dt_iop_roi_t *,
                        dt_iop_roi_t *);
  // Output descriptor this module leaves behind (channels/datatype only;
  // filters/xtrans/maxima evolve inside process like upstream).
  void (*output_dsc)(unsigned int *, dt_iop_buffer_type_t *);
  // Floats per pixel this module writes: -1 carries the input width
  // through (every module but demosaic), else the fixed output width
  // (demosaic always emits 4, mono or mosaic in).
  int out_planes;
  // Upstream `input_colorspace()` / `output_colorspace()`: the chain runs
  // `dt_ioppr_transform_image_colorspace` between stages when they disagree.
  dt_iop_colorspace_type_t (*input_cst)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
  dt_iop_colorspace_type_t (*output_cst)(dt_iop_module_t *, dt_dev_pixelpipe_t *, dt_dev_pixelpipe_iop_t *);
} oracle_vtab_t;

// --- rawprepare row (verbatim functions, declared here, defined in the .inc TUs) ---
void init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                  dt_dev_pixelpipe_iop_t *piece);
void reload_defaults(dt_iop_module_t *self);
void commit_params(dt_iop_module_t *self, dt_iop_params_t *params, dt_dev_pixelpipe_t *pipe,
                   dt_dev_pixelpipe_iop_t *piece);
void process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece, const void *const ivoid,
             void *const ovoid, const dt_iop_roi_t *const roi_in,
             const dt_iop_roi_t *const roi_out);
void modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece, dt_iop_roi_t *roi_out,
                    const dt_iop_roi_t *const roi_in);
void modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                   const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_rawprepare_params_size(void);

// --- hotpixels row (renamed in hotpixels_tu.c: upstream callback names
// collide across modules, so the TU macro-renames them before the verbatim
// includes; the roi pair is glue — hotpixels implements none and inherits
// upstream's identity defaults) ---
void hotpixels_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                         dt_dev_pixelpipe_iop_t *piece);
void hotpixels_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);
void hotpixels_reload_defaults(dt_iop_module_t *self);
void hotpixels_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                             dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void hotpixels_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                       const void *const ivoid, void *const ovoid,
                       const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void hotpixels_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                              dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void hotpixels_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_hotpixels_params_size(void);

// --- temperature row (renamed in temperature_tu.c, same collision as
// hotpixels; the roi pair and `reload_defaults` are glue — temperature
// implements no roi pair upstream (identity defaults), and its upstream
// `reload_defaults` needs the GUI/dev/history, so the oracle never runs it:
// callers always pass explicit params and the glue default-fill is empty) ---
void temperature_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece);
void temperature_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                             dt_dev_pixelpipe_iop_t *piece);
void temperature_reload_defaults(dt_iop_module_t *self);
void temperature_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                               dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void temperature_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         const void *const ivoid, void *const ovoid,
                         const dt_iop_roi_t *const roi_in,
                         const dt_iop_roi_t *const roi_out);
void temperature_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void temperature_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_temperature_params_size(void);
void oracle_temperature_publish_chroma(dt_develop_t *dev);

// --- highlights row (renamed in highlights_tu.c, same collision as
// hotpixels; the roi pair is verbatim — highlights implements its own —
// and `reload_defaults` is glue, like temperature's) ---
void highlights_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                          dt_dev_pixelpipe_iop_t *piece);
void highlights_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                             dt_dev_pixelpipe_iop_t *piece);
void highlights_reload_defaults(dt_iop_module_t *self);
void highlights_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                              dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void highlights_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                        const void *const ivoid, void *const ovoid,
                        const dt_iop_roi_t *const roi_in,
                        const dt_iop_roi_t *const roi_out);
void highlights_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void highlights_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                              const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_highlights_params_size(void);
// --- demosaic row (renamed in demosaic_tu.c, same collision as
// hotpixels; the roi pair is verbatim — demosaic implements its own) ---
void demosaic_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece);
void demosaic_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece);
void demosaic_reload_defaults(dt_iop_module_t *self);
void demosaic_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void demosaic_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                      const void *const ivoid, void *const ovoid,
                      const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void demosaic_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void demosaic_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                            const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_demosaic_params_size(void);

// --- colorin row (rename in colorin_tu.c; the colorspace callbacks are
// verbatim, so the chain can track the real spaces) ---
void colorin_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                       dt_dev_pixelpipe_iop_t *piece);
void colorin_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                          dt_dev_pixelpipe_iop_t *piece);
void colorin_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                           dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void colorin_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                     const void *const ivoid, void *const ovoid,
                     const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
size_t oracle_colorin_params_size(void);
dt_iop_colorspace_type_t colorin_input_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                             dt_dev_pixelpipe_iop_t *piece);
dt_iop_colorspace_type_t colorin_output_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                              dt_dev_pixelpipe_iop_t *piece);

// --- colorout row (glue commit + verbatim process arms in colorout_tu.c) ---
void colorout_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece);
void colorout_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece);
void colorout_reload_defaults(dt_iop_module_t *self);
void colorout_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void colorout_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                      const void *const ivoid, void *const ovoid,
                      const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void colorout_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void colorout_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                            const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_colorout_params_size(void);
dt_iop_colorspace_type_t colorout_input_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                              dt_dev_pixelpipe_iop_t *piece);
dt_iop_colorspace_type_t colorout_output_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                               dt_dev_pixelpipe_iop_t *piece);

// --- gamma row (glue in gamma_tu.c; the process normal arm is verbatim) ---
void gamma_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                     dt_dev_pixelpipe_iop_t *piece);
void gamma_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece);
void gamma_reload_defaults(dt_iop_module_t *self);
void gamma_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                         dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void gamma_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                   const void *const ivoid, void *const ovoid,
                   const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void gamma_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void gamma_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_gamma_params_size(void);
dt_iop_colorspace_type_t gamma_default_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                             dt_dev_pixelpipe_iop_t *piece);

// --- cacorrect row (renamed in cacorrect_tu.c, same collision as
// hotpixels; the roi pair is verbatim — cacorrect implements its own —
// and so is `reload_defaults` (it only flips two module switches)) ---
void cacorrect_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                         dt_dev_pixelpipe_iop_t *piece);
void cacorrect_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);
void cacorrect_reload_defaults(dt_iop_module_t *self);
void cacorrect_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                             dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void cacorrect_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                       const void *const ivoid, void *const ovoid,
                       const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void cacorrect_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                              dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void cacorrect_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_cacorrect_params_size(void);

// --- cacorrectrgb row (renamed in cacorrectrgb_tu.c; the roi pair is glue
// — upstream implements neither (identity defaults) — and the colorspace
// callback is glue returning RGB like `default_colorspace`) ---
void cacorrectrgb_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);
void cacorrectrgb_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                               dt_dev_pixelpipe_iop_t *piece);
void cacorrectrgb_reload_defaults(dt_iop_module_t *self);
void cacorrectrgb_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                                dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void cacorrectrgb_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          const void *const ivoid, void *const ovoid,
                          const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void cacorrectrgb_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                 dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void cacorrectrgb_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_cacorrectrgb_params_size(void);
dt_iop_colorspace_type_t cacorrectrgb_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);

// --- dither row (renamed in dither_tu.c; the roi pair is glue — dither
// implements neither upstream (identity defaults) — and the colorspace
// callback is glue returning RGB like `default_colorspace`) ---
void dither_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                      dt_dev_pixelpipe_iop_t *piece);
void dither_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                         dt_dev_pixelpipe_iop_t *piece);
void dither_reload_defaults(dt_iop_module_t *self);
void dither_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                          dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void dither_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                    const void *const ivoid, void *const ovoid,
                    const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void dither_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                           dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void dither_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_dither_params_size(void);
dt_iop_colorspace_type_t dither_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);

// --- flip row (renamed in flip_tu.c; reload_defaults is glue — the
// database legacy-flip migration stays out — and the colorspace callback
// is glue returning RGB like `default_colorspace`) ---
void flip_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                    dt_dev_pixelpipe_iop_t *piece);
void flip_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                       dt_dev_pixelpipe_iop_t *piece);
void flip_reload_defaults(dt_iop_module_t *self);
void flip_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                        dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void flip_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                  const void *const ivoid, void *const ovoid,
                  const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void flip_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void flip_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                        const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_flip_params_size(void);
dt_iop_colorspace_type_t flip_default_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                            dt_dev_pixelpipe_iop_t *piece);

// --- crop row (renamed to cropgeom_* in cropgeom_tu.c — `csrc/crop_tu.cpp`
// already holds the rawspeed CFA helper; reload_defaults is glue: the
// usercrop preload and camera-ratio auto-enable stay out) ---
void cropgeom_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece);
void cropgeom_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece);
void cropgeom_reload_defaults(dt_iop_module_t *self);
void cropgeom_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void cropgeom_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                      const void *const ivoid, void *const ovoid,
                      const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void cropgeom_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void cropgeom_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                            const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_cropgeom_params_size(void);
dt_iop_colorspace_type_t cropgeom_default_colorspace(dt_iop_module_t *self,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);

// --- ashift row (renamed in ashift_tu.c; the LSD/NMS solver, automatic
// cropping, and the GUI stay out — this row is the manual path only) ---
void ashift_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                      dt_dev_pixelpipe_iop_t *piece);
void ashift_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                         dt_dev_pixelpipe_iop_t *piece);
void ashift_reload_defaults(dt_iop_module_t *self);
void ashift_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                          dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void ashift_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                    const void *const ivoid, void *const ovoid,
                    const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
void ashift_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                           dt_iop_roi_t *roi_out, const dt_iop_roi_t *const roi_in);
void ashift_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in);
size_t oracle_ashift_params_size(void);
dt_iop_colorspace_type_t ashift_default_colorspace(dt_iop_module_t *self,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);

// rawprepare always emits mono float (the u16 leg converts on the way out).
static void rawprepare_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  *channels = 1;
  *datatype = TYPE_FLOAT;
}

// hotpixels leaves the descriptor alone (its process never writes dsc).
static void hotpixels_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  (void)channels;
  (void)datatype;
}

// cacorrect leaves the descriptor alone (its process never writes dsc).
static void cacorrect_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  (void)channels;
  (void)datatype;
}

// temperature leaves channels/datatype alone (its process only writes the
// temperature sub-record and the maxima, which the state report reads).
static void temperature_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  (void)channels;
  (void)datatype;
}

// highlights leaves channels/datatype alone (its process only rewrites
// the maxima, which the state report reads).
static void highlights_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  (void)channels;
  (void)datatype;
}

// demosaic emits 4-wide float (mosaic in, RGBA out; the mono leg copies
// its 4-wide input whole).
static void demosaic_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  *channels = 4;
  *datatype = TYPE_FLOAT;
}

// colorin keeps the 4-wide float buffer (its output is pixels, not a width).
static void colorin_output_dsc(unsigned int *channels, dt_iop_buffer_type_t *datatype)
{
  (void)channels;
  (void)datatype;
}

// colorin implements neither roi callback upstream (identity defaults,
// src/develop/imageop.c:108-125).
static void colorin_modify_roi_out(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                   dt_iop_roi_t *roi_out, const dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}
static void colorin_modify_roi_in(struct dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                  const dt_iop_roi_t *roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
}

// colorin's upstream reload_defaults needs the GUI/dev/history (profile
// lists, image cache, tooltips). Callers pass explicit params, exactly the
// values those defaults carry after reload for the tested images.
static void colorin_reload_defaults(struct dt_iop_module_t *self)
{
  (void)self;
}

// Colorspace gate for dt_dev_prepare_piece_cfa: hotpixels answers RAW on
// both callbacks upstream (default_colorspace returns IOP_CS_RAW, input
// falls back to it), so the per-piece CFA always derives there; rawprepare
// reads neither piece->filters nor piece->xtrans (verified: no reference in
// its fragments), so deriving for it too is unobservable. Highlights
// answers RAW the same way on RAW captures (every oracle run is one).
// Demosaic reads the derived piece CFA on its mosaic legs (and answers RAW
// on input upstream for those), so deriving for it is required, not just
// unobservable.
static dt_iop_colorspace_type_t oracle_raw_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                                 dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RAW;
}

// demosaic answers RGB on output (`demosaic.c:583-587`); its input is RAW
// for every non-mono-sRAW run, which is every oracle run
// (`demosaic.c:576-581`).
static dt_iop_colorspace_type_t demosaic_output_colorspace(dt_iop_module_t *self,
                                                           dt_dev_pixelpipe_t *pipe,
                                                           dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

static const oracle_vtab_t MODULES[] = {
  { "rawprepare", oracle_rawprepare_params_size, init_pipe, cleanup_pipe, reload_defaults,
    commit_params, process, modify_roi_out, modify_roi_in, rawprepare_output_dsc, -1,
    oracle_raw_colorspace, oracle_raw_colorspace },
  { "hotpixels", oracle_hotpixels_params_size, hotpixels_init_pipe, hotpixels_cleanup_pipe,
    hotpixels_reload_defaults, hotpixels_commit_params, hotpixels_process,
    hotpixels_modify_roi_out, hotpixels_modify_roi_in, hotpixels_output_dsc, -1,
    oracle_raw_colorspace, oracle_raw_colorspace },
  { "temperature", oracle_temperature_params_size, temperature_init_pipe,
    temperature_cleanup_pipe, temperature_reload_defaults, temperature_commit_params,
    temperature_process, temperature_modify_roi_out, temperature_modify_roi_in,
    temperature_output_dsc, -1, oracle_raw_colorspace, oracle_raw_colorspace },
  { "highlights", oracle_highlights_params_size, highlights_init_pipe,
    highlights_cleanup_pipe, highlights_reload_defaults, highlights_commit_params,
    highlights_process, highlights_modify_roi_out, highlights_modify_roi_in,
    highlights_output_dsc, -1, oracle_raw_colorspace, oracle_raw_colorspace },
  { "demosaic", oracle_demosaic_params_size, demosaic_init_pipe,
    demosaic_cleanup_pipe, demosaic_reload_defaults, demosaic_commit_params,
    demosaic_process, demosaic_modify_roi_out, demosaic_modify_roi_in,
    demosaic_output_dsc, 4, oracle_raw_colorspace, demosaic_output_colorspace },
  { "colorin", oracle_colorin_params_size, colorin_init_pipe,
    colorin_cleanup_pipe, colorin_reload_defaults, colorin_commit_params,
    colorin_process, colorin_modify_roi_out, colorin_modify_roi_in,
    colorin_output_dsc, -1, colorin_input_colorspace, colorin_output_colorspace },
  { "colorout", oracle_colorout_params_size, colorout_init_pipe,
    colorout_cleanup_pipe, colorout_reload_defaults, colorout_commit_params,
    colorout_process, colorout_modify_roi_out, colorout_modify_roi_in,
    colorin_output_dsc, -1, colorout_input_colorspace, colorout_output_colorspace },
  { "gamma", oracle_gamma_params_size, gamma_init_pipe, gamma_cleanup_pipe,
    gamma_reload_defaults, gamma_commit_params, gamma_process, gamma_modify_roi_out,
    gamma_modify_roi_in, colorin_output_dsc, -1, gamma_default_colorspace,
    gamma_default_colorspace },
  { "dither", oracle_dither_params_size, dither_init_pipe, dither_cleanup_pipe,
    dither_reload_defaults, dither_commit_params, dither_process, dither_modify_roi_out,
    dither_modify_roi_in, colorin_output_dsc, -1, dither_colorspace,
    dither_colorspace },
  { "cacorrect", oracle_cacorrect_params_size, cacorrect_init_pipe,
    cacorrect_cleanup_pipe, cacorrect_reload_defaults, cacorrect_commit_params,
    cacorrect_process, cacorrect_modify_roi_out, cacorrect_modify_roi_in,
    cacorrect_output_dsc, -1, oracle_raw_colorspace, oracle_raw_colorspace },
  { "cacorrectrgb", oracle_cacorrectrgb_params_size, cacorrectrgb_init_pipe,
    cacorrectrgb_cleanup_pipe, cacorrectrgb_reload_defaults, cacorrectrgb_commit_params,
    cacorrectrgb_process, cacorrectrgb_modify_roi_out, cacorrectrgb_modify_roi_in,
    colorin_output_dsc, -1, cacorrectrgb_colorspace, cacorrectrgb_colorspace },
  { "flip", oracle_flip_params_size, flip_init_pipe, flip_cleanup_pipe,
    flip_reload_defaults, flip_commit_params, flip_process, flip_modify_roi_out,
    flip_modify_roi_in, colorin_output_dsc, -1, flip_default_colorspace,
    flip_default_colorspace },
  { "crop", oracle_cropgeom_params_size, cropgeom_init_pipe, cropgeom_cleanup_pipe,
    cropgeom_reload_defaults, cropgeom_commit_params, cropgeom_process,
    cropgeom_modify_roi_out, cropgeom_modify_roi_in, colorin_output_dsc, -1,
    cropgeom_default_colorspace, cropgeom_default_colorspace },
  { "ashift", oracle_ashift_params_size, ashift_init_pipe, ashift_cleanup_pipe,
    ashift_reload_defaults, ashift_commit_params, ashift_process,
    ashift_modify_roi_out, ashift_modify_roi_in, colorin_output_dsc, -1,
    ashift_default_colorspace, ashift_default_colorspace },
  { NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, -1, NULL, NULL },
};

static const oracle_vtab_t *find_module(const char *name)
{
  for(const oracle_vtab_t *m = MODULES; m->name; m++)
    if(!strcmp(m->name, name)) return m;
  return NULL;
}

// ABI layout guard: the Rust side asserts the same sizes.
_Static_assert(sizeof(oracle_facts) == 100, "oracle_facts size");
_Static_assert(sizeof(oracle_roi) == 20, "oracle_roi size");
_Static_assert(sizeof(oracle_state_out) == 160, "oracle_state_out size");
_Static_assert(sizeof(oracle_temp_facts) == 156, "oracle_temp_facts size");
_Static_assert(sizeof(oracle_demo_facts) == 104, "oracle_demo_facts size");
_Static_assert(sizeof(oracle_demo_temp_facts) == 160, "oracle_demo_temp_facts size");
_Static_assert(sizeof(oracle_color_facts) == 344, "oracle_color_facts size");

static void fill_image(dt_image_t *img, const oracle_facts *facts, float exif_iso)
{
  memset(img, 0, sizeof(*img));
  img->width = facts->width;
  img->height = facts->height;
  img->p_width = facts->p_width;
  img->p_height = facts->p_height;
  img->crop_x = facts->crop_x;
  img->crop_y = facts->crop_y;
  img->crop_right = facts->crop_right;
  img->crop_bottom = facts->crop_bottom;
  img->flags = facts->flags;
  img->id = facts->id;
  img->buf_dsc.channels = facts->buf_channels;
  img->buf_dsc.datatype = (dt_iop_buffer_type_t)facts->buf_datatype;
  img->buf_dsc.filters = facts->filters;
  memcpy(img->buf_dsc.xtrans, facts->xtrans, sizeof(img->buf_dsc.xtrans));
  memcpy(img->raw_black_level_separate, facts->black_separate,
         sizeof(img->raw_black_level_separate));
  img->raw_white_point = facts->white_point;
  img->dng_gain_maps = NULL; // ARW carries none; DNG gain maps not transcribed
  // Temperature-only fields, constant on every run: no rawprepare/hotpixels
  // fragment reads them (verified), and the temperature fragments only read
  // them through log gates (silent stubs) or the zero-count preset loop.
  img->camera_maker[0] = '\0';
  img->camera_model[0] = '\0';
  img->camera_makermodel[0] = '\0';
  strcpy(img->filename, "oracle.arw");
  img->load_status = DT_IMAGEIO_OK;
  img->camera_missing_sample = FALSE;
  // No DNG-embedded matrix on this path (ARW carries none): invalid, like
  // upstream's fresh-image init (`src/common/image.c:2237`). NAN matches
  // `dt_mark_colormatrix_invalid` without dragging its header here.
  for(int k = 0; k < 9; k++) img->d65_color_matrix[k] = (float)NAN;
  img->exif_iso = exif_iso;
}

// Temperature extras: as-shot white balance plus the rawspeed color matrix
// (row-major 3x3; row 3 stays zero, like upstream's short-matrix pad in
// `imageio_rawspeed.cc:266-276`). A NULL matrix marks the adobe slot
// invalid, like upstream's failed-lookup init (`image.c:2257`).
static void fill_temp_extras(dt_image_t *img, const float *wb, const float *xyz, int has_xyz)
{
  memcpy(img->wb_coeffs, wb, sizeof(img->wb_coeffs));
  if(has_xyz && xyz)
  {
    for(int k = 0; k < 3; k++)
      for(int i = 0; i < 3; i++) img->adobe_XYZ_to_CAM[k][i] = xyz[k * 3 + i];
  }
  else
  {
    img->adobe_XYZ_to_CAM[0][0] = (float)NAN;
  }
}

static void fill_roi(dt_iop_roi_t *dst, const oracle_roi *src)
{
  dst->x = src->x;
  dst->y = src->y;
  dst->width = src->width;
  dst->height = src->height;
  dst->scale = src->scale;
}

static int roi_equal(const dt_iop_roi_t *a, const oracle_roi *b)
{
  return a->x == b->x && a->y == b->y && a->width == b->width && a->height == b->height
         && a->scale == b->scale;
}

// One dt stack for the single-module helpers below: dev + module + pipe +
// piece, wired like a single-node pipe.
typedef struct oracle_stack
{
  dt_develop_t dev;
  dt_iop_module_t module;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  void *default_params;
} oracle_stack_t;

static void stack_init(oracle_stack_t *s, const oracle_vtab_t *vtab, const oracle_facts *facts,
                       unsigned int in_channels, dt_iop_buffer_type_t in_datatype)
{
  memset(s, 0, sizeof(*s));
  fill_image(&s->dev.image_storage, facts, 0.0f);
  s->pipe.image = s->dev.image_storage; // upstream copies the image into the pipe
  s->pipe.want_detail_mask = FALSE;
  // Snapshot commit reads (B3-1a §1: static at synch time): input descriptor
  // plus image CFA, unit maxima, unpublished temperature.
  s->pipe.dsc.channels = in_channels;
  s->pipe.dsc.datatype = in_datatype;
  s->pipe.dsc.filters = facts->filters;
  memcpy(s->pipe.dsc.xtrans, facts->xtrans, sizeof(s->pipe.dsc.xtrans));
  for(int k = 0; k < 4; k++) s->pipe.dsc.processed_maximum[k] = 1.0f;
  s->module.dev = &s->dev;
  s->module.name = oracle_module_name;
  s->module.widget = NULL;
  s->default_params = calloc(1, vtab->params_size());
  s->module.default_params = s->default_params;
  s->piece.pipe = &s->pipe;
  s->piece.enabled = TRUE;
  s->piece.iscale = 1.0f; // oracle buffers are full-resolution
  s->piece.colors = (int)in_channels;
  s->piece.process_tiling_ready = TRUE;
  s->piece.dsc_in = s->pipe.dsc;
  oracle_active_image = &s->dev.image_storage;
}

static void stack_free(oracle_stack_t *s, const oracle_vtab_t *vtab)
{
  vtab->cleanup_pipe(&s->module, &s->pipe, &s->piece);
  free(s->default_params);
  s->default_params = NULL;
  oracle_active_image = NULL;
}

int oracle_params_size(const char *name)
{
  const oracle_vtab_t *v = find_module(name);
  return (int)(v ? v->params_size() : 0);
}

int oracle_defaults(const char *name, const oracle_facts *facts, void *params_out)
{
  const oracle_vtab_t *v = find_module(name);
  if(!v) return 1;
  oracle_stack_t s;
  stack_init(&s, v, facts, facts->buf_channels, (dt_iop_buffer_type_t)facts->buf_datatype);
  v->init_pipe(&s.module, &s.pipe, &s.piece);
  v->reload_defaults(&s.module);
  memcpy(params_out, s.default_params, v->params_size());
  stack_free(&s, v);
  return 0;
}

static int run_impl(const char **names, const void **params_list, int count,
                    const oracle_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes,
                    const float *temp_wb, const float *temp_xyz, int temp_has_xyz,
                    float demo_iso, const oracle_color_extras *color);

int oracle_run_color(const char **names, const void **params_list, int count,
                     const oracle_color_facts *facts, const void *input, int input_is_u16,
                     const oracle_roi *rin, void *output, const oracle_roi *rout,
                     oracle_state_out *state, int pipe_type, int planes)
{
  oracle_color_extras extras;
  memset(&extras, 0, sizeof(extras));
  memcpy(extras.d65_color_matrix, facts->d65_color_matrix, sizeof(extras.d65_color_matrix));
  extras.has_d65 = facts->has_d65;
  extras.profile = facts->profile;
  extras.profile_size = facts->profile_size;
  memcpy(extras.camera_makermodel, facts->camera_makermodel, sizeof(extras.camera_makermodel));
  return run_impl(names, params_list, count, &facts->base, input, input_is_u16, rin,
                  output, rout, state, pipe_type, planes, facts->wb, facts->xyz_to_cam,
                  facts->has_xyz, facts->iso, &extras);
}

int oracle_roi_map(int want_out, const char *name, const oracle_facts *facts, const void *params,
               const oracle_roi *in, oracle_roi *out)
{
  const oracle_vtab_t *v = find_module(name);
  if(!v) return 1;
  oracle_stack_t s;
  stack_init(&s, v, facts, facts->buf_channels, (dt_iop_buffer_type_t)facts->buf_datatype);
  v->init_pipe(&s.module, &s.pipe, &s.piece);
  v->reload_defaults(&s.module);
  // modify_roi reads commit data, so commit runs first (params still explicit).
  v->commit(&s.module, (dt_iop_params_t *)params, &s.pipe, &s.piece);
  dt_iop_roi_t cin, cout;
  fill_roi(&cin, in);
  if(want_out)
    v->modify_roi_out(&s.module, &s.piece, &cout, &cin);
  else
  {
    cout = cin;
    v->modify_roi_in(&s.module, &s.piece, &cin, &cout);
  }
  out->x = cout.x;
  out->y = cout.y;
  out->width = cout.width;
  out->height = cout.height;
  out->scale = cout.scale;
  stack_free(&s, v);
  return 0;
}

// One chain stage: its module + piece share the chain's dev and pipe.
typedef struct oracle_stage
{
  const oracle_vtab_t *vtab;
  const void *params;
  dt_iop_module_t module;
  dt_dev_pixelpipe_iop_t piece;
  void *default_params;
  dt_iop_roi_t rin, rout;
} oracle_stage_t;

// Colorin extras: the DNG matrix, embedded ICC bytes, and camera string the
// colorin commit reads from its image snapshot.
static void fill_color_extras(dt_image_t *img, const oracle_color_extras *color)
{
  if(!color) return;
  if(color->has_d65)
    memcpy(img->d65_color_matrix, color->d65_color_matrix,
           sizeof(img->d65_color_matrix));
  img->profile = (uint8_t *)color->profile;
  img->profile_size = color->profile_size;
  dt_strlcpy_fixed_to_fixed(img->camera_makermodel, sizeof(img->camera_makermodel),
                            color->camera_makermodel, sizeof(color->camera_makermodel));
}

int oracle_colorin_probe(const oracle_color_facts *facts, const void *params, float *out)
{
  const oracle_vtab_t *v = find_module("colorin");
  if(!v) return 1;
  oracle_stack_t s;
  stack_init(&s, v, &facts->base, facts->base.buf_channels, TYPE_FLOAT);
  oracle_color_extras extras;
  memset(&extras, 0, sizeof(extras));
  memcpy(extras.d65_color_matrix, facts->d65_color_matrix, sizeof(extras.d65_color_matrix));
  extras.has_d65 = facts->has_d65;
  extras.profile = facts->profile;
  extras.profile_size = facts->profile_size;
  memcpy(extras.camera_makermodel, facts->camera_makermodel, sizeof(extras.camera_makermodel));
  fill_temp_extras(&s.dev.image_storage, facts->wb, facts->xyz_to_cam, facts->has_xyz);
  fill_color_extras(&s.dev.image_storage, &extras);
  s.pipe.image = s.dev.image_storage;
  if(oracle_colorspaces_init() != 0) return 4;
  v->init_pipe(&s.module, &s.pipe, &s.piece);
  v->reload_defaults(&s.module);
  v->commit(&s.module, (dt_iop_params_t *)params, &s.pipe, &s.piece);
  const dt_iop_colorin_data_t *d = s.piece.data;
  const float *matrices[6] = {
    &d->cmatrix[0][0], &d->rgb_matrix[0][0], &d->nmatrix[0][0],
    &d->lmatrix[0][0],
    d->work_profile ? &d->work_profile->matrix_in[0][0] : NULL,
    d->work_profile ? &d->work_profile->matrix_out[0][0] : NULL,
  };
  for(int m = 0; m < 6; m++)
    for(int k = 0; k < 9; k++) out[m * 9 + k] = matrices[m] ? matrices[m][(k / 3) * 4 + (k % 3)] : 0.0f;
  out[54] = d->nonlinearlut ? 1.0f : 0.0f;
  out[55] = d->output_rgb ? 1.0f : 0.0f;
  out[56] = d->blue_mapping ? 1.0f : 0.0f;
  out[57] = d->xform_cam_out ? 1.0f : 0.0f;
  stack_free(&s, v);
  return 0;
}

static int run_impl_display(const char **names, const void **params_list, int count,
                    const oracle_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes,
                    const float *temp_wb, const float *temp_xyz, int temp_has_xyz,
                    float demo_iso, const oracle_color_extras *color, int levels, int fast);

static int run_impl(const char **names, const void **params_list, int count,
                    const oracle_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes,
                    const float *temp_wb, const float *temp_xyz, int temp_has_xyz,
                    float demo_iso, const oracle_color_extras *color)
{
  return run_impl_display(names, params_list, count, facts, input, input_is_u16,
                          rin, output, rout, state, pipe_type, planes, temp_wb,
                          temp_xyz, temp_has_xyz, demo_iso, color, 0, 0);
}

static int run_impl_display(const char **names, const void **params_list, int count,
                    const oracle_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes,
                    const float *temp_wb, const float *temp_xyz, int temp_has_xyz,
                    float demo_iso, const oracle_color_extras *color, int levels, int fast)
{
  if(count <= 0) return 1;
  oracle_stage_t *stages = calloc((size_t)count, sizeof(*stages));
  if(!stages) return 4;
  for(int i = 0; i < count; i++)
  {
    stages[i].vtab = find_module(names[i]);
    stages[i].params = params_list[i];
    if(!stages[i].vtab)
    {
      free(stages);
      return 1;
    }
  }

  // Shared dev + pipe; the snapshot below is what every commit reads.
  dt_develop_t dev;
  dt_dev_pixelpipe_t pipe;
  memset(&dev, 0, sizeof(dev));
  memset(&pipe, 0, sizeof(pipe));
  fill_image(&dev.image_storage, facts, demo_iso);
  if(temp_wb) fill_temp_extras(&dev.image_storage, temp_wb, temp_xyz, temp_has_xyz);
  fill_color_extras(&dev.image_storage, color);
  // The profile registry colorin's commit resolves against; built once.
  if(oracle_colorspaces_init() != 0) return 4;
  pipe.image = dev.image_storage;
  pipe.want_detail_mask = FALSE;
  // Display extras: the FAST bit selects the fast Floyd-Steinberg arm and
  // `levels` feeds FSAUTO; both zero on every other run, restoring the old
  // snapshot exactly.
  pipe.type = pipe_type | (fast ? DT_DEV_PIXELPIPE_FAST : 0);
  pipe.levels = levels;
  pipe.iwidth = facts->width;
  pipe.iheight = facts->height;
  pipe.iscale = 1.0f; // no downscaled buffers here
  pipe.dsc.channels = 1;
  pipe.dsc.datatype = input_is_u16 ? TYPE_UINT16 : TYPE_FLOAT;
  pipe.dsc.filters = facts->filters;
  memcpy(pipe.dsc.xtrans, facts->xtrans, sizeof(pipe.dsc.xtrans));
  for(int k = 0; k < 4; k++) pipe.dsc.processed_maximum[k] = 1.0f;
  oracle_active_image = &dev.image_storage;
  // The gui-fullpipe gate (`finalscale_gui.inc`) reads
  // `darktable.develop->late_scaling.enabled` on canvas/image pipes; the
  // zeroed dev keeps the switch FALSE, so the gate stays off.
  darktable.develop = &dev;
  // Chroma starts like `dt_dev_init_chroma` (`develop.c`): unit as-shot/D65
  // with the late flag clear; a temperature stage overwrites the pair below.
  for(int k = 0; k < 4; k++)
  {
    dev.chroma.as_shot[k] = 1.0;
    dev.chroma.D65coeffs[k] = 1.0;
  }
  // Per-pipe and shared white balance start neutral (verbatim
  // `dt_dev_wb_set_neutral`, like `_dev_pixelpipe_init_cached`); a
  // temperature commit overwrites both during the build phase.
  dt_dev_wb_set_neutral(&pipe.wb);
  dt_dev_wb_set_neutral(&dev.chroma.wb);
  // Chroma publication (temperature's `reload_defaults` fill, which upstream
  // runs at open for every darkroom): a chain holding temperature publishes
  // its as-shot/D65 pair before commits run, because the new commit reads
  // the pair (`_wb_from_params`). Chains without one keep the init ones
  // above; their late flag stays clear, so the pair is unread there.
  const oracle_vtab_t *temp_vtab = find_module("temperature");
  for(int i = 0; i < count; i++)
    if(stages[i].vtab == temp_vtab)
    {
      oracle_temperature_publish_chroma(&dev);
      break;
    }
  // Build phase: every stage inits and commits against the snapshot above.
  for(int i = 0; i < count; i++)
  {
    oracle_stage_t *st = &stages[i];
    st->module.dev = &dev;
    st->module.name = oracle_module_name;
    st->module.op = names[i];
    st->module.multi_priority = 0;
    st->module.params = (void *)st->params;
    st->module.widget = NULL;
    st->module.input_colorspace = st->vtab->input_cst;
    st->module.default_colorspace = st->vtab->input_cst;
    st->piece.module = &st->module;
    st->default_params = calloc(1, st->vtab->params_size());
    st->module.default_params = st->default_params;
    st->piece.pipe = &pipe;
    st->piece.enabled = TRUE;
    st->piece.iscale = 1.0f;
    st->piece.colors = 1;
    st->piece.process_tiling_ready = TRUE;
    st->vtab->init_pipe(&st->module, &pipe, &st->piece);
    st->vtab->reload_defaults(&st->module);
    st->vtab->commit(&st->module, (dt_iop_params_t *)st->params, &pipe, &st->piece);
  }
  // Geometry phase: thread rois forward; disabled stages pass geometry
  // through untouched (upstream skips a disabled piece whole).
  dt_iop_roi_t cur;
  fill_roi(&cur, rin);
  for(int i = 0; i < count; i++)
  {
    stages[i].rin = cur;
    // The dimensions row writes piece->buf_in before roi_out and
    // piece->buf_out after (pixelpipe_hb.c:4072/4094); ashift reads buf_in.
    stages[i].piece.buf_in = cur;
    if(!stages[i].piece.enabled)
      stages[i].rout = cur;
    else
      stages[i].vtab->modify_roi_out(&stages[i].module, &stages[i].piece, &stages[i].rout,
                                     &cur);
    stages[i].piece.buf_out = stages[i].rout;
    cur = stages[i].rout;
  }

  int rc = 0;
  float **bufs = NULL;
  int *pwidth = NULL; // floats per pixel on each stage buffer (demosaic widens 1 to 4)
  if(!roi_equal(&cur, rout))
    rc = 3;
  else
  {
    // Stage buffers: caller input in, caller output out, float middles.
    // Every buffer holds its own width (hotpixels runs 4-wide on a mono
    // small-RAW, 1-wide otherwise; demosaic always emits 4-wide).
    bufs = calloc((size_t)count + 1, sizeof(*bufs));
    pwidth = calloc((size_t)count + 1, sizeof(*pwidth));
    if(!bufs || !pwidth)
      rc = 4;
    else
    {
      pwidth[0] = planes;
      for(int i = 0; i < count; i++)
      {
        const int out = stages[i].vtab->out_planes;
        pwidth[i + 1] = out < 0 ? pwidth[i] : out;
      }
      bufs[0] = (float *)input;
      bufs[count] = (float *)output;
      for(int i = 1; i < count && !rc; i++)
      {
        size_t n = (size_t)stages[i - 1].rout.width * (size_t)stages[i - 1].rout.height
                   * (size_t)pwidth[i];
        // Zeroed: demosaic_ppg leaves the outer 3px ring's channel 3
        // unwritten and colorin copies channel 3, so a dirty malloc read
        // there made the oracle's brightest probe jitter (UP2-a root cause).
        bufs[i] = calloc(n, sizeof(float));
        if(!bufs[i]) rc = 4;
      }
    }
  }

  // Process phase: in chain order, pipe->dsc evolving stage by stage.
  int all_enabled = 1;
  dt_iop_colorspace_type_t cur_cst =
    stages[0].vtab->input_cst(&stages[0].module, &pipe, &stages[0].piece);
  if(!rc)
  {
    for(int i = 0; i < count && !rc; i++)
    {
      oracle_stage_t *st = &stages[i];
      st->piece.dsc_in = pipe.dsc;
      // `buf_in`/`buf_out` keep the full-frame anchors the geometry phase
      // wrote, like upstream's `dt_dev_pixelpipe_get_dimensions`
      // (`pixelpipe_hb.c:4072/4094` @ 932be3daa): the new flip reads
      // `piece->buf_in` for its mirror axes and sizes (`flip.c:259-260`), so
      // overwriting it with the tile roi would mirror a sub-window about its
      // own edge. The actual processed regions ride `processed_roi_*`
      // (`pixelpipe_hb.c:2592-2593`), which flip's `_mirror` reads for scale.
      st->piece.processed_roi_in = st->rin;
      st->piece.processed_roi_out = st->rout;
      all_enabled = all_enabled && st->piece.enabled;
      if(!st->piece.enabled)
      {
        // Upstream skips a disabled piece: downstream sees the input untouched.
        // A skipped widener (demosaic) cannot pass through: its output
        // buffer is wider than its input, so it refuses loudly instead.
        if((i == 0 && input_is_u16) || st->rin.width != st->rout.width
           || st->rin.height != st->rout.height || pwidth[i] != pwidth[i + 1])
          rc = 2;
        else
          memcpy(bufs[i + 1], bufs[i],
                 (size_t)st->rout.width * (size_t)st->rout.height * (size_t)pwidth[i]
                     * sizeof(float));
      }
      else
      {
        // Colorspace conversion before the node, like
        // `_dev_pixelpipe_process_rec` (`pixelpipe_hb.c:1830-1860`): the
        // node's declared input space differs from the buffer's. The
        // conversion is in place on this stage's input buffer; the work
        // profile arrives from colorin's commit.
        const dt_iop_colorspace_type_t want =
          st->vtab->input_cst(&st->module, &pipe, &st->piece);
        if(cur_cst != want)
        {
          dt_iop_colorspace_type_t converted = cur_cst;
          dt_ioppr_transform_image_colorspace(&st->module, bufs[i], bufs[i],
                                              st->rin.width, st->rin.height, cur_cst, want,
                                              &converted, pipe.work_profile_info);
          cur_cst = converted;
        }
        // Per-piece CFA from the current dsc, like upstream ahead of every
        // process call (pixelpipe_hb.c:1391, roi_in). The lane count is the
        // stage's input width (upstream `default_input_format` derives it
        // from the buffer descriptor), so colorin sees 4 after demosaic.
        st->piece.colors = pwidth[i];
        dt_dev_prepare_piece_cfa(&st->piece, &st->rin);
        st->vtab->process(&st->module, &st->piece, bufs[i], bufs[i + 1], &st->rin, &st->rout);
        st->vtab->output_dsc(&pipe.dsc.channels, &pipe.dsc.datatype);
        cur_cst = st->vtab->output_cst(&st->module, &pipe, &st->piece);
      }
    }
  }

  state->enabled = all_enabled;
  state->filters = pipe.dsc.filters;
  memcpy(state->xtrans, pipe.dsc.xtrans, sizeof(pipe.dsc.xtrans));
  memcpy(state->processed_maximum, pipe.dsc.processed_maximum,
         sizeof(pipe.dsc.processed_maximum));
  // Commit may rewrite these even for a disabled piece (rawcrops leg).
  state->p_width = dev.image_storage.p_width;
  state->p_height = dev.image_storage.p_height;
  // White-balance publication (`_update_pipe_dsc`): runs without a
  // temperature stage report disabled with zero coeffs (the memset pipe).
  state->temp_enabled = pipe.dsc.temperature.enabled;
  memcpy(state->temp_coeffs, pipe.dsc.temperature.coeffs, sizeof(state->temp_coeffs));
  // Late correction rides `pipe->wb` (commit `:795-813`); the as-shot/D65
  // pair still reports from `dev->chroma`, where the publication above
  // wrote it.
  state->temp_late = pipe.wb.late_correction;
  memcpy(state->temp_as_shot, dev.chroma.as_shot, sizeof(state->temp_as_shot));
  memcpy(state->temp_d65, dev.chroma.D65coeffs, sizeof(state->temp_d65));

  if(bufs)
  {
    for(int i = 1; i < count; i++) free(bufs[i]);
    free(bufs);
  }
  free(pwidth);
  for(int i = 0; i < count; i++)
  {
    stages[i].vtab->cleanup_pipe(&stages[i].module, &pipe, &stages[i].piece);
    free(stages[i].default_params);
  }
  free(stages);
  oracle_active_image = NULL;
  darktable.develop = NULL;
  return rc;
}

int oracle_run(const char **names, const void **params_list, int count,
               const oracle_facts *facts, const void *input, int input_is_u16,
               const oracle_roi *rin, void *output, const oracle_roi *rout,
               oracle_state_out *state, int pipe_type, int planes)
{
  return run_impl(names, params_list, count, facts, input, input_is_u16, rin,
                  output, rout, state, pipe_type, planes, NULL, NULL, 0, 0.0f, NULL);
}

int oracle_run_temp(const char **names, const void **params_list, int count,
                    const oracle_temp_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes)
{
  return run_impl(names, params_list, count, &facts->base, input, input_is_u16,
                  rin, output, rout, state, pipe_type, planes, facts->wb,
                  facts->xyz_to_cam, facts->has_xyz, 0.0f, NULL);
}

int oracle_run_demo(const char **names, const void **params_list, int count,
                    const oracle_demo_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes)
{
  return run_impl(names, params_list, count, &facts->base, input, input_is_u16,
                  rin, output, rout, state, pipe_type, planes, NULL, NULL, 0, facts->iso,
                  NULL);
}

int oracle_run_demo_temp(const char **names, const void **params_list, int count,
                         const oracle_demo_temp_facts *facts, const void *input,
                         int input_is_u16, const oracle_roi *rin, void *output,
                         const oracle_roi *rout, oracle_state_out *state, int pipe_type,
                         int planes)
{
  return run_impl(names, params_list, count, &facts->base, input, input_is_u16,
                  rin, output, rout, state, pipe_type, planes, facts->wb,
                  facts->xyz_to_cam, facts->has_xyz, facts->iso, NULL);
}

// Display runs: like `oracle_run`, plus the output levels `pipe->levels`
// carries (dither's FSAUTO arm reads them) and the FAST pipe bit selecting
// the fast Floyd-Steinberg arm. `pipe_type` carries the render-kind bits;
// `fast` ORs the FAST bit when nonzero.
int oracle_run_display(const char **names, const void **params_list, int count,
                        const oracle_facts *facts, const void *input, int input_is_u16,
                        const oracle_roi *rin, void *output, const oracle_roi *rout,
                        oracle_state_out *state, int pipe_type, int planes, int levels,
                        int fast)
{
  return run_impl_display(names, params_list, count, facts, input, input_is_u16,
                          rin, output, rout, state, pipe_type, planes, NULL, NULL,
                          0, 0.0f, NULL, levels, fast);
}
