/**
 * Each corner has two bezier controls, so the total is 3*nb_point
 */
static inline int _nb_wctrl_points(const int nb_point)
{
  return nb_point * 3;
}
