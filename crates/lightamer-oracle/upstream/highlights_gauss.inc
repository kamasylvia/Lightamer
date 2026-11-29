static void _calc_9x9_gauss_coeffs(float *coeffs, const float sigma)
{
  float kernel[9][9];
  const float range = 4.5f * 4.5f;
  /* ignore locations with a radius > 4.5 or marked wit X
      X X 0 0 0 0 0 X X
      X 0 0 0 0 0 0 0 X
      0 0 0 0 0 0 0 0 0
      0 0 0 0 0 0 0 0 0
      0 0 0 0 0 0 0 0 0
      0 0 0 0 0 0 0 0 0
      0 0 0 0 0 0 0 0 0
      X 0 0 0 0 0 0 0 X
      X X 0 0 0 0 0 X X
  */
  const float temp = -2.0f * sigma * sigma;
  float sum = 0.0;
  for(int k = -4; k < 5; k++)
  {
    for(int j = -4; j < 5; j++)
    {
      const float rad = (float)(k*k + j*j);
      if(rad <= range)
      {
        kernel[k + 4][j + 4] = expf(rad / temp);
        sum += kernel[k + 4][j + 4];
      }
      else
        kernel[k + 4][j + 4] = 0.0f;
    }
  }

  for(int k = 0; k < 5; k++)
    for(int j = 0; j < 5; j++)
      coeffs[5*k+j] = kernel[k+4][j+4] / sum;
}
DT_OMP_DECLARE_SIMD(aligned(in, out:64))
static void _fast_9x9_kernel_1(float *in,
                               float *out,
                               const int width,
                               const int height,
                               const float sigma,
                               const float min,
                               const float max)
{
  float kern[25];
  _calc_9x9_gauss_coeffs(kern, sigma);
  const int w1 = width;
  const int w2 = 2 * width;
  const int w3 = 3 * width;
  const int w4 = 4 * width;

  #define h0 0
  #define h1 1
  #define h2 2
  #define h3 3
  #define h4 4

  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < height; row++)
  {
    for(int col = 0; col < width; col++)
    {
      const size_t i = (size_t)row * width + col;

      float val = 0.0f;
      if(col >= 4 && row >= 4 && col < width - 4 && row < height - 4)
      {
        val =
            kern[10+4] * (in[i - w4 -h2]  + in[i - w4 +h2]  + in[i - w2 -h4]  + in[i - w2 +h4] + in[i + w2 -h4] + in[i + w2 +h4] + in[i + w4 -h2] + in[i + w4 +h2]) +
            kern[5 +4] * (in[i - w4 -h1]  + in[i - w4 +h1]  + in[i - w1 -h4]  + in[i - w1 +h4] + in[i + w1 -h4] + in[i + w1 +h4] + in[i + w4 -h1] + in[i + w4 +h1]) +
            kern[4]    * (in[i - w4 +h0]  + in[i      -h4]  + in[i      +h4]  + in[i + w4 +h0]) +
            kern[15+3] * (in[i - w3 -h3]  + in[i - w3 +h3]  + in[i + w3 -h3]  + in[i + w3 +h3]) +
            kern[10+3] * (in[i - w3 -h2]  + in[i - w3 +h2]  + in[i - w2 -h3]  + in[i - w2 +h3] + in[i + w2 -h3] + in[i + w2 +h3] + in[i + w3 -h2] + in[i + w3 +h2]) +
            kern[ 5+3] * (in[i - w3 -h1]  + in[i - w3 +h1]  + in[i - w1 -h3]  + in[i - w1 +h3] + in[i + w1 -h3] + in[i + w1 +h3] + in[i + w3 -h1] + in[i + w3 +h1]) +
            kern[   3] * (in[i - w3 +h0]  + in[i      -h3]  + in[i      +h3]  + in[i + w3 +h0]) +
            kern[10+2] * (in[i - w2 -h2]  + in[i - w2 +h2]  + in[i + w2 -h2]  + in[i + w2 +h2]) +
            kern[ 5+2] * (in[i - w2 -h1]  + in[i - w2 +h1]  + in[i - w1 -h2]  + in[i - w1 +h2] + in[i + w1 -h2] + in[i + w1 +h2] + in[i + w2 -h1] + in[i + w2 +h1]) +
            kern[   2] * (in[i - w2 +h0]  + in[i      -h2]  + in[i      +h2]  + in[i + w2 +h0]) +
            kern[ 5+1] * (in[i - w1 -h1]  + in[i - w1 +h1]  + in[i + w1 -h1]  + in[i + w1 +h1]) +
            kern[   1] * (in[i - w1 +h0]  + in[i      -h1]  + in[i      +h1]  + in[i + w1 +h0]) +
            kern[   0] * (in[i      +h0]);
      }
      else
      {
        for(int ir = -4; ir <= 4; ir++)
        {
          const int irow = row+ir;
          if(irow >= 0 && irow < height)
          {
            for(int ic = -4; ic <= 4; ic++)
            {
              const int icol = col+ic;
              if(icol >=0 && icol < width)
                val += kern[5 * ABS(ir) + ABS(ic)] * in[(size_t)(irow * width + icol)];
            }
          }
        }
      }

      out[i] = CLAMPF(val, min, max);
    }
  }
  #undef h0
  #undef h1
  #undef h2
  #undef h3
  #undef h4
}
DT_OMP_DECLARE_SIMD(aligned(in, out:64))
static void _fast_9x9_kernel_2(float *in,
                               float *out,
                               const int width,
                               const int height,
                               const float sigma,
                               const float min,
                               const float max)
{
  float kern[25];
  _calc_9x9_gauss_coeffs(kern, sigma);

  const int w1 = 2 * width;
  const int w2 = 4 * width;
  const int w3 = 6 * width;
  const int w4 = 8 * width;

  #define h0 c
  #define h1 2+c
  #define h2 4+c
  #define h3 6+c
  #define h4 8+c

  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < height; row++)
  {
    for(int col = 0; col < width; col++)
    {
      const size_t i = (size_t)2 * (row * width + col);
      dt_aligned_pixel_t val = { 0.0f, 0.0f, 0.0f, 0.0f };

      if(col >= 4 && row >= 4 && col < width - 4 && row < height - 4)
      {
        for(int c = 0; c < 2; c++)
          val[c] =
            kern[10+4] * (in[i - w4 -h2]  + in[i - w4 +h2]  + in[i - w2 -h4]  + in[i - w2 +h4] + in[i + w2 -h4] + in[i + w2 +h4] + in[i + w4 -h2] + in[i + w4 +h2]) +
            kern[5 +4] * (in[i - w4 -h1]  + in[i - w4 +h1]  + in[i - w1 -h4]  + in[i - w1 +h4] + in[i + w1 -h4] + in[i + w1 +h4] + in[i + w4 -h1] + in[i + w4 +h1]) +
            kern[4]    * (in[i - w4 +h0]  + in[i      -h4]  + in[i      +h4]  + in[i + w4 +h0]) +
            kern[15+3] * (in[i - w3 -h3]  + in[i - w3 +h3]  + in[i + w3 -h3]  + in[i + w3 +h3]) +
            kern[10+3] * (in[i - w3 -h2]  + in[i - w3 +h2]  + in[i - w2 -h3]  + in[i - w2 +h3] + in[i + w2 -h3] + in[i + w2 +h3] + in[i + w3 -h2] + in[i + w3 +h2]) +
            kern[ 5+3] * (in[i - w3 -h1]  + in[i - w3 +h1]  + in[i - w1 -h3]  + in[i - w1 +h3] + in[i + w1 -h3] + in[i + w1 +h3] + in[i + w3 -h1] + in[i + w3 +h1]) +
            kern[   3] * (in[i - w3 +h0]  + in[i      -h3]  + in[i      +h3]  + in[i + w3 +h0]) +
            kern[10+2] * (in[i - w2 -h2]  + in[i - w2 +h2]  + in[i + w2 -h2]  + in[i + w2 +h2]) +
            kern[ 5+2] * (in[i - w2 -h1]  + in[i - w2 +h1]  + in[i - w1 -h2]  + in[i - w1 +h2] + in[i + w1 -h2] + in[i + w1 +h2] + in[i + w2 -h1] + in[i + w2 +h1]) +
            kern[   2] * (in[i - w2 +h0]  + in[i      -h2]  + in[i      +h2]  + in[i + w2 +h0]) +
            kern[ 5+1] * (in[i - w1 -h1]  + in[i - w1 +h1]  + in[i + w1 -h1]  + in[i + w1 +h1]) +
            kern[   1] * (in[i - w1 +h0]  + in[i      -h1]  + in[i      +h1]  + in[i + w1 +h0]) +
            kern[   0] * (in[i      +h0]);
      }
      else
      {
        for(int ir = -4; ir <= 4; ir++)
        {
          const int irow = row+ir;
          if(irow >= 0 && irow < height)
          {
            for(int ic = -4; ic <= 4; ic++)
            {
              const int icol = col+ic;
              if(icol >=0 && icol < width)
              {
                const float coeff = kern[5 * ABS(ir) + ABS(ic)];
                for(int c = 0; c < 2; c++)
                  val[c] += coeff * in[(size_t)2 * (irow * width + icol) + c];
              }
            }
          }
        }
      }

      for(int c = 0; c < 2; c++)
        out[i+c] = CLAMPF(val[c], min, max);
    }
  }
  #undef h0
  #undef h1
  #undef h2
  #undef h3
  #undef h4
}
DT_OMP_DECLARE_SIMD(aligned(in, out:64))
static void _fast_9x9_kernel_4(float *in,
                               float *out,
                               const int width,
                               const int height,
                               const float sigma,
                               const float min,
                               const float max)
{
  float kern[25];
  _calc_9x9_gauss_coeffs(kern, sigma);

  const int w1 = 4 * width;
  const int w2 = 8 * width;
  const int w3 = 12 * width;
  const int w4 = 16 * width;

  #define h0 c
  #define h1 4+c
  #define h2 8+c
  #define h3 12+c
  #define h4 16+c

  DT_OMP_FOR(collapse(2))
  for(int row = 0; row < height; row++)
  {
    for(int col = 0; col < width; col++)
    {
      const size_t i = (size_t)4 * (row * width + col);
      dt_aligned_pixel_t val = { 0.0f, 0.0f, 0.0f, 0.0f };

      if(col >= 4 && row >= 4 && col < width - 4 && row < height - 4)
      {
        for(int c = 0; c < 4; c++)
          val[c] =
            kern[10+4] * (in[i - w4 -h2]  + in[i - w4 +h2]  + in[i - w2 -h4]  + in[i - w2 +h4] + in[i + w2 -h4] + in[i + w2 +h4] + in[i + w4 -h2] + in[i + w4 +h2]) +
            kern[5 +4] * (in[i - w4 -h1]  + in[i - w4 +h1]  + in[i - w1 -h4]  + in[i - w1 +h4] + in[i + w1 -h4] + in[i + w1 +h4] + in[i + w4 -h1] + in[i + w4 +h1]) +
            kern[4]    * (in[i - w4 +h0]  + in[i      -h4]  + in[i      +h4]  + in[i + w4 +h0]) +
            kern[15+3] * (in[i - w3 -h3]  + in[i - w3 +h3]  + in[i + w3 -h3]  + in[i + w3 +h3]) +
            kern[10+3] * (in[i - w3 -h2]  + in[i - w3 +h2]  + in[i - w2 -h3]  + in[i - w2 +h3] + in[i + w2 -h3] + in[i + w2 +h3] + in[i + w3 -h2] + in[i + w3 +h2]) +
            kern[ 5+3] * (in[i - w3 -h1]  + in[i - w3 +h1]  + in[i - w1 -h3]  + in[i - w1 +h3] + in[i + w1 -h3] + in[i + w1 +h3] + in[i + w3 -h1] + in[i + w3 +h1]) +
            kern[   3] * (in[i - w3 +h0]  + in[i      -h3]  + in[i      +h3]  + in[i + w3 +h0]) +
            kern[10+2] * (in[i - w2 -h2]  + in[i - w2 +h2]  + in[i + w2 -h2]  + in[i + w2 +h2]) +
            kern[ 5+2] * (in[i - w2 -h1]  + in[i - w2 +h1]  + in[i - w1 -h2]  + in[i - w1 +h2] + in[i + w1 -h2] + in[i + w1 +h2] + in[i + w2 -h1] + in[i + w2 +h1]) +
            kern[   2] * (in[i - w2 +h0]  + in[i      -h2]  + in[i      +h2]  + in[i + w2 +h0]) +
            kern[ 5+1] * (in[i - w1 -h1]  + in[i - w1 +h1]  + in[i + w1 -h1]  + in[i + w1 +h1]) +
            kern[   1] * (in[i - w1 +h0]  + in[i      -h1]  + in[i      +h1]  + in[i + w1 +h0]) +
            kern[   0] * (in[i      +h0]);
      }
      else
      {
        for(int ir = -4; ir <= 4; ir++)
        {
          const int irow = row+ir;
          if(irow >= 0 && irow < height)
          {
            for(int ic = -4; ic <= 4; ic++)
            {
              const int icol = col+ic;
              if(icol >=0 && icol < width)
              {
                const float coeff = kern[5 * ABS(ir) + ABS(ic)];
                for(int c = 0; c < 4; c++)
                  val[c] += coeff * in[4*(irow * width + icol)+c];
              }
            }
          }
        }
      }

      for(int c = 0; c < 4; c++)
        out[i+c] = CLAMPF(val[c], min, max);
    }
  }
  #undef h0
  #undef h1
  #undef h2
  #undef h3
  #undef h4
}
void dt_gaussian_fast_blur(float *in,
                           float *out,
                           const int width,
                           const int height,
                           const float sigma,
                           const float min,
                           const float max,
                           const int ch)
{
  float *tmpout = out;
  const gboolean inplace = (in == out);

  const size_t bsize = (size_t)ch * width * height;
  if(inplace) tmpout = dt_alloc_align_float(bsize);

  if(ch == 1)       _fast_9x9_kernel_1(in, tmpout, width, height, sigma, min, max);
  else if(ch == 2)  _fast_9x9_kernel_2(in, tmpout, width, height, sigma, min, max);
  else if(ch == 4)  _fast_9x9_kernel_4(in, tmpout, width, height, sigma, min, max);

  if(inplace)
  {
    dt_iop_image_copy(out, tmpout, bsize);
    dt_free_align(tmpout);
  }
}
