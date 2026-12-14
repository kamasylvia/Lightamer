// SPDX-License-Identifier: GPL-3.0-or-later
// C ABI of the oracle chain: plain-old-data structs the Rust side mirrors
// with #[repr(C)]. Sizes are asserted on both sides (100/20/160/156).
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Image facts the caller fills (subset of dt_image_t the chain transcribes).
typedef struct oracle_facts
{
  int32_t width, height, p_width, p_height;
  int32_t crop_x, crop_y, crop_right, crop_bottom;
  uint16_t black_separate[4];
  uint32_t white_point;
  uint32_t filters;
  uint8_t xtrans[36]; // row-major 6x6
  int32_t flags; // DT_IMAGE_* bits
  uint32_t buf_channels; // buf_dsc.channels (1 = mono)
  int32_t buf_datatype; // buf_dsc.datatype (TYPE_* value)
  int32_t id;
} oracle_facts;

// Region of interest, same five fields as dt_iop_roi_t.
typedef struct oracle_roi
{
  int32_t x, y, width, height;
  float scale;
} oracle_roi;

// Post-run state: what the Rust transcription must reproduce.
typedef struct oracle_state_out
{
  int32_t enabled;
  uint32_t filters;
  uint8_t xtrans[36]; // row-major 6x6
  float processed_maximum[4];
  int32_t p_width, p_height;
  int32_t temp_enabled; // dsc.temperature.enabled (`_publish_chroma`)
  float temp_coeffs[4]; // dsc.temperature.coeffs (zero when unpublished)
  int32_t temp_late; // dev.chroma.late_correction (commit + process agree)
  double temp_as_shot[4]; // dev.chroma.as_shot (`reload_defaults` fill)
  double temp_d65[4]; // dev.chroma.D65coeffs (same fill)
} oracle_state_out;

// Temperature-run facts: the base facts plus what `_find_coeffs` and the
// matrix legs read (as-shot white balance, rawspeed XYZ-to-camera 3x3).
// A separate struct so the base facts (and their tests) stay frozen.
typedef struct oracle_temp_facts
{
  oracle_facts base;
  float wb[4];
  float xyz_to_cam[9]; // row-major 3x3, read when has_xyz is nonzero
  int32_t has_xyz;
} oracle_temp_facts;

// Demosaic-run facts: the base facts plus the EXIF ISO the green
// equilibration reads. Separate from `oracle_facts` like the temperature
// extras above, so the base struct (and its tests) stays frozen.
typedef struct oracle_demo_facts
{
  oracle_facts base;
  float iso;
} oracle_demo_facts;

// Demosaic-plus-temperature facts: the temperature extras plus the EXIF
// ISO, for chains holding both stages.
typedef struct oracle_demo_temp_facts
{
  oracle_facts base;
  float wb[4];
  float xyz_to_cam[9]; // row-major 3x3, read when has_xyz is nonzero
  int32_t has_xyz;
  float iso;
} oracle_demo_temp_facts;

// Runs `count` modules in chain order: every stage builds and commits
// against the image snapshot first, then stages process in order with
// pipe->dsc evolving. `pipe_type` carries the render kind as
// dt_dev_pixelpipe_type_t bits (pipe_type_enum.inc); `planes` is floats
// per pixel on the input (1, or 4 for a mono small-RAW run); each stage
// widens per its own table row (demosaic emits 4).
// 0 = ok; 1 = unknown module or bad count; 2 = disabled-stage shape or
// input mismatch; 3 = final roi differs from the caller's rout;
// 4 = intermediate allocation failure.
int oracle_run(const char **names, const void **params_list, int count,
               const oracle_facts *facts, const void *input, int input_is_u16,
               const oracle_roi *rin, void *output, const oracle_roi *rout,
               oracle_state_out *state, int pipe_type, int planes);
// Same, with white-balance facts for temperature runs (same `rc` contract).
int oracle_run_temp(const char **names, const void **params_list, int count,
                    const oracle_temp_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes);
// Same, with EXIF ISO for demosaic runs (same `rc` contract).
int oracle_run_demo(const char **names, const void **params_list, int count,
                    const oracle_demo_facts *facts, const void *input, int input_is_u16,
                    const oracle_roi *rin, void *output, const oracle_roi *rout,
                    oracle_state_out *state, int pipe_type, int planes);
// Same, with white-balance facts plus EXIF ISO (same `rc` contract).
int oracle_run_demo_temp(const char **names, const void **params_list, int count,
                         const oracle_demo_temp_facts *facts, const void *input,
                         int input_is_u16, const oracle_roi *rin, void *output,
                         const oracle_roi *rout, oracle_state_out *state, int pipe_type,
                         int planes);
int oracle_roi_map(int want_out, const char *name, const oracle_facts *facts,
               const void *params, const oracle_roi *in, oracle_roi *out);
int oracle_defaults(const char *name, const oracle_facts *facts, void *params_out);
int oracle_params_size(const char *name);
// Display run: like `oracle_run`, plus the output levels (`levels`,
// `dt_imageio_levels_t` bits) and the FAST bit (`fast` nonzero) for
// dither's FSAUTO / fast arms (same `rc` contract).
int oracle_run_display(const char **names, const void **params_list, int count,
                        const oracle_facts *facts, const void *input, int input_is_u16,
                        const oracle_roi *rin, void *output, const oracle_roi *rout,
                        oracle_state_out *state, int pipe_type, int planes, int levels,
                        int fast);

// Colorin-run facts: everything the six-stage RAW chain reads. The base
// facts plus the ISO (demosaic), white balance and camera matrix
// (temperature), and the colorin inputs: the DNG-embedded matrix, the
// embedded ICC bytes, and the camera maker/model string.
typedef struct oracle_color_facts
{
  oracle_facts base;
  float iso;
  float wb[4];
  float xyz_to_cam[9]; // row-major 3x3, read when has_xyz is nonzero
  int32_t has_xyz;
  float d65_color_matrix[9]; // row-major 3x3, read when has_d65 is nonzero
  int32_t has_d65;
  const uint8_t *profile; // embedded ICC bytes (NULL when absent)
  uint32_t profile_size;
  char camera_makermodel[128];
} oracle_color_facts;

// The colorin-only extras, split out so run_impl keeps its flat signature.
typedef struct oracle_color_extras
{
  float d65_color_matrix[9];
  int32_t has_d65;
  const uint8_t *profile;
  uint32_t profile_size;
  char camera_makermodel[128];
} oracle_color_extras;

// Test probe: the committed colorin data colorin's process reads. Layout:
// cmatrix, rgb_matrix, nmatrix, lmatrix, work matrix_in, work matrix_out
// (9 floats each, row-major), then nonlinearlut, output_rgb, blue_mapping,
// has_xform. Returns 0 on success.
int oracle_colorin_probe(const oracle_color_facts *facts, const void *params, float *out);
int oracle_run_color(const char **names, const void **params_list, int count,
                     const oracle_color_facts *facts, const void *input, int input_is_u16,
                     const oracle_roi *rin, void *output, const oracle_roi *rout,
                     oracle_state_out *state, int pipe_type, int planes);

// --- finalscale / dither direct entries (B6-1) ---
// Params blobs, filled through the C helpers so Rust never mirrors the
// C struct layouts.
size_t oracle_finalscale_params_size(void);
void oracle_finalscale_fill(void *out, int dummy);
size_t oracle_dither_params_size(void);
void oracle_dither_fill(void *out, int dither_type, float damping);
// Interpolator preference `dt_interpolation_new(USERPREF)` reads; the
// resample entries pin it per call from the caller's filter name.
void oracle_set_interpolator_pref(const char *name);
// Direct resample: `entry` selects resample/resample_roi/resample_tile
// (0/1/2), `filter` the `dt_interpolation_type` (0-3), `pref` the
// preference string pinned for the call.
void oracle_resample(int entry, int filter, float *out, const oracle_roi *roi_out,
                     const float *in, const oracle_roi *roi_in, const char *pref);
// Direct 4-channel sample: `linestride` is width * 4 floats (tight rows).
void oracle_pixel4c(int filter, const float *in, float *out, float x, float y,
                    int width, int height);
// Direct dither run (commit + process, identity geometry): `levels` is the
// `dt_imageio_levels_t` bits, `fast` sets the FAST pipe bit. Returns 0.
int oracle_dither_run(int dither_type, float damping, int pipe_type, int levels,
                      const float *in, float *out, int width, int height, float scale,
                      int fast);

// Direct finalscale geometry/process/tiling (identity dev, gui-fullpipe
// gate off): `buf_in` + `tiling` + pipe type per call, `pref` pins the
// interpolator for the run.
void oracle_finalscale_roi(const oracle_roi *rout, oracle_roi *rin, int buf_w, int buf_h,
                           int pipe_type, int tiling);
void oracle_finalscale_run(int exporting, int tiling, int buf_w, int buf_h, const float *in,
                           float *out, const oracle_roi *rin, const oracle_roi *rout,
                           const char *pref);
void oracle_finalscale_tiling(const oracle_roi *rin, const oracle_roi *rout, float *out5);

// --- gaussian / bilinear direct entries (B7-1) ---
// Eight Deriche IIR coefficients `[a0, a1, a2, a3, b1, b2, coefp, coefn]`
// (the coefficient gate compares these before any pixel).
void oracle_gaussian_params(float sigma, int order, float *out8);
// Direct blur: init + `dt_gaussian_blur` / `dt_gaussian_blur_4c` + free.
// Returns 0, or 1 when the blur fails to allocate.
int oracle_gaussian_blur(int width, int height, int channels, const float *max, const float *min,
                         float sigma, int order, const float *in, float *out);
int oracle_gaussian_blur_4c(int width, int height, int channels, const float *max, const float *min,
                            float sigma, int order, const float *in, float *out);
// Direct `interpolate_bilinear` between two tight `ch`-channel planes.
void oracle_interpolate_bilinear(const float *in, int w_in, int h_in, float *out, int w_out,
                                 int h_out, int ch);

// --- cacorrect direct entries (B7-2) ---
// Params fill + size, so Rust never mirrors the C struct layout.
void oracle_cacorrect_fill(void *out, int avoidshift, int iterations);
// Direct run: verbatim commit + process over one tight mono plane.
// `pipe_type` carries the `dt_dev_pixelpipe_type_t` bits, `fast` ORs the
// FAST bit (the `run_fast` leg); `processed_maximum` feeds the scaler,
// `filters` the piece CFA, `bayer` the commit gate. Returns 0.
int oracle_cacorrect_run(int avoidshift, int iterations, int pipe_type, int fast,
                         const float *processed_maximum, unsigned int filters, int bayer,
                         const float *in, float *out, int width, int height, float scale);
// Direct roi pair: `buf_w`/`buf_h` feed `piece->buf_in` for the `roi_in` leg.
void oracle_cacorrect_roi_out(const oracle_roi *rin, oracle_roi *rout);
void oracle_cacorrect_roi_in(const oracle_roi *rout, oracle_roi *rin, int buf_w, int buf_h);

// --- cacorrectrgb direct entries (B7-3) ---
// Params fill + size, so Rust never mirrors the C struct layout.
void oracle_cacorrectrgb_fill(void *out, int guide, float radius, float strength, int mode,
                              int refine);
// Direct run: verbatim commit + process over one tight 4-channel plane.
// `iscale` feeds the piece zoom term (the chain always runs 1.0).
// Returns 0.
int oracle_cacorrectrgb_run(int guide, float radius, float strength, int mode, int refine,
                            float iscale, const float *in, float *out, int width, int height,
                            float scale);
// Direct tiling callback at explicit params, iscale, and rois, answering
// the five floats (factor, maxbuf, overhead, overlap, align).
void oracle_cacorrectrgb_tiling(int guide, float radius, float strength, int mode, int refine,
                                float iscale, const oracle_roi *rin, const oracle_roi *rout,
                                float *out5);

// --- tiling roi direct entries (B8-4b) ---
// One produced tile: the four rois `_default_process_tiling_roi` computes
// for it. `iroi_good`/`oroi_good` are the good part, `iroi_full`/`oroi_full`
// the regions passed to `process`.
typedef struct oracle_tile
{
  oracle_roi iroi_good;
  oracle_roi oroi_good;
  oracle_roi iroi_full;
  oracle_roi oroi_full;
} oracle_tile;

struct dt_iop_module_t;
struct dt_dev_pixelpipe_iop_t;
struct dt_dev_pixelpipe_t;
struct dt_iop_buffer_dsc_t;

// Runs the verbatim `default_process_tiling` with an already wired module
// and piece. `available`/`singlebuffer` are the injected pipe-memory probes;
// `nm_iters` is the last `_simplex: N` log line (-1 when absent);
// `fell_back` reports the standard-processing fallback. Returns 0.
int oracle_tiling_execute(struct dt_iop_module_t *self,
                          struct dt_dev_pixelpipe_iop_t *piece, const void *ivoid,
                          void *ovoid, const oracle_roi *rin, const oracle_roi *rout,
                          int in_bpp, size_t available, size_t singlebuffer,
                          oracle_tile *tiles, int tiles_cap, int *tiles_n,
                          float *processed_maximum, int *nm_iters, int *fell_back);

// 4-channel float output descriptor for the fake/lens entries.
void oracle_tiling_output_format(struct dt_iop_module_t *self,
                                 struct dt_dev_pixelpipe_t *pipe,
                                 struct dt_dev_pixelpipe_iop_t *piece,
                                 struct dt_iop_buffer_dsc_t *dsc);

// Non-RAW colorspace answer for `dt_dev_prepare_piece_cfa` (the tiling
// entries are RGB-only; a NULL pointer here would crash that helper).
int oracle_tiling_rgb_colorspace(struct dt_iop_module_t *self,
                                 struct dt_dev_pixelpipe_t *pipe,
                                 struct dt_dev_pixelpipe_iop_t *piece);

// Fake-module entry: identity/quadratic/noisy `modify_roi_in` + position
// pixels. `tiling_mode` 0 = default callback, 1 = custom factor/maxbuf/
// overhead/overlap/align; `roi_mode` 0 identity, 1 quadratic, 2 noisy.
int oracle_tiling_fake_run(const oracle_roi *rin, const oracle_roi *rout,
                           const float *input, float *output, size_t available,
                           size_t singlebuffer, int flags, int tiling_mode, float factor,
                           float maxbuf, unsigned overhead, unsigned overlap, unsigned align,
                           int roi_mode, int32_t full_w, int32_t full_h, oracle_tile *tiles,
                           int tiles_cap, int *tiles_n, float *processed_maximum,
                           int *nm_iters, int *fell_back);

// Verbatim `default_tiling_callback` for explicit flags and rois.
int oracle_tiling_default_callback(int flags, int32_t in_w, int32_t in_h, int32_t out_w,
                                   int32_t out_h, float *out5);

// One dimensions-row record: a stage's `buf_in`/`buf_out` anchors after
// the verbatim `dt_dev_pixelpipe_get_dimensions` ran.
typedef struct oracle_dims_row
{
  oracle_roi buf_in;
  oracle_roi buf_out;
} oracle_dims_row;

// Geometry roi probes (flip_tu.c / cropgeom_tu.c): explicit params, pipe
// type, image anchors, and buf anchors in; mapped roi out. Commit runs
// inside, like the chain does before sizing.
int oracle_flip_roi(int want_out, int orientation, int img_orientation,
                    const oracle_roi *buf_in, const oracle_roi *buf_out,
                    const oracle_roi *in, oracle_roi *out);
int oracle_cropgeom_roi(int want_out, float cx, float cy, float cw, float ch, int ratio_n,
                        int ratio_d, int pipe_type, int32_t sensor_w, int32_t sensor_h,
                        const oracle_roi *buf_in, const oracle_roi *buf_out,
                        const oracle_roi *in, oracle_roi *out);
// Geometry distort probes over `n` xy pairs in place; `out_ran` reports
// the verbatim return. `processed_scale` is `piece->processed_roi_out.scale`
// (flip's mirror-axis placement reads it).
int oracle_flip_distort(int orientation, int img_orientation, int32_t buf_w, int32_t buf_h,
                        float processed_scale, int back, float *pts, int n, int *out_ran);
// Geometry process probe: one RGBA tile through the verbatim `process` with
// explicit `rin`/`rout` and a full-frame `buf_in` anchor.
int oracle_flip_process(int orientation, int img_orientation, int32_t buf_w, int32_t buf_h,
                        const oracle_roi *rin, const oracle_roi *rout,
                        const float *in, float *out);
int oracle_cropgeom_distort(float cx, float cy, float cw, float ch, int ratio_n, int ratio_d,
                            int pipe_type, int32_t sensor_w, int32_t sensor_h, int32_t buf_w,
                            int32_t buf_h, int back, float *pts, int n, int *out_ran);
// Dimensions probe (dims_tu.c): `count` module names with param blobs run
// through the verbatim row walk; one `oracle_dims_row` per stage out plus
// the final size. `names` entries are "flip", "crop", or "finalscale"
// (identity sizing); `blobs[i]` is the module's params struct bytes.
int oracle_dimensions(const char **names, const void **blobs, const int *blob_lens, int count,
                      int pipe_type, int img_orientation, int32_t sensor_w, int32_t sensor_h,
                      int32_t width_in, int32_t height_in, oracle_dims_row *rows, int *out_w,
                      int *out_h);

#ifdef __cplusplus
}
#endif
