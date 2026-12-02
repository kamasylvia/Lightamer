static const dt_colorspaces_color_profile_t *_get_profile
  (dt_colorspaces_t *self,
   const dt_colorspaces_color_profile_type_t type,
   const char *filename,
   const dt_colorspaces_profile_direction_t direction)
{
  for(GList *iter = self->profiles; iter; iter = g_list_next(iter))
  {
    dt_colorspaces_color_profile_t *p = iter->data;
    if(((direction & DT_PROFILE_DIRECTION_IN && p->in_pos > -1)
        || (direction & DT_PROFILE_DIRECTION_OUT && p->out_pos > -1)
        || (direction & DT_PROFILE_DIRECTION_WORK && p->work_pos > -1)
        || (direction & DT_PROFILE_DIRECTION_DISPLAY && p->display)
        || (direction & DT_PROFILE_DIRECTION_DISPLAY2 && p->display2))
       && (p->type == type
           && (type != DT_COLORSPACE_FILE
               || dt_colorspaces_is_profile_equal(p->filename, filename))))
    {
      return p;
    }
  }

  return NULL;
}

const dt_colorspaces_color_profile_t *dt_colorspaces_get_profile
  (const dt_colorspaces_color_profile_type_t type,
   const char *filename,
   const dt_colorspaces_profile_direction_t direction)
{
  return _get_profile(darktable.color_profiles, type, filename, direction);
}

