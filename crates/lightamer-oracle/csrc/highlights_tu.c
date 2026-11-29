// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: includes the shim plus the verbatim highlights fragments in
// dependency order (leaf statics before their callers). Upstream callback
// names collide across modules (every iop defines `process`), so the
// common names are macro-renamed to highlights_* before the verbatim
// includes; the .inc bytes stay untouched. `dt_dev_prepare_piece_cfa` is
// NOT included here (the hotpixels TU already defines it once).
#include "dt_shim.h"

#include <float.h>
#include <limits.h>
#include <stdio.h>
#include <sys/types.h>

#include "highlights_simd.inc"
#include "highlights_math.inc"
#include "highlights_alloc.inc"
#include "highlights_aligned.inc"
#include "highlights_hash.inc"
#include "highlights_fcn.inc"
#include "pipe_type_enum.inc"
#include "pipe_predicates.inc"
#include "highlights_fast_pred.inc"
#include "highlights_copy.inc"
#include "highlights_types.inc"
#include "highlights_magics.inc"
#include "highlights_oppstate.inc"

// --- Unreachable-leg stubs (glue, aborting): `process` names these but no
// oracle run reaches them — the GUI struct stays NULL and the raster gate
// reads FALSE. Each signature copies the upstream one it stands in for. ---

static float *_provide_raster_mask(const dt_iop_roi_t *const roi_in,
                                   const dt_iop_roi_t *const roi_out,
                                   const float *in,
                                   const float clip,
                                   dt_dev_pixelpipe_iop_t *piece)
{
  (void)roi_in;
  (void)roi_out;
  (void)in;
  (void)clip;
  (void)piece;
  fprintf(stderr, "oracle: raster mask requested, the gate must read FALSE\n");
  abort();
  return NULL;
}

static void process_visualize(dt_dev_pixelpipe_iop_t *piece,
                              const void *const ivoid,
                              void *const ovoid,
                              const dt_iop_roi_t *const roi_in,
                              const dt_iop_roi_t *const roi_out,
                              dt_iop_highlights_data_t *d)
{
  (void)piece;
  (void)ivoid;
  (void)ovoid;
  (void)roi_in;
  (void)roi_out;
  (void)d;
  fprintf(stderr, "oracle: visualize requested, gui_data must be NULL\n");
  abort();
}

#include "highlights_ds.inc"
#include "highlights_thread.inc"
#include "highlights_dwt.inc"
#include "highlights_bspline.inc"
#include "highlights_bilinear.inc"
#include "highlights_noise.inc"
#include "highlights_poisson.inc"
#include "highlights_segmath.inc"
#include "highlights_boxfilters.inc"
#include "highlights_imgbuf.inc"
#include "highlights_fill.inc"
#include "highlights_distance_h.inc"
#include "highlights_segmentation.inc"
#include "highlights_distance.inc"
#include "highlights_gauss.inc"
#include "highlights_refavg.inc"
#include "highlights_inpaint.inc"
#include "highlights_opposed.inc"
#include "highlights_lch.inc"
#include "highlights_laplacian.inc"
#include "highlights_segcand.inc"
#include "highlights_segbased.inc"

#define process highlights_process
#define commit_params highlights_commit_params
#define init_pipe highlights_init_pipe
#define cleanup_pipe highlights_cleanup_pipe
#define modify_roi_out highlights_modify_roi_out
#define modify_roi_in highlights_modify_roi_in
#include "highlights_clip.inc"
#include "highlights_process.inc"
#include "highlights_commit.inc"
#include "highlights_roi.inc"
#include "highlights_pipe.inc"
#undef process
#undef commit_params
#undef init_pipe
#undef cleanup_pipe
#undef modify_roi_out
#undef modify_roi_in

// --- opposed-cache reset (glue): the file-static `img_opp*` trio caches one
// chrominance keyed by a whole-history hash; the Rust side calls this under
// its opposed lock before every highlights run, so each run recomputes from
// its own tile like a fresh upstream process. Without the reset, two tiles
// sharing clip and late-correction would collide on the stub piece hash. ---
void oracle_highlights_reset_opp_cache(void)
{
  for(int c = 0; c < 4; c++) img_oppchroma[c] = 0.0f;
  img_oppclipped = TRUE;
  img_opphash = ULLONG_MAX;
}

// --- segmentation probe (glue, test-only): runs the verbatim combine +
// segmentize over a caller-supplied mask so Rust tests compare the segment
// table (ids, boxes, sizes) exactly. `bbox_out` holds five ints per slot
// (xmin, xmax, ymin, ymax, size); `meta_out` holds `nr`. Returns nonzero
// when the struct fails to allocate. ---
int oracle_segmentize_probe(const uint32_t *mask, int width, int height,
                             int border, int radius, int slots,
                             uint32_t *data_out, int *bbox_out, int *meta_out)
{
  dt_iop_segmentation_t seg;
  if(dt_segmentation_init_struct(&seg, width, height, border, slots))
    return 1;
  memcpy(seg.data, mask, (size_t)width * height * sizeof(uint32_t));
  dt_segments_combine(&seg, radius);
  dt_segmentize_plane(&seg);
  memcpy(data_out, seg.data, (size_t)width * height * sizeof(uint32_t));
  for(int id = 0; id < seg.slots; id++)
  {
    bbox_out[5 * id + 0] = seg.xmin[id];
    bbox_out[5 * id + 1] = seg.xmax[id];
    bbox_out[5 * id + 2] = seg.ymin[id];
    bbox_out[5 * id + 3] = seg.ymax[id];
    bbox_out[5 * id + 4] = seg.size[id];
  }
  meta_out[0] = seg.nr;
  meta_out[1] = seg.slots;
  dt_segmentation_free_struct(&seg);
  return 0;
}
