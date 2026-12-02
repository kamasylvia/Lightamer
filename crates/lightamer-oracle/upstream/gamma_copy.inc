static void _copy_output(const float *const restrict in,
                         float *const restrict out,
                         const size_t buffsize)
{
  // channel 3 carries mask data in the pipe, not opacity
  DT_OMP_FOR_SIMD(aligned(in, out: 64))
  for(size_t j = 0; j < buffsize; j += 4)
  {
    for(size_t c = 0; c < 3; c++)
      out[j + c] = in[j + c];
    out[j + 3] = 1.0f;
  }
}
