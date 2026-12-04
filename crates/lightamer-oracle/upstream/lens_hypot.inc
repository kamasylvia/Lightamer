static inline float hypotf_refined(const float x, const float y)
{
  /*
  This would be the CPU equivalent fro OpenCL code.
  Tested on various systems and the code gives bit-identical results
  with libc hypotf() but is much slower ...

  const float ax = fabsf(x), ay = fabsf(y);
  const float a = fmaxf(ax, ay), b = fminf(ax, ay);
  if(a == 0.0f) return 0.0f;

  const float aa = a * a;
  const float bb = b * b;
  const float s = aa + bb;

  const float e = ((aa - s) + bb)
                + (fmaf(a, a, -aa) + fmaf(b, b, -bb));

  const float h = sqrtf(s);
  const float residual = fmaf(-h, h, s) + e;
  return fmaf(residual, 0.5f / h, h);
  */
  return hypotf(x, y);
}
