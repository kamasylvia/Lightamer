static inline int _tonecurve_nodes(const int nodes)
{
  // stored counts index the fixed node arrays, and the last node at nodes - 1
  return CLAMP(nodes, 1, DT_IOP_TONECURVE_MAXNODES);
}
