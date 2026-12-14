// flip copies pixels, so at a reduced scale it can only mirror about whole
// pixels of the scaled buffer, while the ideal axis, the last pixel of the
// full resolution image, is at full * scale - 1. that is either w - 1 or w
// with w the truncated size; pick the closer one. everything below (roi,
// process, masks, points) uses this one axis. pixels read past the image
// edge are replicated.
static inline int _size(const float full, const float scale)
{
  // The size the scaled image is guaranteed to have, so that we never request
  // pixels beyond what the pipe can deliver. The pipe derives its sizes from
  // floor(scale * full), the scale being n / full for a wanted size n. Such an
  // exactly matching scale is taken as n, otherwise we use the floor of a
  // product reduced by the float rounding error.
  const int n = (int)roundf(full * scale);
  if(n > 0 && fabsf((float)n / full - scale) <= scale * FLT_EPSILON)
    return n;
  return MAX(1, (int)(full * scale * (1.0f - 2.0f * FLT_EPSILON)));
}

static inline int _mirror_axis(const float full, const float scale)
{
  const int w = _size(full, scale);
  return CLAMP((int)roundf(full * scale - 1.0f), w - 1, w);
}

// how one axis of the input is read: output pixel t along the output axis
// that feeds it reads input pixel b + s * t, counted from position 0 of the
// image. [lo, hi] is the input range read, clamped to the image.
typedef struct _flip_axis_t
{
  int b, s, lo, hi, len, w;
} _flip_axis_t;

static void _axis(const dt_dev_pixelpipe_iop_t *const piece,
                  const dt_image_orientation_t orientation,
                  const dt_iop_roi_t *const roi_out,
                  const gboolean is_x,
                  _flip_axis_t *a)
{
  const gboolean swap = (orientation & ORIENTATION_SWAP_XY) != 0;
  const gboolean mirrored =
    (orientation & (is_x ? ORIENTATION_FLIP_X : ORIENTATION_FLIP_Y)) != 0;
  const float full = is_x ? piece->buf_in.width : piece->buf_in.height;
  // the output axis this input axis comes out on
  const int o = (is_x != swap) ? roi_out->x : roi_out->y;
  a->len = (is_x != swap) ? roi_out->width : roi_out->height;
  a->w = _size(full, roi_out->scale);
  a->s = mirrored ? -1 : 1;
  a->b = mirrored ? _mirror_axis(full, roi_out->scale) - o : o;
  const int e = a->b + a->s * (a->len - 1);
  a->lo = CLAMP(MIN(a->b, e), 0, a->w - 1);
  a->hi = CLAMP(MAX(a->b, e), 0, a->w - 1);
}

// the mirror axes in points, see distort_transform()
static inline void _mirror(const dt_dev_pixelpipe_iop_t *const piece, float *mx, float *my)
{
  // a piece outside any pipe, as the v1 mask migration in masks.c uses for
  // points normalized to a 1x1 image, mirrors about the image edge
  if(piece->iscale <= 0.0f)
  {
    *mx = piece->buf_in.width;
    *my = piece->buf_in.height;
    return;
  }
  // the darkroom draws shapes through the preview pipe, whose input is downscaled
  // by iscale, over the full pipe's image. mirroring there about the last pixel
  // of the full resolution image keeps them on it. The preview size is truncated
  // independently per dimension, so the exact full size is taken from the full
  // pipe's piece if available, buf_in * iscale is only the fallback.
  if(piece->iscale > 1.0f)
  {
    float fw = piece->buf_in.width * piece->iscale;
    float fh = piece->buf_in.height * piece->iscale;
    dt_develop_t *dev = piece->module->dev;
    const dt_dev_pixelpipe_iop_t *fpiece
        = dev && dev->full.pipe ? dt_dev_distort_get_iop_pipe(dev, dev->full.pipe, piece->module) : NULL;
    // use it only if it belongs to the full pipe and agrees with the preview within
    // a preview pixel, the full pipe might be stale or being rebuilt
    if(fpiece && fpiece->iscale == 1.0f
       && fabsf(fpiece->buf_in.width / piece->iscale - piece->buf_in.width) <= 1.0f
       && fabsf(fpiece->buf_in.height / piece->iscale - piece->buf_in.height) <= 1.0f)
    {
      fw = fpiece->buf_in.width;
      fh = fpiece->buf_in.height;
    }
    *mx = (fw - 1.0f) / piece->iscale;
    *my = (fh - 1.0f) / piece->iscale;
    return;
  }
  const float scale = piece->processed_roi_out.scale > 0.0f ? piece->processed_roi_out.scale : 1.0f;
  *mx = _mirror_axis(piece->buf_in.width, scale) / scale;
  *my = _mirror_axis(piece->buf_in.height, scale) / scale;
}

// out(i, j) from in through the axes, ch channels per pixel (4 in the pipe, 1 for masks)
static void _gather(float *const restrict out,
                    const float *const restrict in,
                    const int ch,
                    const dt_iop_roi_t *const roi_in,
                    const dt_iop_roi_t *const roi_out,
                    const gboolean swap,
                    const _flip_axis_t *const ax,
                    const _flip_axis_t *const ay)
{
  const int ow = roi_out->width;
  const int oh = roi_out->height;
  const int iw = roi_in->width;
  const int ih = roi_in->height;
  DT_OMP_FOR()
  for(int j = 0; j < oh; j++)
    for(int i = 0; i < ow; i++)
    {
      const int x = CLAMP(ax->b - roi_in->x + ax->s * (swap ? j : i), 0, iw - 1);
      const int y = CLAMP(ay->b - roi_in->y + ay->s * (swap ? i : j), 0, ih - 1);
      if(ch == 4)
        copy_pixel_nontemporal(out + 4 * ((size_t)j * ow + i), in + 4 * ((size_t)y * iw + x));
      else
        for(int c = 0; c < ch; c++)
          out[(size_t)ch * ((size_t)j * ow + i) + c] = in[(size_t)ch * ((size_t)y * iw + x) + c];
    }
  if(ch == 4) dt_omploop_sfence(); // nontemporal writes must complete before the output is read
}
