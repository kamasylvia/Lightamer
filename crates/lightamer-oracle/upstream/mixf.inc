static inline float mixf(const float x,
                         const float y,
                         const float a)
{
  if(a == 0.0f) return x;
  if(a == 1.0f) return y;
  return fmaf(y - x, a, x);
}
