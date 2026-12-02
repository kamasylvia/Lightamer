typedef struct dt_iop_colorin_data_t
{
  gboolean clear_input;
  gboolean output_rgb;
  const dt_iop_order_iccprofile_info_t *work_profile;
  dt_colormatrix_t rgb_matrix;
  dt_colormatrix_t rgb_lmatrix;
  cmsHPROFILE input;
  cmsHPROFILE nrgb;
  cmsHTRANSFORM *xform_cam_out;
  cmsHTRANSFORM *xform_cam_nrgb;
  cmsHTRANSFORM *xform_nrgb_out;
  float *clut; // xform_cam_out baked into a CLUT_LEVEL^3 LUT for the GPU, built on first use
  float lut[3][LUT_SAMPLES];
  dt_colormatrix_t cmatrix;
  dt_colormatrix_t nmatrix;
  dt_colormatrix_t lmatrix;
  float unbounded_coeffs[3][3]; // approximation for extrapolation of shaper curves
  gboolean blue_mapping;
  gboolean nonlinearlut;
  int hdr_transfer;
  dt_colorspaces_color_profile_type_t type;
  dt_colorspaces_color_profile_type_t type_work;
  char filename[DT_IOP_COLOR_ICC_LEN];
  char filename_work[DT_IOP_COLOR_ICC_LEN];
  float *hsm;
  int hue_div;
  int sat_div;
  int val_div;
  int hsm_encode;
} dt_iop_colorin_data_t;
