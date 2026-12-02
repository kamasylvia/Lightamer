static gboolean _matrix_like_lcms(const cmsHPROFILE profile,
                                  const dt_iop_color_intent_t intent,
                                  const gboolean bpc)
{
  if(intent == DT_INTENT_ABSOLUTE_COLORIMETRIC) return FALSE;
  const gboolean forced = cmsGetEncodedICCversion(profile) >= 0x4000000
    && (intent == DT_INTENT_PERCEPTUAL || intent == DT_INTENT_SATURATION);
  if(!bpc && !forced) return TRUE;
  cmsCIEXYZ black;
  cmsDetectDestinationBlackPoint(&black, profile, intent, 0);
  return black.X == 0.0 && black.Y == 0.0 && black.Z == 0.0;
}

// the matrix path an export takes, unless "always use LittleCMS 2" asks
// for littlecms; a soft proof takes it only where it reproduces littlecms
// for the proof's intent and black point compensation
static gboolean _matrix_path(dt_iop_colorout_data_t *d,
                             const cmsHPROFILE output,
                             const gboolean proof,
                             const dt_iop_color_intent_t intent,
                             const gboolean bpc,
                             const gboolean force_lcms2)
{
  if(force_lcms2 || (proof && !_matrix_like_lcms(output, intent, bpc))) return FALSE;
  return !dt_colorspaces_get_matrix_from_output_profile(output, d->cmatrix,
                                                        d->lut[0], d->lut[1], d->lut[2], LUT_SAMPLES);
}

// 1 over the linear value at which channel c of the matrix path's encoding
// exceeds 1: the curve's table up to 1, its extrapolation above
static float _encoding_scale(const dt_iop_colorout_data_t *const d, const int c)
{
  const float *const lut = d->lut[c];
  if(lut[0] < 0.0f) return 1.0f;
  if(lut[0] > 1.0f) return INFINITY;
  if(lut[LUT_SAMPLES - 1] > 1.0f)
  {
    int lo = 0, hi = LUT_SAMPLES - 1;
    while(hi - lo > 1)
    {
      const int mid = (lo + hi) / 2;
      if(lut[mid] > 1.0f)
        hi = mid;
      else
        lo = mid;
    }
    const float f = (1.0f - lut[lo]) / (lut[hi] - lut[lo]);
    return (LUT_SAMPLES - 1) / (lo + f);
  }
  // dt_iop_eval_exp(): a[1] * (x * a[0])^a[2]
  const float *const a = d->unbounded_coeffs[c];
  if(!(a[0] > 0.0f && a[1] > 0.0f && a[2] > 0.0f)) return 0.0f;
  return 1.0f / MAX(1.0f, powf(1.0f / a[1], 1.0f / a[2]) / a[0]);
}

static void _delete_transforms(dt_iop_colorout_data_t *d)
{
  if(d->xform) cmsDeleteTransform(d->xform);
  if(d->proof_xform) cmsDeleteTransform(d->proof_xform);
  if(d->gamut_xform) cmsDeleteTransform(d->gamut_xform);
  if(d->gamut_context) cmsDeleteContext(d->gamut_context);
  dt_free_align(d->clut);
  d->xform = NULL;
  d->proof_xform = NULL;
  d->gamut_xform = NULL;
  d->gamut_context = NULL;
  d->clut = NULL;
}

// Lab to output, with the intent and black point compensation of the
// export or the soft proof. an ink proof goes to its values first (see
// _transform_ink_proof()), and from there to output relative colorimetric.
// alarm adds littlecms' gamut check against the proof
static void _create_transforms(dt_iop_colorout_data_t *d,
                               const cmsHPROFILE Lab,
                               const cmsHPROFILE output,
                               const cmsUInt32Number output_format,
                               const cmsHPROFILE ink,
                               const dt_iop_color_intent_t intent,
                               const gboolean bpc,
                               const gboolean alarm)
{
  const uint32_t flags = bpc ? cmsFLAGS_BLACKPOINTCOMPENSATION : 0;
  if(ink)
  {
    // the ink's values in littlecms' own encoding (PT_ANY), where [0, 1]
    // is what an integer encoding holds
    const cmsUInt32Number proof_format =
      FLOAT_SH(1) | CHANNELS_SH(cmsChannelsOfColorSpace(cmsGetColorSpace(ink))) | BYTES_SH(4);
    d->proof_channels = T_CHANNELS(proof_format);
    d->proof_xform = cmsCreateTransform(Lab, TYPE_LabA_FLT, ink, proof_format, intent,
                                        cmsFLAGS_NOCACHE | flags);
    d->xform = cmsCreateTransform(ink, proof_format, output, output_format,
                                  INTENT_RELATIVE_COLORIMETRIC, cmsFLAGS_NOCACHE);
  }
  else
    d->xform = cmsCreateTransform(Lab, TYPE_LabA_FLT, output, output_format, intent, flags);

  // littlecms' own gamut check, from its proofing transform: it rates a
  // LUT profile, a printer's, by a relative colorimetric round trip, which
  // a round trip with the proof's intent does not reproduce under a
  // perceptual table. it samples that rating on a grid, the only measure
  // there. on 16 bits every littlecms version writes the context's alarm
  // codes in place of such a color, where a float transform writes -1 in
  // 2.16 and the codes in 2.19
  if(alarm)
  {
    static const cmsUInt16Number codes[cmsMAXCHANNELS] = { 0 };
    d->gamut_context = cmsCreateContext(NULL, NULL);
    if(d->gamut_context)
    {
      cmsSetAlarmCodesTHR(d->gamut_context, codes);
      d->gamut_xform = cmsCreateProofingTransformTHR
        (d->gamut_context, Lab, TYPE_Lab_16, Lab, TYPE_Lab_16, ink ? ink : output, intent,
         INTENT_RELATIVE_COLORIMETRIC, cmsFLAGS_NOCACHE | flags | cmsFLAGS_GAMUTCHECK);
    }
  }

  if(!d->xform || (ink && !d->proof_xform) || (alarm && !d->gamut_xform))
    _delete_transforms(d);
}
