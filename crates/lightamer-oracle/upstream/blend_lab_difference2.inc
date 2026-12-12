_BLEND_FUNC _blend_difference2(const float *const a,
                               const float *const b,
                               float *const out,
                               const float *const restrict mask,
                               const size_t stride,
                               const dt_aligned_pixel_t min,
                               const dt_aligned_pixel_t max)
{
  for(size_t i = 0, j = 0; i < stride; i++, j += DT_BLENDIF_LAB_CH)
  {
    const float local_opacity = mask[i];
    dt_aligned_pixel_t ta, tb;

    _blend_Lab_scale(a + j, ta);
    _blend_Lab_scale(b + j, tb);

    for_each_channel(x)
      tb[x] = fabsf(ta[x] - tb[x]) / fabsf(max[x] - min[x]);
    tb[0] = max3f(tb);

    tb[0] = _CLAMP(ta[0] * (1.0f - local_opacity) + tb[0] * local_opacity, min[0], max[0]);
    tb[1] = 0.0f;
    tb[2] = 0.0f;

    _blend_Lab_rescale(tb, out + j);
    out[j + DT_BLENDIF_LAB_BCH] = local_opacity;
  }
}
