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
/** Calculate the xtrans pattern color from the row and column **/
static inline int FCNxtrans(const int row, const int col, const uint8_t (*const xtrans)[6])
{
  // Add +600 (which must be a multiple of CFA width 6) as offset can
  // be negative and need to ensure a non-negative array index. The
  // negative offsets in current code come from the demosaic iop:
  // Markesteijn 1-pass (-12), Markesteijn 3-pass (-17), and VNG (-2).
  const int irow = row + 600;
  const int icol = col + 600;
  assert(irow >= 0 && icol >= 0);

  return xtrans[irow % 6][icol % 6];
}


DT_OMP_DECLARE_SIMD()
static inline int fcol(const int row, const int col, const uint32_t filters, const uint8_t (*const xtrans)[6])
{
  if(filters == 9)
    return FCNxtrans(row, col, xtrans);
  else
    return FC(row, col, filters);
}

