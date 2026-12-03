/* --------------------------------------------------------------------------
  Sample interpolation function (see usage in iop/lens.c and mask distortions)
  using INTERPOLATION_BORDER_MODE = BORDER_MIRROR
  ---------------------------------------------------------------------------
*/

#define MAX_KERNEL_REQ ((2 * (MAX_HALF_FILTER_WIDTH) + 3) & (~3))

static inline ssize_t _mirror(ssize_t i, const ssize_t max)
{
  if(i < 0)
    i = -i;
  else if(i > max)
    i = max - (i - max);

  return i;
}
