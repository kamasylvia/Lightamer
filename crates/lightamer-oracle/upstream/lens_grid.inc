// lensfun is asked only at every step-th pixel, and the pixels in between
// are interpolated bilinearly, on the CPU and in OpenCL alike. This removes
// the per-pixel lensfun work and upload of the OpenCL path. The step is
// halved while the interpolation misses lensfun's own values at sampled cell
// centers by more than the tolerance.
#define LENS_GRID_STEP 8
#define LENS_GRID_TOL_COORD 0.01f
#define LENS_GRID_TOL_VIG 1e-4f
// the largest error accepted when it is noise in lensfun's own values
#define LENS_GRID_NOISE_COORD 0.05f

// lensfun's values for n pixels of a row, stride floats each
static inline void _lens_grid_eval(const lfModifier *modifier,
                                   const gboolean vig,
                                   const int x,
                                   const int y,
                                   const int n,
                                   float *out)
{
  if(vig)
  {
    // lensfun only multiplies its factors into pixels, so get them from
    // pixels of 0.5, which keeps them exact
    for(int k = 0; k < 4 * n; k++) out[k] = 0.5f;
    modifier->ApplyColorModification(out, x, y, n, 1, LF_CR_4(RED, GREEN, BLUE, UNKNOWN), 4 * n);
    for(int k = 0; k < 4 * n; k++) out[k] *= 2.0f;
  }
  else
    // lensfun's coordinates for a whole row are off by up to ~0.3 px from
    // the ones it gives for single pixels, so ask for one pixel at a time
    for(int k = 0; k < n; k++)
      modifier->ApplySubpixelGeometryDistortion(x + k, y, 1, 1, out + 6 * k);
}

static inline gboolean _lens_coords_finite(const lfModifier *modifier,
                                           const int x,
                                           const int y)
{
  float p[6];
  _lens_grid_eval(modifier, FALSE, x, y, 1, p);
  gboolean finite = TRUE;
  for(int n = 0; n < 6; n++) finite = finite && isfinite(p[n]);
  return finite;
}

// with buffer FALSE, a grid of step 1 gets no data, and _lens_grid_row()
// asks lensfun for each row instead
static gboolean _lens_grid_build(const lfModifier *modifier,
                                 const gboolean vig,
                                 const gboolean buffer,
                                 const int x0,
                                 const int y0,
                                 const int width,
                                 const int height,
                                 dt_iop_lens_grid_t *grid)
{
  const int stride = vig ? 4 : 6;
  const int count = vig ? 3 : 6;
  const float tol = vig ? LENS_GRID_TOL_VIG : LENS_GRID_TOL_COORD;
  const float noise_max = vig ? LENS_GRID_TOL_VIG : LENS_GRID_NOISE_COORD;

  float prev_err = INFINITY;
  for(int step = LENS_GRID_STEP; step >= 1; step /= 2)
  {
    // one more point than needed in each direction, so that the last
    // pixels interpolate rather than extrapolate. An even row length keeps
    // the rows 16-byte aligned, which lensfun's SSE code requires.
    const int gw = ((width - 1) / step + 3) & ~1;
    const int gh = (height - 1) / step + 2;

    grid->step = step;
    grid->stride = stride;
    grid->x0 = x0;
    grid->y0 = y0;
    grid->gwidth = gw;
    grid->gheight = gh;
    grid->data = NULL;
    if(step == 1 && !buffer) return TRUE;

    // where lensfun can't map a pixel, it's usually at the edge of the
    // image, so check the edge before filling the whole grid
    if(step > 1 && !vig)
    {
      const int x1 = x0 + (gw - 1) * step;
      const int y1 = y0 + (gh - 1) * step;
      gboolean edge_finite = TRUE;
      for(int i = 0; i < gw && edge_finite; i++)
        edge_finite = _lens_coords_finite(modifier, x0 + i * step, y0)
                      && _lens_coords_finite(modifier, x0 + i * step, y1);
      for(int j = 0; j < gh && edge_finite; j++)
        edge_finite = _lens_coords_finite(modifier, x0, y0 + j * step)
                      && _lens_coords_finite(modifier, x1, y0 + j * step);
      if(!edge_finite)
      {
        step = 2;
        continue;
      }
    }

    float *data = dt_alloc_align_float((size_t)gw * gh * stride);
    if(!data) return FALSE;

    int finite = 1;
    DT_OMP_FOR(reduction(&&: finite))
    for(int j = 0; j < gh; j++)
    {
      float *row = data + (size_t)j * gw * stride;
      if(step == 1)
        _lens_grid_eval(modifier, vig, x0, y0 + j, gw, row);
      else
        for(int i = 0; i < gw; i++)
        {
          float *p = row + (size_t)i * stride;
          _lens_grid_eval(modifier, vig, x0 + i * step, y0 + j * step, 1, p);
          for(int n = 0; n < count; n++) finite = finite && isfinite(p[n]);
        }
    }

    // non-finite coordinates mark pixels lensfun can't map, and
    // interpolating would spread them over whole cells
    if(step > 1 && !finite)
    {
      dt_free_align(data);
      step = 2;
      continue;
    }

    if(step > 1)
    {
      float err = 0.0f;
      DT_OMP_FOR(reduction(max: err))
      for(int j = 0; j < gh - 1; j += 4)
        for(int i = 0; i < gw - 1; i += 4)
        {
          float exact[6];
          _lens_grid_eval(modifier, vig, x0 + i * step + step / 2,
                          y0 + j * step + step / 2, 1, exact);
          const float *p00 = data + ((size_t)j * gw + i) * stride;
          const float *p01 = p00 + (size_t)gw * stride;
          for(int n = 0; n < count; n++)
          {
            const float mid = 0.25f * (p00[n] + p00[stride + n] + p01[n] + p01[stride + n]);
            const float e = fabsf(mid - exact[n]);
            err = isfinite(e) ? fmaxf(err, e) : INFINITY;
          }
        }
      // halving the step quarters the error of a smooth field. When it
      // doesn't even halve, the error is noise in lensfun's own values, as
      // from its iterative solution in reverse mode. Its per-pixel values
      // carry the same noise, so the grid is kept unless the noise is large.
      const gboolean noise = err > 0.5f * prev_err;
      if(err > tol && !(noise && err <= noise_max))
      {
        dt_free_align(data);
        if(noise) step = 2;
        prev_err = err;
        continue;
      }
    }

    grid->data = data;
    return TRUE;
  }
  return FALSE;
}

// row y of the grid, relative to its origin, interpolated to width pixels of
// stride floats. This is the C version of _lens_grid_sample() in
// data/kernels/basic.cl, and computes the same values.
static inline void _lens_grid_row(const dt_iop_lens_grid_t *grid,
                                  const lfModifier *modifier,
                                  const int y,
                                  const int width,
                                  float *row)
{
  const int step = grid->step;
  const int stride = grid->stride;
  if(!grid->data)
  {
    _lens_grid_eval(modifier, stride == 4, grid->x0, grid->y0 + y, width, row);
    return;
  }
  if(step == 1)
  {
    memcpy(row, grid->data + (size_t)y * grid->gwidth * stride, sizeof(float) * width * stride);
    return;
  }
  const int j = y / step;
  const float ty = (float)(y - j * step) / (float)step;
  const float *g0 = grid->data + (size_t)j * grid->gwidth * stride;
  const float *g1 = g0 + (size_t)grid->gwidth * stride;
  float tx[LENS_GRID_STEP];
  for(int k = 0; k < step; k++) tx[k] = (float)k / (float)step;
  for(int x0 = 0, i = 0; x0 < width; x0 += step, i++)
  {
    float left[6], right[6];
    for(int n = 0; n < stride; n++)
    {
      left[n] = mixf(g0[i * stride + n], g1[i * stride + n], ty);
      right[n] = mixf(g0[(i + 1) * stride + n], g1[(i + 1) * stride + n], ty);
    }
    const int n_x = MIN(step, width - x0);
    float *out = row + (size_t)x0 * stride;
    for(int k = 0; k < n_x; k++, out += stride)
      for(int n = 0; n < stride; n++) out[n] = mixf(left[n], right[n], tx[k]);
  }
}

static void _lens_grid_cache_free(dt_iop_lens_data_t *d)
{
  dt_iop_lens_grid_cache_t *c = d->grid_cache;
  if(!c) return;
  dt_free_align(c->coords.data);
  dt_free_align(c->vig.data);
  free(c);
  d->grid_cache = NULL;
}

// the per-pixel buffers of step 1 are too large to keep between runs
static void _lens_grid_cache_release(dt_iop_lens_data_t *d)
{
  const dt_iop_lens_grid_cache_t *c = d->grid_cache;
  if(c && ((c->coords.data && c->coords.step == 1) || (c->vig.data && c->vig.step == 1)))
    _lens_grid_cache_free(d);
}

// the grids for this run of the CPU path (buffer FALSE) or the OpenCL path
// (buffer TRUE), from the cache when nothing they depend on changed. NULL
// when out of memory.
static const dt_iop_lens_grid_cache_t *_lens_grids(dt_iop_lens_data_t *d,
                                                   const lfModifier *modifier,
                                                   const int modflags,
                                                   const dt_iop_roi_t *const roi_in,
                                                   const dt_iop_roi_t *const roi_out,
                                                   const float orig_w,
                                                   const float orig_h,
                                                   const int used_lf_mask,
                                                   const gboolean pass_mode,
                                                   const gboolean buffer)
{
  dt_iop_lens_grid_cache_t *c = d->grid_cache;
  if(c
     && c->params_hash == d->params_hash
     && !memcmp(&c->roi_in, roi_in, sizeof(dt_iop_roi_t))
     && !memcmp(&c->roi_out, roi_out, sizeof(dt_iop_roi_t))
     && c->orig_w == orig_w && c->orig_h == orig_h
     && c->lf_mask == used_lf_mask
     && c->pass_mode == pass_mode
     && c->modflags == modflags
     && (c->buffer || !buffer))
    return c;

  _lens_grid_cache_free(d);

  const double start = dt_get_debug_wtime();
  c = (dt_iop_lens_grid_cache_t *)calloc(1, sizeof(dt_iop_lens_grid_cache_t));
  if(!c) return NULL;
  c->params_hash = d->params_hash;
  c->roi_in = *roi_in;
  c->roi_out = *roi_out;
  c->orig_w = orig_w;
  c->orig_h = orig_h;
  c->lf_mask = used_lf_mask;
  c->pass_mode = pass_mode;
  c->modflags = modflags;
  c->buffer = buffer;
  d->grid_cache = c;

  gboolean ok = TRUE;
  if(modflags & (LF_MODIFY_TCA | LF_MODIFY_DISTORTION | LF_MODIFY_GEOMETRY | LF_MODIFY_SCALE))
    ok = _lens_grid_build(modifier, FALSE, buffer, roi_out->x, roi_out->y,
                          roi_out->width, roi_out->height, &c->coords);
  // the vignetting correction comes after the distortion in reverse
  // mode and before it otherwise
  if(ok && !pass_mode && (modflags & LF_MODIFY_VIGNETTING))
  {
    const dt_iop_roi_t *vroi = d->inverse ? roi_out : roi_in;
    ok = _lens_grid_build(modifier, TRUE, buffer, vroi->x, vroi->y,
                          vroi->width, vroi->height, &c->vig);
  }

  if(!ok)
  {
    _lens_grid_cache_free(d);
    return NULL;
  }

  dt_print(DT_DEBUG_PERF, "[lens] lensfun grid step %d, vignetting step %d took %.3f secs",
           c->coords.step, c->vig.step, dt_get_debug_wtime() - start);
  return c;
}
