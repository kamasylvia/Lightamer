typedef struct dt_masks_point_parametric_t
{
  uint32_t blendif;                            // active channel flags (+ polarity)
  float blendif_parameters[4 * DEVELOP_BLENDIF_SIZE];
  float blendif_boost_factors[DEVELOP_BLENDIF_SIZE];
  uint32_t colorspace;                         // dt_develop_blend_colorspace_t the form was made in
  // the form edits one blendif channel, `channel`, an index into its
  // colorspace's channel table. Input and output ranges of the channel both
  // refine the mask, as in classic blendif; `in_out` only says which of the
  // two sliders the row shows
  uint32_t channel;                            // index into the colorspace's channel table
  uint32_t in_out;                             // GUI only: see dt_masks_param_*
  uint32_t disabled;                           // bit 0: input range off, bit 1: output range off
} dt_masks_point_parametric_t;
