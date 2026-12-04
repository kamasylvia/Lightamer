static inline int _align_up(const int n, const int a)
{
  return n + a - (n % a);
}
static inline int _align_down(const int n, const int a)
{
  return n - (n % a);
}
static inline int _align_close(const int n, const int a)
{
  const int off = n % a;
  const int shift = (off > a/2) ? a - off : -off;
  return n + shift;
}
