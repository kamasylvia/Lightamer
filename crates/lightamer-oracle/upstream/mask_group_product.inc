void dt_masks_combine_product(float *const restrict dest,
                              float *const restrict newmask,
                              const size_t npixels,
                              const float opacity,
                              const int inverted)
{
  // multiply the accumulator by this shape, as a classic multi-channel
  // parametric mask combines its channels. Onto the empty base this gives 0,
  // as intersection does
  if(inverted)
  {
    DT_OMP_FOR_SIMD(aligned(dest, newmask : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * (1.0f - newmask[index]);
      dest[index] *= mask;
    }
  }
  else
  {
    DT_OMP_FOR_SIMD(aligned(dest, newmask : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * newmask[index];
      dest[index] *= mask;
    }
  }
}
