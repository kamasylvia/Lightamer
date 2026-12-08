typedef struct dt_develop_blend_params_t
{
  /** what kind of masking to use: off, non-mask (uniformly),
   *  hand-drawn mask and/or conditional mask or raster mask */
  uint32_t mask_mode;
  /** blending color space type */
  int32_t blend_cst;
  /** blending mode */
  uint32_t blend_mode;
  /** parameter for the blending */
  float blend_parameter;
  /** mixing opacity */
  float opacity;
  /** how masks are combined */
  uint32_t mask_combine;
  /** id of mask in current pipeline */
  dt_mask_id_t mask_id;
  /** blendif mask */
  uint32_t blendif;
  /** feathering radius */
  float feathering_radius;
  /** feathering guide */
  uint32_t feathering_guide;
  /** blur radius */
  float blur_radius;
  /** mask contrast enhancement */
  float contrast;
  /** mask brightness adjustment */
  float brightness;
  /** details threshold */
  float details;
  /** feathering parameters version */
  uint32_t feather_version;
  /** nonzero: reset, presets, styles and paste leave the mask alone (see
   *  dt_develop_blend_keep_locked_mask). It took over a reserved field, which
   *  older versions do not keep zero, so every legacy conversion clears it */
  uint32_t mask_lock;
  /** the blend mask group of an IOP_FLAGS_NO_MASKS module (retouch, spots),
   *  whose mask_id holds the module's own shapes. NO_MASKID for every other
   *  module. Read and write it through dt_develop_blend_mask_group_id(). It
   *  took over a reserved field, so every legacy conversion clears it */
  dt_mask_id_t blend_mask_id;
  /** blendif parameters */
  float blendif_parameters[4 * DEVELOP_BLENDIF_SIZE];
  float blendif_boost_factors[DEVELOP_BLENDIF_SIZE];
  dt_dev_operation_t raster_mask_source;
  int raster_mask_instance;
  dt_mask_id_t raster_mask_id;
  gboolean raster_mask_invert;
} dt_develop_blend_params_t;
