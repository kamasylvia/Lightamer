// SPDX-License-Identifier: GPL-3.0-or-later
// Tiling oracle TU (B8-4b): verbatim darktable tiling.c fragments plus the
// glue that wires module callbacks, records the per-tile rois, and injects
// the pipe memory probes. Test-only; product code is pure Rust.
#include "dt_shim.h"
#include "oracle_abi.h"

#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "highlights_simd.inc" // for_four_channels

// `src/develop/tiling.h:25-41`; the shim only forward-declares it for the
// module function pointers.
typedef struct dt_develop_tiling_t
{
  float factor;
  float factor_cl;
  float maxbuf;
  float maxbuf_cl;
  unsigned overhead;
  unsigned overlap;
  unsigned align;
} dt_develop_tiling_t;

size_t dt_iop_buffer_dsc_to_bpp(const struct dt_iop_buffer_dsc_t *dsc);

// Upstream values (`src/develop/imageop.h:92-94`); the legacy
// IOP_FLAGS_ALLOW_TILING shim value is intentionally not changed.
#define TILING_FLAG_ALLOW (1 << 4)
#define TILING_FLAG_FULL_ROI (1 << 6)

static _Thread_local size_t tiling_available_mem = 0;
static _Thread_local size_t tiling_singlebuffer_mem = 0;
static _Thread_local int tiling_simplex_iters = -1;
static _Thread_local int tiling_fell_back = 0;

size_t dt_get_available_pipe_mem(const dt_dev_pixelpipe_t *pipe)
{
  (void)pipe;
  return tiling_available_mem;
}

size_t dt_get_singlebuffer_mem(void)
{
  return tiling_singlebuffer_mem;
}

// Captures the only two upstream diagnostics the gates need: the final
// simplex iteration count and the fallback marker. Other lines stay silent.
static void tiling_log_print(int level, const char *fmt, ...)
{
  (void)level;
  char buf[512];
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(buf, sizeof(buf), fmt, ap);
  va_end(ap);
  int iters = 0;
  if(sscanf(buf, "[_nm_fit_output_to_input_roi] _simplex: %d", &iters) == 1)
    tiling_simplex_iters = iters;
  if(strstr(buf, "fall back to standard processing") || strstr(buf, "can not handle requested roi")
     || strstr(buf, "gave up tiling"))
    tiling_fell_back = 1;
}

#define dt_print tiling_log_print

// Per-tile plan recorder: `_print_roi` is debug-only and not extracted; the
// fragments call this same-signature hook with the good/final labels.
typedef struct
{
  dt_iop_roi_t iroi_good;
  dt_iop_roi_t oroi_good;
  dt_iop_roi_t iroi_full;
  dt_iop_roi_t oroi_full;
} tiling_record_t;

static _Thread_local tiling_record_t tiling_records[10000];
static _Thread_local int tiling_record_count = 0;
static _Thread_local int tiling_have_good = 0;
static _Thread_local tiling_record_t tiling_current;

static void _print_roi(const dt_iop_roi_t *roi, const char *label)
{
  if(strcmp(label, "tile iroi_good") == 0)
  {
    tiling_current.iroi_good = *roi;
    tiling_have_good = 1;
  }
  else if(strcmp(label, "tile oroi_good") == 0)
  {
    tiling_current.oroi_good = *roi;
  }
  else if(strcmp(label, "tile iroi_full final") == 0)
  {
    tiling_current.iroi_full = *roi;
  }
  else if(strcmp(label, "tile oroi_full final") == 0)
  {
    tiling_current.oroi_full = *roi;
    if(tiling_have_good && tiling_record_count < 10000)
      tiling_records[tiling_record_count++] = tiling_current;
    tiling_have_good = 0;
  }
}

#include "tiling_reserve.inc"
#include "tiling_align.inc"
#include "tiling_maximum.inc"
#include "tiling_nm.inc"
#include "tiling_nm_fit.inc"
#include "tiling_fit.inc"
#include "tiling_ptp.inc"
#include "tiling_roi.inc"
#include "tiling_dispatch.inc"
#include "tiling_callback.inc"
#include "tiling_bpp.inc"

int oracle_tiling_rgb_colorspace(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                                 dt_dev_pixelpipe_iop_t *piece)
{
  (void)self;
  (void)pipe;
  (void)piece;
  return IOP_CS_RGB;
}

void oracle_tiling_output_format(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                                 dt_dev_pixelpipe_iop_t *piece, dt_iop_buffer_dsc_t *dsc)
{
  (void)self;
  (void)pipe;
  (void)piece;
  dsc->channels = 4;
  dsc->datatype = TYPE_FLOAT;
}

int oracle_tiling_execute(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                          const void *ivoid, void *ovoid, const oracle_roi *rin,
                          const oracle_roi *rout, int in_bpp, size_t available,
                          size_t singlebuffer, oracle_tile *tiles, int tiles_cap, int *tiles_n,
                          float *processed_maximum, int *nm_iters, int *fell_back)
{
  if(!self || !piece || !piece->pipe || !ivoid || !ovoid || !rin || !rout || !tiles_n
     || !processed_maximum || !nm_iters || !fell_back)
    return 1;
  if(!self->process || !self->modify_roi_in || !self->tiling_callback || !self->output_format)
    return 1;
  tiling_available_mem = available;
  tiling_singlebuffer_mem = singlebuffer;
  tiling_record_count = 0;
  tiling_have_good = 0;
  tiling_simplex_iters = -1;
  tiling_fell_back = 0;
  const dt_iop_roi_t ri = { rin->x, rin->y, rin->width, rin->height, rin->scale };
  const dt_iop_roi_t ro = { rout->x, rout->y, rout->width, rout->height, rout->scale };
  default_process_tiling(self, piece, ivoid, ovoid, &ri, &ro, in_bpp);
  int n = 0;
  for(int i = 0; i < tiling_record_count && i < tiles_cap; i++)
  {
    if(!tiles) break;
    tiles[n].iroi_good = (oracle_roi){ tiling_records[i].iroi_good.x,
                                       tiling_records[i].iroi_good.y,
                                       tiling_records[i].iroi_good.width,
                                       tiling_records[i].iroi_good.height,
                                       tiling_records[i].iroi_good.scale };
    tiles[n].oroi_good = (oracle_roi){ tiling_records[i].oroi_good.x,
                                       tiling_records[i].oroi_good.y,
                                       tiling_records[i].oroi_good.width,
                                       tiling_records[i].oroi_good.height,
                                       tiling_records[i].oroi_good.scale };
    tiles[n].iroi_full = (oracle_roi){ tiling_records[i].iroi_full.x,
                                       tiling_records[i].iroi_full.y,
                                       tiling_records[i].iroi_full.width,
                                       tiling_records[i].iroi_full.height,
                                       tiling_records[i].iroi_full.scale };
    tiles[n].oroi_full = (oracle_roi){ tiling_records[i].oroi_full.x,
                                       tiling_records[i].oroi_full.y,
                                       tiling_records[i].oroi_full.width,
                                       tiling_records[i].oroi_full.height,
                                       tiling_records[i].oroi_full.scale };
    n++;
  }
  *tiles_n = tiling_record_count;
  *nm_iters = tiling_simplex_iters;
  *fell_back = tiling_fell_back;
  for_four_channels(k) processed_maximum[k] = piece->pipe->dsc.processed_maximum[k];
  return 0;
}

// --- fake-module entry ----------------------------------------------------
static _Thread_local int tiling_fake_flags = 0;
static _Thread_local int tiling_custom_tiling = 0;
static _Thread_local float tiling_custom_factor = 1.0f;
static _Thread_local float tiling_custom_maxbuf = 1.0f;
static _Thread_local unsigned tiling_custom_overhead = 0;
static _Thread_local unsigned tiling_custom_overlap = 0;
static _Thread_local unsigned tiling_custom_align = 1;
static _Thread_local int tiling_roi_mode = 0;
static _Thread_local uint32_t tiling_noise = 0x12345678u;

static int fake_flags(void)
{
  return tiling_fake_flags;
}

static void fake_modify_roi_in(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                               const dt_iop_roi_t *const roi_out, dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_in = *roi_out;
  if(tiling_roi_mode == 1)
  {
    const int dw = (roi_out->width * roi_out->width) / 97;
    const int dh = (roi_out->height * roi_out->height) / 89;
    roi_in->x -= dw;
    roi_in->width += dw;
    roi_in->y -= dh;
    roi_in->height += dh;
  }
  else if(tiling_roi_mode == 2)
  {
    tiling_noise = tiling_noise * 1664525u + 1013904223u;
    const uint32_t mixed = tiling_noise ^ (tiling_noise >> 16);
    const int dw = (int)(mixed % 10000u) + 1;
    const int dh = (int)((mixed >> 8) % 10000u) + 1;
    roi_in->x -= dw;
    roi_in->width += dw;
    roi_in->y -= dh;
    roi_in->height += dh;
  }
}

static void fake_process(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         const void *const ivoid, void *const ovoid,
                         const dt_iop_roi_t *const roi_in, const dt_iop_roi_t *const roi_out)
{
  (void)self;
  (void)piece;
  (void)ivoid;
  (void)roi_in;
  float *out = (float *)ovoid;
  for(int y = 0; y < roi_out->height; y++)
    for(int x = 0; x < roi_out->width; x++)
    {
      const int gx = roi_out->x + x;
      const int gy = roi_out->y + y;
      const float v = (float)(gx * 131 + gy);
      float *p = out + ((size_t)y * roi_out->width + x) * 4;
      p[0] = v;
      p[1] = v;
      p[2] = v;
      p[3] = v;
    }
}

static void fake_tiling_callback(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                 const dt_iop_roi_t *roi_in, const dt_iop_roi_t *roi_out,
                                 struct dt_develop_tiling_t *tiling)
{
  if(!tiling_custom_tiling)
  {
    default_tiling_callback(self, piece, roi_in, roi_out, tiling);
    return;
  }
  tiling->factor = tiling_custom_factor;
  tiling->factor_cl = tiling_custom_factor;
  tiling->maxbuf = tiling_custom_maxbuf;
  tiling->maxbuf_cl = tiling_custom_maxbuf;
  tiling->overhead = tiling_custom_overhead;
  tiling->overlap = tiling_custom_overlap;
  tiling->align = tiling_custom_align;
}

int oracle_tiling_fake_run(const oracle_roi *rin, const oracle_roi *rout, const float *input,
                           float *output, size_t available, size_t singlebuffer, int flags,
                           int tiling_mode, float factor, float maxbuf, unsigned overhead,
                           unsigned overlap, unsigned align, int roi_mode, int32_t full_w,
                           int32_t full_h, oracle_tile *tiles, int tiles_cap, int *tiles_n,
                           float *processed_maximum, int *nm_iters, int *fell_back)
{
  if(!rin || !rout || !input || !output || !tiles_n || !processed_maximum || !nm_iters
     || !fell_back)
    return 1;
  dt_develop_t dev;
  dt_iop_module_t self;
  dt_dev_pixelpipe_t pipe;
  dt_dev_pixelpipe_iop_t piece;
  memset(&dev, 0, sizeof(dev));
  memset(&self, 0, sizeof(self));
  memset(&pipe, 0, sizeof(pipe));
  memset(&piece, 0, sizeof(piece));
  self.dev = &dev;
  self.op = "oracle-tiling-fake";
  self.process = fake_process;
  self.modify_roi_in = fake_modify_roi_in;
  self.tiling_callback = fake_tiling_callback;
  self.output_format = oracle_tiling_output_format;
  self.input_colorspace = oracle_tiling_rgb_colorspace;
  self.default_colorspace = oracle_tiling_rgb_colorspace;
  self.flags = fake_flags;
  piece.module = &self;
  piece.pipe = &pipe;
  piece.enabled = TRUE;
  piece.colors = 4;
  piece.iwidth = full_w;
  piece.iheight = full_h;
  piece.buf_in = (dt_iop_roi_t){ 0, 0, full_w, full_h, 1.0f };
  pipe.iwidth = full_w;
  pipe.iheight = full_h;
  pipe.iscale = 1.0f;
  for_four_channels(k) pipe.dsc.processed_maximum[k] = 1.0f;
  tiling_fake_flags = flags;
  tiling_custom_tiling = tiling_mode != 0;
  tiling_custom_factor = factor;
  tiling_custom_maxbuf = maxbuf;
  tiling_custom_overhead = overhead;
  tiling_custom_overlap = overlap;
  tiling_custom_align = align;
  tiling_roi_mode = roi_mode;
  tiling_noise = 0x12345678u;
  return oracle_tiling_execute(&self, &piece, input, output, rin, rout, 16, available,
                               singlebuffer, tiles, tiles_cap, tiles_n, processed_maximum,
                               nm_iters, fell_back);
}

int oracle_tiling_default_callback(int flags, int32_t in_w, int32_t in_h, int32_t out_w,
                                   int32_t out_h, float *out5)
{
  if(!out5) return 1;
  dt_iop_module_t self;
  memset(&self, 0, sizeof(self));
  tiling_fake_flags = flags;
  self.flags = fake_flags;
  struct dt_develop_tiling_t tiling;
  memset(&tiling, 0, sizeof(tiling));
  const dt_iop_roi_t rin = { 0, 0, in_w, in_h, 1.0f };
  const dt_iop_roi_t rout = { 0, 0, out_w, out_h, 1.0f };
  default_tiling_callback(&self, NULL, &rin, &rout, &tiling);
  out5[0] = tiling.factor;
  out5[1] = tiling.maxbuf;
  out5[2] = (float)tiling.overhead;
  out5[3] = (float)tiling.overlap;
  out5[4] = (float)tiling.align;
  return 0;
}
