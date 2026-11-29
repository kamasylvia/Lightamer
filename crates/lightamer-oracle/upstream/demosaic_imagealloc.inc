static inline float *__restrict__ dt_iop_image_alloc(const size_t width,
                                                     const size_t height,
                                                     const size_t ch)
{
  return dt_alloc_align_float(width * height * ch);
}

