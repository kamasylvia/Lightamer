// SPDX-License-Identifier: GPL-3.0-or-later
// Glue for the colorin oracle row: params fill/read (scalar fields only, so
// Rust never mirrors the C struct layout) and the built-in profile registry
// the verbatim commit looks its profiles up in.
#include "dt_shim.h"

#include <stdlib.h>
#include <string.h>

#include <lcms2.h>

#include "colorin_types.inc"

size_t oracle_colorin_params_size(void)
{
  return sizeof(dt_iop_colorin_params_t);
}

void oracle_colorin_fill(void *out, int type, const char *filename, int intent, int normalize,
                         int blue_mapping, int type_work, const char *filename_work,
                         int output_rgb)
{
  dt_iop_colorin_params_t *p = (dt_iop_colorin_params_t *)out;
  memset(p, 0, sizeof(*p));
  p->type = (dt_colorspaces_color_profile_type_t)type;
  if(filename)
    dt_strlcpy_fixed_to_fixed(p->filename, sizeof(p->filename), filename, strlen(filename) + 1);
  p->intent = (dt_iop_color_intent_t)intent;
  p->normalize = (dt_iop_color_normalize_t)normalize;
  p->blue_mapping = blue_mapping;
  p->type_work = (dt_colorspaces_color_profile_type_t)type_work;
  if(filename_work)
    dt_strlcpy_fixed_to_fixed(p->filename_work, sizeof(p->filename_work), filename_work,
                              strlen(filename_work) + 1);
  p->output_rgb = output_rgb;
}

void oracle_colorin_read(const void *params, int *type, int *intent, int *normalize,
                         int *blue_mapping, int *type_work, int *output_rgb)
{
  const dt_iop_colorin_params_t *p = (const dt_iop_colorin_params_t *)params;
  *type = (int)p->type;
  *intent = (int)p->intent;
  *normalize = (int)p->normalize;
  *blue_mapping = p->blue_mapping ? 1 : 0;
  *type_work = (int)p->type_work;
  *output_rgb = p->output_rgb ? 1 : 0;
}

// Upstream fills this list in dt_colorspaces_init (roots, ICC file scan,
// display profiles, prefs). This registry carries exactly the built-in
// profiles colorin can pick, all offered in every direction, which is what
// upstream offers too for these types.
static dt_colorspaces_t registry;
static int registry_ready = 0;

static void add_builtin(int type)
{
  cmsHPROFILE profile = oracle_colorspaces_create_builtin(type);
  if(!profile) return;
  dt_colorspaces_color_profile_t *entry = calloc(1, sizeof(*entry));
  if(!entry)
  {
    cmsCloseProfile(profile);
    return;
  }
  entry->type = (dt_colorspaces_color_profile_type_t)type;
  entry->filename[0] = '\0';
  entry->profile = profile;
  const int pos = (int)g_list_length(registry.profiles);
  entry->in_pos = entry->out_pos = entry->work_pos = pos;
  entry->category_pos = -1;
  registry.profiles = g_list_append(registry.profiles, entry);
}

int oracle_colorspaces_init(void)
{
  if(registry_ready) return 0;
  pthread_rwlock_init(&registry.xprofile_lock, NULL);
  darktable.color_profiles = &registry;
  add_builtin(DT_COLORSPACE_SRGB);
  add_builtin(DT_COLORSPACE_ADOBERGB);
  add_builtin(DT_COLORSPACE_LIN_REC709);
  add_builtin(DT_COLORSPACE_LIN_REC2020);
  add_builtin(DT_COLORSPACE_REC709);
  add_builtin(DT_COLORSPACE_PROPHOTO_RGB);
  add_builtin(DT_COLORSPACE_DISPLAY_P3);
  add_builtin(DT_COLORSPACE_XYZ);
  add_builtin(DT_COLORSPACE_LAB);
  registry_ready = 1;
  return registry.profiles ? 0 : 1;
}

int oracle_colorspaces_add_file_profile(const char *path)
{
  if(oracle_colorspaces_init()) return 1;
  cmsHPROFILE profile = cmsOpenProfileFromFile(path, "r");
  if(!profile) return 2;
  dt_colorspaces_color_profile_t *entry = calloc(1, sizeof(*entry));
  if(!entry)
  {
    cmsCloseProfile(profile);
    return 3;
  }
  entry->type = DT_COLORSPACE_FILE;
  dt_strlcpy_fixed_to_fixed(entry->filename, sizeof(entry->filename), path, strlen(path) + 1);
  entry->profile = profile;
  const int pos = (int)g_list_length(registry.profiles);
  entry->in_pos = entry->out_pos = entry->work_pos = pos;
  entry->category_pos = -1;
  registry.profiles = g_list_append(registry.profiles, entry);
  return 0;
}
