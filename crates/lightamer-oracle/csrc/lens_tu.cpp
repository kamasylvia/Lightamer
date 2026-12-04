// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim lens.cc fragments (Lensfun path,
// manual vignette, dispatch/lifecycle) in dependency order. Upstream callback
// names collide across modules, so the common names are macro-renamed to
// lens_* before the verbatim includes; the .inc bytes stay untouched. The
// embedded-metadata path, the OpenCL path, legacy params, and the GUI are not
// extracted: the md callees below abort, and the database lifecycle
// (init_global/cleanup_global) is managed by the entries instead.
extern "C" {
#include "dt_shim.h"
}
#include "oracle_abi.h"

#include <cctype>
#include <cfloat>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sys/types.h>

#include <lensfun/lensfun.h>

// Version lock: the fragments below use the pre-0.3.95 `Initialize` arm;
// a 0.3.95+ header must fail loudly instead of silently mistranslating.
#if LF_VERSION >= ((0 << 24) | (3 << 16) | (95 << 8) | 0)
#error lens oracle pins the pre-0.3.95 Initialize arm
#endif

// Shared fragments, owned by other modules' manifests (cacorrect-style
// explicit includes, dependency order).
#include "highlights_simd.inc"
#include "alloc_align_float.inc"
#include "highlights_hash.inc"
#include "highlights_thread.inc"
#include "mixf.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "temperature_preview_pred.inc"
#include "interpolation_types.inc"
#include "interpolation_border.inc"
#include "interpolation_mirror.inc"
#include "interpolation_kernels.inc"
#include "interpolation_compute_sample.inc"

// Cross-TU call into the C interpolation TU (finalscale owns the single
// definition); declared here since the shim cannot see the lensfun-adjacent
// interpolation type. Signature from `src/common/interpolation.h:108`.
extern "C" const dt_interpolation_t *dt_interpolation_new(enum dt_interpolation_type type);

// Tiling-needs struct (`src/develop/tiling.h:25-41` @ 0217b5f1d5): the
// callback writes five of the seven fields; layout copied with the
// citation, like every enumerator value in the shim.
struct dt_develop_tiling_t
{
  float factor;
  float factor_cl;
  float maxbuf;
  float maxbuf_cl;
  unsigned overhead;
  unsigned overlap;
  unsigned align;
};

#include "lens_types.inc"
#include "lens_helpers.inc"

// Embedded-metadata callees: unreachable (no oracle run selects the md
// method), aborting like the exposure TU's `_show_computed`. Signatures
// copied from the unextracted definitions (lens.cc:2879/2945/2971/3017/
// 3047/3090/3255); note the lf/md distort signature difference.
static void _commit_params_md(dt_iop_module_t *self, dt_iop_lens_params_t *p,
                              dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece)
{
  (void)self; (void)p; (void)pipe; (void)piece;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static void _tiling_callback_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out,
                                dt_develop_tiling_t *tiling)
{
  (void)self; (void)piece; (void)roi_in; (void)roi_out; (void)tiling;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static gboolean _distort_transform_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                      float *points, const size_t points_count)
{
  (void)self; (void)piece; (void)points; (void)points_count;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static gboolean _distort_backtransform_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                          float *points, const size_t points_count)
{
  (void)self; (void)piece; (void)points; (void)points_count;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static void _distort_mask_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             const float *const in, float *const out,
                             const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  (void)self; (void)piece; (void)in; (void)out; (void)roi_in; (void)roi_out;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static void _process_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                        const void *const ivoid, void *const ovoid,
                        const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out,
                        const gboolean backbuf)
{
  (void)self; (void)piece; (void)ivoid; (void)ovoid;
  (void)roi_in; (void)roi_out; (void)backbuf;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}
static void _modify_roi_in_md(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                              const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self; (void)piece; (void)roi_out; (void)roi_in;
  fprintf(stderr, "oracle: md path requested, lens oracle pins lf/vig only\n");
  abort();
}

#include "lens_modifier.inc"
#include "lens_autoscale.inc"
#include "lens_grid.inc"
#include "lens_process.inc"
#include "lens_tiling_lf.inc"
#include "lens_distort.inc"
#include "lens_backtransform.inc"
#include "lens_distort_mask.inc"
#include "lens_modroi.inc"
#include "lens_commit_lf.inc"
#include "lens_hypot.inc"
#include "lens_vignette.inc"
#include "lens_strlcpy.inc"
#include "lens_commit_vig.inc"
#include "lens_tiling_vg.inc"
#include "lens_modroi_vg.inc"

#define process lens_process
#define commit_params lens_commit_params
#define reload_defaults lens_reload_defaults
#define init_pipe lens_init_pipe
#define cleanup_pipe lens_cleanup_pipe
#define tiling_callback lens_tiling_callback
#define distort_transform lens_distort_transform
#define distort_backtransform lens_distort_backtransform
#define distort_mask lens_distort_mask
#define modify_roi_in lens_modify_roi_in
#include "lens_process_dispatch.inc"
#include "lens_dispatch.inc"
#include "lens_commit.inc"
#include "lens_pipe.inc"
#include "lens_sanitize.inc"
#include "lens_defaults.inc"
// Mid-function cut: the extracted defaults end at the md block's closing
// brace (lens.cc:3931); the GUI tail (3933-3949) is dropped, which equals
// the `g == NULL` path. This brace closes the verbatim function.
}
#undef process
#undef commit_params
#undef reload_defaults
#undef init_pipe
#undef cleanup_pipe
#undef tiling_callback
#undef distort_transform
#undef distort_backtransform
#undef distort_mask
#undef modify_roi_in

// --- direct entries -------------------------------------------------------
// Each entry runs verbatim init/commit/work/cleanup over caller-supplied
// params, image facts, and a caller-owned database handle: like one chain
// stage, minus the chain. Shell state is automatic; the committed data,
// grids, and row buffers live on the heap exactly like upstream.

// One test stage: shells on the caller's stack, wired like the exposure TU.
typedef struct
{
  dt_develop_t dev;
  dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  dt_iop_lens_global_data_t gd;
} lens_stage_t;

static void lens_stage_init(lens_stage_t *s, void *db, int32_t full_w, int32_t full_h,
                            int32_t img_flags, int correction)
{
  memset(s, 0, sizeof(*s));
  s->self.dev = &s->dev;
  s->gd.db = (lfDatabase *)db;
  s->self.global_data = &s->gd;
  s->dev.image_storage.flags = img_flags;
  s->dev.image_storage.exif_correction_type = correction;
  s->dev.image_storage.width = full_w;
  s->dev.image_storage.height = full_h;
  s->dev.image_storage.p_width = full_w;
  s->dev.image_storage.p_height = full_h;
  s->pipe.type = DT_DEV_PIXELPIPE_FULL;
  s->pipe.iscale = 1.0f;
  s->piece.pipe = &s->pipe;
  s->piece.module = &s->self;
  s->piece.enabled = TRUE;
  s->piece.iscale = 1.0f;
  s->piece.colors = 4;
  s->piece.process_tiling_ready = TRUE;
  s->piece.buf_in.x = 0;
  s->piece.buf_in.y = 0;
  s->piece.buf_in.width = full_w;
  s->piece.buf_in.height = full_h;
  s->piece.buf_in.scale = 1.0f;
}

// Fills a params struct from the entry scalars, in `dt_iop_lens_params_t`
// field order; the reserved pair stays zeroed like a fresh history item.
static void lens_fill_params(dt_iop_lens_params_t *p, int method, int modify_flags, int inverse,
                             float scale, float crop, float focal, float aperture, float distance,
                             int target_geom, const char *camera, const char *lens,
                             int tca_override, float tca_r, float tca_b, float cor_dist_ft,
                             float cor_vig_ft, float cor_ca_r_ft, float cor_ca_b_ft,
                             float scale_md_v1, int md_version, float scale_md, int has_been_set,
                             float v_strength, float v_radius, float v_steepness)
{
  memset(p, 0, sizeof(*p));
  p->method = (dt_iop_lens_method_t)method;
  p->modify_flags = (dt_iop_lens_modflag_t)modify_flags;
  p->inverse = (dt_iop_lens_mode_t)inverse;
  p->scale = scale;
  p->crop = crop;
  p->focal = focal;
  p->aperture = aperture;
  p->distance = distance;
  p->target_geom = (dt_iop_lens_lenstype_t)target_geom;
  dt_strlcpy_to_fixed(p->camera, camera, sizeof(p->camera));
  dt_strlcpy_to_fixed(p->lens, lens, sizeof(p->lens));
  p->tca_override = tca_override;
  p->tca_r = tca_r;
  p->tca_b = tca_b;
  p->cor_dist_ft = cor_dist_ft;
  p->cor_vig_ft = cor_vig_ft;
  p->cor_ca_r_ft = cor_ca_r_ft;
  p->cor_ca_b_ft = cor_ca_b_ft;
  p->scale_md_v1 = scale_md_v1;
  p->md_version = (dt_iop_lens_embedded_metadata_version)md_version;
  p->scale_md = scale_md;
  p->has_been_set = has_been_set;
  p->v_strength = v_strength;
  p->v_radius = v_radius;
  p->v_steepness = v_steepness;
}

// Counts a NULL-terminated lensfun list (GetCameras/GetLenses/GetMounts
// need no release; Find* results go through lf_free at each call site).
static int lens_count_list(const void *const *list)
{
  int n = 0;
  if(list)
    while(list[n]) n++;
  return n;
}

// NULL-terminated find-result hit test with the documented release.
static int lens_find_hit(const void **found)
{
  int hit = (found && found[0]) ? 1 : 0;
  lf_free(found);
  return hit;
}

extern "C" {

// Owns one `lfDatabase` loaded from an explicit directory (the nail data);
// NULL when nothing loads. The only default-search-free loader: every other
// entry receives this handle and never loads.
void *oracle_lens_db_load(const char *dir)
{
  if(!dir || !dir[0]) return NULL;
  lfDatabase *db = new lfDatabase;
  if(!db->LoadDirectory(dir))
  {
    delete db;
    return NULL;
  }
  return db;
}

void oracle_lens_db_unload(void *db)
{
  delete (lfDatabase *)db;
}

// Stats over a caller-owned handle: counts plus the known queries the
// isolation parent compares (R5 + 7RM5 present in the nail data, X2D and
// the marker probe absent from it).
int oracle_lens_db_stats(const void *db, int *ncam, int *nlens, int *nmount, int *r5, int *rm5,
                         int *x2d, int *probe)
{
  if(!db || !ncam || !nlens || !nmount || !r5 || !rm5 || !x2d || !probe) return 1;
  const lfDatabase *ldb = (const lfDatabase *)db;
  *ncam = lens_count_list((const void *const *)ldb->GetCameras());
  *nlens = lens_count_list((const void *const *)ldb->GetLenses());
  *nmount = lens_count_list((const void *const *)ldb->GetMounts());
  *r5 = lens_find_hit((const void **)ldb->FindCamerasExt("Canon", "Canon EOS R5", 0));
  *rm5 = lens_find_hit((const void **)ldb->FindCamerasExt("Sony", "ILCE-7RM5", 0));
  *x2d = lens_find_hit((const void **)ldb->FindCamerasExt("Hasselblad", "X2D 100C", 0));
  *probe = lens_find_hit((const void **)ldb->FindCamerasExt("ORACLE", "ISOLATION PROBE", 0));
  return 0;
}

// Default-search stats for the isolation child ONLY: a bare `Load()` under
// the child's `XDG_DATA_HOME`. Returns 1 with outputs zeroed when no data
// loads anywhere (the parent skips, it does not fail).
int oracle_lens_default_db_stats(int *ncam, int *nlens, int *nmount, int *r5, int *rm5, int *x2d,
                                int *probe)
{
  if(!ncam || !nlens || !nmount || !r5 || !rm5 || !x2d || !probe) return 1;
  *ncam = *nlens = *nmount = *r5 = *rm5 = *x2d = *probe = 0;
  lfDatabase db;
  if(db.Load() != LF_NO_ERROR) return 1;
  return oracle_lens_db_stats(&db, ncam, nlens, nmount, r5, rm5, x2d, probe);
}

// Verbatim `_lens_sanitize` with a bounded copy out; 0 on success.
int oracle_lens_sanitize(const char *in, char *out, int out_len)
{
  if(!in || !out || out_len <= 0) return 1;
  char *sanitized = _lens_sanitize(in);
  if(!sanitized) return 1;
  size_t n = strlen(sanitized);
  if(n > (size_t)(out_len - 1)) n = (size_t)(out_len - 1);
  memcpy(out, sanitized, n);
  out[n] = '\0';
  free(sanitized);
  return 0;
}

// Modifier probe behind the same bypass guard every upstream construction
// site uses (`_process_lf` etc. never build a modifier for an unfound lens
// or a non-positive crop): 0 on the bypass leg (no leg armed).
static int lens_probe_mods(const dt_iop_lens_data_t *d, int full_w, int full_h)
{
  if(!d->lens || !d->lens->Maker || d->crop <= 0.0f) return 0;
  int mods_done = 0;
  lfModifier *mod = _get_modifier(&mods_done, full_w, full_h, d, LF_MODIFY_ALL, FALSE);
  delete mod;
  return mods_done;
}

// Autoscale probe: the verbatim `_get_autoscale_lf` over the effective
// params' camera, or -1 with no match. Lock discipline mirrors commit.
static void lens_probe_autoscale(lens_stage_t *s, const dt_iop_lens_params_t *eff,
                                 int *cam_found, float *autoscale)
{
  *cam_found = 0;
  *autoscale = -1.0f;
  if(!eff->camera[0]) return;
  dt_pthread_mutex_lock(&darktable.plugin_threadsafe);
  const lfCamera **cam = ((lfDatabase *)s->gd.db)->FindCamerasExt(NULL, eff->camera, 0);
  dt_pthread_mutex_unlock(&darktable.plugin_threadsafe);
  if(cam && cam[0])
  {
    *cam_found = 1;
    *autoscale = _get_autoscale_lf(&s->self, (dt_iop_lens_params_t *)eff, cam[0]);
  }
  lf_free(cam);
}

// Verbatim `reload_defaults` at explicit EXIF facts and frame size,
// reporting the ten fields it writes back.
int oracle_lens_defaults(const void *db, const char *maker, const char *model, const char *lens,
                         float focal, float aperture, float focus_distance, float crop,
                         int monochrome, int correction, int32_t full_w, int32_t full_h,
                         char *out_lens, char *out_camera, float *out_crop, float *out_aperture,
                         float *out_focal, float *out_scale, int *out_modify_flags,
                         float *out_distance, int *out_target_geom, int *out_method)
{
  if(!db || !maker || !model || !lens || !out_lens || !out_camera || !out_crop || !out_aperture
     || !out_focal || !out_scale || !out_modify_flags || !out_distance || !out_target_geom
     || !out_method)
    return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h,
                  monochrome ? DT_IMAGE_MONOCHROME : 0, correction);
  dt_strlcpy_to_fixed(s.dev.image_storage.exif_maker, maker,
                      sizeof(s.dev.image_storage.exif_maker));
  dt_strlcpy_to_fixed(s.dev.image_storage.exif_model, model,
                      sizeof(s.dev.image_storage.exif_model));
  dt_strlcpy_to_fixed(s.dev.image_storage.exif_lens, lens,
                      sizeof(s.dev.image_storage.exif_lens));
  s.dev.image_storage.exif_focal_length = focal;
  s.dev.image_storage.exif_aperture = aperture;
  s.dev.image_storage.exif_focus_distance = focus_distance;
  s.dev.image_storage.exif_crop = crop;
  dt_iop_lens_params_t d;
  memset(&d, 0, sizeof(d));
  s.self.default_params = &d;
  lens_reload_defaults(&s.self);
  memcpy(out_lens, d.lens, sizeof(d.lens));
  memcpy(out_camera, d.camera, sizeof(d.camera));
  *out_crop = d.crop;
  *out_aperture = d.aperture;
  *out_focal = d.focal;
  *out_scale = d.scale;
  *out_modify_flags = (int)d.modify_flags;
  *out_distance = d.distance;
  *out_target_geom = (int)d.target_geom;
  *out_method = (int)d.method;
  return 0;
}

// Commits one explicit param set (plus the defaults set the unset leg
// falls back to) and reports the committed data with the modifier and
// autoscale probes. `out_autoscale` is -1 when no camera matches.
int oracle_lens_commit(const void *db, int method, int modify_flags, int inverse, float scale,
                       float crop, float focal, float aperture, float distance, int target_geom,
                       const char *camera, const char *lens, int tca_override, float tca_r,
                       float tca_b, float cor_dist_ft, float cor_vig_ft, float cor_ca_r_ft,
                       float cor_ca_b_ft, float scale_md_v1, int md_version, float scale_md,
                       int has_been_set, float v_strength, float v_radius, float v_steepness,
                       int d_method, int d_modify_flags, int d_inverse, float d_scale, float d_crop,
                       float d_focal, float d_aperture, float d_distance, int d_target_geom,
                       const char *d_camera, const char *d_lens, int d_tca_override, float d_tca_r,
                       float d_tca_b, float d_cor_dist_ft, float d_cor_vig_ft, float d_cor_ca_r_ft,
                       float d_cor_ca_b_ft, float d_scale_md_v1, int d_md_version, float d_scale_md,
                       int d_has_been_set, float d_v_strength, float d_v_radius, float d_v_steepness,
                       int32_t img_flags, int correction, int32_t full_w, int32_t full_h,
                       int *out_method, int *out_modify_flags, uint64_t *out_hash, float *out_v3,
                       int *out_lens_found, int *out_cam_found, float *out_crop, float *out_focal,
                       float *out_aperture, float *out_distance, int *out_target_geom,
                       int *out_do_nan, int *out_tca_override, int *out_mods_done,
                       float *out_autoscale)
{
  if(!db || !camera || !lens || !d_camera || !d_lens || !out_method || !out_modify_flags
     || !out_hash || !out_v3 || !out_lens_found || !out_cam_found || !out_crop || !out_focal
     || !out_aperture || !out_distance || !out_target_geom || !out_do_nan || !out_tca_override
     || !out_mods_done || !out_autoscale)
    return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p, dp;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  lens_fill_params(&dp, d_method, d_modify_flags, d_inverse, d_scale, d_crop, d_focal, d_aperture,
                   d_distance, d_target_geom, d_camera, d_lens, d_tca_override, d_tca_r, d_tca_b,
                   d_cor_dist_ft, d_cor_vig_ft, d_cor_ca_r_ft, d_cor_ca_b_ft, d_scale_md_v1,
                   d_md_version, d_scale_md, d_has_been_set, d_v_strength, d_v_radius,
                   d_v_steepness);
  s.self.default_params = &dp;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  const dt_iop_lens_data_t *d = (const dt_iop_lens_data_t *)s.piece.data;
  const dt_iop_lens_params_t *eff = has_been_set ? &p : &dp;
  *out_method = d->method;
  *out_modify_flags = d->modify_flags;
  *out_hash = d->params_hash;
  out_v3[0] = d->v_strength;
  out_v3[1] = d->v_radius;
  out_v3[2] = d->v_steepness;
  *out_lens_found = (d->lens && d->lens->Maker) ? 1 : 0;
  *out_crop = d->crop;
  *out_focal = d->focal;
  *out_aperture = d->aperture;
  *out_distance = d->distance;
  *out_target_geom = (int)d->target_geom;
  *out_do_nan = d->do_nan_checks ? 1 : 0;
  *out_tca_override = d->tca_override ? 1 : 0;
  *out_mods_done = lens_probe_mods(d, full_w, full_h);
  lens_probe_autoscale(&s, eff, out_cam_found, out_autoscale);
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// Runs verbatim init/commit/process over one RGBA float tile with separate
// input/output ROIs, reporting the modifier/autoscale probes, the two grid
// steps (-1 when the grids were released or never built), and the
// resampling filter id. `params` doubles as `default_params`: the unset leg
// still runs its verbatim branch, with defaults aliasing params.
int oracle_lens_run(const void *db, int method, int modify_flags, int inverse, float scale,
                    float crop, float focal, float aperture, float distance, int target_geom,
                    const char *camera, const char *lens, int tca_override, float tca_r,
                    float tca_b, float cor_dist_ft, float cor_vig_ft, float cor_ca_r_ft,
                    float cor_ca_b_ft, float scale_md_v1, int md_version, float scale_md,
                    int has_been_set, float v_strength, float v_radius, float v_steepness,
                    int32_t img_flags, int correction, int32_t full_w, int32_t full_h,
                    int rin_x, int rin_y, int rin_w, int rin_h, float rin_scale, int rout_x,
                    int rout_y, int rout_w, int rout_h, float rout_scale, const float *in,
                    float *out, int *out_mods_done, float *out_autoscale, int *out_grid_coords,
                    int *out_grid_vig, int *out_filter_id)
{
  if(!db || !camera || !lens || !in || !out || !out_mods_done || !out_autoscale || !out_grid_coords
     || !out_grid_vig || !out_filter_id)
    return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  dt_iop_roi_t roi_in = { rin_x, rin_y, rin_w, rin_h, rin_scale };
  dt_iop_roi_t roi_out = { rout_x, rout_y, rout_w, rout_h, rout_scale };
  lens_process(&s.self, &s.piece, in, out, &roi_in, &roi_out);
  const dt_iop_lens_data_t *d = (const dt_iop_lens_data_t *)s.piece.data;
  *out_mods_done = lens_probe_mods(d, full_w, full_h);
  int cam_found = 0;
  lens_probe_autoscale(&s, &p, &cam_found, out_autoscale);
  if(d->grid_cache)
  {
    *out_grid_coords = d->grid_cache->coords.step;
    *out_grid_vig = d->grid_cache->vig.step;
  }
  else
  {
    *out_grid_coords = -1;
    *out_grid_vig = -1;
  }
  *out_filter_id =
      (int)dt_interpolation_new(DT_INTERPOLATION_USERPREF_WARP)->id;
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// Verbatim `modify_roi_in` over one output ROI at committed params.
int oracle_lens_roi_in(const void *db, int method, int modify_flags, int inverse, float scale,
                       float crop, float focal, float aperture, float distance, int target_geom,
                       const char *camera, const char *lens, int tca_override, float tca_r,
                       float tca_b, float cor_dist_ft, float cor_vig_ft, float cor_ca_r_ft,
                       float cor_ca_b_ft, float scale_md_v1, int md_version, float scale_md,
                       int has_been_set, float v_strength, float v_radius, float v_steepness,
                       int32_t img_flags, int correction, int32_t full_w, int32_t full_h,
                       int rout_x, int rout_y, int rout_w, int rout_h, float rout_scale,
                       int *out_x, int *out_y, int *out_w, int *out_h)
{
  if(!db || !camera || !lens || !out_x || !out_y || !out_w || !out_h) return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  dt_iop_roi_t roi_out = { rout_x, rout_y, rout_w, rout_h, rout_scale };
  dt_iop_roi_t roi_in;
  lens_modify_roi_in(&s.self, &s.piece, &roi_out, &roi_in);
  *out_x = roi_in.x;
  *out_y = roi_in.y;
  *out_w = roi_in.width;
  *out_h = roi_in.height;
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// Verbatim `tiling_callback`, answering the five written fields
// (factor, maxbuf, overhead, overlap, align).
int oracle_lens_tiling(const void *db, int method, int modify_flags, int inverse, float scale,
                       float crop, float focal, float aperture, float distance, int target_geom,
                       const char *camera, const char *lens, int tca_override, float tca_r,
                       float tca_b, float cor_dist_ft, float cor_vig_ft, float cor_ca_r_ft,
                       float cor_ca_b_ft, float scale_md_v1, int md_version, float scale_md,
                       int has_been_set, float v_strength, float v_radius, float v_steepness,
                       int32_t img_flags, int correction, int32_t full_w, int32_t full_h,
                       float *out5)
{
  if(!db || !camera || !lens || !out5) return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  dt_iop_roi_t roi = { 0, 0, full_w, full_h, 1.0f };
  dt_develop_tiling_t tiling;
  memset(&tiling, 0, sizeof(tiling));
  lens_tiling_callback(&s.self, &s.piece, &roi, &roi, &tiling);
  out5[0] = tiling.factor;
  out5[1] = tiling.maxbuf;
  out5[2] = (float)tiling.overhead;
  out5[3] = (float)tiling.overlap;
  out5[4] = (float)tiling.align;
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// Verbatim `distort_transform` (`back` zero) or `distort_backtransform`
// over `n` xy points, transformed in place; the return value reports
// whether the transform ran (FALSE on the bypass/mismatch legs).
int oracle_lens_distort(const void *db, int method, int modify_flags, int inverse, float scale,
                        float crop, float focal, float aperture, float distance, int target_geom,
                        const char *camera, const char *lens, int tca_override, float tca_r,
                        float tca_b, float cor_dist_ft, float cor_vig_ft, float cor_ca_r_ft,
                        float cor_ca_b_ft, float scale_md_v1, int md_version, float scale_md,
                        int has_been_set, float v_strength, float v_radius, float v_steepness,
                        int32_t img_flags, int correction, int32_t full_w, int32_t full_h, int back,
                        float *pts, int n, int *out_ran)
{
  if(!db || !camera || !lens || !pts || !out_ran) return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  gboolean ran = back ? lens_distort_backtransform(&s.self, &s.piece, pts, (size_t)n)
                      : lens_distort_transform(&s.self, &s.piece, pts, (size_t)n);
  *out_ran = ran ? 1 : 0;
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// Verbatim `distort_mask` over single-channel planes with the resampling
// filter probe.
int oracle_lens_distort_mask(const void *db, int method, int modify_flags, int inverse,
                             float scale, float crop, float focal, float aperture, float distance,
                             int target_geom, const char *camera, const char *lens,
                             int tca_override, float tca_r, float tca_b, float cor_dist_ft,
                             float cor_vig_ft, float cor_ca_r_ft, float cor_ca_b_ft,
                             float scale_md_v1, int md_version, float scale_md, int has_been_set,
                             float v_strength, float v_radius, float v_steepness, int32_t img_flags,
                             int correction, int32_t full_w, int32_t full_h, int rin_x, int rin_y,
                             int rin_w, int rin_h, float rin_scale, int rout_x, int rout_y,
                             int rout_w, int rout_h, float rout_scale, const float *in, float *out,
                             int *out_filter_id)
{
  if(!db || !camera || !lens || !in || !out || !out_filter_id) return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  dt_iop_roi_t roi_in = { rin_x, rin_y, rin_w, rin_h, rin_scale };
  dt_iop_roi_t roi_out = { rout_x, rout_y, rout_w, rout_h, rout_scale };
  lens_distort_mask(&s.self, &s.piece, in, out, &roi_in, &roi_out);
  *out_filter_id =
      (int)dt_interpolation_new(DT_INTERPOLATION_USERPREF_WARP)->id;
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return 0;
}

// B8-4b: verbatim `default_process_tiling` over the lens callbacks. The
// tiling TU owns the function; this entry only builds the module/piece and
// hands them over.
static int lens_tiling_flags(void)
{
  return (1 << 4) | (1 << 6); // IOP_FLAGS_ALLOW_TILING | TILING_FULL_ROI
}

static void lens_tiling_output_format(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                                      dt_dev_pixelpipe_iop_t *piece,
                                      dt_iop_buffer_dsc_t *dsc)
{
  (void)self;
  (void)pipe;
  (void)piece;
  dsc->channels = 4;
  dsc->datatype = TYPE_FLOAT;
}

int oracle_lens_tiling_run(const void *db, int method, int modify_flags, int inverse,
                           float scale, float crop, float focal, float aperture, float distance,
                           int target_geom, const char *camera, const char *lens,
                           int tca_override, float tca_r, float tca_b, float cor_dist_ft,
                           float cor_vig_ft, float cor_ca_r_ft, float cor_ca_b_ft,
                           float scale_md_v1, int md_version, float scale_md, int has_been_set,
                           float v_strength, float v_radius, float v_steepness, int32_t img_flags,
                           int correction, int32_t full_w, int32_t full_h, int rin_x, int rin_y,
                           int rin_w, int rin_h, float rin_scale, int rout_x, int rout_y,
                           int rout_w, int rout_h, float rout_scale, const float *in, float *out,
                           size_t available, size_t singlebuffer, oracle_tile *tiles,
                           int tiles_cap, int *tiles_n, float *processed_maximum, int *nm_iters,
                           int *fell_back)
{
  if(!db || !camera || !lens || !in || !out || !tiles_n || !processed_maximum || !nm_iters
     || !fell_back)
    return 1;
  lens_stage_t s;
  lens_stage_init(&s, (void *)db, full_w, full_h, img_flags, correction);
  dt_iop_lens_params_t p;
  lens_fill_params(&p, method, modify_flags, inverse, scale, crop, focal, aperture, distance,
                   target_geom, camera, lens, tca_override, tca_r, tca_b, cor_dist_ft, cor_vig_ft,
                   cor_ca_r_ft, cor_ca_b_ft, scale_md_v1, md_version, scale_md, has_been_set,
                   v_strength, v_radius, v_steepness);
  s.self.default_params = &p;
  lens_init_pipe(&s.self, &s.pipe, &s.piece);
  lens_commit_params(&s.self, (dt_iop_params_t *)&p, &s.pipe, &s.piece);
  s.self.process = lens_process;
  s.self.modify_roi_in = lens_modify_roi_in;
  s.self.tiling_callback = lens_tiling_callback;
  s.self.output_format = lens_tiling_output_format;
  s.self.input_colorspace = oracle_tiling_rgb_colorspace;
  s.self.default_colorspace = oracle_tiling_rgb_colorspace;
  s.self.flags = lens_tiling_flags;
  s.piece.iwidth = full_w;
  s.piece.iheight = full_h;
  for(int k = 0; k < 4; k++) s.pipe.dsc.processed_maximum[k] = 1.0f;
  const oracle_roi ri = { rin_x, rin_y, rin_w, rin_h, rin_scale };
  const oracle_roi ro = { rout_x, rout_y, rout_w, rout_h, rout_scale };
  const int rc = oracle_tiling_execute(&s.self, &s.piece, in, out, &ri, &ro, 16, available,
                                       singlebuffer, tiles, tiles_cap, tiles_n,
                                       processed_maximum, nm_iters, fell_back);
  lens_cleanup_pipe(&s.self, &s.pipe, &s.piece);
  return rc;
}

} // extern "C"
