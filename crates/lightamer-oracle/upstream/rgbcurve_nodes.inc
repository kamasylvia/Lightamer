static inline int _rgbcurve_nodes(const int nodes)
{
  // stored counts index the fixed node arrays, and the last node at nodes - 1
  return CLAMP(nodes, 1, DT_IOP_RGBCURVE_MAXNODES);
}
