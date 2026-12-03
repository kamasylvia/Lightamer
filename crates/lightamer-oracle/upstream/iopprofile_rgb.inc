
// the rule of dt_color_encoding_same_content(). an info without a
// profile, such as a camera matrix, is named by type and file name only
static inline gboolean _same_content(const dt_iop_order_iccprofile_info_t *const a,
                                     const dt_iop_order_iccprofile_info_t *const b)
{
  if(a->profile || b->profile)
    return a->profile == b->profile
      && dt_colorspaces_hdr_transfer(a->type) == dt_colorspaces_hdr_transfer(b->type);
  return a->type == b->type
    && !strcmp(a->filename, b->filename);
}

__DT_CLONE_TARGETS__
void dt_ioppr_transform_image_colorspace_rgb
  (const float *const image_in,
   float *const image_out,
   const int width,
   const int height,
   const dt_iop_order_iccprofile_info_t *const profile_info_from,
   const dt_iop_order_iccprofile_info_t *const profile_info_to,
   const char *message)
{
  if(!profile_info_from
      || !profile_info_to
      || profile_info_from->type == DT_COLORSPACE_NONE
      || profile_info_to->type == DT_COLORSPACE_NONE)
  {
    if(image_in != image_out)
      dt_iop_image_copy_by_size(image_out, image_in, width, height, 4);
    return;
  }

  if(_same_content(profile_info_from, profile_info_to))
  {
    if(image_in != image_out)
      dt_iop_image_copy_by_size(image_out, image_in, width, height, 4);
    return;
  }

  dt_times_t start_time = { 0 };
  dt_get_perf_times(&start_time);

  const gboolean no_lcms = dt_is_valid_colormatrix(profile_info_from->matrix_in[0][0])
                        && dt_is_valid_colormatrix(profile_info_from->matrix_out[0][0])
                        && dt_is_valid_colormatrix(profile_info_to->matrix_in[0][0])
                        && dt_is_valid_colormatrix(profile_info_to->matrix_out[0][0]);

  if(no_lcms)
    _transform_matrix_rgb(image_in, image_out, width, height, profile_info_from, profile_info_to);
  else
    _transform_lcms2_rgb(image_in, image_out, width, height, profile_info_from, profile_info_to);

  dt_print(DT_DEBUG_PIPE,
    "dt_ioppr_transform_image_colorspace_rgb%s `%s' -> `%s' [%s]",
             no_lcms ? "" : "_lcms2",
             dt_colorspaces_get_name(profile_info_from->type, profile_info_from->filename),
             dt_colorspaces_get_name(profile_info_to->type, profile_info_to->filename),
             message ? message : "");

  dt_print(DT_DEBUG_PERF,
             "[dt_ioppr_transform_image_colorspace_rgb%s] `%s' -> `%s' took %.3f secs (%.3f CPU) [%s]",
             no_lcms ? "" : "_lcms2",
             dt_colorspaces_get_name(profile_info_from->type, profile_info_from->filename),
             dt_colorspaces_get_name(profile_info_to->type, profile_info_to->filename),
             dt_get_lap_time(&start_time.clock),
             dt_get_lap_utime(&start_time.user),
             message ? message : "");
}

void dt_ioppr_device_to_output(struct dt_develop_t *dev,
                               const struct dt_dev_pixelpipe_t *pipe,
                               float *const rgb,
                               const int width,
                               const int height)
{
  const dt_color_encoding_t *device = &pipe->output.device;
  const dt_color_encoding_t *image = &pipe->output_encoding;
  if(device->type == DT_COLORSPACE_NONE || image->type == DT_COLORSPACE_NONE
     || dt_color_encoding_same_content(device, image))
    return;

  const dt_iop_order_iccprofile_info_t *from =
    dt_ioppr_add_profile_info_for_content(dev, device->type, device->filename,
                                          device->profile, image->intent);
  const dt_iop_order_iccprofile_info_t *to =
    dt_ioppr_add_profile_info_for_content(dev, image->type, image->filename,
                                          image->profile, image->intent);
  if(from && to)
    dt_ioppr_transform_image_colorspace_rgb(rgb, rgb, width, height, from, to,
                                            "device values");
}

