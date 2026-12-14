// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::expect_used, clippy::panic)] // Build scripts report failure via panic/expect; that is cargo's normal build-error path.
//! Compiles the oracle static libs: verbatim upstream C plus the chain/stub
//! glue (C11), and the CFA shift wrapper (C++17). Optimizer on, FP contract
//! off, no fast math — the oracle must compute what upstream computes.

// Glue the crate authors: warnings stay on (anything here is ours to fix).
const GLUE_SOURCES: &[&str] = &[
    "csrc/chain.c",
    "csrc/rawprepare_glue.c",
    "csrc/hotpixels_glue.c",
    "csrc/temperature_glue.c",
    "csrc/highlights_glue.c",
    "csrc/demosaic_glue.c",
    "csrc/colorin_glue.c",
    "csrc/gaussian_glue.c",
    "csrc/cacorrect_glue.c",
    "csrc/cacorrectrgb_glue.c",
    "stubs/stubs.c",
];

// Translation units that are mostly verbatim upstream bytes: warnings off
// (`-w`), since the flagged lines cannot be edited. The shim header they
// include still compiles with warnings on via the glue build above.
const VERBATIM_TUS: &[&str] = &[
    "csrc/predicates_tu.c",
    "csrc/rawprepare_tu.c",
    "csrc/hotpixels_tu.c",
    "csrc/temperature_tu.c",
    "csrc/highlights_tu.c",
    "csrc/demosaic_tu.c",
    "csrc/colorin_tu.c",
    "csrc/colorout_tu.c",
    "csrc/gamma_tu.c",
    "csrc/colorspaces_tu.c",
    "csrc/iop_profile_tu.c",
    "csrc/finalscale_tu.c",
    "csrc/dither_tu.c",
    "csrc/overexposed_tu.c",
    "csrc/gaussian_tu.c",
    "csrc/cacorrect_tu.c",
    "csrc/cacorrectrgb_tu.c",
    "csrc/exposure_tu.c",
    "csrc/tiling_tu.c",
    "csrc/flip_tu.c",
    "csrc/cropgeom_tu.c",
    "csrc/ashift_tu.c",
    "csrc/dims_tu.c",
    "csrc/curves_tu.c",
    "csrc/rgbcurve_tu.c",
    "csrc/rgblevels_tu.c",
    "csrc/tonecurve_tu.c",
    "csrc/blend_tu.c",
    "csrc/blend_params_tu.c",
    "csrc/mask_tu.c",
    "csrc/mask_path_tu.c",
    "csrc/mask_group_tu.c",
    "csrc/blendif_lab_tu.c",
];

const UPSTREAM_SOURCES: &[&str] = &[
    "upstream/demosaic_alloc.inc",
    "upstream/demosaic_basics.inc",
    "upstream/demosaic_commit.inc",
    "upstream/demosaic_defaults.inc",
    "upstream/demosaic_fcn.inc",
    "upstream/demosaic_fullscale.inc",
    "upstream/demosaic_gainmap.inc",
    "upstream/demosaic_imagealloc.inc",
    "upstream/demosaic_math.inc",
    "upstream/demosaic_monopred.inc",
    "upstream/demosaic_passthrough.inc",
    "upstream/demosaic_pipe.inc",
    "upstream/demosaic_pipepred.inc",
    "upstream/demosaic_ppg.inc",
    "upstream/demosaic_process.inc",
    "upstream/demosaic_rcd.inc",
    "upstream/demosaic_rcddefs.inc",
    "upstream/demosaic_methodstr.inc",
    "upstream/demosaic_roi.inc",
    "upstream/demosaic_simd.inc",
    "upstream/demosaic_tiling.inc",
    "upstream/demosaic_types.inc",
    "upstream/colorin_commit_hsm.inc",
    "upstream/colorin_data.inc",
    "upstream/colorin_desc.inc",
    "upstream/colorin_hsm.inc",
    "upstream/colorin_pipe.inc",
    "upstream/colorin_process.inc",
    "upstream/colorin_tonecurve.inc",
    "upstream/colorin_types.inc",
    "upstream/colorspaces_apply.inc",
    "upstream/colorspaces_const.inc",
    "upstream/colorspaces_create.inc",
    "upstream/colorspaces_dtprofiles.inc",
    "upstream/colorspaces_equal.inc",
    "upstream/colorspaces_hdr.inc",
    "upstream/colorspaces_hsv.inc",
    "upstream/colorspaces_labprofile.inc",
    "upstream/colorspaces_matrix.inc",
    "upstream/colorspaces_primaries.inc",
    "upstream/colorspaces_profiles_io.inc",
    "upstream/colorspaces_prophoto.inc",
    "upstream/colorspaces_registry.inc",
    "upstream/colorspaces_stdprofiles.inc",
    "upstream/colorspaces_xyzlin.inc",
    "upstream/colorspaces_xy.inc",
    "upstream/colorspaces_xyzmatrix.inc",
    "upstream/copy_pixel.inc",
    "upstream/estimate_exp.inc",
    "upstream/iopprofile_init.inc",
    "upstream/iopprofile_inline.inc",
    "upstream/iopprofile_list.inc",
    "upstream/iopprofile_statics.inc",
    "upstream/iopprofile_unbounded.inc",
    "upstream/iopprofile_workpipe.inc",
    "upstream/mat3inverse.inc",
    "upstream/mixf.inc",
    "upstream/colorout_build.inc",
    "upstream/colorout_data.inc",
    "upstream/colorout_defs.inc",
    "upstream/colorout_desc.inc",
    "upstream/colorout_lerp.inc",
    "upstream/colorout_process.inc",
    "upstream/colorout_tooutput.inc",
    "upstream/colorout_types.inc",
    "upstream/colorout_unbounded.inc",
    "upstream/gamma_copy.inc",
    "upstream/gamma_desc.inc",
    "upstream/gamma_types.inc",
    "upstream/iop_colorspace_name.inc",
    "upstream/iop_instance_id.inc",
    "upstream/iopprofile_hdr.inc",
    "upstream/iopprofile_lcms2.inc",
    "upstream/iopprofile_lcms2rgb.inc",
    "upstream/iopprofile_matrix.inc",
    "upstream/iopprofile_matrixdispatch.inc",
    "upstream/iopprofile_rgb2rgb.inc",
    "upstream/iopprofile_transform.inc",
    "upstream/padded_matrix.inc",
    "upstream/pipe_final_pred.inc",
    "upstream/processed_max.inc",
    "upstream/strlcpy_fixed.inc",
    "upstream/sum3f.inc",
    "upstream/vector_ops.inc",
    "upstream/wb_correction.inc",
    "upstream/wb_late.inc",
    "upstream/demosaic_variance.inc",
    "upstream/dng_gainmap_struct.inc",
    "upstream/highlights_alloc.inc",
    "upstream/highlights_clip.inc",
    "upstream/highlights_commit.inc",
    "upstream/highlights_copy.inc",
    "upstream/highlights_distance.inc",
    "upstream/highlights_distance_h.inc",
    "upstream/highlights_fast_pred.inc",
    "upstream/highlights_fcn.inc",
    "upstream/highlights_fill.inc",
    "upstream/highlights_gauss.inc",
    "upstream/highlights_hash.inc",
    "upstream/highlights_inpaint.inc",
    "upstream/highlights_lch.inc",
    "upstream/highlights_bilinear.inc",
    "upstream/highlights_boxfilters.inc",
    "upstream/highlights_boxmean.inc",
    "upstream/highlights_boxmean_tpl.inc",
    "upstream/highlights_bspline.inc",
    "upstream/highlights_ds.inc",
    "upstream/highlights_dwt.inc",
    "upstream/highlights_imgbuf.inc",
    "upstream/highlights_laplacian.inc",
    "upstream/highlights_noise.inc",
    "upstream/highlights_thread.inc",
    "upstream/highlights_magics.inc",
    "upstream/highlights_math.inc",
    "upstream/highlights_opposed.inc",
    "upstream/highlights_pipe.inc",
    "upstream/highlights_poisson.inc",
    "upstream/highlights_process.inc",
    "upstream/highlights_refavg.inc",
    "upstream/highlights_roi.inc",
    "upstream/highlights_segbased.inc",
    "upstream/highlights_segcand.inc",
    "upstream/highlights_segmentation.inc",
    "upstream/highlights_segmath.inc",
    "upstream/highlights_simd.inc",
    "upstream/highlights_types.inc",
    "upstream/highlights_wb_correction.inc",
    "upstream/highlights_wb_late.inc",
    "upstream/hotpixels_bayer.inc",
    "upstream/hotpixels_commit.inc",
    "upstream/hotpixels_defaults.inc",
    "upstream/hotpixels_fcn.inc",
    "upstream/hotpixels_mono.inc",
    "upstream/hotpixels_pipe.inc",
    "upstream/hotpixels_process.inc",
    "upstream/hotpixels_types.inc",
    "upstream/hotpixels_xtrans.inc",
    "upstream/image_predicates.inc",
    "upstream/pipe_predicates.inc",
    "upstream/pipe_type_enum.inc",
    "upstream/piece_cfa.inc",
    "upstream/rawprepare_cfa.inc",
    "upstream/rawprepare_commit.inc",
    "upstream/rawprepare_crop.inc",
    "upstream/rawprepare_defaults.inc",
    "upstream/rawprepare_gainmaps.inc",
    "upstream/rawprepare_normalized.inc",
    "upstream/rawprepare_pipe.inc",
    "upstream/rawprepare_process.inc",
    "upstream/rawprepare_rawcrops.inc",
    "upstream/rawprepare_roi.inc",
    "upstream/rawprepare_types.inc",
    "upstream/rawspeed_crop.inc",
    "upstream/shift_dcraw.inc",
    "upstream/temperature_array.inc",
    "upstream/temperature_cie_tables.inc",
    "upstream/temperature_coeffs.inc",
    "upstream/temperature_colormatrix.inc",
    "upstream/temperature_commit.inc",
    "upstream/temperature_convert.inc",
    "upstream/temperature_d65.inc",
    "upstream/temperature_defs.inc",
    "upstream/temperature_equal_chroma.inc",
    "upstream/temperature_fcn.inc",
    "upstream/temperature_feqf.inc",
    "upstream/temperature_ignore.inc",
    "upstream/temperature_isnormal.inc",
    "upstream/temperature_matrices.inc",
    "upstream/temperature_matrix_pred.inc",
    "upstream/temperature_pipe.inc",
    "upstream/temperature_preview_pred.inc",
    "upstream/temperature_process.inc",
    "upstream/temperature_simd.inc",
    "upstream/temperature_spectrum.inc",
    "upstream/temperature_types.inc",
    "upstream/temperature_wb_neutral.inc",
    "upstream/temperature_wb_struct.inc",
    "upstream/alloc_align_float.inc",
    "upstream/clip_zoom.inc",
    "upstream/dither_commit.inc",
    "upstream/dither_fs.inc",
    "upstream/dither_math.inc",
    "upstream/dither_parameters.inc",
    "upstream/dither_poster_levels.inc",
    "upstream/dither_posterize.inc",
    "upstream/dither_pipe.inc",
    "upstream/dither_process.inc",
    "upstream/dither_quant.inc",
    "upstream/dither_random.inc",
    "upstream/dither_types.inc",
    "upstream/finalscale_commit.inc",
    "upstream/finalscale_factor.inc",
    "upstream/finalscale_gui.inc",
    "upstream/finalscale_pipe.inc",
    "upstream/finalscale_process.inc",
    "upstream/finalscale_roi.inc",
    "upstream/finalscale_types.inc",
    "upstream/imageio_levels.inc",
    "upstream/interpolation_border.inc",
    "upstream/interpolation_clip.inc",
    "upstream/interpolation_kernels.inc",
    "upstream/interpolation_maketaps.inc",
    "upstream/interpolation_mirror.inc",
    "upstream/interpolation_new.inc",
    "upstream/interpolation_pixel4c.inc",
    "upstream/interpolation_plan.inc",
    "upstream/interpolation_resample.inc",
    "upstream/interpolation_show.inc",
    "upstream/interpolation_table.inc",
    "upstream/interpolation_types.inc",
    "upstream/pipe_canvas_pred.inc",
    "upstream/tea.inc",
    "upstream/vector_sin.inc",
    "upstream/alloc1_align_type.inc",
    "upstream/colorspaces_encoding.inc",
    "upstream/iopprofile_current.inc",
    "upstream/iopprofile_matrixrgb.inc",
    "upstream/iopprofile_outpipe.inc",
    "upstream/iopprofile_pipeget.inc",
    "upstream/iopprofile_rgb.inc",
    "upstream/overexposed_colors.inc",
    "upstream/overexposed_commit.inc",
    "upstream/overexposed_desc.inc",
    "upstream/overexposed_devtypes.inc",
    "upstream/overexposed_process.inc",
    "upstream/overexposed_tiling.inc",
    "upstream/gaussian_types.inc",
    "upstream/gaussian_params.inc",
    "upstream/gaussian_init.inc",
    "upstream/gaussian_blur.inc",
    "upstream/gaussian_blur4c.inc",
    "upstream/gaussian_free.inc",
    "upstream/gaussian_clampf.inc",
    "upstream/cacorrect_types.inc",
    "upstream/cacorrect_lineq.inc",
    "upstream/cacorrect_process.inc",
    "upstream/cacorrect_roi.inc",
    "upstream/cacorrect_defaults.inc",
    "upstream/cacorrect_commit.inc",
    "upstream/cacorrect_pipe.inc",
    "upstream/cacorrect_median9.inc",
    "upstream/cacorrect_scaled_copy.inc",
    "upstream/cacorrect_bayer_pred.inc",
    "upstream/cacorrectrgb_types.inc",
    "upstream/cacorrectrgb_fcn.inc",
    "upstream/cacorrectrgb_process.inc",
    "upstream/cacorrectrgb_tiling.inc",
    "upstream/cacorrectrgb_defaults.inc",
    "upstream/exposure_types.inc",
    "upstream/exposure_defaults.inc",
    "upstream/exposure_histprep.inc",
    "upstream/exposure_ev.inc",
    "upstream/exposure_setup.inc",
    "upstream/exposure_process.inc",
    "upstream/exposure_bias.inc",
    "upstream/exposure_commit.inc",
    "upstream/exposure_pipe.inc",
    "upstream/exposure_histogram.inc",
    "upstream/exposure_linear.inc",
    "upstream/exposure_hist_types.inc",
    "upstream/exposure_hist_roi.inc",
    "upstream/exposure_exif_sentinel.inc",
    "upstream/exposure_sqrt2.inc",
    "upstream/interpolation_compute_sample.inc",
    "upstream/lens_types.inc",
    "upstream/lens_helpers.inc",
    "upstream/lens_modifier.inc",
    "upstream/lens_autoscale.inc",
    "upstream/lens_grid.inc",
    "upstream/lens_process.inc",
    "upstream/lens_tiling_lf.inc",
    "upstream/lens_distort.inc",
    "upstream/lens_backtransform.inc",
    "upstream/lens_distort_mask.inc",
    "upstream/lens_modroi.inc",
    "upstream/lens_commit_lf.inc",
    "upstream/lens_vignette.inc",
    "upstream/lens_commit_vig.inc",
    "upstream/lens_tiling_vg.inc",
    "upstream/lens_modroi_vg.inc",
    "upstream/lens_process_dispatch.inc",
    "upstream/lens_dispatch.inc",
    "upstream/lens_commit.inc",
    "upstream/lens_pipe.inc",
    "upstream/lens_sanitize.inc",
    "upstream/lens_defaults.inc",
    "upstream/lens_hypot.inc",
    "upstream/lens_strlcpy.inc",
    "upstream/tiling_reserve.inc",
    "upstream/tiling_align.inc",
    "upstream/tiling_maximum.inc",
    "upstream/tiling_nm.inc",
    "upstream/tiling_nm_fit.inc",
    "upstream/tiling_fit.inc",
    "upstream/tiling_ptp.inc",
    "upstream/tiling_roi.inc",
    "upstream/tiling_dispatch.inc",
    "upstream/tiling_callback.inc",
    "upstream/tiling_bpp.inc",
    "upstream/flip_types.inc",
    "upstream/flip_corners.inc",
    "upstream/flip_backtransform.inc",
    "upstream/flip_distort.inc",
    "upstream/flip_roi_out.inc",
    "upstream/flip_roi_in.inc",
    "upstream/flip_process.inc",
    "upstream/flip_commit.inc",
    "upstream/flip_pipe.inc",
    "upstream/flip_buffers.inc",
    "upstream/flip_orientation.inc",
    "upstream/cropgeom_types.inc",
    "upstream/cropgeom_reduce.inc",
    "upstream/cropgeom_offset.inc",
    "upstream/cropgeom_distort.inc",
    "upstream/cropgeom_roi_out.inc",
    "upstream/cropgeom_roi_in.inc",
    "upstream/cropgeom_process.inc",
    "upstream/cropgeom_commit.inc",
    "upstream/cropgeom_pipe.inc",
    "upstream/cropgeom_sensor.inc",
    "upstream/ashift_types.inc",
    "upstream/ashift_math.inc",
    "upstream/ashift_fma.inc",
    "upstream/ashift_homography.inc",
    "upstream/ashift_neutral.inc",
    "upstream/ashift_distort.inc",
    "upstream/ashift_roi.inc",
    "upstream/ashift_process.inc",
    "upstream/ashift_commit.inc",
    "upstream/ashift_defaults.inc",
    "upstream/ashift_pipe.inc",
    "upstream/dims_get.inc",
    "upstream/dims_skip.inc",
    "upstream/curve_tools_header.inc",
    "upstream/curve_tools_solve.inc",
    "upstream/curve_tools_cubic.inc",
    "upstream/curve_tools_monotone.inc",
    "upstream/curve_tools_catmull.inc",
    "upstream/curve_tools_dispatch.inc",
    "upstream/curve_tools_hermite_val.inc",
    "upstream/curve_tools_cubic_val.inc",
    "upstream/curve_tools_sample.inc",
    "upstream/draw_curve_struct.inc",
    "upstream/draw_curve_life.inc",
    "upstream/draw_curve_points.inc",
    "upstream/draw_curve_calc.inc",
    "upstream/rgb_norms.inc",
    "upstream/iopprofile_luminance.inc",
    "upstream/colorspaces_luminance.inc",
    "upstream/iopprofile_uncompensate.inc",
    "upstream/iopprofile_compensate.inc",
    "upstream/rgbcurve_params.inc",
    "upstream/rgbcurve_data.inc",
    "upstream/rgbcurve_nodes.inc",
    "upstream/rgbcurve_init.inc",
    "upstream/rgbcurve_lut.inc",
    "upstream/rgbcurve_commit.inc",
    "upstream/rgbcurve_process.inc",
    "upstream/rgblevels_params.inc",
    "upstream/rgblevels_data.inc",
    "upstream/rgblevels_compute.inc",
    "upstream/rgblevels_commit.inc",
    "upstream/rgblevels_init.inc",
    "upstream/rgblevels_process.inc",
    "upstream/tonecurve_params.inc",
    "upstream/tonecurve_data.inc",
    "upstream/tonecurve_legacy.inc",
    "upstream/tonecurve_process.inc",
    "upstream/tonecurve_nodes.inc",
    "upstream/tonecurve_commit.inc",
    "upstream/tonecurve_initpipe.inc",
    "upstream/tonecurve_init.inc",
    "upstream/tonecurve_prophoto.inc",
    "upstream/blend_rgb_normal_unbounded.inc",
    "upstream/blend_lab_normal_unbounded.inc",
    "upstream/blend_lab_scale.inc",
    "upstream/blend_rgb_normal_bounded.inc",
    "upstream/blend_rgb_lighten.inc",
    "upstream/blend_rgb_darken.inc",
    "upstream/blend_rgb_multiply.inc",
    "upstream/blend_rgb_average.inc",
    "upstream/blend_rgb_add.inc",
    "upstream/blend_rgb_subtract.inc",
    "upstream/blend_rgb_difference.inc",
    "upstream/blend_rgb_screen.inc",
    "upstream/blend_rgb_overlay.inc",
    "upstream/blend_rgb_softlight.inc",
    "upstream/blend_lab_normal_bounded.inc",
    "upstream/blend_lab_lighten.inc",
    "upstream/blend_lab_darken.inc",
    "upstream/blend_lab_multiply.inc",
    "upstream/blend_lab_average.inc",
    "upstream/blend_lab_add.inc",
    "upstream/blend_lab_subtract.inc",
    "upstream/blend_lab_difference2.inc",
    "upstream/blend_lab_screen.inc",
    "upstream/blend_lab_overlay.inc",
    "upstream/blend_lab_softlight.inc",
    "upstream/blendif_lab_clamp.inc",
    "upstream/blend_max3f.inc",
    "upstream/blend_mode_enum.inc",
    "upstream/blend_version.inc",
    "upstream/blend_blendif_channels.inc",
    "upstream/blend_params_struct.inc",
    "upstream/blend_parametric_point.inc",
    "upstream/blend_mask_id_type.inc",
    "upstream/blend_operation_type.inc",
    "upstream/mask_rawprepare_transform.inc",
    "upstream/mask_rawprepare_backtransform.inc",
    "upstream/mask_circle_roi.inc",
    "upstream/mask_ellipse_fill.inc",
    "upstream/mask_ellipse_roi.inc",
    "upstream/mask_gradient_lookup.inc",
    "upstream/mask_gradient_roi.inc",
    "upstream/mask_clip.inc",
    "upstream/mask_isnormal.inc",
    "upstream/mask_sqf.inc",
    "upstream/mask_fast_hypot.inc",
    "upstream/mask_deg2rad.inc",
    "upstream/mask_gradient_state.inc",
    "upstream/mask_ellipse_flags.inc",
    "upstream/mask_circle_point.inc",
    "upstream/mask_ellipse_point.inc",
    "upstream/mask_path_point.inc",
    "upstream/mask_dynbuf.inc",
    "upstream/mask_intbuf.inc",
    "upstream/mask_feqf.inc",
    "upstream/mask_glist.inc",
    "upstream/mask_path_centroid.inc",
    "upstream/mask_path_get_xy.inc",
    "upstream/mask_path_angle_2d.inc",
    "upstream/mask_path_border_get_xy.inc",
    "upstream/mask_path_is_clockwise.inc",
    "upstream/mask_path_fill_gaps.inc",
    "upstream/mask_path_fill_border_gaps.inc",
    "upstream/mask_path_recurs.inc",
    "upstream/mask_path_intersection_helpers.inc",
    "upstream/mask_path_nb_wctrl.inc",
    "upstream/mask_path_self_intersection.inc",
    "upstream/mask_path_pts_border.inc",
    "upstream/mask_gradient_point.inc",
    "upstream/mask_refinement.inc",
    "upstream/mask_group_point.inc",
    "upstream/mask_roundup.inc",
    "upstream/mask_group_maximum.inc",
    "upstream/mask_group_minimum.inc",
    "upstream/mask_group_both_positive.inc",
    "upstream/mask_group_difference.inc",
    "upstream/mask_group_sum.inc",
    "upstream/mask_group_exclusion.inc",
    "upstream/mask_group_product.inc",
    "upstream/mask_group_screen.inc",
    "upstream/mask_group_fold_first.inc",
    "upstream/mask_image_invert.inc",
    "upstream/mask_image_mul_const.inc",
    "upstream/blendif_process_parameters.inc",
    "upstream/blendif_lab_factor.inc",
    "upstream/blendif_lab_l.inc",
    "upstream/blendif_lab_a.inc",
    "upstream/blendif_lab_b.inc",
    "upstream/blendif_lab_lch.inc",
    "upstream/blendif_lab_combine_channels.inc",
    "upstream/blendif_lab_make_mask.inc",
    "upstream/blendif_lab_to_lch.inc",
    "upstream/blendif_clamp_simd.inc",
    "upstream/blendif_mask_modes.inc",
];

fn main() {
    // Not a `cfg!` test: a build script is compiled for the host, while the C
    // deps must match the crate's target, so ask cargo for the target OS.
    let macos = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");
    // glibc hides the POSIX declarations (`pthread_rwlock_t`,
    // `posix_memalign`) under strict ISO mode; upstream is built by CMake with
    // its default GNU extensions, so non-Apple targets follow that.
    let c_std = if macos { "c11" } else { "gnu11" };
    // Homebrew's lcms2 keg header is macOS-only; elsewhere lcms2 is a system
    // library whose headers are on the default include path.
    let mut includes = vec!["upstream", "stubs", "csrc"];
    if macos {
        includes.push("/opt/homebrew/opt/lcms2/include");
    }

    // B8-3b: link lines do NOT propagate from the seat (only `-L` arrives:
    // the first lens_oracle link dangled every lf C++ symbol), so this
    // build script re-emits them below. The header dir must resolve (the
    // lens TU includes `<lensfun/lensfun.h>` from it).
    let lf_include = std::env::var("DEP_LENSFUN_INCLUDE").expect("B8-0: DEP_LENSFUN_INCLUDE unset");
    assert!(
        std::path::Path::new(&lf_include)
            .join("lensfun")
            .join("lensfun.h")
            .is_file(),
        "B8-0: lensfun.h missing under DEP_LENSFUN_INCLUDE={lf_include}"
    );
    // The seat's `links` metadata reaches us as env, but its `rustc-link-lib`
    // lines do not propagate to this crate's targets (only `-L` arrives: the
    // first lens_oracle link dangled every lf C++ symbol), so re-emit them
    // here. The lib dir is the `lib/` sibling of the emitted include dir, a
    // layout the seat's build script owns; glib is a Homebrew keg on macOS and
    // a system library elsewhere. Harmless if cargo ever propagates the seat's
    // own lines too (the linker dedupes `-l` flags).
    let lf_lib = std::path::Path::new(&lf_include)
        .parent()
        .expect("DEP_LENSFUN_INCLUDE has a parent dir")
        .join("lib");
    assert!(
        lf_lib.join("liblensfun.a").is_file(),
        "B8-3: liblensfun.a missing under {}",
        lf_lib.display()
    );
    println!("cargo:rustc-link-search=native={}", lf_lib.display());
    println!("cargo:rustc-link-lib=static=lensfun");
    if macos {
        // glib from a Homebrew keg; the system copy is on the default path.
        println!("cargo:rustc-link-search=native=/opt/homebrew/opt/glib/lib");
    }
    println!("cargo:rustc-link-lib=dylib=glib-2.0");
    println!("cargo:rerun-if-env-changed=DEP_LENSFUN_INCLUDE");
    cc::Build::new()
        .std(c_std)
        .opt_level(2)
        .flag("-ffp-contract=off")
        .flag("-fno-fast-math")
        // B8-3b: uninitialized stack reads as zero (README "Uninitialized
        // memory reads as zero"), so upstream's uninitialized reads give a
        // deterministic reference instead of stack garbage.
        .flag("-ftrivial-auto-var-init=zero")
        .includes(&includes)
        .files(GLUE_SOURCES)
        .compile("lightamer_oracle_glue");
    cc::Build::new()
        .std(c_std)
        .opt_level(2)
        .flag("-ffp-contract=off")
        .flag("-fno-fast-math")
        // B8-3b: same zero-init rule as the glue build (see above).
        .flag("-ftrivial-auto-var-init=zero")
        .flag("-w")
        // Release assert policy, like upstream's own Release builds: the
        // X-Trans inpaint leg legitimately reaches `roff[f0][f0]` (uniform
        // diagonal neighborhood) and sails through with the unit ratio, so a
        // debug-assert build would abort where upstream computes.
        .define("NDEBUG", None)
        .includes(&includes)
        .files(VERBATIM_TUS)
        .compile("lightamer_oracle_verbatim");
    // The lens TU also needs the seat's generated header dir.
    let mut cpp_includes = includes.clone();
    cpp_includes.push(lf_include.as_str());
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .opt_level(2)
        .flag("-ffp-contract=off")
        .flag("-fno-fast-math")
        // B8-3b: same zero-init rule as the glue build (see above).
        .flag("-ftrivial-auto-var-init=zero")
        .flag("-w") // verbatim rawspeed bytes (shift_dcraw.inc), same policy
        .includes(&cpp_includes)
        .file("csrc/crop_tu.cpp")
        .file("csrc/boxmean_tu.cpp")
        .file("csrc/lens_tu.cpp")
        .compile("lightamer_oracle_cpp");
    // System lcms2: the temperature spectrum calls `cmsWhitePointFromTemp`
    // (same library the `lcms2` Rust crate links dynamically, so both sides
    // compute it identically). macOS takes it from a Homebrew keg; elsewhere
    // the system copy is on the linker's default path.
    if macos {
        println!("cargo:rustc-link-search=native=/opt/homebrew/opt/lcms2/lib");
    }
    println!("cargo:rustc-link-lib=dylib=lcms2");
    for source in GLUE_SOURCES
        .iter()
        .chain(VERBATIM_TUS)
        .chain(UPSTREAM_SOURCES)
        .chain(
            [
                "csrc/crop_tu.cpp",
                "csrc/boxmean_tu.cpp",
                "csrc/lens_tu.cpp",
                "csrc/curves_decls.h",
                "csrc/oracle_abi.h",
                "csrc/mask_shim.h",
                "stubs/dt_shim.h",
            ]
            .iter(),
        )
    {
        println!("cargo:rerun-if-changed={source}");
    }
}
