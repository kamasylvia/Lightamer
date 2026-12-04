static void _process_lf(dt_iop_module_t *self,
                        dt_dev_pixelpipe_iop_t *piece,
                        const void *const ivoid,
                        void *const ovoid,
                        const dt_iop_roi_t *const roi_in,
                        const dt_iop_roi_t *const roi_out)
{
  dt_iop_lens_data_t *const d = (dt_iop_lens_data_t *)piece->data;

  const int ch = piece->colors;
  const int ch_width = ch * roi_in->width;
  const dt_dev_pixelpipe_display_mask_t mask_display = piece->pipe->mask_display;

  if(!d->lens || !d->lens->Maker || d->crop <= 0.0f)
  {
    dt_print_pipe(DT_DEBUG_PIPE, "lensfun bypass", piece->pipe, self, piece->pipe->devid, roi_in, roi_out);
    dt_iop_image_copy_by_size((float*)ovoid, (float*)ivoid,
                              roi_out->width, roi_out->height, ch);
    return;
  }

  const gboolean raw_monochrome = dt_image_is_monochrome(&self->dev->image_storage);
  const gboolean pass_mode = piece->pipe->mask_display == DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU;

  const int used_lf_mask = (raw_monochrome || pass_mode)
    ? LF_MODIFY_ALL & ~LF_MODIFY_TCA
    : LF_MODIFY_ALL;

  const float orig_w = roi_in->scale * piece->buf_in.width;
  const float orig_h = roi_in->scale * piece->buf_in.height;

  dt_pthread_mutex_lock(&darktable.plugin_threadsafe);

  int modflags;
  const lfModifier *modifier =
    _get_modifier(&modflags, orig_w, orig_h, d, used_lf_mask, FALSE);

  dt_pthread_mutex_unlock(&darktable.plugin_threadsafe);

  const dt_iop_lens_grid_cache_t *const grids =
    _lens_grids(d, modifier, modflags, roi_in, roi_out,
                orig_w, orig_h, used_lf_mask, pass_mode, FALSE);
  if(!grids)
  {
    dt_iop_image_copy_by_size((float*)ovoid, (float*)ivoid,
                              roi_out->width, roi_out->height, ch);
    delete modifier;
    return;
  }

  const dt_interpolation_t *const interpolation = dt_interpolation_new(DT_INTERPOLATION_USERPREF_WARP);

  if(d->inverse)
  {
    // reverse direction (useful for renderings)
    if(modflags & (LF_MODIFY_TCA
                   | LF_MODIFY_DISTORTION
                   | LF_MODIFY_GEOMETRY
                   | LF_MODIFY_SCALE))
    {
      // acquire temp memory for distorted pixel coords
      const size_t bufsize = (size_t)roi_out->width * 2 * 3;

      size_t padded_bufsize;
      float *const buf = dt_alloc_perthread_float(bufsize, &padded_bufsize);

      DT_OMP_FOR(dt_omp_sharedconst(buf) shared(grids, modifier))
      for(int y = 0; y < roi_out->height; y++)
      {
        float *bufptr = (float*)dt_get_perthread(buf, padded_bufsize);
        _lens_grid_row(&grids->coords, modifier, y, roi_out->width, bufptr);

        // reverse transform the global coords from lf to our buffer
        float *out = ((float *)ovoid) + (size_t)y * roi_out->width * ch;
        for(int x = 0; x < roi_out->width; x++, bufptr += 6, out += ch)
        {
          for(int c = 0; c < 3; c++)
          {
            if(d->do_nan_checks
               && (!isfinite(bufptr[c * 2])
                   || !isfinite(bufptr[c * 2 + 1])))
            {
              out[c] = 0.0f;
              continue;
            }

            const float *const inptr = (const float *const)ivoid + (size_t)c;
            const float pi0 = fmaxf(fminf(bufptr[c * 2] - roi_in->x,
                                          roi_in->width - 1.0f), 0.0f);
            const float pi1 = fmaxf(fminf(bufptr[c * 2 + 1] - roi_in->y,
                                          roi_in->height - 1.0f),
                                    0.0f);
            out[c] = dt_interpolation_compute_sample(interpolation, inptr,
                                                     pi0, pi1,
                                                     roi_in->width, roi_in->height, ch, ch_width);
          }

          if(mask_display & DT_DEV_PIXELPIPE_DISPLAY_MASK)
          {
            if(d->do_nan_checks
               && (!isfinite(bufptr[2])
                   || !isfinite(bufptr[3])))
            {
              out[3] = 0.0f;
              continue;
            }

            // take green channel distortion also for alpha channel
            const float *const inptr = (const float *const)ivoid + (size_t)3;
            const float pi0 = fmaxf(fminf(bufptr[2] - roi_in->x,
                                          roi_in->width - 1.0f),
                                    0.0f);
            const float pi1 = fmaxf(fminf(bufptr[3] - roi_in->y,
                                          roi_in->height - 1.0f),
                                    0.0f);
            out[3] = dt_interpolation_compute_sample(interpolation, inptr,
                                                     pi0, pi1,
                                                     roi_in->width, roi_in->height, ch, ch_width);
          }
        }
      }
      dt_free_align(buf);
    }
    else
    {
      dt_iop_image_copy_by_size((float*)ovoid, (float*)ivoid,
                                roi_out->width, roi_out->height, ch);
    }

    if(grids->vig.step)
    {
      const size_t vigsize = (size_t)roi_out->width * 4;
      size_t padded_vigsize;
      float *const vig = dt_alloc_perthread_float(vigsize, &padded_vigsize);

      DT_OMP_FOR(dt_omp_sharedconst(vig) shared(grids, modifier))
      for(int y = 0; y < roi_out->height; y++)
      {
        /* Colour correction: vignetting */
        float *vigptr = (float*)dt_get_perthread(vig, padded_vigsize);
        _lens_grid_row(&grids->vig, modifier, y, roi_out->width, vigptr);
        float *out = ((float *)ovoid) + (size_t)y * roi_out->width * ch;
        for(int x = 0; x < roi_out->width; x++, out += ch, vigptr += 4)
          for(int c = 0; c < 3; c++) out[c] *= vigptr[c];
      }
      dt_free_align(vig);
    }
  }
  else // correct distortions:
  {
    // acquire temp memory for image buffer
    const size_t bufsize =
      (size_t)roi_in->width * roi_in->height * ch * sizeof(float);
    void *buf = dt_alloc_aligned(bufsize);
    memcpy(buf, ivoid, bufsize);

    if(grids->vig.step)
    {
      const size_t vigsize = (size_t)roi_in->width * 4;
      size_t padded_vigsize;
      float *const vig = dt_alloc_perthread_float(vigsize, &padded_vigsize);

      DT_OMP_FOR(dt_omp_sharedconst(vig) shared(buf, grids, modifier))
      for(int y = 0; y < roi_in->height; y++)
      {
        /* Colour correction: vignetting */
        float *vigptr = (float*)dt_get_perthread(vig, padded_vigsize);
        _lens_grid_row(&grids->vig, modifier, y, roi_in->width, vigptr);
        float *bufptr = ((float *)buf) + (size_t)ch * roi_in->width * y;
        for(int x = 0; x < roi_in->width; x++, bufptr += ch, vigptr += 4)
          for(int c = 0; c < 3; c++) bufptr[c] *= vigptr[c];
      }
      dt_free_align(vig);
    }

    if(modflags & (LF_MODIFY_TCA
                   | LF_MODIFY_DISTORTION
                   | LF_MODIFY_GEOMETRY
                   | LF_MODIFY_SCALE))
    {
      // acquire temp memory for distorted pixel coords
      const size_t buf2size = (size_t)roi_out->width * 2 * 3;
      size_t padded_buf2size;
      float *const buf2 = dt_alloc_perthread_float(buf2size, &padded_buf2size);

      DT_OMP_FOR(dt_omp_sharedconst(buf2) shared(buf, grids, modifier))
      for(int y = 0; y < roi_out->height; y++)
      {
        float *buf2ptr = (float*)dt_get_perthread(buf2, padded_buf2size);
        _lens_grid_row(&grids->coords, modifier, y, roi_out->width, buf2ptr);
        // reverse transform the global coords from lf to our buffer
        float *out = ((float *)ovoid) + (size_t)y * roi_out->width * ch;
        for(int x = 0; x < roi_out->width; x++, buf2ptr += 6, out += ch)
        {
          for(int c = 0; c < 3; c++)
          {
            if(d->do_nan_checks
               && (!isfinite(buf2ptr[c * 2])
                   || !isfinite(buf2ptr[c * 2 + 1])))
            {
              out[c] = 0.0f;
              continue;
            }

            float *bufptr = ((float *)buf) + c;
            const float pi0 = fmaxf(fminf(buf2ptr[c * 2] - roi_in->x,
                                          roi_in->width - 1.0f), 0.0f);
            const float pi1 = fmaxf(fminf(buf2ptr[c * 2 + 1] - roi_in->y,
                                          roi_in->height - 1.0f), 0.0f);
            out[c] = dt_interpolation_compute_sample(interpolation, bufptr,
                                                     pi0, pi1,
                                                     roi_in->width, roi_in->height, ch, ch_width);
          }

          if(mask_display & DT_DEV_PIXELPIPE_DISPLAY_MASK)
          {
            if(d->do_nan_checks
               && (!isfinite(buf2ptr[2])
                   || !isfinite(buf2ptr[3])))
            {
              out[3] = 0.0f;
              continue;
            }

            // take green channel distortion also for alpha channel
            float *bufptr = ((float *)buf) + 3;
            const float pi0 = fmaxf(fminf(buf2ptr[2] - roi_in->x,
                                          roi_in->width - 1.0f), 0.0f);
            const float pi1 = fmaxf(fminf(buf2ptr[3] - roi_in->y,
                                          roi_in->height - 1.0f), 0.0f);
            out[3] = dt_interpolation_compute_sample(interpolation,
                                                     bufptr, pi0, pi1,
                                                     roi_in->width,
                                                     roi_in->height,
                                                     ch,
                                                     ch_width);
          }
        }
      }
      dt_free_align(buf2);
    }
    else
    {
      memcpy(ovoid, buf, bufsize);
    }
    dt_free_align(buf);
  }
  _lens_grid_cache_release(d);
  delete modifier;
}
