#define PROOF_BLOCK 256

// a soft proof's export clips the linear value v: below 0, or above the
// range its encoding stores, by more than the tolerance. the range: up
// to 1 / gamut_scale for an SDR proof, light up to the peak for PQ and
// scene light up to 1 for HLG, what dt_hdr_encode() clamps
static inline gboolean _out_of_gamut(const float *const v,
                                     const dt_iop_colorout_data_t *const d)
{
  float scale[3] = { d->gamut_scale[0], d->gamut_scale[1], d->gamut_scale[2] };
  if(d->hdr_transfer == DT_HDR_PQ)
  {
    for(int c = 0; c < 3; c++) scale[c] = DT_HDR_PQ_WHITE_SCALE;
  }
  else if(d->hdr_transfer != DT_HDR_NONE)
  {
    const float positive[3] = { MAX(v[0], 0.0f), MAX(v[1], 0.0f), MAX(v[2], 0.0f) };
    const float hlg = dt_hdr_hlg_scene_scale(dt_hdr_hlg_luminance(positive, d->hdr_transfer));
    for(int c = 0; c < 3; c++) scale[c] = hlg;
  }
  const float tolerance = d->gamut_tolerance;
  const float below = -tolerance * MAX(MAX(MAX(v[0], v[1]), v[2]), 0.0f) - d->gamut_black;
  for(int c = 0; c < 3; c++)
    if(v[c] < below || v[c] * scale[c] > 1.0f + tolerance) return TRUE;
  return FALSE;
}

// marks the colors of a block of Lab pixels that are out of the proof's
// gamut, by littlecms' gamut check
static void _gamut_alarm(const dt_iop_colorout_data_t *const d,
                         const float *const in,
                         uint8_t *const marked,
                         const size_t count)
{
  // gamut_xform gives its alarm codes, zero, for a color out of the
  // proof's gamut: Lab 0, -128, -128, the corner of the encoding, which
  // an in-gamut color only comes back as through an identity Lab proof,
  // as the hidden Lab output is, for an input that encodes there
  cmsUInt16Number lab[3 * PROOF_BLOCK] = { 0 }, gamut[3 * PROOF_BLOCK];
  for(size_t j = 0; j < count; j++)
  {
    const float *const l = in + 4 * j;
    const cmsCIELab ref = { l[0], l[1], l[2] };
    cmsFloat2LabEncoded(lab + 3 * j, &ref);
  }
  cmsDoTransform(d->gamut_xform, lab, gamut, count);
  for(size_t j = 0; j < count; j++)
  {
    const cmsUInt16Number *const g = gamut + 3 * j;
    marked[j] = !(g[0] | g[1] | g[2]);
  }
}

// the gamut check's marks of npixels pixels, from the Lab input through
// gamut_xform or else from the linear values the transform wrote; NULL
// without memory, which leaves the proof unmarked
static uint8_t *_gamut_marks(const dt_iop_colorout_data_t *const d,
                             const float *const lab,
                             const float *const linear,
                             const size_t npixels)
{
  uint8_t *const marked = dt_alloc_aligned(npixels);
  if(!marked) return NULL;
  if(d->gamut_xform)
  {
    DT_OMP_FOR()
    for(size_t start = 0; start < npixels; start += PROOF_BLOCK)
      _gamut_alarm(d, lab + 4 * start, marked + start, MIN(start + PROOF_BLOCK, npixels) - start);
  }
  else
  {
    DT_OMP_FOR()
    for(size_t k = 0; k < npixels; k++)
      marked[k] = _out_of_gamut(linear + 4 * k, d);
  }
  return marked;
}

static void _paint_gamut_marks(const dt_iop_colorout_data_t *const d,
                               float *const out,
                               const uint8_t *const marked,
                               const size_t npixels)
{
  const float *const mark = d->gamut_mark;
  DT_OMP_FOR()
  for(size_t k = 0; k < npixels; k++)
    if(marked[k])
      for(int c = 0; c < 3; c++) out[4 * k + c] = mark[c];
}

// an ink proof shows a deliverable darktable does not export, and a frame
// holds RGB: Lab to the proof's values, clipped to what its integer
// encoding holds, and from there to the window's output. the proper place
// for it is a soft proof in the print module. marked, if not NULL, takes
// the gamut check's marks
static void _transform_ink_proof(const dt_iop_colorout_data_t *const d,
                                 float *restrict out,
                                 const float *restrict in,
                                 const size_t npixels,
                                 uint8_t *const marked)
{
  const int nch = d->proof_channels;
  DT_OMP_FOR()
  for(size_t start = 0; start < npixels; start += PROOF_BLOCK)
  {
    const size_t count = MIN(start + PROOF_BLOCK, npixels) - start;
    float DT_ALIGNED_ARRAY proof[cmsMAXCHANNELS * PROOF_BLOCK];

    cmsDoTransform(d->proof_xform, in + 4 * start, proof, count);
    if(marked) _gamut_alarm(d, in + 4 * start, marked + start, count);
    for(size_t j = 0; j < count * nch; j++) proof[j] = CLIP(proof[j]);
    cmsDoTransform(d->xform, proof, out + 4 * start, count);
  }
}

// what an export writes after its transform: the HDR transfer function,
// and the clip of an integer file. dt_hdr_encode() already clamps the
// signal
static void _encode(const dt_iop_colorout_data_t *const d,
                    float *const restrict out,
                    const size_t npixels)
{
  if(d->hdr_transfer)
  {
    DT_OMP_FOR()
    for(size_t k = 0; k < npixels; k++)
      dt_hdr_encode(out + 4*k, d->hdr_transfer);
  }
  if(d->clip)
  {
    DT_OMP_FOR()
    for(size_t k = 0; k < npixels; k++)
      for(int c = 0; c < 3; c++) out[4 * k + c] = CLIP(out[4 * k + c]);
  }
}

// Lab to the output's values, as an export writes them. marked, if not
// NULL, takes the gamut check's marks, NULL without memory or for a Lab
// output. FALSE without a transform
static gboolean _to_output(const dt_iop_colorout_data_t *const d,
                           float *const restrict out,
                           const float *const restrict in,
                           const size_t npixels,
                           uint8_t **const marked)
{
  if(marked) *marked = NULL;
  if(d->type == DT_COLORSPACE_LAB)
  {
    dt_iop_image_copy(out, in, 4 * npixels);
  }
  else if(dt_is_valid_colormatrix(d->cmatrix[0][0]))
  {
    const gboolean linear = _transform_cmatrix(d, out, in, npixels);
    if(marked) *marked = _gamut_marks(d, in, out, npixels);
    if(!linear) _process_fastpath_apply_tonecurves(d, out, npixels);
  }
  else if(d->proof_xform)
  {
    if(marked) *marked = dt_alloc_aligned(npixels);
    _transform_ink_proof(d, out, in, npixels, marked ? *marked : NULL);
  }
  else if(d->xform)
  {
    _transform_lcms(d, out, in, npixels);
    if(marked) *marked = _gamut_marks(d, in, out, npixels);
  }
  else
    return FALSE;
  _encode(d, out, npixels);
  return TRUE;
}
