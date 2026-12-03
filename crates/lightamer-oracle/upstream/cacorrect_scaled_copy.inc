void dt_iop_image_scaled_copy(float *const restrict buf,
                              const float *const restrict src,
                              const float scale,
                              const size_t width,
                              const size_t height,
                              const size_t ch)
{
  const size_t nfloats = width * height * ch;
#ifdef _OPENMP
  if(nfloats > parallel_imgop_minimum)	// is the copy big enough to outweigh threading overhead?
  {
    // we can gain a little by using a small number of threads in
    // parallel, but not much since the memory bus quickly saturates
    // (basically, each core can saturate a memory channel, so a
    // system with quad-channel memory won't be able to take advantage
    // of more than four cores).
    const int nthreads = MIN(dt_get_num_threads(), parallel_imgop_maxthreads);
    DT_OMP_FOR_SIMD_CAP_THREADS(nthreads, aligned(buf, src : 16))
    for(size_t k = 0; k < nfloats; k++)
      buf[k] = scale * src[k];
    return;
  }
#endif // _OPENMP
  // no OpenMP, or image too small to bother parallelizing
  DT_OMP_SIMD(aligned(buf, src : 16))
  for(size_t k = 0; k < nfloats; k++)
    buf[k] = scale * src[k];
}
