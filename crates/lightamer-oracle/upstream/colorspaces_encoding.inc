/* the two encodings name the same content. a profile is its content under
 * any type: DISPLAY and DISPLAY2 are windows, which may show one profile.
 * the type adds only PQ's and HLG's transfer function, which their profile
 * does not describe. without a profile, type and file name are all there is */
static inline gboolean dt_color_encoding_same_content(const dt_color_encoding_t *a,
                                                      const dt_color_encoding_t *b)
{
  if(a->profile || b->profile)
    return a->profile == b->profile
      && dt_colorspaces_hdr_transfer(a->type) == dt_colorspaces_hdr_transfer(b->type);
  return a->type == b->type
    && !strcmp(a->filename, b->filename);
}
