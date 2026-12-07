static inline void dt_draw_curve_set_point(dt_draw_curve_t *c,
                                           const int num,
                                           const float x,
                                           const float y)
{
  if(num < 0 || num >= MAX_ANCHORS) return;
  c->c.m_anchors[num].x = x;
  c->c.m_anchors[num].y = y;
}
static inline void dt_draw_curve_add_point(dt_draw_curve_t *c,
                                          const float x,
                                          const float y)
{
  if(c->c.m_numAnchors >= MAX_ANCHORS) return;
  c->c.m_anchors[c->c.m_numAnchors].x = x;
  c->c.m_anchors[c->c.m_numAnchors].y = y;
  c->c.m_numAnchors++;
}
