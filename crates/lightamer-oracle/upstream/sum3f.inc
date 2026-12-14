#define DT_ONE_THIRD 0x1.555556p-2f // the float nearest to 1/3, as in data/kernels/common.h

// sum and mean of the first three channels, like sum3() and mean3() in data/kernels/common.h
static inline float sum3f(const float *array)
{
  return array[0] + array[1] + array[2];
}

static inline float mean3f(const float *array)
{
  return sum3f(array) * DT_ONE_THIRD;
}
