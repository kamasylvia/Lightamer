// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim exposure + histogram fragments
// in dependency order. Upstream callback names collide across modules
// (every iop defines `process`/`commit_params`/`reload_defaults`), so the
// common names are macro-renamed to exposure_* before the verbatim
// includes; the .inc bytes stay untouched. The OpenCL path, presets,
// legacy params, the color picker, and the GUI are not extracted: pixels,
// commit, defaults, and the deflicker histogram are what the gates compare.
#include "dt_shim.h"

#include <float.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "highlights_simd.inc"
#include "pipe_type_enum.inc"
#include "temperature_preview_pred.inc"
#include "exposure_hist_roi.inc"
#include "exposure_hist_types.inc"
#include "exposure_types.inc"
#include "exposure_exif_sentinel.inc"
#include "exposure_sqrt2.inc"

// Compile-only declarations for the unreached histogram arms (RGB/Lab/LCh
// workers come along with the verbatim `dt_histogram_helper` switch but
// never run: every gate passes `IOP_CS_RAW`). Signatures mirror upstream
// (`iop_profile.h:569`, `colorspaces_inline_conversions.h:804`); the
// definitions abort because the switch takes every worker's address, which
// keeps the call sites linked.
static float dt_ioppr_compensate_middle_grey(const float x, const void *profile_info)
{
  (void)x;
  (void)profile_info;
  fprintf(stderr, "oracle: compensated RGB histogram requested, want IOP_CS_RAW\n");
  abort();
}
static void dt_Lab_2_LCH(const float *Lab, float *LCH)
{
  (void)Lab;
  (void)LCH;
  fprintf(stderr, "oracle: Lab histogram requested, want IOP_CS_RAW\n");
  abort();
}

// Compile-only GUI data shape: the setup/defaults fragments declare and
// touch three fields behind `gui_data`, which is always NULL here, so the
// layout is never observed. Only the touched fields exist.
typedef struct dt_iop_exposure_gui_data_t
{
  GtkWidget *compensate_exposure_bias;
  GtkWidget *compensate_hilite_preserv;
  float deflicker_computed_exposure;
} dt_iop_exposure_gui_data_t;

#include "exposure_histogram.inc"

static gboolean _show_computed(void *user_data)
{
  (void)user_data;
  fprintf(stderr, "oracle: deflicker label update requested, gui_data must be NULL\n");
  abort();
}

#include "exposure_histprep.inc"
#include "exposure_ev.inc"
#include "exposure_setup.inc"
#include "exposure_bias.inc"

#define process exposure_process
#define commit_params exposure_commit_params
#define reload_defaults exposure_reload_defaults
#define init_pipe exposure_init_pipe
#define cleanup_pipe exposure_cleanup_pipe
#include "exposure_process.inc"
#include "exposure_commit.inc"
#include "exposure_defaults.inc"
#include "exposure_pipe.inc"
#undef process
#undef commit_params
#undef reload_defaults
#undef init_pipe
#undef cleanup_pipe

// --- direct entries --------------------------------------------------------
// The gates call the verbatim callbacks straight at explicit params, image
// facts, and sensor levels: like one chain stage, minus the chain.

static void exposure_fill(dt_iop_exposure_params_t *p, int mode, float black, float exposure,
                          float percentile, float target, int comp_bias, int comp_hilite)
{
  memset(p, 0, sizeof(*p));
  p->mode = (dt_iop_exposure_mode_t)mode;
  p->black = black;
  p->exposure = exposure;
  p->deflicker_percentile = percentile;
  p->deflicker_target_level = target;
  p->compensate_exposure_bias = comp_bias;
  p->compensate_hilite_pres = comp_hilite;
}

// Installs the cached image the histprep/commit/defaults fragments read:
// geometry, RAW flags, buffer descriptor, and EXIF facts.
static void exposure_install_image(dt_image_t *img, int32_t width, int32_t height, int32_t crop_x,
                                   int32_t crop_y, int32_t crop_right, int32_t crop_bottom,
                                   int32_t flags, int buf_channels, int buf_datatype,
                                   float exif_bias, float exif_hilite, float baseline)
{
  memset(img, 0, sizeof(*img));
  img->width = width;
  img->height = height;
  img->crop_x = crop_x;
  img->crop_y = crop_y;
  img->crop_right = crop_right;
  img->crop_bottom = crop_bottom;
  img->flags = flags;
  img->buf_dsc.channels = (unsigned int)buf_channels;
  img->buf_dsc.datatype = (dt_iop_buffer_type_t)buf_datatype;
  img->exif_exposure_bias = exif_bias;
  img->exif_highlight_preservation = exif_hilite;
  img->dng_baseline_exposure = baseline;
  oracle_active_image = img;
}

// Runs verbatim init/commit/process over one RGBA float tile and reports
// every probe the gates compare: the applied black/scale, the deflicker
// correction (recomputed through the verbatim correction function when a
// histogram exists, else the manual total), the linear record, the
// processed maxima, and — when `bins_out` is non-NULL — the 65536-bin
// histogram plus its pixel count (zero bins when no histogram exists).
// `raw` is the width-by-height u16 mosaic the histogram bins; test-only.
int oracle_exposure_run(int mode, float black, float exposure, float percentile, float target,
                        int comp_bias, int comp_hilite, int32_t width, int32_t height,
                        int32_t crop_x, int32_t crop_y, int32_t crop_right, int32_t crop_bottom,
                        int32_t img_flags, int buf_channels, int buf_datatype, float exif_bias,
                        float exif_hilite, float baseline,
                        const uint16_t *raw, uint16_t raw_black, uint16_t raw_white,
                        int scene_referred, int first_instance, int multi_priority,
                        const float *in, float *out, int w, int h, float *out_black,
                        float *out_scale, float *out_correction, int *out_valid, float *out_offset,
                        float *out_lscale, float *out_comp, float *out_pmax, uint32_t *bins_out,
                        uint32_t *pixels_out)
{
  // Automatic storage (not static): parallel test threads share this
  // entry, and every object below dies before the call returns.
  dt_develop_t dev;
  dt_iop_module_t self;
  dt_image_t img;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  self.dev = &dev;
  self.multi_priority = multi_priority;
  dev.image_storage.flags = img_flags;
  dev.image_storage.exif_exposure_bias = exif_bias;
  dev.image_storage.exif_highlight_preservation = exif_hilite;
  dev.image_storage.dng_baseline_exposure = baseline;
  dev.image_storage.buf_dsc.channels = (unsigned int)buf_channels;
  dev.image_storage.buf_dsc.datatype = (dt_iop_buffer_type_t)buf_datatype;
  exposure_install_image(&img, width, height, crop_x, crop_y, crop_right, crop_bottom, img_flags,
                         buf_channels, buf_datatype, exif_bias, exif_hilite, baseline);
  oracle_set_raw_buffer((uint8_t *)raw);
  oracle_set_scene_referred(scene_referred);
  oracle_set_first_instance(first_instance);
  pipe.type = DT_DEV_PIXELPIPE_FULL;
  pipe.iscale = 1.0f;
  pipe.dsc.rawprepare.raw_black_level = raw_black;
  pipe.dsc.rawprepare.raw_white_point = raw_white;
  for(int k = 0; k < 4; k++) pipe.dsc.processed_maximum[k] = 1.0f;
  piece.pipe = &pipe;
  piece.module = &self;
  piece.enabled = TRUE;
  piece.iscale = 1.0f;
  piece.colors = 4;
  piece.process_tiling_ready = TRUE;
  piece.process_cl_ready = TRUE;
  dt_iop_roi_t roi;
  roi.x = 0;
  roi.y = 0;
  roi.width = w;
  roi.height = h;
  roi.scale = 1.0f;
  piece.buf_in = roi;
  dt_iop_exposure_params_t params;
  exposure_fill(&params, mode, black, exposure, percentile, target, comp_bias, comp_hilite);
  exposure_init_pipe(&self, &pipe, &piece);
  exposure_commit_params(&self, (dt_iop_params_t *)&params, &pipe, &piece);
  *out_valid = piece.linear.valid;
  *out_offset = piece.linear.offset;
  *out_lscale = piece.linear.scale;
  *out_comp = piece.linear.compensation;
  exposure_process(&self, &piece, in, out, &roi, &roi);
  dt_iop_exposure_data_t *d = piece.data;
  *out_black = d->black;
  *out_scale = d->scale;
  float correction = d->params.exposure;
  if(d->deflicker && d->deflicker_histogram)
    _compute_deflicker_correction(&d->params, &pipe, d->deflicker_histogram,
                                  &d->deflicker_histogram_stats, &correction);
  *out_correction = correction;
  for(int k = 0; k < 4; k++) out_pmax[k] = pipe.dsc.processed_maximum[k];
  if(bins_out)
  {
    if(d->deflicker_histogram)
    {
      memcpy(bins_out, d->deflicker_histogram, DEFLICKER_BINS_COUNT * sizeof(uint32_t));
      *pixels_out = d->deflicker_histogram_stats.pixels;
    }
    else
    {
      memset(bins_out, 0, DEFLICKER_BINS_COUNT * sizeof(uint32_t));
      *pixels_out = 0;
    }
  }
  exposure_cleanup_pipe(&self, &pipe, &piece);
  return 0;
}

// Runs verbatim reload_defaults and reports the seven params back.
// Percentile/target arrive as distinctive sentinels (upstream leaves them
// untouched); the gates assert they come back unchanged.
void oracle_exposure_defaults(int32_t img_flags, float baseline, int scene_referred,
                              int first_instance, int multi_priority, int *mode, float *exposure,
                              float *black, float *percentile, float *target, int *comp_bias,
                              int *comp_hilite)
{
  // Automatic storage (not static): parallel test threads share this entry.
  dt_develop_t dev;
  dt_iop_module_t self;
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  self.dev = &dev;
  self.multi_priority = multi_priority;
  dev.image_storage.flags = img_flags;
  dev.image_storage.dng_baseline_exposure = baseline;
  oracle_set_scene_referred(scene_referred);
  oracle_set_first_instance(first_instance);
  dt_iop_exposure_params_t defaults;
  memset(&defaults, 0, sizeof(defaults));
  defaults.deflicker_percentile = 111.0f;
  defaults.deflicker_target_level = 222.0f;
  self.default_params = &defaults;
  exposure_reload_defaults(&self);
  *mode = (int)defaults.mode;
  *exposure = defaults.exposure;
  *black = defaults.black;
  *percentile = defaults.deflicker_percentile;
  *target = defaults.deflicker_target_level;
  *comp_bias = defaults.compensate_exposure_bias;
  *comp_hilite = defaults.compensate_hilite_pres;
}
