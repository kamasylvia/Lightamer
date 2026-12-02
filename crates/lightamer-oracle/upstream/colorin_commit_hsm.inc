static void _commit_hsm(dt_iop_colorin_data_t *d, const dt_imgid_t imgid)
{
  // pipe->image borrows its table; keep the cache locked through validation and copying
  const dt_image_t *img = dt_image_cache_get(imgid, 'r');
  // safety check before committing
  if(img && img->profile_hsm_data
      && img->profile_hsm_hue_div >= 1
      && img->profile_hsm_sat_div >= 2
      && img->profile_hsm_val_div >= 1
      && img->profile_hsm_hue_div <= (G_MAXINT / 3 / img->profile_hsm_sat_div / img->profile_hsm_val_div))
  {
    const int count = 3 * img->profile_hsm_hue_div
                        * img->profile_hsm_sat_div
                        * img->profile_hsm_val_div;
    if((size_t)count > img->profile_hsm_data_size / sizeof(float))
    {
      dt_image_cache_read_release(img);
      return;
    }
    gboolean valid = TRUE;
    for(int i = 0; i < count; i++)
    {
      if(!isfinite(img->profile_hsm_data[i])
         || (i % 3 != 0 && img->profile_hsm_data[i] < 0.0f))
      {
        valid = FALSE;
        break;
      }
    }
    if(valid)
    {
      d->hsm = g_malloc_n(count, sizeof(float));
      memcpy(d->hsm, img->profile_hsm_data, (size_t)count * sizeof(float));
      d->hue_div = img->profile_hsm_hue_div;
      d->sat_div = img->profile_hsm_sat_div;
      d->val_div = img->profile_hsm_val_div;
      d->hsm_encode = img->profile_hsm_encoding;
    }
  }
  dt_image_cache_read_release(img);
}
