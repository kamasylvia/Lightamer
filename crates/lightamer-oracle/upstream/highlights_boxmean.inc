void dt_box_mean(float *const buf,
                 const size_t height,
                 const size_t width,
                 const uint32_t ch,
                 const size_t radius,
                 const uint32_t iterations)
{
  if(ch == 1)
  {
    _box_mean<1>(buf,height,width,radius,iterations);
  }
  else if(ch == 2) // used by fast_guided_filter.h
  {
    _box_mean<2>(buf,height,width,radius,iterations);
  }
  else if(ch == 4)
  {
    _box_mean<4>(buf,height,width,radius,iterations);
  }
  else if(ch == (2|BOXFILTER_KAHAN_SUM))
  {
    _box_mean<2,true>(buf,height,width,radius,iterations);
  }
  else if(ch == (4|BOXFILTER_KAHAN_SUM))
  {
    _box_mean<4,true>(buf,height,width,radius,iterations);
  }
  else
    dt_unreachable_codepath();
}
