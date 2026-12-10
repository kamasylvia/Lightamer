// associative and commutative, with the empty mask as identity, but not
// idempotent, so feathered overlaps build up smoothly instead of leaving the
// crease max() makes
void dt_masks_combine_screen(float *const restrict dest,
                             float *const restrict newmask,
                             const size_t npixels,
                             const float opacity,
                             const int inverted)
{
  if(inverted)
  {
    DT_OMP_FOR_SIMD(aligned(dest, newmask : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * (1.0f - newmask[index]);
      const float d = dest[index];
      dest[index] = d + mask - d * mask;
    }
  }
  else
  {
    DT_OMP_FOR_SIMD(aligned(dest, newmask : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * newmask[index];
      const float d = dest[index];
      dest[index] = d + mask - d * mask;
    }
  }
}
