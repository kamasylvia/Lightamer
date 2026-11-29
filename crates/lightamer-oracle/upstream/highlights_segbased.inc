static void _initial_gradients(const size_t w,
                               const size_t height,
                               float *luminance,
                               float *distance,
                               float *gradient)
{
  DT_OMP_FOR(collapse(2))
  for(int row = HL_BORDER + 2; row < height - HL_BORDER - 2; row++)
  {
    for(int col = HL_BORDER + 2; col < w - HL_BORDER - 2; col++)
    {
      const size_t v = (size_t)row * w + col;
      float g = 0.0f;
      if((distance[v] > 0.0f) && (distance[v] < 2.0f))
        g = 4.0f * scharr_gradient(&luminance[v], w);
      gradient[v] = g;
    }
  }
}

static float _segment_maxdistance(float *distance,
                                  dt_iop_segmentation_t *seg,
                                  const uint32_t id)
{
  const int xmin = MAX(seg->xmin[id]-2, seg->border);
  const int xmax = MIN(seg->xmax[id]+3, seg->width - seg->border);
  const int ymin = MAX(seg->ymin[id]-2, seg->border);
  const int ymax = MIN(seg->ymax[id]+3, seg->height - seg->border);
  float max_distance = 0.0f;

  DT_OMP_FOR(reduction(max : max_distance) collapse(2))
  for(int row = ymin; row < ymax; row++)
  {
    for(int col = xmin; col < xmax; col++)
    {
      const size_t v = (size_t)row * seg->width + col;
      if(id == seg->data[v])
        max_distance = fmaxf(max_distance, distance[v]);
    }
  }
  return max_distance;
}

static float _segment_attenuation(dt_iop_segmentation_t *seg, const uint32_t id, const int mode)
{
  const float attenuate[NUM_RECOVERY_MODES] = { 0.0f, 1.7f, 1.0f, 1.7f, 1.0f, 1.0f, 1.0f};
  if(mode < DT_RECOVERY_MODE_ADAPT)
    return attenuate[mode];
  else
  {
    const float maxdist = fmaxf(1.0f, seg->val1[id]);
    return fminf(1.7f, 0.9f + (3.0f / maxdist));
  }
}

static float _segment_correction(dt_iop_segmentation_t *seg,
                                 const uint32_t id,
                                 const int mode,
                                 const int recovery_close)
{
  const float correction = _segment_attenuation(seg, id, mode);
  return correction - 0.1f * (float)recovery_close;
}

static void _calc_distance_ring(const int xmin,
                                const int xmax,
                                const int ymin,
                                const int ymax,
                                float *gradient,
                                float *distance,
                                const float attenuate,
                                const float dist,
                                dt_iop_segmentation_t *seg,
                                const uint32_t id)
{
  DT_OMP_FOR(collapse(2))
  for(int row = ymin; row < ymax; row++)
  {
    for(int col = xmin; col < xmax; col++)
    {
      const size_t v = (size_t)row * seg->width + col;
      const float dv = distance[v];
      if((dv >= dist) && (dv < dist + 1.5f) && (id == seg->data[v]))
      {
        float grd = 0.0f;
        float cnt = 0.0f;
        for(int y = -2; y < 3; y++)
        {
          for(int x = -2; x < 3; x++)
          {
            size_t p = (size_t)v + x + (seg->width * y);
            const float dd = distance[p];
            if((dd >= dist - 1.5f) && (dd < dist))
            {
              cnt += 1.0f;
              grd += gradient[p];
            }
          }
        }
        if(cnt > 0.0f)
          gradient[v] = fminf(1.5f, (grd / cnt) * (1.0f + 1.0f / powf(distance[v], attenuate)));
      }
    }
  }
}

static void _segment_gradients(float *distance,
                               float *gradient,
                               float *tmp,
                               const int mode,
                               dt_iop_segmentation_t *seg,
                               const uint32_t id,
                               const int recovery_close)
{
  const int xmin = MAX(seg->xmin[id]-1, seg->border);
  const int xmax = MIN(seg->xmax[id]+2, seg->width - seg->border);
  const int ymin = MAX(seg->ymin[id]-1, seg->border);
  const int ymax = MIN(seg->ymax[id]+2, seg->height - seg->border);
  const float attenuate = _segment_attenuation(seg, id, mode);
  const float strength = _segment_correction(seg, id, mode, recovery_close);

  float maxdist = 1.5f;
  while(maxdist < seg->val1[id])
  {
    _calc_distance_ring(xmin, xmax, ymin, ymax, gradient, distance, attenuate, maxdist, seg, id);
    maxdist += 1.5f;
  }

  if(maxdist > 4.0f)
  {
    DT_OMP_FOR()
    for(size_t row = ymin; row < ymax; row++)
    {
      for(size_t col = xmin, s = (size_t)row*seg->width + col, d = (size_t)(row-ymin)*(xmax-xmin);
                 col < xmax; col++, s++, d++)
        tmp[d] = gradient[s];
    }

    dt_box_mean(tmp, ymax-ymin, xmax-xmin, 1, MIN((int)maxdist, 15), 2);
    DT_OMP_FOR()
    for(size_t row = ymin; row < ymax; row++)
    {
      for(size_t col = xmin, v = row * seg->width + col, s = (row-ymin)*(xmax-xmin);
                 col < xmax; col++, v++, s++)
      {
        if(id == seg->data[v])
          gradient[v] = tmp[s];
      }
    }
  }
  DT_OMP_FOR(collapse(2))
  for(int row = ymin; row < ymax; row++)
  {
    for(int col = xmin; col < xmax; col++)
    {
      const size_t v = (size_t)row * seg->width + col;
      if(id == seg->data[v])
        gradient[v] *= strength;
    }
  }
}

static void _add_poisson_noise(float *lum,
                               dt_iop_segmentation_t *seg,
                               const uint32_t id,
                               const float noise_level)
{
  const int xmin = MAX(seg->xmin[id], seg->border);
  const int xmax = MIN(seg->xmax[id]+1, seg->width - seg->border);
  const int ymin = MAX(seg->ymin[id], seg->border);
  const int ymax = MIN(seg->ymax[id]+1, seg->height - seg->border);
  uint32_t DT_ALIGNED_ARRAY state[4] = { splitmix32(ymin), splitmix32(xmin), splitmix32(1337), splitmix32(666) };
  xoshiro128plus(state);
  xoshiro128plus(state);
  xoshiro128plus(state);
  xoshiro128plus(state);
  for(int row = ymin; row < ymax; row++)
  {
    for(int col = xmin; col < xmax; col++)
    {
      const size_t v = (size_t)row * seg->width + col;
      if(seg->data[v] == id)
      {
        const float pnoise = poisson_noise(lum[v] * noise_level, noise_level, col & 1, state);
        lum[v] += pnoise;
      }
    }
  }
}

static inline size_t _raw_to_plane(const int width, const int row, const int col)
{
  return (HL_BORDER + (row / 3)) * width + (col / 3) + HL_BORDER;
}

static void _masks_extend_border(float *const mask,
                                 const int width,
                                 const int height,
                                 const int border)
{
  if(border <= 0) return;
  DT_OMP_FOR()
  for(size_t row = border; row < height - border; row++)
  {
    const size_t idx = row * width;
    for(size_t i = 0; i < border; i++)
    {
      mask[idx + i] = mask[idx + border];
      mask[idx + width - i - 1] = mask[idx + width - border -1];
    }
  }
  DT_OMP_FOR()
  for(size_t col = 0; col < width; col++)
  {
    const float top = mask[border * width + MIN(width - border - 1, MAX(col, border))];
    const float bot = mask[(height - border - 1) * width
                           + MIN(width - border - 1, MAX(col, border))];
    for(size_t i = 0; i < border; i++)
    {
      mask[col + i * width] = top;
      mask[col + (height - i - 1) * width] = bot;
    }
  }
}

static void _process_segmentation(dt_dev_pixelpipe_iop_t *piece,
                                  const float *const input,
                                  float *const output,
                                  const dt_iop_roi_t *const roi_in,
                                  const dt_iop_roi_t *const roi_out,
                                  dt_iop_highlights_data_t *d,
                                  const int vmode,
                                  float *tmpout)
{
  const uint8_t(*const xtrans)[6] = (const uint8_t(*const)[6])piece->xtrans;
  const uint32_t filters = piece->filters;
  const dt_dev_pixelpipe_t *pipe = piece->pipe;
  const gboolean fullpipe = dt_pipe_is_full(pipe);
  const float clipval = MAX(0.1f, highlights_clip_magics[DT_IOP_HIGHLIGHTS_SEGMENTS] * d->clip);

  const dt_aligned_pixel_t icoeffs = { pipe->dsc.temperature.coeffs[0], pipe->dsc.temperature.coeffs[1], pipe->dsc.temperature.coeffs[2]};
  const dt_aligned_pixel_t clips = { clipval * icoeffs[0], clipval * icoeffs[1], clipval * icoeffs[2]};

  const dt_dev_wb_t *wb = &pipe->wb;
  const gboolean late = dt_dev_wb_late_correction(wb, &pipe->dsc);
  dt_aligned_pixel_t correction;
  dt_dev_wb_get_rgb_correction(wb, late, correction);
  const dt_aligned_pixel_t cube_coeffs = { cbrtf(clips[0] * correction[0]),
                                           cbrtf(clips[1] * correction[1]),
                                           cbrtf(clips[2] * correction[2]),
                                           0.0f};
  const int recovery_mode = d->recovery;
  const float strength = d->strength;

  const int recovery_closing[NUM_RECOVERY_MODES] = { 0, 0, 0, 2, 2, 0, 2};
  const int recovery_close = recovery_closing[recovery_mode];
  const int segmentation_limit = (pipe->iwidth * pipe->iheight) * sqrf(pipe->iscale) / 4000; // 250 segments per mpix

  const size_t pwidth  = dt_round_size(roi_in->width / 3, 2) + 2 * HL_BORDER;
  const size_t pheight = dt_round_size(roi_in->height / 3, 2) + 2 * HL_BORDER;
  const size_t p_size =  dt_round_size((size_t) pwidth * pheight, 64);

  float *fbuffer = dt_alloc_align_float(HL_FLOAT_PLANES * p_size);
  if(!fbuffer)
  {
    dt_print(DT_DEBUG_PIPE, "[process segmentation] can't allocate intermediate buffers");
    return;
  }

  float *plane[HL_FLOAT_PLANES];
  for(int i = 0; i < HL_FLOAT_PLANES; i++)
    plane[i] = fbuffer + i * p_size;

  float *refavg[HL_RGB_PLANES];
  for(int i = 0; i < HL_RGB_PLANES; i++)
    refavg[i] = plane[HL_SEGMENT_PLANES + i];

  gboolean segerror = FALSE;

  dt_iop_segmentation_t isegments[HL_SEGMENT_PLANES];
  for(int i = 0; i < HL_SEGMENT_PLANES; i++)
    segerror |= dt_segmentation_init_struct(&isegments[i], pwidth, pheight, HL_BORDER+1, segmentation_limit);

  if(segerror)
  {
    dt_print(DT_DEBUG_PIPE, "[process segmentation] can't allocate segmentation buffers");
    for(int i = 0; i < HL_SEGMENT_PLANES; i++)
      dt_segmentation_free_struct(&isegments[i]);

    dt_free_align(fbuffer);
    return;
  }

  const gboolean is_bayer = filters != 0 && filters != 9u;
  // populate the segmentation data, planes and refavg ...
  int32_t cntclipped = 0;
  gboolean has_allclipped = FALSE;
  DT_OMP_FOR(reduction( | : has_allclipped) reduction( + : cntclipped))
  for(int row = 0; row < roi_in->height; row += 3)
  {
    // Calc all color planes in a 3x3 area.
    // For chroma noise stability in bayer sensors we align the box so
    // we always have a 5:2:2 ratio
    int col = is_bayer && fcol(row, 0, filters, xtrans) != GREEN ? 1 : 0;
    for(; col < roi_in->width; col += 3)
    {
      dt_aligned_pixel_t mean = { 0.0f, 0.0f, 0.0f, 0.0f };
      int cnt[4] = { 0, 0, 0, 0 };
      for(int dy = row; dy < row + 3; dy++)
      {
        for(int dx = col; dx < col + 3; dx++)
        {
          if(dx < roi_in->width && dy < roi_in->height)
          {
            const size_t idx = (size_t)dy * roi_in->width + dx;
            const float val = tmpout[idx];
            const int c = fcol(dy, dx, filters, xtrans);
            mean[c] += val;
            cnt[c] += 1;
          }
        }
      }

      for_each_channel(c)
        mean[c] = cnt[c] > 0 ? cbrtf((correction[c] * mean[c]) / (float)cnt[c]) : 0.0f;
      const float cube_refavg[3] = { 0.5f * (mean[1] + mean[2]),
                                     0.5f * (mean[0] + mean[2]),
                                     0.5f * (mean[0] + mean[1]) };

      const size_t o = _raw_to_plane(pwidth, row, col);
      int allclipped = 0;
      for_three_channels(c)
      {
        plane[c][o] = mean[c];
        refavg[c][o] = cube_refavg[c];
        if(mean[c] > cube_coeffs[c])
        {
          allclipped += 1;
          isegments[c].data[o] = 1;
        }
      }
      isegments[3].data[o] = (allclipped == 3) ? 1 : 0;
      has_allclipped |= (allclipped == 3) ? TRUE : FALSE;
      cntclipped += allclipped;
    }
  }

  if((cntclipped < 20) && vmode == DT_HIGHLIGHTS_MASK_OFF)
    goto finish;

  for(int i = 0; i < HL_RGB_PLANES; i++)
    _masks_extend_border(plane[i], pwidth, pheight, HL_BORDER);

  for(int p = 0; p < HL_RGB_PLANES; p++)
    dt_segments_combine(&isegments[p], d->combine);

  if(dt_get_num_threads() >= HL_RGB_PLANES)
  {
    DT_OMP_PRAGMA(parallel num_threads(HL_RGB_PLANES))
    {
      dt_segmentize_plane(&isegments[dt_get_thread_num()]);
    }
  }
  else
  {
    for(int p = 0; p < HL_RGB_PLANES; p++)
      dt_segmentize_plane(&isegments[p]);
  }

  for(int p = 0; p < HL_RGB_PLANES; p++)
    _calc_plane_candidates(plane[p], refavg[p], &isegments[p], cube_coeffs[p], d->candidating);

  DT_OMP_FOR(collapse(2))
  for(int row = 1; row < roi_in->height-1; row++)
  {
    for(int col = 1; col < roi_in->width-1; col++)
    {
      const size_t idx = (size_t)row * roi_in->width + col;
      const float inval = fmaxf(0.0f, input[idx]);
      const int color = fcol(row, col, filters, xtrans);
      if(inval > clips[color])
      {
        const size_t o = _raw_to_plane(pwidth, row, col);
        const uint32_t pid = _get_segment_id(&isegments[color], o);
        if((pid > 1) && (pid < isegments[color].nr))
        {
          const float candidate = isegments[color].val1[pid];
          if(candidate != 0.0f)
          {
            const float cand_reference = isegments[color].val2[pid];
            const float refavg_here = _calc_refavg(input, xtrans, filters, row, col, roi_in, correction, FALSE);
            const float oval = fcube(refavg_here + candidate - cand_reference);
            tmpout[idx] = plane[color][o] = fmaxf(inval, oval);
          }
        }
      }
    }
  }

  float *distance  = plane[HL_RGB_PLANES];
  float *gradient  = plane[HL_RGB_PLANES + 1];
  float *luminance = plane[HL_RGB_PLANES + 2];
  float *recout    = plane[HL_RGB_PLANES + 3];
  float *tmp       = plane[HL_RGB_PLANES + 4];

  dt_iop_segmentation_t *segall = &isegments[3];

  const gboolean do_recovery = (recovery_mode != DT_RECOVERY_MODE_OFF) && has_allclipped && (strength > 0.0f);
  const gboolean do_masking = (vmode != DT_HIGHLIGHTS_MASK_OFF) && fullpipe;

  if(do_recovery || do_masking)
  {
    dt_segments_combine(segall, recovery_close);
    dt_iop_image_fill(gradient, fminf(1.0f, 5.0f * strength), pwidth, pheight, 1);
    dt_iop_image_fill(distance, 0.0f, pwidth, pheight, 1);
    DT_OMP_FOR(collapse(2))
    for(int row = segall->border; row < pheight - segall->border; row++)
    {
      for(int col = segall->border; col < pwidth - segall->border; col++)
      {
        const size_t i = (size_t)row * pwidth + col;
        // prepare the temporary luminance for later blurring and also prefill the distance plane
        tmp[i] = (plane[0][i] * icoeffs[0] + plane[1][i] * icoeffs[1] + plane[2][i] * icoeffs[2]) / 3.0f;
        distance[i] = (segall->data[i] == 1) ? DT_DISTANCE_TRANSFORM_MAX : 0.0f;
      }
    }
    _masks_extend_border(tmp, pwidth, pheight, segall->border);
    dt_gaussian_fast_blur(tmp, luminance, pwidth, pheight, 1.2f, 0.0f, 20.0f, 1);
  }

  if(do_recovery)
  {
    const float max_distance = dt_image_distance_transform(NULL, distance, pwidth, pheight, 1.0f, DT_DISTANCE_TRANSFORM_NONE);
    if(max_distance > 3.0f)
    {
      dt_segmentize_plane(segall);
      _initial_gradients(pwidth, pheight, luminance, distance, recout);
      _masks_extend_border(recout, pwidth, pheight, segall->border);

      // now we check for significant all-clipped-segments and reconstruct data
      for(uint32_t id = 2; id < segall->nr; id++)
      {
        segall->val1[id] = _segment_maxdistance(distance, segall, id);

        if(segall->val1[id] > 2.0f)
          _segment_gradients(distance, recout, tmp, recovery_mode, segall, id, recovery_close);
      }

      dt_gaussian_fast_blur(recout, gradient, pwidth, pheight, 1.2f, 0.0f, 20.0f, 1);
      // possibly add some noise
      const float noise_level = d->noise_level;
      if(noise_level > 0.0f)
      {
        for(uint32_t id = 2; id < segall->nr; id++)
        {
          if(segall->val1[id] > 3.0f)
            _add_poisson_noise(gradient, segall, id, noise_level);
        }
      }

      const float dshift = 2.0f + (float)recovery_closing[recovery_mode];

      DT_OMP_FOR(collapse(2))
      for(int row = 1; row < roi_in->height - 1; row++)
      {
        for(int col = 1; col < roi_in->width - 1; col++)
        {
          const size_t idx = (size_t)row * roi_in->width + col;
          const int color = fcol(row, col, filters, xtrans);
          const float ival = fmaxf(0.0f, input[idx]);
          if(ival > clips[color])
          {
            const size_t o = _raw_to_plane(pwidth, row, col);
            const float effect = strength / (1.0f + expf(-(distance[o] - dshift)));
            tmpout[idx]+= fmaxf(0.0f, gradient[o] * effect);
          }
        }
      }
    }
  }

  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < roi_out->height; row++)
  {
    for(int col = 0; col < roi_out->width; col++)
    {
      const int inrow = row + roi_out->y;
      const int incol = col + roi_out->x;
      const size_t odx = (size_t)row * roi_out->width + col;

      if((inrow >= 0) && (inrow < roi_in->height) && (incol >= 0) && (incol < roi_in->width))
      {
        const size_t ppos = _raw_to_plane(pwidth, inrow, incol);
        const size_t idx = (size_t)inrow * roi_in->width + incol;

        output[odx] = do_masking ? fminf(0.2f, 0.2f * luminance[ppos]) : tmpout[idx];
        if(do_masking && (inrow > 0) && (incol > 0) && (inrow < roi_in->height-1) && (incol < roi_in->width-1))
        {
          const int color = fcol(inrow, incol, filters, xtrans);
          const uint32_t pid = _get_segment_id(&isegments[color], ppos);

          if((vmode == DT_HIGHLIGHTS_MASK_COMBINE) && pid)
          {
            output[odx] += (isegments[color].data[ppos] & DT_SEG_ID_MASK) ? 1.0f : 0.6f;
          }

          else if(vmode == DT_HIGHLIGHTS_MASK_CANDIDATING)
          {
            const gboolean inside = col > 2 && row > 2 && col < roi_out->width-2 && row < roi_out->height-2;
            if(inside && (isegments[color].data[ppos] & DT_SEG_ID_CANDIDATE))
            {
              for(int ry = row-1; ry <= row+1; ry++)
                for(int rx = col-1; rx <= col+1; rx++)
                  output[(size_t)ry * roi_out->width + rx] += 1.0f;
            }
            else if(pid && !feqf(isegments[color].val1[pid], 0.0f, 1e-9))
              output[odx] += 0.6f;
          }

          else if(vmode == DT_HIGHLIGHTS_MASK_STRENGTH)
          {
            const uint32_t allid = _get_segment_id(segall, ppos);
            const gboolean allseg = (allid > 1) && (allid < segall->nr);
            output[odx] += allseg ? strength * gradient[ppos] : 0.0f;
          }
        }
      }
      else
        output[odx] = 0.0f;
    }
  }

  dt_print(DT_DEBUG_PIPE, "[segmentation report %-12s] %5.1fMpix, segments: %3i red, %3i green, %3i blue, %3i all, %4i allowed",
      dt_dev_pixelpipe_type_to_str(piece->pipe->type),
      (float) (roi_in->width * roi_in->height) / 1.0e6f, isegments[0].nr -2, isegments[1].nr-2, isegments[2].nr-2, isegments[3].nr-2,
      segmentation_limit-2);

  finish:

  for(int i = 0; i < HL_SEGMENT_PLANES; i++)
    dt_segmentation_free_struct(&isegments[i]);
  dt_free_align(fbuffer);
}
