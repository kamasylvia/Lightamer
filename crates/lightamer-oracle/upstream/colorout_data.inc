typedef struct dt_iop_colorout_data_t
{
  dt_colorspaces_color_profile_type_t type;
  dt_colorspaces_color_mode_t mode;
  int hdr_transfer;
  float lut[3][LUT_SAMPLES];
  dt_colormatrix_t cmatrix;
  cmsHTRANSFORM *xform;
  float *clut;       // xform baked into a CLUT_LEVEL^3 LUT for the GPU, built on first use
  float unbounded_coeffs[3][3]; // for extrapolation of shaper curves
  // a soft proof renders as an export to the proof profile and clips where
  // an integer export clips (clip). the gamut check marks the colors that
  // clip changes: from their linear values, within gamut_tolerance of
  // their magnitude and gamut_black, on the matrix path and for PQ and HLG,
  // where gamut_scale takes the linear value at which each channel's
  // encoding reaches 1 to 1; elsewhere by littlecms' gamut check
  // (gamut_xform)
  gboolean clip;
  float gamut_scale[4];
  float gamut_tolerance;
  float gamut_black;
  // what the gamut check paints: device cyan of the window, rendered as
  // the pixels are (see _gamut_mark())
  float gamut_mark[4];
  cmsContext gamut_context;
  cmsHTRANSFORM gamut_xform;
  // an ink proof, which no frame holds: Lab to the proof's values
  // (proof_xform), which xform takes on to the window's output
  int proof_channels;
  cmsHTRANSFORM proof_xform;
} dt_iop_colorout_data_t;
