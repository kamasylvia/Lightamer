typedef struct dt_dev_pixelpipe_linear_t
{
  gboolean valid; // FALSE if the transform is not known for the current params
  float offset;
  float scale;
  float compensation; // EV the module adds on its own on top of its exposure setting
} dt_dev_pixelpipe_linear_t;
