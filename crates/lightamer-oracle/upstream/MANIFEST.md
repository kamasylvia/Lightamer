# upstream/ MANIFEST — verbatim fragment provenance

Each file below is byte-for-byte lines from the pinned source, extracted by
`../tools/extract.sh` (`<module> [--check]`). Ranges are 1-based inclusive
source lines; concatenated ranges join at line boundaries.

Darktable pins: `rawprepare` + `hotpixels` + `temperature` at `679d594f5d`,
`highlights` still at `release-5.7.0` (it moves in UP1-c; waiting fragments
carry `pending=<wave>` in `../tools/extract.sh`, enforced by `--pincheck`).
rawspeed rev: `0c16fee7772594e98897bded01fc31bc3409b4cb` (workspace
`external/rawspeed` submodule).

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
| `image_predicates.inc` | `src/common/image.c` | `f6f2e34e` | 178-181 (`dt_image_is_raw`), 188-192 (`dt_image_is_mono_sraw`), 267-270 (`dt_image_is_rawprepare_supported`) |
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
| `piece_cfa.inc` | `src/develop/pixelpipe_hb.c` | `ee2e1eab` | 1682-1697 (`dt_dev_prepare_piece_cfa`) |
| `pipe_predicates.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 369-380 (`dt_pipe_is_full/thumb/export`) |
| `pipe_type_enum.inc` | `src/develop/pixelpipe.h` | `e0dce537` | 41-57 (`dt_dev_pixelpipe_type_t`) — still at `release-5.7.0` (`pending=UP1-c`): shared with temperature/highlights, whose text was reformatted upstream; moves when the last consumer does |

Deliberately not extracted for hotpixels: GUI functions (`gui_init`/
`gui_update`/`draw`), the OpenCL path (`process_cl`, `init_global`/
`cleanup_global`, the global-data struct), `name`/`description`/
`default_group`/`flags`/`default_colorspace` (metadata, not pixels; the
chain's colorspace gate covers what `dt_dev_prepare_piece_cfa` needs).

## temperature

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `temperature_defs.inc` | `src/iop/temperature.c` | `f99d70da` | 47-62 (temp/tint limits, preset tags; `D65_LATE` removed) |
| `temperature_types.inc` | `src/iop/temperature.c` | `f99d70da` | 66-74 (params struct, now with `late_correction`), 76-98 (gui-data struct, type only: conversions name it), 100-103 (commit data struct, `preset` dropped) |
| `temperature_array.inc` | `src/iop/temperature.c` | `f99d70da` | 215-229 (params/array helpers) |
| `temperature_ignore.inc` | `src/iop/temperature.c` | `f99d70da` | 231-266 (`_ignore_missing_wb`) |
| `temperature_spectrum.inc` | `src/iop/temperature.c` | `f99d70da` | 311-433 (`spd` typedef, blackbody/daylight spectra, temp-to-XYZ) |
| `temperature_convert.inc` | `src/iop/temperature.c` | `f99d70da` | 436-532 (XYZ-temp search, xyz/temp/mul conversions) |
| `temperature_process.inc` | `src/iop/temperature.c` | `f99d70da` | 534-728 (`scaled_copy_4wide`, `_update_pipe_dsc`, `_own_coeffs`, `_params_mode`, `_wb_from_params`, `process`) |
| `temperature_commit.inc` | `src/iop/temperature.c` | `f99d70da` | 776-817 (`commit_params`) |
| `temperature_pipe.inc` | `src/iop/temperature.c` | `f99d70da` | 819-832 (`init_pipe`/`cleanup_pipe`) |
| `temperature_coeffs.inc` | `src/iop/temperature.c` | `f99d70da` | 1484-1613 (bogus daylight, matrix prep, `_find_coeffs`) |
| `temperature_fcn.inc` | `src/develop/imageop_math.h` | `5a44a62e` | 162-165 (`FC`), 203-215 (`FCNxtrans`) |
| `temperature_simd.inc` | `src/common/dttypes.h` | `c1d907c4` | 57 (`DT_ALIGNED_PIXEL`), 67 (SIMD lanes), 89-109 (channel loops) |
| `temperature_colormatrix.inc` | `src/common/dttypes.h` | `c1d907c4` | 226-254 (colormatrix validity) |
| `temperature_isnormal.inc` | `src/common/math.h` | `ff243dc6` | 114-117 (`dt_isnormal`) |
| `temperature_feqf.inc` | `src/common/math.h` | `ff243dc6` | 127-132 (`feqf`, for `_params_mode` via `dt_dev_equal_chroma`) |
| `temperature_d65.inc` | `src/common/colorspaces.h` | `3c265cc1` | 39-40 (`D65xyY`) |
| `temperature_matrices.inc` | `src/common/colorspaces.c` | `de989996` | 2637-2782 (pseudoinverse, conversion matrices) |
| `temperature_matrix_pred.inc` | `src/common/image.c` | `f6f2e34e` | 261-265 (`dt_image_is_matrix_correction_supported`) |
| `temperature_preview_pred.inc` | `src/develop/pixelpipe_hb.h` | `925780b0` | 389-392 (`dt_pipe_is_preview`; kept for the pin record, no caller left in this TU since `commit_params` dropped its preview leg) |
| `temperature_equal_chroma.inc` | `src/develop/develop.c` | `7dd6090a` | 4382-4388 (`dt_dev_equal_chroma`, for `_params_mode`) |
| `temperature_wb_neutral.inc` | `src/develop/develop.c` | `7dd6090a` | 4431-4440 (`dt_dev_wb_set_neutral`, pipe/chroma init) |
| `temperature_wb_struct.inc` | `src/develop/format.h` | `71bd682b` | 32-39 (`dt_dev_wb_t`) |
| `temperature_cie_tables.inc` | `src/external/cie_colorimetric_tables.c` | `051340d0` | 1-230 (full data tables) |

Deliberately not extracted for temperature: GUI functions and state,
`reload_defaults` (needs GUI/dev/history; callers pass explicit params and
the glue default-fill is empty), `process_cl`/`init_global`, `legacy_params`
(v4-to-v5 migration; darktable history compatibility is not required),
`dt_dev_wb_get_rgb_correction` (only new highlights/colorin read it; moves
with highlights in UP1-c), `name`/`description`/`default_group`/`flags`/
`default_colorspace` (metadata, not pixels), the `wb_presets` table (GUI
menu data; the count stub reads 0).
`src/common/colorspaces_inline_conversions.h` contributes no referenced
symbol to the extracted functions (verified by grep: the spectrum legs use
only `D65xyY`, taken above), so it stays out as a whole rather than dragging
its SSE header chain in.

## highlights

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `highlights_magics.inc` | `src/iop/highlights.c` | `01ab23ad` | 55 (per-mode clip scale) |
| `highlights_types.inc` | `src/iop/highlights.c` | `01ab23ad` | 57-102 (mode/scales/recovery/mask enums), 104-122 (params struct), 124-139 (gui-data struct, type only: `process` names it; data typedef) |
| `highlights_oppstate.inc` | `src/iop/highlights.c` | `01ab23ad` | 315-317 (opposed cache globals, reset per run) |
| `highlights_roi.inc` | `src/iop/highlights.c` | `01ab23ad` | 342-389 (`modify_roi_out`/`modify_roi_in`) |
| `highlights_clip.inc` | `src/iop/highlights.c` | `01ab23ad` | 707-757 (`process_clip`) |
| `highlights_process.inc` | `src/iop/highlights.c` | `01ab23ad` | 814-1009 (`process`) |
| `highlights_commit.inc` | `src/iop/highlights.c` | `01ab23ad` | 1011-1047 (`commit_params`) |
| `highlights_pipe.inc` | `src/iop/highlights.c` | `01ab23ad` | 1103-1112 (`init_pipe`/`cleanup_pipe`) |
| `highlights_lch.inc` | `src/iop/hlreconstruct/lch.c` | `c4853478` | 1-270 (whole file: both LCH legs) |
| `highlights_opposed.inc` | `src/iop/hlreconstruct/opposed.c` | `be7566a1` | 1-588 (whole file: opposed reconstruction; the OpenCL leg compiles out) |
| `highlights_inpaint.inc` | `src/iop/hlreconstruct/inpaint.c` | `a3ec401b` | 1-287 (whole file: both inpaint legs, run since B3-2d) |
| `highlights_refavg.inc` | `src/iop/hlreconstruct/segbased.c` | `62545f63` | 186-222 (`_calc_refavg`, opposed's only segment-file dependency) |
| `highlights_fcn.inc` | `src/develop/imageop_math.h` | `8bc306cc` | 154-172 (`FC`, channel defines, processed max/min), 195-207 (`FCNxtrans`), 210-217 (`fcol`) |
| `highlights_simd.inc` | `src/common/dttypes.h` | `f875f6a6` | 43-51 (cacheline sizes), 56-57 (align defines), 68-72 (SIMD lanes), 94-114 (channel loops), 266-274 (`max3f`/`min3f`) |
| `highlights_alloc.inc` | `src/common/darktable.h` | `e5987b8b` | 579-644 (aligned alloc family, free macro) |
| `highlights_hash.inc` | `src/common/darktable.h` | `e5987b8b` | 806-807, 809-819 (`dt_hash`; the `dt_hash_t` typedef at 808 lives in the shim, which the stubs share) |
| `highlights_aligned.inc` | `src/common/darktable.c` | `0d9d15a4` | 2353-2381 (`dt_alloc_aligned`, `dt_round_size`) |
| `highlights_copy.inc` | `src/common/imagebuf.c` | `f2621b7e` | 143-238 (`dt_iop_image_copy`, `dt_iop_copy_image_roi`) |
| `highlights_fast_pred.inc` | `src/develop/pixelpipe_hb.h` | `0c0acea0` | 268-271 (`dt_pipe_is_fast`) |
| `highlights_math.inc` | `src/common/math.h` | `689dc106` | 290-298 (`sqf`, `fcube`) |
| `highlights_ds.inc` | `src/iop/highlights.c` | `01ab23ad` | 45-47 (`DS_FACTOR`, `MAX_NUM_SCALES`) |
| `highlights_laplacian.inc` | `src/iop/hlreconstruct/laplacian.c` | `c1e17dbd` | 1-686 (CPU path: interpolate/mask, remosaic, guided laplacians, heat diffusion, wavelet driver, `process_laplacian_bayer`; the OpenCL tail compiles out) |
| `highlights_bspline.inc` | `src/common/bspline.h` | `6f70b239` | 28-52 (B-spline defines, `equivalent_sigma_at_step`), 69-139 (separable blur passes), 178-220 (`decompose_2D_Bspline`) |
| `highlights_dwt.inc` | `src/common/dwt.h` | `c8c88b45` | 78-98 (`dwt_interleave_rows`) |
| `highlights_bilinear.inc` | `src/common/fast_guided_filter.h` | `fd4efb17` | 93-152 (`interpolate_bilinear`) |
| `highlights_noise.inc` | `src/develop/noise_generator.h` | `b3451f1a` | 22-27 (noise enum), 30-66 (`splitmix32`, `rol32`, `xoshiro128plus`), 135-267 (SIMD noise legs, `dt_noise_generator_simd`) |
| `highlights_boxfilters.inc` | `src/common/box_filters.h` | `8df4d116` | 1-57 (whole header: declarations only) |
| `highlights_boxmean_tpl.inc` | `src/common/box_filters.cc` | `34f4cc9e` | 19-25 (fast-math pragma, system includes), 33-43 (`MAX_VECT`), 48-132 (moving-sum primitives), 184-387 (horizontal/vertical blur, `_box_mean`) |
| `highlights_boxmean.inc` | `src/common/box_filters.cc` | `34f4cc9e` | 603-632 (`dt_box_mean` dispatcher) |
| `highlights_imgbuf.inc` | `src/common/imagebuf.c` | `f2621b7e` | 28-140 (`dt_iop_alloc_image_buffers`) |
| `highlights_thread.inc` | `src/common/darktable.h` | `e5987b8b` | 779-786, 797-804 (thread count/number), 828-837, 847-851 (per-thread alloc), 867-868 (`dt_get_perthread`) |
| `highlights_segmentation.inc` | `src/iop/hlreconstruct/segmentation.c` | `51fb5456` | 1-664 (whole file: morphological closing, scanline floodfill, segment table) |
| `highlights_segcand.inc` | `src/iop/hlreconstruct/segbased.c` | `62545f63` | 62-184 (rebuild overview, plane defines, std-dev/weight/candidate search; `_calc_refavg` at 186-222 stays in `highlights_refavg.inc` to avoid a duplicate definition) |
| `highlights_segbased.inc` | `src/iop/hlreconstruct/segbased.c` | `62545f63` | 224-758 (gradients, rings, Poisson tail, border extend, `_process_segmentation`) |
| `highlights_distance_h.inc` | `src/common/distance_transform.h` | `bda4b16a` | 1-38 (whole header: mode enum, `DT_DISTANCE_TRANSFORM_MAX`, declaration) |
| `highlights_distance.inc` | `src/common/distance_transform.c` | `76798b44` | 59-155 (1-D pass, `dt_image_distance_transform`; the repo-relative includes stay out) |
| `highlights_gauss.inc` | `src/common/gaussian.c` | `43fc05e6` | 90-125 (9x9 coefficients), 513-585, 588-667, 669-748 (1/2/4-wide kernels; the dispatcher names all three), 750-774 (`dt_gaussian_fast_blur`) |
| `highlights_poisson.inc` | `src/develop/noise_generator.h` | `b3451f1a` | 95-108 (scalar `poisson_noise`) |
| `highlights_segmath.inc` | `src/common/math.h` | `689dc106` | 80 (`CLAMPF`), 127-132 (`feqf`), 135-138 (`sqrf`), 386-403 (fast hypot, both `__FAST_MATH__` legs), 405-412 (`scharr_gradient`) |
| `highlights_fill.inc` | `src/common/imagebuf.c` | `f2621b7e` | 269-309 (`dt_iop_image_fill`) |

Deliberately not extracted for highlights: GUI functions and state,
`reload_defaults` (needs GUI/dev/history; callers pass explicit params and
the glue default-fill is empty), `process_cl`/`init_global`/`cleanup_global`,
`legacy_params`, `distort_mask`, `tiling_callback` (the oracle never tiles),
`name`/`description`/`default_group`/`flags`/`default_colorspace` (metadata,
not pixels), `_provide_raster_mask` and `process_visualize` (mask/GUI legs;
TU-local aborting stubs stand in, unreachable by construction).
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
