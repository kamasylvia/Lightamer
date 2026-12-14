// SPDX-License-Identifier: GPL-3.0-or-later
// Minimal darktable interface for the oracle: only what the verbatim
// fragments touch. Struct layouts are oracle-local (behavior comes from the
// verbatim logic, not from ABI); enumerator VALUES copy upstream with a
// citation each, since predicates compare against them.
#pragma once

#include <assert.h>
#include <float.h>
#include <limits.h>
#include <math.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#include <stdarg.h>

// `vector_ops.inc` dropped its SSE arm at the UP3-2 pin (math.h:516-538), and
// no other fragment here uses x86 intrinsics, so <xmmintrin.h> is gone.
// C++ before C++23 has no `_Thread_local` keyword (clang accepts it as an
// extension, GCC does not); the three C++ TUs include this header.
#if defined(__cplusplus) && __cplusplus < 202302L && !defined(_Thread_local)
#define _Thread_local thread_local
#endif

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
// Float clamp (`src/common/math.h:94` @ 932be3daa): pure ternary, no
// assignment; the crop commit passes side-effect-free values.
#define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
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
// Capped-thread loop (`src/common/darktable.h:136-139` @ 932be3daa): empty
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
// (`src/common/darktable.h:205`); the cacheline width arrives via
// `highlights_simd.inc`, included before any use in both TUs.
#define DT_IS_ALIGNED(x) __builtin_assume_aligned(x, DT_CACHELINE_BYTES)
// CPU-dispatch cloning (`src/common/darktable.h:171`): empty off x86, which
// is the branch ARM64 macOS takes upstream (`interpolate_bilinear`).
#define __DT_CLONE_TARGETS__
// Timing snapshot (`src/common/darktable.h:538-542`): the perf log is
// silent here, so the timers only need to exist; `dt_ioppr_transform_image_colorspace`
// prints through them.
typedef struct
{
  double clock;
  double user;
} dt_times_t;
static inline void dt_get_perf_times(dt_times_t *t)
{
  (void)t;
}
// Raw timing snapshot (`src/common/darktable.h:795`): the interpolation
// perf print reads through `_show_2_times` into the silent `dt_print`, so
// this logs nothing here either.
static inline void dt_get_times(dt_times_t *t)
{
  (void)t;
}
// Perf line (`src/common/darktable.h:811`): silent, like `dt_print`.
static inline void dt_show_times_f(const dt_times_t *start, const char *prefix,
                                   const char *suffix, ...)
{
  (void)start;
  (void)prefix;
  (void)suffix;
}
static inline double dt_get_lap_time(double *time)
{
  (void)time;
  return 0.0;
}
static inline double dt_get_lap_utime(double *time)
{
  (void)time;
  return 0.0;
}
// Debug wall time (`src/common/darktable.h:769-772`): the lens grid builder
// only feeds it to the silent perf log, so the stub answers 0.0 (matching
// the `unmuted = 0` rest state).
static inline double dt_get_debug_wtime(void)
{
  return 0.0;
}
// Per-thread chunk size (`src/common/dttypes.h:69-75`): no OpenMP here, so
// the transform runs one chunk per row anyway.
#if defined(__APPLE__) && defined(__aarch64__)
#define ORACLE_CACHELINE_PIXELS 8
#else
#define ORACLE_CACHELINE_PIXELS 4
#endif
static inline size_t dt_cacheline_chunks(const size_t npixels, const size_t nthreads)
{
  if(nthreads == 0) return npixels;
  return ORACLE_CACHELINE_PIXELS
         * ((((npixels + nthreads - 1) / nthreads) + (ORACLE_CACHELINE_PIXELS - 1))
            / ORACLE_CACHELINE_PIXELS);
}
// Clamp to unit (`src/common/math.h:87`); the one call site passes a
// side-effect-free argument.
#define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
// Clamp with an explicit range (`src/common/darktable.h:322`), same shape.
#define G_MAXINT INT_MAX
#define g_free free
#define g_malloc(size) malloc(size)
// lcms2 2.19 lacks the XYZ float layout darktable defines itself
// (`src/common/colorspaces.h:31-33`).
#ifndef TYPE_XYZA_FLT
#define TYPE_XYZA_FLT (FLOAT_SH(1) | COLORSPACE_SH(PT_XYZ) | EXTRA_SH(1) | CHANNELS_SH(3) | BYTES_SH(4))
#endif
#define CLAMPS(A, L, H) ((A) > (L) ? ((A) < (H) ? (A) : (H)) : (L))
// glib list walk (`glib.h`): next/prev with NULL tolerated.
#define g_list_next(l) ((l) ? (l)->next : NULL)
#define g_list_previous(l) ((l) ? (l)->prev : NULL)
// 2π float (`src/common/math.h:72`, all digits).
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
typedef void GtkBox; // the lens gui-data struct names it (never dereferenced: gui_data stays NULL)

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
  DT_DEBUG_IMAGEIO = 1 << 18, // src/common/darktable.h:402 (gain-map diagnostics use it)
  DT_DEBUG_PERF = 1 << 4,
  DT_DEBUG_DEV = 1 << 0, // log gate only (value unread; dt_print is silent)
  DT_DEBUG_TILING = 1 << 23, // src/common/darktable.h:407 (the demosaic tiling report uses it)
  DT_DEBUG_VERBOSE = 1 << 24, // src/common/darktable.h:408 (same report)
  DT_DEBUG_PIPE = 1 << 25,
  DT_DEBUG_PARAMS = 1 << 6, // log gate only (value unread: dt_print is silent)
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

// --- highlights vocabulary (values from upstream, citations each) ---
typedef uint64_t dt_hash_t; // src/common/darktable.h:848
typedef int32_t dt_mask_id_t; // src/common/darktable.h:197
#define BLEND_RASTER_ID (0) // src/common/darktable.h:200
// Display-passthrough bit (src/develop/pixelpipe.h:89): the oracle pipe
// never sets it (`mask_display` stays 0), so `process` never takes the
// passthrough leg.
#define DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU (16 << 3)
// Display-mask type (`src/develop/pixelpipe.h:71-97`): the lens fragments
// spell it; values arrive via the macros below.
typedef int dt_dev_pixelpipe_display_mask_t;
// Display bits (src/develop/pixelpipe.h:73-74): the demosaic GUI-mask block
// names them but never runs here (`gui_attached` stays FALSE).
#define DT_DEV_PIXELPIPE_DISPLAY_NONE 0
#define DT_DEV_PIXELPIPE_DISPLAY_MASK (1 << 0)
// OpenCL-device none (`src/common/darktable.h`): the current-profile lookup
// names it in its silent log call.
#define DT_DEVICE_NONE -2
// Upstream `dt_print_pipe` is a logging macro (`src/common/darktable.h:573-574`):
// silent here, like `dt_print`.
#define dt_print_pipe(...) ((void)0)
// CPU device id (`src/common/darktable.h:206`): the demosaic gain-map legs
// pass it as the device; the map lookup stays NULL so it never dispatches.
#define DT_DEVICE_CPU -1
// Mebibyte (`src/common/math.h:28`): only feeds the silent demosaic tiling
// report's allmem/avail print.
#define DT_MEGA 1048576lu
// Aligned free (`src/common/darktable.h:683-684`): plain `free` off Windows and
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
// Blocking fetch flag (`dt_mipmap_get_flags_t`, `src/common/mipmap_cache.h:66`,
// value copied): the only flag the exposure fragment passes.
#define DT_MIPMAP_BLOCKING 3
// Mipmap buffer (subset of `dt_mipmap_buffer_t`, `mipmap_cache.h:73-83`):
// exactly the field the exposure fragment reads.
typedef struct dt_mipmap_buffer_t
{
  uint8_t *buf;
} dt_mipmap_buffer_t;

// --- buffer types (order from src/develop/format.h dt_iop_buffer_type_t) ---
typedef enum
{
  TYPE_UNKNOWN,
  TYPE_FLOAT,
  TYPE_UINT16,
} dt_iop_buffer_type_t;

typedef float dt_aligned_pixel_t[4]; // src/common/dttypes.h:60
#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
// glib declaration guards (`glib.h`): empty here, like every other glib form.
#define G_BEGIN_DECLS
#define G_END_DECLS
// Float pi (`src/common/math.h:61` @ 932be3daa, all digits).
#define M_PI_F 3.14159265358979323846f
// White-balance state (`dt_dev_wb_t`, `src/develop/format.h:32-39`): the one
// verbatim struct this shim includes instead of copying, because the pipe
// and chroma structs below embed it by value and every consumer must agree
// on its layout (temperature's commit writes it, the chain bridges it).
#include "temperature_wb_struct.inc"

// Published linear pass (`dt_dev_pixelpipe_linear_t`,
// `src/develop/pixelpipe_hb.h:74-80`): the second verbatim struct this shim
// includes instead of copying, because the piece struct below embeds it by
// value (exposure's commit writes it, the exposure entry reads it back).
#include "exposure_linear.inc"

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

// --- colorspace vocabulary (src/common/colorspaces.h, src/common/iop_profile.h):
// the profile registry and profile-info types colorin's commit reads. Values
// copy upstream with a citation each; structs are the subset the extracted
// fragments touch (registry entries keep only the list/direction fields the
// lookup walks, since this oracle registers built-ins only).
typedef enum
{
  IOP_CS_NONE = -1,
  IOP_CS_RAW = 0,
  IOP_CS_LAB = 1,
  IOP_CS_RGB = 2,
  IOP_CS_LCH = 3,
  IOP_CS_HSL = 4,
  IOP_CS_JZCZHZ = 5,
} dt_iop_colorspace_type_t;

// src/develop/imageop.h dt_iop_group_t (only the groups extracted
// `default_group` callbacks return).
#define IOP_GROUP_BASIC (1 << 0)
#define IOP_GROUP_COLOR (1 << 3)
#define IOP_GROUP_TECHNICAL (1 << 9)
// src/develop/imageop.h iop_flags (only the flags extracted `flags()`
// callbacks return).
#define IOP_FLAGS_ALLOW_TILING (1 << 2)
#define IOP_FLAGS_TILING_FULL_ROI (1 << 6) // tiling.c/default callback only; old ALLOW value left untouched
#define IOP_FLAGS_ONE_INSTANCE (1 << 5)
#define IOP_FLAGS_HIDDEN (1 << 4)
#define IOP_FLAGS_FENCE (1 << 11)
#define IOP_FLAGS_UNSAFE_COPY (1 << 13)
#define IOP_FLAGS_WRITE_PIPECACHE_IN (1 << 21)
#define IOP_FLAGS_WRITE_PIPECACHE (1 << 22)
#define IOP_FLAGS_NO_HISTORY_STACK (1 << 9)

#define DT_IOP_COLOR_ICC_LEN 512

// src/common/colorspaces.h dt_iop_color_intent_t (values are lcms.h INTENT_*)
typedef enum dt_iop_color_intent_t
{
  DT_INTENT_PERCEPTUAL = 0,
  DT_INTENT_RELATIVE_COLORIMETRIC = 1,
  DT_INTENT_SATURATION = 2,
  DT_INTENT_ABSOLUTE_COLORIMETRIC = 3,
  DT_INTENT_LAST
} dt_iop_color_intent_t;

// src/common/colorspaces.h dt_colorspaces_color_profile_type_t
typedef enum dt_colorspaces_color_profile_type_t
{
  DT_COLORSPACE_NONE = -1,
  DT_COLORSPACE_FILE = 0,
  DT_COLORSPACE_SRGB = 1,
  DT_COLORSPACE_ADOBERGB = 2,
  DT_COLORSPACE_LIN_REC709 = 3,
  DT_COLORSPACE_LIN_REC2020 = 4,
  DT_COLORSPACE_XYZ = 5,
  DT_COLORSPACE_LAB = 6,
  DT_COLORSPACE_INFRARED = 7,
  DT_COLORSPACE_DISPLAY = 8,
  DT_COLORSPACE_EMBEDDED_ICC = 9,
  DT_COLORSPACE_EMBEDDED_MATRIX = 10,
  DT_COLORSPACE_STANDARD_MATRIX = 11,
  DT_COLORSPACE_ENHANCED_MATRIX = 12,
  DT_COLORSPACE_VENDOR_MATRIX = 13,
  DT_COLORSPACE_ALTERNATE_MATRIX = 14,
  DT_COLORSPACE_BRG = 15,
  DT_COLORSPACE_EXPORT = 16,
  DT_COLORSPACE_SOFTPROOF = 17,
  DT_COLORSPACE_WORK = 18,
  DT_COLORSPACE_DISPLAY2 = 19,
  DT_COLORSPACE_REC709 = 20,
  DT_COLORSPACE_PROPHOTO_RGB = 21,
  DT_COLORSPACE_PQ_REC2020 = 22,
  DT_COLORSPACE_HLG_REC2020 = 23,
  DT_COLORSPACE_PQ_P3 = 24,
  DT_COLORSPACE_HLG_P3 = 25,
  DT_COLORSPACE_DISPLAY_P3 = 26,
  DT_COLORSPACE_FORWARD_MATRIX = 27,
  DT_COLORSPACE_DNG_LOOK = 28,
  DT_COLORSPACE_LAST = 29
} dt_colorspaces_color_profile_type_t;

// src/common/colorspaces.h dt_colorspaces_color_mode_t
typedef enum dt_colorspaces_color_mode_t
{
  DT_PROFILE_NORMAL = 0,
  DT_PROFILE_SOFTPROOF,
  DT_PROFILE_GAMUTCHECK
} dt_colorspaces_color_mode_t;

// src/common/colorspaces.h dt_colorspaces_profile_direction_t
typedef enum dt_colorspaces_profile_direction_t
{
  DT_PROFILE_DIRECTION_IN = 1 << 0,
  DT_PROFILE_DIRECTION_OUT = 1 << 1,
  DT_PROFILE_DIRECTION_DISPLAY = 1 << 2,
  DT_PROFILE_DIRECTION_CATEGORY = 1 << 3,
  DT_PROFILE_DIRECTION_WORK = 1 << 4,
  DT_PROFILE_DIRECTION_DISPLAY2 = 1 << 5,
  DT_PROFILE_DIRECTION_ANY = DT_PROFILE_DIRECTION_IN | DT_PROFILE_DIRECTION_OUT
                             | DT_PROFILE_DIRECTION_DISPLAY | DT_PROFILE_DIRECTION_CATEGORY
                             | DT_PROFILE_DIRECTION_WORK | DT_PROFILE_DIRECTION_DISPLAY2
} dt_colorspaces_profile_direction_t;

// src/common/colorspaces.h dt_colorspaces_t: only the fields the extracted
// registry/lookup fragments touch. The built-in registry is filled by
// `oracle_colorspaces_init` (csrc/colorspaces_glue.c).
typedef struct dt_colorspaces_t
{
  GList *profiles;
  pthread_rwlock_t xprofile_lock;
} dt_colorspaces_t;

// src/common/colorspaces.h dt_colorspaces_color_profile_t
typedef struct dt_colorspaces_color_profile_t
{
  dt_colorspaces_color_profile_type_t type;
  char filename[DT_IOP_COLOR_ICC_LEN];
  char name[512];
  cmsHPROFILE profile;
  int in_pos;
  int out_pos;
  gboolean display;
  gboolean display2;
  int category_pos;
  int work_pos;
} dt_colorspaces_color_profile_t;

// src/common/dttypes.h dt_colormatrix_t (padding to 4x4, scalar math here).
typedef float dt_colormatrix_t[4][4];

// src/common/iop_profile.h dt_iop_order_iccprofile_info_t
typedef struct dt_iop_order_iccprofile_info_t
{
  dt_colorspaces_color_profile_type_t type;
  char filename[DT_IOP_COLOR_ICC_LEN];
  cmsHPROFILE profile;
  dt_iop_color_intent_t intent;
  dt_colormatrix_t matrix_in;
  dt_colormatrix_t matrix_out;
  int lutsize;
  float *lut_in[3];
  float *lut_out[3];
  float unbounded_coeffs_in[3][3] DT_ALIGNED_PIXEL;
  float unbounded_coeffs_out[3][3] DT_ALIGNED_PIXEL;
  int nonlinearlut;
  float grey;
  dt_colormatrix_t matrix_in_transposed;
  dt_colormatrix_t matrix_out_transposed;
  float primaries[3][2];
  float whitepoint[2];
} dt_iop_order_iccprofile_info_t;

// HDR transfer tags (src/common/hdr-transfer.h dt_hdr_transfer_t). The
// registry never holds a PQ/HLG profile, so `dt_colorspaces_hdr_transfer`
// always answers NONE and the decode/encode legs stay unreachable.
typedef enum
{
  DT_HDR_NONE = 0,
  DT_HDR_PQ = 1,
  DT_HDR_HLG_REC2020 = 2,
  DT_HDR_HLG_P3 = 3,
} dt_hdr_transfer_t;

static inline gboolean dt_colorspaces_replaced_in_session(
    const dt_colorspaces_color_profile_type_t type)
{
  return type == DT_COLORSPACE_DISPLAY || type == DT_COLORSPACE_DISPLAY2;
}

static inline int dt_colorspaces_hdr_transfer(const dt_colorspaces_color_profile_type_t type)
{
  (void)type;
  return DT_HDR_NONE;
}
void dt_hdr_decode(float *const pixel, const int hdr_transfer);
void dt_hdr_encode(float *const pixel, const int hdr_transfer);
// Gamut-check helpers (`src/common/hdr-transfer.h:43,103-116`): only the
// out-of-gamut test names them, and the oracle never runs a gamut check.
#define DT_HDR_PQ_WHITE_SCALE 0x1.4c986p-6f
static inline float dt_hdr_hlg_luminance(const float rgb[3], const int transfer)
{
  (void)rgb;
  (void)transfer;
  return 0.0f;
}
static inline float dt_hdr_hlg_scene_scale(const float y)
{
  (void)y;
  return 0.0f;
}

typedef int32_t dt_imgid_t; // src/common/darktable.h:197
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
  float dng_forward_matrix[9]; // DNG forward matrix (colorin FORWARD_MATRIX leg; always invalid here)
  char camera_maker[64]; // always "" here; the preset loop never runs (temperature)
  char camera_model[64]; // same
  char camera_makermodel[128]; // same (`_ignore_missing_wb` only gates logs)
  char filename[256]; // oracle-local size; always "oracle.arw" (log text only)
  int load_status; // always DT_IMAGEIO_OK (log gate only)
  gboolean camera_missing_sample; // always FALSE (log gate only)
  float exif_iso; // EXIF ISO (`src/common/image.h:278`): the demosaic green
                  // equilibration reads it; the chain fills it per run
  float exif_exposure_bias; // in-camera EV (`src/common/image.h:276`): exposure reads it
  float exif_highlight_preservation; // withheld EV (`:282`): exposure reads it
  float dng_baseline_exposure; // DNG baseline EV (`:367`): exposure defaults read it
  // Lens EXIF facts (`src/common/image.h:277-293`): the verbatim
  // `reload_defaults` reads maker/model/lens strings plus the four optics
  // floats; `correction_type` is upstream's `dt_image_correction_type_t`
  // (0 = none), spelled `int` here since only its truthiness is read.
  char exif_maker[64];
  char exif_model[64];
  char exif_lens[128];
  float exif_crop;
  float exif_aperture;
  float exif_focal_length;
  float exif_focus_distance;
  int exif_correction_type;
  // colorin facts (src/common/image.h): the embedded profile bytes the
  // EMBEDDED_ICC leg opens, the DNG look table the DNG_LOOK leg reads (never
  // filled here: no oracle run carries one), and the image colorspace the
  // input-profile bookkeeping touches (that call is stubbed, see stubs.c).
  uint8_t *profile;
  uint32_t profile_size;
  int colorspace;
  float *profile_hsm_data;
  size_t profile_hsm_data_size;
  int profile_hsm_hue_div, profile_hsm_sat_div, profile_hsm_val_div;
  int profile_hsm_encoding;
  // EXIF orientation in flip bits (`dt_image_orientation_t`,
  // `src/common/image.h:274` @ 932be3daa): the flip commit reads it via
  // `dt_image_orientation` when params carry NULL. Plain `int`: the enum
  // arrives in a later verbatim include, and -1/0..7 cross it exactly.
  int orientation;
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
// Output encodings (`dt_color_encoding_t`, `src/common/colorspaces.h`):
// the pipe's window output and output encoding, read by the clipping
// indicator's device conversion. `headroom` is SDR 1.0 on reads here.
typedef struct dt_color_encoding_t
{
  dt_colorspaces_color_profile_type_t type;
  char filename[DT_IOP_COLOR_ICC_LEN];
  cmsHPROFILE profile;
  dt_iop_color_intent_t intent;
  float headroom;
} dt_color_encoding_t;

// Pthread mutex wrapper (`src/common/dtpthread.h` @ 932be3daa): declared
// up here because the pipe struct below embeds one (`busy_mutex`).
typedef struct dt_pthread_mutex_t
{
  pthread_mutex_t mutex;
} dt_pthread_mutex_t;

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
  // Tiling flag (`src/develop/pixelpipe_hb.h:320` @ 932be3daa): the
  // geometry phase never tiles here (FALSE), while the tile oracle entry
  // sets TRUE per call so `clip_and_zoom_tile` legs run verbatim.
  gboolean tiling;
  int devid; // OpenCL device id, always 0 here; the demosaic tiling report
             // names it but every oracle run takes the CPU branch
  // colorin commit output (src/develop/pixelpipe_hb.h): the work profile info
  // the per-pixel matrix path reads; the input info is bookkeeping only (its
  dt_iop_order_iccprofile_info_t *work_profile_info;
  dt_iop_order_iccprofile_info_t *input_profile_info;
  // colorout commit output (`src/develop/pixelpipe_hb.h:256-280`): the
  // output profile info plus the resolved output encoding, read by the
  // clipping indicator's current-profile lookup and device conversion.
  dt_iop_order_iccprofile_info_t *output_profile_info;
  // Window output (`pixelpipe_hb.h:271-273`): only the `device` encoding
  // is modeled; the image/format/serial fields are display bookkeeping no
  // oracle run reads.
  struct
  {
    dt_color_encoding_t device;
  } output;
  dt_color_encoding_t output_encoding;
  // Output levels (`dt_imageio_levels_t`, `src/imageio/imageio_common.h`):
  // dither's FSAUTO arm reads the channel/precision bits; the chain runs set
  // them from the caller, defaulting to RGB + 8-bit like the pipe init
  // (`src/develop/pixelpipe_hb.c:306` @ 932be3daa).
  int32_t levels;
  // Dimensions-row vocabulary (`src/develop/pixelpipe_hb.h` @ 932be3daa):
  // the verbatim `dt_dev_pixelpipe_get_dimensions` locks `busy_mutex`
  // (`:294`), walks the `iop`/`nodes` stacks (`:343`/`:280`), and calls
  // each module's `modify_roi_out` (see below). Only the dims probe fills
  // these; every other run leaves them zero/NULL.
  dt_pthread_mutex_t busy_mutex;
  GList *iop;
  GList *nodes;
} dt_dev_pixelpipe_t;

typedef struct dt_dev_pixelpipe_iop_t
{
  void *data;
  struct dt_dev_pixelpipe_t *pipe;
  struct dt_iop_module_t *module;
  gboolean enabled;
  float iscale;
  int iwidth, iheight; // pipe input buffer size (`piece->iwidth/iheight`)
  int colors;
  dt_iop_roi_t buf_in;
  // Full-frame output anchor (`piece->buf_out`, `src/develop/pixelpipe_hb.h:102`
  // @ 932be3daa): the dims probe writes both anchors; ashift's distort,
  // process and roi arms read it (`ashift.c:1076/1114/1159/1291/3565`).
  dt_iop_roi_t buf_out;
  // The actual regions the piece processed (`piece->processed_roi_in/out`,
  // `src/develop/pixelpipe_hb.h:103-104` @ 932be3daa, written by
  // `pixelpipe_hb.c:2592-2593`): flip's `_mirror` reads the output scale
  // (`flip.c:258`) to place the mirror axis on the scaled buffer.
  dt_iop_roi_t processed_roi_in;
  dt_iop_roi_t processed_roi_out;
  gboolean process_tiling_ready;
  dt_iop_buffer_dsc_t dsc_in;
  uint32_t filters; // per-piece CFA, derived by dt_dev_prepare_piece_cfa
  uint8_t xtrans[6][6]; // same, X-Trans table
  gboolean process_cl_ready; // cleared for 4Bayer (temperature commit)
  dt_dev_pixelpipe_linear_t linear; // published linear pass (exposure commit writes it)
  // Histogram request bits (`imageop.h:180` @ 932be3daa): the rgbcurve
  // commit sets/clears `DT_REQUEST_ON`; only the bits matter here (GUI-only
  // bookkeeping), so the field is a plain int, not the upstream enum.
  int request_histogram;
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
  // Full-resolution viewport (`src/develop/develop.h:416`, its pipe pointer
  // `:154` @ 932be3daa): flip's `_mirror` preview arm reads `dev->full.pipe`
  // (`flip.c:243-244`); always NULL here (no preview pipe), so that arm stays
  // unreachable and the exact full size falls back to `buf_in * iscale`.
  struct
  {
    dt_dev_pixelpipe_t *pipe;
  } full;
  gboolean gui_attached; // always FALSE here; hotpixels short-circuits on NULL gui_data first
  dt_dev_chroma_t chroma; // temperature's commit/processing write here
  GList *allprofile_info; // colorin's work profile info list (src/common/iop_profile.c)
  GList *iop_order_list; // always NULL here; the order-lookup stub ignores it
  GList *iop; // module stack (always NULL here; the first-instance stub ignores it)
  // Late-scaling switch (`src/develop/develop.h:400-405` @ 932be3daa):
  // finalscale's gui-fullpipe gate reads `enabled`; always FALSE here, so
  // the gate stays off.
  struct
  {
    GtkWidget *button;
    gboolean enabled;
  } late_scaling;
  // Clipping-indicator settings (`src/develop/develop.h:371-381`): the
  // overexposed oracle entry fills every field per call; the GTK widgets
  // are display bookkeeping and stay NULL.
  struct
  {
    GtkWidget *floating_window, *button;
    gboolean enabled;
    // `dt_dev_overexposed_colorscheme_t` (`develop.h:51-56`).
    int colorscheme;
    float lower;
    float upper;
    // `dt_clipping_preview_mode_t` (`develop.h:92-98`).
    int mode;
  } overexposed;
} dt_develop_t;

struct dt_develop_tiling_t;

typedef struct dt_iop_module_t
{
  struct dt_develop_t *dev;
  void *default_params;
  const char *op; // operation name for log gates (`dt_ioppr_transform_image_colorspace`)
  // Module display-name callback (`dt_iop_module_so_t::name`); the ashift
  // roi_out insane branch calls `self->name()` for its log line.
  const char *(*name)(void);
  const char *multi_name; // instance name for log gates
  int multi_priority; // instance index (`dt_iop_get_instance_id`)
  void *params; // stored params (colorout's `output_colorspace` without a piece)
  gboolean hide_enable_button;
  gboolean default_enabled;
  void *widget;
  void *gui_data; // always NULL here; process skips its GUI branch
  void *global_data; // module-global state (the lens entries point it at their db holder)
  // Chain position (`src/develop/imageop.h`); the overexposed oracle entry
  // pins it past colorout, like the real order list does.
  int iop_order;
  int (*input_colorspace)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_t *,
                          struct dt_dev_pixelpipe_iop_t *);
  int (*default_colorspace)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_t *,
                           struct dt_dev_pixelpipe_iop_t *);
  // Tiling entry points (`src/iop/iop_api.h`: process, modify_roi_in,
  // tiling_callback, output_format, flags). Only the tiling TU wires them.
  void (*process)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *,
                  const void *const, void *const, const dt_iop_roi_t *const,
                  const dt_iop_roi_t *const);
  void (*modify_roi_in)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *,
                        const dt_iop_roi_t *const, dt_iop_roi_t *);
  // Output sizing (`src/iop/iop_api.h:241-244` @ 932be3daa): the dims probe
  // wires each stage's renamed verbatim callback here. Note the const
  // placement mirrors `modify_roi_in` above (mutable out first).
  void (*modify_roi_out)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *,
                         dt_iop_roi_t *, const dt_iop_roi_t *);
  void (*tiling_callback)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_iop_t *,
                          const dt_iop_roi_t *, const dt_iop_roi_t *,
                          struct dt_develop_tiling_t *);
  void (*output_format)(struct dt_iop_module_t *, struct dt_dev_pixelpipe_t *,
                        struct dt_dev_pixelpipe_iop_t *, dt_iop_buffer_dsc_t *);
  int (*flags)(void);
  // Middle-grey switch (`imageop.h:204` @ 932be3daa): the rgbcurve commit
  // and init write it; only the stored bit matters here (GUI-only).
  gboolean histogram_middle_grey;
  // Histogram request bits (`imageop.h:180` @ 932be3daa): the rgbcurve init
  // sets them on the module; like the piece field, a plain int.
  int request_histogram;
} dt_iop_module_t;

// Preview-pipe lookup (`src/develop/develop.h:681` @ 932be3daa): flip's
// `_mirror` preview arm calls it with `dev->full.pipe`, always NULL here, so
// the arm is unreachable; the stub exists so the verbatim fragment links.
static inline struct dt_dev_pixelpipe_iop_t *
dt_dev_distort_get_iop_pipe(dt_develop_t *dev, dt_dev_pixelpipe_t *pipe,
                            dt_iop_module_t *module)
{
  (void)dev;
  (void)pipe;
  (void)module;
  return NULL;
}

// Histogram request bits (`pixelpipe.h:63-69` @ 932be3daa): the rgbcurve
// commit/init set them; only the bits matter here (GUI-only bookkeeping).
#define DT_REQUEST_ON (1 << 0)
#define DT_REQUEST_EXPANDED (1 << 2)
// Module default init (`imageop.c` @ 932be3daa): allocates blendop
// defaults upstream; here a no-op (the rgbcurve probe pre-points
// `default_params` at its own stack struct, which is the only state `init`
// reads). The pipe predicates come from their verbatim fragments
// (`temperature_preview_pred.inc`, `iopprofile_pipeget.inc`), included by
// the rgbcurve TU, not redeclared here.
void dt_iop_default_init(dt_iop_module_t *self);

// --- verbatim-logic functions, defined in their own translation units ---
gboolean dt_image_is_raw(const dt_image_t *img);
gboolean dt_image_is_monochrome(const dt_image_t *img);
gboolean dt_image_is_bayerRGB(const dt_image_t *img);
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
// --- exposure decls (stubs/stubs.c): test-controlled cache/workflow answers ---
extern _Thread_local uint8_t *oracle_raw_buffer; // full-resolution u16 mosaic, set per call
extern _Thread_local int oracle_scene_referred; // `dt_is_scene_referred` answer, set per call
extern _Thread_local int oracle_first_instance; // `dt_iop_is_first_instance` answer, per call
void oracle_set_raw_buffer(uint8_t *buf);
void oracle_set_scene_referred(int value);
void oracle_set_first_instance(int value);
void dt_mipmap_cache_get(dt_mipmap_buffer_t *buf, dt_imgid_t imgid, dt_mipmap_size_t mip,
                         int flags, char mode);
void dt_mipmap_cache_release(dt_mipmap_buffer_t *buf);
gboolean dt_is_scene_referred(void);
gboolean dt_iop_is_first_instance(GList *modules, const dt_iop_module_t *module);
void dt_bauhaus_toggle_set_default(GtkWidget *widget, const gboolean def);
unsigned int g_idle_add(void *function, void *data);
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
// Unreachable-marker (`src/common/darktable.h:1006`): the box-mean
// dispatcher calls it for unsupported channel counts, which never arrive.
void dt_unreachable_codepath(void);
// Debug-dump switch (`src/common/darktable.h:511`): always NULL here, so the
// PFM-dump legs never run. `unmuted` (`src/common/darktable.h:465`) gates
// the demosaic tiling report; always 0 here, so the report stays silent.
// `develop` (`src/common/darktable.h:472`) anchors finalscale's
// gui-fullpipe gate (`darktable.develop->late_scaling.enabled`); the chain
// runs always point it at their own dev, whose switch stays FALSE.
// Plugin lock, release shape (`src/common/dtpthread.h:383-386,413-443` @
// 932be3daa): plain pthread calls (the debug-only reporting/timing layer
// is compiled out upstream too). Inline in the header so no out-of-line
// copy perturbs binaries that never lock; semantics equal a real lock on
// the shared `darktable.plugin_threadsafe` object.
static inline void dt_pthread_mutex_lock(dt_pthread_mutex_t *mutex)
{
  pthread_mutex_lock(&mutex->mutex);
}
static inline void dt_pthread_mutex_unlock(dt_pthread_mutex_t *mutex)
{
  pthread_mutex_unlock(&mutex->mutex);
}
// `dt_sys_resources_t` (`src/common/darktable.h:424-432`): only `level` is
// read, by `_maximum_number_tiles`; the rest of the struct has no reader.
typedef struct dt_sys_resources_t
{
  int level;
} dt_sys_resources_t;

typedef struct
{
  dt_develop_t *develop;
  char *dump_pfm_module;
  int32_t unmuted;
  struct dt_colorspaces_t *color_profiles; // colorin's registry lookup
  dt_pthread_mutex_t plugin_threadsafe; // real lock (see above)
  dt_sys_resources_t dtresources; // tiling_callback entry reads `level`
} dt_darktable_t;
extern dt_darktable_t darktable;
// PFM dump (`src/common/darktable.h:598-603`): dead behind the NULL switch.
void dt_dump_pfm(const char *filename, const void *data, const int width, const int height,
                 const int bpp, const char *modname);
// Aligned allocation (`src/common/darktable.h:621`): provided by the stubs
// (`stubs.c`), zeroing on success — same alignment/rounding/failure shape as
// upstream, unlike upstream's uninitialized contents (README "Uninitialized
// memory reads as zero"). The C++ box-mean TU calls through this
// declaration (with C linkage there).
void *dt_alloc_aligned(const size_t size);
// Tiling memory probes (`src/develop/pixelpipe_hb.c:359`,
// `src/common/darktable.c:3081`): the tiling TU injects both per call.
size_t dt_get_available_pipe_mem(const dt_dev_pixelpipe_t *pipe);
size_t dt_get_singlebuffer_mem(void);
// Size rounding (`src/common/darktable.c:2995`): provided by the stubs
// (`stubs.c`); every other TU calls through this declaration.
size_t dt_round_size(const size_t size, const size_t alignment);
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
// Trouble-badge clear (`src/develop/imageop.h:572` @ 932be3daa): silent here.
void dt_iop_clear_module_trouble_message(dt_iop_module_t *self);
// GUI mutex (`src/develop/imageop.h:335-341`): no-op; every call site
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
// Available memory (`src/common/darktable.h:584`): fixed 8 GiB here, so the
// oracle never tiles (test tiles are kilobytes; upstream would not tile
// them either at this budget).
size_t dt_get_available_mem(void);
// OpenCL free memory (`src/common/opencl.h:582`): unreachable (every oracle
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
// Integer preference (`src/control/conf.h`): ashift's reload_defaults reads
// the autocrop combo value; only the GUI honors it, so a constant is enough.
int dt_conf_get_int(const char *name);
// The display name every oracle module reports (`self->name()` in log-gated
// branches). GUI-free, constant.
const char *oracle_module_name(void);
// AMaZE entry (`src/iop/demosaic.c:329-334`, defined in `amaze.cc`):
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
// 4-Bayer color legs (`src/common/colorspaces.h:610-622`): `cygm_to_rgb`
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

// --- colorin vocabulary and decls (UP1 colorin, 2026-12-02) ---
// Non-temporal pixel store (`src/common/darktable.h:1112`): a cache hint only;
// the plain four-lane copy stores the same bytes (NEON intrinsic omitted).
static inline void copy_pixel_nontemporal(float *const out, const float *const in)
{
  for (int k = 0; k < 4; k++) out[k] = in[k];
}
// Fence after non-temporal stores (`src/common/darktable.h`): no-op without
// OpenMP, like the loop macros above (values identical).
#define dt_omploop_sfence() ((void)0)
// glib allocation helpers used by the verbatim profile/colorin code.
#define g_malloc_n(n, size) calloc((n), (size))
GList *g_list_append(GList *list, void *data);
size_t g_strlcpy(char *dst, const char *src, size_t size);
void g_list_free(GList *list);
// Fixed-string copy (`src/common/utility.c:365`): truncates and terminates,
// the shape stored params need.
void dt_strlcpy_fixed_to_fixed(char *dest, const size_t dest_size, const char *src,
                               const size_t src_size);
void dt_image_cache_read_release(dt_image_t *img);
// glib file predicate (`src/common/iop_profile.c:486`): regular-file test,
// answered from access(2) — the registry the tests build holds real paths.
#define G_FILE_TEST_IS_REGULAR 1
gboolean g_file_test(const char *filename, int test);
// Input-format gate (`src/develop/imageop.c:4655`): every oracle run hands
// colorin 4-channel buffers, so the TRUE branch is the exact answer here.
gboolean dt_iop_have_required_input_format(const int required_ch, struct dt_iop_module_t *self,
                                           const int colors, const void *const ivoid,
                                           void *const ovoid, const dt_iop_roi_t *const roi_in,
                                           const dt_iop_roi_t *const roi_out);
// Order lookup (`src/common/iop_order.c`): answers for the overexposed TU's
// two names only (see stubs.c).
int dt_ioppr_get_iop_order(GList *list, const char *op, int multi_priority);
// Flush-zero helpers (`src/common/darktable.h:1160-1171`, no-SSE2 leg) and the
// alpha copy (`src/develop/imageop_math.h:149`, unreachable: `mask_display`
// stays 0) plus the ROI copy (unreachable: the gate always takes TRUE).
unsigned int dt_mm_enable_flush_zero(void);
void dt_mm_restore_flush_zero(const unsigned int mode);
void dt_iop_alpha_copy(const void *const ivoid, void *const ovoid, const int width,
                       const int height);
void dt_iop_copy_image_roi(float *const out, const float *const in, const size_t ch,
                           const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out);
// Geometry predicates (stubs.c): the skipped/focus/modified trio the flip,
// crop, and dims fragments link against (see the stubs for the values).
gboolean dt_iop_module_is_skipped(struct dt_develop_t *dev, struct dt_iop_module_t *module);
gboolean dt_iop_has_focus(const struct dt_iop_module_t *module);
gboolean dt_iop_module_modifies_roi_out(const struct dt_iop_module_t *module);
// Log-gate helpers of `dt_ioppr_transform_image_colorspace`
// (`src/develop/imageop.c:4560,4626`), both verbatim fragments.
const char *dt_iop_get_instance_id(const struct dt_iop_module_t *module);
const char *dt_iop_colorspace_to_name(const dt_iop_colorspace_type_t type);
// Profile registry and info (`src/common/colorspaces.c`, `src/common/iop_profile.c`):
// the verbatim profile machinery; the registry itself is the glue table in
// csrc/colorin_glue.c (built-ins only, see README).
cmsHPROFILE oracle_colorspaces_create_builtin(const int type);
cmsHPROFILE dt_colorspaces_create_xyzmatrix_profile(const float mat[3][3]);
cmsHPROFILE dt_colorspaces_create_xyzimatrix_profile(float mat[3][3]);
cmsHPROFILE dt_colorspaces_create_darktable_profile(const char *makermodel);
cmsHPROFILE dt_colorspaces_create_vendor_profile(const char *makermodel);
cmsHPROFILE dt_colorspaces_create_alternate_profile(const char *makermodel);
int dt_colorspaces_get_matrix_from_input_profile(cmsHPROFILE prof, dt_colormatrix_t matrix,
                                                 float *lutr, float *lutg, float *lutb,
                                                 const int lutsize);
int dt_colorspaces_get_matrix_from_output_profile(cmsHPROFILE prof, dt_colormatrix_t matrix,
                                                  float *lutr, float *lutg, float *lutb,
                                                  const int lutsize);
cmsHPROFILE dt_colorspaces_get_rgb_profile_from_mem(uint8_t *data, const uint32_t size);
void dt_colorspaces_cleanup_profile(cmsHPROFILE p);
cmsHPROFILE dt_colorspaces_linearize_profile(cmsHPROFILE profile);
cmsHPROFILE dt_colorspaces_make_temporary_profile(cmsHPROFILE profile);
gboolean dt_colorspaces_is_profile_equal(const char *fullname, const char *filename);
const dt_colorspaces_color_profile_t *dt_colorspaces_get_profile(
    dt_colorspaces_color_profile_type_t type, const char *filename,
    dt_colorspaces_profile_direction_t direction);
const char *dt_colorspaces_get_name(dt_colorspaces_color_profile_type_t type,
                                    const char *filename);
gboolean dt_colorspaces_get_primaries_and_whitepoint_from_profile(cmsHPROFILE prof,
                                                                  float primaries[3][2],
                                                                  float whitepoint[2]);
void dt_make_transposed_matrices_from_primaries_and_whitepoint(const float primaries[3][2],
                                                               const float whitepoint[2],
                                                               dt_colormatrix_t RGB_to_XYZ_transposed);
void dt_ioppr_init_profile_info(dt_iop_order_iccprofile_info_t *profile_info, const int lutsize);
void dt_ioppr_cleanup_profile_info(dt_iop_order_iccprofile_info_t *profile_info);
void dt_ioppr_free_profile_info(dt_iop_order_iccprofile_info_t *profile_info);
dt_iop_order_iccprofile_info_t *dt_ioppr_get_profile_info_from_list(
    dt_develop_t *dev, dt_colorspaces_color_profile_type_t profile_type,
    const char *profile_filename, cmsHPROFILE profile);
dt_iop_order_iccprofile_info_t *dt_ioppr_add_profile_info_to_list(
    dt_develop_t *dev, dt_colorspaces_color_profile_type_t profile_type,
    const char *profile_filename, const int intent);
dt_iop_order_iccprofile_info_t *dt_ioppr_add_profile_info_for_content(
    dt_develop_t *dev, dt_colorspaces_color_profile_type_t profile_type,
    const char *profile_filename, cmsHPROFILE profile, const int intent);
dt_iop_order_iccprofile_info_t *dt_ioppr_set_pipe_work_profile_info(
    dt_develop_t *dev, dt_dev_pixelpipe_t *pipe,
    dt_colorspaces_color_profile_type_t type, const char *filename, const int intent);
// Input-profile bookkeeping (`src/common/iop_profile.c:757`): stubbed in
// stubs.c — it only records pipe descriptors no oracle run reads.
dt_iop_order_iccprofile_info_t *dt_ioppr_set_pipe_input_profile_info(
    dt_develop_t *dev, dt_dev_pixelpipe_t *pipe, dt_colorspaces_color_profile_type_t type,
    const char *filename, const int intent, const dt_colormatrix_t matrix_in);
// The CPU RGB <-> Lab conversion the chain runs between disagreeing stages
// (`src/common/iop_profile.c:1148`), verbatim in iopprofile_tu.c.
void dt_ioppr_transform_image_colorspace(struct dt_iop_module_t *self,
                                         const float *const image_in, float *const image_out,
                                         const int width, const int height,
                                         const dt_iop_colorspace_type_t cst_from,
                                         const dt_iop_colorspace_type_t cst_to,
                                         dt_iop_colorspace_type_t *converted_cst,
                                         const dt_iop_order_iccprofile_info_t *const profile_info);
// The pipe-position profile lookup (`src/common/iop_profile.c:968`) plus
// the output setter (`:841`) and the RGB conversion (`:1230`) with its
// device variant (`:1286`), verbatim in overexposed_tu.c. The scope
// (histogram) lookup is glue in that TU: the pinned per-call test value.
dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_current_profile_info(
    const dt_iop_module_t *module, const struct dt_dev_pixelpipe_t *pipe);
dt_iop_order_iccprofile_info_t *dt_ioppr_set_pipe_output_profile_info(
    dt_develop_t *dev, struct dt_dev_pixelpipe_t *pipe,
    dt_colorspaces_color_profile_type_t type, const char *filename,
    cmsHPROFILE profile, const int intent);
// The per-position pipe getters (`src/common/iop_profile.h`, verbatim in
// overexposed_tu.c via `iopprofile_pipeget.inc`): other TUs declare, one
// TU defines (B111F: same single-definition rule as `curves_decls.h`).
dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_work_profile_info(
    const struct dt_dev_pixelpipe_t *pipe);
dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_input_profile_info(
    const struct dt_dev_pixelpipe_t *pipe);
dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_output_profile_info(
    const struct dt_dev_pixelpipe_t *pipe);
void dt_ioppr_transform_image_colorspace_rgb(const float *const image_in,
                                             float *const image_out,
                                             const int width, const int height,
                                             const dt_iop_order_iccprofile_info_t *const from,
                                             const dt_iop_order_iccprofile_info_t *const to,
                                             const char *message);
// --- colorin chain row (renamed in colorin_tu.c) ---
void colorin_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                       dt_dev_pixelpipe_iop_t *piece);
void colorin_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                          dt_dev_pixelpipe_iop_t *piece);
void colorin_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                           dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void colorin_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece, const void *ivoid,
                     void *ovoid, const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out);
int colorin_default_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                               dt_dev_pixelpipe_iop_t *piece);
int colorin_input_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                             dt_dev_pixelpipe_iop_t *piece);
int colorin_output_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                              dt_dev_pixelpipe_iop_t *piece);
size_t oracle_colorin_params_size(void);
void oracle_colorin_fill(void *out, int type, const char *filename, int intent, int normalize,
                         int blue_mapping, int type_work, const char *filename_work,
                         int output_rgb);
void oracle_colorin_read(const void *params, int *type, int *intent, int *normalize,
                         int *blue_mapping, int *type_work, int *output_rgb);
// Registry setup for the colorin runs (glue): creates the built-in profiles
// once; `add_file_profile` registers one FILE-type ICC for the explicit-file
// tests. Both return 0 on success.
int oracle_colorspaces_init(void);
int oracle_colorspaces_add_file_profile(const char *path);
// Interpolator preference for `dt_interpolation_new(USERPREF)`: the
// resample entry points set it per call (`stubs.c`); the default matches
// the shipped config (`lanczos3`).
extern const char *oracle_interpolator_pref;
void oracle_set_interpolator_pref(const char *name);
