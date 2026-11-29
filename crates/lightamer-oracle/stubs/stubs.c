// SPDX-License-Identifier: GPL-3.0-or-later
// Stubs for pure interfaces the verbatim fragments call: allocation-free,
// logic-free. Each states what upstream symbol it stands in for. Behavior
// differences (if any) are listed in README.md "Behavior stubs".
#include "dt_shim.h"

#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>

// Thread-local: parallel test threads run the chain concurrently, and each
// call only ever touches its own stack image.
_Thread_local dt_image_t *oracle_active_image = NULL;

// Upstream dt_image_cache_get: returns the image from the mipmap cache.
// Oracle: the chain registers its working image; the returned pointer lets
// _image_set_rawcrops land p_width/p_height on it, like upstream's
// image_storage fast path. The database write has no observer here.
dt_image_t *dt_image_cache_get(dt_imgid_t imgid, int mode)
{
  (void)imgid;
  (void)mode;
  return oracle_active_image;
}

// Upstream dt_image_cache_write_release: unlocks + schedules a DB write.
// Oracle: nothing to unlock, nowhere to write.
void dt_image_cache_write_release(dt_image_t *img, int mode)
{
  (void)img;
  (void)mode;
}

// Upstream dt_print: leveled log. Oracle: silent (tests use valid params;
// trouble paths would abort visibly elsewhere first).
void dt_print(int level, const char *fmt, ...)
{
  (void)level;
  (void)fmt;
}

// Upstream dt_iop_set_module_trouble_message: GUI warning badge. Oracle: no GUI.
void dt_iop_set_module_trouble_message(dt_iop_module_t *self, const char *msg,
                                       const char *tooltip, const char *name)
{
  (void)self;
  (void)msg;
  (void)tooltip;
  (void)name;
}

// Upstream dt_dev_write_scharr_mask: detail mask for masked modules.
// Oracle: unreachable by construction (the chain pins want_detail_mask = 0,
// and process is the only caller).
int dt_dev_write_scharr_mask(dt_dev_pixelpipe_iop_t *piece, float *out,
                             const dt_iop_roi_t *roi_out, gboolean detail)
{
  (void)piece;
  (void)out;
  (void)roi_out;
  (void)detail;
  fprintf(stderr, "oracle: scharr mask requested, want_detail_mask must be 0\n");
  abort();
}

// glib g_list_length: NULL walks zero steps, matching glib.
unsigned int g_list_length(GList *list)
{
  unsigned int n = 0;
  while(list)
  {
    n++;
    list = list->next;
  }
  return n;
}

// glib g_list_nth_data: NULL/out-of-range yields NULL, matching glib.
void *g_list_nth_data(GList *list, unsigned int n)
{
  while(list && n--)
    list = list->next;
  return list ? list->data : NULL;
}

// gtk gtk_stack_set_visible_child_name: unreachable (widget is always NULL,
// guarded by `if(self->widget)` in reload_defaults).
void gtk_stack_set_visible_child_name(void *stack, const char *name)
{
  (void)stack;
  (void)name;
  fprintf(stderr, "oracle: gtk reached, widget must be NULL\n");
  abort();
}

// Upstream dt_iop_image_copy_by_size (imagebuf.h:89-99): documents a copy
// and parallelizes it past a threshold; bytes out equal bytes in either
// way. Oracle: the same copy, serial (no OpenMP here, like DT_OMP_FOR).
void dt_iop_image_copy_by_size(float *const out, const float *const in, const size_t width,
                               const size_t height, const size_t ch)
{
  memcpy(out, in, width * height * ch * sizeof(float));
}

// Upstream dt_control_log: GUI toast. Oracle: silent, like dt_print.
void dt_control_log(const char *msg, ...)
{
  (void)msg;
}

// Upstream dt_wb_presets_count: rows in the preset store. Oracle: the store
// (GUI menu data) stays out, so zero; `_find_coeffs` skips straight to the
// hardcoded fallback, which is exactly the camera-less path compared.
int dt_wb_presets_count(void)
{
  return 0;
}

// Upstream dt_wb_preset: k-th store row. Oracle: unreachable (the count
// above is zero, and both callers loop under it).
dt_wb_data *dt_wb_preset(const int k)
{
  (void)k;
  fprintf(stderr, "oracle: wb preset requested, count must be 0\n");
  abort();
}

// glib g_str_has_suffix: same semantics (NULL-safe FALSE, empty suffix
// TRUE), so `_ignore_missing_wb` reads what upstream reads.
int g_str_has_suffix(const char *str, const char *suffix)
{
  if(!str || !suffix) return FALSE;
  const size_t str_len = strlen(str);
  const size_t suffix_len = strlen(suffix);
  if(suffix_len > str_len) return FALSE;
  return strcmp(str + str_len - suffix_len, suffix) == 0 ? TRUE : FALSE;
}
// Upstream dt_dev_pixelpipe_piece_hash: cache key over the pipe history.
// Oracle: the opposed cache resets before every run (see
// `oracle_highlights_reset_opp_cache`), so the recompute path always runs
// and this value never surfaces; constant 0 keeps the hash well-defined.
dt_hash_t dt_dev_pixelpipe_piece_hash(dt_dev_pixelpipe_iop_t *piece, const dt_iop_roi_t *roi,
                                      gboolean include)
{
  (void)piece;
  (void)roi;
  (void)include;
  return 0;
}

// Upstream dt_iop_clip_and_zoom_roi: ROI zoom for non-mosaic buffers.
// Oracle: unreachable (mosaic runs only; the three call sites all sit on
// `filters == 0` legs).
void dt_iop_clip_and_zoom_roi(float *out, const float *const in,
                              const struct dt_iop_roi_t *const roi_out,
                              const struct dt_iop_roi_t *const roi_in)
{
  (void)out;
  (void)in;
  (void)roi_out;
  (void)roi_in;
  fprintf(stderr, "oracle: roi zoom requested, runs must stay mosaic\n");
  abort();
}

// Upstream dt_iop_piece_is_raster_mask_used: mask-broadcast gate. Oracle:
// always FALSE (no blending here), so the mask legs never run.
gboolean dt_iop_piece_is_raster_mask_used(const struct dt_dev_pixelpipe_iop_t *piece,
                                          const dt_mask_id_t id)
{
  (void)piece;
  (void)id;
  return FALSE;
}

// Upstream dt_iop_piece_set_raster / dt_iop_piece_clear_raster: mask
// broadcast. Oracle: no-ops (paired with the FALSE gate above).
void dt_iop_piece_set_raster(struct dt_dev_pixelpipe_iop_t *piece, float *mask,
                             const dt_iop_roi_t *const roi_in,
                             const dt_iop_roi_t *const roi_out)
{
  (void)piece;
  (void)mask;
  (void)roi_in;
  (void)roi_out;
}

void dt_iop_piece_clear_raster(struct dt_dev_pixelpipe_iop_t *piece, float *mask)
{
  (void)piece;
  (void)mask;
}

// Upstream mipmap/config trio: thumbnail quality branch. Oracle: unreachable
// (runs are full/export/preview; `dt_pipe_is_thumb` stays false).
dt_mipmap_size_t dt_mipmap_cache_get_matching_size(const int32_t width, const int32_t height)
{
  (void)width;
  (void)height;
  fprintf(stderr, "oracle: mipmap query requested, runs must stay off-thumbnail\n");
  abort();
}

dt_mipmap_size_t dt_mipmap_cache_get_min_mip_from_pref(const char *value)
{
  (void)value;
  fprintf(stderr, "oracle: mipmap pref requested, runs must stay off-thumbnail\n");
  abort();
}

const char *dt_conf_get_string_const(const char *name)
{
  (void)name;
  fprintf(stderr, "oracle: config read requested, runs must stay off-thumbnail\n");
  abort();
}
// Debug-dump switch: NULL, so the laplacian PFM-dump legs never run.
dt_darktable_t darktable = { NULL };

// Upstream dt_unreachable_codepath: log-and-trap marker. Oracle: abort
// (the box-mean dispatcher only calls it for unsupported channel counts,
// which never arrive here).
void dt_unreachable_codepath(void)
{
  fprintf(stderr, "oracle: unreachable codepath hit\n");
  abort();
}

// Upstream dt_dump_pfm: debug image dump. Oracle: unreachable (the dump
// switch above stays NULL).
void dt_dump_pfm(const char *filename, const void *data, const int width, const int height,
                 const int bpp, const char *modname)
{
  (void)filename;
  (void)data;
  (void)width;
  (void)height;
  (void)bpp;
  (void)modname;
  fprintf(stderr, "oracle: PFM dump requested, dumps stay off\n");
  abort();
}

// Upstream pipe-type name: only feeds the silent segmentation report log.
// Oracle: constant (the string reaches no reader).
const char *dt_dev_pixelpipe_type_to_str(const int pipe_type)
{
  (void)pipe_type;
  return "oracle";
}

// Upstream dt_iop_clear_module_trouble_message: clears the GUI warning badge
// (it just calls the setter with NULLs). Oracle: silent, like the setter.
void dt_iop_clear_module_trouble_message(dt_iop_module_t *self)
{
  (void)self;
}

// Upstream dt_iop_gui_enter/leave_critical_section: GUI mutex. Oracle: no-ops,
// linked but never called (every call site short-circuits on the detached GUI
// or the NULL gui_data first).
void dt_iop_gui_enter_critical_section(dt_iop_module_t *self)
{
  (void)self;
}

void dt_iop_gui_leave_critical_section(dt_iop_module_t *self)
{
  (void)self;
}

// Upstream dt_dng_gain_map_opcode3: the image's OpcodeList3 GainMap, if the
// list holds exactly one supported map. Oracle: always NULL (the shim image
// has no such list; A7R5 ARW carries none), so commit stores NULL and process
// skips the map leg exactly like upstream does on map-less images.
const struct dt_dng_gain_map_t *dt_dng_gain_map_opcode3(const dt_image_t *img)
{
  (void)img;
  return NULL;
}

// Upstream dt_dng_gain_map_apply: multiplies the map into float data.
// Oracle: unreachable (the lookup above always returns NULL).
void dt_dng_gain_map_apply(const struct dt_dng_gain_map_t *gm, const dt_image_t *img,
                           const float *const in, float *const out, const int width,
                           const int height, const float x0, const float y0, const float step)
{
  (void)gm;
  (void)img;
  (void)in;
  (void)out;
  (void)width;
  (void)height;
  (void)x0;
  (void)y0;
  (void)step;
  fprintf(stderr, "oracle: opcode3 gain map apply requested, lookup must be NULL\n");
  abort();
}
