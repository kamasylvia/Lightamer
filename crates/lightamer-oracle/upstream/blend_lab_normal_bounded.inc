_BLEND_FUNC _blend_normal_bounded(const float *const a,
                                  const float *const b,
                                  float *const out,
                                  const float *const restrict mask,
                                  const size_t stride,
                                  const dt_aligned_pixel_t min,
                                  const dt_aligned_pixel_t max)
{
  for(size_t i = 0; i < stride; i++)
  {
    size_t j = i * DT_BLENDIF_LAB_CH;
    const float local_opacity = mask[i];
    dt_aligned_pixel_t ta, tb;

    _blend_Lab_scale(a + j, ta);
    _blend_Lab_scale(b + j, tb);

    for_each_channel(x)
      tb[x] = _CLAMP(ta[x] * (1.0f - local_opacity) + tb[x] * local_opacity, min[x], max[x]);

    _blend_Lab_rescale(tb, out + j);
    out[j + DT_BLENDIF_LAB_BCH] = local_opacity;
  }
}
