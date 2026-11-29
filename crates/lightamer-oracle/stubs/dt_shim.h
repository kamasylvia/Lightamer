// SPDX-License-Identifier: GPL-3.0-or-later
// Minimal darktable interface for the oracle: only what the verbatim
// fragments touch. Struct layouts are oracle-local (behavior comes from the
// verbatim logic, not from ABI); enumerator VALUES copy upstream with a
// citation each, since predicates compare against them.
#pragma once

#include <assert.h>
#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <stdarg.h>
// --- glib vocabulary (values match glib; only these are used) ---
typedef int gboolean;
#define TRUE 1
#define FALSE 0
typedef int gint; // glib: `gint` is `int` (the wavelets driver returns it)
typedef unsigned int guint; // glib: `guint` is `unsigned int` (the gain-map census counts it)
// Simple MIN/MAX/CLAMP: every extracted call site passes side-effect-free
// arguments, so these evaluate identically to glib's statement-expression
// forms (upstream src/common/darktable.h relies on glib.h).
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define CLAMP(x, low, high) (((x) > (high)) ? (high) : (((x) < (low)) ? (low) : (x)))
// Absolute value (glib `ABS`, same ternary shape as MIN/MAX above): the
// gaussian edge loop passes side-effect-free indices.
#define ABS(a) ((a) >= 0 ? (a) : -(a))

typedef struct _GList GList;
struct _GList
{
  void *data;
  GList *next;
  GList *prev;
};

// --- gettext no-ops (oracle runs the C locale) ---
#define _(String) (String)
#define C_(Context, String) (String)

// --- OpenMP off: matches a no-OpenMP upstream build, where
// DT_OMP_PRAGMA is empty (src/common/darktable.h). Pixel math identical,
// single-threaded.
#define DT_OMP_FOR(clauses)
#define DT_OMP_FOR_SIMD(clauses)
// Capped-thread loop (`src/common/darktable.h:136-139` @ 679d594f5d): empty
// without OpenMP, like the loop macros above (the imagebuf copies use it).
#define DT_OMP_FOR_CAP_THREADS(max_threads, clauses)
// Matches a no-OpenMP upstream build too (`src/common/darktable.h`): the
// SIMD-hint macro expands to nothing, like the loop macros above.
#define DT_OMP_DECLARE_SIMD(...)
// Generic OpenMP pragma (`src/common/darktable.h:125`): empty without
// OpenMP, which drops the whole clause list including `dt_omp_firstprivate`
// (the distance transform is the only verbatim user).
#define DT_OMP_PRAGMA(...)
// Matches a no-OpenMP upstream build too (`src/common/darktable.h:129`):
// `DT_OMP_SIMD` collapses to the empty `DT_OMP_PRAGMA`, like the loop
// macros above (the box-mean templates use it).
#define DT_OMP_SIMD(clauses)
// Alignment hints the laplacian reconstruction passes on its buffers
// (`src/common/darktable.h:189`); the cacheline width arrives via
// `highlights_simd.inc`, included before any use in both TUs.
#define DT_IS_ALIGNED(x) __builtin_assume_aligned(x, DT_CACHELINE_BYTES)
// CPU-dispatch cloning (`src/common/darktable.h:155`): empty off x86, which
// is the branch ARM64 macOS takes upstream (`interpolate_bilinear`).
#define __DT_CLONE_TARGETS__
// Clamp to unit (`src/common/math.h:73`); the one call site passes a
// side-effect-free argument.
#define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
// 2π float (`src/common/math.h:60`, all digits).
#define DT_2PI_F 6.28318530717958647693f
// Image-buffer size vocabulary (`src/common/imagebuf.h:46-60`): what
// `dt_iop_alloc_image_buffers` decodes. Values copied, comments trimmed.
#define DT_IMGSZ_CH_MASK 0x000FFFF
#define DT_IMGSZ_ROI_MASK 0x0100000
#define DT_IMGSZ_OUTPUT 0x0000000
#define DT_IMGSZ_INPUT 0x0100000
#define DT_IMGSZ_PERTHREAD 0x0200000
#define DT_IMGSZ_CLEARBUF 0x0400000
#define DT_IMGSZ_DIM_MASK 0x00F0000
#define DT_IMGSZ_FULL 0x0000000
#define DT_IMGSZ_HEIGHT 0x0010000
#define DT_IMGSZ_WIDTH 0x0020000
#define DT_IMGSZ_LONGEST 0x0030000
// Kahan-summation request bit (`src/common/box_filters.h:29`): the
// laplacian path never sets it (`dt_box_mean` runs plain).
#define BOXFILTER_KAHAN_SUM 0x1000000
// --- gtk vocabulary: widget is always NULL, guarded by `if(self->widget)` ---
typedef void GtkWidget;
typedef void GtkToggleButton;
typedef void GtkLabel;

// Opaque upstream struct, value field of the temperature gui-data type:
// oracle-local size (never read here; only the matrix fields beside it are).
typedef struct
{
  char _opaque[8];
} dt_gui_collapsible_section_t;
#define GTK_STACK(x) ((GtkWidget *)(x))
typedef enum
{
  DT_DEBUG_ALWAYS = 0,
  DT_DEBUG_IMAGEIO = 1 << 18, // src/common/darktable.h:394 (gain-map diagnostics use it)
  DT_DEBUG_PERF = 1 << 4,
  DT_DEBUG_TILING = 1 << 23, // src/common/darktable.h:399 (the demosaic tiling report uses it)
  DT_DEBUG_VERBOSE = 1 << 24, // src/common/darktable.h:400 (same report)
  DT_DEBUG_PIPE = 1 << 25,
} dt_debug_dummy_t;
typedef enum
{
  DT_IMAGE_CACHE_RELAXED = 0
} dt_cache_dummy_t;
typedef enum
{
  DT_SIGNAL_METADATA_UPDATE = 0
} dt_signal_dummy_t;
#define DT_CONTROL_SIGNAL_RAISE(signal) ((void)0)

// --- image flags (values from src/common/image.h dt_image_flags_t) ---
typedef enum
{
  DT_IMAGE_RAW = 64,
  DT_IMAGE_HDR = 128,
  DT_IMAGE_4BAYER = 16384,
  DT_IMAGE_MONOCHROME = 32768,
  DT_IMAGE_S_RAW = 1 << 17,
  DT_IMAGE_MONOCHROME_BAYER = 1 << 19,
} dt_image_flags_subset_t;

// --- colorspace tag (value from src/common/colorspaces.h:45) ---
typedef enum
{
  IOP_CS_RAW = 0,
} dt_colorspace_subset_t;

// --- highlights vocabulary (values from upstream, citations each) ---
typedef uint64_t dt_hash_t; // src/common/darktable.h:808
typedef int32_t dt_mask_id_t; // src/common/darktable.h:181
#define BLEND_RASTER_ID (0) // src/common/darktable.h:184
// Display-passthrough bit (src/develop/pixelpipe.h:89): the oracle pipe
// never sets it (`mask_display` stays 0), so `process` never takes the
// passthrough leg.
#define DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU (16 << 3)
// Display bits (src/develop/pixelpipe.h:73-74): the demosaic GUI-mask block
// names them but never runs here (`gui_attached` stays FALSE).
#define DT_DEV_PIXELPIPE_DISPLAY_NONE 0
#define DT_DEV_PIXELPIPE_DISPLAY_MASK (1 << 0)
// Upstream `dt_print_pipe` is a logging macro (`src/common/darktable.h:531-532`):
// silent here, like `dt_print`.
#define dt_print_pipe(...) ((void)0)
// CPU device id (`src/common/darktable.h:190`): the demosaic gain-map legs
// pass it as the device; the map lookup stays NULL so it never dispatches.
#define DT_DEVICE_CPU -1
// Mebibyte (`src/common/math.h:28`): only feeds the silent demosaic tiling
// report's allmem/avail print.
#define DT_MEGA 1048576lu
// Aligned free (`src/common/darktable.h:676`): plain `free` off Windows and
// off debug builds, which is this build.
#define dt_free_align(A) free(A)
// Mipmap size (`src/common/mipmap_cache.h:28-45`, values copied): the
// thumbnail-quality stubs below compare two fixed rungs of it.
typedef enum
{
  DT_MIPMAP_0 = 0,
  DT_MIPMAP_1,
  DT_MIPMAP_2,
  DT_MIPMAP_3,
  DT_MIPMAP_4,
  DT_MIPMAP_5,
  DT_MIPMAP_6,
  DT_MIPMAP_7,
  DT_MIPMAP_8,
  DT_MIPMAP_9,
  DT_MIPMAP_10,
  DT_MIPMAP_F,
  DT_MIPMAP_FULL,
  DT_MIPMAP_NONE
} dt_mipmap_size_t;

// --- buffer types (order from src/develop/format.h dt_iop_buffer_type_t) ---
typedef enum
{
  TYPE_UNKNOWN,
  TYPE_FLOAT,
  TYPE_UINT16,
} dt_iop_buffer_type_t;

typedef float dt_aligned_pixel_t[4]; // src/common/dttypes.h:60
// White-balance state (`dt_dev_wb_t`, `src/develop/format.h:32-39`): the one
// verbatim struct this shim includes instead of copying, because the pipe
// and chroma structs below embed it by value and every consumer must agree
// on its layout (temperature's commit writes it, the chain bridges it).
#include "temperature_wb_struct.inc"

// --- region of interest (shape from src/develop/pixelpipe.h) ---
typedef struct dt_iop_roi_t
{
  int x, y, width, height;
  float scale;
} dt_iop_roi_t;

// --- chain state (shape from src/develop/format.h:35-64) ---
typedef struct dt_iop_buffer_dsc_t
{
  unsigned int channels;
  dt_iop_buffer_type_t datatype;
  uint32_t filters;
  uint8_t xtrans[6][6];

  struct
  {
    uint16_t raw_black_level;
    uint16_t raw_white_point;
  } rawprepare;

  struct
  {
    gboolean enabled;
    dt_aligned_pixel_t coeffs;
  } temperature;

  dt_aligned_pixel_t processed_maximum;

  int cst;
} dt_iop_buffer_dsc_t;

typedef int32_t dt_imgid_t; // src/common/darktable.h:165
typedef void dt_iop_params_t; // src/develop/pixelpipe.h:120

// --- image facts (subset of dt_image_t, src/common/image.h): exactly the
// fields the extracted fragments read or write ---
typedef struct dt_image_t
{
  int32_t width, height;
  int32_t p_width, p_height;
  int32_t crop_x, crop_y;
  int32_t crop_right, crop_bottom;
  int32_t flags;
  dt_imgid_t id;
  dt_iop_buffer_dsc_t buf_dsc;
  uint16_t raw_black_level_separate[4];
  uint32_t raw_white_point;
  GList *dng_gain_maps;
  dt_aligned_pixel_t wb_coeffs; // as-shot white balance (temperature)
  float adobe_XYZ_to_CAM[4][3]; // rawspeed color matrix, row 3 zero (temperature)
  float d65_color_matrix[9]; // DNG-embedded 3x3, always invalid here (temperature)
  char camera_maker[64]; // always "" here; the preset loop never runs (temperature)
  char camera_model[64]; // same
  char camera_makermodel[128]; // same (`_ignore_missing_wb` only gates logs)
  char filename[256]; // oracle-local size; always "oracle.arw" (log text only)
  int load_status; // always DT_IMAGEIO_OK (log gate only)
  gboolean camera_missing_sample; // always FALSE (log gate only)
  float exif_iso; // EXIF ISO (`src/common/image.h:278`): the demosaic green
                  // equilibration reads it; the chain fills it per run
} dt_image_t;

// Load result (values from `dt_imageio_retval_t`, `src/common/image.h:31-41`):
// only the two success values are ever compared here.
typedef enum
{
  DT_IMAGEIO_OK = 0,
  DT_IMAGEIO_CACHE_FULL = 8,
} dt_imageio_retval_subset_t;

// White-balance preset row (`src/common/wb_presets.h`): the store lookup,
// not the table (the table is GUI menu data and stays out).
typedef struct
{
  const char *make;
  const char *model;
  const char *name;
  int tuning;
  double channels[4];
} dt_wb_data;

// --- pipe, piece, module, dev: fields the fragments touch ---
typedef struct dt_dev_pixelpipe_t
{
  dt_image_t image;
  dt_iop_buffer_dsc_t dsc;
  // Per-pipe white balance, written by temperature's commit via
  // `_wb_from_params` (`src/develop/pixelpipe_hb.h:247-250`); neutral until
  // a temperature stage commits.
  dt_dev_wb_t wb;
  gboolean want_detail_mask;
  int type; // dt_dev_pixelpipe_type_t bits (pipe_type_enum.inc, included by its readers)
  int mask_display; // always 0 here; the passthrough leg never runs (highlights)
  int32_t final_width, final_height; // read only on the thumbnail branch (highlights)
  // Input-buffer size + downscale (`src/develop/pixelpipe_hb.h:168-170`):
  // the chain sets full facts dimensions at scale 1 (no downscaling here),
  // so the segmentation slot budget counts the tile's own pixels.
  int32_t iwidth, iheight;
  float iscale;
  int devid; // OpenCL device id, always 0 here; the demosaic tiling report
             // names it but every oracle run takes the CPU branch
} dt_dev_pixelpipe_t;

typedef struct dt_dev_pixelpipe_iop_t
{
  void *data;
  struct dt_dev_pixelpipe_t *pipe;
  struct dt_iop_module_t *module;
  gboolean enabled;
  float iscale;
  int colors;
  dt_iop_roi_t buf_in;
  gboolean process_tiling_ready;
  dt_iop_buffer_dsc_t dsc_in;
  uint32_t filters; // per-piece CFA, derived by dt_dev_prepare_piece_cfa
  uint8_t xtrans[6][6]; // same, X-Trans table
  gboolean process_cl_ready; // cleared for 4Bayer (temperature commit)
} dt_dev_pixelpipe_iop_t;

// White-balance summary: the old `dev->chroma` fields 5.7.0 highlights'
// opposed and clip legs still read (`develop.h:154-163` at that pin), plus
// the new `wb` member (`develop.h:172-179`) the new temperature commit
// writes beside them. The chain starts the pairs at `dt_dev_init_chroma`
// ones, neutral-inits both `wb` copies, publishes temperature's
// `reload_defaults` fill before commits run, and bridges `pipe->wb`'s late
// flag back onto `late_correction` after the build phase, so old
// highlights' late legs and the state report keep reading it there.
typedef struct dt_dev_chroma_t
{
  struct dt_iop_module_t *temperature;
  dt_aligned_pixel_t wb_coeffs;
  double D65coeffs[4];
  double as_shot[4];
  gboolean late_correction;
  dt_dev_wb_t wb;
} dt_dev_chroma_t;

typedef struct dt_develop_t
{
  dt_image_t image_storage;
  gboolean gui_attached; // always FALSE here; hotpixels short-circuits on NULL gui_data first
  dt_dev_chroma_t chroma; // temperature's commit/processing write here
} dt_develop_t;

typedef struct dt_iop_module_t
{
  struct dt_develop_t *dev;
  void *default_params;
  gboolean hide_enable_button;
  gboolean default_enabled;
  void *widget;
  void *gui_data; // always NULL here; process skips its GUI branch
  int (*input_colorspace)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_t *,
                          struct dt_dev_pixelpipe_iop_t *);
  int (*default_colorspace)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_t *,
                           struct dt_dev_pixelpipe_iop_t *);
} dt_iop_module_t;

// --- verbatim-logic functions, defined in their own translation units ---
gboolean dt_image_is_raw(const dt_image_t *img);
gboolean dt_image_is_mono_sraw(const dt_image_t *img);
gboolean dt_image_is_rawprepare_supported(const dt_image_t *img);
gboolean dt_image_is_matrix_correction_supported(const dt_image_t *img);
uint32_t dt_rawspeed_crop_dcraw_filters(uint32_t filters, uint32_t crop_x, uint32_t crop_y);
void dt_dev_prepare_piece_cfa(dt_dev_pixelpipe_iop_t *piece, const dt_iop_roi_t *roi);
void dt_dev_wb_set_neutral(dt_dev_wb_t *wb); // defined in the temperature TU
void dt_iop_image_copy_by_size(float *const out, const float *const in, const size_t width,
                               const size_t height, const size_t ch);
extern _Thread_local dt_image_t *oracle_active_image; // registered by the chain before commit
// --- stubs (stubs/stubs.c): pure interfaces, zero upstream logic ---
dt_image_t *dt_image_cache_get(dt_imgid_t imgid, int mode);
void dt_image_cache_write_release(dt_image_t *img, int mode);
void dt_print(int level, const char *fmt, ...);
void dt_control_log(const char *msg, ...);
int dt_wb_presets_count(void);
dt_wb_data *dt_wb_preset(const int k);
int g_str_has_suffix(const char *str, const char *suffix);
void dt_iop_set_module_trouble_message(dt_iop_module_t *self, const char *msg,
                                       const char *tooltip, const char *name);
int dt_dev_write_scharr_mask(dt_dev_pixelpipe_iop_t *piece, float *out,
                             const dt_iop_roi_t *roi_out, gboolean detail);
unsigned int g_list_length(GList *list);
void *g_list_nth_data(GList *list, unsigned int n);
void gtk_stack_set_visible_child_name(void *stack, const char *name);
// --- highlights decls (stubs/stubs.c): pure interfaces, zero upstream logic ---
// Piece hash feeding the opposed GUI-cache key; the GUI struct stays NULL
// here so the cached value is never read (see README).
dt_hash_t dt_dev_pixelpipe_piece_hash(dt_dev_pixelpipe_iop_t *piece, const dt_iop_roi_t *roi,
                                      gboolean include);
// ROI zoom for the non-mosaic legs; mosaic runs never reach it.
void dt_iop_clip_and_zoom_roi(float *out, const float *const in,
                              const struct dt_iop_roi_t *const roi_out,
                              const struct dt_iop_roi_t *const roi_in);
// Raster-mask broadcast; stubbed off so the mask legs never run.
gboolean dt_iop_is_raster_mask_used(const dt_iop_module_t *module, const dt_mask_id_t id);
void dt_iop_piece_set_raster(struct dt_dev_pixelpipe_iop_t *piece, float *mask,
                             const dt_iop_roi_t *const roi_in,
                             const dt_iop_roi_t *const roi_out);
void dt_iop_piece_clear_raster(struct dt_dev_pixelpipe_iop_t *piece, float *mask);
// History-dirt flag (`src/common/image.h:619`): read only inside the
// highlights commit's GUI block, which short-circuits on the detached GUI.
gboolean dt_image_altered(const dt_imgid_t imgid);
// --- laplacian decls (stubs/stubs.c unless noted): pure interfaces ---
// Unreachable-marker (`src/common/darktable.h:980`): the box-mean
// dispatcher calls it for unsupported channel counts, which never arrive.
void dt_unreachable_codepath(void);
// Debug-dump switch (`src/common/darktable.h:503`): always NULL here, so the
// PFM-dump legs never run. `unmuted` (`src/common/darktable.h:457`) gates
// the demosaic tiling report; always 0 here, so the report stays silent.
typedef struct
{
  char *dump_pfm_module;
  int32_t unmuted;
} dt_darktable_t;
extern dt_darktable_t darktable;
// PFM dump (`src/common/darktable.h:556-561`): dead behind the NULL switch.
void dt_dump_pfm(const char *filename, const void *data, const int width, const int height,
                 const int bpp, const char *modname);
// Aligned allocation (`src/common/darktable.h:579`): defined verbatim in
// the highlights C TU; the C++ box-mean TU calls through this declaration
// (with C linkage there).
void *dt_alloc_aligned(const size_t size);
// Image-buffer allocator (`src/common/imagebuf.h:41-43`): defined verbatim
// in the highlights C TU (`highlights_imgbuf.inc`).
gboolean dt_iop_alloc_image_buffers(struct dt_iop_module_t *const module,
                                    const struct dt_iop_roi_t *const roi_in,
                                    const struct dt_iop_roi_t *const roi_out, ...);
// --- segmentation decls (stubs/stubs.c): pure interfaces ---
// Pipe-type name for the segmentation report log (`src/develop/pixelpipe_hb.h:322`):
// the report goes to the silent `dt_print`, so the string never surfaces.
const char *dt_dev_pixelpipe_type_to_str(const int pipe_type);

// --- UP1-a decls (stubs/stubs.c): pure interfaces, zero upstream logic ---
// Trouble-badge clear (`src/develop/imageop.h:585` @ 679d594f5d): silent here.
void dt_iop_clear_module_trouble_message(dt_iop_module_t *self);
// GUI mutex (`src/develop/imageop.h:348-354`): no-op; every call site
// short-circuits on the detached GUI / NULL gui_data first.
void dt_iop_gui_enter_critical_section(dt_iop_module_t *self);
void dt_iop_gui_leave_critical_section(dt_iop_module_t *self);
// OpcodeList3 GainMap lookup (`src/common/dng_opcode.h:59`): always NULL here
// (the shim image carries no OpcodeList3 list; ARW has none). Declared over
// the struct tag so the verbatim struct definition in
// `dng_gainmap_struct.inc` stays the single typedef.
const struct dt_dng_gain_map_t *dt_dng_gain_map_opcode3(const dt_image_t *img);
// OpcodeList3 GainMap application (`src/common/dng_opcode.h:77-86`):
// unreachable (the lookup above always returns NULL).
void dt_dng_gain_map_apply(const struct dt_dng_gain_map_t *gm, const dt_image_t *img,
                           const float *const in, float *const out, const int width,
                           const int height, const float x0, const float y0, const float step);
// --- demosaic decls (stubs/stubs.c): pure interfaces, zero upstream logic ---
// Available memory (`src/common/darktable.h:576`): fixed 8 GiB here, so the
// oracle never tiles (test tiles are kilobytes; upstream would not tile
// them either at this budget).
size_t dt_get_available_mem(void);
// OpenCL free memory (`src/common/opencl.h:595`): unreachable (every oracle
// run takes the CPU tiling branch). `cl_ulong` is `uint64_t`.
uint64_t dt_opencl_get_device_available(const int devid);
// Detail-mask reset (`src/develop/pixelpipe_hb.h:546`): no-op (the chain
// pins `want_detail_mask = 0`, so no mask state exists).
void dt_dev_clear_scharr_mask(dt_dev_pixelpipe_t *pipe);
// Thumbnail-quality rungs (`src/common/mipmap_cache.h:155,165` + conf
// `src/control/conf.h:101`): fixed full quality here (the oracle always
// demosaics full scale; there is no reduced pipeline to compare against).
dt_mipmap_size_t dt_mipmap_cache_get_matching_size(const int32_t width, const int32_t height);
dt_mipmap_size_t dt_mipmap_cache_get_min_mip_from_pref(const char *value);
const char *dt_conf_get_string_const(const char *name);
// AMaZE entry (`src/iop/demosaic.c:335-340`, defined in `amaze.cc`):
// unreachable (the AMAZE arm is never selected here).
void amaze_demosaic(const float *const in, float *out, const int width, const int height,
                    const uint32_t filters, const float procmin);
// Approximated-zoom legs (`src/develop/imageop_math.h:80-97`): unreachable
// (the oracle always demosaics full scale, never the zoom shortcut).
void dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f(float *out, const float *const in,
                                                            const struct dt_iop_roi_t *const roi_out,
                                                            const struct dt_iop_roi_t *const roi_in,
                                                            const int32_t out_stride,
                                                            const int32_t in_stride);
void dt_iop_clip_and_zoom_demosaic_half_size_f(float *out, const float *const in,
                                               const struct dt_iop_roi_t *const roi_out,
                                               const struct dt_iop_roi_t *const roi_in,
                                               const int32_t out_stride, const int32_t in_stride,
                                               const uint32_t filters);
void dt_iop_clip_and_zoom_demosaic_third_size_xtrans_f(float *out, const float *const in,
                                                       const struct dt_iop_roi_t *const roi_out,
                                                       const struct dt_iop_roi_t *const roi_in,
                                                       const int32_t out_stride,
                                                       const int32_t in_stride,
                                                       const uint8_t (*const xtrans)[6]);
// 4-Bayer color legs (`src/common/colorspaces.h:598-616`): `cygm_to_rgb`
// aborts in stubs.c (no oracle run carries the flag);
// `conversion_matrices_rgb` is defined verbatim in the temperature TU
// (`temperature_matrices.inc`), which every link includes.
void dt_colorspaces_cygm_to_rgb(float *out, const int num, const double CAM_to_RGB[3][4]);
gboolean dt_colorspaces_conversion_matrices_rgb(const float adobe_XYZ_to_CAM[4][3],
                                               double RGB_to_CAM[4][3], double CAM_to_RGB[3][4],
                                               const float *embedded_matrix, double mul[4]);
// Float copy (`src/common/imagebuf.h:80-82`): defined verbatim in the
// highlights TU (`highlights_copy.inc`), which every link includes; the
// demosaic tiled copy calls through this declaration.
void dt_iop_image_copy(float *const out, const float *const in, const size_t nfloats);
