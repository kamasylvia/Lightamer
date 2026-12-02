static inline int FC(const size_t row, const size_t col, const uint32_t filters)
{
  return filters >> (((row << 1 & 14) + (col & 1)) << 1) & 3;
}

#define RED 0
#define GREEN 1
#define BLUE 2
#define ALPHA 3

static inline float dt_iop_get_processed_maximum(dt_dev_pixelpipe_iop_t *piece)
{
  return  fmaxf(1.0f, max3f(piece->pipe->dsc.processed_maximum));
}

static inline float dt_iop_get_processed_minimum(dt_dev_pixelpipe_iop_t *piece)
{
  return  fmaxf(1.0f, min3f(piece->pipe->dsc.processed_maximum));
}
