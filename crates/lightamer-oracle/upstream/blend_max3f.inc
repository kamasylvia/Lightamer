static inline float max3f(const float* array)
{
  return fmaxf(fmaxf(array[0], array[1]), array[2]);
}
