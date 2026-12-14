// SPDX-License-Identifier: GPL-3.0-or-later
// Stubs for pure interfaces the verbatim fragments call: allocation-free,
// logic-free. Each states what upstream symbol it stands in for. Behavior
// differences (if any) are listed in README.md "Behavior stubs".
#include "dt_shim.h"

#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "highlights_simd.inc" // DT_CACHELINE_BYTES for dt_alloc_aligned below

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
// Oracle: the opposed GUI cache it keys is never read with a NULL GUI
// struct, so this value never surfaces; constant 0 keeps the hash
// well-defined.
dt_hash_t dt_dev_pixelpipe_piece_hash(dt_dev_pixelpipe_iop_t *piece, const dt_iop_roi_t *roi,
                                      gboolean include)
{
  (void)piece;
  (void)roi;
  (void)include;
  return 0;
}

// Upstream dt_iop_clip_and_zoom_roi: ROI zoom for non-mosaic buffers.
// Oracle: verbatim now (the finalscale TU defines it from `clip_zoom.inc`;
// the old aborting stub retired with B6-1). Mosaic callers still never
// reach it (highlights sits on `filters == 0` legs, demosaic on `!direct`
// with identical shapes).

// Upstream dt_iop_is_raster_mask_used: mask-broadcast gate. Oracle:
// always FALSE (no blending here), so the mask legs never run.
gboolean dt_iop_is_raster_mask_used(const dt_iop_module_t *module, const dt_mask_id_t id)
{
  (void)module;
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

// Upstream dt_image_altered: history-dirt flag. Oracle: unreachable (the
// highlights commit reads it only inside its GUI block, which short-circuits
// on the detached GUI).
gboolean dt_image_altered(const dt_imgid_t imgid)
{
  (void)imgid;
  fprintf(stderr, "oracle: history-dirt query requested, GUI must stay detached\n");
  abort();
}
// Debug-dump switch: NULL, so the laplacian PFM-dump legs never run; the
// demosaic tiling report stays silent behind `unmuted = 0`. `develop` stays
// NULL at rest: every chain run points it at its own dev before commits,
// and finalscale's gui-fullpipe gate dereferences it there.
// `plugin_threadsafe` starts statically initialized: the verbatim lens
// fragments lock it around every lensfun database access.
dt_darktable_t darktable = { NULL, NULL, 0, NULL, { PTHREAD_MUTEX_INITIALIZER }, { 0 } };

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
// Upstream dt_get_available_mem: free host memory. Oracle: fixed 8 GiB, so
// the demosaic tiling check always answers untiled (test tiles are
// kilobytes; upstream would answer the same at this budget).
size_t dt_get_available_mem(void)
{
  return (size_t)8 << 30;
}

// Upstream dt_opencl_get_device_available: free OpenCL memory. Oracle:
// unreachable (every run takes the CPU tiling branch).
uint64_t dt_opencl_get_device_available(const int devid)
{
  (void)devid;
  fprintf(stderr, "oracle: OpenCL memory query requested, runs must stay on CPU\n");
  abort();
}

// Upstream dt_dev_clear_scharr_mask: detail-mask reset. Oracle: no-op (the
// chain pins want_detail_mask = 0, so no mask state exists).
void dt_dev_clear_scharr_mask(dt_dev_pixelpipe_t *pipe)
{
  (void)pipe;
}

// Upstream mipmap/conf quality legs: oracle answers full quality (the
// matching size outranks the minimum), so demosaic always runs full scale.
dt_mipmap_size_t dt_mipmap_cache_get_matching_size(const int32_t width, const int32_t height)
{
  (void)width;
  (void)height;
  return DT_MIPMAP_FULL;
}

dt_mipmap_size_t dt_mipmap_cache_get_min_mip_from_pref(const char *value)
{
  (void)value;
  return DT_MIPMAP_0;
}

const char *dt_conf_get_string_const(const char *name)
{
  if(!strcmp(name, "plugins/lighttable/export/pixel_interpolator"))
    return oracle_interpolator_pref;
  (void)name;
  return "";
}

// ashift's reload_defaults reads the autocrop combo (a GUI preference); the
// oracle chain never crops automatically, so 1 ("largest area") is enough.
int dt_conf_get_int(const char *name)
{
  if(!strcmp(name, "plugins/darkroom/ashift/autocrop_value")) return 1;
  return 0;
}

// Display name for log-gated branches (`self->name()`); silent logs never
// show it.
const char *oracle_module_name(void)
{
  return "oracle";
}

// Interpolator preference (`dt_interpolation_new` reads it): set per call
// by the resample entry points, so each test picks its filter explicitly.
const char *oracle_interpolator_pref = "lanczos3";

void oracle_set_interpolator_pref(const char *name)
{
  oracle_interpolator_pref = name;
}

// Upstream amaze_demosaic: the AMaZE CPU path (amaze.cc). Oracle:
// unreachable (the AMAZE arm is never selected here).
void amaze_demosaic(const float *const in, float *out, const int width, const int height,
                    const uint32_t filters, const float procmin)
{
  (void)in;
  (void)out;
  (void)width;
  (void)height;
  (void)filters;
  (void)procmin;
  fprintf(stderr, "oracle: AMaZE requested, the arm stays unselected\n");
  abort();
}

// Upstream approximated-zoom legs: unreachable (the oracle always demosaics
// full scale, never the zoom shortcut).
void dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f(float *out, const float *const in,
                                                            const struct dt_iop_roi_t *const roi_out,
                                                            const struct dt_iop_roi_t *const roi_in,
                                                            const int32_t out_stride,
                                                            const int32_t in_stride)
{
  (void)out;
  (void)in;
  (void)roi_out;
  (void)roi_in;
  (void)out_stride;
  (void)in_stride;
  fprintf(stderr, "oracle: demosaic zoom shortcut requested, runs must stay full scale\n");
  abort();
}

void dt_iop_clip_and_zoom_demosaic_half_size_f(float *out, const float *const in,
                                               const struct dt_iop_roi_t *const roi_out,
                                               const struct dt_iop_roi_t *const roi_in,
                                               const int32_t out_stride, const int32_t in_stride,
                                               const uint32_t filters)
{
  (void)out;
  (void)in;
  (void)roi_out;
  (void)roi_in;
  (void)out_stride;
  (void)in_stride;
  (void)filters;
  fprintf(stderr, "oracle: demosaic zoom shortcut requested, runs must stay full scale\n");
  abort();
}

void dt_iop_clip_and_zoom_demosaic_third_size_xtrans_f(float *out, const float *const in,
                                                       const struct dt_iop_roi_t *const roi_out,
                                                       const struct dt_iop_roi_t *const roi_in,
                                                       const int32_t out_stride,
                                                       const int32_t in_stride,
                                                       const uint8_t (*const xtrans)[6])
{
  (void)out;
  (void)in;
  (void)roi_out;
  (void)roi_in;
  (void)out_stride;
  (void)in_stride;
  (void)xtrans;
  fprintf(stderr, "oracle: demosaic zoom shortcut requested, runs must stay full scale\n");
  abort();
}

// Upstream 4-Bayer CYGM leg: unreachable (no oracle run carries the
// 4-Bayer flag). (The matrix leg lives verbatim in the temperature TU.)
void dt_colorspaces_cygm_to_rgb(float *out, const int num, const double CAM_to_RGB[3][4])
{
  (void)out;
  (void)num;
  (void)CAM_to_RGB;
  fprintf(stderr, "oracle: 4-Bayer color leg requested, runs must stay 3-color\n");
  abort();
}

// --- UP1 colorin stubs (2026-12-02): pure interfaces, zero upstream logic ---
// Upstream dt_image_cache_read_release: unlock a read lock. Oracle: no lock.
void dt_image_cache_read_release(dt_image_t *img)
{
  (void)img;
}

// --- B8-2 exposure stubs: test-controlled cache/workflow answers ---
// Thread-local: parallel test threads run entries concurrently, and each
// call only ever reads what its own thread set.
_Thread_local uint8_t *oracle_raw_buffer = NULL;
_Thread_local int oracle_scene_referred = 0;
_Thread_local int oracle_first_instance = 0;

void oracle_set_raw_buffer(uint8_t *buf)
{
  oracle_raw_buffer = buf;
}

void oracle_set_scene_referred(int value)
{
  oracle_scene_referred = value;
}

void oracle_set_first_instance(int value)
{
  oracle_first_instance = value;
}

// Upstream dt_mipmap_cache_get: locks the requested mipmap buffer.
// Oracle: hands the test's raw buffer straight over (the exposure entry
// sets it per call); size and flags are the FULL/BLOCKING constants.
void dt_mipmap_cache_get(dt_mipmap_buffer_t *buf, dt_imgid_t imgid, dt_mipmap_size_t mip,
                         int flags, char mode)
{
  (void)imgid;
  (void)mip;
  (void)flags;
  (void)mode;
  buf->buf = oracle_raw_buffer;
}

// Upstream dt_mipmap_cache_release: drops the lock. Oracle: nothing locked.
void dt_mipmap_cache_release(dt_mipmap_buffer_t *buf)
{
  (void)buf;
}

// Upstream dt_is_scene_referred: workflow preference lookup. Oracle: the
// test's answer (the exposure entry sets it per call).
gboolean dt_is_scene_referred(void)
{
  return oracle_scene_referred;
}

// Upstream dt_iop_is_first_instance: chain-order scan. Oracle: the test's
// answer (the exposure entry sets it per call).
gboolean dt_iop_is_first_instance(GList *modules, const dt_iop_module_t *module)
{
  (void)modules;
  (void)module;
  return oracle_first_instance;
}

// Upstream dt_bauhaus_toggle_set_default: widget default marker. Oracle:
// unreachable (reload_defaults only calls it behind `if(gui_data)`, and
// gui_data is always NULL here).
void dt_bauhaus_toggle_set_default(GtkWidget *widget, const gboolean def)
{
  (void)widget;
  (void)def;
  fprintf(stderr, "oracle: bauhaus reached, gui_data must be NULL\n");
  abort();
}

// glib g_idle_add: main-loop callback enqueue. Oracle: unreachable (the
// process setup only calls it behind `if(gui_data && preview)`, and
// gui_data is always NULL here).
unsigned int g_idle_add(void *function, void *data)
{
  (void)function;
  (void)data;
  fprintf(stderr, "oracle: idle callback requested, gui_data must be NULL\n");
  abort();
}

// glib g_file_test: regular-file predicate, answered from access(2). The
// registry holds real ICC paths in these runs, so the FILE profile survives
// the same check upstream makes.
gboolean g_file_test(const char *filename, int test)
{
  (void)test;
  return filename && access(filename, R_OK) == 0;
}

// glib g_list_append: append one node, return the (new) head.
static GList *g_list_alloc(void *data)
{
  GList *node = calloc(1, sizeof(*node));
  if(node) node->data = data;
  return node;
}
GList *g_list_append(GList *list, void *data)
{
  GList *node = g_list_alloc(data);
  if(!node) return list;
  if(!list) return node;
  GList *tail = list;
  while(tail->next) tail = tail->next;
  tail->next = node;
  node->prev = tail;
  return list;
}
void g_list_free(GList *list)
{
  while(list)
  {
    GList *next = list->next;
    free(list);
    list = next;
  }
}

// Upstream dt_iop_have_required_input_format: refuses mismatched buffers and
// logs. Oracle: every colorin run hands it 4 channels, so TRUE is exact.
gboolean dt_iop_have_required_input_format(const int required_ch, struct dt_iop_module_t *self,
                                           const int colors, const void *const ivoid,
                                           void *const ovoid, const dt_iop_roi_t *const roi_in,
                                           const dt_iop_roi_t *const roi_out)
{
  (void)self;
  (void)ivoid;
  (void)ovoid;
  (void)roi_in;
  (void)roi_out;
  return colors == required_ch;
}

// Upstream dt_colorspaces_get_name: display name for logs/toasts. Oracle:
// logs are silent, so the file name (or an empty string) suffices.
const char *dt_colorspaces_get_name(dt_colorspaces_color_profile_type_t type,
                                    const char *filename)
{
  (void)type;
  return filename ? filename : "";
}

// Upstream dt_ioppr_set_pipe_input_profile_info: records input descriptors
// and rewrites the image colorspace when the profile class changes. Oracle:
// nothing downstream reads them in these runs; the matrix arument is unused.
dt_iop_order_iccprofile_info_t *dt_ioppr_set_pipe_input_profile_info(
    dt_develop_t *dev, dt_dev_pixelpipe_t *pipe, dt_colorspaces_color_profile_type_t type,
    const char *filename, const int intent, const dt_colormatrix_t matrix_in)
{
  (void)dev;
  (void)pipe;
  (void)type;
  (void)filename;
  (void)intent;
  (void)matrix_in;
  return NULL;
}

// HDR transfer decode/encode (`src/common/hdr-transfer.h`): unreachable —
// the registry holds no PQ/HLG profile (dt_colorspaces_hdr_transfer answers
// NONE for every entry), so the HDR branches never run.
void dt_hdr_decode(float *const pixel, const int hdr_transfer)
{
  (void)pixel;
  (void)hdr_transfer;
  abort();
}
void dt_hdr_encode(float *const pixel, const int hdr_transfer)
{
  (void)pixel;
  (void)hdr_transfer;
  abort();
}

// glib g_strlcpy: bounded copy, returns the source length. Only the 512-byte
// profile file names go through it, where truncation is what upstream does.
size_t g_strlcpy(char *dst, const char *src, size_t size)
{
  const size_t len = strlen(src);
  if(size)
  {
    const size_t n = len < size - 1 ? len : size - 1;
    memcpy(dst, src, n);
    dst[n] = '\0';
  }
  return len;
}

// Order lookup (`src/common/iop_order.c`): the overexposed oracle TU pins
// its module past colorout, so "colorin" and "colorout" both sort below
// `INT_MAX`. Only those two names arrive here.
int dt_ioppr_get_iop_order(GList *list, const char *op, int multi_priority)
{
  (void)list;
  (void)multi_priority;
  if(op && strcmp(op, "colorout") == 0) return INT_MAX - 1;
  return INT_MAX - 2;
}

// Flush-zero helpers (`src/common/darktable.h:1160-1171`): SSE2-only upstream;
// this build has no SSE2 path (AArch64), so both are no-ops like the
// upstream `#else` leg.
unsigned int dt_mm_enable_flush_zero(void)
{
  return 0;
}
void dt_mm_restore_flush_zero(const unsigned int mode)
{
  (void)mode;
}

// Alpha copy (`src/develop/imageop_math.h:149`): unreachable — the pipe's
// `mask_display` stays 0, so the gated call never runs.
void dt_iop_alpha_copy(const void *const ivoid, void *const ovoid, const int width,
                       const int height)
{
  (void)ivoid;
  (void)ovoid;
  (void)width;
  (void)height;
  abort();
}

// Aligned allocation (`src/common/darktable.c:2971`): same shape as
// upstream (round up to `DT_CACHELINE_BYTES`, `posix_memalign`, NULL on
// failure) but zeroed on success — uninitialized memory reads as zero
// (README "Uninitialized memory reads as zero"). B8-3b retired the
// verbatim `highlights_aligned.inc` for these two stubs.
void *dt_alloc_aligned(const size_t size)
{
  const size_t alignment = DT_CACHELINE_BYTES;
  const size_t aligned_size = dt_round_size(size, alignment);
  void *ptr = NULL;
  if(posix_memalign(&ptr, alignment, aligned_size)) return NULL;
  // A zero-byte request may legally return NULL from posix_memalign; do not
  // memset a null pointer.
  if(ptr == NULL) return NULL;
  memset(ptr, 0, aligned_size);
  return ptr;
}

// Size rounding (`src/common/darktable.c:2995`): same arithmetic as
// upstream (round up to a multiple of `alignment`).
size_t dt_round_size(const size_t size, const size_t alignment)
{
  // Round the size of a buffer to the closest higher multiple
  return ((size % alignment) == 0) ? size : ((size - 1) / alignment + 1) * alignment;
}
// Module skip by user flags (`src/develop/imageop.c`, called only by
// `_skip_piece_on_tags`): no module is ever user-skipped here; FALSE, so the
// dims probe's skip predicate reduces to enabled/order (set explicitly).
gboolean dt_iop_module_is_skipped(struct dt_develop_t *dev, struct dt_iop_module_t *module)
{
  (void)dev;
  (void)module;
  return FALSE;
}

// Module focus (`src/develop/imageop.c:2875-2882` @ 932be3daa): FALSE —
// upstream returns FALSE whenever `gui_attached` is unset, and the oracle
// dev is zeroed, so this equals the upstream value on every oracle run.
// The verbatim crop commit calls it for the basic-pipe focus shortcut.
gboolean dt_iop_has_focus(const struct dt_iop_module_t *module)
{
  (void)module;
  return FALSE;
}

// Roi-out-modified predicate (`src/develop/imageop.c:4721`): value never
// read — `darktable.unmuted` is 0, so the dims debug gate short-circuits
// before calling it. Present only to satisfy the verbatim link.
gboolean dt_iop_module_modifies_roi_out(const struct dt_iop_module_t *module)
{
  (void)module;
  return FALSE;
}

// Module default init (`imageop.c` @ 932be3daa): allocates blendop defaults
// upstream; here a no-op (the rgbcurve probe pre-points `default_params` at
// its own stack struct, the only state `init` reads).
void dt_iop_default_init(dt_iop_module_t *self)
{
  (void)self;
}
