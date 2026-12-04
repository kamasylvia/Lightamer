static float _get_exposure_bias(const dt_iop_module_t *self)
{
  float bias = 0.0f;

  // just check that pointers exist and are initialized
  if(self->dev && self->dev->image_storage.exif_exposure_bias)
    bias = self->dev->image_storage.exif_exposure_bias;

  // sanity checks, don't trust exif tags too much
  if(bias != DT_EXIF_TAG_UNINITIALIZED)
    return CLAMP(bias, -5.0f, 5.0f);
  else
    return 0.0f;
}

static float _get_highlight_bias(const dt_iop_module_t *self)
{
  float bias = 0.0f;

  // exif_highlight_preservation holds the exposure (EV) that the camera withheld
  // in an HDR / dynamic-range / HLG tone mode; so we compensate for it in exposure.
  // Per-camera detection happens in _check_highlight_preservation() in common/exif.cc.

  if(self->dev && self->dev->image_storage.exif_highlight_preservation > 0.0f)
    bias = self->dev->image_storage.exif_highlight_preservation;

  // sanity checks, don't trust exif tags too much
  if(bias != DT_EXIF_TAG_UNINITIALIZED)
    return CLAMP(bias, -1.0f, 4.0f);
  else
    return 0.0f;
}

// The correction, in EV, that the module adds on top of the user's exposure parameter to
// account for the two biases recorded in EXIF.
// Both directions of the conversion (see below) go through this, so they
// cannot drift apart.
static inline float _exposure_compensation_ev(const dt_iop_module_t *const self,
                                              const dt_iop_exposure_params_t *const p)
{
  float compensation = 0.0f;

  // compensate the correction the user dialed into the camera
  if(p->compensate_exposure_bias)
    compensation -= _get_exposure_bias(self);

  // undo the underexposure the camera applied automatically
  if(p->compensate_hilite_pres)
    compensation += _get_highlight_bias(self);

  return compensation;
}

// The total exposure adjustment the pipe applies in manual mode: the slider plus the
// exposure compensation. commit_params() and the proxy accessor both go through this,
// so the value other modules read cannot drift away from the one that is processed.
static inline float _total_adjustment_ev(const dt_iop_module_t *const self,
                                         const dt_iop_exposure_params_t *const p)
{
  return p->exposure + _exposure_compensation_ev(self, p);
}
