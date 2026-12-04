size_t dt_strlcpy_to_fixed(char *dest, const char *src, const size_t dest_size)
{
  memset(dest, 0, dest_size);
  return g_strlcpy(dest, src, dest_size);
}
