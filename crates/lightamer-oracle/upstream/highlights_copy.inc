// Copy an image buffer, specifying the number of floats it contains.
// Use of this function is to be preferred over a bare memcpy both
// because it helps document the purpose of the code and because it
// gives us a single point where we can optimize performance on
// different architectures.
void dt_iop_image_copy(float *const __restrict__ out,
                       const float *const __restrict__ in,
                       const size_t nfloats)
{
#ifdef _OPENMP
  if(nfloats > parallel_imgop_minimum)	// is the copy big enough to outweigh threading overhead?
  {
    float *const outv __attribute__((aligned(16))) = out;
    const float *const inv __attribute__((aligned(16))) = in;
    // we can gain a little by using a small number of threads in
    // parallel, but not much since the memory bus quickly saturates
    // (basically, each core can saturate a memory channel, so a
    // system with quad-channel memory won't be able to take advantage
    // of more than four cores).
    const int nthreads = MIN(dt_get_num_threads(), parallel_imgop_maxthreads);
    // determine the number of 4-float vectors to be processed by each thread
    const size_t chunksize = (((nfloats + nthreads - 1) / nthreads) + 3) / 4;
    DT_OMP_FOR_CAP_THREADS(nthreads, )
    for(size_t chunk = 0; chunk < nthreads; chunk++)
    {
      const size_t limit = MIN(4*(chunk+1)*chunksize, nfloats);
      const size_t limit4 = limit & ~3;
      for(size_t k = 4 * chunk * chunksize; k < limit4; k += 4)
        copy_pixel_nontemporal(outv + k, inv + k);
      // handle any leftover pixels in the final slice
      for(size_t k = 0; k < (limit & 3); k++)
        outv[k + limit4] = inv[k + limit4];
    }
    return;
  }
#endif // _OPENMP
  // no OpenMP, or image too small to bother parallelizing
  memcpy(out, in, nfloats * sizeof(float));
}

// Copy an image buffer, specifying the regions of interest.  The
// output RoI may be larger than the input RoI, in which case the
// result is padded with zeros.  If the output RoI is
// smaller than the input RoI, only a portion of the input buffer will
// be copied.
void dt_iop_copy_image_roi(float *const __restrict__ out,
                           const float *const __restrict__ in,
                           const size_t ch,
                           const dt_iop_roi_t *const __restrict__ roi_in,
                           const dt_iop_roi_t *const __restrict__ roi_out)
{
  if(roi_in->width == roi_out->width
     && roi_in->height == roi_out->height)
  {
    // fast path, just copy the entire contents of the buffer
    dt_iop_image_copy_by_size(out, in, roi_out->width, roi_out->height, ch);
    return;
  }

  const int dy = roi_out->y - roi_in->y;
  const int dx = roi_out->x - roi_in->x;

  // we may copy data per line if data for roi_out are fully available in roi_in
  // a negative offset puts the first requested row or column before the start of
  // the input buffer, which the checks against its width and height do not catch,
  // so require both to be non-negative and leave the rest to the slow path
  if(dx >= 0 && dy >= 0
      && (roi_in->width - dx >= roi_out->width)
      && (roi_in->height - dy >= roi_out->height))
  {
    const size_t lwidth = sizeof(float) * roi_out->width * ch;
    DT_OMP_FOR()
    for(size_t row = 0; row < roi_out->height; row++)
    {
      float *o = out + (size_t)(ch * row * roi_out->width);
      const float *i = in + (size_t)(ch * (roi_in->width * (row + dy) + dx));
      memcpy(o, i, lwidth);
    }
    return;
  }

  // the RoI are inconsistant so we do a copy per location and fill by zero if
  // not available in RoI-in
  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < roi_out->height; row++)
  {
    for(int col = 0; col < roi_out->width; col++)
    {
      const int irow = row + dy;
      const int icol = col + dx;
      const size_t ox = (size_t)ch * (row * roi_out->width + col);
      const size_t ix = (size_t)ch * (irow * roi_in->width + icol);
      const gboolean avail = irow >= 0 && irow < roi_in->height
                          && icol >= 0 && icol < roi_in->width;

      for(int c = 0; c < ch; c++)
        out[ox+c] = avail ? in[ix+c] : 0.0f;
    }
  }
}
