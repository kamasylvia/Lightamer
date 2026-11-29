#if defined(__APPLE__) && defined(__aarch64__)
#define DT_CACHELINE_BYTES 128
#define DT_CACHELINE_FLOATS 32
#define DT_CACHELINE_PIXELS 8
#else
#define DT_CACHELINE_BYTES 64
#define DT_CACHELINE_FLOATS 16
#define DT_CACHELINE_PIXELS 4
#endif /* __APPLE__ && __aarch64__ */
#define DT_ALIGNED_ARRAY __attribute__((aligned(DT_CACHELINE_BYTES)))
#define DT_ALIGNED_PIXEL __attribute__((aligned(16)))
// To be able to vectorize per-pixel loops, we need to operate on all four channels.
// All current compilers are able to do so.
#define DT_PIXEL_SIMD_CHANNELS 4
#if defined(_OPENMP) && defined(OPENMP_SIMD_)
//https://stackoverflow.com/questions/45762357/how-to-concatenate-strings-in-the-arguments-of-pragma
#define _DT_Pragma_(x) _Pragma(#x)
#define _DT_Pragma(x) _DT_Pragma_(x)
#define for_each_channel(_var, ...) \
  _DT_Pragma(omp simd __VA_ARGS__) \
  for (size_t _var = 0; _var < DT_PIXEL_SIMD_CHANNELS; _var++)
#define for_four_channels(_var, ...) \
  _DT_Pragma(omp simd __VA_ARGS__) \
  for (size_t _var = 0; _var < 4; _var++)
#define for_three_channels(_var, ...) \
  _DT_Pragma(omp simd __VA_ARGS__) \
  for (size_t _var = 0; _var < 3; _var++)
#else
#define for_each_channel(_var, ...) \
  for (size_t _var = 0; _var < DT_PIXEL_SIMD_CHANNELS; _var++)
#define for_four_channels(_var, ...) \
  for (size_t _var = 0; _var < 4; _var++)
#define for_three_channels(_var, ...) \
  for (size_t _var = 0; _var < 3; _var++)
#endif
static inline float max3f(const float* array)
{
  return fmaxf(fmaxf(array[0], array[1]), array[2]);
}

static inline float min3f(const float* array)
{
  return fminf(fminf(array[0], array[1]), array[2]);
}
