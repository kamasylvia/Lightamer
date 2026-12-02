static inline void _lookup_hsm(const dt_aligned_pixel_t hsv,
                               dt_aligned_pixel_t correction,
                               const int hue_div,
                               const int sat_div,
                               const int val_div,
                               const float *hsm)
{
  const float h = (hsv[0] - floorf(hsv[0])) * (float)hue_div;
  const float s = CLIP(hsv[1]) * (float)(sat_div-1);
  const float v = CLIP(hsv[2]) * (float)(val_div-1);
  const int hi[2] = { MIN((int)h, hue_div-1), (MIN((int)h,   hue_div-1)+1) % hue_div };
  const int si[2] = { MIN((int)s, sat_div-1),  MIN((int)s+1, sat_div-1) };
  const int vi[2] = { MIN((int)v, val_div-1),  MIN((int)v+1, val_div-1) };
  const float hf = CLIP(h - hi[0]);
  const float sf = CLIP(s - si[0]);
  const float vf = CLIP(v - vi[0]);

  correction[0] = correction[1] = correction[2] = 0.0f;
  for(int z = 0; z < 2; z++)
    for(int y = 0; y < 2; y++)
      for(int x = 0; x < 2; x++)
      {
        // DNG stores saturation first, then hue, then value, with three floats per cell
        const size_t index = 3 * (((size_t)vi[z] * hue_div + hi[y]) * sat_div + si[x]);
        const float weight = (z ? vf : 1.0f - vf)
                           * (y ? hf : 1.0f - hf)
                           * (x ? sf : 1.0f - sf);
        for(int c = 0; c < 3; c++)
          correction[c] += weight * hsm[index + c];
      }
}

// the DNG hue/saturation tables are specified for ProPhoto primaries
// and are scaled to levels without any exposure or RGB coeffs as found
// after rawprepare.
static inline float _srgb_to_linear(const float x)
{
  return x <= 0.04045f ? x / 12.92f : powf((x + 0.055f) / 1.055f, 2.4f);
}
static inline float _linear_to_srgb(const float x)
{
  return x <= 0.0031308f ? 12.92f * x : 1.055f * powf(x, 1.0f / 2.4f) - 0.055f;
}

// legacy buffers contain Lab; RGB buffers are still linear here so the
// working profile is encoded only after applying the look
static void _process_dng_look(float *data,
                              const size_t width,
                              const size_t height,
                              const dt_iop_colorin_data_t *d,
                              const float exposure)
{
  DT_OMP_FOR(collapse(2))
  for(size_t row = 0; row < height; row++)
  {
    for(size_t col = 0; col < width; col++)
    {
      const size_t k = (size_t)4 * (width * row + col);

      dt_aligned_pixel_t prophoto_rgb = { 0.0f };
      dt_aligned_pixel_t hsv;
      dt_aligned_pixel_t correction;
      dt_aligned_pixel_t out;

      if(d->output_rgb)
      {
        dt_aligned_pixel_t xyz;
        dt_apply_transposed_color_matrix(&data[k], d->work_profile->matrix_in_transposed, xyz);
        dt_XYZ_to_prophotorgb(xyz, prophoto_rgb);
      }
      else
        dt_Lab_to_prophotorgb(&data[k], prophoto_rgb);
      dt_vector_div1(prophoto_rgb, prophoto_rgb, exposure);
      dt_RGB_2_HSV(prophoto_rgb, hsv);

      float v_encoded = hsv[2];
      if(d->hsm_encode == 1)  // sRGB
        v_encoded = _linear_to_srgb(CLIP(v_encoded));

      dt_aligned_pixel_t hsv_for_lookup = { hsv[0], hsv[1], v_encoded, 0.0f};
      _lookup_hsm(hsv_for_lookup, correction, d->hue_div, d->sat_div, d->val_div, d->hsm);

      hsv[0] += correction[0] / 360.0f;
      hsv[0] -= floorf(hsv[0]); // stay within the 360° hue circle
      hsv[1] = CLIP(hsv[1] * correction[1]);
      float v_corrected = v_encoded * correction[2];
      if(d->hsm_encode == 1)  // sRGB
        v_corrected = _srgb_to_linear(v_corrected);
      hsv[2] = CLIP(v_corrected);
      dt_HSV_2_RGB(hsv, prophoto_rgb);
      dt_vector_mul1(prophoto_rgb, prophoto_rgb, exposure);
      if(d->output_rgb)
      {
        dt_aligned_pixel_t xyz, linear;
        dt_prophotorgb_to_XYZ(prophoto_rgb, xyz);
        dt_apply_transposed_color_matrix(xyz, d->work_profile->matrix_out_transposed, linear);
        linear[3] = data[k+3];
        dt_ioppr_encode_rgb(linear, out, d->work_profile);
      }
      else
        dt_prophotorgb_to_Lab(prophoto_rgb, out);
      out[3] = data[k+3]; // copy alpha
      copy_pixel(&data[k], out);
    }
  }
}
