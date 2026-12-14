# upstream/ MANIFEST — verbatim fragment provenance

Each file below is byte-for-byte lines from the pinned source, extracted by
`../tools/extract.sh` (`<module> [--check]`). Ranges are 1-based inclusive
source lines; concatenated ranges join at line boundaries.

Darktable pin: every `dt` fragment at `932be3daa` (UP3-2 re-pinned the
whole manifest; `--pincheck` admits exactly the five `flip` fragments that
wait on UP3-3). rawspeed rev: `0247e2382cabbb3bb3f74b482e208e027a6c41b8`
(workspace `external/rawspeed` submodule).

## rawprepare

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `rawprepare_types.inc` | `src/iop/rawprepare.c` | `79f724de` | 40-55 (flat-field enum + params struct), 57-64 (gui-data struct, type only: `commit_params` names it), 66-87 (commit data struct) |
| `rawprepare_crop.inc` | `src/iop/rawprepare.c` | `79f724de` | 200-206 (`_compute_proper_crop`) |
| `rawprepare_roi.inc` | `src/iop/rawprepare.c` | `79f724de` | 258-291 (`modify_roi_out`/`modify_roi_in`) |
| `rawprepare_cfa.inc` | `src/iop/rawprepare.c` | `79f724de` | 306-325 (`_adjust_xtrans_filters`, `_BL`) |
| `rawprepare_process.inc` | `src/iop/rawprepare.c` | `79f724de` | 327-492 (`process`, CPU path) |
| `rawprepare_normalized.inc` | `src/iop/rawprepare.c` | `79f724de` | 650-661 (`_image_is_normalized`) |
| `rawprepare_rawcrops.inc` | `src/iop/rawprepare.c` | `79f724de` | 663-703 (`_image_set_rawcrops`) |
| `rawprepare_gainmaps.inc` | `src/iop/rawprepare.c` | `79f724de` | 705-795 (`_gain_map_covers_image`, `_check_gain_maps`) |
| `rawprepare_commit.inc` | `src/iop/rawprepare.c` | `79f724de` | 797-907 (`commit_params`) |
| `rawprepare_pipe.inc` | `src/iop/rawprepare.c` | `79f724de` | 909-918 (`init_pipe`/`cleanup_pipe`) |
| `rawprepare_defaults.inc` | `src/iop/rawprepare.c` | `79f724de` | 920-944 (`reload_defaults`) |
| `image_predicates.inc` | `src/common/image.c` | `c5f19866` | 178-181 (`dt_image_is_raw`), 188-192 (`dt_image_is_mono_sraw`), 267-270 (`dt_image_is_rawprepare_supported`) |
| `rawspeed_crop.inc` | `src/imageio/imageio_rawspeed.cc` | `178eb830` | 144-152 (`dt_rawspeed_crop_dcraw_filters`) |
| `dng_gainmap_struct.inc` | `src/common/dng_opcode.h` | `48019419` | 27-45 (`dt_dng_gain_map_t`, complete type for `_check_gain_maps`) |
| `shift_dcraw.inc` | `src/librawspeed/metadata/ColorFilterArray.cpp` | `f349c81a` | 143-170 (`ColorFilterArray::shiftDcrawFilter`) |

Deliberately not extracted: GUI functions and state (`gui_data`,
`gui_init`/`gui_update`/…), the OpenCL path (`process_cl`,
`init_global`/`cleanup_global`), `legacy_params` (v1 migration; this pipe
starts at v2 semantics), `distort_transform`/`distort_backtransform` (no
Rust counterpart in this wave), `output_format` (its `dsc.rawprepare`
write has no reader in the RAW head), `init_presets`/`description`/`name`/
`operation_tags`/`flags`/`default_group`/`default_colorspace` (metadata,
not pixels).

## hotpixels

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `hotpixels_types.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 36-42 (params struct), 44-51 (gui-data struct, type only: `process` names it), 53-62 (commit data struct) |
| `hotpixels_bayer.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 111-164 (`_process_bayer`) |
| `hotpixels_mono.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 167-222 (`_process_monochrome`) |
| `hotpixels_xtrans.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 225-331 (`_process_xtrans`) |
| `hotpixels_process.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 333-364 (`process`) |
| `hotpixels_defaults.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 464-472 (`reload_defaults`) |
| `hotpixels_commit.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 474-491 (`commit_params`) |
| `hotpixels_pipe.inc` | `src/iop/hotpixels.c` | `1e0a9a97` | 493-502 (`init_pipe`/`cleanup_pipe`) |
| `hotpixels_fcn.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 203-215 (`FCNxtrans`) |

## Shared pipe infrastructure (first used by hotpixels)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `piece_cfa.inc` | `src/develop/pixelpipe_hb.c` | `3a60dc62` | 1682-1697 (`dt_dev_prepare_piece_cfa`) |
| `pipe_predicates.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 369-380 (`dt_pipe_is_full/thumb/export`) |
| `pipe_type_enum.inc` | `src/develop/pixelpipe.h` | `104e1776` | 41-60 (`dt_dev_pixelpipe_type_t`) |

Deliberately not extracted for hotpixels: GUI functions (`gui_init`/
`gui_update`/`draw`), the OpenCL path (`process_cl`, `init_global`/
`cleanup_global`, the global-data struct), `name`/`description`/
`default_group`/`flags`/`default_colorspace` (metadata, not pixels; the
chain's colorspace gate covers what `dt_dev_prepare_piece_cfa` needs).

## temperature

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `temperature_defs.inc` | `src/iop/temperature.c` | `c5df57e4` | 47-62 (temp/tint limits, preset tags; `D65_LATE` removed) |
| `temperature_types.inc` | `src/iop/temperature.c` | `c5df57e4` | 66-74 (params struct, now with `late_correction`), 76-98 (gui-data struct, type only: conversions name it), 100-103 (commit data struct, `preset` dropped) |
| `temperature_array.inc` | `src/iop/temperature.c` | `c5df57e4` | 215-229 (params/array helpers) |
| `temperature_ignore.inc` | `src/iop/temperature.c` | `c5df57e4` | 231-266 (`_ignore_missing_wb`) |
| `temperature_spectrum.inc` | `src/iop/temperature.c` | `c5df57e4` | 311-433 (`spd` typedef, blackbody/daylight spectra, temp-to-XYZ) |
| `temperature_convert.inc` | `src/iop/temperature.c` | `c5df57e4` | 436-532 (XYZ-temp search, xyz/temp/mul conversions) |
| `temperature_process.inc` | `src/iop/temperature.c` | `c5df57e4` | 534-728 (`scaled_copy_4wide`, `_update_pipe_dsc`, `_own_coeffs`, `_params_mode`, `_wb_from_params`, `process`) |
| `temperature_commit.inc` | `src/iop/temperature.c` | `c5df57e4` | 776-817 (`commit_params`) |
| `temperature_pipe.inc` | `src/iop/temperature.c` | `c5df57e4` | 819-832 (`init_pipe`/`cleanup_pipe`) |
| `temperature_coeffs.inc` | `src/iop/temperature.c` | `c5df57e4` | 1484-1613 (bogus daylight, matrix prep, `_find_coeffs`) |
| `temperature_fcn.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 162-165 (`FC`), 203-215 (`FCNxtrans`) |
| `temperature_simd.inc` | `src/common/dttypes.h` | `c1d907c4` | 57 (`DT_ALIGNED_PIXEL`), 67 (SIMD lanes), 89-109 (channel loops) |
| `temperature_colormatrix.inc` | `src/common/dttypes.h` | `c1d907c4` | 226-254 (colormatrix validity) |
| `temperature_isnormal.inc` | `src/common/math.h` | `93c0356d` | 128-131 (`dt_isnormal`) |
| `temperature_feqf.inc` | `src/common/math.h` | `93c0356d` | 141-146 (`feqf`, for `_params_mode` via `dt_dev_equal_chroma`) |
| `temperature_d65.inc` | `src/common/colorspaces.h` | `fe8c98fa` | 43-46 (`D50xyY`, `D65xyY`; colorin needs both) |
| `temperature_matrices.inc` | `src/common/colorspaces.c` | `de989996` | 2637-2782 (pseudoinverse, conversion matrices) |
| `temperature_matrix_pred.inc` | `src/common/image.c` | `c5f19866` | 261-265 (`dt_image_is_matrix_correction_supported`) |
| `temperature_preview_pred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 389-392 (`dt_pipe_is_preview`; kept for the pin record, no caller left in this TU since `commit_params` dropped its preview leg) |
| `temperature_equal_chroma.inc` | `src/develop/develop.c` | `c25934e8` | 4494-4500 (`dt_dev_equal_chroma`, for `_params_mode`) |
| `temperature_wb_neutral.inc` | `src/develop/develop.c` | `c25934e8` | 4543-4552 (`dt_dev_wb_set_neutral`, pipe/chroma init) |
| `temperature_wb_struct.inc` | `src/develop/format.h` | `71bd682b` | 32-39 (`dt_dev_wb_t`) |
| `temperature_cie_tables.inc` | `src/external/cie_colorimetric_tables.c` | `051340d0` | 1-230 (full data tables) |

Deliberately not extracted for temperature: GUI functions and state,
`reload_defaults` (needs GUI/dev/history; callers pass explicit params and
the glue default-fill is empty), `process_cl`/`init_global`, `legacy_params`
(v4-to-v5 migration; darktable history compatibility is not required),
`name`/`description`/`default_group`/`flags`/`default_colorspace`
(metadata, not pixels), the `wb_presets` table (GUI menu data; the count
stub reads 0). The white-balance helpers live with highlights below
(only it and colorin read them).
`src/common/colorspaces_inline_conversions.h` contributes no referenced
symbol to the extracted functions (verified by grep: the spectrum legs use
only `D65xyY`, taken above), so it stays out as a whole rather than dragging
its SSE header chain in.

## highlights

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `highlights_magics.inc` | `src/iop/highlights.c` | `3cd89703` | 56 (per-mode clip scale) |
| `highlights_types.inc` | `src/iop/highlights.c` | `3cd89703` | 58-103 (mode/scales/recovery/mask enums), 105-117 (params struct, v5: blend weights gone), 119-139 (gui-data struct, type only: `process` names it; data typedef) |
| `highlights_roi.inc` | `src/iop/highlights.c` | `3cd89703` | 371-417 (`modify_roi_out`/`modify_roi_in`) |
| `highlights_clip.inc` | `src/iop/highlights.c` | `3cd89703` | 751-802 (`process_clip`) |
| `highlights_process.inc` | `src/iop/highlights.c` | `3cd89703` | 859-1049 (`process`) |
| `highlights_commit.inc` | `src/iop/highlights.c` | `3cd89703` | 1051-1099 (`commit_params`) |
| `highlights_pipe.inc` | `src/iop/highlights.c` | `3cd89703` | 1182-1191 (`init_pipe`/`cleanup_pipe`) |
| `highlights_lch.inc` | `src/iop/hlreconstruct/lch.c` | `c4853478` | 1-270 (whole file: both LCH legs; bytes identical at both pins) |
| `highlights_opposed.inc` | `src/iop/hlreconstruct/opposed.c` | `3593facc` | 1-822 (whole file: opposed reconstruction; the OpenCL legs compile out, the linear leg never runs mosaic) |
| `highlights_inpaint.inc` | `src/iop/hlreconstruct/inpaint.c` | `a3ec401b` | 1-287 (whole file: both inpaint legs, run since B3-2d; bytes identical at both pins) |
| `highlights_refavg.inc` | `src/iop/hlreconstruct/segbased.c` | `907a527d` | 196-232 (`_calc_refavg`, opposed's only segment-file dependency) |
| `highlights_fcn.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 162-180 (`FC`, channel defines, processed max/min), 203-215 (`FCNxtrans`), 218-225 (`fcol`) |
| `highlights_simd.inc` | `src/common/dttypes.h` | `c1d907c4` | 43-51 (cacheline sizes), 56-57 (align defines), 65-67 (SIMD lanes), 89-109 (channel loops), 261-269 (`max3f`/`min3f`) |
| `highlights_alloc.inc` | `src/common/darktable.h` | `b77cc71b` | 621-686 (aligned alloc family, free macro) |
| `highlights_hash.inc` | `src/common/darktable.h` | `b77cc71b` | 846-847, 849-859 (`dt_hash`; the `dt_hash_t` typedef at 832 lives in the shim, which the stubs share) |
| `highlights_copy.inc` | `src/common/imagebuf.c` | `0791c030` | 143-242 (`dt_iop_image_copy`, `dt_iop_copy_image_roi`) |
| `highlights_fast_pred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 365-368 (`dt_pipe_is_fast`) |
| `highlights_ds.inc` | `src/iop/highlights.c` | `3cd89703` | 46-48 (`DS_FACTOR`, `MAX_NUM_SCALES`) |
| `highlights_laplacian.inc` | `src/iop/hlreconstruct/laplacian.c` | `0b104a59` | 1-691 (CPU path: interpolate/mask, remosaic, guided laplacians, heat diffusion, wavelet driver, `process_laplacian_bayer`; the OpenCL tail compiles out) |
| `highlights_bspline.inc` | `src/common/bspline.h` | `23edcc2f` | 28-52 (B-spline defines, `equivalent_sigma_at_step`), 69-139 (separable blur passes), 178-220 (`decompose_2D_Bspline`) |
| `highlights_dwt.inc` | `src/common/dwt.h` | `67704f36` | 78-98 (`dwt_interleave_rows`) |
| `highlights_bilinear.inc` | `src/common/fast_guided_filter.h` | `dfc7a0a8` | 91-150 (`interpolate_bilinear`) |
| `highlights_noise.inc` | `src/develop/noise_generator.h` | `b3451f1a` | 22-27 (noise enum), 30-66 (`splitmix32`, `rol32`, `xoshiro128plus`), 135-267 (SIMD noise legs, `dt_noise_generator_simd`) |
| `highlights_boxfilters.inc` | `src/common/box_filters.h` | `8df4d116` | 1-57 (whole header: declarations only) |
| `highlights_boxmean_tpl.inc` | `src/common/box_filters.cc` | `eb0864d9` | 19-20 (system includes), 28-38 (`MAX_VECT`), 43-127 (moving-sum primitives), 179-382 (horizontal/vertical blur, `_box_mean`) |
| `highlights_boxmean.inc` | `src/common/box_filters.cc` | `eb0864d9` | 598-627 (`dt_box_mean` dispatcher) |
| `highlights_imgbuf.inc` | `src/common/imagebuf.c` | `0791c030` | 28-140 (`dt_iop_alloc_image_buffers`) |
| `highlights_thread.inc` | `src/common/darktable.h` | `b77cc71b` | 819-826, 837-844 (thread count/number), 868-877, 887-891 (per-thread alloc), 907-908 (`dt_get_perthread`) |
| `highlights_math.inc` | `src/common/math.h` | `93c0356d` | 350-358 (`sqf`, `fcube`) |
| `highlights_segmentation.inc` | `src/iop/hlreconstruct/segmentation.c` | `770a736d` | 1-665 (whole file: morphological closing, scanline floodfill, segment table) |
| `highlights_segcand.inc` | `src/iop/hlreconstruct/segbased.c` | `907a527d` | 62-194 (rebuild overview, plane defines, std-dev/weight/candidate search; `_calc_refavg` at 196-232 stays in `highlights_refavg.inc` to avoid a duplicate definition) |
| `highlights_segbased.inc` | `src/iop/hlreconstruct/segbased.c` | `907a527d` | 234-776 (gradients, rings, Poisson tail, border extend, `_process_segmentation`) |
| `highlights_distance_h.inc` | `src/common/distance_transform.h` | `bda4b16a` | 1-38 (whole header: mode enum, `DT_DISTANCE_TRANSFORM_MAX`, declaration) |
| `highlights_distance.inc` | `src/common/distance_transform.c` | `07eed9e1` | 59-155 (1-D pass, `dt_image_distance_transform`; the repo-relative includes stay out) |
| `highlights_gauss.inc` | `src/common/gaussian.c` | `04a6e8ab` | 90-125 (9x9 coefficients), 550-622, 625-704, 706-785 (1/2/4-wide kernels; the dispatcher names all three), 787-811 (`dt_gaussian_fast_blur`) |
| `highlights_poisson.inc` | `src/develop/noise_generator.h` | `b3451f1a` | 95-108 (scalar `poisson_noise`) |
| `highlights_segmath.inc` | `src/common/math.h` | `93c0356d` | 94 (`CLAMPF`), 141-146 (`feqf`), 149-152 (`sqrf`), 443-449 (fast hypot, single `sqrtf` leg), 451-464 (`scharr_gradient`) |
| `mixf.inc` | `src/common/math.h` | `93c0356d` | 154-161 (`mixf`; the highlights and colorin TUs define it once each) |
| `sum3f.inc` | `src/common/math.h` | `93c0356d` | 31-42 (`DT_ONE_THIRD`, `sum3f`, `mean3f`) |
| `highlights_fill.inc` | `src/common/imagebuf.c` | `0791c030` | 273-313 (`dt_iop_image_fill`) |
| `highlights_wb_correction.inc` | `src/develop/format.h` | `71bd682b` | 41-55 (`dt_dev_wb_get_rgb_correction`) |
| `highlights_wb_late.inc` | `src/develop/format.h` | `71bd682b` | 98-108 (`dt_dev_wb_late_correction`) |

Deliberately not extracted for highlights: GUI functions and state,
`reload_defaults` (needs GUI/dev/history; callers pass explicit params and
the glue default-fill is empty), `process_cl`/`init_global`/`cleanup_global`,
`legacy_params`, `distort_mask`, `tiling_callback` (the oracle never tiles),
`name`/`description`/`default_group`/`flags`/`default_colorspace` (metadata,
not pixels), `_provide_raster_mask` and `process_visualize` (mask/GUI legs;
TU-local aborting stubs stand in, unreachable by construction). The opposed
cache left with its file-static globals (the GUI struct holds it now, NULL
here, so every run recomputes with no reset hook); the linear-RAW opposed
leg compiles from the whole-file include but never runs mosaic.
Wave B3-2e runs the segmentation mode verbatim (the old stub is gone).
Wave B3-2c takes the three headers B3-2b left out, by need: `bspline.h`
(decompose path only — `num_steps_to_reach_equivalent_sigma` and
`blur_2D_Bspline` stay out), `box_filters.h` (whole declarations-only
header) with the `box_filters.cc` mean path compiled as C++ like upstream,
and `fast_guided_filter.h` (`interpolate_bilinear` only). The C++ fragment
needs no SSE/C++-only headers beyond the standard library: the feared
header chain never materializes. The guided filter legs stay out (the
laplacian CPU path never calls them — verified by grep). Wave B3-2e takes
`distance_transform.h/.c` (whole header, code minus repo-relative includes)
plus the gaussian 9x9 path, the scalar poisson leg, and the small `math.h`
pieces the segmentation driver names.

## demosaic

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `demosaic_types.inc` | `src/iop/demosaic.c` | `26ac1aba` | 53-54 (method masks), 56-78 (method enum), 117-123 (green-eq enum), 125-133 (smoothing enum), 135-142 (LMMSE enum), 144-174 (params struct), 176-201 (gui-data struct, type only: `process` names it), 285-301 (commit data struct) |
| `demosaic_methodstr.inc` | `src/iop/demosaic.c` | `26ac1aba` | 80-115 (`_method_str`; its own fragment so the glue build stays warning-clean) |
| `demosaic_fullscale.inc` | `src/iop/demosaic.c` | `26ac1aba` | 303-326 (`_get_thumb_quality`, `_demosaic_full`) |
| `demosaic_roi.inc` | `src/iop/demosaic.c` | `26ac1aba` | 606-628 (`modify_roi_out`/`modify_roi_in`) |
| `demosaic_tiling.inc` | `src/iop/demosaic.c` | `26ac1aba` | 630-756 (`_tiling_requirements`) |
| `demosaic_gainmap.inc` | `src/iop/demosaic.c` | `26ac1aba` | 762-787 (`_gain_map`, `_apply_gain_map`; the lookup stays NULL) |
| `demosaic_process.inc` | `src/iop/demosaic.c` | `26ac1aba` | 810-1132 (`process`, CPU path) |
| `demosaic_commit.inc` | `src/iop/demosaic.c` | `26ac1aba` | 1723-1816 (`commit_params`) |
| `demosaic_pipe.inc` | `src/iop/demosaic.c` | `26ac1aba` | 1818-1827 (`init_pipe`/`cleanup_pipe`) |
| `demosaic_defaults.inc` | `src/iop/demosaic.c` | `26ac1aba` | 1829-1860 (`reload_defaults`) |
| `demosaic_basics.inc` | `src/iop/demosaicing/basics.c` | `7154e8a9` | 19-24 (`SWAP`), 26-147 (`pre_median_b`, `pre_median`, `color_smoothing`), 149-234 (green equilibration, local + full average) |
| `demosaic_passthrough.inc` | `src/iop/demosaicing/passthrough.c` | `b2ac3e83` | 20-59 (`passthrough_monochrome`, `passthrough_color`) |
| `demosaic_ppg.inc` | `src/iop/demosaicing/ppg.c` | `466be376` | 20-225 (`demosaic_ppg`, the RCD pre-pass) |
| `demosaic_rcd.inc` | `src/iop/demosaicing/rcd.c` | `fea2566a` | 47-396 (RCD tiles, border defines, `_safe_in`, `demosaic_box3`, `_cardinal_eps`, `rcd_demosaic`; the fast-math pragmas are gone upstream) |
| `demosaic_variance.inc` | `src/iop/demosaicing/capture.c` | `57b4d74a` | 44-72 (`_get_variance_threshold`, the defaults helper `reload_defaults` needs; the sharpen legs stay out) |
| `demosaic_monopred.inc` | `src/common/image.c` | `c5f19866` | 183-186 (`dt_image_is_monochrome`) |
| `demosaic_fcn.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 162-180 (`FC`, color tags, processed min/max getters), 203-226 (`FCNxtrans`, `fcol`) |
| `demosaic_math.inc` | `src/common/math.h` | `93c0356d` | 141-146 (`feqf`), 148-152 (`sqrf`), 154-161 (`mixf`) |
| `demosaic_rcddefs.inc` | `src/common/darktable.h` | `b77cc71b` | 301-303 (`DT_RCD_TILESIZE`) |
| `demosaic_alloc.inc` | `src/common/darktable.h` | `b77cc71b` | 652-656 (`dt_alloc_align_float`), 662-667 (`dt_calloc_align_float`) |
| `demosaic_imagealloc.inc` | `src/common/imagebuf.h` | `85c95405` | 26-32 (`dt_iop_image_alloc`) |
| `demosaic_simd.inc` | `src/common/dttypes.h` | `c1d907c4` | 43-51 (cacheline width), 57 (aligned-pixel attribute), 65-67 (SIMD channel count), 89-109 (`for_each_channel`), 261-270 (`max3f`/`min3f`) |
| `demosaic_pipepred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 409-412 (`dt_pipe_no_mask_display`) |

Deliberately not extracted for demosaic: GUI functions and state, the
OpenCL path (`process_cl`, `init_global`/`cleanup_global`, the global-data
struct), `legacy_params`, `distort_mask`, `name`/`description`/
`default_group`/`flags`/`default_colorspace` (metadata, not pixels), the
untranscribed demosaicers (`vng.c`, `xtrans.c`, `lmmse.c`, `amaze.cc`,
the PPG/dual/capture drivers beyond the RCD pre-pass — TU-local aborting
stubs stand in, unreachable by construction), and the approximated-zoom
legs (the oracle always runs full scale).

## colorin

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `colorin_types.inc` | `src/iop/colorin.c` | `0f25a99d` | 63-69 (ICC name length, LUT sizes), 75-82 (normalize enum), 84-95 (v8 params struct) |
| `colorin_data.inc` | `src/iop/colorin.c` | `0f25a99d` | 112-142 (commit data struct) |
| `colorin_desc.inc` | `src/iop/colorin.c` | `0f25a99d` | 160-217 (`default_group`, `flags`, colorspace callbacks, `_resolve_work_profile`) |
| `colorin_hsm.inc` | `src/iop/colorin.c` | `0f25a99d` | 220-325 (`_lookup_hsm`, sRGB helpers, `_process_dng_look`) |
| `colorin_commit_hsm.inc` | `src/iop/colorin.c` | `0f25a99d` | 327-367 (`_commit_hsm`) |
| `colorin_tonecurve.inc` | `src/iop/colorin.c` | `0f25a99d` | 796-843 (`lerp_lut`, `_lerp_lut`, `_apply_tone_curves`; LUT interpolation through `mixf`) |
| `colorin_process.inc` | `src/iop/colorin.c` | `0f25a99d` | 1064-2043 (`_apply_blue_mapping`, cmatrix fast/bm/proper legs, lcms2 proper/bm, `_process_rgb_matrix`, `process`, `commit_params`) |
| `colorin_pipe.inc` | `src/iop/colorin.c` | `0f25a99d` | 2045-2088 (`init_pipe`/`cleanup_pipe`) |
| `colorspaces_const.inc` | `src/common/colorspaces.c` | `de989996` | 48-97 (D65 XYZ, primaries, prequantized Rec709) |
| `colorspaces_matrix.inc` | `src/common/colorspaces.c` | `de989996` | 99-251 (`_colorspaces_get_matrix_from_profile` + direction wrappers) |
| `colorspaces_create.inc` | `src/common/colorspaces.c` | `de989996` | 252-333 (Lab profile, prequantized primaries, `_create_lcms_profile`) |
| `colorspaces_hdr.inc` | `src/common/colorspaces.c` | `de989996` | 334-383 (PQ/HLG transfer functions) |
| `colorspaces_stdprofiles.inc` | `src/common/colorspaces.c` | `de989996` | 384-482 (transfer builder, sRGB/BRG/Rec709/AdobeRGB profiles) |
| `colorspaces_dtprofiles.inc` | `src/common/colorspaces.c` | `de989996` | 483-634 (alternate/vendor/darktable measured-matrix profiles; tables empty here) |
| `colorspaces_xyzlin.inc` | `src/common/colorspaces.c` | `de989996` | 635-784 (XYZ + linear/HDR/ProPhoto/Infrared profiles) |
| `colorspaces_xyzmatrix.inc` | `src/common/colorspaces.c` | `de989996` | 947-998 (`create_xyzmatrix`/`xyzimatrix_profile`) |
| `colorspaces_profiles_io.inc` | `src/common/colorspaces.c` | `de989996` | 999-1101 (gray-to-RGB, profile from memory, cleanup, linearize, temporary copy) |
| `colorspaces_equal.inc` | `src/common/colorspaces.c` | `de989996` | 2454-2488 (base-name/profile equality) |
| `colorspaces_registry.inc` | `src/common/colorspaces.c` | `de989996` | 2603-2635 (`_get_profile`, `dt_colorspaces_get_profile`) |
| `colorspaces_primaries.inc` | `src/common/colorspaces.c` | `de989996` | 2852-2927 (XYZ-to-xy, primaries/whitepoint read, transposed primaries matrix) |
| `colorspaces_apply.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 26-111 (transposed/row matrix apply, XYZ<->Lab) |
| `colorspaces_prophoto.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 344-375 (ProPhoto conversions) |
| `colorspaces_labprofile.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 488-515 (Lab<->ProPhoto, RGB->Lab) |
| `colorspaces_hsv.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 518-660 (hue helpers, RGB<->HSV) |
| `colorspaces_xy.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 150-174 (D65/D50 XYZ-to-xyY) |
| `iopprofile_statics.inc` | `src/common/iop_profile.c` | `d869afe1` | 38-53 (nonmatrix marker, LUT clear; upstream dropped the optimize pragma) |
| `iopprofile_unbounded.inc` | `src/common/iop_profile.c` | `d869afe1` | 311-344 (`_init_unbounded_coeffs`) |
| `iopprofile_init.inc` | `src/common/iop_profile.c` | `d869afe1` | 432-578 (profile-info init/cleanup/generate) |
| `iopprofile_list.inc` | `src/common/iop_profile.c` | `d869afe1` | 579-683 (list lookup, new/free/add) |
| `iopprofile_workpipe.inc` | `src/common/iop_profile.c` | `d869afe1` | 728-754 (`dt_ioppr_set_pipe_work_profile_info`) |
| `iopprofile_inline.inc` | `src/common/iop_profile.h` | `8e4824d8` | 334-412 (extrapolate/eval, TRC apply, decode/encode RGB; `extrapolate_lut` through `mixf`) |
| `padded_matrix.inc` | `src/common/dttypes.h` | `c1d907c4` | 113-224 (transpose, pack/repack, matrix product, matrix transpose) |
| `vector_ops.inc` | `src/common/math.h` | `93c0356d` | 516-538 (vector min/max), 734-794 (mul/div/clip helpers) |
| `mat3inverse.inc` | `src/common/matrices.c` | `ce0f0450` | 22-51 (`mat3SSEinv`), 80-88 (`mat3inv` float wrapper) |
| `estimate_exp.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 100-145 (`dt_iop_estimate_exp`, `dt_iop_eval_exp`) |
| `processed_max.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 162-180 (channel defines, processed max/min) |
| `wb_correction.inc` | `src/develop/format.h` | `71bd682b` | 41-56 (`dt_dev_wb_get_rgb_correction`) |
| `wb_late.inc` | `src/develop/format.h` | `71bd682b` | 98-108 (`dt_dev_wb_late_correction`) |
| `pipe_final_pred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 389-408 (preview/image-final predicates) |
| `copy_pixel.inc` | `src/common/darktable.h` | `b77cc71b` | 923-927 (`copy_pixel`) |
| `strlcpy_fixed.inc` | `src/common/utility.c` | `68829bce` | 365-376 (`dt_strlcpy_fixed_to_fixed`) |

## colorout

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `colorout_defs.inc` | `src/iop/colorout.c` | `043546be` | 44-45 (`DT_IOP_COLOR_ICC_LEN`, `LUT_SAMPLES`) |
| `colorout_data.inc` | `src/iop/colorout.c` | `043546be` | 51-81 (commit data struct) |
| `colorout_types.inc` | `src/iop/colorout.c` | `043546be` | 89-94 (v5 params struct) |
| `colorout_desc.inc` | `src/iop/colorout.c` | `043546be` | 119-159 (`default_group`, `flags`, the three colorspace callbacks) |
| `colorout_lerp.inc` | `src/iop/colorout.c` | `043546be` | 307-331 (`_lerp_u_lut`, `_lerp_lut`) |
| `colorout_process.inc` | `src/iop/colorout.c` | `043546be` | 457-595 (tone-curve fast path, cmatrix linear/tonecurve/dispatch, `_transform_lcms`) |
| `colorout_tooutput.inc` | `src/iop/colorout.c` | `043546be` | 598-768 (gamut/proof helpers, `_encode`, `_to_output`) |
| `colorout_build.inc` | `src/iop/colorout.c` | `043546be` | 807-927 (`_matrix_like_lcms`, `_matrix_path`, `_encoding_scale`, `_delete_transforms`, `_create_transforms`) |
| `colorout_unbounded.inc` | `src/iop/colorout.c` | `043546be` | 1306-1320 (the unbounded-fit loop, included inside the glue commit) |

Deliberately not extracted: GUI, OpenCL (`process_cl`, `_bake_clut`), the
export-request/publication blocks (`_request_output`, `_publish_output`),
`process` (the TU's glue wrapper calls the verbatim `_to_output` normal
arm), `legacy_params`, and the `name`/`description` metadata.

## gamma

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `gamma_types.inc` | `src/iop/gamma.c` | `18f7bb23` | 35-38 (v1 params struct) |
| `gamma_desc.inc` | `src/iop/gamma.c` | `18f7bb23` | 45-63 (`default_group`, `flags`, `default_colorspace`) |
| `gamma_copy.inc` | `src/iop/gamma.c` | `18f7bb23` | 262-274 (`_copy_output`) |

Not extracted: the mask/channel display arms (`_write_pixel`,
`_normalize_color`, `_channel_display_*`, `_mask_display`),
`dt_ioppr_device_to_output`, GUI and `init`.

## Shared: the CPU RGB <-> Lab transform

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `iopprofile_hdr.inc` | `src/common/iop_profile.c` | `d869afe1` | 54-85 (`_transform_hdr_lcms`) |
| `iopprofile_lcms2rgb.inc` | `src/common/iop_profile.c` | `d869afe1` | 87-168 (`_transform_from_to_rgb_lab_lcms2`) |
| `iopprofile_lcms2.inc` | `src/common/iop_profile.c` | `d869afe1` | 263-297 (`_transform_lcms2` dispatch) |
| `iopprofile_matrix.inc` | `src/common/iop_profile.c` | `d869afe1` | 345-379 (`_transform_rgb_to_lab_matrix`, `_transform_lab_to_rgb_matrix`) |
| `iopprofile_matrixdispatch.inc` | `src/common/iop_profile.c` | `d869afe1` | 403-429 (`_transform_matrix` dispatch) |
| `iopprofile_transform.inc` | `src/common/iop_profile.c` | `d869afe1` | 1147-1227 (`dt_ioppr_transform_image_colorspace`) |
| `iop_instance_id.inc` | `src/develop/imageop.c` | `b01329ce` | 4560-4565 (`dt_iop_get_instance_id`) |
| `iop_colorspace_name.inc` | `src/develop/imageop.c` | `b01329ce` | 4633-4653 (`dt_iop_colorspace_to_name`) |
| `colorspaces_lablinear.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 114-141 (`dt_Lab_to_linearRGB`, used by the dead tonecurve arm) |

## interpolation

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `interpolation_border.inc` | `src/common/interpolation.c` | `226be3cb` | 30-46 (border-mode enum, `RESAMPLING_BORDER_MODE`, `MAX_HALF_FILTER_WIDTH`) |
| `interpolation_show.inc` | `src/common/interpolation.c` | `226be3cb` | 47-64 (`_show_2_times`) |
| `interpolation_clip.inc` | `src/common/interpolation.c` | `226be3cb` | 66-151 (`_clip`, `_prepare_tap_boundaries`) |
| `interpolation_maketaps.inc` | `src/common/interpolation.c` | `226be3cb` | 153-376 (`_maketaps_bilinear/bicubic/lanczos`) |
| `interpolation_table.inc` | `src/common/interpolation.c` | `226be3cb` | 378-408 (`dt_interpolator[]`) |
| `interpolation_kernels.inc` | `src/common/interpolation.c` | `226be3cb` | 410-482 (`_compute_upsampling_kernel`, `_compute_downsampling_kernel`) |
| `interpolation_mirror.inc` | `src/common/interpolation.c` | `226be3cb` | 484-500 (`MAX_KERNEL_REQ`, `_mirror`) |
| `interpolation_compute_sample.inc` | `src/common/interpolation.c` | `226be3cb` | 502-574 (`dt_interpolation_compute_sample`; compiled in the lens TU, whose static deps mirror/kernels it shares) |
| `interpolation_pixel4c.inc` | `src/common/interpolation.c` | `226be3cb` | 576-680 (`dt_interpolation_compute_pixel4c`) |
| `interpolation_new.inc` | `src/common/interpolation.c` | `226be3cb` | 682-751 (`dt_interpolation_new`) |
| `interpolation_plan.inc` | `src/common/interpolation.c` | `226be3cb` | 753-976 (`_prepare_resampling_plan`) |
| `interpolation_resample.inc` | `src/common/interpolation.c` | `226be3cb` | 978-1220 (`_roundToNextPowerOfTwo`, `_resample`, `dt_interpolation_resample{,_roi,_tile}`) |
| `interpolation_types.inc` | `src/common/interpolation.h` | `ec8561a4` | 26-55 (`dt_interpolation_type`, `dt_interpolation_t`) |
| `vector_sin.inc` | `src/common/math.h` | `93c0356d` | 797-828 (`dt_vector_sin`) |
| `alloc_align_float.inc` | `src/common/darktable.h` | `b77cc71b` | 652-656 (`dt_alloc_align_float`) |

Not extracted: `dt_interpolation_compute_sample` (single-sample; no Rust
counterpart this wave), the OpenCL path (`_resample_cl`,
`dt_interpolation_resample{,_roi,_tile}_cl`, init/free), and the mask
resamplers (`dt_interpolation_resample[_roi]_mask`).

## finalscale

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `finalscale_types.inc` | `src/iop/finalscale.c` | `4c7df719` | 28-33 (params/data structs) |
| `finalscale_gui.inc` | `src/iop/finalscale.c` | `4c7df719` | 59-63 (`_gui_fullpipe`) |
| `finalscale_factor.inc` | `src/iop/finalscale.c` | `4c7df719` | 65-73 (`_tiling_factor`) |
| `finalscale_roi.inc` | `src/iop/finalscale.c` | `4c7df719` | 96-157 (`modify_roi_in`) |
| `finalscale_process.inc` | `src/iop/finalscale.c` | `4c7df719` | 210-229 (`process`) |
| `finalscale_commit.inc` | `src/iop/finalscale.c` | `4c7df719` | 231-239 (`commit_params`) |
| `finalscale_pipe.inc` | `src/iop/finalscale.c` | `4c7df719` | 241-254 (`init_pipe`/`cleanup_pipe`) |
| `clip_zoom.inc` | `src/develop/imageop_math.c` | `11438b70` | 148-204 (`dt_iop_clip_and_zoom{,_roi,_tile}` CPU arms) |
| `pipe_canvas_pred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 381-388 (`dt_pipe_is_basic/canvas`) |

Not extracted: `tiling_callback` (the TU replays its seven assignments
from `_tiling_factor`; the gate compares field by field), `distort_mask`,
`process_cl`/`_upscale_fits_device`, `name`/`flags`/`default_group`/
`default_colorspace`, `init`, and the gamma legs inside `clip_zoom`
(`clip_and_zoom` is extracted whole; `gamma=TRUE` never runs here).

## dither

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `dither_types.inc` | `src/iop/dither.c` | `ba3675d5` | 45-65 (type enum), 67 (`POSTERIZE_FLAG`), 69-79 (params struct), 90-99 (data struct) |
| `dither_quant.inc` | `src/iop/dither.c` | `ba3675d5` | 188-265 (`_quantize`, `_rgb_to_gray`, `_nearest_color`, `_diffuse_error`, `_clipnan`, `_clipnan_pixel`) |
| `dither_poster_levels.inc` | `src/iop/dither.c` | `ba3675d5` | 267-299 (`_get_posterize_levels`) |
| `dither_parameters.inc` | `src/iop/dither.c` | `ba3675d5` | 301-396 (`_get_dither_parameters`) |
| `dither_fs.inc` | `src/iop/dither.c` | `ba3675d5` | 398-577 (weights, `_process_floyd_steinberg`) |
| `dither_random.inc` | `src/iop/dither.c` | `ba3675d5` | 579-615 (`_process_random`) |
| `dither_posterize.inc` | `src/iop/dither.c` | `ba3675d5` | 617-650 (`_process_posterize`) |
| `dither_process.inc` | `src/iop/dither.c` | `ba3675d5` | 653-676 (`process`) |
| `dither_commit.inc` | `src/iop/dither.c` | `ba3675d5` | 729-744 (`commit_params`) |
| `dither_pipe.inc` | `src/iop/dither.c` | `ba3675d5` | 746-755 (`init_pipe`/`cleanup_pipe`) |
| `tea.inc` | `src/common/tea.h` | `6823f5b8` | 49-77 (`TEA_ROUNDS`, `encrypt_tea`, `tpdf`) |
| `imageio_levels.inc` | `src/imageio/imageio_common.h` | `55f7df6f` | 43-58 (`dt_imageio_levels_t`) |
| `dither_math.inc` | `src/common/math.h` | `93c0356d` | 113-116 (`dt_isnan`), 424-432 (`dt_log2f`) |

Not extracted: `name`/`aliases`/`description`, `default_group`/`flags`/
`default_colorspace`, `legacy_params`, `init_presets`, the GUI
(`gui_data`, `gui_init`/`gui_update`/`gui_changed`), `process_cl`,
`init_global`/`cleanup_global`, and the TEA thread-state helpers
(`alloc/get/free_tea_states`; `_process_random` seeds per pixel).

## overexposed

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `overexposed_colors.inc` | `src/iop/overexposed.c` | `8d6b6bce` | 35-75 (scheme enum, indicator table, `_indicator_colors`, param struct) |
| `overexposed_desc.inc` | `src/iop/overexposed.c` | `8d6b6bce` | 81-96 (`default_group`/`flags`/`default_colorspace`) |
| `overexposed_process.inc` | `src/iop/overexposed.c` | `8d6b6bce` | 115-307 (`process`: the four clipping arms) |
| `overexposed_tiling.inc` | `src/iop/overexposed.c` | `8d6b6bce` | 382-393 (`tiling_callback`) |
| `overexposed_commit.inc` | `src/iop/overexposed.c` | `8d6b6bce` | 413-417 (`commit_params`: the Full-pipe gate) |
| `iopprofile_matrixrgb.inc` | `src/common/iop_profile.c` | `d869afe1` | 381-401 (`_transform_matrix_rgb`) |
| `iopprofile_rgb2rgb.inc` | `src/common/iop_profile.c` | `d869afe1` | 170-261 (`_transform_rgb_to_rgb_lcms2`), 299-308 (`_transform_lcms2_rgb`) |
| `iopprofile_current.inc` | `src/common/iop_profile.c` | `d869afe1` | 968-991 (`dt_ioppr_get_pipe_current_profile_info`) |
| `iopprofile_pipeget.inc` | `src/common/iop_profile.c` | `d869afe1` | 936-950 (input/work/output pipe getters) |
| `iopprofile_outpipe.inc` | `src/common/iop_profile.c` | `d869afe1` | 856-887 (`dt_ioppr_set_pipe_output_profile_info`) |
| `iopprofile_rgb.inc` | `src/common/iop_profile.c` | `d869afe1` | 1229-1321 (`_same_content`, `dt_ioppr_transform_image_colorspace_rgb`, `dt_ioppr_device_to_output`) |
| `overexposed_devtypes.inc` | `src/develop/develop.h` | `42fb9b3a` | 51-56 (scheme enum), 92-98 (clipping-mode enum) |
| `colorspaces_encoding.inc` | `src/common/colorspaces.h` | `fe8c98fa` | 216-228 (`dt_color_encoding_same_content`) |
| `alloc1_align_type.inc` | `src/common/darktable.h` | `b77cc71b` | 637-641 (`dt_alloc1_align_type`) |

Not extracted: `name`, the commented key-accel stubs, `process_cl`,
`init_global`/`cleanup_global`, `init_pipe`/`cleanup_pipe` (NULL data),
`init`, the scope (histogram) lookup and histogram-proof legs (the TU pins
the per-call scope info instead), export-profile setters, the CLUT/HDR
transfer legs (`_transform_hdr_lcms` is shared verbatim), and the GUI.

Extended for this wave: `iopprofile_inline.inc` now runs 327-424 (was
327-405): `dt_ioppr_rgb_to_xyz`/`dt_ioppr_rgb_luminance` join the TRC
helpers, for the luminance modes.

## gaussian

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `gaussian_types.inc` | `src/common/gaussian.h` | `5ab7828a` | 24-29 (order enum), 32-40 (`dt_gaussian_t`), 42-43 (`dt_gaussian_init` decl), 52-56 (blur/blur4c/free decls) |
| `gaussian_params.inc` | `src/common/gaussian.c` | `04a6e8ab` | 29-88 (`_compute_gauss_params`) |
| `gaussian_init.inc` | `src/common/gaussian.c` | `04a6e8ab` | 157-196 (`dt_gaussian_init`) |
| `gaussian_blur.inc` | `src/common/gaussian.c` | `04a6e8ab` | 199-351 (`dt_gaussian_blur`) |
| `gaussian_blur4c.inc` | `src/common/gaussian.c` | `04a6e8ab` | 353-502 (`dt_gaussian_blur_4c`) |
| `gaussian_free.inc` | `src/common/gaussian.c` | `04a6e8ab` | 541-548 (`dt_gaussian_free`) |
| `gaussian_clampf.inc` | `src/common/math.h` | `93c0356d` | 94 (`CLAMPF`) |

Not extracted: the 9x9 direct convolution (`_calc_9x9_gauss_coeffs` +
`dt_gaussian_fast_blur`, the highlights-private family), the Young-van
Vliet helpers, the memory-size helpers, and the OpenCL path.

## cacorrect

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `cacorrect_types.inc` | `src/iop/cacorrect.c` | `c46c8918` | 40-47 (iteration enum), 49-53 (params struct), 61-65 (commit data struct) |
| `cacorrect_lineq.inc` | `src/iop/cacorrect.c` | `c46c8918` | 170-253 (`_LinEqSolve`) |
| `cacorrect_process.inc` | `src/iop/cacorrect.c` | `c46c8918` | 257-1222 (`process`, CPU path) |
| `cacorrect_roi.inc` | `src/iop/cacorrect.c` | `c46c8918` | 1692-1722 (`modify_roi_out`/`modify_roi_in`/`distort_mask`, incl. blank 1713) |
| `cacorrect_defaults.inc` | `src/iop/cacorrect.c` | `c46c8918` | 1724-1732 (`reload_defaults`) |
| `cacorrect_commit.inc` | `src/iop/cacorrect.c` | `c46c8918` | 1734-1745 (`commit_params`) |
| `cacorrect_pipe.inc` | `src/iop/cacorrect.c` | `c46c8918` | 1747-1757 (`init_pipe`/`cleanup_pipe`) |
| `cacorrect_median9.inc` | `src/common/math.h` | `93c0356d` | 360-393 (`median9f`) |
| `cacorrect_scaled_copy.inc` | `src/common/imagebuf.c` | `0791c030` | 244-271 (`dt_iop_image_scaled_copy`) |
| `cacorrect_bayer_pred.inc` | `src/common/image.c` | `c5f19866` | 194-200 (`dt_image_is_bayerRGB`) |

Not extracted: `name`/`description`/`default_group`/`flags`/
`default_colorspace` (metadata, not pixels), `legacy_params` (v1
migration; the pipe starts at v2 semantics), the GUI state and callbacks,
`init_global`/`cleanup_global`, and the whole OpenCL path (`process_cl`,
`_cacorrect_fit`, `_cacorrect_tile_shifts`, `_cacorrect_avoid_shift_cl`).
`FC`/`mixf`/`sqrf`/`CLAMPF`/cacheline widths/`max3f` reuse the already
carried `processed_max`/`demosaic_math`/`gaussian_clampf`/
`highlights_simd` fragments (no new lines).

## cacorrectrgb

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `cacorrectrgb_types.inc` | `src/iop/cacorrectrgb.c` | `c79e9525` | 133-154 (guide/mode enums, params struct) |
| `cacorrectrgb_fcn.inc` | `src/iop/cacorrectrgb.c` | `c79e9525` | 207-261 (`normalize_manifolds`), 263-508 (`DT_CACORRECTRGB_MAX_EV_DIFF` + `get_manifolds`), 510-577 (`apply_correction`), 579-635 (`reduce_artifacts`), 637-670 (`reduce_chromatic_aberrations`) |
| `cacorrectrgb_process.inc` | `src/iop/cacorrectrgb.c` | `c79e9525` | 672-694 (`process`, CPU path) |
| `cacorrectrgb_tiling.inc` | `src/iop/cacorrectrgb.c` | `c79e9525` | 696-718 (`tiling_callback`) |
| `cacorrectrgb_defaults.inc` | `src/iop/cacorrectrgb.c` | `c79e9525` | 889-897 (param sets), 909 (closing brace; the GUI block 898-908 stays out) |

Not extracted: `commit_params` (glue copies `sizeof` bytes instead —
`params_size` is always the introspected struct size and no TU carries
it), `name`/`description`/`default_group`/`flags`/`default_colorspace`
(metadata, not pixels), the GUI state and callbacks,
`init_global`/`cleanup_global`, and the whole OpenCL path (`process_cl`
plus the six kernels). The gaussian bodies, the aligned alloc pair, the
channel macros, and `interpolate_bilinear` reuse the already carried
`gaussian_types`/`demosaic_alloc`/`highlights_simd`/
`highlights_bilinear` fragments (no new lines).

## exposure

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `exposure_types.inc` | `src/iop/exposure.c` | `4c8975c6` | 44 (`exposure2white`), 49-53 (mode enum), 62-75 (bin count + params struct), 101-111 (commit data struct) |
| `exposure_defaults.inc` | `src/iop/exposure.c` | `4c8975c6` | 346-385 (`reload_defaults`) |
| `exposure_histprep.inc` | `src/iop/exposure.c` | `4c8975c6` | 387-424 (`_deflicker_prepare_histogram`) |
| `exposure_ev.inc` | `src/iop/exposure.c` | `4c8975c6` | 426-475 (`_raw_to_ev`, `_compute_deflicker_correction`) |
| `exposure_setup.inc` | `src/iop/exposure.c` | `4c8975c6` | 479-518 (`_black_and_scale`, `_process_common_setup`; the `_show_computed` forward declaration at 477 stays out, the TU defines it as unreachable) |
| `exposure_process.inc` | `src/iop/exposure.c` | `4c8975c6` | 550-575 (`process`, CPU path) |
| `exposure_bias.inc` | `src/iop/exposure.c` | `4c8975c6` | 578-638 (both bias readers, compensation, total; the GUI inverse 640-649 stays out) |
| `exposure_commit.inc` | `src/iop/exposure.c` | `4c8975c6` | 651-683 (`commit_params`) |
| `exposure_pipe.inc` | `src/iop/exposure.c` | `4c8975c6` | 685-701 (`init_pipe`/`cleanup_pipe`) |
| `exposure_histogram.inc` | `src/common/histogram.c` | `8e8f0d44` | 30-50 (worker typedef + `_clamp_bin`), 54-70 (`_bin_raw`), 74-160 (RGB/Lab/LCh workers, unreached: the `dt_histogram_helper` switch takes every address), 164-199 (`_hist_worker`), 204-305 (`_histogram_max`, `dt_histogram_helper`) |
| `exposure_linear.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 74-80 (`dt_dev_pixelpipe_linear_t`, embedded by value in the shim piece) |
| `exposure_hist_types.inc` | `src/develop/pixelpipe.h` | `104e1776` | 100-106 (collection params), 109-119 (histogram stats) |
| `exposure_hist_roi.inc` | `src/common/histogram.h` | `7a502efa` | 34-37 (`dt_histogram_roi_t`) |
| `exposure_exif_sentinel.inc` | `src/common/image.h` | `93bb2cd5` | 137 (`DT_EXIF_TAG_UNINITIALIZED`) |
| `exposure_sqrt2.inc` | `src/common/math.h` | `93c0356d` | 69 (`M_SQRT2_F`, read by the unreached LCh worker) |

Not extracted: `white2exposure` (:45, GUI-only), `legacy_params`
(:157-309), `init_presets` (:310-344), `process_cl` (:521-547),
`name`/`description`/`default_group`/`flags`/`default_colorspace`
(metadata, not pixels), the color picker, `_show_computed`'s body
(:1068-1085, GUI), and the rest of the GUI. The preview predicate, the
SIMD/channel macros, the aligned allocator, and the image predicates
reuse the already carried `temperature_preview_pred`/
`highlights_simd`/stub `dt_alloc_aligned`+`dt_round_size` (B8-3b: formerly the
`highlights_aligned` fragment, now zeroing stubs in `stubs.c`)/
`image_predicates` fragments (no new lines).

## lens

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `lens_types.inc` | `src/iop/lens.cc` | `45187640` | 51-52 (`MAXKNOTS`, `VIGSPLINES`), 67-284 (method/modflag/lenstype/mode enums, params, gui structs, global data, grid + grid cache + commit data structs) |
| `lens_helpers.inc` | `src/iop/lens.cc` | `45187640` | 330-380 (`_have_embedded_metadata`, lenstype/modflag converters), 405-428 (`_lenstype_from_lensfun_lenstype`; the GUI-only `_shading_overcorrected` stays out) |
| `lens_modifier.inc` | `src/iop/lens.cc` | `45187640` | 1012-1057 (`_get_modifier`) |
| `lens_autoscale.inc` | `src/iop/lens.cc` | `45187640` | 1059-1102 (`_get_autoscale_lf`) |
| `lens_grid.inc` | `src/iop/lens.cc` | `45187640` | 1104-1113 (grid comment + step/tolerance defines), 1116-1394 (`_lens_grid_eval`, `_lens_coords_finite`, `_lens_grid_build`, `_lens_grid_row`, cache free/release, `_lens_grids`) |
| `lens_process.inc` | `src/iop/lens.cc` | `45187640` | 1396-1645 (`_process_lf`, CPU path) |
| `lens_tiling_lf.inc` | `src/iop/lens.cc` | `45187640` | 1836-1849 (`_tiling_callback_lf`) |
| `lens_distort.inc` | `src/iop/lens.cc` | `45187640` | 1851-1890 (`_distort_transform_lf`) |
| `lens_backtransform.inc` | `src/iop/lens.cc` | `45187640` | 1892-1930 (`_distort_backtransform_lf`) |
| `lens_distort_mask.inc` | `src/iop/lens.cc` | `45187640` | 1933-2013 (`_distort_mask_lf`) |
| `lens_modroi.inc` | `src/iop/lens.cc` | `45187640` | 2015-2121 (`_modify_roi_in_lf`) |
| `lens_commit_lf.inc` | `src/iop/lens.cc` | `45187640` | 2123-2240 (`_commit_params_lf`) |
| `lens_vignette.inc` | `src/iop/lens.cc` | `45187640` | 2243-2308 (vignette spline init/eval, `_preprocess_vignette`) |
| `lens_commit_vig.inc` | `src/iop/lens.cc` | `45187640` | 2933-2946 (`_commit_params_vig`) |
| `lens_tiling_vg.inc` | `src/iop/lens.cc` | `45187640` | 2961-2972 (`_tiling_callback_vg`) |
| `lens_modroi_vg.inc` | `src/iop/lens.cc` | `45187640` | 3348-3355 (`_modify_roi_in_vg`) |
| `lens_process_dispatch.inc` | `src/iop/lens.cc` | `45187640` | 3358-3404 (`process`, CPU dispatch) |
| `lens_dispatch.inc` | `src/iop/lens.cc` | `45187640` | 3507-3601 (`tiling_callback`, `distort_transform`/`backtransform`, `distort_mask`, `modify_roi_in`) |
| `lens_commit.inc` | `src/iop/lens.cc` | `45187640` | 3605-3673 (`_get_method`, `commit_params`) |
| `lens_pipe.inc` | `src/iop/lens.cc` | `45187640` | 3675-3697 (`init_pipe`/`cleanup_pipe`) |
| `lens_sanitize.inc` | `src/iop/lens.cc` | `45187640` | 3785-3814 (`_lens_sanitize`) |
| `lens_defaults.inc` | `src/iop/lens.cc` | `45187640` | 3816-3934 (`reload_defaults` up to the md block; the GUI tail 3933-3949 stays out and the TU supplies the closing brace — the first mid-function cut) |
| `lens_hypot.inc` | `src/common/math.h` | `93c0356d` | 195-218 (`hypotf_refined`) |
| `lens_strlcpy.inc` | `src/common/utility.c` | `68829bce` | 359-363 (`dt_strlcpy_to_fixed`) |

Not extracted: `legacy_params` (:430-1011, B12), the whole embedded-metadata
path (A-36; the TU aborts its seven callees), the OpenCL path, `init_global`/
`cleanup_global` (the entries manage the database handle instead), the GUI,
and module metadata. The hash/alloc/perthread/SIMD/mixf/pipe/interpolation
support reuses the already carried `highlights_hash`/`alloc_align_float`/
`highlights_thread`/`highlights_simd`/`mixf`/`pipe_type_enum`/
`pipe_predicates`/`temperature_preview_pred`/`interpolation_{types,border,
mirror,kernels}` fragments (no new lines).

## tiling

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `tiling_reserve.inc` | `src/develop/tiling.c` | `f726c487` | 36 (`RESERVE`) |
| `tiling_align.inc` | `src/develop/tiling.c` | `f726c487` | 59-72 (`_align_up`/`_align_down`/`_align_close`) |
| `tiling_maximum.inc` | `src/develop/tiling.c` | `f726c487` | 81-84 (`_maximum_number_tiles`) |
| `tiling_nm.inc` | `src/develop/tiling.c` | `f726c487` | 105-504 (`_nm_fitness`, Hutt notice, coefficients, `_simplex`) |
| `tiling_nm_fit.inc` | `src/develop/tiling.c` | `f726c487` | 507-531 (`_nm_fit_output_to_input_roi`) |
| `tiling_fit.inc` | `src/develop/tiling.c` | `f726c487` | 538-578 (`_fit_output_to_input_roi`) |
| `tiling_ptp.inc` | `src/develop/tiling.c` | `f726c487` | 582-833 (`_default_process_tiling_ptp`) |
| `tiling_roi.inc` | `src/develop/tiling.c` | `f726c487` | 839-1170 (`_default_process_tiling_roi`) |
| `tiling_dispatch.inc` | `src/develop/tiling.c` | `f726c487` | 1179-1193 (`default_process_tiling`) |
| `tiling_callback.inc` | `src/develop/tiling.c` | `f726c487` | 1914-1932 (`default_tiling_callback`) |
| `tiling_bpp.inc` | `src/develop/format.c` | `4e4880ee` | 22-40 (`dt_iop_buffer_dsc_to_bpp`) |

Not extracted: `_print_roi` (:97-102, debug-only; the TU supplies a
same-signature recorder), `dt_tiling_piece_fits_host_memory` (:1934-1945,
the caller-side fit check), the OpenCL paths, and the module metadata.

## flip

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `flip_types.inc` | `src/iop/flip.c` | `b1f85be5` | 44-49 (params + commit data structs) |
| `flip_corners.inc` | `src/iop/flip.c` | `79518546` | 56-69 (`get_corner`/`adjust_aabb`), *pending UP3-3* |
| `flip_backtransform.inc` | `src/iop/flip.c` | `79518546` | 183-212 (`backtransform`), *pending UP3-3* |
| `flip_distort.inc` | `src/iop/flip.c` | `79518546` | 214-281 (`distort_transform`/`distort_backtransform`), *pending UP3-3* |
| `flip_roi_out.inc` | `src/iop/flip.c` | `b1f85be5` | 384-398 (`modify_roi_out`) |
| `flip_roi_in.inc` | `src/iop/flip.c` | `79518546` | 315-350 (`modify_roi_in`), *pending UP3-3* |
| `flip_process.inc` | `src/iop/flip.c` | `79518546` | 354-370 (`process`, CPU path), *pending UP3-3* |
| `flip_commit.inc` | `src/iop/flip.c` | `b1f85be5` | 483-498 (`commit_params`) |
| `flip_pipe.inc` | `src/iop/flip.c` | `b1f85be5` | 500-513 (`init_pipe`/`cleanup_pipe`) |
| `flip_buffers.inc` | `src/imageio/imageio.c` | `1cfc9599` | 881-929 (`dt_imageio_flip_buffers`) |
| `flip_orientation.inc` | `src/common/image.h` | `93bb2cd5` | 139-155 (orientation enum), 644-647 (`dt_image_orientation`) |

Not extracted: the introspection line (:42, expands to global `dt_module_*`
symbols no oracle run needs), `merge_two_orientations` (:113-141, legacy +
migration only), `legacy_params` (:143-181, B12), `distort_mask` (:283-297,
no chain/trait slot), the OpenCL path + globals (:372-408), presets
(:442-477), `reload_defaults` (:479-509, glue carries the NULL + enabled
half; the database migration stays out), and the GUI (:511+).

## cropgeom

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `cropgeom_types.inc` | `src/iop/crop.c` | `b9972ac2` | 45 (`MIN_CROP_SIZE`), 60-68 (params), 111-117 (commit data) |
| `cropgeom_reduce.inc` | `src/iop/crop.c` | `b9972ac2` | 304-321 (`_reduce_aligners`) |
| `cropgeom_offset.inc` | `src/iop/crop.c` | `b9972ac2` | 454-464 (`_get_crop_offset`) |
| `cropgeom_distort.inc` | `src/iop/crop.c` | `b9972ac2` | 466-508 (`distort_transform`/`distort_backtransform`) |
| `cropgeom_roi_out.inc` | `src/iop/crop.c` | `b9972ac2` | 520-577 (`modify_roi_out`) |
| `cropgeom_roi_in.inc` | `src/iop/crop.c` | `b9972ac2` | 579-595 (`modify_roi_in`) |
| `cropgeom_process.inc` | `src/iop/crop.c` | `b9972ac2` | 597-605 (`process`, CPU path) |
| `cropgeom_commit.inc` | `src/iop/crop.c` | `b9972ac2` | 620-659 (`commit_params`) |
| `cropgeom_pipe.inc` | `src/iop/crop.c` | `b9972ac2` | 716-729 (`init_pipe`/`cleanup_pipe`) |
| `cropgeom_sensor.inc` | `src/common/image.c` | `c5f19866` | 1510-1515 (`dt_image_get_sensor_ratio`) |

Not extracted: the introspection line (:43, same reason as flip), the GUI
enums (:47-58), `legacy_params` (:169-302, B12), the GUI box helpers
(:323-453), `distort_mask` (:510-518, no chain/trait slot), the OpenCL path
(:607-618), `reload_defaults` (:889-962, glue carries full box + -1/-1 +
disabled; usercrop and camera-ratio stay out), and the GUI (:661-715,
:730-888, :963+). The pixel copy reuses `highlights_copy.inc`
(`src/common/imagebuf.c` 143-242, already carried) through the shim
declaration; pipe predicates and `DT_CACHELINE_BYTES` reuse
`pipe_predicates.inc`, `pipe_canvas_pred.inc`, and `highlights_simd.inc`.

## dims

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `dims_get.inc` | `src/develop/pixelpipe_hb.c` | `3a60dc62` | 4052-4102 (`dt_dev_pixelpipe_get_dimensions`) |
| `dims_skip.inc` | `src/develop/pixelpipe_hb.c` | `3a60dc62` | 2300-2307 (`_skip_piece_on_tags`) |

Not extracted: anything else in `pixelpipe_hb.c`. `dt_pipe_is_basic` reuses
`pipe_canvas_pred.inc` (381-388, already carried).

## ashift (manual path)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `ashift_types.inc` | `src/iop/ashift.c` | `9d41ed81` | 87 (`DEFAULT_F_LENGTH`), 94 (`MAX_SAVED_LINES`), 169-173 (`homodir`), 242-253 (`mode`/`crop` enums), 272-291 (params), 431-444 (commit data) |
| `ashift_math.inc` | `src/common/math.h` | `93c0356d` | 255-268 (`mat3mulv`), 269-288 (`mat3mul`), 834-837 (`deg2radf`) |
| `ashift_fma.inc` | `src/iop/ashift.c` | `9d41ed81` | 652-662 (`_mat3mulv_fma`) |
| `ashift_homography.inc` | `src/iop/ashift.c` | `9d41ed81` | 811-1037 (`MAT3SWAP`, `_homography`, `#undef`) |
| `ashift_neutral.inc` | `src/iop/ashift.c` | `9d41ed81` | 1042-1056 (`_isneutral`) |
| `ashift_distort.inc` | `src/iop/ashift.c` | `9d41ed81` | 1059-1132 (`distort_transform` / `distort_backtransform`) |
| `ashift_roi.inc` | `src/iop/ashift.c` | `9d41ed81` | 1199-1342 (`modify_roi_out` / `modify_roi_in`) |
| `ashift_process.inc` | `src/iop/ashift.c` | `9d41ed81` | 3496-3503, 3506-3507, 3549-3603 (`process`, CPU path minus the GUI preview cache block) |
| `ashift_commit.inc` | `src/iop/ashift.c` | `9d41ed81` | 5617-5655 (`commit_params`) |
| `ashift_defaults.inc` | `src/iop/ashift.c` | `9d41ed81` | 5686-5719 (`reload_defaults`, default-value half) |
| `ashift_pipe.inc` | `src/iop/ashift.c` | `9d41ed81` | 5657-5671 (`init_pipe` / `cleanup_pipe`) |

Not extracted: the LSD/NMS solver and automatic cropping (`:1347-3002`),
`distort_mask` (`:1134-1196`, no chain/trait slot), the GUI preview cache
block inside `process` (`:3509-3547`, gui_data is NULL in every oracle
run) and its GUI pointer (`:3504`), the OpenCL path, `legacy_params`, the
GUI reset tail of `reload_defaults` (`:5720+`, the TU closes the function
after the default fill), and the module metadata. `mat3inv` reuses
`mat3inverse.inc`'s definition through an `extern` declaration (that file
also defines `mat3SSEinv`/`mat3inv_float`, so including it here would
duplicate symbols); `feqf`, `dt_isnan`, `DT_ALIGNED_*`, the orientation
enum, pipe predicates, and the interpolation types come from already
carried fragments. `dt_interpolation_new` / `dt_interpolation_compute_pixel4c`
are declared in the TU and link to the single finalscale definitions.
`process` runs upstream's `USERPREF_WARP` lookup, whose preference stub
answers empty for the warp key and therefore falls back to
`DEFAULT_WARP = BICUBIC`, the same filter the Rust module pins.

## curves (shared sampler + norms, direct probes only)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `curve_tools_header.inc` | `src/common/curve_tools.h` | `73d558c6` | 27-86 (spline type codes, `MAX_RESOLUTION`/`MAX_ANCHORS`, error codes, `CurveAnchorPoint`/`CurveData`/`CurveSample`) |
| `curve_tools_solve.inc` | `src/common/curve_tools.c` | `5882231d` | 29-44 (`EPSILON`, anchor cap, set/val tables), 95-132 (`d3_np_fs`) |
| `curve_tools_cubic.inc` | `src/common/curve_tools.c` | `5882231d` | 245-379 (`spline_cubic_set_internal`, `spline_cubic_set`) |
| `curve_tools_monotone.inc` | `src/common/curve_tools.c` | `5882231d` | 393-452 (`monotone_hermite_set`, `n + 1` tangents) |
| `curve_tools_catmull.inc` | `src/common/curve_tools.c` | `5882231d` | 467-499 (`catmull_rom_set`) |
| `curve_tools_dispatch.inc` | `src/common/curve_tools.c` | `5882231d` | 501-512 (`interpolate_set` / `interpolate_val`) |
| `curve_tools_hermite_val.inc` | `src/common/curve_tools.c` | `5882231d` | 527-561 (`catmull_rom_val`, both Hermite legs) |
| `curve_tools_cubic_val.inc` | `src/common/curve_tools.c` | `5882231d` | 619-656 (`spline_cubic_val`) |
| `curve_tools_sample.inc` | `src/common/curve_tools.c` | `5882231d` | 667-743 (`CurveDataSample`, u16 quantization + flat ends) |
| `draw_curve_struct.inc` | `src/gui/draw.h` | `b493bade` | 41-46 (`dt_draw_curve_t`) |
| `draw_curve_life.inc` | `src/gui/draw.h` | `b493bade` | 605-627 (`dt_draw_curve_new`, `dt_draw_curve_destroy`) |
| `draw_curve_points.inc` | `src/gui/draw.h` | `b493bade` | 629-637 (`dt_draw_curve_set_point`), 736-744 (`dt_draw_curve_add_point`) |
| `draw_curve_calc.inc` | `src/gui/draw.h` | `b493bade` | 639-671 (`dt_draw_curve_smaple_values`, `dt_draw_curve_calc_values`) |
| `rgb_norms.inc` | `src/common/rgb_norms.h` | `58b25822` | 23-32 (norm enum), 34-73 (`dt_rgb_norm`) |
| `iopprofile_luminance.inc` | `src/common/iop_profile.h` | `8e4824d8` | 433-460 (`dt_ioppr_get_rgb_matrix_luminance`) |
| `colorspaces_luminance.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 713-716 (`dt_camera_rgb_luminance`) |
| `iopprofile_uncompensate.inc` | `src/common/iop_profile.h` | `8e4824d8` | 590-605 (`dt_ioppr_uncompensate_middle_grey`) |

Not extracted: `dt_draw_curve_calc_value` (`draw.h:713-734`, the GUI picker
direct evaluation; `interpolate_set`/`interpolate_val` probes cover the same
math without the clamp) and the `V2` curve API (`:673-711`, unused by the
B11 modules). Reused from already carried fragments: `for_each_channel` /
`max3f` (`highlights_simd.inc`), `mixf` (`mixf.inc`), Lab/XYZ + the
transposed-matrix helper (`colorspaces_apply.inc`), TRC decode/encode
(`iopprofile_inline.inc`), `CLAMPS` (shim). The `curves` TU defines four
direct-entry probes and no chain stage: sampling and norms are pure
functions, so `chain.c` and the Rust `run_*` vocabulary are untouched.

## rgbcurve (verbatim commit/lut/process, direct probes only)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `rgbcurve_params.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 43-72 (channel/autoscale enums, node struct, params struct) |
| `rgbcurve_data.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 98-110 (pipe data struct plus the table/coeff pointer types) |
| `rgbcurve_nodes.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 358-362 (`_rgbcurve_nodes` clamp) |
| `rgbcurve_init.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 1640-1653 (`init` shipped defaults) |
| `rgbcurve_lut.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 1673-1744 (`_generate_curve_lut`, middle-grey uncompensation, 0x10000 tables, right-side extrapolation) |
| `rgbcurve_commit.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 1746-1774 (`commit_params`, preview-histogram legs, type-change flags, node clamp, work-profile reset) |
| `rgbcurve_process.inc` | `src/iop/rgbcurve.c` | `ab68ace1` | 1872-1946 (`process`, independent/linked arms, ratio, alpha passthrough) |
| `iopprofile_compensate.inc` | `src/common/iop_profile.h` | `8e4824d8` | 576-588 (`dt_ioppr_compensate_middle_grey`) |

Not extracted: `init_presets` (body-specific presets), the OpenCL kernel,
and the GUI. Reused from already carried fragments: `dt_draw_curve_*`
(`curves` TU includes, same link), `dt_rgb_norm`, `dt_iop_estimate_exp` /
`dt_iop_eval_exp` (`estimate_exp.inc`), the pipe predicates
(`temperature_preview_pred.inc`, `iopprofile_pipeget.inc`). The `rgbcurve`
TU defines five direct-entry probes and no chain stage: `process` always
calls the verbatim `_generate_curve_lut` first, so the LUT derivation
re-runs deterministically inside the pixel probe.

## rgblevels (verbatim compute/commit/init/process, direct probes only)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `rgblevels_params.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 40-59 (channel/autoscale enums, params struct) |
| `rgblevels_data.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 86-91 (pipe data struct: params, inv_gamma, three LUTs) |
| `rgblevels_compute.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 181-216 (`_compute_lut`, double `pow`, linked fold on channel 0) |
| `rgblevels_commit.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 834-863 (`commit_params`, preview-histogram legs, linked fold, `_compute_lut`) |
| `rgblevels_init.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 909-923 (`init` shipped defaults) |
| `rgblevels_process.inc` | `src/iop/rgblevels.c` | `ef3a8a2b` | 1239-1369 (`process`, independent/linked arms, `powf` above white, 4-lane linked ratio) |

Not extracted: the OpenCL kernel, `legacy_params` (none exists upstream),
and the GUI (auto levels, region picker, drawn controls). Reused from
already carried fragments: `for_each_channel` (`highlights_simd.inc`),
`dt_rgb_norm` plus its two luminance helpers, TRC inline legs, `mixf`,
Lab/XYZ helpers, `copy_pixel`. The `rgblevels` TU defines three direct-entry
probes and no chain stage.

## tonecurve (verbatim init-pipe/commit/process, direct probes only)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `tonecurve_params.inc` | `src/iop/tonecurve.c` | `66bade6d` | 73-112 (channel/node/autoscale enums, params struct) |
| `tonecurve_data.inc` | `src/iop/tonecurve.c` | `66bade6d` | 137-148 (pipe data struct: curves, tables, 15 extrapolation fits) |
| `tonecurve_legacy.inc` | `src/iop/tonecurve.c` | `66bade6d` | 191-303 (`legacy_params` v1/v3/v4, singly included, no probe) |
| `tonecurve_process.inc` | `src/iop/tonecurve.c` | `66bade6d` | 384-506 (`process`, four autoscale arms, alpha passthrough) |
| `tonecurve_nodes.inc` | `src/iop/tonecurve.c` | `66bade6d` | 727-731 (`_tonecurve_nodes` clamp) |
| `tonecurve_commit.inc` | `src/iop/tonecurve.c` | `66bade6d` | 733-852 (`commit_params`, 16-bit tables, Lab scaling, XYZ/RGB L-table rewrite, fits) |
| `tonecurve_initpipe.inc` | `src/iop/tonecurve.c` | `66bade6d` | 861-887 (`init_pipe` malloc plus identity tables) |
| `tonecurve_init.inc` | `src/iop/tonecurve.c` | `66bade6d` | 932-949 (`init` shipped defaults) |
| `tonecurve_prophoto.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 488-503 (`dt_Lab_to_prophotorgb` + `dt_prophotorgb_to_Lab` wrappers) |

Not extracted: machine presets (`preset_camera_curves`/`init_presets`), the
OpenCL kernel (`process_cl`), and the GUI. Reused from already carried
fragments: `for_each_channel` (`highlights_simd.inc`), the curve evaluator
declarations (`curves_decls.h`, defined once in `curves_tu.c`), `draw_curve_*`,
Lab/XYZ helpers (`colorspaces_apply.inc`), prophoto matrices
(`colorspaces_prophoto.inc`), TRC inline legs, `mixf`, `dt_rgb_norm` plus its
`tonecurve` TU defines three direct-entry probes and no chain stage; the
`process` RGB arm reads its profile through a TU-local injector returning the
caller's stack profile (the rgbcurve `pipe.work_profile_info` injection
precedent), so upstream-leg equality is pinned by the 22 MP end-to-end gate
against the real baseline binary, not by the oracle.

## blend (verbatim row functions of both blend spaces, direct probes only)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `blend_rgb_normal_unbounded.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 387-403 (`_blend_normal_unbounded`, display RGB) |
| `blend_lab_normal_unbounded.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 371-394 (`_blend_normal_unbounded`, Lab) |
| `blend_lab_scale.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 327-341 (`_blend_Lab_scale` / `_blend_Lab_rescale`) |
| `blend_rgb_normal_bounded.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 369-384 (`_blend_normal_bounded`, display RGB) |
| `blend_rgb_lighten.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 405-420 (`_blend_lighten`) |
| `blend_rgb_darken.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 423-438 (`_blend_darken`) |
| `blend_rgb_multiply.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 441-456 (`_blend_multiply`) |
| `blend_rgb_average.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 459-474 (`_blend_average`) |
| `blend_rgb_add.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 477-492 (`_blend_add`) |
| `blend_rgb_subtract.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 495-510 (`_blend_subtract`) |
| `blend_rgb_difference.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 513-528 (`_blend_difference`; `DIFFERENCE2` maps here in display RGB) |
| `blend_rgb_screen.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 531-548 (`_blend_screen`) |
| `blend_rgb_overlay.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 551-573 (`_blend_overlay`) |
| `blend_rgb_softlight.inc` | `src/develop/blends/blendif_rgb_hsl.c` | `1c534b62` | 576-598 (`_blend_softlight`) |
| `blend_lab_normal_bounded.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 345-368 (`_blend_normal_bounded`, Lab) |
| `blend_lab_lighten.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 397-423 (`_blend_lighten`, Lab) |
| `blend_lab_darken.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 426-452 (`_blend_darken`, Lab) |
| `blend_lab_multiply.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 455-480 (`_blend_multiply`, Lab) |
| `blend_lab_average.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 483-506 (`_blend_average`, Lab) |
| `blend_lab_add.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 509-532 (`_blend_add`, Lab) |
| `blend_lab_subtract.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 535-559 (`_blend_subtract`, Lab) |
| `blend_lab_difference2.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 593-620 (`_blend_difference2`, Lab) |
| `blend_lab_screen.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 623-656 (`_blend_screen`, Lab) |
| `blend_lab_overlay.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 659-696 (`_blend_overlay`, Lab) |
| `blend_lab_softlight.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 699-735 (`_blend_softlight`, Lab) |
| `blendif_lab_clamp.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 48-52 (`_CLAMP`, the Lab row clamp) |
| `blend_max3f.inc` | `src/common/dttypes.h` | `c1d907c4` | 261-264 (`max3f`, Lab difference2's reducer) |
| `blend_mode_enum.inc` | `src/develop/blend.h` | `f96a17de` | 50-97 (`dt_develop_blend_mode_t`, the mode-code table) |

Not extracted: the per-file `_blend_row_func` typedefs and `_BLEND_FUNC`
macros (RGB takes five parameters, Lab seven; the TU carries them as glue),
the remaining modes' row functions (they are not in `BlendMode`), the mask
builders and `dt_develop_blend_process` (B14-1), both files' `#pragma GCC
optimize` heads (outside the extracted ranges; the verbatim build is strict
IEEE already).

## blend-params (verbatim blend params struct + layout pins, B14-0b)

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `blend_version.inc` | `src/develop/blend.h` | `f96a17de` | 31 (`DEVELOP_BLEND_VERSION`) |
| `blend_blendif_channels.inc` | `src/develop/blend.h` | `f96a17de` | 131-183 (blendif channel enum, carries `DEVELOP_BLENDIF_SIZE = 16`) |
| `blend_params_struct.inc` | `src/develop/blend.h` | `f96a17de` | 187-236 (`dt_develop_blend_params_t`, v15) |
| `blend_parametric_point.inc` | `src/develop/blend.h` | `f96a17de` | 241-254 (`dt_masks_point_parametric_t`, 340 bytes) |
| `blend_mask_id_type.inc` | `src/common/darktable.h` | `ddd30bdde` | 202-202 (`dt_mask_id_t`) |
| `blend_operation_type.inc` | `src/control/settings.h` | `374cea26` | 40 (`dt_dev_operation_t`) |

Not extracted: the legacy converters
(`blend.c:2431-3016`, behavior covered by the end-to-end gate), the blob tail
codec (`masks/blend_blob.c`, bare structs only this wave).

## mask

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `mask_rawprepare_transform.inc` | `src/iop/rawprepare.c` | `79f724de` | 208-231 (`distort_transform`) |
| `mask_rawprepare_backtransform.inc` | `src/iop/rawprepare.c` | `79f724de` | 233-256 (`distort_backtransform`) |
| `mask_circle_roi.inc` | `src/develop/masks/circle.c` | `c3f95eb4` | 1151-1374 (`_circle_get_mask_roi`) |
| `mask_ellipse_fill.inc` | `src/develop/masks/ellipse.c` | `b4b99a2e` | 1472-1537 (`_fill_mask`) |
| `mask_ellipse_roi.inc` | `src/develop/masks/ellipse.c` | `b4b99a2e` | 1790-1998 (`_ellipse_get_mask_roi`) |
| `mask_gradient_lookup.inc` | `src/develop/masks/gradient.c` | `d33485b5` | 1069-1078 (`dt_gradient_lookup`) |
| `mask_gradient_roi.inc` | `src/develop/masks/gradient.c` | `d33485b5` | 1238-1386 (`_gradient_get_mask_roi`) |
| `mask_clip.inc` | `src/common/math.h` | `93c0356d` | 86-87 (`CLIP`) |
| `mask_isnormal.inc` | `src/common/math.h` | `93c0356d` | 128-131 (`dt_isnormal`) |
| `mask_sqf.inc` | `src/common/math.h` | `93c0356d` | 349-354 (`sqf`) |
| `mask_fast_hypot.inc` | `src/common/math.h` | `93c0356d` | 443-449 (`dt_fast_hypotf`) |
| `mask_deg2rad.inc` | `src/common/math.h` | `93c0356d` | 834-837 (`deg2radf`) |
| `mask_gradient_state.inc` | `src/develop/masks.h` | `d85fafce` | 177-181 (`dt_masks_gradient_states_t`) |
| `mask_ellipse_flags.inc` | `src/develop/masks.h` | `d85fafce` | 200-204 (`dt_masks_ellipse_flags_t`) |
| `mask_circle_point.inc` | `src/develop/masks.h` | `d85fafce` | 231-237 (`dt_masks_point_circle_t`) |
| `mask_ellipse_point.inc` | `src/develop/masks.h` | `d85fafce` | 240-247 (`dt_masks_point_ellipse_t`, masks v7 layout) |
| `mask_gradient_point.inc` | `src/develop/masks.h` | `d85fafce` | 289-297 (`dt_masks_point_gradient_t`) |
| `mask_refinement.inc` | `src/develop/masks.h` | `d85fafce` | 310-319 (`dt_masks_refinement_t`, masks v7) |
| `mask_group_point.inc` | `src/develop/masks.h` | `d85fafce` | 325-342 (`dt_masks_point_group_t`, masks v7 layout) |
| `mask_roundup.inc` | `src/develop/masks.h` | `d85fafce` | 1845-1851 (`dt_masks_roundup`) |

Not extracted: the flexi group fold (`masks/group.c:1001-1200`) and the blend
post-operations (`blend.c:534-590`); the first is composed in the gate from
the single-shape probes with the upstream group expressions, the second is a
documented no-op at the default parameters.

## mask path

The path geometry, its dynamic buffers and the helpers it shares with the
self-intersection scan (that scan is compiled verbatim here too; only the
Rust side stubs it until B14-1b'-2).

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `mask_path_point.inc` | `src/develop/masks.h` | `d85fafce` | 171-175 (`dt_masks_points_states_t`), 266-274 (`dt_masks_point_path_t`), 670 (`DT_INVALID_COORDINATE`) |
| `mask_dynbuf.inc` | `src/develop/masks.h` | `d85fafce` | 551-557 (float-buffer struct), 1497-1709 (API through `dt_masks_dynbuf_free`; `debug_print` omitted) |
| `mask_intbuf.inc` | `src/develop/masks.h` | `d85fafce` | 559-565 (int-buffer struct), 1739-1822 (API through `dt_masks_intbuf_free`) |
| `mask_feqf.inc` | `src/common/math.h` | `93c0356d` | 141-146 (`feqf`) |
| `mask_glist.inc` | `src/common/darktable.h` | `b77cc71b` | 933-946 (`g_list_shorter_than`), 954-958 (`g_list_next_wraparound`) |
| `mask_path_centroid.inc` | `src/develop/masks/path.c` | `61f2481b` | 55-91 (`_path_centroid`) |
| `mask_path_get_xy.inc` | `src/develop/masks/path.c` | `61f2481b` | 114-134 (`_path_get_XY`) |
| `mask_path_border_get_xy.inc` | `src/develop/masks/path.c` | `61f2481b` | 136-255 (`_path_border_get_XY`) |
| `mask_path_angle_2d.inc` | `src/develop/masks/path.c` | `61f2481b` | 258-272 (`angle_2d`) |
| `mask_path_is_clockwise.inc` | `src/develop/masks/path.c` | `61f2481b` | 633-654 (`_path_is_clockwise`) |
| `mask_path_fill_gaps.inc` | `src/develop/masks/path.c` | `61f2481b` | 656-714 (`_path_fill_gaps`) |
| `mask_path_fill_border_gaps.inc` | `src/develop/masks/path.c` | `61f2481b` | 716-821 (`_path_points_fill_border_gaps`) |
| `mask_path_recurs.inc` | `src/develop/masks/path.c` | `61f2481b` | 823-896 (`_smoothstep`, `_path_points_recurs`) |
| `mask_path_intersection_helpers.inc` | `src/develop/masks/path.c` | `61f2481b` | 899-1123 (`_dist_squared_2d` through `_check_cutable`) |
| `mask_path_nb_wctrl.inc` | `src/develop/masks/path.c` | `61f2481b` | 1126-1132 (`_nb_wctrl_points`) |
| `mask_path_self_intersection.inc` | `src/develop/masks/path.c` | `61f2481b` | 1134-1432 (`_path_find_self_intersection`) |
| `mask_path_pts_border.inc` | `src/develop/masks/path.c` | `61f2481b` | 1434-1937 (`_path_get_pts_border`) |
| `mask_path_bounding_box.inc` | `src/develop/masks/path.c` | `61f2481b` | 4881-4926 (`_path_bounding_box_raw`) |
| `mask_path_crop_roi.inc` | `src/develop/masks/path.c` | `61f2481b` | 5271-5428 (`_path_crop_to_roi`, header comment included) |
| `mask_path_falloff_roi.inc` | `src/develop/masks/path.c` | `61f2481b` | 5430-5462 (`_path_falloff_roi`, header comment included) |
| `mask_path_get_mask_roi.inc` | `src/develop/masks/path.c` | `61f2481b` | 5464-5826 (`_path_get_mask_roi`, header comment included) |

## mask group (flexi fold)

The flexi group's seven per-pixel fold operators, its in-place first-member
fold, and the two imagebuf tail helpers the group's finishing settings use
(`dt_iop_image_fill`, `:273-313`, is already carried byte-for-byte as
`highlights_fill.inc` from the same pin, so it is not repeated here).

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `mask_group_maximum.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 643-667 (`dt_masks_combine_maximum`) |
| `mask_group_minimum.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 669-693 (`dt_masks_combine_minimum`) |
| `mask_group_both_positive.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 695-700 (`both_positive`, `static inline`) |
| `mask_group_difference.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 702-726 (`dt_masks_combine_difference`) |
| `mask_group_sum.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 728-752 (`dt_masks_combine_sum`) |
| `mask_group_exclusion.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 754-785 (`dt_masks_combine_exclusion`) |
| `mask_group_product.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 905-932 (`dt_masks_combine_product`) |
| `mask_group_screen.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 935-964 (`dt_masks_combine_screen`, header comment included) |
| `mask_group_fold_first.inc` | `src/develop/masks/group.c` | `7cff2f2c` | 967-991 (`_fold_first_maximum`, `static`; wrapper in `csrc/mask_group_tu.c`) |
| `mask_image_invert.inc` | `src/common/imagebuf.c` | `0791c030` | 399-425 (`dt_iop_image_invert`) |
| `mask_image_mul_const.inc` | `src/common/imagebuf.c` | `0791c030` | 427-453 (`dt_iop_image_mul_const`) |

## blendif Lab parametric mask (B14-1c-c-1)

The parametric member's Lab make-mask, its per-channel response and the
processed parameter blocks, plus the two link-only fragments `_blendif_lch` /
`dt_Lab_2_LCH` (compiled so the TU links; not transcribed or probed: this
wave refuses an active C or h channel) and the enum / macro surface the
fragments read. `blendif_lab.c:19-27`'s file-top `#pragma GCC
optimize(... "fast-math" ...)` is not extracted; the verbatim build already
passes `-fno-fast-math -ffp-contract=off`.

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `blendif_process_parameters.inc` | `src/develop/blend.c` | `d241317e` | 162-217 (`dt_develop_blendif_process_parameters`) |
| `blendif_lab_factor.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 60-92 (`_blendif_compute_factor`) |
| `blendif_lab_l.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 94-105 (`_blendif_lab_l`) |
| `blendif_lab_a.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 107-118 (`_blendif_lab_a`) |
| `blendif_lab_b.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 120-131 (`_blendif_lab_b`) |
| `blendif_lab_lch.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 133-150 (`_blendif_lch`, link-only) |
| `blendif_lab_combine_channels.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 152-189 (`_blendif_combine_channels`) |
| `blendif_lab_make_mask.inc` | `src/develop/blends/blendif_lab.c` | `72e387ad` | 191-324 (`dt_develop_blendif_lab_make_mask`) |
| `blendif_lab_to_lch.inc` | `src/common/colorspaces_inline_conversions.h` | `bb8028c4` | 689-702 (`dt_Lab_2_LCH`, link-only) |
| `blendif_clamp_simd.inc` | `src/develop/openmp_maths.h` | `5db7b3ac` | 83-87 (`clamp_simd`) |
| `blendif_mask_modes.inc` | `src/develop/blend.h` | `f96a17de` | 41-48 (colorspace enum), 99-121 (mask mode + combine enums), 886 (`DEVELOP_BLENDIF_PARAMETER_ITEMS`) |

`dt_iop_image_fill` / `dt_iop_image_mul_const` are declared, not re-extracted:
they already live in `highlights_tu.c` / `mask_group_tu.c` at the same pin.
`csrc/blendif_lab_tu.c` carries the glue: `DT_BLENDIF_LAB_CH`, `M_SQRT2_F`,
`DT_ALIGNED_ARRAY`, the arm64 no-op `dt_mm_*_flush_zero` stubs
(`src/common/darktable.h:1160-1181`), and the three `oracle_blendif_*` wrappers.
