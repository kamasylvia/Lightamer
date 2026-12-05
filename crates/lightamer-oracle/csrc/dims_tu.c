// SPDX-License-Identifier: GPL-3.0-or-later
// Glue: the verbatim dimensions row (`dt_dev_pixelpipe_get_dimensions`
// plus its `_skip_piece_on_tags` predicate) plus a probe that runs it over
// geometry stages. The probe commits each stage from its param blob, pins
// `enabled`/`iop_order` so nothing skips, builds the two GLists upstream
// walks, and reads the `buf_in`/`buf_out` anchors back. `finalscale` has
// no `modify_roi_out` upstream (identity default), so its stage wires the
// identity glue below. Unknown module names refuse loudly.
#include "dt_shim.h"

#include "oracle_abi.h"

#include "pipe_type_enum.inc"
#include "pipe_canvas_pred.inc"
#include "flip_orientation.inc"
#include "flip_types.inc"
#include "cropgeom_types.inc"
// glib list builders (linked, no header included here): declared
// explicitly — an implicit `int` return would truncate the pointer.
GList *g_list_append(GList *list, void *data);
void g_list_free(GList *list);

void flip_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                    dt_dev_pixelpipe_iop_t *piece);
void flip_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                       dt_dev_pixelpipe_iop_t *piece);
void flip_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                        dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void flip_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                         dt_iop_roi_t *roi_out, const dt_iop_roi_t *roi_in);
void cropgeom_init_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                        dt_dev_pixelpipe_iop_t *piece);
void cropgeom_cleanup_pipe(dt_iop_module_t *self, dt_dev_pixelpipe_t *pipe,
                           dt_dev_pixelpipe_iop_t *piece);
void cropgeom_commit_params(dt_iop_module_t *self, dt_iop_params_t *params,
                            dt_dev_pixelpipe_t *pipe, dt_dev_pixelpipe_iop_t *piece);
void cropgeom_modify_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                             dt_iop_roi_t *roi_out, const dt_iop_roi_t *roi_in);

#include "dims_skip.inc"
#include "dims_get.inc"

#define DIMS_MAX_STAGES 8

static void dims_identity_roi_out(dt_iop_module_t *self, dt_dev_pixelpipe_iop_t *piece,
                                  dt_iop_roi_t *roi_out, const dt_iop_roi_t *roi_in)
{
  (void)self;
  (void)piece;
  *roi_out = *roi_in;
}

int oracle_dimensions(const char **names, const void **blobs, const int *blob_lens, int count,
                      int pipe_type, int img_orientation, int32_t sensor_w, int32_t sensor_h,
                      int32_t width_in, int32_t height_in, oracle_dims_row *rows, int *out_w,
                      int *out_h)
{
  if(!names || !blobs || !blob_lens || !rows || !out_w || !out_h) return 1;
  if(count <= 0 || count > DIMS_MAX_STAGES) return 1;
  if(width_in <= 0 || height_in <= 0) return 1;
  static _Thread_local dt_develop_t dev;
  memset(&dev, 0, sizeof(dev));
  dev.image_storage.orientation = img_orientation;
  dev.image_storage.p_width = sensor_w;
  dev.image_storage.p_height = sensor_h;
  dt_dev_pixelpipe_t pipe;
  memset(&pipe, 0, sizeof(pipe));
  pipe.type = pipe_type;
  pthread_mutex_init(&pipe.busy_mutex.mutex, NULL);
  dt_iop_module_t modules[DIMS_MAX_STAGES];
  dt_dev_pixelpipe_iop_t pieces[DIMS_MAX_STAGES];
  memset(modules, 0, sizeof(modules));
  memset(pieces, 0, sizeof(pieces));
  int built = 0;
  for(int i = 0; i < count; i++)
  {
    if(!names[i] || !blobs[i]) goto fail;
    dt_iop_module_t *module = &modules[i];
    dt_dev_pixelpipe_iop_t *piece = &pieces[i];
    module->dev = &dev;
    module->op = names[i];
    module->iop_order = i;
    piece->pipe = &pipe;
    piece->module = module;
    piece->enabled = TRUE;
    if(strcmp(names[i], "flip") == 0)
    {
      if(blob_lens[i] != (int)sizeof(dt_iop_flip_params_t)) goto fail;
      module->modify_roi_out = flip_modify_roi_out;
      flip_init_pipe(module, &pipe, piece);
      flip_commit_params(module, (dt_iop_params_t *)blobs[i], &pipe, piece);
    }
    else if(strcmp(names[i], "crop") == 0)
    {
      if(blob_lens[i] != (int)sizeof(dt_iop_crop_params_t)) goto fail;
      module->modify_roi_out = cropgeom_modify_roi_out;
      cropgeom_init_pipe(module, &pipe, piece);
      cropgeom_commit_params(module, (dt_iop_params_t *)blobs[i], &pipe, piece);
    }
    else if(strcmp(names[i], "finalscale") == 0)
    {
      module->modify_roi_out = dims_identity_roi_out;
    }
    else
    {
      goto fail;
    }
    pipe.iop = g_list_append(pipe.iop, module);
    pipe.nodes = g_list_append(pipe.nodes, piece);
    built = i + 1;
  }
  dt_dev_pixelpipe_get_dimensions(&pipe, &dev, width_in, height_in, out_w, out_h);
  for(int i = 0; i < count; i++)
  {
    rows[i].buf_in.x = pieces[i].buf_in.x;
    rows[i].buf_in.y = pieces[i].buf_in.y;
    rows[i].buf_in.width = pieces[i].buf_in.width;
    rows[i].buf_in.height = pieces[i].buf_in.height;
    rows[i].buf_in.scale = pieces[i].buf_in.scale;
    rows[i].buf_out.x = pieces[i].buf_out.x;
    rows[i].buf_out.y = pieces[i].buf_out.y;
    rows[i].buf_out.width = pieces[i].buf_out.width;
    rows[i].buf_out.height = pieces[i].buf_out.height;
    rows[i].buf_out.scale = pieces[i].buf_out.scale;
  }
  for(int i = 0; i < count; i++)
  {
    if(strcmp(names[i], "flip") == 0)
      flip_cleanup_pipe(&modules[i], &pipe, &pieces[i]);
    else if(strcmp(names[i], "crop") == 0)
      cropgeom_cleanup_pipe(&modules[i], &pipe, &pieces[i]);
  }
  g_list_free(pipe.iop);
  g_list_free(pipe.nodes);
  pthread_mutex_destroy(&pipe.busy_mutex.mutex);
  return 0;
fail:
  for(int i = 0; i < built; i++)
  {
    if(strcmp(names[i], "flip") == 0)
      flip_cleanup_pipe(&modules[i], &pipe, &pieces[i]);
    else if(strcmp(names[i], "crop") == 0)
      cropgeom_cleanup_pipe(&modules[i], &pipe, &pieces[i]);
  }
  g_list_free(pipe.iop);
  g_list_free(pipe.nodes);
  pthread_mutex_destroy(&pipe.busy_mutex.mutex);
  return 1;
}
