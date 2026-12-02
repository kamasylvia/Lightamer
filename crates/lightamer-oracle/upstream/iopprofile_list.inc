dt_ioppr_get_profile_info_from_list(struct dt_develop_t *dev,
                                    const dt_colorspaces_color_profile_type_t profile_type,
                                    const char *profile_filename,
                                    cmsHPROFILE profile)
{
  dt_iop_order_iccprofile_info_t *profile_info = NULL;

  for(GList *profiles = dev->allprofile_info; profiles; profiles = g_list_next(profiles))
  {
    dt_iop_order_iccprofile_info_t *prof = profiles->data;
    if(prof->type == profile_type
       && prof->profile == profile
       && strcmp(prof->filename, profile_filename) == 0)
    {
      profile_info = prof;
      break;
    }
  }

  return profile_info;
}

static dt_iop_order_iccprofile_info_t *
_new_profile_info(const dt_colorspaces_color_profile_type_t profile_type,
                  const char *profile_filename,
                  cmsHPROFILE profile,
                  const int intent,
                  const gboolean check_file)
{
  dt_iop_order_iccprofile_info_t *profile_info =
    dt_alloc1_align_type(dt_iop_order_iccprofile_info_t);
  if(!profile_info) return NULL;
  dt_ioppr_init_profile_info(profile_info, 0);
  if(_ioppr_generate_profile_info(profile_info, profile_type, profile_filename, profile,
                                  intent, check_file))
  {
    dt_ioppr_free_profile_info(profile_info);
    return NULL;
  }
  return profile_info;
}

dt_iop_order_iccprofile_info_t *
dt_ioppr_new_profile_info(const dt_colorspaces_color_profile_type_t profile_type,
                          const char *profile_filename,
                          cmsHPROFILE profile,
                          const int intent)
{
  // the profile, read when the session started, outlives its file
  return _new_profile_info(profile_type, profile_filename, profile, intent, !profile);
}

void dt_ioppr_free_profile_info(dt_iop_order_iccprofile_info_t *profile_info)
{
  if(!profile_info) return;
  dt_ioppr_cleanup_profile_info(profile_info);
  dt_free_align(profile_info);
}

static dt_iop_order_iccprofile_info_t *
_add_profile_info(struct dt_develop_t *dev,
                  const dt_colorspaces_color_profile_type_t profile_type,
                  const char *profile_filename,
                  cmsHPROFILE profile,
                  const int intent)
{
  dt_iop_order_iccprofile_info_t *profile_info =
    dt_ioppr_get_profile_info_from_list(dev, profile_type, profile_filename, profile);
  if(profile_info == NULL)
  {
    profile_info = _new_profile_info(profile_type, profile_filename, profile, intent, TRUE);
    if(profile_info)
      dev->allprofile_info = g_list_append(dev->allprofile_info, profile_info);
  }
  return profile_info;
}

dt_iop_order_iccprofile_info_t *
dt_ioppr_add_profile_info_to_list(struct dt_develop_t *dev,
                                  const dt_colorspaces_color_profile_type_t profile_type,
                                  const char *profile_filename,
                                  const int intent)
{
  const gboolean display = dt_colorspaces_replaced_in_session(profile_type);
  if(display) pthread_rwlock_rdlock(&darktable.color_profiles->xprofile_lock);
  const dt_colorspaces_color_profile_t *entry =
    dt_colorspaces_get_profile(profile_type, profile_filename, DT_PROFILE_DIRECTION_ANY);
  cmsHPROFILE profile = entry ? entry->profile : NULL;
  if(display) pthread_rwlock_unlock(&darktable.color_profiles->xprofile_lock);

  return _add_profile_info(dev, profile_type, profile_filename, profile, intent);
}

dt_iop_order_iccprofile_info_t *
dt_ioppr_add_profile_info_for_content(struct dt_develop_t *dev,
                                      const dt_colorspaces_color_profile_type_t profile_type,
                                      const char *profile_filename,
                                      cmsHPROFILE profile,
                                      const int intent)
{
  if(!dt_colorspaces_replaced_in_session(profile_type))
    return dt_ioppr_add_profile_info_to_list(dev, profile_type, profile_filename, intent);
  return _add_profile_info(dev, profile_type, profile_filename, profile, intent);
}

