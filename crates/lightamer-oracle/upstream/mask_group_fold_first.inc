// `buffer`: the same expression, so the result is bit for bit the same
static void _fold_first_maximum(float *const restrict buffer,
                                const size_t npixels,
                                const float opacity,
                                const int inverted)
{
  if(inverted)
  {
    DT_OMP_FOR_SIMD(aligned(buffer : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * (1.0f - buffer[index]);
      buffer[index] = MAX(0.0f, mask);
    }
  }
  else
  {
    DT_OMP_FOR_SIMD(aligned(buffer : 64))
    for(size_t index = 0; index < npixels; index++)
    {
      const float mask = opacity * buffer[index];
      buffer[index] = MAX(0.0f, mask);
    }
  }
}
