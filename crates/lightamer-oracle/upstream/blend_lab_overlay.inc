_BLEND_FUNC _blend_overlay(const float *const a,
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
    const float local_opacity2 = local_opacity * local_opacity;
    dt_aligned_pixel_t ta, tb;

    _blend_Lab_scale(&a[j], ta);
    _blend_Lab_scale(&b[j], tb);

    const float lmin = 0.0f;
    const float lmax = max[0] + fabsf(min[0]);
    const float la = _CLAMP(ta[0] + fabsf(min[0]), lmin, lmax);
    const float lb = _CLAMP(tb[0] + fabsf(min[0]), lmin, lmax);
    const float halfmax = lmax / 2.0f;
    const float doublemax = lmax * 2.0f;

    tb[0] = _CLAMP(la * (1.0f - local_opacity2)
                   + (la > halfmax ? lmax - (lmax - doublemax * (la - halfmax)) * (lmax - lb)
                                   : (doublemax * la) * lb)
                     * local_opacity2, lmin, lmax)
            - fabsf(min[0]);

    const float f = fmaxf(ta[0], 0.01f);
    tb[1] = _CLAMP(ta[1] * (1.0f - local_opacity2) + (ta[1] + tb[1]) * tb[0] / f * local_opacity2, min[1], max[1]);
    tb[2] = _CLAMP(ta[2] * (1.0f - local_opacity2) + (ta[2] + tb[2]) * tb[0] / f * local_opacity2, min[2], max[2]);

    _blend_Lab_rescale(tb, out + j);
    out[j + DT_BLENDIF_LAB_BCH] = local_opacity;
  }
}
