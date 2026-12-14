// SPDX-License-Identifier: GPL-3.0-or-later
//! Upstream oracle: verbatim darktable module code behind a safe runner.
//!
//! The C in `csrc/` + `upstream/` compiles upstream logic (extracted
//! byte-for-byte by `tools/extract.sh`) with stub interfaces (`stubs/`).
//! This file is the only `unsafe` boundary: it mirrors the three ABI structs
//! with `#[repr(C)]`, checks every length before the call, and hands back
//! owned results. Test-only: `cargo xtask layers` refuses it as a normal
//! dependency, so it links into test binaries alone.
#![deny(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt;
use std::sync::Mutex;

// Mirrors `oracle_facts` (csrc/oracle_abi.h), field for field.
#[repr(C)]
struct CFacts {
    width: i32,
    height: i32,
    p_width: i32,
    p_height: i32,
    crop_x: i32,
    crop_y: i32,
    crop_right: i32,
    crop_bottom: i32,
    black_separate: [u16; 4],
    white_point: u32,
    filters: u32,
    xtrans: [u8; 36],
    flags: i32,
    buf_channels: u32,
    buf_datatype: i32,
    id: i32,
}

// Mirrors `oracle_roi`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CRoi {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: f32,
}

// Mirrors `oracle_dims_row` (two rois).
#[repr(C)]
#[derive(Clone, Copy)]
struct CDimsRow {
    buf_in: CRoi,
    buf_out: CRoi,
}

// Mirrors `oracle_tile` (four rois).
#[repr(C)]
#[derive(Clone, Copy)]
struct CTile {
    iroi_good: CRoi,
    oroi_good: CRoi,
    iroi_full: CRoi,
    oroi_full: CRoi,
}

const _: () = assert!(size_of::<CTile>() == 80);

// Mirrors `oracle_state_out`.
#[repr(C)]
struct CStateOut {
    enabled: i32,
    filters: u32,
    xtrans: [u8; 36],
    processed_maximum: [f32; 4],
    p_width: i32,
    p_height: i32,
    temp_enabled: i32,
    temp_coeffs: [f32; 4],
    temp_late: i32,
    temp_as_shot: [f64; 4],
    temp_d65: [f64; 4],
}

// Mirrors `oracle_temp_facts`: base facts plus white-balance facts.
#[repr(C)]
struct CTempFacts {
    base: CFacts,
    wb: [f32; 4],
    xyz_to_cam: [f32; 9],
    has_xyz: i32,
}

// Mirrors `oracle_demo_facts`: base facts plus the EXIF ISO.
#[repr(C)]
struct CDemoFacts {
    base: CFacts,
    iso: f32,
}

// Mirrors `oracle_demo_temp_facts`: temperature extras plus the EXIF ISO.
#[repr(C)]
struct CDemoTempFacts {
    base: CFacts,
    wb: [f32; 4],
    xyz_to_cam: [f32; 9],
    has_xyz: i32,
    iso: f32,
}

// The C side asserts the same sizes (chain.c `_Static_assert`).
const _: () = assert!(size_of::<CFacts>() == 100);
const _: () = assert!(size_of::<CRoi>() == 20);
const _: () = assert!(size_of::<CStateOut>() == 160);
const _: () = assert!(size_of::<CTempFacts>() == 156);
const _: () = assert!(size_of::<CDemoFacts>() == 104);
const _: () = assert!(size_of::<CDemoTempFacts>() == 160);
const _: () = assert!(size_of::<CDimsRow>() == 40);

// The chain entry points plus the params fill/read pairs. Argument
// shapes are fixed here so no caller can pass a mismatched pointer.
#[expect(unsafe_code)]
// This crate owns the oracle FFI boundary: the extern block below plus one
// documented `unsafe` block per call; every block carries a SAFETY comment
// naming the contract it upholds.
unsafe extern "C" {
    fn oracle_run(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
    ) -> c_int;
    fn oracle_roi_map(
        want_out: c_int,
        name: *const c_char,
        facts: *const CFacts,
        params: *const c_void,
        input: *const CRoi,
        output: *mut CRoi,
    ) -> c_int;
    fn oracle_defaults(name: *const c_char, facts: *const CFacts, params_out: *mut c_void)
    -> c_int;
    fn oracle_params_size(name: *const c_char) -> c_int;
    fn oracle_rawprepare_fill(
        out: *mut c_void,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        black: *const u16,
        white: u16,
        flat_field: c_int,
    );
    fn oracle_rawprepare_read(
        params: *const c_void,
        crop: *mut i32,
        black: *mut u16,
        white: *mut u16,
        flat_field: *mut c_int,
    );
    fn oracle_hotpixels_fill(
        out: *mut c_void,
        strength: f32,
        threshold: f32,
        markfixed: c_int,
        permissive: c_int,
    );
    fn oracle_run_temp(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CTempFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
    ) -> c_int;
    fn oracle_temperature_fill(
        out: *mut c_void,
        red: f32,
        green: f32,
        blue: f32,
        various: f32,
        preset: c_int,
        late_correction: c_int,
    );
    fn oracle_temperature_find_coeffs(facts: *const CTempFacts, coeffs_out: *mut f64) -> c_int;
    fn oracle_temperature_bogus(facts: *const CTempFacts, bwb_out: *mut f64) -> c_int;
    fn oracle_temperature_temp2mul(
        facts: *const CTempFacts,
        temp: f64,
        tint: f64,
        mul_out: *mut f64,
    ) -> c_int;
    fn oracle_temperature_mul2temp(
        facts: *const CTempFacts,
        red: f32,
        green: f32,
        blue: f32,
        various: f32,
        temp_out: *mut f32,
        tint_out: *mut f32,
    ) -> c_int;
    fn oracle_temperature_tint_xyz(temp: f64, tint: f64, xyz_out: *mut f64) -> c_int;
    fn oracle_colorin_fill(
        out: *mut c_void,
        profile_type: c_int,
        filename: *const c_char,
        intent: c_int,
        normalize: c_int,
        blue_mapping: c_int,
        work_type: c_int,
        filename_work: *const c_char,
        output_rgb: c_int,
    );
    fn oracle_run_color(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CColorFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
    ) -> c_int;
    fn oracle_colorspaces_add_file_profile(path: *const c_char) -> c_int;
    fn oracle_colorin_probe(
        facts: *const CColorFacts,
        params: *const c_void,
        out: *mut f32,
    ) -> c_int;
    fn oracle_colorout_fill(
        out: *mut c_void,
        profile_type: c_int,
        filename: *const c_char,
        intent: c_int,
    );
    fn oracle_gamma_fill(out: *mut c_void, gamma: f32, linear: f32);
    fn oracle_finalscale_fill(out: *mut c_void, dummy: c_int);
    fn oracle_dither_fill(out: *mut c_void, dither_type: c_int, damping: f32);
    fn oracle_resample(
        entry: c_int,
        filter: c_int,
        out: *mut f32,
        roi_out: *const CRoi,
        input: *const f32,
        roi_in: *const CRoi,
        pref: *const c_char,
    );
    fn oracle_pixel4c(
        filter: c_int,
        input: *const f32,
        out: *mut f32,
        x: f32,
        y: f32,
        width: c_int,
        height: c_int,
    );
    fn oracle_dither_run(
        dither_type: c_int,
        damping: f32,
        pipe_type: c_int,
        levels: c_int,
        input: *const f32,
        out: *mut f32,
        width: c_int,
        height: c_int,
        scale: f32,
        fast: c_int,
    ) -> c_int;
    fn oracle_finalscale_roi(
        rout: *const CRoi,
        rin: *mut CRoi,
        buf_w: c_int,
        buf_h: c_int,
        pipe_type: c_int,
        tiling: c_int,
    );
    fn oracle_finalscale_run(
        exporting: c_int,
        tiling: c_int,
        buf_w: c_int,
        buf_h: c_int,
        input: *const f32,
        out: *mut f32,
        rin: *const CRoi,
        rout: *const CRoi,
        pref: *const c_char,
    );
    fn oracle_finalscale_tiling(rin: *const CRoi, rout: *const CRoi, out5: *mut f32);
    fn oracle_gaussian_params(sigma: f32, order: c_int, out8: *mut f32);
    fn oracle_gaussian_blur(
        width: c_int,
        height: c_int,
        channels: c_int,
        max: *const f32,
        min: *const f32,
        sigma: f32,
        order: c_int,
        input: *const f32,
        out: *mut f32,
    ) -> c_int;
    fn oracle_gaussian_blur_4c(
        width: c_int,
        height: c_int,
        channels: c_int,
        max: *const f32,
        min: *const f32,
        sigma: f32,
        order: c_int,
        input: *const f32,
        out: *mut f32,
    ) -> c_int;
    fn oracle_interpolate_bilinear(
        input: *const f32,
        w_in: c_int,
        h_in: c_int,
        out: *mut f32,
        w_out: c_int,
        h_out: c_int,
        ch: c_int,
    );
    fn oracle_overexposed_run(
        mode: c_int,
        colorscheme: c_int,
        lower: f32,
        upper: f32,
        enabled: c_int,
        scope_type: c_int,
        output_type: c_int,
        pipe_type: c_int,
        input: *const f32,
        out: *mut f32,
        width: c_int,
        height: c_int,
    ) -> c_int;
    fn oracle_overexposed_tiling(rin: *const CRoi, rout: *const CRoi, out5: *mut f32);
    fn oracle_highlights_fill(
        out: *mut c_void,
        mode: c_int,
        strength: f32,
        clip: f32,
        noise_level: f32,
        iterations: c_int,
        scales: c_int,
        candidating: f32,
        combine: f32,
        recovery: c_int,
        solid_color: f32,
    );
    fn oracle_segmentize_probe(
        mask: *const u32,
        width: c_int,
        height: c_int,
        border: c_int,
        radius: c_int,
        slots: c_int,
        data_out: *mut u32,
        bbox_out: *mut c_int,
        meta_out: *mut c_int,
    ) -> c_int;
    fn oracle_run_demo(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CDemoFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
    ) -> c_int;
    fn oracle_run_demo_temp(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CDemoTempFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
    ) -> c_int;
    fn oracle_run_display(
        names: *const *const c_char,
        params_list: *const *const c_void,
        count: c_int,
        facts: *const CFacts,
        input: *const c_void,
        input_is_u16: c_int,
        rin: *const CRoi,
        output: *mut c_void,
        rout: *const CRoi,
        state: *mut CStateOut,
        pipe_type: c_int,
        planes: c_int,
        levels: c_int,
        fast: c_int,
    ) -> c_int;
    fn oracle_demosaic_fill(
        out: *mut c_void,
        green_eq: c_int,
        median_thrs: f32,
        color_smoothing: c_int,
        method: c_int,
        lmmse_refine: c_int,
        dual_thrs: f32,
        cs_radius: f32,
        cs_thrs: f32,
        cs_boost: f32,
        cs_iter: c_int,
        cs_center: f32,
        cs_enabled: c_int,
        moire_thrs: f32,
        moire_mix: f32,
        dng_gainmap: c_int,
    );
    fn oracle_cacorrect_fill(out: *mut c_void, avoidshift: c_int, iterations: c_int);
    fn oracle_cacorrect_run(
        avoidshift: c_int,
        iterations: c_int,
        pipe_type: c_int,
        fast: c_int,
        processed_maximum: *const f32,
        filters: u32,
        bayer: c_int,
        input: *const f32,
        out: *mut f32,
        width: c_int,
        height: c_int,
        scale: f32,
    ) -> c_int;
    fn oracle_cacorrect_roi_out(rin: *const CRoi, rout: *mut CRoi);
    fn oracle_cacorrect_roi_in(rout: *const CRoi, rin: *mut CRoi, buf_w: c_int, buf_h: c_int);
    fn oracle_cacorrectrgb_fill(
        out: *mut c_void,
        guide: c_int,
        radius: f32,
        strength: f32,
        mode: c_int,
        refine: c_int,
    );
    fn oracle_cacorrectrgb_run(
        guide: c_int,
        radius: f32,
        strength: f32,
        mode: c_int,
        refine: c_int,
        iscale: f32,
        input: *const f32,
        out: *mut f32,
        width: c_int,
        height: c_int,
        scale: f32,
    ) -> c_int;
    fn oracle_cacorrectrgb_tiling(
        guide: c_int,
        radius: f32,
        strength: f32,
        mode: c_int,
        refine: c_int,
        iscale: f32,
        rin: *const CRoi,
        rout: *const CRoi,
        out5: *mut f32,
    );
    fn oracle_exposure_run(
        mode: c_int,
        black: f32,
        exposure: f32,
        percentile: f32,
        target: f32,
        comp_bias: c_int,
        comp_hilite: c_int,
        width: i32,
        height: i32,
        crop_x: i32,
        crop_y: i32,
        crop_right: i32,
        crop_bottom: i32,
        img_flags: i32,
        buf_channels: c_int,
        buf_datatype: c_int,
        exif_bias: f32,
        exif_hilite: f32,
        baseline: f32,
        raw: *const u16,
        raw_black: u16,
        raw_white: u16,
        scene_referred: c_int,
        first_instance: c_int,
        multi_priority: c_int,
        input: *const f32,
        out: *mut f32,
        w: c_int,
        h: c_int,
        out_black: *mut f32,
        out_scale: *mut f32,
        out_correction: *mut f32,
        out_valid: *mut c_int,
        out_offset: *mut f32,
        out_lscale: *mut f32,
        out_comp: *mut f32,
        out_pmax: *mut f32,
        bins_out: *mut u32,
        pixels_out: *mut u32,
    ) -> c_int;
    fn oracle_exposure_defaults(
        img_flags: i32,
        baseline: f32,
        scene_referred: c_int,
        first_instance: c_int,
        multi_priority: c_int,
        mode: *mut c_int,
        exposure: *mut f32,
        black: *mut f32,
        percentile: *mut f32,
        target: *mut f32,
        comp_bias: *mut c_int,
        comp_hilite: *mut c_int,
    );
    fn oracle_lens_db_load(dir: *const c_char) -> *mut c_void;
    fn oracle_lens_db_unload(db: *mut c_void);
    fn oracle_lens_db_stats(
        db: *const c_void,
        ncam: *mut c_int,
        nlens: *mut c_int,
        nmount: *mut c_int,
        r5: *mut c_int,
        rm5: *mut c_int,
        x2d: *mut c_int,
        probe: *mut c_int,
    ) -> c_int;
    fn oracle_lens_default_db_stats(
        ncam: *mut c_int,
        nlens: *mut c_int,
        nmount: *mut c_int,
        r5: *mut c_int,
        rm5: *mut c_int,
        x2d: *mut c_int,
        probe: *mut c_int,
    ) -> c_int;
    fn oracle_lens_sanitize(input: *const c_char, out: *mut c_char, out_len: c_int) -> c_int;
    fn oracle_lens_defaults(
        db: *const c_void,
        maker: *const c_char,
        model: *const c_char,
        lens: *const c_char,
        focal: f32,
        aperture: f32,
        focus_distance: f32,
        crop: f32,
        monochrome: c_int,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        out_lens: *mut c_char,
        out_camera: *mut c_char,
        out_crop: *mut f32,
        out_aperture: *mut f32,
        out_focal: *mut f32,
        out_scale: *mut f32,
        out_modify_flags: *mut c_int,
        out_distance: *mut f32,
        out_target_geom: *mut c_int,
        out_method: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_commit(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        d_method: c_int,
        d_modify_flags: c_int,
        d_inverse: c_int,
        d_scale: f32,
        d_crop: f32,
        d_focal: f32,
        d_aperture: f32,
        d_distance: f32,
        d_target_geom: c_int,
        d_camera: *const c_char,
        d_lens: *const c_char,
        d_tca_override: c_int,
        d_tca_r: f32,
        d_tca_b: f32,
        d_cor_dist_ft: f32,
        d_cor_vig_ft: f32,
        d_cor_ca_r_ft: f32,
        d_cor_ca_b_ft: f32,
        d_scale_md_v1: f32,
        d_md_version: c_int,
        d_scale_md: f32,
        d_has_been_set: c_int,
        d_v_strength: f32,
        d_v_radius: f32,
        d_v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        out_method: *mut c_int,
        out_modify_flags: *mut c_int,
        out_hash: *mut u64,
        out_v3: *mut f32,
        out_lens_found: *mut c_int,
        out_cam_found: *mut c_int,
        out_crop: *mut f32,
        out_focal: *mut f32,
        out_aperture: *mut f32,
        out_distance: *mut f32,
        out_target_geom: *mut c_int,
        out_do_nan: *mut c_int,
        out_tca_override: *mut c_int,
        out_mods_done: *mut c_int,
        out_autoscale: *mut f32,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_run(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        rin_x: c_int,
        rin_y: c_int,
        rin_w: c_int,
        rin_h: c_int,
        rin_scale: f32,
        rout_x: c_int,
        rout_y: c_int,
        rout_w: c_int,
        rout_h: c_int,
        rout_scale: f32,
        input: *const f32,
        out: *mut f32,
        out_mods_done: *mut c_int,
        out_autoscale: *mut f32,
        out_grid_coords: *mut c_int,
        out_grid_vig: *mut c_int,
        out_filter_id: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_roi_in(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        rout_x: c_int,
        rout_y: c_int,
        rout_w: c_int,
        rout_h: c_int,
        rout_scale: f32,
        out_x: *mut c_int,
        out_y: *mut c_int,
        out_w: *mut c_int,
        out_h: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_tiling(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        out5: *mut f32,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_distort(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        back: c_int,
        pts: *mut f32,
        n: c_int,
        out_ran: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_distort_mask(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        rin_x: c_int,
        rin_y: c_int,
        rin_w: c_int,
        rin_h: c_int,
        rin_scale: f32,
        rout_x: c_int,
        rout_y: c_int,
        rout_w: c_int,
        rout_h: c_int,
        rout_scale: f32,
        input: *const f32,
        out: *mut f32,
        out_filter_id: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_tiling_fake_run(
        rin: *const CRoi,
        rout: *const CRoi,
        input: *const f32,
        output: *mut f32,
        available: usize,
        singlebuffer: usize,
        flags: c_int,
        tiling_mode: c_int,
        factor: f32,
        maxbuf: f32,
        overhead: u32,
        overlap: u32,
        align: u32,
        roi_mode: c_int,
        full_w: i32,
        full_h: i32,
        tiles: *mut CTile,
        tiles_cap: c_int,
        tiles_n: *mut c_int,
        processed_maximum: *mut f32,
        nm_iters: *mut c_int,
        fell_back: *mut c_int,
    ) -> c_int;
    fn oracle_tiling_default_callback(
        flags: c_int,
        in_w: i32,
        in_h: i32,
        out_w: i32,
        out_h: i32,
        out5: *mut f32,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_lens_tiling_run(
        db: *const c_void,
        method: c_int,
        modify_flags: c_int,
        inverse: c_int,
        scale: f32,
        crop: f32,
        focal: f32,
        aperture: f32,
        distance: f32,
        target_geom: c_int,
        camera: *const c_char,
        lens: *const c_char,
        tca_override: c_int,
        tca_r: f32,
        tca_b: f32,
        cor_dist_ft: f32,
        cor_vig_ft: f32,
        cor_ca_r_ft: f32,
        cor_ca_b_ft: f32,
        scale_md_v1: f32,
        md_version: c_int,
        scale_md: f32,
        has_been_set: c_int,
        v_strength: f32,
        v_radius: f32,
        v_steepness: f32,
        img_flags: i32,
        correction: c_int,
        full_w: i32,
        full_h: i32,
        rin_x: c_int,
        rin_y: c_int,
        rin_w: c_int,
        rin_h: c_int,
        rin_scale: f32,
        rout_x: c_int,
        rout_y: c_int,
        rout_w: c_int,
        rout_h: c_int,
        rout_scale: f32,
        input: *const f32,
        out: *mut f32,
        available: usize,
        singlebuffer: usize,
        tiles: *mut CTile,
        tiles_cap: c_int,
        tiles_n: *mut c_int,
        processed_maximum: *mut f32,
        nm_iters: *mut c_int,
        fell_back: *mut c_int,
    ) -> c_int;
    fn oracle_flip_fill(out: *mut c_void, orientation: c_int);
    fn oracle_cropgeom_fill(
        out: *mut c_void,
        cx: f32,
        cy: f32,
        cw: f32,
        ch: f32,
        ratio_n: c_int,
        ratio_d: c_int,
    );
    fn oracle_flip_roi(
        want_out: c_int,
        orientation: c_int,
        img_orientation: c_int,
        buf_in: *const CRoi,
        buf_out: *const CRoi,
        input: *const CRoi,
        output: *mut CRoi,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_cropgeom_roi(
        want_out: c_int,
        cx: f32,
        cy: f32,
        cw: f32,
        ch: f32,
        ratio_n: c_int,
        ratio_d: c_int,
        pipe_type: c_int,
        sensor_w: i32,
        sensor_h: i32,
        buf_in: *const CRoi,
        buf_out: *const CRoi,
        input: *const CRoi,
        output: *mut CRoi,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_flip_distort(
        orientation: c_int,
        img_orientation: c_int,
        buf_w: i32,
        buf_h: i32,
        processed_scale: f32,
        back: c_int,
        pts: *mut f32,
        n: c_int,
        out_ran: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_flip_process(
        orientation: c_int,
        img_orientation: c_int,
        buf_w: i32,
        buf_h: i32,
        rin: *const CRoi,
        rout: *const CRoi,
        input: *const f32,
        out: *mut f32,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_cropgeom_distort(
        cx: f32,
        cy: f32,
        cw: f32,
        ch: f32,
        ratio_n: c_int,
        ratio_d: c_int,
        pipe_type: c_int,
        sensor_w: i32,
        sensor_h: i32,
        buf_w: i32,
        buf_h: i32,
        back: c_int,
        pts: *mut f32,
        n: c_int,
        out_ran: *mut c_int,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_ashift_fill(
        out: *mut c_void,
        rotation: f32,
        lensshift_v: f32,
        lensshift_h: f32,
        shear: f32,
        f_length: f32,
        crop_factor: f32,
        orthocorr: f32,
        aspect: f32,
        mode: c_int,
        cl: f32,
        cr: f32,
        ct: f32,
        cb: f32,
    );
    #[allow(clippy::too_many_arguments)]
    fn oracle_ashift_homography(
        out9: *mut f32,
        angle: f32,
        shift_v: f32,
        shift_h: f32,
        shear: f32,
        f_length_kb: f32,
        orthocorr: f32,
        aspect: f32,
        width: i32,
        height: i32,
        dir: c_int,
    ) -> c_int;
    fn oracle_ashift_commit(params: *const c_void, out11: *mut f32) -> c_int;
    fn oracle_ashift_defaults(
        focal: f32,
        crop: f32,
        orientation: c_int,
        out_f_length: *mut f32,
        out_crop_factor: *mut f32,
        out_enabled: *mut c_int,
    ) -> c_int;
    fn oracle_ashift_roi(
        want_out: c_int,
        params: *const c_void,
        buf_in: *const CRoi,
        buf_out: *const CRoi,
        input: *const CRoi,
        output: *mut CRoi,
        out_enabled: *mut c_int,
    ) -> c_int;
    fn oracle_ashift_distort(
        params: *const c_void,
        buf_in: *const CRoi,
        buf_out: *const CRoi,
        back: c_int,
        pts: *mut f32,
        n: c_int,
        out_ran: *mut c_int,
    ) -> c_int;
    fn oracle_ashift_process(
        params: *const c_void,
        buf_in: *const CRoi,
        buf_out: *const CRoi,
        rin: *const CRoi,
        rout: *const CRoi,
        input: *const f32,
        out: *mut f32,
    ) -> c_int;
    #[allow(clippy::too_many_arguments)]
    fn oracle_dimensions(
        names: *const *const c_char,
        blobs: *const *const c_void,
        blob_lens: *const c_int,
        count: c_int,
        pipe_type: c_int,
        img_orientation: c_int,
        sensor_w: i32,
        sensor_h: i32,
        width_in: i32,
        height_in: i32,
        rows: *mut CDimsRow,
        out_w: *mut c_int,
        out_h: *mut c_int,
    ) -> c_int;
    fn oracle_curve_table(
        spline: c_uint,
        n: c_int,
        xs: *const f32,
        ys: *const f32,
        y_out: *mut f32,
    ) -> c_int;
    fn oracle_curve_eval(
        spline: c_uint,
        n: c_int,
        xs: *const f32,
        ys: *const f32,
        xval: f32,
    ) -> f32;
    fn oracle_rgb_norm(
        input: *const f32,
        norm: c_int,
        matrix9: *const f32,
        lut0: *const f32,
        lut1: *const f32,
        lut2: *const f32,
        coeffs9: *const f32,
        lutsize: c_int,
        nonlinear: c_int,
    ) -> f32;
    fn oracle_uncompensate(
        x: f32,
        matrix_out_t16: *const f32,
        lut0: *const f32,
        lut1: *const f32,
        lut2: *const f32,
        coeffs9: *const f32,
        lutsize: c_int,
    ) -> f32;
    fn oracle_rgbcurve_defaults(
        nodes_out: *mut f32,
        num_out: *mut c_int,
        type_out: *mut c_int,
        autoscale: *mut c_int,
        comp: *mut c_int,
        preserve: *mut c_int,
    );
    fn oracle_rgbcurve_commit(
        nodes: *const f32,
        num: *const c_int,
        types: *const c_int,
        autoscale: c_int,
        comp: c_int,
        preserve: c_int,
        matrix_out_t16: *const f32,
        lut0: *const f32,
        lut1: *const f32,
        lut2: *const f32,
        coeffs9: *const f32,
        lutsize: c_int,
        tables: *mut f32,
        coeffs: *mut f32,
    );
    #[allow(clippy::too_many_arguments)]
    fn oracle_rgbcurve_process(
        tables: *const f32,
        coeffs: *const f32,
        nodes: *const f32,
        num: *const c_int,
        types: *const c_int,
        autoscale: c_int,
        comp: c_int,
        preserve: c_int,
        matrix_in9: *const f32,
        lut_in0: *const f32,
        lut_in1: *const f32,
        lut_in2: *const f32,
        coeffs_in9: *const f32,
        lutsize_in: c_int,
        nonlinear: c_int,
        matrix_out_t16: *const f32,
        lut_out0: *const f32,
        lut_out1: *const f32,
        lut_out2: *const f32,
        coeffs_out9: *const f32,
        lutsize_out: c_int,
        input: *const f32,
        output: *mut f32,
        width: c_int,
        height: c_int,
    );
    fn oracle_estimate_exp(x: *const f32, y: *const f32, coeff_out: *mut f32);
    fn oracle_compensate(
        x: f32,
        matrix_in_t16: *const f32,
        lut0: *const f32,
        lut1: *const f32,
        lut2: *const f32,
        coeffs9: *const f32,
        lutsize: c_int,
    ) -> f32;
    fn oracle_rgblevels_defaults(levels_out: *mut f32, autoscale: *mut c_int, preserve: *mut c_int);
    fn oracle_rgblevels_commit(
        autoscale: c_int,
        preserve: c_int,
        levels: *const f32,
        tables: *mut f32,
        inv_gamma: *mut f32,
    );
    #[allow(clippy::too_many_arguments)]
    fn oracle_rgblevels_process(
        autoscale: c_int,
        preserve: c_int,
        levels: *const f32,
        matrix_in9: *const f32,
        lut_in0: *const f32,
        lut_in1: *const f32,
        lut_in2: *const f32,
        coeffs_in9: *const f32,
        lutsize_in: c_int,
        nonlinear: c_int,
        input: *const f32,
        output: *mut f32,
        width: c_int,
        height: c_int,
    );
    fn oracle_tonecurve_defaults(
        nodes_out: *mut f32,
        num_out: *mut c_int,
        type_out: *mut c_int,
        autoscale: *mut c_int,
        unbound: *mut c_int,
        preserve: *mut c_int,
    );
    fn oracle_tonecurve_commit(
        nodes: *const f32,
        num: *const c_int,
        types: *const c_int,
        autoscale: c_int,
        unbound: c_int,
        preserve: c_int,
        tables: *mut f32,
        coeffs_l: *mut f32,
        coeffs_ab: *mut f32,
    );
    #[allow(clippy::too_many_arguments)]
    fn oracle_tonecurve_process(
        nodes: *const f32,
        num: *const c_int,
        types: *const c_int,
        autoscale: c_int,
        unbound: c_int,
        preserve: c_int,
        matrix_in9: *const f32,
        lut_in0: *const f32,
        lut_in1: *const f32,
        lut_in2: *const f32,
        coeffs_in9: *const f32,
        lutsize_in: c_int,
        nonlinear: c_int,
        input: *const f32,
        output: *mut f32,
        width: c_int,
        height: c_int,
    );
    fn oracle_blend_rgb_normal(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_normal(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_bounded(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_lighten(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_darken(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_multiply(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_average(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_add(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_subtract(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_difference(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_screen(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_overlay(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_rgb_softlight(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_bounded(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_lighten(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_darken(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_multiply(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_average(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_add(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_subtract(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_difference2(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_screen(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_overlay(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_lab_softlight(
        a: *const f32,
        b: *const f32,
        out: *mut f32,
        mask: *const f32,
        stride: usize,
    );
    fn oracle_blend_max3f(array: *const f32) -> f32;
    fn oracle_blend_mode_codes(out: *mut u32);
    fn oracle_blend_params_size() -> usize;
    fn oracle_blend_params_layout(out: *mut usize);
    fn oracle_parametric_point_size() -> usize;
    fn oracle_parametric_point_layout(out: *mut usize);
    fn oracle_mask_circle_roi(
        center: *const f32,
        radius: f32,
        border: f32,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        roi_x: c_int,
        roi_y: c_int,
        roi_w: c_int,
        roi_h: c_int,
        roi_scale: f32,
        buffer: *mut f32,
        extent_out: *mut c_int,
    ) -> c_int;
    fn oracle_mask_gradient_roi(
        anchor: *const f32,
        rotation: f32,
        compression: f32,
        steepness: f32,
        curvature: f32,
        state: c_int,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        roi_x: c_int,
        roi_y: c_int,
        roi_w: c_int,
        roi_h: c_int,
        roi_scale: f32,
        buffer: *mut f32,
        extent_out: *mut c_int,
    ) -> c_int;
    fn oracle_mask_ellipse_roi(
        center: *const f32,
        radius: *const f32,
        rotation: f32,
        border: f32,
        proportional: c_int,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        roi_x: c_int,
        roi_y: c_int,
        roi_w: c_int,
        roi_h: c_int,
        roi_scale: f32,
        buffer: *mut f32,
        extent_out: *mut c_int,
    ) -> c_int;
    fn oracle_mask_path_pts(
        nodes: *const f32,
        nb: c_int,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        with_border: c_int,
        points_out: *mut f32,
        points_cap: c_int,
        border_out: *mut f32,
        border_cap: c_int,
        counts_out: *mut c_int,
    ) -> c_int;
    fn oracle_mask_path_roi(
        nodes: *const f32,
        nb: c_int,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        roi_x: c_int,
        roi_y: c_int,
        roi_w: c_int,
        roi_h: c_int,
        roi_scale: f32,
        buffer: *mut f32,
        extent_out: *mut c_int,
    ) -> c_int;
    fn oracle_mask_path_crop_to_roi(
        path: *mut f32,
        point_count: c_int,
        xmin: f32,
        xmax: f32,
        ymin: f32,
        ymax: f32,
    ) -> c_int;
    fn oracle_mask_path_bounding_box_raw(
        points: *const f32,
        border: *const f32,
        nb_corner: c_int,
        num_points: c_int,
        num_borders: c_int,
        out: *mut f32,
    );
    fn oracle_mask_path_falloff_roi(
        buffer: *mut f32,
        p0: *mut c_int,
        p1: *mut c_int,
        bw: c_int,
        bh: c_int,
    );
    fn oracle_mask_path_roi_no_extent(
        nodes: *const f32,
        nb: c_int,
        iwidth: c_int,
        iheight: c_int,
        crop_x: c_int,
        crop_y: c_int,
        roi_x: c_int,
        roi_y: c_int,
        roi_w: c_int,
        roi_h: c_int,
        roi_scale: f32,
        buffer: *mut f32,
    ) -> c_int;
    fn oracle_mask_combine_maximum(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_minimum(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_product(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_sum(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_difference(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_exclusion(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_combine_screen(
        dest: *mut f32,
        member: *const f32,
        n: usize,
        opacity: f32,
        inverted: c_int,
    );
    fn oracle_mask_fold_first(buffer: *mut f32, n: usize, opacity: f32, inverted: c_int);
    fn oracle_mask_both_positive(a: f32, b: f32) -> c_int;
    fn oracle_mask_image_fill(buf: *mut f32, fill_value: f32, width: usize, height: usize);
    fn oracle_mask_image_invert(buf: *mut f32, max_value: f32, width: usize, height: usize);
    fn oracle_mask_image_mul_const(buf: *mut f32, mul_value: f32, width: usize, height: usize);
    fn oracle_blendif_process_parameters(
        blendif: u32,
        parameters_in: *const f32,
        boost: *const f32,
        out: *mut f32,
    );
    fn oracle_blendif_lab_factor(value: f32, invert_mask: u32, parameters: *const f32) -> f32;
    fn oracle_blendif_lab_make_mask(
        blendif: u32,
        parameters_in: *const f32,
        boost: *const f32,
        mask_mode: u32,
        mask_combine: u32,
        opacity: f32,
        guide_in: *const f32,
        guide_out: *const f32,
        width: c_int,
        height: c_int,
        mask_io: *mut f32,
    );
}

/// Buffer scalar type, mirroring `TYPE_FLOAT`/`TYPE_UINT16`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BufferType {
    /// 32-bit float lanes (`TYPE_FLOAT`).
    Float,
    /// 16-bit integer lanes (`TYPE_UINT16`).
    Uint16,
}

impl BufferType {
    fn abi(self) -> i32 {
        match self {
            BufferType::Float => 1,
            BufferType::Uint16 => 2,
        }
    }
}

/// Image facts the caller fills: the `dt_image_t` fields the chain reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Facts {
    /// Decoded width and height.
    pub width: i32,
    /// Decoded height.
    pub height: i32,
    /// Post-crop width (`p_width`, rewritten by commit's rawcrops leg).
    pub p_width: i32,
    /// Post-crop height.
    pub p_height: i32,
    /// Loader crop: left, top, right, bottom.
    pub crop: [i32; 4],
    /// Per-channel black levels.
    pub black: [u16; 4],
    /// White level.
    pub white: u32,
    /// Dcraw filter word (0 when patternless).
    pub filters: u32,
    /// X-Trans table, row-major (read only when `filters == 9`).
    pub xtrans: [u8; 36],
    /// `DT_IMAGE_*` bits.
    pub flags: u32,
    /// Stored buffer channels (1 = mono).
    pub buf_channels: u32,
    /// Stored buffer scalar type (feeds the normalized check).
    pub buf_datatype: BufferType,
    /// Image id (opaque here).
    pub id: i32,
}

impl Facts {
    fn abi(self) -> CFacts {
        CFacts {
            width: self.width,
            height: self.height,
            p_width: self.p_width,
            p_height: self.p_height,
            crop_x: self.crop[0],
            crop_y: self.crop[1],
            crop_right: self.crop[2],
            crop_bottom: self.crop[3],
            black_separate: self.black,
            white_point: self.white,
            filters: self.filters,
            xtrans: self.xtrans,
            flags: i32::from_ne_bytes(self.flags.to_ne_bytes()),
            buf_channels: self.buf_channels,
            buf_datatype: self.buf_datatype.abi(),
            id: self.id,
        }
    }
}

/// Region of interest, same five fields as `dt_iop_roi_t`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roi {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in pixels.
    pub width: i32,
    /// Height in pixels.
    pub height: i32,
    /// Resolution relative to the decoded frame.
    pub scale: f32,
}

impl Roi {
    fn abi(self) -> CRoi {
        CRoi {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            scale: self.scale,
        }
    }

    fn from_abi(roi: &CRoi) -> Self {
        Self {
            x: roi.x,
            y: roi.y,
            width: roi.width,
            height: roi.height,
            scale: roi.scale,
        }
    }
}

/// rawprepare parameters: crop sides, four black levels, white point, and
/// the flat-field switch (always off here: DNG gain maps untranscribed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Params {
    /// Crop sides: left, top, right, bottom.
    pub crop: [i32; 4],
    /// Per-channel black levels.
    pub black: [u16; 4],
    /// White point.
    pub white: u16,
    /// Embedded-gainmap correction (off in every oracle run).
    pub flat_field: bool,
}

/// Which render a chain run serves: the oracle-side pipe type. Values are
/// the `dt_dev_pixelpipe_type_t` bits (`src/develop/pixelpipe.h:41-57`),
/// so commit-time kind checks (`dt_pipe_is_thumb`, `dt_pipe_is_export`)
/// read what upstream reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PipeType {
    /// Full-resolution interactive pipe.
    Full,
    /// Export pipe.
    Export,
    /// Preview pipe.
    Preview,
    /// Thumbnail pipe.
    Thumbnail,
}

impl PipeType {
    fn bits(self) -> c_int {
        match self {
            PipeType::Full => 1 << 1,
            PipeType::Export => 1 << 0,
            PipeType::Preview => 1 << 2,
            PipeType::Thumbnail => 1 << 3,
        }
    }
}

/// hotpixels parameters: fix strength, detection threshold, and the two
/// switches (`hotpixels.c:35-41`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HotParams {
    /// Fix strength, 0..=1 (halved into the neighbor multiplier).
    pub strength: f32,
    /// Detection threshold: pixels at or below it are never hot.
    pub threshold: f32,
    /// Paint fixed pixels (forced off on thumbnail/export pipes).
    pub markfixed: bool,
    /// Detect by 3 neighbors instead of 4.
    pub permissive: bool,
}

/// cacorrect parameters: the colorshift switch and the iteration count
/// (`cacorrect.c:49-53`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CaParams {
    /// Avoid colorshift (forced off on preview pipes).
    pub avoidshift: bool,
    /// Iteration runs, 1..=5 (default twice).
    pub iterations: i32,
}

/// cacorrectrgb parameters: the five upstream settings in struct order
/// (`cacorrectrgb.c:147-154`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaRgbParams {
    /// Guide channel: 0 red, 1 green (default), 2 blue.
    pub guide: i32,
    /// Blur radius, 1..=500 (default 5).
    pub radius: f32,
    /// Correction strength, 0..=4 (default 0.5).
    pub strength: f32,
    /// Correction mode: 0 standard (default), 1 darken only, 2 brighten only.
    pub mode: i32,
    /// Iterative manifold refinement (default off).
    pub refine_manifolds: bool,
}

impl CaRgbParams {
    /// Upstream defaults (`reload_defaults`, `cacorrectrgb.c:889-909`).
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            guide: 1,
            radius: 5.0,
            strength: 0.5,
            mode: 0,
            refine_manifolds: false,
        }
    }
}

/// temperature parameters: four channel multipliers, the preset tag, and
/// the late-correction flag (`temperature.c:66-74`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempParams {
    /// Red multiplier, 0..=8.
    pub red: f32,
    /// Green multiplier, 0..=8.
    pub green: f32,
    /// Blue multiplier, 0..=8.
    pub blue: f32,
    /// Fourth-channel multiplier (G2 on four-color Bayer), 0..=8.
    pub various: f32,
    /// Preset tag: -1 unknown, 0 as-shot, 1 spot, 2 user, 3 camera
    /// reference, 4+ camera presets. As-shot and camera reference apply
    /// the image's own multipliers, not the stored ones.
    pub preset: i32,
    /// Late correction ("prepare data for color calibration"): defers full
    /// adaptation downstream. Ignored in camera-reference mode.
    pub late_correction: bool,
}

/// highlights parameters: the ten upstream settings in struct order
/// (`highlights.c:105-117`; the v4 blend weights are gone since UP1-c).
/// All six modes run here now (segmentation links the verbatim
/// `segmentation.c` + `segbased.c` since B3-2e).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HlParams {
    /// Reconstruction method: 0 clip, 1 LCH, 2 inpaint, 3 laplacian,
    /// 4 segmentation, 5 opposed.
    pub mode: i32,
    /// Rebuild strength, 0..=1 (segmentation only).
    pub strength: f32,
    /// Clipping threshold, 0..=2.
    pub clip: f32,
    /// Blend noise, 0..=0.5 (laplacian/segmentation only).
    pub noise_level: f32,
    /// Diffusion iterations, 1..=256 (laplacian only).
    pub iterations: i32,
    /// Wavelet diameter, 0..=11 (laplacian only).
    pub scales: i32,
    /// Candidating weight, 0..=1 (segmentation only).
    pub candidating: f32,
    /// Segment combine radius, 0..=8 (segmentation only).
    pub combine: f32,
    /// Rebuild mode, 0..=6 (segmentation only).
    pub recovery: i32,
    /// Flat-color inpaint, 0..=1 (laplacian only).
    pub solid_color: f32,
}

/// Demosaic method codes (`dt_iop_demosaic_method_t`, `demosaic.c:56-78`).
/// Only RCD, the two passthroughs, and the X-Trans passthrough aliases run
/// here; every other arm aborts in the TU.
pub const DEMOSAIC_RCD: i32 = 5;
/// `passthrough (monochrome)` (Bayer code; X-Trans aliases map onto it).
pub const DEMOSAIC_PASSTHROUGH_MONOCHROME: i32 = 3;
/// `photosite color (debug)` (Bayer code; X-Trans aliases map onto it).
pub const DEMOSAIC_PASSTHROUGH_COLOR: i32 = 4;
/// X-Trans `passthrough (monochrome)` (maps onto the Bayer code).
pub const DEMOSAIC_PASSTHR_MONOX: i32 = 1024 | 3;
/// X-Trans `photosite color (debug)` (maps onto the Bayer code).
pub const DEMOSAIC_PASSTHR_COLORX: i32 = 1024 | 5;

/// Demosaic parameters: the fifteen upstream settings in struct order
/// (`demosaic.c:144-174`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoParams {
    /// Green equilibration: 0 off, 1 local, 2 full, 3 both.
    pub green_eq: i32,
    /// PPG pre-median edge threshold, 0..=1 (PPG only; commit zeroes it
    /// for every other method).
    pub median_thrs: f32,
    /// Color smoothing passes, 0..=5.
    pub color_smoothing: i32,
    /// Demosaicing method (see the `DEMOSAIC_*` codes).
    pub method: i32,
    /// LMMSE refinement, 0..=4 (LMMSE only).
    pub lmmse_refine: i32,
    /// Dual threshold, 0..=1 (dual only).
    pub dual_thrs: f32,
    /// Capture-sharpen radius, 0..=1.5 (capture only; enabling capture
    /// aborts here).
    pub cs_radius: f32,
    /// Capture-sharpen contrast threshold, 0..=1 (same).
    pub cs_thrs: f32,
    /// Capture-sharpen corner boost, 0..=1.5 (same).
    pub cs_boost: f32,
    /// Capture-sharpen iterations, 1..=25 (same).
    pub cs_iter: i32,
    /// Capture-sharpen sharp center, 0..=1 (same).
    pub cs_center: f32,
    /// Capture-sharpen switch (must stay false here).
    pub cs_enabled: bool,
    /// Moire threshold, 0..=1 (stored, unread on this path).
    pub moire_thrs: f32,
    /// Moire mix, 0..=1 (stored, unread on this path).
    pub moire_mix: f32,
    /// DNG gain-map switch (no map rides here; always off in effect).
    pub dng_gainmap: bool,
}

impl DemoParams {
    /// Upstream defaults (`$DEFAULT` on each field): RCD, everything else
    /// off or neutral.
    #[must_use]
    pub const fn defaults() -> Self {
        Self {
            green_eq: 0,
            median_thrs: 0.0,
            color_smoothing: 0,
            method: DEMOSAIC_RCD,
            lmmse_refine: 1,
            dual_thrs: 0.2,
            cs_radius: 0.5,
            cs_thrs: 0.4,
            cs_boost: 0.0,
            cs_iter: 8,
            cs_center: 0.0,
            cs_enabled: false,
            moire_thrs: 0.0,
            moire_mix: 0.0,
            dng_gainmap: true,
        }
    }
}

/// White-balance facts for temperature runs: base facts plus as-shot
/// multipliers and the optional rawspeed XYZ-to-camera matrix. Separate
/// from [`Facts`] so the base struct (and its tests) stays frozen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempFacts {
    /// Base image facts.
    pub base: Facts,
    /// As-shot white-balance multipliers, R/G/B/G2.
    pub wb: [f32; 4],
    /// XYZ(D65)-to-camera matrix, row-major 3x3; [`None`] marks the slot
    /// invalid (no matrix leg runs).
    pub xyz_to_cam: Option<[f32; 9]>,
}

impl TempFacts {
    /// Packs the ABI mirror: base facts plus white-balance facts.
    fn abi(self) -> CTempFacts {
        CTempFacts {
            base: self.base.abi(),
            wb: self.wb,
            xyz_to_cam: self.xyz_to_cam.unwrap_or([0.0; 9]),
            has_xyz: c_int::from(self.xyz_to_cam.is_some()),
        }
    }
}

/// Demosaic-run facts: base facts plus the EXIF ISO the green
/// equilibration reads. Separate from [`Facts`] so the base struct (and
/// its tests) stays frozen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoFacts {
    /// Base image facts.
    pub base: Facts,
    /// EXIF ISO (`exif_iso`); 0 when unknown, like upstream's init.
    pub iso: f32,
}

impl DemoFacts {
    /// Packs the ABI mirror: base facts plus the ISO.
    fn abi(self) -> CDemoFacts {
        CDemoFacts {
            base: self.base.abi(),
            iso: self.iso,
        }
    }
}

/// Demosaic-plus-temperature facts: base facts plus white-balance facts
/// plus the EXIF ISO, for chains holding both stages.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemoTempFacts {
    /// Base image facts.
    pub base: Facts,
    /// As-shot white-balance multipliers, R/G/B/G2.
    pub wb: [f32; 4],
    /// XYZ(D65)-to-camera matrix, row-major 3x3; [`None`] marks the slot
    /// invalid (no matrix leg runs).
    pub xyz_to_cam: Option<[f32; 9]>,
    /// EXIF ISO (`exif_iso`); 0 when unknown, like upstream's init.
    pub iso: f32,
}

impl DemoTempFacts {
    /// Packs the ABI mirror: temperature extras plus the ISO.
    fn abi(self) -> CDemoTempFacts {
        CDemoTempFacts {
            base: self.base.abi(),
            wb: self.wb,
            xyz_to_cam: self.xyz_to_cam.unwrap_or([0.0; 9]),
            has_xyz: c_int::from(self.xyz_to_cam.is_some()),
            iso: self.iso,
        }
    }
}

/// One input tile: raw sensor words or unnormalized floats.
#[derive(Debug, Clone, Copy)]
pub enum TileInput<'a> {
    /// 16-bit mosaic words (the `TYPE_UINT16` leg).
    U16(&'a [u16]),
    /// Unnormalized float mosaic (the `TYPE_FLOAT` leg).
    F32(&'a [f32]),
}

/// Post-run state: what the Rust transcription must reproduce, except
/// `p_width`/`p_height` (commit's rawcrops rewrite has no channel into the
/// Rust pipe yet — `ImageInfo` is immutable at commit and `PipeState`
/// carries no such field — so comparisons skip them for now).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateOut {
    /// Whether the piece stayed enabled (commit may disable it).
    pub enabled: bool,
    /// CFA word after the run's crop shift.
    pub filters: u32,
    /// X-Trans table after the run, row-major.
    pub xtrans: [u8; 36],
    /// Per-channel maxima after the run.
    pub processed_maximum: [f32; 4],
    /// Post-crop width (commit's rawcrops leg may rewrite it).
    pub p_width: i32,
    /// Post-crop height.
    pub p_height: i32,
    /// Whether a temperature stage published white balance.
    pub temp_enabled: bool,
    /// Published white-balance coeffs (zeros when unpublished).
    pub temp_coeffs: [f32; 4],
    /// Late-correction flag (`pipe->wb`, bridged onto `dev->chroma` for old
    /// highlights; commit writes it).
    pub temp_late: bool,
    /// As-shot chroma pair (`dev->chroma.as_shot`, unit when the chain
    /// holds no temperature stage).
    pub temp_as_shot: [f64; 4],
    /// D65 chroma pair (`dev->chroma.D65coeffs`, same fill).
    pub temp_d65: [f64; 4],
}

/// What can go wrong across the oracle boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OracleError {
    /// Caller-side shape problem; the C side was never reached.
    BadInput(&'static str),
    /// The C chain refused: 1 unknown module, 2 disabled-stage mismatch,
    /// 3 rout mismatch, 4 allocation failure.
    Chain(i32),
}

impl fmt::Display for OracleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OracleError::BadInput(what) => write!(f, "oracle input rejected: {what}"),
            OracleError::Chain(code) => write!(f, "oracle chain refused (code {code})"),
        }
    }
}

impl std::error::Error for OracleError {}

/// Module table name of the first transcribed module.
pub const RAWPREPARE: &CStr = c"rawprepare";

/// Module table name of the second transcribed module.
pub const HOTPPIXELS: &CStr = c"hotpixels";

/// Module table name of the third transcribed module.
pub const TEMPERATURE: &CStr = c"temperature";

/// Module table name of the fourth transcribed module.
pub const HIGHLIGHTS: &CStr = c"highlights";

/// Module table name of the fifth transcribed module.
pub const DEMOSAIC: &CStr = c"demosaic";

/// Module table name of the sixth transcribed module.
pub const COLORIN: &CStr = c"colorin";

/// Module table name of `colorout`.
pub const COLOROUT: &CStr = c"colorout";

/// Module table name of `gamma`.
pub const GAMMA: &CStr = c"gamma";

/// Module table name of `dither`.
pub const DITHER: &CStr = c"dither";

/// Module table name of `finalscale`.
pub const FINALSCALE: &CStr = c"finalscale";

/// Module table name of `overexposed`.
pub const OVEREXPOSED: &CStr = c"overexposed";

/// Module table name of `cacorrect`.
pub const CACORRECT: &CStr = c"cacorrect";

/// Module table name of `cacorrectrgb`.
pub const CACORRECTRGB: &CStr = c"cacorrectrgb";

/// `DT_IMAGE_RAW` (`src/common/image.h`): the capture needs demosaicing.
pub const DT_IMAGE_RAW: u32 = 64;

/// `DT_IMAGE_HDR` (`src/common/image.h`): float-bits levels.
pub const DT_IMAGE_HDR: u32 = 128;

/// `DT_IMAGE_S_RAW` (`src/common/image.h`): small-RAW container.
pub const DT_IMAGE_S_RAW: u32 = 1 << 17;

/// `DT_IMAGE_MONOCHROME` (`src/common/image.h`): detected monochrome.
pub const DT_IMAGE_MONOCHROME: u32 = 32768;

/// `DT_IMAGE_MONOCHROME_BAYER` (`src/common/image.h`): mono via demosaic.
pub const DT_IMAGE_MONOCHROME_BAYER: u32 = 1 << 19;

/// `DT_IMAGE_4BAYER` (`src/common/image.h`): four-color Bayer.
pub const DT_IMAGE_4BAYER: u32 = 16384;

fn area_of(width: i32, height: i32) -> Result<usize, OracleError> {
    let width = u64::try_from(width).map_err(|_| OracleError::BadInput("negative width"))?;
    let height = u64::try_from(height).map_err(|_| OracleError::BadInput("negative height"))?;
    let area = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("area overflows u64"))?;
    usize::try_from(area).map_err(|_| OracleError::BadInput("area overflows usize"))
}

/// Fills one params blob through the C helper, so Rust never mirrors the
/// C struct layout.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else, and `black` points at four live u16s.
fn fill_params(params: &Params) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(RAWPREPARE.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_rawprepare_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.crop[0],
            params.crop[1],
            params.crop[2],
            params.crop[3],
            params.black.as_ptr(),
            params.white,
            c_int::from(params.flat_field),
        );
    }
    Ok(blob)
}

/// Fills one hotpixels params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_hotparams(params: &HotParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(HOTPPIXELS.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_hotpixels_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.strength,
            params.threshold,
            c_int::from(params.markfixed),
            c_int::from(params.permissive),
        );
    }
    Ok(blob)
}

/// Fills one cacorrect params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_caprams(params: &CaParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(CACORRECT.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_cacorrect_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            c_int::from(params.avoidshift),
            params.iterations,
        );
    }
    Ok(blob)
}

/// Fills one cacorrectrgb params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_cargbparams(params: &CaRgbParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(CACORRECTRGB.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_cacorrectrgb_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.guide,
            params.radius,
            params.strength,
            params.mode,
            c_int::from(params.refine_manifolds),
        );
    }
    Ok(blob)
}

/// Fills one temperature params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_tempparams(params: &TempParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(TEMPERATURE.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_temperature_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.red,
            params.green,
            params.blue,
            params.various,
            c_int::from(params.preset),
            c_int::from(params.late_correction),
        );
    }
    Ok(blob)
}

/// Fills one highlights params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_hlparams(params: &HlParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(HIGHLIGHTS.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_highlights_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            c_int::from(params.mode),
            params.strength,
            params.clip,
            params.noise_level,
            c_int::from(params.iterations),
            c_int::from(params.scales),
            params.candidating,
            params.combine,
            c_int::from(params.recovery),
            params.solid_color,
        );
    }
    Ok(blob)
}

/// Fills one demosaic params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_demoparams(params: &DemoParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(DEMOSAIC.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_demosaic_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            c_int::from(params.green_eq),
            params.median_thrs,
            c_int::from(params.color_smoothing),
            c_int::from(params.method),
            c_int::from(params.lmmse_refine),
            params.dual_thrs,
            params.cs_radius,
            params.cs_thrs,
            params.cs_boost,
            c_int::from(params.cs_iter),
            params.cs_center,
            c_int::from(params.cs_enabled),
            params.moire_thrs,
            params.moire_mix,
            c_int::from(params.dng_gainmap),
        );
    }
    Ok(blob)
}

/// Floats per pixel hotpixels reads and writes: 4 for a monochrome
/// small-RAW (`pure_monochrome`), 1 otherwise — the same flag read
/// `commit_params` makes (`hotpixels.c:379-380`).
fn hotpixels_planes(flags: u32) -> usize {
    if flags & (DT_IMAGE_S_RAW | DT_IMAGE_MONOCHROME) == DT_IMAGE_S_RAW | DT_IMAGE_MONOCHROME {
        4
    } else {
        1
    }
}

/// Floats per pixel demosaic reads: 4 for a monochrome small-RAW (the
/// mono leg copies its 4-wide input whole), 1 otherwise — the same flag
/// read `commit_params` makes (`demosaic.c:1731` via `dt_image_is_mono_sraw`).
/// Demosaic always writes 4-wide.
fn demosaic_planes(flags: u32) -> usize {
    if flags & (DT_IMAGE_S_RAW | DT_IMAGE_MONOCHROME) == DT_IMAGE_S_RAW | DT_IMAGE_MONOCHROME {
        4
    } else {
        1
    }
}

/// Checks the tile buffers for a chain run: the input holds its region
/// times its stride, the output is reserved for its own. The returned
/// pointer borrows `input` and stays valid while it lives.
fn prepare_buffers(
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    out_planes: usize,
) -> Result<(*const c_void, c_int, Vec<f32>), OracleError> {
    let in_area = area_of(rin.width, rin.height)?
        .checked_mul(in_planes)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    let out_area = area_of(rout.width, rout.height)?
        .checked_mul(out_planes)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let (in_ptr, input_is_u16) = match input {
        TileInput::U16(words) => {
            if words.len() < in_area {
                return Err(OracleError::BadInput("u16 input shorter than rin"));
            }
            (words.as_ptr().cast::<c_void>(), 1 as c_int)
        }
        TileInput::F32(samples) => {
            if samples.len() < in_area {
                return Err(OracleError::BadInput("f32 input shorter than rin"));
            }
            (samples.as_ptr().cast::<c_void>(), 0 as c_int)
        }
    };
    let mut output = Vec::new();
    output
        .try_reserve_exact(out_area)
        .map_err(|_| OracleError::BadInput("output reservation failed"))?;
    output.resize(out_area, 0.0);
    Ok((in_ptr, input_is_u16, output))
}

/// Reads the post-run C state into the owned report.
fn read_state(state: &CStateOut) -> StateOut {
    StateOut {
        enabled: state.enabled != 0,
        filters: state.filters,
        xtrans: state.xtrans,
        processed_maximum: state.processed_maximum,
        p_width: state.p_width,
        p_height: state.p_height,
        temp_enabled: state.temp_enabled != 0,
        temp_coeffs: state.temp_coeffs,
        temp_late: state.temp_late != 0,
        temp_as_shot: state.temp_as_shot,
        temp_d65: state.temp_d65,
    }
}

/// Runs one chain over one tile: every entry point funnels here. `in_planes`
/// and `out_planes` are scalars per pixel on each side (hotpixels reads and
/// writes 4-wide on a monochrome small-RAW, 1-wide otherwise); `in_planes`
/// also reaches the C side, which threads each stage's own output width
/// from there (demosaic widens to 4).
#[expect(unsafe_code)]
// All lengths are checked below: the input holds its region times its
// stride, the output holds its own, every pointer stays inside its live
// allocation for the call, and the chain touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &Facts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs one display-bearing chain over one tile: [`run_chain`] with output
/// levels plus the FAST bit (`oracle_run_display` on the C side).
#[expect(unsafe_code)]
// Same contract as [`run_chain`]: checked buffers, live pointers, the
// chain touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_display_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &Facts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
    levels: i32,
    fast: bool,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run_display(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
            levels,
            c_int::from(fast),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs one temperature-bearing chain over one tile: [`run_chain`] with
#[expect(unsafe_code)]
// Same contract as [`run_chain`]: checked buffers, live pointers, the
// chain touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_temp_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &TempFacts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run_temp(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs one demosaic-bearing chain over one tile: [`run_chain`] with EXIF
/// ISO (`oracle_run_demo` on the C side).
#[expect(unsafe_code)]
// Same contract as [`run_chain`]: checked buffers, live pointers, the
// chain touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_demo_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &DemoFacts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run_demo(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs one demosaic-plus-temperature chain over one tile: [`run_chain`]
/// with white-balance facts plus EXIF ISO (`oracle_run_demo_temp`).
#[expect(unsafe_code)]
// Same contract as [`run_chain`]: checked buffers, live pointers, the
// chain touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_demo_temp_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &DemoTempFacts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run_demo_temp(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs verbatim `rawprepare` over one tile: commit against the image
/// snapshot, then process; the evolved state comes back beside the pixels.
/// The pipe kind is [`PipeType::Full`] (rawprepare never reads it).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_rawprepare(
    facts: &Facts,
    params: &Params,
    input: TileInput<'_>,
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_params(params)?;
    let names = [RAWPREPARE.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_chain(
        &names,
        &blobs,
        facts,
        input,
        1,
        rin,
        rout,
        PipeType::Full,
        1,
    )
}

/// Runs verbatim `hotpixels` over one tile: commit against the image
/// snapshot (the kind decides `markfixed`), then process; the evolved
/// state comes back beside the pixels. Float input only: upstream reads
/// the `TYPE_FLOAT` buffer unconditionally.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_hotpixels(
    facts: &Facts,
    params: &HotParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_hotparams(params)?;
    let names = [HOTPPIXELS.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    let planes = hotpixels_planes(facts.flags);
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        planes,
        rin,
        rout,
        kind,
        planes,
    )
}

/// Runs verbatim `rawprepare` into verbatim `hotpixels` over one tile:
/// the two-module chain entry. Geometry threads through rawprepare's roi
/// (hotpixels is identity); the caller passes `rin` only. Mosaic runs
/// only: a mono small-RAW would enter hotpixels 4-wide behind rawprepare's
/// 1-wide middle, which no caller needs, so it refuses loudly instead.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the facts are a mono small-RAW; [`OracleError::Chain`] when
/// the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_rawprepare_hotpixels(
    facts: &Facts,
    rawprepare: &Params,
    hotpixels: &HotParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    if hotpixels_planes(facts.flags) != 1 {
        return Err(OracleError::BadInput("two-module chain is mosaic-only"));
    }
    let rp_blob = fill_params(rawprepare)?;
    let hp_blob = fill_hotparams(hotpixels)?;
    let rout = rawprepare_roi_out(facts, rawprepare, rin)?;
    let names = [RAWPREPARE.as_ptr(), HOTPPIXELS.as_ptr()];
    let blobs = [
        rp_blob.as_ptr().cast::<c_void>(),
        hp_blob.as_ptr().cast::<c_void>(),
    ];
    let (output, state) = run_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 1)?;
    Ok((output, state, rout))
}

/// Runs verbatim `cacorrect` over one tight mono tile, straight at explicit
/// params, pipe type, processed maxima, and CFA (no chain): commit against
/// the synthetic snapshot, then process. `fast` sets the FAST pipe bit (the
/// `run_fast` leg); `bayer` marks the image a Bayer RAW for the commit
/// gate (a non-Bayer image copies through, like the scheduler skipping a
/// disabled piece). Float input only: upstream reads the `TYPE_FLOAT`
/// buffer unconditionally.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C side refuses the run.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input holds its tile, the output its own, the maxima
// hold four floats, every pointer stays live for the call.
#[allow(clippy::too_many_arguments)]
pub fn run_cacorrect(
    params: &CaParams,
    kind: PipeType,
    fast: bool,
    processed_maximum: [f32; 4],
    filters: u32,
    bayer: bool,
    input: &[f32],
    width: i32,
    height: i32,
    scale: f32,
) -> Result<Vec<f32>, OracleError> {
    let need = area_of(width, height)?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need];
    let rc = unsafe {
        oracle_cacorrect_run(
            c_int::from(params.avoidshift),
            params.iterations,
            kind.bits(),
            c_int::from(fast),
            processed_maximum.as_ptr(),
            filters,
            c_int::from(bayer),
            input.as_ptr(),
            output.as_mut_ptr(),
            width,
            height,
            scale,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs verbatim `rawprepare` into verbatim `cacorrect` over one tile:
/// the two-module chain entry. Geometry threads through rawprepare's roi
/// (cacorrect's `roi_out` only clamps a negative origin); the caller
/// passes `rin` only. Mosaic runs only, like the hotpixels chain entry.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the facts are a mono small-RAW; [`OracleError::Chain`] when
/// the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_rawprepare_cacorrect(
    facts: &Facts,
    rawprepare: &Params,
    cacorrect: &CaParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    if hotpixels_planes(facts.flags) != 1 {
        return Err(OracleError::BadInput("two-module chain is mosaic-only"));
    }
    let rp_blob = fill_params(rawprepare)?;
    let ca_blob = fill_caprams(cacorrect)?;
    let rout = rawprepare_roi_out(facts, rawprepare, rin)?;
    let names = [RAWPREPARE.as_ptr(), CACORRECT.as_ptr()];
    let blobs = [
        rp_blob.as_ptr().cast::<c_void>(),
        ca_blob.as_ptr().cast::<c_void>(),
    ];
    let (output, state) = run_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 1)?;
    Ok((output, state, rout))
}

/// Runs verbatim cacorrect `modify_roi_out` over `rin` (clamps a negative
/// origin, else identity).
///
/// # Errors
///
/// [`OracleError::BadInput`] when the input roi is malformed.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: one roi in, one roi out, all live.
pub fn cacorrect_roi_out(rin: Roi) -> Result<Roi, OracleError> {
    if rin.width <= 0 || rin.height <= 0 || !rin.scale.is_finite() || rin.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed input roi"));
    }
    let c_rin = rin.abi();
    let mut c_rout = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    unsafe {
        oracle_cacorrect_roi_out(&raw const c_rin, &raw mut c_rout);
    }
    Ok(Roi::from_abi(&c_rout))
}

/// Runs verbatim cacorrect `modify_roi_in` over `rout`: the whole `buf_w`
/// by `buf_h` frame at the origin at scale 1.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the output roi is malformed.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: one roi in, one roi out, all live.
pub fn cacorrect_roi_in(rout: Roi, buf_w: i32, buf_h: i32) -> Result<Roi, OracleError> {
    if rout.width <= 0 || rout.height <= 0 || !rout.scale.is_finite() || rout.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed output roi"));
    }
    let c_rout = rout.abi();
    let mut c_rin = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    unsafe {
        oracle_cacorrect_roi_in(&raw const c_rout, &raw mut c_rin, buf_w, buf_h);
    }
    Ok(Roi::from_abi(&c_rin))
}

/// Runs verbatim `cacorrectrgb` over one tight RGBA tile, straight at
/// explicit params, iscale, and roi scale (no chain): commit against the
/// synthetic snapshot, then process. Float input only: upstream reads the
/// `TYPE_FLOAT` buffer unconditionally.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C side refuses the run.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input holds its tile, the output its own, every
// pointer stays live for the call.
#[allow(clippy::too_many_arguments)]
pub fn run_cacorrectrgb(
    params: &CaRgbParams,
    iscale: f32,
    input: &[f32],
    width: i32,
    height: i32,
    scale: f32,
) -> Result<Vec<f32>, OracleError> {
    let area = area_of(width, height)?;
    let need = area
        .checked_mul(4)
        .ok_or(OracleError::BadInput("area overflows u64"))?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need];
    let rc = unsafe {
        oracle_cacorrectrgb_run(
            params.guide,
            params.radius,
            params.strength,
            params.mode,
            c_int::from(params.refine_manifolds),
            iscale,
            input.as_ptr(),
            output.as_mut_ptr(),
            width,
            height,
            scale,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs the seven-module RAW-head chain (`rawprepare` -> `temperature` ->
/// `highlights` -> `cacorrect` -> `hotpixels` -> `demosaic` ->
/// `cacorrectrgb`, upstream order) over one tile: the chain entry the
/// cacorrectrgb chain gate runs both sides. Geometry threads through
/// rawprepare's roi (every later `roi_out` is the identity here); the
/// caller passes `rin` only. Mosaic runs only, like the hotpixels chain
/// entry.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the facts are a mono small-RAW; [`OracleError::Chain`] when
/// the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_rawprepare_temperature_highlights_cacorrect_hotpixels_demosaic_cacorrectrgb(
    facts: &DemoTempFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    cacorrect: &CaParams,
    hotpixels: &HotParams,
    demosaic: &DemoParams,
    cacorrectrgb: &CaRgbParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let raw_blob = fill_params(rawprepare)?;
    let temp_blob = fill_tempparams(temperature)?;
    let high_blob = fill_hlparams(highlights)?;
    let ca_blob = fill_caprams(cacorrect)?;
    let hot_blob = fill_hotparams(hotpixels)?;
    let demo_blob = fill_demoparams(demosaic)?;
    let rgb_blob = fill_cargbparams(cacorrectrgb)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
        CACORRECT.as_ptr(),
        HOTPPIXELS.as_ptr(),
        DEMOSAIC.as_ptr(),
        CACORRECTRGB.as_ptr(),
    ];
    let blobs = [
        raw_blob.as_ptr().cast::<c_void>(),
        temp_blob.as_ptr().cast::<c_void>(),
        high_blob.as_ptr().cast::<c_void>(),
        ca_blob.as_ptr().cast::<c_void>(),
        hot_blob.as_ptr().cast::<c_void>(),
        demo_blob.as_ptr().cast::<c_void>(),
        rgb_blob.as_ptr().cast::<c_void>(),
    ];
    run_demo_temp_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 4)
        .map(|(output, state)| (output, state, rout))
}

/// Runs verbatim cacorrectrgb `tiling_callback` at explicit params,
/// iscale, and rois, answering `[factor, maxbuf, overhead, overlap,
/// align]` like the other tiling entries.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed.
#[must_use = "the oracle ran for its tiling"]
#[expect(unsafe_code)]
// Fixed shapes: committed scalars in, two rois in, five floats out, all
// live.
pub fn cacorrectrgb_tiling(
    params: &CaRgbParams,
    iscale: f32,
    rin: Roi,
    rout: Roi,
) -> Result<[f32; 5], OracleError> {
    if rin.width <= 0 || rin.height <= 0 || rout.width <= 0 || rout.height <= 0 {
        return Err(OracleError::BadInput("malformed tiling roi"));
    }
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let mut out = [0.0f32; 5];
    unsafe {
        oracle_cacorrectrgb_tiling(
            params.guide,
            params.radius,
            params.strength,
            params.mode,
            c_int::from(params.refine_manifolds),
            iscale,
            &raw const c_rin,
            &raw const c_rout,
            out.as_mut_ptr(),
        );
    }
    Ok(out)
}

/// Runs verbatim `temperature` over one tile: commit against the image
/// snapshot, then process; the evolved state comes back beside the pixels.
/// Float input only: upstream reads the `TYPE_FLOAT` buffer unconditionally.
/// `planes` is scalars per pixel (1 mosaic, 4 non-mosaiced RGBA).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or `planes` is neither 1 nor 4; [`OracleError::Chain`] when the
/// C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_temperature(
    facts: &TempFacts,
    params: &TempParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
    planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    if planes != 1 && planes != 4 {
        return Err(OracleError::BadInput("temperature planes must be 1 or 4"));
    }
    let blob = fill_tempparams(params)?;
    let names = [TEMPERATURE.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_temp_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        planes,
        rin,
        rout,
        kind,
        planes,
    )
}

/// Runs verbatim `rawprepare` into verbatim `temperature` over one tile:
/// the RAW-head chain prefix (upstream runs temperature before hotpixels).
/// Geometry threads through rawprepare's roi (temperature is identity);
/// the caller passes `rin` only. Mosaic runs only.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_rawprepare_temperature(
    facts: &TempFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let rp_blob = fill_params(rawprepare)?;
    let tp_blob = fill_tempparams(temperature)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [RAWPREPARE.as_ptr(), TEMPERATURE.as_ptr()];
    let blobs = [
        rp_blob.as_ptr().cast::<c_void>(),
        tp_blob.as_ptr().cast::<c_void>(),
    ];
    let (output, state) = run_temp_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 1)?;
    Ok((output, state, rout))
}

/// Runs verbatim `rawprepare` into `temperature` into `hotpixels` over one
/// tile: the three-module RAW-head chain in upstream order. Geometry
/// threads through rawprepare's roi (both followers are identity); the
/// caller passes `rin` only. Mosaic runs only: a mono small-RAW would
/// enter hotpixels 4-wide behind 1-wide middles, which no caller needs.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the facts are a mono small-RAW; [`OracleError::Chain`] when
/// the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_rawprepare_temperature_hotpixels(
    facts: &TempFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    hotpixels: &HotParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    if hotpixels_planes(facts.base.flags) != 1 {
        return Err(OracleError::BadInput("three-module chain is mosaic-only"));
    }
    let rp_blob = fill_params(rawprepare)?;
    let tp_blob = fill_tempparams(temperature)?;
    let hp_blob = fill_hotparams(hotpixels)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HOTPPIXELS.as_ptr(),
    ];
    let blobs = [
        rp_blob.as_ptr().cast::<c_void>(),
        tp_blob.as_ptr().cast::<c_void>(),
        hp_blob.as_ptr().cast::<c_void>(),
    ];
    let (output, state) = run_temp_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 1)?;
    Ok((output, state, rout))
}

/// Runs verbatim `highlights` over one tile: commit against the image
/// snapshot, then process; the evolved state comes back beside the
/// pixels. Float mosaic input only, 1-wide: upstream reads the `TYPE_FLOAT`
/// buffer unconditionally and the non-mosaic legs stay out of this wave.
/// The opposed chrominance cache lives in the GUI struct upstream (NULL
/// here), so every run recomputes and parallel test threads share nothing.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_highlights(
    facts: &Facts,
    params: &HlParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_hlparams(params)?;
    let names = [HIGHLIGHTS.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        1,
        rin,
        rout,
        kind,
        1,
    )
}

/// Segment-table probe result: the verbatim combine + segmentize over one
/// caller mask (see `oracle_segmentize_probe` in `highlights_tu.c`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentProbe {
    /// Per-cell ids after combine + segmentize (the `data` plane).
    pub data: Vec<u32>,
    /// Per-slot `(xmin, xmax, ymin, ymax, size)` (`slots` entries).
    pub boxes: Vec<[i32; 5]>,
    /// Next segment index (`nr`, the first free id).
    pub nr: i32,
    /// Slot count the C side allocated.
    pub slots: i32,
}

/// Runs the verbatim morphological combine + segmentize over `mask` (0/1
/// cells, row-major `width` x `height`): `border` cells stay zero, `radius`
/// closes the mask first. `slots` is the caller's segment budget (the C
/// side clamps it to `256..=DT_SEG_ID_MASK - 2`, like
/// `dt_segmentation_init_struct`). The C side touches only its own
/// allocation, so concurrent probes share nothing.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the mask size, dimensions, or slot
/// budget misfits; [`OracleError::Chain`] when the C side fails to allocate
/// or reports a different slot count than the clamped budget.
#[must_use = "the oracle ran for its table"]
#[expect(unsafe_code)]
// Fixed shapes: the mask borrows the caller, both outputs are owned and
// exactly the clamped slot count; the call cannot observe anything else.
pub fn segmentize_probe(
    mask: &[u32],
    width: i32,
    height: i32,
    border: i32,
    radius: i32,
    slots: i32,
) -> Result<SegmentProbe, OracleError> {
    let area = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or(OracleError::BadInput("probe dimensions overflow"))?;
    if mask.len() != area {
        return Err(OracleError::BadInput("probe mask misfits its dimensions"));
    }
    // `dt_segmentation_init_struct`: `MAX(256, MIN(slots, DT_SEG_ID_MASK-2))`.
    let alloc = slots.clamp(256, 0x40000 - 2);
    let cells = usize::try_from(alloc)
        .ok()
        .and_then(|s| s.checked_mul(5))
        .ok_or(OracleError::BadInput("probe slot budget overflows"))?;
    let mut data = vec![0u32; area];
    let mut flat = vec![0 as c_int; cells];
    let mut meta = [0 as c_int; 2];
    let width =
        c_int::try_from(width).map_err(|_| OracleError::BadInput("probe width overflows"))?;
    let height =
        c_int::try_from(height).map_err(|_| OracleError::BadInput("probe height overflows"))?;
    let border =
        c_int::try_from(border).map_err(|_| OracleError::BadInput("probe border overflows"))?;
    let radius =
        c_int::try_from(radius).map_err(|_| OracleError::BadInput("probe radius overflows"))?;
    let slots =
        c_int::try_from(slots).map_err(|_| OracleError::BadInput("probe slots overflow"))?;
    let rc = unsafe {
        oracle_segmentize_probe(
            mask.as_ptr(),
            width,
            height,
            border,
            radius,
            slots,
            data.as_mut_ptr(),
            flat.as_mut_ptr(),
            meta.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    let alloc_c =
        c_int::try_from(alloc).map_err(|_| OracleError::BadInput("probe slots overflow"))?;
    if meta[1] != alloc_c {
        return Err(OracleError::Chain(2));
    }
    let mut boxes = Vec::new();
    let mut base = 0usize;
    while let [Some(xmin), Some(xmax), Some(ymin), Some(ymax), Some(size)] = [
        flat.get(base),
        flat.get(base.saturating_add(1)),
        flat.get(base.saturating_add(2)),
        flat.get(base.saturating_add(3)),
        flat.get(base.saturating_add(4)),
    ] {
        boxes.push([*xmin, *xmax, *ymin, *ymax, *size]);
        base = base.saturating_add(5);
    }
    Ok(SegmentProbe {
        data,
        boxes,
        nr: meta[0],
        slots: meta[1],
    })
}

/// Runs verbatim `rawprepare` into `temperature` into `highlights` over one
/// tile: the RAW-head chain prefix in upstream order. Geometry threads
/// through rawprepare's roi (both followers are identity on these modes);
/// the caller passes `rin` only. Mosaic runs only (see [`run_highlights`]
/// for the opposed-cache note).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_rawprepare_temperature_highlights(
    facts: &TempFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let rp_blob = fill_params(rawprepare)?;
    let tp_blob = fill_tempparams(temperature)?;
    let hl_blob = fill_hlparams(highlights)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
    ];
    let blobs = [
        rp_blob.as_ptr().cast::<c_void>(),
        tp_blob.as_ptr().cast::<c_void>(),
        hl_blob.as_ptr().cast::<c_void>(),
    ];
    run_temp_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 1)
        .map(|(output, state)| (output, state, rout))
}

/// Runs verbatim `demosaic` over one tile: commit against the image
/// snapshot (the kind decides `run_fast`), then process; the evolved state
/// comes back beside the pixels. Float input only: upstream reads the
/// `TYPE_FLOAT` buffer unconditionally. Output is always 4-wide.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_demosaic(
    facts: &DemoFacts,
    params: &DemoParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_demoparams(params)?;
    let names = [DEMOSAIC.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    let planes = demosaic_planes(facts.base.flags);
    run_demo_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        planes,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs the verbatim RAW-head chain `rawprepare` into `temperature` into
/// `highlights` (opposed) into `hotpixels` into `demosaic` over one tile,
/// in upstream order. Geometry threads through rawprepare's roi (every
/// follower is shape-identity here); the caller passes `rin` only. Output
/// is 4-wide.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_rawprepare_temperature_highlights_hotpixels_demosaic(
    facts: &DemoTempFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    hotpixels: &HotParams,
    demosaic: &DemoParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let raw_blob = fill_params(rawprepare)?;
    let temp_blob = fill_tempparams(temperature)?;
    let high_blob = fill_hlparams(highlights)?;
    let hot_blob = fill_hotparams(hotpixels)?;
    let demo_blob = fill_demoparams(demosaic)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
        HOTPPIXELS.as_ptr(),
        DEMOSAIC.as_ptr(),
    ];
    let blobs = [
        raw_blob.as_ptr().cast::<c_void>(),
        temp_blob.as_ptr().cast::<c_void>(),
        high_blob.as_ptr().cast::<c_void>(),
        hot_blob.as_ptr().cast::<c_void>(),
        demo_blob.as_ptr().cast::<c_void>(),
    ];
    run_demo_temp_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 4)
        .map(|(output, state)| (output, state, rout))
}

/// Runs verbatim demosaic `modify_roi_out` for committed `params` over `rin`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C chain refuses the query.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: committed blob in, one roi in, one roi out, all live.
pub fn demosaic_roi_out(facts: &Facts, params: &DemoParams, rin: Roi) -> Result<Roi, OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let blob = fill_demoparams(params)?;
    let mut c_rout = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    let rc = unsafe {
        oracle_roi_map(
            1,
            DEMOSAIC.as_ptr(),
            &raw const c_facts,
            blob.as_ptr().cast::<c_void>(),
            &raw const c_rin,
            &raw mut c_rout,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_rout))
}

/// Runs verbatim demosaic `modify_roi_in` for committed `params` over `rout`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C chain refuses the query.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Same contract as [`demosaic_roi_out`], other direction.
pub fn demosaic_roi_in(facts: &Facts, params: &DemoParams, rout: Roi) -> Result<Roi, OracleError> {
    let c_facts = facts.abi();
    let c_rout = rout.abi();
    let blob = fill_demoparams(params)?;
    let mut c_rin = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    let rc = unsafe {
        oracle_roi_map(
            0,
            DEMOSAIC.as_ptr(),
            &raw const c_facts,
            blob.as_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut c_rin,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_rin))
}

/// Runs verbatim `modify_roi_out` for committed `params` over `rin`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C chain refuses the query.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: committed blob in, one roi in, one roi out, all live.
pub fn rawprepare_roi_out(facts: &Facts, params: &Params, rin: Roi) -> Result<Roi, OracleError> {
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let blob = fill_params(params)?;
    let mut c_rout = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    let rc = unsafe {
        oracle_roi_map(
            1,
            RAWPREPARE.as_ptr(),
            &raw const c_facts,
            blob.as_ptr().cast::<c_void>(),
            &raw const c_rin,
            &raw mut c_rout,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_rout))
}

/// Runs verbatim `modify_roi_in` for committed `params` over `rout`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C chain refuses the query.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Same contract as [`rawprepare_roi_out`], other direction.
pub fn rawprepare_roi_in(facts: &Facts, params: &Params, rout: Roi) -> Result<Roi, OracleError> {
    let c_facts = facts.abi();
    let c_rout = rout.abi();
    let blob = fill_params(params)?;
    let mut c_rin = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    let rc = unsafe {
        oracle_roi_map(
            0,
            RAWPREPARE.as_ptr(),
            &raw const c_facts,
            blob.as_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut c_rin,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_rin))
}

/// Runs verbatim `reload_defaults` for `facts`: the defaults commit falls
/// back to.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C chain refuses the query.
#[must_use = "the oracle ran for its defaults"]
#[expect(unsafe_code)]
// The blob is exactly params-sized; the read helper fills four crop ints,
// four black words, one white word, and one flag, all live locals.
pub fn rawprepare_defaults(facts: &Facts) -> Result<Params, OracleError> {
    let c_facts = facts.abi();
    let size = unsafe { oracle_params_size(RAWPREPARE.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    let rc = unsafe {
        oracle_defaults(
            RAWPREPARE.as_ptr(),
            &raw const c_facts,
            blob.as_mut_ptr().cast::<c_void>(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    let mut crop = [0i32; 4];
    let mut black = [0u16; 4];
    let mut white = 0u16;
    let mut flat = 0 as c_int;
    unsafe {
        oracle_rawprepare_read(
            blob.as_ptr().cast::<c_void>(),
            crop.as_mut_ptr(),
            black.as_mut_ptr(),
            &raw mut white,
            &raw mut flat,
        );
    }
    Ok(Params {
        crop,
        black,
        white,
        flat_field: flat != 0,
    })
}

/// Runs verbatim `_find_coeffs` for `facts`: as-shot multipliers when the
/// capture carries sane ones, else the bogus-daylight matrix leg, else the
/// hardcoded fallback (the preset-table leg is empty here — see the
/// `dt_wb_presets_count` stub row — so preset-less cameras fall through to
/// the fallback exactly as upstream does without a table hit).
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses the query.
#[must_use = "the oracle ran for its coeffs"]
#[expect(unsafe_code)]
// Fixed shapes: facts in, four doubles out, all live.
pub fn temperature_find_coeffs(facts: &TempFacts) -> Result<[f64; 4], OracleError> {
    let c_facts = facts.abi();
    let mut coeffs = [0.0f64; 4];
    let rc = unsafe { oracle_temperature_find_coeffs(&raw const c_facts, coeffs.as_mut_ptr()) };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(coeffs)
}

/// Runs verbatim `_calculate_bogus_daylight_wb` for `facts`: green-
/// normalized daylight multipliers from the camera matrix. Returns the
/// multipliers plus whether the matrix leg ran ([`None`] = unsupported
/// capture or no valid matrix, all-ones multipliers).
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses the query.
#[must_use = "the oracle ran for its multipliers"]
#[expect(unsafe_code)]
// Fixed shapes: facts in, four doubles out, all live.
pub fn temperature_bogus(facts: &TempFacts) -> Result<Option<[f64; 4]>, OracleError> {
    let c_facts = facts.abi();
    let mut bwb = [0.0f64; 4];
    let rc = unsafe { oracle_temperature_bogus(&raw const c_facts, bwb.as_mut_ptr()) };
    // Upstream polarity: 0 = matrix found and used, 1 = unsupported.
    match rc {
        0 => Ok(Some(bwb)),
        1 => Ok(None),
        other => Err(OracleError::Chain(other)),
    }
}

/// Runs verbatim `_temp2mul` for `facts`: temperature + tint to channel
/// multipliers through the prepared camera matrices.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses the query.
#[must_use = "the oracle ran for its multipliers"]
#[expect(unsafe_code)]
// Fixed shapes: facts in, four doubles out, all live.
pub fn temperature_temp_to_mul(
    facts: &TempFacts,
    temp_kelvin: f64,
    tint: f64,
) -> Result<[f64; 4], OracleError> {
    let c_facts = facts.abi();
    let mut mul = [0.0f64; 4];
    let rc = unsafe {
        oracle_temperature_temp2mul(&raw const c_facts, temp_kelvin, tint, mul.as_mut_ptr())
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(mul)
}

/// Runs verbatim `_mul2temp` for `facts`: channel multipliers back to
/// temperature + tint through the prepared camera matrices.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses the query.
#[must_use = "the oracle ran for its temperature"]
#[expect(unsafe_code)]
// Fixed shapes: facts in, two floats out, all live.
pub fn temperature_mul_to_temp(
    facts: &TempFacts,
    coeffs: [f32; 4],
) -> Result<(f32, f32), OracleError> {
    let c_facts = facts.abi();
    let mut temp = 0.0f32;
    let mut tint = 0.0f32;
    let rc = unsafe {
        oracle_temperature_mul2temp(
            &raw const c_facts,
            coeffs[0],
            coeffs[1],
            coeffs[2],
            coeffs[3],
            &raw mut temp,
            &raw mut tint,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((temp, tint))
}

/// Runs verbatim `_temperature_tint_to_XYZ`: temperature + tint to CIE XYZ
/// through the blackbody/daylight spectrum (lcms2 white point included).
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses the query.
#[must_use = "the oracle ran for its white"]
#[expect(unsafe_code)]
// Fixed shapes: two doubles in, three doubles out, all live.
pub fn temperature_tint_xyz(temp_kelvin: f64, tint: f64) -> Result<[f64; 3], OracleError> {
    let mut xyz = [0.0f64; 3];
    let rc = unsafe { oracle_temperature_tint_xyz(temp_kelvin, tint, xyz.as_mut_ptr()) };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(xyz)
}

// ---- colorin (UP1 colorin, 2026-12-02) ----

// The test-only profile registry (csrc/colorin_glue.c) has no locks: the
// verbatim `_get_profile` reads a GList the glue appends to. Upstream guards
// the registry at its callers with `xprofile_lock`; here every colorin entry
// point serializes on one mutex, so parallel test threads never touch the
// list at the same time. This is test-side isolation, not a C stub.
static COLORIN_LOCK: Mutex<()> = Mutex::new(());

/// Mirrors `oracle_color_facts` (`csrc/oracle_abi.h`), field for field.
#[repr(C)]
struct CColorFacts {
    base: CFacts,
    iso: f32,
    wb: [f32; 4],
    xyz_to_cam: [f32; 9],
    has_xyz: c_int,
    d65_color_matrix: [f32; 9],
    has_d65: c_int,
    profile: *const u8,
    profile_size: u32,
    camera_makermodel: [u8; 128],
}

const _: () = assert!(size_of::<CColorFacts>() == 344);

/// Facts the colorin-bearing chain reads: the base snapshot plus EXIF ISO,
/// as-shot white balance, the camera matrix, the DNG-embedded matrix, the
/// embedded ICC bytes, and the camera maker/model string.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorFacts {
    /// Base image facts.
    pub base: Facts,
    /// EXIF ISO (`exif_iso`); 0 when unknown, like upstream's init.
    pub iso: f32,
    /// As-shot white-balance multipliers, R/G/B/G2.
    pub wb: [f32; 4],
    /// XYZ(D65)-to-camera matrix, row-major 3x3; [`None`] marks the slot
    /// invalid.
    pub xyz_to_cam: Option<[f32; 9]>,
    /// DNG-embedded XYZ-to-camera matrix, row-major 3x3; [`None`] when the
    /// file carries none.
    pub d65_color_matrix: Option<[f32; 9]>,
    /// Embedded ICC profile bytes, when the image carries one.
    pub profile: Option<Vec<u8>>,
    /// Camera maker/model as darktable spells it (e.g. `"SONY ILCE-7RM5"`).
    pub camera_makermodel: String,
}

impl ColorFacts {
    fn abi(&self) -> CColorFacts {
        let mut makermodel = [0u8; 128];
        for (slot, byte) in makermodel.iter_mut().zip(self.camera_makermodel.as_bytes()) {
            *slot = *byte;
        }
        CColorFacts {
            base: self.base.abi(),
            iso: self.iso,
            wb: self.wb,
            xyz_to_cam: self.xyz_to_cam.unwrap_or([0.0; 9]),
            has_xyz: c_int::from(self.xyz_to_cam.is_some()),
            d65_color_matrix: self.d65_color_matrix.unwrap_or([0.0; 9]),
            has_d65: c_int::from(self.d65_color_matrix.is_some()),
            profile: self.profile.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
            profile_size: self
                .profile
                .as_ref()
                .map_or(0, |bytes| u32::try_from(bytes.len()).unwrap_or(u32::MAX)),
            camera_makermodel: makermodel,
        }
    }
}

/// colorin parameters, field for field the v8 struct's scalars
/// (`colorin.c:84-95`): profile type + file, intent, gamut-clip profile,
/// blue mapping, working profile, and the RGB-output flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorParams {
    /// Input profile type (`dt_colorspaces_color_profile_type_t` value).
    pub profile_type: i32,
    /// Input ICC file name (type `DT_COLORSPACE_FILE`).
    pub filename: String,
    /// Rendering intent (`dt_iop_color_intent_t` value).
    pub intent: i32,
    /// Gamut-clip profile (`dt_iop_color_normalize_t` value).
    pub normalize: i32,
    /// Legacy blue-channel mapping.
    pub blue_mapping: bool,
    /// Working profile type.
    pub work_type: i32,
    /// Working ICC file name.
    pub filename_work: String,
    /// RGB output (TRUE) vs legacy Lab output (FALSE).
    pub output_rgb: bool,
}

impl ColorParams {
    /// Upstream's introspection defaults after `reload_defaults` resolved the
    /// RAW matrix path (`$DEFAULT`s plus the image-class pick).
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            profile_type: 11, // DT_COLORSPACE_STANDARD_MATRIX
            filename: String::new(),
            intent: 0,    // DT_INTENT_PERCEPTUAL
            normalize: 0, // DT_NORMALIZE_OFF
            blue_mapping: false,
            work_type: 4, // DT_COLORSPACE_LIN_REC2020
            filename_work: String::new(),
            output_rgb: true,
        }
    }
}

#[expect(unsafe_code)]
// Two C strings outlive the call; the blob is sized by the C params table.
fn fill_colorparams(params: &ColorParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(COLORIN.as_ptr()) };
    if size <= 0 {
        return Err(OracleError::Chain(1));
    }
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    let mut blob = vec![0u8; size];
    let filename = CString::new(params.filename.as_str())
        .map_err(|_| OracleError::BadInput("filename holds NUL"))?;
    let filename_work = CString::new(params.filename_work.as_str())
        .map_err(|_| OracleError::BadInput("work filename holds NUL"))?;
    unsafe {
        oracle_colorin_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.profile_type,
            filename.as_ptr(),
            params.intent,
            params.normalize,
            c_int::from(params.blue_mapping),
            params.work_type,
            filename_work.as_ptr(),
            c_int::from(params.output_rgb),
        );
    }
    Ok(blob)
}

/// The committed colorin data colorin's process reads, for gate debugging.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ColorProbe {
    /// Input matrix (`d->cmatrix`).
    pub cmatrix: [f32; 9],
    /// Camera-to-work matrix (`d->rgb_matrix`).
    pub rgb_matrix: [f32; 9],
    /// Gamut-clip matrix (`d->nmatrix`).
    pub nmatrix: [f32; 9],
    /// Clip-to-output matrix (`d->lmatrix`).
    pub lmatrix: [f32; 9],
    /// Work profile input matrix.
    pub work_in: [f32; 9],
    /// Work profile output matrix.
    pub work_out: [f32; 9],
    /// Non-linear TRC present.
    pub nonlinearlut: bool,
    /// RGB output.
    pub output_rgb: bool,
    /// Blue mapping requested.
    pub blue_mapping: bool,
    /// An lcms2 transform was built.
    pub has_xform: bool,
}

/// Runs colorin's upstream commit and returns the prepared data.
#[must_use]
#[allow(clippy::indexing_slicing)]
// Fixed 58-float buffer split by constant offsets.
pub fn probe_colorin(facts: &ColorFacts, params: &ColorParams) -> Option<ColorProbe> {
    let _guard = COLORIN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let c_facts = facts.abi();
    let blob = fill_colorparams(params).ok()?;
    let mut out = [0.0f32; 58];
    #[expect(unsafe_code)]
    // Fixed buffers; the C probe commits into its own stack and copies out.
    let rc = unsafe {
        oracle_colorin_probe(
            &raw const c_facts,
            blob.as_ptr().cast::<c_void>(),
            out.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return None;
    }
    let nine = |base: usize| -> [f32; 9] {
        let mut m = [0.0; 9];
        m.copy_from_slice(&out[base..base + 9]);
        m
    };
    Some(ColorProbe {
        cmatrix: nine(0),
        rgb_matrix: nine(9),
        nmatrix: nine(18),
        lmatrix: nine(27),
        work_in: nine(36),
        work_out: nine(45),
        nonlinearlut: out[54] != 0.0,
        output_rgb: out[55] != 0.0,
        blue_mapping: out[56] != 0.0,
        has_xform: out[57] != 0.0,
    })
}

/// Registers one ICC file as a `DT_COLORSPACE_FILE` profile in the oracle's
/// built-in registry (upstream scans profile directories at init; the oracle
/// registers on demand). Returns false when lcms2 cannot open the file.
#[must_use]
pub fn add_file_profile(path: &str) -> bool {
    let Ok(path) = CString::new(path) else {
        return false;
    };
    let _guard = COLORIN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    #[expect(unsafe_code)]
    // One CString outlives the call; the C side copies the name.
    let rc = unsafe { oracle_colorspaces_add_file_profile(path.as_ptr()) };
    rc == 0
}

#[expect(unsafe_code)]
// Same contract as [`run_chain`]: checked buffers, live pointers, the chain
// touches nothing else.
#[allow(clippy::too_many_arguments)]
fn run_color_chain(
    names: &[*const c_char],
    blobs: &[*const c_void],
    facts: &ColorFacts,
    input: TileInput<'_>,
    in_planes: usize,
    rin: Roi,
    rout: Roi,
    kind: PipeType,
    out_planes: usize,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let _guard = COLORIN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let c_facts = facts.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let (in_ptr, input_is_u16, mut output) =
        prepare_buffers(input, in_planes, rin, rout, out_planes)?;
    let mut state = CStateOut {
        enabled: 0,
        filters: 0,
        xtrans: [0; 36],
        processed_maximum: [0.0; 4],
        p_width: 0,
        p_height: 0,
        temp_enabled: 0,
        temp_coeffs: [0.0; 4],
        temp_late: 0,
        temp_as_shot: [0.0; 4],
        temp_d65: [0.0; 4],
    };
    let count = c_int::try_from(names.len()).map_err(|_| OracleError::Chain(1))?;
    let rc = unsafe {
        oracle_run_color(
            names.as_ptr(),
            blobs.as_ptr(),
            count,
            &raw const c_facts,
            in_ptr,
            input_is_u16,
            &raw const c_rin,
            output.as_mut_ptr().cast::<c_void>(),
            &raw const c_rout,
            &raw mut state,
            kind.bits(),
            c_int::try_from(in_planes).map_err(|_| OracleError::BadInput("planes overflow"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((output, read_state(&state)))
}

/// Runs verbatim `colorin` over one 4-wide tile.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_colorin(
    facts: &ColorFacts,
    params: &ColorParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_colorparams(params)?;
    let names = [COLORIN.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_color_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs the default RAW chain through `colorin`: `rawprepare` into
/// `temperature` into `highlights` (opposed) into `hotpixels` into
/// `demosaic` into `colorin`, in upstream order, over one tile. Output is
/// 4-wide.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_raw_temperature_highlights_hotpixels_demosaic_colorin(
    facts: &ColorFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    hotpixels: &HotParams,
    demosaic: &DemoParams,
    colorin: &ColorParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let raw_blob = fill_params(rawprepare)?;
    let temp_blob = fill_tempparams(temperature)?;
    let high_blob = fill_hlparams(highlights)?;
    let hot_blob = fill_hotparams(hotpixels)?;
    let demo_blob = fill_demoparams(demosaic)?;
    let color_blob = fill_colorparams(colorin)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
        HOTPPIXELS.as_ptr(),
        DEMOSAIC.as_ptr(),
        COLORIN.as_ptr(),
    ];
    let blobs = [
        raw_blob.as_ptr().cast::<c_void>(),
        temp_blob.as_ptr().cast::<c_void>(),
        high_blob.as_ptr().cast::<c_void>(),
        hot_blob.as_ptr().cast::<c_void>(),
        demo_blob.as_ptr().cast::<c_void>(),
        color_blob.as_ptr().cast::<c_void>(),
    ];
    run_color_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 4)
        .map(|(output, state)| (output, state, rout))
}

// ---- colorout / gamma (UP1 colorout, 2026-12-02) ----

/// colorout parameters, field for field the v5 struct (`colorout.c:89-94`):
/// output profile type, its ICC file name, and the rendering intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColoroutParams {
    /// Output profile type (`dt_colorspaces_color_profile_type_t` value).
    pub profile_type: i32,
    /// Output ICC file name (type `DT_COLORSPACE_FILE`).
    pub filename: String,
    /// Rendering intent (`dt_iop_color_intent_t` value).
    pub intent: i32,
}

impl ColoroutParams {
    /// Upstream's introspection default: sRGB, perceptual.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            profile_type: 1, // DT_COLORSPACE_SRGB
            filename: String::new(),
            intent: 0, // DT_INTENT_PERCEPTUAL
        }
    }
}

#[expect(unsafe_code)]
// Two C strings outlive the call; the blob is sized by the C params table.
fn fill_coloroutparams(params: &ColoroutParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(COLOROUT.as_ptr()) };
    if size <= 0 {
        return Err(OracleError::Chain(1));
    }
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    let mut blob = vec![0u8; size];
    let filename = CString::new(params.filename.as_str())
        .map_err(|_| OracleError::BadInput("colorout filename holds NUL"))?;
    unsafe {
        oracle_colorout_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.profile_type,
            filename.as_ptr(),
            params.intent,
        );
    }
    Ok(blob)
}

/// gamma parameters, field for field the v1 struct (`gamma.c:35-38`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GammaParams {
    /// The `gamma` float (unused in normal mode).
    pub gamma: f32,
    /// The `linear` float (unused in normal mode).
    pub linear: f32,
}

impl GammaParams {
    /// Upstream's defaults: both zero.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            gamma: 0.0,
            linear: 0.0,
        }
    }
}

#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes and the fill helper writes
// that struct alone.
fn fill_gammaparams(params: &GammaParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(GAMMA.as_ptr()) };
    if size <= 0 {
        return Err(OracleError::Chain(1));
    }
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_gamma_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.gamma,
            params.linear,
        );
    }
    Ok(blob)
}

/// Runs verbatim `colorout` over one 4-wide tile (Lab in, output RGB out).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_colorout(
    facts: &ColorFacts,
    params: &ColoroutParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_coloroutparams(params)?;
    let names = [COLOROUT.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_color_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs verbatim `gamma` over one 4-wide tile.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_gamma(
    facts: &ColorFacts,
    params: &GammaParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_gammaparams(params)?;
    let names = [GAMMA.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_color_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs the full RAW chain through `colorout`: `rawprepare` → `temperature`
/// → `highlights` → `hotpixels` → `demosaic` → `colorin` → automatic
/// RGB→Lab → `colorout`. Output is 4-wide RGB.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_raw_temperature_highlights_hotpixels_demosaic_colorin_colorout(
    facts: &ColorFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    hotpixels: &HotParams,
    demosaic: &DemoParams,
    colorin: &ColorParams,
    colorout: &ColoroutParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let raw_blob = fill_params(rawprepare)?;
    let temp_blob = fill_tempparams(temperature)?;
    let high_blob = fill_hlparams(highlights)?;
    let hot_blob = fill_hotparams(hotpixels)?;
    let demo_blob = fill_demoparams(demosaic)?;
    let color_blob = fill_colorparams(colorin)?;
    let out_blob = fill_coloroutparams(colorout)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
        HOTPPIXELS.as_ptr(),
        DEMOSAIC.as_ptr(),
        COLORIN.as_ptr(),
        COLOROUT.as_ptr(),
    ];
    let blobs = [
        raw_blob.as_ptr().cast::<c_void>(),
        temp_blob.as_ptr().cast::<c_void>(),
        high_blob.as_ptr().cast::<c_void>(),
        hot_blob.as_ptr().cast::<c_void>(),
        demo_blob.as_ptr().cast::<c_void>(),
        color_blob.as_ptr().cast::<c_void>(),
        out_blob.as_ptr().cast::<c_void>(),
    ];
    run_color_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 4)
        .map(|(output, state)| (output, state, rout))
}

/// Same chain plus the trailing `gamma` stage (8 modules).
///
/// # Errors
///
/// Same contract as
/// [`run_raw_temperature_highlights_hotpixels_demosaic_colorin_colorout`].
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_raw_temperature_highlights_hotpixels_demosaic_colorin_colorout_gamma(
    facts: &ColorFacts,
    rawprepare: &Params,
    temperature: &TempParams,
    highlights: &HlParams,
    hotpixels: &HotParams,
    demosaic: &DemoParams,
    colorin: &ColorParams,
    colorout: &ColoroutParams,
    gamma: &GammaParams,
    kind: PipeType,
    input: TileInput<'_>,
    rin: Roi,
) -> Result<(Vec<f32>, StateOut, Roi), OracleError> {
    let raw_blob = fill_params(rawprepare)?;
    let temp_blob = fill_tempparams(temperature)?;
    let high_blob = fill_hlparams(highlights)?;
    let hot_blob = fill_hotparams(hotpixels)?;
    let demo_blob = fill_demoparams(demosaic)?;
    let color_blob = fill_colorparams(colorin)?;
    let out_blob = fill_coloroutparams(colorout)?;
    let gamma_blob = fill_gammaparams(gamma)?;
    let rout = rawprepare_roi_out(&facts.base, rawprepare, rin)?;
    let names = [
        RAWPREPARE.as_ptr(),
        TEMPERATURE.as_ptr(),
        HIGHLIGHTS.as_ptr(),
        HOTPPIXELS.as_ptr(),
        DEMOSAIC.as_ptr(),
        COLORIN.as_ptr(),
        COLOROUT.as_ptr(),
        GAMMA.as_ptr(),
    ];
    let blobs = [
        raw_blob.as_ptr().cast::<c_void>(),
        temp_blob.as_ptr().cast::<c_void>(),
        high_blob.as_ptr().cast::<c_void>(),
        hot_blob.as_ptr().cast::<c_void>(),
        demo_blob.as_ptr().cast::<c_void>(),
        color_blob.as_ptr().cast::<c_void>(),
        out_blob.as_ptr().cast::<c_void>(),
        gamma_blob.as_ptr().cast::<c_void>(),
    ];
    run_color_chain(&names, &blobs, facts, input, 1, rin, rout, kind, 4)
        .map(|(output, state)| (output, state, rout))
}

// ---- finalscale / dither (B6-1) ----

/// Resample entry selector for [`run_resample`]: plain `resample` (shifts
/// from the output origin).
pub const RESAMPLE_PLAIN: i32 = 0;
/// Resample entry selector for [`run_resample`]: `resample_roi` (export).
pub const RESAMPLE_ROI: i32 = 1;
/// Resample entry selector for [`run_resample`]: `resample_tile`.
pub const RESAMPLE_TILE: i32 = 2;

/// `dt_interpolation_type` codes (`src/common/interpolation.h:27-39`).
pub const INTERP_BILINEAR: i32 = 0;
/// Bicubic filter code.
pub const INTERP_BICUBIC: i32 = 1;
/// Lanczos-2 filter code.
pub const INTERP_LANCZOS2: i32 = 2;
/// Lanczos-3 filter code.
pub const INTERP_LANCZOS3: i32 = 3;

/// `dt_imageio_levels_t` bits (`src/imageio/imageio_common.h:43-58`).
pub const IMAGEIO_INT8: i32 = 0x0;
/// 12-bit integer levels.
pub const IMAGEIO_INT12: i32 = 0x1;
/// 16-bit integer levels.
pub const IMAGEIO_INT16: i32 = 0x2;
/// 32-bit integer levels.
pub const IMAGEIO_INT32: i32 = 0x3;
/// Float levels.
pub const IMAGEIO_FLOAT: i32 = 0x4;
/// Black-and-white levels.
pub const IMAGEIO_BW: i32 = 0x5;
/// 10-bit integer levels.
pub const IMAGEIO_INT10: i32 = 0x6;
/// RGB channel levels.
pub const IMAGEIO_RGB: i32 = 0x100;
/// Gray channel levels.
pub const IMAGEIO_GRAY: i32 = 0x200;

/// `dt_iop_dither_type_t` codes (`src/iop/dither.c:45-65`).
pub const DITHER_RANDOM: i32 = 0;
/// Floyd-Steinberg 1-bit B&W.
pub const DITHER_FS1BIT: i32 = 1;
/// Floyd-Steinberg 1-bit RGB.
pub const DITHER_FS1BIT_COLOR: i32 = 6;
/// Floyd-Steinberg 2-bit gray.
pub const DITHER_FS2BIT_GRAY: i32 = 7;
/// Floyd-Steinberg 2-bit RGB.
pub const DITHER_FS2BIT: i32 = 8;
/// Floyd-Steinberg 4-bit gray.
pub const DITHER_FS4BIT_GRAY: i32 = 2;
/// Floyd-Steinberg 4-bit RGB.
pub const DITHER_FS4BIT: i32 = 9;
/// Floyd-Steinberg 6-bit gray.
pub const DITHER_FS6BIT_GRAY: i32 = 10;
/// Floyd-Steinberg 8-bit RGB.
pub const DITHER_FS8BIT: i32 = 3;
/// Floyd-Steinberg 16-bit RGB.
pub const DITHER_FS16BIT: i32 = 4;
/// Floyd-Steinberg auto.
pub const DITHER_FSAUTO: i32 = 5;
/// Posterize N levels per channel (`0x101`..`0x107`).
pub const DITHER_POSTER_2: i32 = 0x101;
/// Posterize 3 levels.
pub const DITHER_POSTER_3: i32 = 0x102;
/// Posterize 4 levels.
pub const DITHER_POSTER_4: i32 = 0x103;
/// Posterize 5 levels.
pub const DITHER_POSTER_5: i32 = 0x104;
/// Posterize 6 levels.
pub const DITHER_POSTER_6: i32 = 0x105;
/// Posterize 7 levels.
pub const DITHER_POSTER_7: i32 = 0x106;
/// Posterize 8 levels.
pub const DITHER_POSTER_8: i32 = 0x107;

/// finalscale parameters: the single `dummy` int (`finalscale.c:28-33`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FinalscaleParams {
    /// The `dummy` field (no pixel effect).
    pub dummy: i32,
}

/// dither parameters: method code plus random-arm damping
/// (`dither.c:69-82`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DitherParams {
    /// `dt_iop_dither_type_t` code (see `DITHER_*`).
    pub dither_type: i32,
    /// Random-arm damping in dB (`-200.0..=0.0`).
    pub damping: f32,
}

#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes and the fill helper writes
// that struct alone.
fn fill_finalscaleparams(params: &FinalscaleParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(FINALSCALE.as_ptr()) };
    if size <= 0 {
        return Err(OracleError::Chain(1));
    }
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_finalscale_fill(blob.as_mut_ptr().cast::<c_void>(), params.dummy);
    }
    Ok(blob)
}

#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes and the fill helper writes
// that struct alone.
fn fill_ditherparams(params: &DitherParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(DITHER.as_ptr()) };
    if size <= 0 {
        return Err(OracleError::Chain(1));
    }
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_dither_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.dither_type,
            params.damping,
        );
    }
    Ok(blob)
}

/// Interpolator preference name for a filter code (what the shipped config
/// stores under `plugins/lighttable/export/pixel_interpolator`).
fn interp_pref(filter: i32) -> Result<&'static CStr, OracleError> {
    match filter {
        INTERP_BILINEAR => Ok(c"bilinear"),
        INTERP_BICUBIC => Ok(c"bicubic"),
        INTERP_LANCZOS2 => Ok(c"lanczos2"),
        INTERP_LANCZOS3 => Ok(c"lanczos3"),
        _ => Err(OracleError::BadInput("unknown interpolator filter")),
    }
}

/// Runs a verbatim resampler over one tile: `entry` selects
/// `dt_interpolation_resample` / `_roi` / `_tile` ([`RESAMPLE_PLAIN`] /
/// [`RESAMPLE_ROI`] / [`RESAMPLE_TILE`]), `filter` the `INTERP_*` code.
/// Buffers hold exactly their rois (4-wide float).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the entry/filter code is unknown.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller, the output is owned and
// exactly the output region; the call cannot observe anything else.
pub fn run_resample(
    entry: i32,
    filter: i32,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<Vec<f32>, OracleError> {
    if !matches!(entry, RESAMPLE_PLAIN | RESAMPLE_ROI | RESAMPLE_TILE) {
        return Err(OracleError::BadInput("unknown resample entry"));
    }
    let pref = interp_pref(filter)?;
    let in_len = area_of(rin.width, rin.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    let out_len = area_of(rout.width, rout.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    if input.len() < in_len {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; out_len];
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    unsafe {
        oracle_resample(
            entry,
            filter,
            output.as_mut_ptr(),
            &raw const c_rout,
            input.as_ptr(),
            &raw const c_rin,
            pref.as_ptr(),
        );
    }
    Ok(output)
}

/// Runs verbatim `dt_interpolation_compute_pixel4c` for one sample: `input`
/// is a tight `width` x `height` RGBA image, `(x, y)` the sample position.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the buffer is short or the filter code
/// is unknown.
#[must_use = "the oracle ran for its sample"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller, four floats come back.
pub fn run_pixel4c(
    filter: i32,
    input: &[f32],
    width: i32,
    height: i32,
    x: f32,
    y: f32,
) -> Result<[f32; 4], OracleError> {
    interp_pref(filter)?;
    let need = area_of(width, height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut out = [0.0f32; 4];
    unsafe {
        oracle_pixel4c(
            filter,
            input.as_ptr(),
            out.as_mut_ptr(),
            x,
            y,
            width,
            height,
        );
    }
    Ok(out)
}

/// Runs verbatim dither (commit + process) over one tile: identity
/// geometry at `scale`, `levels` the `IMAGEIO_*` bits, `fast` selecting
/// the fast Floyd-Steinberg arm when nonzero.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the buffer is short or the extent is
/// malformed; [`OracleError::Chain`] when the C entry refuses the run.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller, the output is owned and
// exactly the tile; the call cannot observe anything else.
#[allow(clippy::too_many_arguments)]
pub fn run_dither(
    params: &DitherParams,
    kind: PipeType,
    levels: i32,
    input: &[f32],
    width: i32,
    height: i32,
    scale: f32,
    fast: bool,
) -> Result<Vec<f32>, OracleError> {
    let need = area_of(width, height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("tile area overflows"))?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need];
    let rc = unsafe {
        oracle_dither_run(
            params.dither_type,
            params.damping,
            kind.bits(),
            levels,
            input.as_ptr(),
            output.as_mut_ptr(),
            width,
            height,
            scale,
            c_int::from(fast),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs one verbatim display stage over one tile through the chain runner:
/// `name` selects the module row ([`DITHER`]; `finalscale` stays out of the
/// chain — its scale-changing geometry has no chain counterpart), `blob`
/// the params blob from `fill_*params`, `levels` the `IMAGEIO_*` bits,
/// `fast` the FAST bit. Float input only, 4-wide.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_display_stage(
    name: &CStr,
    blob: &[u8],
    facts: &Facts,
    kind: PipeType,
    levels: i32,
    input: &[f32],
    rin: Roi,
    rout: Roi,
    fast: bool,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let names = [name.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_display_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
        levels,
        fast,
    )
}

/// Fills one finalscale params blob through the C helper, so Rust never
/// mirrors the C struct layout.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side reports no params size.
#[must_use = "the oracle filled a blob"]
pub fn finalscale_blob(params: &FinalscaleParams) -> Result<Vec<u8>, OracleError> {
    fill_finalscaleparams(params)
}

/// Fills one dither params blob through the C helper, so Rust never
/// mirrors the C struct layout.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side reports no params size.
#[must_use = "the oracle filled a blob"]
pub fn dither_blob(params: &DitherParams) -> Result<Vec<u8>, OracleError> {
    fill_ditherparams(params)
}

/// Manual exposure mode (`EXPOSURE_MODE_MANUAL`).
pub const EXPOSURE_MANUAL: i32 = 0;
/// Automatic (deflicker) exposure mode (`EXPOSURE_MODE_DEFLICKER`).
pub const EXPOSURE_DEFLICKER: i32 = 1;
/// Deflicker histogram bins (`DEFLICKER_BINS_COUNT`).
pub const EXPOSURE_BINS: usize = 65536;

/// Exposure params for [`run_exposure`]: mirrors
/// `dt_iop_exposure_params_t` field by field, so Rust never mirrors the C
/// struct layout.
#[derive(Debug, Clone, Copy)]
pub struct ExposureParams {
    /// [`EXPOSURE_MANUAL`] or [`EXPOSURE_DEFLICKER`].
    pub mode: i32,
    /// Black level correction.
    pub black: f32,
    /// Exposure slider (EV).
    pub exposure: f32,
    /// Deflicker percentile.
    pub percentile: f32,
    /// Deflicker target level (EV).
    pub target: f32,
    /// Compensate the in-camera exposure bias.
    pub comp_bias: bool,
    /// Compensate the highlight-preservation mode.
    pub comp_hilite: bool,
}

/// Image facts for [`run_exposure`]: the cached-image fields the verbatim
/// fragments read, plus the committed sensor levels and the
/// workflow/instance answers the stubs serve.
#[derive(Debug, Clone, Copy)]
pub struct ExposureFacts {
    /// Raw buffer width and height (stride = width).
    pub width: i32,
    /// Raw buffer height.
    pub height: i32,
    /// Loader crop: left, top, right, bottom.
    pub crop: [i32; 4],
    /// `DT_IMAGE_*` flag bits.
    pub flags: i32,
    /// Stored buffer channels (1 mono, 4 float).
    pub buf_channels: i32,
    /// Stored buffer scalar type.
    pub buf_datatype: BufferType,
    /// In-camera exposure bias (EV).
    pub exif_bias: f32,
    /// Withheld highlight-preservation exposure (EV).
    pub exif_hilite: f32,
    /// DNG baseline exposure (EV).
    pub baseline: f32,
    /// Committed sensor black level (`dsc.rawprepare`).
    pub raw_black: u16,
    /// Committed sensor white point (`dsc.rawprepare`).
    pub raw_white: u16,
    /// `dt_is_scene_referred` answer.
    pub scene_referred: bool,
    /// `dt_iop_is_first_instance` answer.
    pub first_instance: bool,
    /// Instance multi-priority.
    pub multi_priority: i32,
}

/// Output of [`run_exposure`]: the processed tile plus every probe the
/// gates compare.
#[derive(Debug, Clone)]
pub struct ExposureOut {
    /// Processed RGBA tile, `width` by `height`.
    pub pixels: Vec<f32>,
    /// Applied black level (`d->black`).
    pub black: f32,
    /// Applied scale (`d->scale`).
    pub scale: f32,
    /// Applied exposure: the deflicker correction when a histogram
    /// exists, else the manual total.
    pub correction: f32,
    /// Linear record validity (`piece->linear.valid`).
    pub valid: bool,
    /// Linear record offset/scale/compensation.
    pub offset: f32,
    /// Linear record scale.
    pub lscale: f32,
    /// Linear record compensation.
    pub comp: f32,
    /// Processed maxima after the run.
    pub pmax: [f32; 4],
    /// Histogram bins ([`EXPOSURE_BINS`]), iff `want_bins`.
    pub bins: Option<Vec<u32>>,
    /// Sampled pixels (0 without a histogram).
    pub pixels_sampled: u32,
}

/// Runs verbatim exposure init/commit/process over one RGBA float tile:
/// `raw` is the `facts`-sized u16 mosaic the deflicker histogram bins,
/// `input` the `width` by `height` RGBA tile. `want_bins` also copies the
/// 65536-bin histogram out.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or a buffer is
/// short; [`OracleError::Chain`] when the C side reports failure.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: both inputs borrow the caller, every output is owned and
// exactly its region; the call cannot observe anything else.
pub fn run_exposure(
    params: &ExposureParams,
    facts: &ExposureFacts,
    raw: &[u16],
    input: &[f32],
    width: i32,
    height: i32,
    want_bins: bool,
) -> Result<ExposureOut, OracleError> {
    let raw_need = area_of(facts.width, facts.height)?;
    if raw.len() < raw_need {
        return Err(OracleError::BadInput("raw buffer short"));
    }
    let need = area_of(width, height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("tile area overflows"))?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need];
    let mut black = 0.0f32;
    let mut scale = 0.0f32;
    let mut correction = 0.0f32;
    let mut valid = 0 as c_int;
    let mut offset = 0.0f32;
    let mut lscale = 0.0f32;
    let mut comp = 0.0f32;
    let mut pmax = [0.0f32; 4];
    let mut bins = vec![0u32; EXPOSURE_BINS];
    let mut pixels_sampled = 0u32;
    let rc = unsafe {
        oracle_exposure_run(
            params.mode,
            params.black,
            params.exposure,
            params.percentile,
            params.target,
            c_int::from(params.comp_bias),
            c_int::from(params.comp_hilite),
            facts.width,
            facts.height,
            facts.crop[0],
            facts.crop[1],
            facts.crop[2],
            facts.crop[3],
            facts.flags,
            facts.buf_channels,
            facts.buf_datatype.abi(),
            facts.exif_bias,
            facts.exif_hilite,
            facts.baseline,
            raw.as_ptr(),
            facts.raw_black,
            facts.raw_white,
            c_int::from(facts.scene_referred),
            c_int::from(facts.first_instance),
            facts.multi_priority,
            input.as_ptr(),
            output.as_mut_ptr(),
            width,
            height,
            &raw mut black,
            &raw mut scale,
            &raw mut correction,
            &raw mut valid,
            &raw mut offset,
            &raw mut lscale,
            &raw mut comp,
            pmax.as_mut_ptr(),
            if want_bins {
                bins.as_mut_ptr()
            } else {
                std::ptr::null_mut()
            },
            &raw mut pixels_sampled,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(ExposureOut {
        pixels: output,
        black,
        scale,
        correction,
        valid: valid != 0,
        offset,
        lscale,
        comp,
        pmax,
        bins: want_bins.then_some(bins),
        pixels_sampled,
    })
}

/// Exposure defaults reported by [`exposure_defaults`]: the seven params
/// after verbatim `reload_defaults` (percentile/target prove untouched by
/// coming back as their entry sentinels).
#[derive(Debug, Clone, Copy)]
pub struct ExposureDefaults {
    /// Default mode code.
    pub mode: i32,
    /// Default exposure slider.
    pub exposure: f32,
    /// Default black level.
    pub black: f32,
    /// Percentile after the run (sentinel iff untouched).
    pub percentile: f32,
    /// Target level after the run (sentinel iff untouched).
    pub target: f32,
    /// Default bias compensation switch.
    pub comp_bias: bool,
    /// Default highlight compensation switch.
    pub comp_hilite: bool,
}

/// Runs verbatim exposure `reload_defaults` at explicit image flags,
/// baseline, workflow answer, instance answers, and reports the seven
/// params back.
#[must_use = "the oracle ran for its defaults"]
#[expect(unsafe_code)]
// Fixed shapes: every output is one scalar; the call cannot observe
// anything else.
pub fn exposure_defaults(
    flags: i32,
    baseline: f32,
    scene_referred: bool,
    first_instance: bool,
    multi_priority: i32,
) -> ExposureDefaults {
    let mut mode = 0 as c_int;
    let mut exposure = 0.0f32;
    let mut black = 0.0f32;
    let mut percentile = 0.0f32;
    let mut target = 0.0f32;
    let mut comp_bias = 0 as c_int;
    let mut comp_hilite = 0 as c_int;
    unsafe {
        oracle_exposure_defaults(
            flags,
            baseline,
            c_int::from(scene_referred),
            c_int::from(first_instance),
            multi_priority,
            &raw mut mode,
            &raw mut exposure,
            &raw mut black,
            &raw mut percentile,
            &raw mut target,
            &raw mut comp_bias,
            &raw mut comp_hilite,
        );
    }
    ExposureDefaults {
        mode,
        exposure,
        black,
        percentile,
        target,
        comp_bias: comp_bias != 0,
        comp_hilite: comp_hilite != 0,
    }
}

/// Lensfun correction method codes (`dt_iop_lens_method_t`).
pub const LENS_METHOD_EMBEDDED_METADATA: i32 = 0;
/// Lensfun database method (the upstream default).
pub const LENS_METHOD_LENSFUN: i32 = 1;
/// Manual vignette only.
pub const LENS_METHOD_ONLYVIGNETTE: i32 = 2;

/// Lensfun correction selector bits (`dt_iop_lens_modify_flag_t`).
pub const LENS_MODIFY_TCA: i32 = 1;
/// Vignetting selector bit.
pub const LENS_MODIFY_VIGNETTING: i32 = 2;
/// Distortion selector bit.
pub const LENS_MODIFY_DISTORTION: i32 = 4;
/// All three corrections (`DT_IOP_LENS_MODFLAG_ALL`).
pub const LENS_MODFLAG_ALL: i32 = 7;
/// Distortion + TCA.
pub const LENS_MODFLAG_DIST_TCA: i32 = 5;
/// Distortion + vignetting.
pub const LENS_MODFLAG_DIST_VIGN: i32 = 6;
/// TCA + vignetting.
pub const LENS_MODFLAG_TCA_VIGN: i32 = 3;

/// Correct mode (`DT_IOP_LENS_MODE_CORRECT`).
pub const LENS_MODE_CORRECT: i32 = 0;
/// Distort (reverse) mode.
pub const LENS_MODE_DISTORT: i32 = 1;

/// Target geometry codes (`dt_iop_lens_lenstype_t`, same values as `lfLensType`).
pub const LENS_GEOM_RECTILINEAR: i32 = 1;
/// Fisheye target geometry.
pub const LENS_GEOM_FISHEYE: i32 = 2;

/// lensfun modifier legs reported by `_get_modifier` (`LF_MODIFY_*`).
pub const LF_MODIFY_TCA: i32 = 0x0000_0001;
/// Vignetting leg bit.
pub const LF_MODIFY_VIGNETTING: i32 = 0x0000_0002;
/// Distortion leg bit.
pub const LF_MODIFY_DISTORTION: i32 = 0x0000_0008;
/// Projection-transform leg bit.
pub const LF_MODIFY_GEOMETRY: i32 = 0x0000_0010;
/// Extra-resize leg bit.
pub const LF_MODIFY_SCALE: i32 = 0x0000_0020;

// Resampling filter ids live with the resample boundary (`INTERP_BICUBIC`
// etc.); the lens entries report them through `filter_id`.
/// Fixed camera/lens name capacity (`char[128]` on both sides).
pub const LENS_NAME_CAP: usize = 128;

/// One lensfun database, loaded from an explicit directory (the nail data).
/// RAII: drop unloads it. `Send` but not `Sync`: the C plugin lock only
/// serializes the verbatim find/modifier pairs, it does not make the handle
/// safe to share across threads (unlike the product-side `LensfunDb`, which
/// carries its own mutex and stays `Send + Sync`).
pub struct NailDb {
    ptr: *mut c_void,
}

// Send: the handle is transferred whole between threads, never aliased.
// No Sync impl by design (see the type docs).
#[expect(unsafe_code)]
unsafe impl Send for NailDb {}
#[expect(unsafe_code)]
impl Drop for NailDb {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `oracle_lens_db_load` (non-NULL by
        // construction) and is unloaded exactly once here; no other user
        // exists because the handle is `!Sync` and every entry borrows it.
        unsafe {
            oracle_lens_db_unload(self.ptr);
        }
    }
}

/// Serializes database loads: lensfun parsing briefly switches `LC_NUMERIC`
/// process-wide, so two threads must not load at once (finds do not parse).
static LOAD_LOCK: Mutex<()> = Mutex::new(());

impl NailDb {
    /// Loads every `*.xml` in `dir`.
    ///
    /// # Errors
    ///
    /// [`OracleError::BadInput`] when the path holds a NUL byte;
    /// [`OracleError::Chain`] when nothing loads.
    #[expect(unsafe_code)]
    // Fixed shapes: the path is the only input; the handle is the output.
    pub fn load_dir(dir: &std::path::Path) -> Result<Self, OracleError> {
        use std::os::unix::ffi::OsStrExt as _;
        let bytes = dir.as_os_str().as_bytes();
        let c_dir = CString::new(bytes).map_err(|_| OracleError::BadInput("nail dir holds NUL"))?;
        let _guard = LOAD_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: `c_dir` outlives the call; the lock serializes us against
        // every other load; NULL (nothing loaded) never escapes.
        let ptr = unsafe { oracle_lens_db_load(c_dir.as_ptr()) };
        if ptr.is_null() {
            return Err(OracleError::Chain(1));
        }
        Ok(Self { ptr })
    }

    /// Handle for the entries below.
    fn as_ptr(&self) -> *const c_void {
        self.ptr.cast_const()
    }
}

/// Database stats over a [`NailDb`] handle or the default search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Four independent query hits, mirroring four C ints 1:1; no bit-packing.
#[expect(clippy::struct_excessive_bools)]
pub struct LensDbStats {
    /// Camera entries loaded.
    pub cameras: i32,
    /// Lens entries loaded.
    pub lenses: i32,
    /// Mount entries loaded.
    pub mounts: i32,
    /// `FindCamerasExt("Canon", "Canon EOS R5")` hits.
    pub r5: bool,
    /// `FindCamerasExt("Sony", "ILCE-7RM5")` hits.
    pub rm5: bool,
    /// `FindCamerasExt("Hasselblad", "X2D 100C")` hits (absent from the nail data).
    pub x2d: bool,
    /// `FindCamerasExt("ORACLE", "ISOLATION PROBE")` hits (the isolation marker).
    pub probe: bool,
}

/// Stats over a caller-owned database handle.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side reports failure (unreachable with
/// a live handle; the guard is defensive).
#[must_use = "the oracle ran for its stats"]
#[expect(unsafe_code)]
// Fixed shapes: seven scalar outputs; the call cannot observe anything else.
pub fn lens_db_stats(db: &NailDb) -> Result<LensDbStats, OracleError> {
    let mut ncam = 0 as c_int;
    let mut nlens = 0 as c_int;
    let mut nmount = 0 as c_int;
    let mut r5 = 0 as c_int;
    let mut rm5 = 0 as c_int;
    let mut x2d = 0 as c_int;
    let mut probe = 0 as c_int;
    // SAFETY: `db` is live (borrowed); every out-pointer is a valid local.
    let rc = unsafe {
        oracle_lens_db_stats(
            db.as_ptr(),
            &raw mut ncam,
            &raw mut nlens,
            &raw mut nmount,
            &raw mut r5,
            &raw mut rm5,
            &raw mut x2d,
            &raw mut probe,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensDbStats {
        cameras: ncam,
        lenses: nlens,
        mounts: nmount,
        r5: r5 != 0,
        rm5: rm5 != 0,
        x2d: x2d != 0,
        probe: probe != 0,
    })
}

/// Default-search stats for the isolation child ONLY: a bare `lfDatabase::Load()`
/// under the child's `XDG_DATA_HOME`. Returns `Ok(None)` when no data loads
/// anywhere (the parent skips, it does not fail).
///
/// # Errors
///
/// [`OracleError::Chain`] on misuse (unreachable: all outputs are locals).
#[must_use = "the oracle ran for its stats"]
#[expect(unsafe_code)]
// Fixed shapes: seven scalar outputs; the call cannot observe anything else.
pub fn lens_default_db_stats() -> Result<Option<LensDbStats>, OracleError> {
    let _guard = LOAD_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut ncam = 0 as c_int;
    let mut nlens = 0 as c_int;
    let mut nmount = 0 as c_int;
    let mut r5 = 0 as c_int;
    let mut rm5 = 0 as c_int;
    let mut x2d = 0 as c_int;
    let mut probe = 0 as c_int;
    // SAFETY: every out-pointer is a valid local; the lock serializes the
    // parse against concurrent loads in this process.
    let rc = unsafe {
        oracle_lens_default_db_stats(
            &raw mut ncam,
            &raw mut nlens,
            &raw mut nmount,
            &raw mut r5,
            &raw mut rm5,
            &raw mut x2d,
            &raw mut probe,
        )
    };
    if rc != 0 {
        return Ok(None);
    }
    Ok(Some(LensDbStats {
        cameras: ncam,
        lenses: nlens,
        mounts: nmount,
        r5: r5 != 0,
        rm5: rm5 != 0,
        x2d: x2d != 0,
        probe: probe != 0,
    }))
}

/// Lens EXIF facts for [`lens_defaults`]: the cached-image fields the
/// verbatim `reload_defaults` reads.
#[derive(Debug, Clone)]
pub struct LensExifFacts {
    /// EXIF maker string.
    pub maker: String,
    /// EXIF model string.
    pub model: String,
    /// EXIF lens string (pre-sanitize; the verbatim `_lens_sanitize` runs inside).
    pub lens: String,
    /// Focal length in mm.
    pub focal: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focus distance in meters (0 = unknown).
    pub focus_distance: f32,
    /// EXIF crop factor.
    pub crop: f32,
    /// Monochrome image flag.
    pub monochrome: bool,
    /// `exif_correction_type` (0 = none; nonzero flips the embedded method arm).
    pub correction: i32,
    /// Full frame width/height (the autoscale probe reads them).
    pub full_w: i32,
    /// Full frame height.
    pub full_h: i32,
}

/// Lens defaults reported by [`lens_defaults`]: the ten fields verbatim
/// `reload_defaults` writes back.
#[derive(Debug, Clone)]
pub struct LensDefaults {
    /// Sanitized lens name (up to 127 bytes).
    pub lens: String,
    /// Camera name.
    pub camera: String,
    /// Crop factor (database value when the camera matches).
    pub crop: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focal length in mm.
    pub focal: f32,
    /// Autoscale for the matched lens (1.0 without a match).
    pub scale: f32,
    /// Correction selector after the monochrome strip.
    pub modify_flags: i32,
    /// Focus distance (1000.0 when EXIF reports 0).
    pub distance: f32,
    /// Target geometry code.
    pub target_geom: i32,
    /// Correction method code.
    pub method: i32,
}

/// Reads a NUL-terminated C string out (lossy: EXIF bytes are not guaranteed
/// UTF-8, and the nail data is ASCII in practice).
fn c_chars_to_string(buf: &[c_char]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let mut bytes = Vec::with_capacity(end);
    for c in buf.iter().take(end) {
        bytes.push(c.cast_unsigned());
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Runs verbatim lens `reload_defaults` at explicit EXIF facts and frame
/// size, reporting the ten fields back.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte;
/// [`OracleError::Chain`] when the C side reports failure.
#[must_use = "the oracle ran for its defaults"]
#[expect(unsafe_code)]
// Fixed shapes: the facts borrow the caller, every output is owned.
pub fn lens_defaults(db: &NailDb, facts: &LensExifFacts) -> Result<LensDefaults, OracleError> {
    check_full_dims(facts.full_w, facts.full_h)?;
    let maker =
        CString::new(facts.maker.as_str()).map_err(|_| OracleError::BadInput("maker holds NUL"))?;
    let model =
        CString::new(facts.model.as_str()).map_err(|_| OracleError::BadInput("model holds NUL"))?;
    let lens =
        CString::new(facts.lens.as_str()).map_err(|_| OracleError::BadInput("lens holds NUL"))?;
    let mut out_lens = [0 as c_char; LENS_NAME_CAP];
    let mut out_camera = [0 as c_char; LENS_NAME_CAP];
    let mut crop = 0.0f32;
    let mut aperture = 0.0f32;
    let mut focal = 0.0f32;
    let mut scale = 0.0f32;
    let mut modify_flags = 0 as c_int;
    let mut distance = 0.0f32;
    let mut target_geom = 0 as c_int;
    let mut method = 0 as c_int;
    // SAFETY: `db` is live; strings outlive the call; every out-pointer is
    // a valid local; the two name buffers are exactly the 128 bytes the C
    // side fills with `memcpy`.
    let rc = unsafe {
        oracle_lens_defaults(
            db.as_ptr(),
            maker.as_ptr(),
            model.as_ptr(),
            lens.as_ptr(),
            facts.focal,
            facts.aperture,
            facts.focus_distance,
            facts.crop,
            c_int::from(facts.monochrome),
            facts.correction,
            facts.full_w,
            facts.full_h,
            out_lens.as_mut_ptr(),
            out_camera.as_mut_ptr(),
            &raw mut crop,
            &raw mut aperture,
            &raw mut focal,
            &raw mut scale,
            &raw mut modify_flags,
            &raw mut distance,
            &raw mut target_geom,
            &raw mut method,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensDefaults {
        lens: c_chars_to_string(&out_lens),
        camera: c_chars_to_string(&out_camera),
        crop,
        aperture,
        focal,
        scale,
        modify_flags,
        distance,
        target_geom,
        method,
    })
}

/// Verbatim `_lens_sanitize` over one string (truncates at the first ` or `
/// or ` (`, position 0 keeps the whole string).
///
/// # Errors
///
/// [`OracleError::BadInput`] when the input holds a NUL byte or is too long;
/// [`OracleError::Chain`] when the C side reports failure.
#[must_use = "the oracle ran for its string"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller; the output is owned.
pub fn lens_sanitize(input: &str) -> Result<String, OracleError> {
    let c_in =
        CString::new(input).map_err(|_| OracleError::BadInput("sanitize input holds NUL"))?;
    let mut out = vec![0 as c_char; input.len() + 1];
    let out_len =
        c_int::try_from(out.len()).map_err(|_| OracleError::BadInput("input too long"))?;
    // SAFETY: `c_in` outlives the call; `out` fits any truncation of the
    // input (the sanitizer only shortens); the C side NUL-terminates.
    let rc = unsafe { oracle_lens_sanitize(c_in.as_ptr(), out.as_mut_ptr(), out_len) };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(c_chars_to_string(&out))
}

/// Lens params for the lens entries: mirrors `dt_iop_lens_params_t` field by
/// field, so Rust never mirrors the C struct layout (the reserved pair stays
/// zeroed). Over-long names truncate at 127 bytes via the verbatim
/// `dt_strlcpy_to_fixed`, exactly like upstream.
#[derive(Debug, Clone)]
pub struct LensParams {
    /// Correction method code.
    pub method: i32,
    /// Correction selector.
    pub modify_flags: i32,
    /// Correct/distort mode.
    pub inverse: i32,
    /// Extra scale factor.
    pub scale: f32,
    /// Crop factor.
    pub crop: f32,
    /// Focal length in mm.
    pub focal: f32,
    /// Aperture f-number.
    pub aperture: f32,
    /// Focus distance in meters.
    pub distance: f32,
    /// Target geometry code.
    pub target_geom: i32,
    /// Camera name.
    pub camera: String,
    /// Lens name.
    pub lens: String,
    /// Manual TCA override switch.
    pub tca_override: bool,
    /// Manual TCA red factor.
    pub tca_r: f32,
    /// Manual TCA blue factor.
    pub tca_b: f32,
    /// Embedded-metadata distortion fine-tune (hashed, unread on this path).
    pub cor_dist_ft: f32,
    /// Embedded-metadata vignetting fine-tune.
    pub cor_vig_ft: f32,
    /// Embedded-metadata TCA-red fine-tune.
    pub cor_ca_r_ft: f32,
    /// Embedded-metadata TCA-blue fine-tune.
    pub cor_ca_b_ft: f32,
    /// Embedded-metadata v1 image scale (kept for compatibility).
    pub scale_md_v1: f32,
    /// Embedded-metadata algorithm version.
    pub md_version: i32,
    /// Embedded-metadata image scale.
    pub scale_md: f32,
    /// Whether the params were user-set (FALSE takes the defaults leg).
    pub has_been_set: bool,
    /// Manual vignette strength.
    pub v_strength: f32,
    /// Manual vignette radius.
    pub v_radius: f32,
    /// Manual vignette steepness.
    pub v_steepness: f32,
}

impl Default for LensParams {
    /// Neutral params: Lensfun method, all corrections, correct mode,
    /// unit scales, rectilinear target, no TCA override, manual vignette
    /// off, params marked set.
    fn default() -> Self {
        Self {
            method: LENS_METHOD_LENSFUN,
            modify_flags: LENS_MODFLAG_ALL,
            inverse: LENS_MODE_CORRECT,
            scale: 1.0,
            crop: 1.0,
            focal: 0.0,
            aperture: 0.0,
            distance: 0.0,
            target_geom: LENS_GEOM_RECTILINEAR,
            camera: String::new(),
            lens: String::new(),
            tca_override: false,
            tca_r: 1.0,
            tca_b: 1.0,
            cor_dist_ft: 1.0,
            cor_vig_ft: 1.0,
            cor_ca_r_ft: 1.0,
            cor_ca_b_ft: 1.0,
            scale_md_v1: 1.0,
            md_version: 0,
            scale_md: 1.0,
            has_been_set: true,
            v_strength: 0.0,
            v_radius: 0.5,
            v_steepness: 0.5,
        }
    }
}

/// Frame facts for the lens work entries.
#[derive(Debug, Clone, Copy)]
pub struct LensFacts {
    /// `DT_IMAGE_*` flag bits.
    pub flags: i32,
    /// `exif_correction_type` (0 = none).
    pub correction: i32,
    /// Full frame width/height.
    pub full_w: i32,
    /// Full frame height.
    pub full_h: i32,
}

/// Region of interest for the lens entries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensRoi {
    /// Left offset in full-frame pixels.
    pub x: i32,
    /// Top offset in full-frame pixels.
    pub y: i32,
    /// Width in pixels (at least 1).
    pub w: i32,
    /// Height in pixels (at least 1).
    pub h: i32,
    /// Pipe scale.
    pub scale: f32,
}

/// Output of [`lens_commit`]: the committed data with the modifier and
/// autoscale probes.
#[derive(Debug, Clone)]
// Four independent commit flags, mirroring four C ints 1:1; no bit-packing.
#[expect(clippy::struct_excessive_bools)]
pub struct LensCommit {
    /// Committed method code.
    pub method: i32,
    /// Committed selector (TCA stripped on monochrome).
    pub modify_flags: i32,
    /// Committed params hash.
    pub hash: u64,
    /// Committed manual vignette triple.
    pub v: [f32; 3],
    /// Whether a lens entry matched.
    pub lens_found: bool,
    /// Whether a camera entry matched.
    pub cam_found: bool,
    /// Committed crop factor.
    pub crop: f32,
    /// Committed focal length.
    pub focal: f32,
    /// Committed aperture.
    pub aperture: f32,
    /// Committed focus distance.
    pub distance: f32,
    /// Committed target geometry.
    pub target_geom: i32,
    /// Whether NaN guards are armed.
    pub do_nan: bool,
    /// Whether the manual TCA override is armed.
    pub tca_override: bool,
    /// lensfun legs actually armed (`LF_MODIFY_*` bits).
    pub mods_done: i32,
    /// Autoscale for the match (-1.0 without a camera match).
    pub autoscale: f32,
}

/// Output of [`run_lens`]: the processed tile plus the run probes.
#[derive(Debug, Clone)]
pub struct LensRun {
    /// Processed RGBA tile, `roi_out` sized.
    pub pixels: Vec<f32>,
    /// lensfun legs actually armed (`LF_MODIFY_*` bits).
    pub mods_done: i32,
    /// Autoscale for the match (-1.0 without a camera match).
    pub autoscale: f32,
    /// Coordinate grid step (-1 when never built or released).
    pub grid_coords: i32,
    /// Vignetting grid step (-1 when never built or released).
    pub grid_vig: i32,
    /// Resampling filter id actually used.
    pub filter_id: i32,
}

/// Output of [`lens_distort_mask`]: the warped mask plus the filter probe.
#[derive(Debug, Clone)]
pub struct LensMaskRun {
    /// Warped single-channel plane, `roi_out` sized.
    pub pixels: Vec<f32>,
    /// Resampling filter id actually used.
    pub filter_id: i32,
}

// Emits one full lens entry call: the database, one `LensParams` spread
// into its 24 scalars (in `dt_iop_lens_params_t` field order), the frame
// facts, then the caller's trailing args. The two CStrings are built by the
// caller and must outlive the FFI call.
macro_rules! lens_call {
    ($f:ident, $db:expr, $p:expr, $camera:expr, $lens:expr, $facts:expr, $($rest:expr),* $(,)?) => {
        $f(
            $db.as_ptr(),
            $p.method,
            $p.modify_flags,
            $p.inverse,
            $p.scale,
            $p.crop,
            $p.focal,
            $p.aperture,
            $p.distance,
            $p.target_geom,
            $camera.as_ptr(),
            $lens.as_ptr(),
            c_int::from($p.tca_override),
            $p.tca_r,
            $p.tca_b,
            $p.cor_dist_ft,
            $p.cor_vig_ft,
            $p.cor_ca_r_ft,
            $p.cor_ca_b_ft,
            $p.scale_md_v1,
            $p.md_version,
            $p.scale_md,
            c_int::from($p.has_been_set),
            $p.v_strength,
            $p.v_radius,
            $p.v_steepness,
            $facts.flags,
            $facts.correction,
            $facts.full_w,
            $facts.full_h,
            $($rest),*
        )
    };
}

// Same, with two param sets (the commit entry's params + defaults).
macro_rules! lens_call2 {
    (
        $f:ident,
        $db:expr,
        $p:expr,
        $camera:expr,
        $lens:expr,
        $p2:expr,
        $camera2:expr,
        $lens2:expr,
        $facts:expr,
        $($rest:expr),* $(,)?
    ) => {
        $f(
            $db.as_ptr(),
            $p.method,
            $p.modify_flags,
            $p.inverse,
            $p.scale,
            $p.crop,
            $p.focal,
            $p.aperture,
            $p.distance,
            $p.target_geom,
            $camera.as_ptr(),
            $lens.as_ptr(),
            c_int::from($p.tca_override),
            $p.tca_r,
            $p.tca_b,
            $p.cor_dist_ft,
            $p.cor_vig_ft,
            $p.cor_ca_r_ft,
            $p.cor_ca_b_ft,
            $p.scale_md_v1,
            $p.md_version,
            $p.scale_md,
            c_int::from($p.has_been_set),
            $p.v_strength,
            $p.v_radius,
            $p.v_steepness,
            $p2.method,
            $p2.modify_flags,
            $p2.inverse,
            $p2.scale,
            $p2.crop,
            $p2.focal,
            $p2.aperture,
            $p2.distance,
            $p2.target_geom,
            $camera2.as_ptr(),
            $lens2.as_ptr(),
            c_int::from($p2.tca_override),
            $p2.tca_r,
            $p2.tca_b,
            $p2.cor_dist_ft,
            $p2.cor_vig_ft,
            $p2.cor_ca_r_ft,
            $p2.cor_ca_b_ft,
            $p2.scale_md_v1,
            $p2.md_version,
            $p2.scale_md,
            c_int::from($p2.has_been_set),
            $p2.v_strength,
            $p2.v_radius,
            $p2.v_steepness,
            $facts.flags,
            $facts.correction,
            $facts.full_w,
            $facts.full_h,
            $($rest),*
        )
    };
}

/// NUL-scans one params name.
fn lens_name(value: &str, what: &'static str) -> Result<CString, OracleError> {
    CString::new(value).map_err(|_| OracleError::BadInput(what))
}

/// Rejects non-positive frame sizes.
fn check_full_dims(full_w: i32, full_h: i32) -> Result<(), OracleError> {
    if full_w < 1 || full_h < 1 {
        return Err(OracleError::BadInput("full frame dims must be positive"));
    }
    Ok(())
}

/// Rejects non-positive frame sizes.
fn check_full(facts: &LensFacts) -> Result<(), OracleError> {
    check_full_dims(facts.full_w, facts.full_h)
}

/// Rejects empty or out-of-frame ROIs (overflow-safe).
fn check_roi(roi: &LensRoi, facts: &LensFacts) -> Result<(), OracleError> {
    if roi.w < 1 || roi.h < 1 {
        return Err(OracleError::BadInput("roi dims must be positive"));
    }
    if roi.x < 0 || roi.y < 0 {
        return Err(OracleError::BadInput("roi origin must be non-negative"));
    }
    let x1 = i64::from(roi.x) + i64::from(roi.w);
    let y1 = i64::from(roi.y) + i64::from(roi.h);
    if x1 > i64::from(facts.full_w) || y1 > i64::from(facts.full_h) {
        return Err(OracleError::BadInput("roi out of frame"));
    }
    Ok(())
}

/// Commits one explicit param set (plus the defaults set the unset leg falls
/// back to) and reports the committed data with the modifier/autoscale probes.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte or the frame
/// dims are not positive; [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its commit"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
// Fixed shapes: params and facts borrow the caller, every output is owned.
pub fn lens_commit(
    db: &NailDb,
    params: &LensParams,
    defaults: &LensParams,
    facts: &LensFacts,
) -> Result<LensCommit, OracleError> {
    check_full(facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let d_camera = lens_name(&defaults.camera, "default camera holds NUL")?;
    let d_lens = lens_name(&defaults.lens, "default lens holds NUL")?;
    let mut method = 0 as c_int;
    let mut modify_flags = 0 as c_int;
    let mut hash = 0u64;
    let mut v = [0.0f32; 3];
    let mut lens_found = 0 as c_int;
    let mut cam_found = 0 as c_int;
    let mut crop = 0.0f32;
    let mut focal = 0.0f32;
    let mut aperture = 0.0f32;
    let mut distance = 0.0f32;
    let mut target_geom = 0 as c_int;
    let mut do_nan = 0 as c_int;
    let mut tca_override = 0 as c_int;
    let mut mods_done = 0 as c_int;
    let mut autoscale = 0.0f32;
    // SAFETY: `db` is live; strings outlive the call; every out-pointer is
    // a valid local; `out_v3` is exactly three floats.
    let rc = unsafe {
        lens_call2!(
            oracle_lens_commit,
            db,
            params,
            camera,
            lens,
            defaults,
            d_camera,
            d_lens,
            facts,
            &raw mut method,
            &raw mut modify_flags,
            &raw mut hash,
            v.as_mut_ptr(),
            &raw mut lens_found,
            &raw mut cam_found,
            &raw mut crop,
            &raw mut focal,
            &raw mut aperture,
            &raw mut distance,
            &raw mut target_geom,
            &raw mut do_nan,
            &raw mut tca_override,
            &raw mut mods_done,
            &raw mut autoscale,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensCommit {
        method,
        modify_flags,
        hash,
        v,
        lens_found: lens_found != 0,
        cam_found: cam_found != 0,
        crop,
        focal,
        aperture,
        distance,
        target_geom,
        do_nan: do_nan != 0,
        tca_override: tca_override != 0,
        mods_done,
        autoscale,
    })
}

/// Runs verbatim lens init/commit/process over one RGBA float tile with
/// separate input/output ROIs. `params` doubles as `default_params` (see the
/// TU note); pin the distinct-defaults unset leg through [`lens_commit`].
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte, a region is
/// malformed or out of frame, or the input is short;
/// [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its pixels"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
// Fixed shapes: params, facts, and the input borrow the caller; the output
// is exactly its region.
pub fn run_lens(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
    roi_in: &LensRoi,
    roi_out: &LensRoi,
    input: &[f32],
) -> Result<LensRun, OracleError> {
    check_full(facts)?;
    check_roi(roi_in, facts)?;
    check_roi(roi_out, facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let need_in = area_of(roi_in.w, roi_in.h)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(roi_out.w, roi_out.h)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let mut output = vec![0.0f32; need_out];
    let mut mods_done = 0 as c_int;
    let mut autoscale = 0.0f32;
    let mut grid_coords = 0 as c_int;
    let mut grid_vig = 0 as c_int;
    let mut filter_id = 0 as c_int;
    // SAFETY: `db` is live; strings outlive the call; `input` covers its
    // region (checked above); `output` covers its region; out-pointers are
    // valid locals.
    let rc = unsafe {
        lens_call!(
            oracle_lens_run,
            db,
            params,
            camera,
            lens,
            facts,
            roi_in.x,
            roi_in.y,
            roi_in.w,
            roi_in.h,
            roi_in.scale,
            roi_out.x,
            roi_out.y,
            roi_out.w,
            roi_out.h,
            roi_out.scale,
            input.as_ptr(),
            output.as_mut_ptr(),
            &raw mut mods_done,
            &raw mut autoscale,
            &raw mut grid_coords,
            &raw mut grid_vig,
            &raw mut filter_id,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensRun {
        pixels: output,
        mods_done,
        autoscale,
        grid_coords,
        grid_vig,
        filter_id,
    })
}

/// Runs verbatim lens `modify_roi_in` for one output ROI at committed params.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte or a region is
/// malformed or out of frame; [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: params and facts borrow the caller; the output is one ROI.
pub fn lens_roi_in(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
    roi_out: &LensRoi,
) -> Result<LensRoi, OracleError> {
    check_full(facts)?;
    check_roi(roi_out, facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let mut x = 0 as c_int;
    let mut y = 0 as c_int;
    let mut w = 0 as c_int;
    let mut h = 0 as c_int;
    // SAFETY: `db` is live; strings outlive the call; out-pointers are
    // valid locals.
    let rc = unsafe {
        lens_call!(
            oracle_lens_roi_in,
            db,
            params,
            camera,
            lens,
            facts,
            roi_out.x,
            roi_out.y,
            roi_out.w,
            roi_out.h,
            roi_out.scale,
            &raw mut x,
            &raw mut y,
            &raw mut w,
            &raw mut h,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensRoi {
        x,
        y,
        w,
        h,
        scale: roi_out.scale,
    })
}

/// Runs verbatim lens `tiling_callback`, answering the five written fields
/// (factor, maxbuf, overhead, overlap, align).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte or the frame
/// dims are not positive; [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its tiling"]
#[expect(unsafe_code)]
// Fixed shapes: params and facts borrow the caller; the output is owned.
pub fn lens_tiling(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
) -> Result<[f32; 5], OracleError> {
    check_full(facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let mut out5 = [0.0f32; 5];
    // SAFETY: `db` is live; strings outlive the call; `out5` is exactly
    // five floats.
    let rc = unsafe {
        lens_call!(
            oracle_lens_tiling,
            db,
            params,
            camera,
            lens,
            facts,
            out5.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(out5)
}

/// Runs verbatim lens `distort_transform` (`back` false) or
/// `distort_backtransform` over `pts` (xy pairs, transformed in place),
/// reporting whether the transform ran.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte, the frame dims
/// are not positive, or the point count is odd or too large;
/// [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its points"]
#[expect(unsafe_code)]
// Fixed shapes: params and facts borrow the caller; the points borrow
// mutably and come back transformed.
pub fn lens_distort(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
    back: bool,
    pts: &mut [f32],
) -> Result<bool, OracleError> {
    check_full(facts)?;
    if !pts.len().is_multiple_of(2) {
        return Err(OracleError::BadInput("odd point count"));
    }
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let n = c_int::try_from(pts.len() / 2).map_err(|_| OracleError::BadInput("too many points"))?;
    let mut ran = 0 as c_int;
    // SAFETY: `db` is live; strings outlive the call; `pts` covers exactly
    // `n` pairs.
    let rc = unsafe {
        lens_call!(
            oracle_lens_distort,
            db,
            params,
            camera,
            lens,
            facts,
            c_int::from(back),
            pts.as_mut_ptr(),
            n,
            &raw mut ran,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(ran != 0)
}

/// Runs verbatim lens `distort_mask` over single-channel planes with the
/// resampling filter probe.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a string holds a NUL byte, a region is
/// malformed or out of frame, or the input is short;
/// [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its mask"]
#[expect(unsafe_code)]
// Fixed shapes: params, facts, and the input borrow the caller; the output
// is exactly its region.
pub fn lens_distort_mask(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
    roi_in: &LensRoi,
    roi_out: &LensRoi,
    input: &[f32],
) -> Result<LensMaskRun, OracleError> {
    check_full(facts)?;
    check_roi(roi_in, facts)?;
    check_roi(roi_out, facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let need_in = area_of(roi_in.w, roi_in.h)?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(roi_out.w, roi_out.h)?;
    let mut output = vec![0.0f32; need_out];
    let mut filter_id = 0 as c_int;
    // SAFETY: `db` is live; strings outlive the call; `input` covers its
    // region (checked above); `output` covers its region; the out-pointer
    // is a valid local.
    let rc = unsafe {
        lens_call!(
            oracle_lens_distort_mask,
            db,
            params,
            camera,
            lens,
            facts,
            roi_in.x,
            roi_in.y,
            roi_in.w,
            roi_in.h,
            roi_in.scale,
            roi_out.x,
            roi_out.y,
            roi_out.w,
            roi_out.h,
            roi_out.scale,
            input.as_ptr(),
            output.as_mut_ptr(),
            &raw mut filter_id,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(LensMaskRun {
        pixels: output,
        filter_id,
    })
}

const ZERO_ROI: CRoi = CRoi {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
    scale: 0.0,
};

const MAX_TILING_TILES: usize = 10_000;

/// One tile `_default_process_tiling_roi` produced: the four rois the
/// verbatim function computes for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TilingTile {
    /// Good input (`iroi_good`).
    pub iroi_good: Roi,
    /// Good output (`oroi_good`).
    pub oroi_good: Roi,
    /// Full input passed to `process` (`iroi_full`).
    pub iroi_full: Roi,
    /// Full output passed to `process` (`oroi_full`).
    pub oroi_full: Roi,
}

/// One tiled run: pixels, recorded tile plan, evolved maxima, and the two
/// probe fields the gates read.
#[derive(Debug, Clone)]
pub struct TilingRun {
    /// Full output plane (`roi_out` at 4-channel float).
    pub pixels: Vec<f32>,
    /// Recorded tile plan; empty when the run fell back to whole-frame
    /// processing before finishing any tile.
    pub tiles: Vec<TilingTile>,
    /// `pipe->dsc.processed_maximum` after the run.
    pub processed_maximum: [f32; 4],
    /// Last `_simplex: N` iteration count (-1 when no Nelder-Mead ran).
    pub nm_iters: i32,
    /// Whether the verbatim function logged the whole-frame fallback.
    pub fell_back: bool,
}

fn tiles_from_c(c_tiles: &[CTile], count: usize) -> Vec<TilingTile> {
    c_tiles
        .iter()
        .take(count)
        .map(|tile| TilingTile {
            iroi_good: Roi::from_abi(&tile.iroi_good),
            oroi_good: Roi::from_abi(&tile.oroi_good),
            iroi_full: Roi::from_abi(&tile.iroi_full),
            oroi_full: Roi::from_abi(&tile.oroi_full),
        })
        .collect()
}

/// Fake-module request for [`tiling_fake_run`].
#[derive(Debug, Clone, Copy)]
pub struct TilingRequest {
    /// Input roi.
    pub rin: Roi,
    /// Output roi.
    pub rout: Roi,
    /// Injected `dt_get_available_pipe_mem` value.
    pub available: u64,
    /// Injected `dt_get_singlebuffer_mem` value.
    pub singlebuffer: u64,
    /// Upstream `IOP_FLAGS_*` bits.
    pub flags: u32,
    /// 0 = default tiling callback, 1 = custom factor/maxbuf/overhead/
    /// overlap/align.
    pub tiling_mode: i32,
    /// Custom memory factor.
    pub factor: f32,
    /// Custom max temp buffer.
    pub maxbuf: f32,
    /// Custom flat overhead.
    pub overhead: u32,
    /// Custom overlap.
    pub overlap: u32,
    /// Custom alignment.
    pub align: u32,
    /// 0 = identity `modify_roi_in`, 1 = quadratic, 2 = noisy.
    pub roi_mode: i32,
    /// Full frame width.
    pub full_w: i32,
    /// Full frame height.
    pub full_h: i32,
}

/// Runs the verbatim tiling path with the fake module over `input` (a full
/// `rin` plane, 4 lanes per pixel).
///
/// # Errors
///
/// [`OracleError::BadInput`] for a malformed/negative roi or a short input;
/// [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
// Fixed shapes: rois and input borrow the caller, output and tiles are owned.
pub fn tiling_fake_run(request: &TilingRequest, input: &[f32]) -> Result<TilingRun, OracleError> {
    let need_in = area_of(request.rin.width, request.rin.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(request.rout.width, request.rout.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let mut output = vec![0.0f32; need_out];
    let mut c_tiles = vec![
        CTile {
            iroi_good: ZERO_ROI,
            oroi_good: ZERO_ROI,
            iroi_full: ZERO_ROI,
            oroi_full: ZERO_ROI,
        };
        MAX_TILING_TILES
    ];
    let mut tiles_n = 0 as c_int;
    let mut processed_maximum = [0.0f32; 4];
    let mut nm_iters = -1 as c_int;
    let mut fell_back = 0 as c_int;
    let rin = request.rin.abi();
    let rout = request.rout.abi();
    let available = usize::try_from(request.available)
        .map_err(|_| OracleError::BadInput("available overflows"))?;
    let singlebuffer = usize::try_from(request.singlebuffer)
        .map_err(|_| OracleError::BadInput("singlebuffer overflows"))?;
    let flags =
        c_int::try_from(request.flags).map_err(|_| OracleError::BadInput("flags overflow"))?;
    // SAFETY: every pointer below names a live local or the caller's checked
    // input slice; the C entry writes only the declared outputs.
    let rc = unsafe {
        oracle_tiling_fake_run(
            &raw const rin,
            &raw const rout,
            input.as_ptr(),
            output.as_mut_ptr(),
            available,
            singlebuffer,
            flags,
            request.tiling_mode,
            request.factor,
            request.maxbuf,
            request.overhead,
            request.overlap,
            request.align,
            request.roi_mode,
            request.full_w,
            request.full_h,
            c_tiles.as_mut_ptr(),
            c_int::try_from(MAX_TILING_TILES).unwrap_or(0),
            &raw mut tiles_n,
            processed_maximum.as_mut_ptr(),
            &raw mut nm_iters,
            &raw mut fell_back,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(TilingRun {
        pixels: output,
        tiles: tiles_from_c(&c_tiles, usize::try_from(tiles_n).unwrap_or(0)),
        processed_maximum,
        nm_iters,
        fell_back: fell_back != 0,
    })
}

/// Runs the verbatim `default_tiling_callback` for explicit flags and rois;
/// returns `[factor, maxbuf, overhead, overlap, align]`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the C side refuses.
#[must_use = "the oracle ran for its callback"]
#[expect(unsafe_code)]
// Fixed shapes: two rois in, five floats out.
pub fn tiling_default_callback(flags: u32, rin: Roi, rout: Roi) -> Result<[f32; 5], OracleError> {
    let mut out5 = [0.0f32; 5];
    let flags = c_int::try_from(flags).map_err(|_| OracleError::BadInput("flags overflow"))?;
    // SAFETY: `out5` is a live five-float array and all inputs are scalars.
    let rc = unsafe {
        oracle_tiling_default_callback(
            flags,
            rin.width,
            rin.height,
            rout.width,
            rout.height,
            out5.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(out5)
}

/// Runs verbatim lens init/commit plus `default_process_tiling` over one full
/// frame. `params` doubles as `default_params` (same convention as
/// [`run_lens`]).
///
/// # Errors
///
/// [`OracleError::BadInput`] for a NUL in a name, a malformed/out-of-frame
/// roi, or a short input; [`OracleError::Chain`] when C refuses.
#[must_use = "the oracle ran for its pixels"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
// Fixed shapes: params/facts/input borrow the caller, output and tiles owned.
pub fn lens_tiling_run(
    db: &NailDb,
    params: &LensParams,
    facts: &LensFacts,
    roi_in: &LensRoi,
    roi_out: &LensRoi,
    input: &[f32],
    available: u64,
    singlebuffer: u64,
) -> Result<TilingRun, OracleError> {
    check_full(facts)?;
    check_roi(roi_in, facts)?;
    check_roi(roi_out, facts)?;
    let camera = lens_name(&params.camera, "camera holds NUL")?;
    let lens = lens_name(&params.lens, "lens holds NUL")?;
    let need_in = area_of(roi_in.w, roi_in.h)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(roi_out.w, roi_out.h)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let mut output = vec![0.0f32; need_out];
    let mut c_tiles = vec![
        CTile {
            iroi_good: ZERO_ROI,
            oroi_good: ZERO_ROI,
            iroi_full: ZERO_ROI,
            oroi_full: ZERO_ROI,
        };
        MAX_TILING_TILES
    ];
    let mut tiles_n = 0 as c_int;
    let mut processed_maximum = [0.0f32; 4];
    let mut nm_iters = -1 as c_int;
    let mut fell_back = 0 as c_int;
    let available =
        usize::try_from(available).map_err(|_| OracleError::BadInput("available overflows"))?;
    let singlebuffer = usize::try_from(singlebuffer)
        .map_err(|_| OracleError::BadInput("singlebuffer overflows"))?;
    // SAFETY: db is live; strings outlive the call; input/output cover their
    // rois (checked above); every out-pointer is a live local.
    let rc = unsafe {
        lens_call!(
            oracle_lens_tiling_run,
            db,
            params,
            camera,
            lens,
            facts,
            roi_in.x,
            roi_in.y,
            roi_in.w,
            roi_in.h,
            roi_in.scale,
            roi_out.x,
            roi_out.y,
            roi_out.w,
            roi_out.h,
            roi_out.scale,
            input.as_ptr(),
            output.as_mut_ptr(),
            available,
            singlebuffer,
            c_tiles.as_mut_ptr(),
            c_int::try_from(MAX_TILING_TILES).unwrap_or(0),
            &raw mut tiles_n,
            processed_maximum.as_mut_ptr(),
            &raw mut nm_iters,
            &raw mut fell_back,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(TilingRun {
        pixels: output,
        tiles: tiles_from_c(&c_tiles, usize::try_from(tiles_n).unwrap_or(0)),
        processed_maximum,
        nm_iters,
        fell_back: fell_back != 0,
    })
}

/// Runs verbatim finalscale `modify_roi_in` for one output roi: `buf_in`
/// the input frame size, `pipe_type` the `dt_dev_pixelpipe_type_t` bits,
/// `tiling` the tiling flag.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the output roi is malformed.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: one roi in, one roi out, all live.
pub fn finalscale_roi_in(
    rout: Roi,
    buf_w: i32,
    buf_h: i32,
    pipe_type: PipeType,
    tiling: bool,
) -> Result<Roi, OracleError> {
    if rout.width <= 0 || rout.height <= 0 || !rout.scale.is_finite() || rout.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed output roi"));
    }
    let c_rout = rout.abi();
    let mut c_rin = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    unsafe {
        oracle_finalscale_roi(
            &raw const c_rout,
            &raw mut c_rin,
            buf_w,
            buf_h,
            pipe_type.bits(),
            c_int::from(tiling),
        );
    }
    Ok(Roi::from_abi(&c_rin))
}

/// Runs verbatim finalscale `process` over one tile: `exporting` selects
/// the `clip_and_zoom_roi` arm, `tiling` the tile arm, `filter` the
/// `INTERP_*` code pinned as the interpolator preference for the call.
/// Buffers hold exactly their rois (4-wide float).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed, a buffer is
/// short, or the filter code is unknown.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller, the output is owned and
// exactly the output region; the call cannot observe anything else.
#[allow(clippy::too_many_arguments)]
pub fn finalscale_process(
    exporting: bool,
    tiling: bool,
    buf_w: i32,
    buf_h: i32,
    filter: i32,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<Vec<f32>, OracleError> {
    let pref = interp_pref(filter)?;
    let in_len = area_of(rin.width, rin.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    let out_len = area_of(rout.width, rout.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    if input.len() < in_len {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; out_len];
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    unsafe {
        oracle_finalscale_run(
            c_int::from(exporting),
            c_int::from(tiling),
            buf_w,
            buf_h,
            input.as_ptr(),
            output.as_mut_ptr(),
            &raw const c_rin,
            &raw const c_rout,
            pref.as_ptr(),
        );
    }
    Ok(output)
}

/// Runs the verbatim finalscale tiling callback: returns
/// `[factor, maxbuf, overhead, overlap, align]` (the last three as floats).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed.
#[must_use = "the oracle ran for its tiling"]
#[expect(unsafe_code)]
// Fixed shapes: two rois in, five floats out, all live.
pub fn finalscale_tiling(rin: Roi, rout: Roi) -> Result<[f32; 5], OracleError> {
    if rin.width <= 0 || rin.height <= 0 || rout.width <= 0 || rout.height <= 0 {
        return Err(OracleError::BadInput("malformed tiling roi"));
    }
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let mut out = [0.0f32; 5];
    unsafe {
        oracle_finalscale_tiling(&raw const c_rin, &raw const c_rout, out.as_mut_ptr());
    }
    Ok(out)
}

/// overexposed settings: the `dev->overexposed` fields the verbatim
/// `process` reads (`develop.h:371-381`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverexposedParams {
    /// Clipping mode (`dt_clipping_preview_mode_t`): 0 gamut, 1 any-RGB,
    /// 2 luminance, 3 saturation.
    pub mode: i32,
    /// Indicator scheme (`dt_dev_overexposed_colorscheme_t`): 0 black/white,
    /// 1 red/blue, 2 purple/green.
    pub colorscheme: i32,
    /// Lower threshold in EV (default -12.69).
    pub lower: f32,
    /// Upper threshold in percent (default 99.99).
    pub upper: f32,
    /// The indicator switch.
    pub enabled: bool,
    /// Scope (histogram) profile as a `dt_colorspaces_color_profile_type_t`
    /// value (1 sRGB, 4 linear Rec2020, ...).
    pub scope_type: i32,
    /// Pipe output profile as a `dt_colorspaces_color_profile_type_t` value.
    pub output_type: i32,
}

/// Runs the verbatim overexposed `process` over one tile: float input only,
/// 4-wide. `kind` and `params.enabled` feed the verbatim `commit_params`,
/// which only writes `piece->enabled`: upstream's `process` never reads it
/// (the gate lives in the pixelpipe scheduler, bypassed here), so every
/// call takes the active path. The non-Full/disabled copy-through is a
/// product-side assertion, not an oracle cross-check.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the tile or a buffer is malformed;
/// [`OracleError::Chain`] when the C run refuses.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: one tile in, one tile out, both live.
pub fn run_overexposed(
    params: &OverexposedParams,
    kind: PipeType,
    input: &[f32],
    width: i32,
    height: i32,
) -> Result<Vec<f32>, OracleError> {
    let need = area_of(width, height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("tile area overflows"))?;
    if input.len() < need {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need];
    let rc = unsafe {
        oracle_overexposed_run(
            params.mode,
            params.colorscheme,
            params.lower,
            params.upper,
            c_int::from(params.enabled),
            params.scope_type,
            params.output_type,
            kind.bits(),
            input.as_ptr(),
            output.as_mut_ptr(),
            width,
            height,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs the verbatim overexposed tiling callback: returns
/// `[factor, maxbuf, overhead, overlap, align]` (the last three as floats).
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed.
#[must_use = "the oracle ran for its tiling"]
#[expect(unsafe_code)]
// Fixed shapes: two rois in, five floats out, all live.
pub fn overexposed_tiling(rin: Roi, rout: Roi) -> Result<[f32; 5], OracleError> {
    if rin.width <= 0 || rin.height <= 0 || rout.width <= 0 || rout.height <= 0 {
        return Err(OracleError::BadInput("malformed tiling roi"));
    }
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let mut out = [0.0f32; 5];
    unsafe {
        oracle_overexposed_tiling(&raw const c_rin, &raw const c_rout, out.as_mut_ptr());
    }
    Ok(out)
}

/// Order codes for the gaussian entries, mirroring `dt_gaussian_order_t`
/// (`src/common/gaussian.h:24-29` @ `932be3daa`).
pub const GAUSS_ZERO: i32 = 0;
/// First-derivative order (`DT_IOP_GAUSSIAN_ONE`).
pub const GAUSS_ONE: i32 = 1;
/// Second-derivative order (`DT_IOP_GAUSSIAN_TWO`).
pub const GAUSS_TWO: i32 = 2;

fn check_gauss_order(order: i32) -> Result<(), OracleError> {
    if matches!(order, GAUSS_ZERO | GAUSS_ONE | GAUSS_TWO) {
        Ok(())
    } else {
        Err(OracleError::BadInput("unknown gaussian order"))
    }
}

fn gauss_dim(dim: u32, what: &'static str) -> Result<c_int, OracleError> {
    c_int::try_from(dim).map_err(|_| OracleError::BadInput(what))
}

/// Runs verbatim `_compute_gauss_params`: the eight Deriche IIR coefficients
/// `[a0, a1, a2, a3, b1, b2, coefp, coefn]` for `sigma` and `order`.
///
/// # Errors
///
/// [`OracleError::BadInput`] for an unknown order code.
#[must_use = "the oracle ran for its coefficients"]
#[expect(unsafe_code)]
// Fixed shapes: eight floats come back; the call cannot observe anything else.
pub fn run_gaussian_params(sigma: f32, order: i32) -> Result<[f32; 8], OracleError> {
    check_gauss_order(order)?;
    let mut out = [0.0f32; 8];
    unsafe {
        oracle_gaussian_params(sigma, order, out.as_mut_ptr());
    }
    Ok(out)
}

/// Runs one verbatim gaussian blur over a tight plane: init + blur + free,
/// `four` selecting `dt_gaussian_blur_4c` over `dt_gaussian_blur`.
#[allow(clippy::too_many_arguments)]
#[expect(unsafe_code)]
// The raw extern calls: shapes documented on the two public wrappers.
fn run_gaussian_blur_impl(
    four: bool,
    width: u32,
    height: u32,
    channels: u32,
    max: &[f32],
    min: &[f32],
    sigma: f32,
    order: i32,
    input: &[f32],
) -> Result<Vec<f32>, OracleError> {
    check_gauss_order(order)?;
    if !(1..=4).contains(&channels) {
        return Err(OracleError::BadInput("gaussian channels outside 1..=4"));
    }
    if four && channels != 4 {
        return Err(OracleError::BadInput("gaussian 4c needs 4 channels"));
    }
    let ch = channels as usize;
    if max.len() != ch || min.len() != ch {
        return Err(OracleError::BadInput("gaussian clamp tables mistabled"));
    }
    let width_i = gauss_dim(width, "gaussian width overflows int")?;
    let height_i = gauss_dim(height, "gaussian height overflows int")?;
    let channels_i = gauss_dim(channels, "gaussian channels overflow int")?;
    let need = u64::from(channels) * u64::from(width) * u64::from(height);
    let need_usize = usize::try_from(need).map_err(|_| OracleError::BadInput("plane overflows"))?;
    if input.len() < need_usize {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let mut output = vec![0.0f32; need_usize];
    let rc = unsafe {
        if four {
            oracle_gaussian_blur_4c(
                width_i,
                height_i,
                channels_i,
                max.as_ptr(),
                min.as_ptr(),
                sigma,
                order,
                input.as_ptr(),
                output.as_mut_ptr(),
            )
        } else {
            oracle_gaussian_blur(
                width_i,
                height_i,
                channels_i,
                max.as_ptr(),
                min.as_ptr(),
                sigma,
                order,
                input.as_ptr(),
                output.as_mut_ptr(),
            )
        }
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs verbatim `dt_gaussian_blur` over a tight `channels`-channel plane.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the geometry, channels, clamp tables, or
/// order are malformed, or the buffer is short; [`OracleError::Chain`] when
/// the C blur fails to allocate.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_gaussian_blur(
    width: u32,
    height: u32,
    channels: u32,
    max: &[f32],
    min: &[f32],
    sigma: f32,
    order: i32,
    input: &[f32],
) -> Result<Vec<f32>, OracleError> {
    run_gaussian_blur_impl(
        false, width, height, channels, max, min, sigma, order, input,
    )
}

/// Runs verbatim `dt_gaussian_blur_4c` over a tight 4-channel plane.
///
/// # Errors
///
/// Same as [`run_gaussian_blur`], plus [`OracleError::BadInput`] for a
/// non-4 channel count.
#[must_use = "the oracle ran for its output"]
#[allow(clippy::too_many_arguments)]
pub fn run_gaussian_blur_4c(
    width: u32,
    height: u32,
    channels: u32,
    max: &[f32],
    min: &[f32],
    sigma: f32,
    order: i32,
    input: &[f32],
) -> Result<Vec<f32>, OracleError> {
    run_gaussian_blur_impl(true, width, height, channels, max, min, sigma, order, input)
}

/// Runs verbatim `interpolate_bilinear` between two tight `ch`-channel
/// planes: `input` is `w_in` x `h_in`, the output `w_out` x `h_out`.
///
/// # Errors
///
/// [`OracleError::BadInput`] when an extent is empty, the channel count is
/// zero, a dimension overflows the C `int`, or the buffer is short.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
// Fixed shapes: the input borrows the caller, the output is owned and
// exactly the output extent.
#[allow(clippy::too_many_arguments)]
pub fn run_interpolate_bilinear(
    input: &[f32],
    w_in: u32,
    h_in: u32,
    w_out: u32,
    h_out: u32,
    ch: u32,
) -> Result<Vec<f32>, OracleError> {
    if w_in == 0 || h_in == 0 || w_out == 0 || h_out == 0 {
        return Err(OracleError::BadInput("bilinear extent is empty"));
    }
    if ch == 0 {
        return Err(OracleError::BadInput("bilinear needs channels"));
    }
    let need_in = u64::from(ch)
        .checked_mul(u64::from(w_in))
        .and_then(|v| v.checked_mul(u64::from(h_in)))
        .ok_or(OracleError::BadInput("bilinear extent overflows u64"))?;
    let need_in_usize =
        usize::try_from(need_in).map_err(|_| OracleError::BadInput("input plane overflows"))?;
    if input.len() < need_in_usize {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = u64::from(ch)
        .checked_mul(u64::from(w_out))
        .and_then(|v| v.checked_mul(u64::from(h_out)))
        .ok_or(OracleError::BadInput("bilinear extent overflows u64"))?;
    let need_out_usize =
        usize::try_from(need_out).map_err(|_| OracleError::BadInput("output plane overflows"))?;
    let mut output = vec![0.0f32; need_out_usize];
    unsafe {
        oracle_interpolate_bilinear(
            input.as_ptr(),
            gauss_dim(w_in, "bilinear width overflows int")?,
            gauss_dim(h_in, "bilinear height overflows int")?,
            output.as_mut_ptr(),
            gauss_dim(w_out, "bilinear width overflows int")?,
            gauss_dim(h_out, "bilinear height overflows int")?,
            gauss_dim(ch, "bilinear channels overflow int")?,
        );
    }
    Ok(output)
}

// --- flip / crop / dimensions (B9-1) ---

/// Module table name of `flip`.
pub const FLIP: &CStr = c"flip";

/// Module table name of `crop`.
pub const CROP: &CStr = c"crop";

/// Module table name of `ashift`.
pub const ASHIFT: &CStr = c"ashift";

/// flip parameters: the orientation value (`-1` autodetects from the
/// image, else upstream flip bits `0..=7`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlipParams {
    /// Orientation value.
    pub orientation: i32,
}

/// crop parameters: the unit box plus the ratio pair (`-1`/`-1` default).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropParams {
    /// Left edge, `0..=1`.
    pub cx: f32,
    /// Top edge, `0..=1`.
    pub cy: f32,
    /// Right edge, `0..=1`.
    pub cw: f32,
    /// Bottom edge, `0..=1`.
    pub ch: f32,
    /// Ratio numerator.
    pub ratio_n: i32,
    /// Ratio denominator.
    pub ratio_d: i32,
}

/// ashift manual-path parameters: the eight adjustment scalars, the mode
/// code, and the four crop-box edges (`ashift.c:272-291`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AshiftParams {
    /// Rotation in degrees.
    pub rotation: f32,
    /// Vertical lens shift.
    pub lensshift_v: f32,
    /// Horizontal lens shift.
    pub lensshift_h: f32,
    /// Shear.
    pub shear: f32,
    /// Focal length (`f_length`).
    pub f_length: f32,
    /// Crop factor.
    pub crop_factor: f32,
    /// Lens dependence (`orthocorr`, 0..=100).
    pub orthocorr: f32,
    /// Aspect adjust.
    pub aspect: f32,
    /// Lens model: 0 = generic, anything else = specific.
    pub mode: i32,
    /// Crop-box left.
    pub cl: f32,
    /// Crop-box right.
    pub cr: f32,
    /// Crop-box top.
    pub ct: f32,
    /// Crop-box bottom.
    pub cb: f32,
}

/// The eleven committed ashift cells (`ashift.c:431-444`), read back from
/// the verbatim commit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AshiftData {
    /// Rotation in degrees.
    pub rotation: f32,
    /// Vertical lens shift.
    pub lensshift_v: f32,
    /// Horizontal lens shift.
    pub lensshift_h: f32,
    /// Shear.
    pub shear: f32,
    /// Resolved focal length (`f_length_kb`).
    pub f_length_kb: f32,
    /// Resolved lens dependence.
    pub orthocorr: f32,
    /// Resolved aspect.
    pub aspect: f32,
    /// Crop-box left.
    pub cl: f32,
    /// Crop-box right.
    pub cr: f32,
    /// Crop-box top.
    pub ct: f32,
    /// Crop-box bottom.
    pub cb: f32,
}

/// One dimensions-row record: a stage's full-frame input/output anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimsRow {
    /// This stage's full-frame input anchor (`piece->buf_in`).
    pub buf_in: Roi,
    /// This stage's full-frame output anchor (`piece->buf_out`).
    pub buf_out: Roi,
}

/// One stage of a dimensions-probe chain: flip/crop params, or the
/// identity-sizing `finalscale` (which has no `modify_roi_out` upstream).
#[derive(Debug, Clone, Copy)]
pub enum DimsStage<'a> {
    /// flip stage with explicit params.
    Flip(&'a FlipParams),
    /// crop stage with explicit params.
    Crop(&'a CropParams),
    /// `finalscale` stage (identity sizing, no params).
    Finalscale,
}

/// Fills one flip params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_flipparams(params: &FlipParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(FLIP.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_flip_fill(blob.as_mut_ptr().cast::<c_void>(), params.orientation);
    }
    Ok(blob)
}

/// Fills one crop params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
fn fill_cropparams(params: &CropParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(CROP.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_cropgeom_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.cx,
            params.cy,
            params.cw,
            params.ch,
            params.ratio_n,
            params.ratio_d,
        );
    }
    Ok(blob)
}

/// Fills one ashift params blob through the C helper.
#[expect(unsafe_code)]
// The blob is exactly `oracle_params_size` bytes; the fill helper writes
// that struct and nothing else.
#[allow(clippy::too_many_arguments)] // The C struct carries every cell.
fn fill_ashiftparams(params: &AshiftParams) -> Result<Vec<u8>, OracleError> {
    let size = unsafe { oracle_params_size(ASHIFT.as_ptr()) };
    let size = usize::try_from(size).map_err(|_| OracleError::Chain(1))?;
    if size == 0 {
        return Err(OracleError::Chain(1));
    }
    let mut blob = vec![0u8; size];
    unsafe {
        oracle_ashift_fill(
            blob.as_mut_ptr().cast::<c_void>(),
            params.rotation,
            params.lensshift_v,
            params.lensshift_h,
            params.shear,
            params.f_length,
            params.crop_factor,
            params.orthocorr,
            params.aspect,
            params.mode,
            params.cl,
            params.cr,
            params.ct,
            params.cb,
        );
    }
    Ok(blob)
}

/// Runs verbatim `flip` over one RGBA tile at explicit params: commit
/// against the image snapshot (a NULL orientation reads the image's, which
/// the chain leaves at NONE), then process. The pipe kind is fixed to
/// full: no flip fragment reads it.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_flip(
    facts: &Facts,
    params: &FlipParams,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_flipparams(params)?;
    let names = [FLIP.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        PipeType::Full,
        4,
    )
}

/// Runs verbatim `crop` over one RGBA tile at explicit params: commit
/// against the image snapshot (the original-ratio arm reads the facts'
/// sensor size), then process. The kind drives the export-alignment arm
/// of `modify_roi_out` (export/thumbnail) versus the plain arm.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_crop(
    facts: &Facts,
    params: &CropParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_cropparams(params)?;
    let names = [CROP.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs verbatim `flip` into verbatim `crop` over one RGBA tile: the
/// two-module chain entry. Geometry threads through both `modify_roi_out`
/// legs; the caller passes `rin` only and the pushed `rout` must match.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_flip_crop(
    facts: &Facts,
    flip: &FlipParams,
    crop: &CropParams,
    kind: PipeType,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let flip_blob = fill_flipparams(flip)?;
    let crop_blob = fill_cropparams(crop)?;
    let names = [FLIP.as_ptr(), CROP.as_ptr()];
    let blobs = [
        flip_blob.as_ptr().cast::<c_void>(),
        crop_blob.as_ptr().cast::<c_void>(),
    ];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        kind,
        4,
    )
}

/// Runs verbatim flip `modify_roi_out` (`want_out` true) or `modify_roi_in`
/// over one roi at explicit params, image orientation, and buf anchors.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the input roi is malformed;
/// [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Fixed shapes: three rois in, one roi out, all live.
pub fn flip_roi_map(
    params: &FlipParams,
    img_orientation: i32,
    buf_in: Roi,
    buf_out: Roi,
    want_out: bool,
    input: Roi,
) -> Result<Roi, OracleError> {
    if input.width <= 0 || input.height <= 0 || !input.scale.is_finite() || input.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed input roi"));
    }
    let c_buf_in = buf_in.abi();
    let c_buf_out = buf_out.abi();
    let c_in = input.abi();
    let mut c_out = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    // SAFETY: all rois are live stack values; the probe only reads the
    // inputs and writes the output.
    let rc = unsafe {
        oracle_flip_roi(
            c_int::from(want_out),
            params.orientation,
            img_orientation,
            &raw const c_buf_in,
            &raw const c_buf_out,
            &raw const c_in,
            &raw mut c_out,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_out))
}

/// Runs verbatim crop `modify_roi_out` (`want_out` true) or `modify_roi_in`
/// over one roi at explicit params, pipe kind, sensor size, and buf anchors.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the input roi is malformed;
/// [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)] // Probe signature mirrors the C entry.
// Fixed shapes: three rois in, one roi out, all live.
pub fn crop_roi_map(
    params: &CropParams,
    kind: PipeType,
    sensor_w: i32,
    sensor_h: i32,
    buf_in: Roi,
    buf_out: Roi,
    want_out: bool,
    input: Roi,
) -> Result<Roi, OracleError> {
    if input.width <= 0 || input.height <= 0 || !input.scale.is_finite() || input.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed input roi"));
    }
    let c_buf_in = buf_in.abi();
    let c_buf_out = buf_out.abi();
    let c_in = input.abi();
    let mut c_out = CRoi {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
        scale: 1.0,
    };
    // SAFETY: all rois are live stack values; the probe only reads the
    // inputs and writes the output.
    let rc = unsafe {
        oracle_cropgeom_roi(
            c_int::from(want_out),
            params.cx,
            params.cy,
            params.cw,
            params.ch,
            params.ratio_n,
            params.ratio_d,
            kind.bits(),
            sensor_w,
            sensor_h,
            &raw const c_buf_in,
            &raw const c_buf_out,
            &raw const c_in,
            &raw mut c_out,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(Roi::from_abi(&c_out))
}

/// Runs verbatim flip `distort_transform` (`back` false) or
/// `distort_backtransform` over `pts` (xy pairs, transformed in place),
/// anchored on the full-frame size and the processed output scale (flip's
/// mirror axis lands on whole pixels of the scaled buffer). Returns whether
/// the transform ran.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the point count is odd or overflows;
/// [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its points"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)] // Probe signature mirrors the C entry.
// `pts` covers exactly `n` pairs; the ran flag is a live stack slot.
pub fn flip_distort(
    params: &FlipParams,
    img_orientation: i32,
    buf_w: i32,
    buf_h: i32,
    processed_scale: f32,
    back: bool,
    pts: &mut [f32],
) -> Result<bool, OracleError> {
    if !pts.len().is_multiple_of(2) {
        return Err(OracleError::BadInput("odd point count"));
    }
    let n = c_int::try_from(pts.len() / 2).map_err(|_| OracleError::BadInput("too many points"))?;
    let mut ran = 0 as c_int;
    // SAFETY: `pts` is live and covers exactly `n` pairs.
    let rc = unsafe {
        oracle_flip_distort(
            params.orientation,
            img_orientation,
            buf_w,
            buf_h,
            processed_scale,
            c_int::from(back),
            pts.as_mut_ptr(),
            n,
            &raw mut ran,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(ran != 0)
}

/// Runs verbatim flip `process` over one RGBA tile with explicit `rin` and
/// `rout` regions and a full-frame `buf_in` anchor: the pair a tiled piece is
/// handed, including the narrower `rin` the new `modify_roi_in` returns and
/// the edge replication `_gather` falls back to when they disagree.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region or the input buffer is malformed;
/// [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)] // Probe signature mirrors the C entry.
// The input covers `rin` and the output covers `rout`; both are live.
pub fn flip_process(
    params: &FlipParams,
    img_orientation: i32,
    buf_w: i32,
    buf_h: i32,
    rin: Roi,
    rout: Roi,
    input: &[f32],
) -> Result<Vec<f32>, OracleError> {
    let need_in = area_of(rin.width, rin.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(rout.width, rout.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let mut output = vec![0.0f32; need_out];
    // SAFETY: input has `rin` area * 4 floats, output covers `rout` area * 4;
    // the rois are live.
    let rc = unsafe {
        oracle_flip_process(
            params.orientation,
            img_orientation,
            buf_w,
            buf_h,
            &raw const c_rin,
            &raw const c_rout,
            input.as_ptr(),
            output.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs verbatim crop `distort_transform` (`back` false) or
/// `distort_backtransform` over `pts` (xy pairs, transformed in place).
/// The offset leg replays `modify_roi_out`, so the pipe kind and sensor
/// size ride along. Returns whether the transform ran.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the point count is odd or overflows;
/// [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its points"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)] // Probe signature mirrors the C entry.
// `pts` covers exactly `n` pairs; the ran flag is a live stack slot.
pub fn crop_distort(
    params: &CropParams,
    kind: PipeType,
    sensor_w: i32,
    sensor_h: i32,
    buf_w: i32,
    buf_h: i32,
    back: bool,
    pts: &mut [f32],
) -> Result<bool, OracleError> {
    if !pts.len().is_multiple_of(2) {
        return Err(OracleError::BadInput("odd point count"));
    }
    let n = c_int::try_from(pts.len() / 2).map_err(|_| OracleError::BadInput("too many points"))?;
    let mut ran = 0 as c_int;
    // SAFETY: `pts` is live and covers exactly `n` pairs.
    let rc = unsafe {
        oracle_cropgeom_distort(
            params.cx,
            params.cy,
            params.cw,
            params.ch,
            params.ratio_n,
            params.ratio_d,
            kind.bits(),
            sensor_w,
            sensor_h,
            buf_w,
            buf_h,
            c_int::from(back),
            pts.as_mut_ptr(),
            n,
            &raw mut ran,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(ran != 0)
}

/// Byte length of the verbatim ashift params blob (`sizeof` in the
/// transcribed TU, not a Rust-side mirror).
///
/// # Panics
///
/// Never in practice: the transcribed TU defines the module table, so the
/// size is a positive constant.
#[must_use]
#[expect(unsafe_code)]
pub fn ashift_params_size() -> usize {
    // SAFETY: the name is the TU's own table entry; the helper only reads
    // its `params_size` field.
    let size = unsafe { oracle_params_size(ASHIFT.as_ptr()) };
    usize::try_from(size).unwrap_or(0)
}

/// Runs the verbatim ashift `_homography` (file-static, TU probe) and
/// returns the 9 floats row-major. `dir` 0 = forward, nonzero = inverted.
///
/// # Errors
///
/// [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its matrix"]
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)] // Probe signature mirrors the C entry.
// `out9` is a live nine-float array and every input is a scalar.
pub fn ashift_homography(
    angle: f32,
    shift_v: f32,
    shift_h: f32,
    shear: f32,
    f_length_kb: f32,
    orthocorr: f32,
    aspect: f32,
    width: i32,
    height: i32,
    dir: i32,
) -> Result<[f32; 9], OracleError> {
    let mut out = [0.0f32; 9];
    // SAFETY: `out` is live and covers the nine cells the probe writes.
    let rc = unsafe {
        oracle_ashift_homography(
            out.as_mut_ptr(),
            angle,
            shift_v,
            shift_h,
            shear,
            f_length_kb,
            orthocorr,
            aspect,
            width,
            height,
            c_int::try_from(dir).map_err(|_| OracleError::BadInput("dir overflows"))?,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(out)
}

/// Commits verbatim ashift params and reads the eleven data cells back.
///
/// # Errors
///
/// [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its data"]
#[expect(unsafe_code)]
// The blob is params-sized and owned; `out` is a live eleven-float array.
pub fn ashift_commit(params: &AshiftParams) -> Result<AshiftData, OracleError> {
    let blob = fill_ashiftparams(params)?;
    let mut out = [0.0f32; 11];
    // SAFETY: `blob` is at least params-sized; `out` covers eleven floats.
    let rc = unsafe { oracle_ashift_commit(blob.as_ptr().cast::<c_void>(), out.as_mut_ptr()) };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(AshiftData {
        rotation: out[0],
        lensshift_v: out[1],
        lensshift_h: out[2],
        shear: out[3],
        f_length_kb: out[4],
        orthocorr: out[5],
        aspect: out[6],
        cl: out[7],
        cr: out[8],
        ct: out[9],
        cb: out[10],
    })
}

/// Runs verbatim ashift `reload_defaults` over explicit EXIF facts: returns
/// `(f_length, crop_factor, enabled)`.
///
/// # Errors
///
/// [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its defaults"]
#[expect(unsafe_code)]
// Three output slots stay live across the call; the inputs are scalars.
pub fn ashift_defaults(
    focal: f32,
    crop: f32,
    orientation: i32,
) -> Result<(f32, f32, bool), OracleError> {
    let mut f_length = 0.0f32;
    let mut crop_factor = 0.0f32;
    let mut enabled = 0 as c_int;
    // SAFETY: every pointer names a live local; all inputs are scalars.
    let rc = unsafe {
        oracle_ashift_defaults(
            focal,
            crop,
            orientation,
            &raw mut f_length,
            &raw mut crop_factor,
            &raw mut enabled,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((f_length, crop_factor, enabled != 0))
}

/// Runs verbatim ashift `modify_roi_out` (`want_out`) or `modify_roi_in`
/// over one roi at explicit params and both buf anchors. Returns the roi
/// plus the piece-enabled flag (the insane branch clears it).
///
/// # Errors
///
/// [`OracleError::BadInput`] for a malformed input roi;
/// [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its roi"]
#[expect(unsafe_code)]
// Four rois and the enabled slot stay live; the probe writes only `output`.
pub fn ashift_roi_map(
    params: &AshiftParams,
    buf_in: Roi,
    buf_out: Roi,
    want_out: bool,
    input: Roi,
) -> Result<(Roi, bool), OracleError> {
    if input.width <= 0 || input.height <= 0 || !input.scale.is_finite() || input.scale <= 0.0 {
        return Err(OracleError::BadInput("malformed input roi"));
    }
    let blob = fill_ashiftparams(params)?;
    let c_buf_in = buf_in.abi();
    let c_buf_out = buf_out.abi();
    let c_in = input.abi();
    let mut c_out = ZERO_ROI;
    let mut enabled = 0 as c_int;
    // SAFETY: every roi is a live stack value and the blob is owned; the
    // probe only reads its inputs and writes `c_out`/`enabled`.
    let rc = unsafe {
        oracle_ashift_roi(
            c_int::from(want_out),
            blob.as_ptr().cast::<c_void>(),
            &raw const c_buf_in,
            &raw const c_buf_out,
            &raw const c_in,
            &raw mut c_out,
            &raw mut enabled,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok((Roi::from_abi(&c_out), enabled != 0))
}

/// Runs verbatim ashift `distort_transform` (`back` false) or
/// `distort_backtransform` over `pts` at explicit buf anchors. Returns
/// whether the transform ran.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the point count is odd or overflows;
/// [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its points"]
#[expect(unsafe_code)]
// `pts` covers exactly `n` pairs; the blob and rois are live; the ran flag
// is a live stack slot.
pub fn ashift_distort(
    params: &AshiftParams,
    buf_in: Roi,
    buf_out: Roi,
    back: bool,
    pts: &mut [f32],
) -> Result<bool, OracleError> {
    if !pts.len().is_multiple_of(2) {
        return Err(OracleError::BadInput("odd point count"));
    }
    let blob = fill_ashiftparams(params)?;
    let n = c_int::try_from(pts.len() / 2).map_err(|_| OracleError::BadInput("too many points"))?;
    let c_buf_in = buf_in.abi();
    let c_buf_out = buf_out.abi();
    let mut ran = 0 as c_int;
    // SAFETY: `pts` is live and covers exactly `n` pairs; the roi copies
    // and blob outlive the call.
    let rc = unsafe {
        oracle_ashift_distort(
            blob.as_ptr().cast::<c_void>(),
            &raw const c_buf_in,
            &raw const c_buf_out,
            c_int::from(back),
            pts.as_mut_ptr(),
            n,
            &raw mut ran,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(ran != 0)
}

/// Runs verbatim ashift `process` over one RGBA tile at explicit params,
/// both buf anchors, and both regions.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the input is
/// short; [`OracleError::Chain`] when the probe refuses.
#[must_use = "the oracle ran for its pixels"]
#[expect(unsafe_code)]
// Fixed shapes: rois and input borrow the caller, output is owned and sized
// from `rout`; every pointer stays inside its allocation for the call.
pub fn ashift_process(
    params: &AshiftParams,
    buf_in: Roi,
    buf_out: Roi,
    rin: Roi,
    rout: Roi,
    input: &[f32],
) -> Result<Vec<f32>, OracleError> {
    let need_in = area_of(rin.width, rin.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("input area overflows"))?;
    if input.len() < need_in {
        return Err(OracleError::BadInput("input buffer short"));
    }
    let need_out = area_of(rout.width, rout.height)?
        .checked_mul(4)
        .ok_or(OracleError::BadInput("output area overflows"))?;
    let blob = fill_ashiftparams(params)?;
    let c_buf_in = buf_in.abi();
    let c_buf_out = buf_out.abi();
    let c_rin = rin.abi();
    let c_rout = rout.abi();
    let mut output = vec![0.0f32; need_out];
    // SAFETY: input has `rin` area * 4 floats, output covers `rout` area * 4;
    // the rois and blob are live.
    let rc = unsafe {
        oracle_ashift_process(
            blob.as_ptr().cast::<c_void>(),
            &raw const c_buf_in,
            &raw const c_buf_out,
            &raw const c_rin,
            &raw const c_rout,
            input.as_ptr(),
            output.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    Ok(output)
}

/// Runs verbatim `ashift` over one RGBA tile at explicit params: commit,
/// geometry, then process. Full-frame inputs only: the chain ties
/// `piece->buf_in` to `rin`, which is the product's shape.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_ashift(
    facts: &Facts,
    params: &AshiftParams,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let blob = fill_ashiftparams(params)?;
    let names = [ASHIFT.as_ptr()];
    let blobs = [blob.as_ptr().cast::<c_void>()];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        PipeType::Full,
        4,
    )
}

/// Runs verbatim `ashift` into verbatim `crop` over one RGBA tile: the
/// geometry-chain entry. Both stages derive their output regions from
/// `rin`; the caller passes `rout` matching the final crop region.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a region is malformed or the buffer is
/// short; [`OracleError::Chain`] when the C chain refuses the run.
#[must_use = "the oracle ran for its output"]
pub fn run_ashift_crop(
    facts: &Facts,
    ashift: &AshiftParams,
    crop: &CropParams,
    input: &[f32],
    rin: Roi,
    rout: Roi,
) -> Result<(Vec<f32>, StateOut), OracleError> {
    let ashift_blob = fill_ashiftparams(ashift)?;
    let crop_blob = fill_cropparams(crop)?;
    let names = [ASHIFT.as_ptr(), CROP.as_ptr()];
    let blobs = [
        ashift_blob.as_ptr().cast::<c_void>(),
        crop_blob.as_ptr().cast::<c_void>(),
    ];
    run_chain(
        &names,
        &blobs,
        facts,
        TileInput::F32(input),
        4,
        rin,
        rout,
        PipeType::Full,
        4,
    )
}

/// Runs the verbatim dimensions row over `stages` at `width_in` by
/// `height_in`: one [`DimsRow`] per stage plus the final size. The pipe
/// kind drives crop's export-alignment arm; the image orientation and
/// sensor size feed flip's NULL arm and crop's original-ratio arm.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the chain is empty or a blob length
/// overflows; [`OracleError::Chain`] when the C probe refuses.
#[must_use = "the oracle ran for its rows"]
#[expect(unsafe_code)]
// Names, blobs, and lengths are live across the call; rows cover exactly
// `count` records and the size pair is a live stack slot.
pub fn dimensions(
    stages: &[DimsStage<'_>],
    kind: PipeType,
    img_orientation: i32,
    sensor_w: i32,
    sensor_h: i32,
    width_in: i32,
    height_in: i32,
) -> Result<(Vec<DimsRow>, (i32, i32)), OracleError> {
    if stages.is_empty() {
        return Err(OracleError::BadInput("empty stage list"));
    }
    let mut blobs: Vec<Vec<u8>> = Vec::with_capacity(stages.len());
    for stage in stages {
        match stage {
            DimsStage::Flip(params) => blobs.push(fill_flipparams(params)?),
            DimsStage::Crop(params) => blobs.push(fill_cropparams(params)?),
            DimsStage::Finalscale => blobs.push(Vec::new()),
        }
    }
    let names: Vec<*const c_char> = stages
        .iter()
        .map(|stage| match stage {
            DimsStage::Flip(_) => FLIP.as_ptr(),
            DimsStage::Crop(_) => CROP.as_ptr(),
            DimsStage::Finalscale => c"finalscale".as_ptr(),
        })
        .collect();
    let ptrs: Vec<*const c_void> = blobs
        .iter()
        .map(|blob| blob.as_ptr().cast::<c_void>())
        .collect();
    let mut lens: Vec<c_int> = Vec::with_capacity(stages.len());
    for blob in &blobs {
        lens.push(
            c_int::try_from(blob.len()).map_err(|_| OracleError::BadInput("blob too large"))?,
        );
    }
    let count =
        c_int::try_from(stages.len()).map_err(|_| OracleError::BadInput("too many stages"))?;
    let mut rows = vec![
        CDimsRow {
            buf_in: CRoi {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                scale: 1.0,
            },
            buf_out: CRoi {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                scale: 1.0,
            },
        };
        stages.len()
    ];
    let mut out_w: c_int = 0;
    let mut out_h: c_int = 0;
    // SAFETY: names, blobs, and lengths are live; `rows` covers exactly
    // `count` records; the size pair is live.
    let rc = unsafe {
        oracle_dimensions(
            names.as_ptr(),
            ptrs.as_ptr(),
            lens.as_ptr(),
            count,
            kind.bits(),
            img_orientation,
            sensor_w,
            sensor_h,
            width_in,
            height_in,
            rows.as_mut_ptr(),
            &raw mut out_w,
            &raw mut out_h,
        )
    };
    if rc != 0 {
        return Err(OracleError::Chain(rc));
    }
    let rows = rows
        .iter()
        .map(|row| DimsRow {
            buf_in: Roi::from_abi(&row.buf_in),
            buf_out: Roi::from_abi(&row.buf_out),
        })
        .collect();
    Ok((rows, (out_w, out_h)))
}

/// Curve-table probe length (`MAX_RESOLUTION`, `curve_tools.h:32`).
pub const CURVE_TABLE_LEN: usize = 65536;
/// Curve node cap (`MAX_ANCHORS`, `curve_tools.h:33`).
pub const CURVE_MAX_NODES: usize = 20;
/// `CurveDataSample` success (`CT_SUCCESS`, `curve_tools.h:37`).
pub const CURVE_OK: i32 = 0;

/// Upstream linear-channel marker (`_clear_lut_curves`, `iop_profile.c:50-51`):
/// a non-null LUT whose first entry is negative tells the verbatim
/// `apply_trc` leg to pass the channel through. The remaining entries are
/// never read on that leg.
static LINEAR_MARKER: [f32; 2] = [-1.0, -1.0];

/// Samples one curve through the verbatim `dt_draw_curve_new` + `add_point` +
/// `CurveDataSample` + `smaple_values` chain: `(code, table)`. The table
/// (65536 floats) is only written when `code == CURVE_OK`; invalid inputs
/// (too many nodes, failed set) surface as the verbatim `CT_*` code with
/// the table left untouched.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the node slices disagree in length or
/// exceed [`CURVE_MAX_NODES`].
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_curve_table(
    spline: u32,
    xs: &[f32],
    ys: &[f32],
) -> Result<(i32, Vec<f32>), OracleError> {
    if xs.len() != ys.len() {
        return Err(OracleError::BadInput("curve xs/ys length mismatch"));
    }
    if xs.len() > CURVE_MAX_NODES {
        return Err(OracleError::BadInput("curve nodes exceed MAX_ANCHORS"));
    }
    let mut table = vec![0.0f32; CURVE_TABLE_LEN];
    let rc = unsafe {
        // SAFETY: same length checked above; the table fits 0x10000 floats.
        oracle_curve_table(
            spline,
            count_c_int(xs.len())?,
            xs.as_ptr(),
            ys.as_ptr(),
            table.as_mut_ptr(),
        )
    };
    Ok((rc, table))
}

/// Node counts never exceed [`CURVE_MAX_NODES`]; the fallible conversion
/// keeps clippy's `cast_possible_truncation` quiet without an `as`.
fn count_c_int(len: usize) -> Result<c_int, OracleError> {
    c_int::try_from(len).map_err(|_| OracleError::BadInput("curve count exceeds c_int"))
}

/// Maps profile TRCs to the C struct's raw pointers: `Some` channels pass
/// their table through, `None` channels pass the `-1.0f` linear marker.
fn profile_lut_ptrs(luts: &[Option<Vec<f32>>; 3]) -> [*const f32; 3] {
    luts.each_ref()
        .map(|lut| lut.as_ref().map_or(LINEAR_MARKER.as_ptr(), Vec::as_ptr))
}

/// Flattens per-channel unbounded fits for the C struct's `coeffs9`.
fn flatten_coeffs(coeffs: &[[f32; 3]; 3]) -> [f32; 9] {
    [
        coeffs[0][0],
        coeffs[0][1],
        coeffs[0][2],
        coeffs[1][0],
        coeffs[1][1],
        coeffs[1][2],
        coeffs[2][0],
        coeffs[2][1],
        coeffs[2][2],
    ]
}

/// Bare verbatim direct evaluation (`interpolate_set` + `interpolate_val`):
/// a failed set reads as 0.0, like `dt_draw_curve_calc_value` without its
/// GUI clamp.
///
/// # Errors
///
/// [`OracleError::BadInput`] when the node slices disagree in length or
/// exceed [`CURVE_MAX_NODES`].
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_curve_eval(
    spline: u32,
    xs: &[f32],
    ys: &[f32],
    xval: f32,
) -> Result<f32, OracleError> {
    if xs.len() != ys.len() {
        return Err(OracleError::BadInput("curve xs/ys length mismatch"));
    }
    if xs.len() > CURVE_MAX_NODES {
        return Err(OracleError::BadInput("curve nodes exceed MAX_ANCHORS"));
    }
    Ok(unsafe {
        // SAFETY: same length checked above; no output buffer involved.
        oracle_curve_eval(
            spline,
            count_c_int(xs.len())?,
            xs.as_ptr(),
            ys.as_ptr(),
            xval,
        )
    })
}

/// TRC profile leg for [`probe_rgb_norm`] and [`probe_uncompensate`]: the
/// matrix plus per-channel LUTs, unbounded fits, size, and nonlinear flag,
/// mirroring the `dt_iop_order_iccprofile_info_t` fields the two verbatim
/// functions read. `None` is upstream's linear channel.
#[derive(Debug, Clone)]
pub struct CurveProfile {
    /// Row-major 3x3 input matrix (`matrix_in`).
    pub matrix_in: [f32; 9],
    /// Row-major 4x4 transposed output matrix (`matrix_out_transposed`).
    pub matrix_out_t16: [f32; 16],
    /// Per-channel TRCs (`lut_in` / `lut_out`).
    pub luts: [Option<Vec<f32>>; 3],
    /// Per-channel unbounded fits.
    pub coeffs: [[f32; 3]; 3],
    /// TRC length (fits `c_int`; converted once at the gate).
    pub lutsize: c_int,
    /// Any channel nonlinear.
    pub nonlinear: bool,
}

/// Verbatim `dt_rgb_norm`: `None` runs the NULL-profile leg, `Some` builds
/// the stack profile (linear channels as the `-1.0f` marker LUT).
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_rgb_norm(pixel: [f32; 4], norm: i32, profile: Option<&CurveProfile>) -> f32 {
    let Some(profile) = profile else {
        return unsafe {
            // SAFETY: no output buffer; NULL matrix selects the NULL leg.
            oracle_rgb_norm(
                pixel.as_ptr(),
                norm,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
            )
        };
    };
    let lut_ptrs = profile_lut_ptrs(&profile.luts);
    let coeffs = flatten_coeffs(&profile.coeffs);
    unsafe {
        // SAFETY: LUT slices outlive the call; the marker is 'static.
        oracle_rgb_norm(
            pixel.as_ptr(),
            norm,
            profile.matrix_in.as_ptr(),
            lut_ptrs[0],
            lut_ptrs[1],
            lut_ptrs[2],
            coeffs.as_ptr(),
            profile.lutsize,
            c_int::from(profile.nonlinear),
        )
    }
}

/// Verbatim `dt_ioppr_uncompensate_middle_grey` against the output leg of
/// `profile`.
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_uncompensate(x: f32, profile: &CurveProfile) -> f32 {
    let lut_ptrs = profile_lut_ptrs(&profile.luts);
    let coeffs = flatten_coeffs(&profile.coeffs);
    unsafe {
        // SAFETY: LUT slices outlive the call; the marker is 'static.
        oracle_uncompensate(
            x,
            profile.matrix_out_t16.as_ptr(),
            lut_ptrs[0],
            lut_ptrs[1],
            lut_ptrs[2],
            coeffs.as_ptr(),
            profile.lutsize,
        )
    }
}
/// Node layout the rgbcurve probes share: three channels of twenty
/// `(x, y)` pairs (only the first `num[ch]` entries are read).
pub const RGBCURVE_CHANNELS: usize = 3;
/// Node slots per channel (`DT_IOP_RGBCURVE_MAXNODES`).
pub const RGBCURVE_MAX_NODES: usize = 20;
/// The node tables the rgbcurve probes exchange.
pub type RgbCurveNodes = [[[f32; 2]; RGBCURVE_MAX_NODES]; RGBCURVE_CHANNELS];

/// Verbatim rgbcurve `init`: the shipped defaults the Rust module must
/// match (two nodes `(0,0)` then `(1,1)`, monotone-Hermite, linked,
/// no compensation, luminance preservation).
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_rgbcurve_defaults() -> (
    RgbCurveNodes,
    [i32; RGBCURVE_CHANNELS],
    [i32; RGBCURVE_CHANNELS],
    i32,
    i32,
    i32,
) {
    let mut nodes = [[[0.0f32; 2]; RGBCURVE_MAX_NODES]; RGBCURVE_CHANNELS];
    let mut num = [0i32; RGBCURVE_CHANNELS];
    let mut types = [0i32; RGBCURVE_CHANNELS];
    let mut autoscale = 0i32;
    let mut comp = 0i32;
    let mut preserve = 0i32;
    unsafe {
        // SAFETY: fixed-size stack buffers; the TU writes exactly
        // 3x20x2 floats, 3 + 3 ints, and three ints.
        oracle_rgbcurve_defaults(
            nodes.as_mut_ptr().cast(),
            num.as_mut_ptr(),
            types.as_mut_ptr(),
            &raw mut autoscale,
            &raw mut comp,
            &raw mut preserve,
        );
    }
    (nodes, num, types, autoscale, comp, preserve)
}

/// Verbatim rgbcurve `commit_params` + `_generate_curve_lut` over a fresh
/// piece: three 65536-float tables plus three fit triples. `profile`
/// supplies the output leg when `Some` (the `compensate_middle_grey` path);
/// `None` selects the memcpy path.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a channel exceeds [`RGBCURVE_MAX_NODES`].
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_rgbcurve_commit(
    nodes: &RgbCurveNodes,
    num: &[i32; RGBCURVE_CHANNELS],
    types: &[i32; RGBCURVE_CHANNELS],
    autoscale: i32,
    comp: i32,
    preserve: i32,
    profile: Option<&CurveProfile>,
) -> Result<(Vec<f32>, [[f32; 3]; RGBCURVE_CHANNELS]), OracleError> {
    for &n in num {
        if n < 0 || usize::try_from(n).is_ok_and(|u| u > RGBCURVE_MAX_NODES) {
            return Err(OracleError::BadInput("rgbcurve nodes exceed MAXNODES"));
        }
    }
    let mut tables = vec![0.0f32; RGBCURVE_CHANNELS * CURVE_TABLE_LEN];
    let mut coeffs = [[0.0f32; 3]; RGBCURVE_CHANNELS];
    let flat: Vec<f32> = nodes
        .iter()
        .flat_map(|ch| ch.iter().flat_map(|pair| [pair[0], pair[1]]))
        .collect();
    if let Some(profile) = profile {
        let lut_ptrs = profile_lut_ptrs(&profile.luts);
        let fit = flatten_coeffs(&profile.coeffs);
        unsafe {
            // SAFETY: lengths checked above; the TU reads 3x20x2 floats and
            // writes 3x65536 floats plus 3x3 fits.
            oracle_rgbcurve_commit(
                flat.as_ptr(),
                num.as_ptr(),
                types.as_ptr(),
                autoscale,
                comp,
                preserve,
                profile.matrix_out_t16.as_ptr(),
                lut_ptrs[0],
                lut_ptrs[1],
                lut_ptrs[2],
                fit.as_ptr(),
                profile.lutsize,
                tables.as_mut_ptr(),
                coeffs.as_mut_ptr().cast(),
            );
        }
    } else {
        unsafe {
            // SAFETY: as above; NULL selects the memcpy path.
            oracle_rgbcurve_commit(
                flat.as_ptr(),
                num.as_ptr(),
                types.as_ptr(),
                autoscale,
                comp,
                preserve,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                tables.as_mut_ptr(),
                coeffs.as_mut_ptr().cast(),
            );
        }
    }
    Ok((tables, coeffs))
}

/// Verbatim rgbcurve `process` over caller-supplied tables and fits: the
/// data struct is fresh, so the LUT derivation re-runs deterministically
/// and the pixel arms read the caller's bytes. `profile_in` feeds the
/// linked-arm `dt_rgb_norm` input leg, `profile_out` the middle-grey output
/// leg; `None` selects the memcpy/NULL legs on that side.
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
pub fn probe_rgbcurve_process(
    tables: &[f32],
    coeffs: &[[f32; 3]; RGBCURVE_CHANNELS],
    nodes: &RgbCurveNodes,
    num: &[i32; RGBCURVE_CHANNELS],
    types: &[i32; RGBCURVE_CHANNELS],
    autoscale: i32,
    comp: i32,
    preserve: i32,
    profile_in: Option<&CurveProfile>,
    profile_out: Option<&CurveProfile>,
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
) {
    let flat: Vec<f32> = nodes
        .iter()
        .flat_map(|ch| ch.iter().flat_map(|pair| [pair[0], pair[1]]))
        .collect();
    let flat_coeffs: Vec<f32> = coeffs.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let width_c = c_int::try_from(width).unwrap_or(0);
    let height_c = c_int::try_from(height).unwrap_or(0);
    // Owned fit arrays: the C side only borrows them for the call.
    let in_fit_owned;
    let out_fit_owned;
    let (in_matrix, in0, in1, in2, in_fit, in_size, in_nonlinear) = match profile_in {
        Some(selected) => {
            let ptrs = profile_lut_ptrs(&selected.luts);
            in_fit_owned = flatten_coeffs(&selected.coeffs);
            (
                selected.matrix_in.as_ptr(),
                ptrs[0],
                ptrs[1],
                ptrs[2],
                in_fit_owned.as_ptr(),
                selected.lutsize,
                c_int::from(selected.nonlinear),
            )
        }
        None => (
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
        ),
    };
    let (out_matrix, out0, out1, out2, out_fit, out_size) = match profile_out {
        Some(selected) => {
            let ptrs = profile_lut_ptrs(&selected.luts);
            out_fit_owned = flatten_coeffs(&selected.coeffs);
            (
                selected.matrix_out_t16.as_ptr(),
                ptrs[0],
                ptrs[1],
                ptrs[2],
                out_fit_owned.as_ptr(),
                selected.lutsize,
            )
        }
        None => (
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
        ),
    };
    unsafe {
        // SAFETY: the caller sizes input/output at 4*w*h; the TU reads and
        // writes exactly that window. LUT slices and the owned fits outlive
        // the call; the linear marker is 'static.
        oracle_rgbcurve_process(
            tables.as_ptr(),
            flat_coeffs.as_ptr(),
            flat.as_ptr(),
            num.as_ptr(),
            types.as_ptr(),
            autoscale,
            comp,
            preserve,
            in_matrix,
            in0,
            in1,
            in2,
            in_fit,
            in_size,
            in_nonlinear,
            out_matrix,
            out0,
            out1,
            out2,
            out_fit,
            out_size,
            input.as_ptr(),
            output.as_mut_ptr(),
            width_c,
            height_c,
        );
    }
}

/// Verbatim `dt_iop_estimate_exp`: four sample pairs in, one fit triple out.
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_estimate_exp(x: &[f32; 4], y: &[f32; 4]) -> [f32; 3] {
    let mut coeff = [0.0f32; 3];
    unsafe {
        // SAFETY: fixed 4-in, 3-out buffers.
        oracle_estimate_exp(x.as_ptr(), y.as_ptr(), coeff.as_mut_ptr());
    }
    coeff
}

/// Verbatim `dt_ioppr_compensate_middle_grey` against the input leg of
/// `profile` (the decode TRCs): the GUI-histogram direction the Rust
/// forward function mirrors. Pass the input-leg profile.
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_compensate(x: f32, profile: &CurveProfile) -> f32 {
    let lut_ptrs = profile_lut_ptrs(&profile.luts);
    let coeffs = flatten_coeffs(&profile.coeffs);
    let mut matrix_in_t16 = [0.0f32; 16];
    #[allow(clippy::indexing_slicing)]
    // Fixed 3x3 transpose: every index is constant-bounded by the ranges.
    for r in 0..3 {
        for c in 0..3 {
            matrix_in_t16[r * 4 + c] = profile.matrix_in[c * 3 + r];
        }
    }
    unsafe {
        // SAFETY: LUT slices outlive the call; the marker is 'static.
        oracle_compensate(
            x,
            matrix_in_t16.as_ptr(),
            lut_ptrs[0],
            lut_ptrs[1],
            lut_ptrs[2],
            coeffs.as_ptr(),
            profile.lutsize,
        )
    }
}

/// Verbatim `_blend_normal_unbounded` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:387-403`): four-channel faces in,
/// blended face out, `out[3] = mask` per pixel. The caller sizes `a`, `b`,
/// `out`, and `mask` at `4 * stride` lanes each (mask `stride`); `out`
/// starts as a copy of `b` (the module-output face). `stride` is the pixel
/// count both sides agree on.
#[expect(unsafe_code)]
pub fn probe_blend_rgb_normal(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: the caller sizes the four faces at 4/4/4/1 lanes per pixel
        // over `stride` pixels; the row function reads and writes exactly
        // that window.
        oracle_blend_rgb_normal(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_normal_unbounded` over Lab
/// (`src/develop/blends/blendif_lab.c:371-394`) with `_blend_Lab_scale` /
/// `_blend_Lab_rescale` (`:327-341`): scale → lerp → rescale, `out[3] = mask`
/// per pixel. Same face contract as [`probe_blend_rgb_normal`]. The door
/// bakes the entry's fixed bounds (`{0,-1,-1,0}` / `{1,1,1,1}`); the
/// unbounded row never reads them.
#[expect(unsafe_code)]
pub fn probe_blend_lab_normal(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as the RGB probe; the door fills the
        // bounds from the compilation unit's constants.
        oracle_blend_lab_normal(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_normal_bounded` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:369-384`): same face contract as
/// [`probe_blend_rgb_normal`], clamped to [0, 1].
#[expect(unsafe_code)]
pub fn probe_blend_rgb_bounded(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: both faces are four lanes per pixel and `mask` one per
        // pixel over `stride` pixels; the row function reads and writes
        // exactly that window.
        oracle_blend_rgb_bounded(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_lighten` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:405-420`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_lighten(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_lighten(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_darken` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:423-438`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_darken(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_darken(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_multiply` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:441-456`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_multiply(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_multiply(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_average` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:459-474`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_average(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_average(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_add` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:477-492`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_add(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_add(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_subtract` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:495-510`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_subtract(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_subtract(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_difference` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:513-528`) — the row
/// `_choose_blend_func` maps both `DIFFERENCE` and `DIFFERENCE2` to.
#[expect(unsafe_code)]
pub fn probe_blend_rgb_difference(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_difference(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_screen` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:531-548`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_screen(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_screen(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_overlay` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:551-573`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_overlay(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_overlay(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_softlight` over display RGB
/// (`src/develop/blends/blendif_rgb_hsl.c:576-598`).
#[expect(unsafe_code)]
pub fn probe_blend_rgb_softlight(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_rgb_bounded`].
        oracle_blend_rgb_softlight(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_normal_bounded` over Lab
/// (`src/develop/blends/blendif_lab.c:345-368`) with the entry's fixed
/// bounds (`:1481-1482`), applied by the C door.
#[expect(unsafe_code)]
pub fn probe_blend_lab_bounded(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same face sizing as [`probe_blend_rgb_bounded`]; the
        // bounds live in the C door and outlive the call.
        oracle_blend_lab_bounded(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_lighten` over Lab
/// (`src/develop/blends/blendif_lab.c:397-423`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_lighten(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_lighten(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_darken` over Lab
/// (`src/develop/blends/blendif_lab.c:426-452`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_darken(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_darken(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_multiply` over Lab
/// (`src/develop/blends/blendif_lab.c:455-480`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_multiply(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_multiply(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_average` over Lab
/// (`src/develop/blends/blendif_lab.c:483-506`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_average(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_average(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_add` over Lab
/// (`src/develop/blends/blendif_lab.c:509-532`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_add(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_add(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_subtract` over Lab
/// (`src/develop/blends/blendif_lab.c:535-559`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_subtract(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_subtract(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_difference2` over Lab
/// (`src/develop/blends/blendif_lab.c:593-620`): `max3f` of the scaled
/// channel differences into L, a/b zeroed.
#[expect(unsafe_code)]
pub fn probe_blend_lab_difference2(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_difference2(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_screen` over Lab
/// (`src/develop/blends/blendif_lab.c:623-656`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_screen(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_screen(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_overlay` over Lab
/// (`src/develop/blends/blendif_lab.c:659-696`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_overlay(a: &[f32], b: &[f32], out: &mut [f32], mask: &[f32], stride: usize) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_overlay(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `_blend_softlight` over Lab
/// (`src/develop/blends/blendif_lab.c:699-735`).
#[expect(unsafe_code)]
pub fn probe_blend_lab_softlight(
    a: &[f32],
    b: &[f32],
    out: &mut [f32],
    mask: &[f32],
    stride: usize,
) {
    unsafe {
        // SAFETY: same sizing contract as [`probe_blend_lab_bounded`].
        oracle_blend_lab_softlight(
            a.as_ptr(),
            b.as_ptr(),
            out.as_mut_ptr(),
            mask.as_ptr(),
            stride,
        );
    }
}

/// Verbatim `max3f` (`src/common/dttypes.h:261-264`): the largest of three
/// lanes, the reducer Lab's `difference2` row calls.
#[expect(unsafe_code)]
#[must_use]
pub fn probe_blend_max3f(values: [f32; 3]) -> f32 {
    unsafe {
        // SAFETY: the probe reads exactly three lanes.
        oracle_blend_max3f(values.as_ptr())
    }
}

/// The twelve upstream mode codes this wave ships
/// (`src/develop/blend.h:50-97`), in the fixed order of the GUI mode table
/// (`src/develop/blend_gui.c:59-145`) filtered to them: normal2, average,
/// difference2, bounded, lighten, darken, screen, multiply, add, subtract,
/// overlay, softlight.
#[expect(unsafe_code)]
#[must_use]
pub fn blend_mode_codes() -> [u32; 12] {
    let mut out = [0u32; 12];
    // SAFETY: the probe writes exactly twelve lanes into `out`.
    unsafe {
        oracle_blend_mode_codes(out.as_mut_ptr());
    }
    out
}

/// One drawn-mask region for the mask probes: `(x, y, width, height,
/// scale)`, the uncropped pipe input size, and the loader crop
/// (rawprepare's `left`/`top`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskRegion {
    /// Left edge in pipe pixels.
    pub x: i32,
    /// Top edge in pipe pixels.
    pub y: i32,
    /// Region width.
    pub width: i32,
    /// Region height.
    pub height: i32,
    /// Resolution relative to the input image.
    pub scale: f32,
    /// Uncropped pipe input width (`piece->pipe->iwidth`).
    pub image_width: i32,
    /// Uncropped pipe input height (`piece->pipe->iheight`).
    pub image_height: i32,
    /// Loader crop left (`rawprepare` `left`).
    pub crop_x: i32,
    /// Loader crop top (`rawprepare` `top`).
    pub crop_y: i32,
}

/// Verbatim `_circle_get_mask_roi` (`src/develop/masks/circle.c:1151-1374`)
/// with the loader crop as the chain's one transform (`crop_x`/`crop_y` fed
/// through the verbatim rawprepare `distort_*`): writes one value per region
/// pixel and returns the drawn extent `(x0, y0, x1, y1)`.
///
/// The wrapper zeroes the whole buffer first, which is what the flexi
/// group's first-member fold does outside the extent, so the result is the
/// group mask for a single member at opacity 1.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_circle_roi(
    center: [f32; 2],
    radius: f32,
    border: f32,
    region: &MaskRegion,
    buffer: &mut [f32],
) -> Result<[i32; 4], OracleError> {
    let pixels = usize::try_from(region.width)
        .ok()
        .and_then(|w| usize::try_from(region.height).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask region size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask buffer is not one value per pixel",
        ));
    }
    let mut extent = [0i32; 4];
    unsafe {
        // SAFETY: the buffer holds exactly width*height f32; the TU writes
        // only that window and fills the four extent slots.
        oracle_mask_circle_roi(
            center.as_ptr(),
            radius,
            border,
            region.image_width,
            region.image_height,
            region.crop_x,
            region.crop_y,
            region.x,
            region.y,
            region.width,
            region.height,
            region.scale,
            buffer.as_mut_ptr(),
            extent.as_mut_ptr(),
        );
    }
    Ok(extent)
}

/// Verbatim `_gradient_get_mask_roi` (`src/develop/masks/gradient.c:1238-1386`)
/// with the loader crop as the chain's one transform; `state` is
/// `dt_masks_gradient_states_t`
/// (1 linear, 2 sigmoidal). Same contract as [`probe_mask_circle_roi`].
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
#[expect(clippy::too_many_arguments)] // one verbatim entry point; a struct would rename the upstream fields
pub fn probe_mask_gradient_roi(
    anchor: [f32; 2],
    rotation: f32,
    compression: f32,
    steepness: f32,
    curvature: f32,
    linear: bool,
    region: &MaskRegion,
    buffer: &mut [f32],
) -> Result<[i32; 4], OracleError> {
    let pixels = usize::try_from(region.width)
        .ok()
        .and_then(|w| usize::try_from(region.height).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask region size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask buffer is not one value per pixel",
        ));
    }
    let state = if linear { 1 } else { 2 };
    let mut extent = [0i32; 4];
    unsafe {
        // SAFETY: same sizing contract as the circle probe.
        oracle_mask_gradient_roi(
            anchor.as_ptr(),
            rotation,
            compression,
            steepness,
            curvature,
            state,
            region.image_width,
            region.image_height,
            region.crop_x,
            region.crop_y,
            region.x,
            region.y,
            region.width,
            region.height,
            region.scale,
            buffer.as_mut_ptr(),
            extent.as_mut_ptr(),
        );
    }
    Ok(extent)
}

/// Verbatim `_ellipse_get_mask_roi` (`src/develop/masks/ellipse.c:1790-1998`)
/// with `_fill_mask` (`:1472-1537`) and the loader crop as the chain's one
/// transform. `proportional` selects `DT_MASKS_ELLIPSE_PROPORTIONAL`; the
/// radii are normalized by `min(image_width, image_height)` like upstream.
/// Same contract as [`probe_mask_circle_roi`].
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_ellipse_roi(
    center: [f32; 2],
    radius: [f32; 2],
    rotation: f32,
    border: f32,
    proportional: bool,
    region: &MaskRegion,
    buffer: &mut [f32],
) -> Result<[i32; 4], OracleError> {
    let pixels = usize::try_from(region.width)
        .ok()
        .and_then(|w| usize::try_from(region.height).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask region size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask buffer is not one value per pixel",
        ));
    }
    let mut extent = [0i32; 4];
    unsafe {
        // SAFETY: same sizing contract as the circle probe.
        oracle_mask_ellipse_roi(
            center.as_ptr(),
            radius.as_ptr(),
            rotation,
            border,
            c_int::from(proportional),
            region.image_width,
            region.image_height,
            region.crop_x,
            region.crop_y,
            region.x,
            region.y,
            region.width,
            region.height,
            region.scale,
            buffer.as_mut_ptr(),
            extent.as_mut_ptr(),
        );
    }
    Ok(extent)
}

/// One verbatim flexi-group fold over two planes: `dest` folds `member` in
/// with `opacity`, inverting the member first when `inverted` is true.
/// The seven functions below call the verbatim `dt_masks_combine_*`
/// (`src/develop/masks/group.c:643-785,905-964`) with no dispatch, so a
/// driver that picks the wrong one fails instead of agreeing with a
/// same-shaped mistake in the implementation.
///
/// # Errors
///
/// A length error when the two planes differ in length.
#[expect(unsafe_code)]
fn probe_mask_combine(
    oracle: unsafe extern "C" fn(*mut f32, *const f32, usize, f32, c_int),
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    if dest.len() != member.len() {
        return Err(OracleError::BadInput(
            "mask combine planes differ in length",
        ));
    }
    unsafe {
        // SAFETY: both planes hold exactly the same count the wrapper folds.
        oracle(
            dest.as_mut_ptr(),
            member.as_ptr(),
            dest.len(),
            opacity,
            c_int::from(inverted),
        );
    }
    Ok(())
}

/// Verbatim `dt_masks_combine_maximum` (`src/develop/masks/group.c:643-667`).
/// Same contract as the combine driver above.
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_maximum(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(oracle_mask_combine_maximum, dest, member, opacity, inverted)
}

/// Verbatim `dt_masks_combine_minimum` (`src/develop/masks/group.c:669-693`).
/// Same contract as [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_minimum(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(oracle_mask_combine_minimum, dest, member, opacity, inverted)
}

/// Verbatim `dt_masks_combine_product` (`src/develop/masks/group.c:905-932`).
/// Same contract as [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_product(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(oracle_mask_combine_product, dest, member, opacity, inverted)
}

/// Verbatim `dt_masks_combine_sum` (`src/develop/masks/group.c:728-752`).
/// Same contract as [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_sum(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(oracle_mask_combine_sum, dest, member, opacity, inverted)
}

/// Verbatim `dt_masks_combine_difference`
/// (`src/develop/masks/group.c:702-726`). Same contract as
/// [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_difference(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(
        oracle_mask_combine_difference,
        dest,
        member,
        opacity,
        inverted,
    )
}

/// Verbatim `dt_masks_combine_exclusion`
/// (`src/develop/masks/group.c:754-785`). Same contract as
/// [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_exclusion(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(
        oracle_mask_combine_exclusion,
        dest,
        member,
        opacity,
        inverted,
    )
}

/// Verbatim `dt_masks_combine_screen` (`src/develop/masks/group.c:935-964`).
/// Same contract as [`probe_mask_combine_maximum`].
///
/// # Errors
///
/// A length error when the two planes differ in length.
pub fn probe_mask_combine_screen(
    dest: &mut [f32],
    member: &[f32],
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    probe_mask_combine(oracle_mask_combine_screen, dest, member, opacity, inverted)
}

/// Verbatim `_fold_first_maximum` (`src/develop/masks/group.c:967-991`),
/// the in-place first-member fold, via the TU's pure forwarding wrapper.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_fold_first(
    buffer: &mut [f32],
    width: usize,
    height: usize,
    opacity: f32,
    inverted: bool,
) -> Result<(), OracleError> {
    let pixels = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("mask fold region overflows"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput("mask fold buffer misfits its region"));
    }
    unsafe {
        // SAFETY: the buffer holds exactly the count the wrapper folds.
        oracle_mask_fold_first(
            buffer.as_mut_ptr(),
            buffer.len(),
            opacity,
            c_int::from(inverted),
        );
    }
    Ok(())
}

/// Verbatim `both_positive` (`src/develop/masks/group.c:695-700`), via the
/// TU's pure forwarding wrapper: the `int` 0/1 contract the difference and
/// exclusion folds multiply with.
#[must_use]
#[expect(unsafe_code)]
pub fn probe_mask_both_positive(a: f32, b: f32) -> bool {
    unsafe {
        // SAFETY: pure function of two floats; no memory access.
        oracle_mask_both_positive(a, b) != 0
    }
}

/// Verbatim `dt_iop_image_fill` (`src/common/imagebuf.c:273-313`) with the
/// channel fixed at 1: fills `buffer` (row-major, `width * height`) with
/// `fill_value`.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_fill(
    buffer: &mut [f32],
    fill_value: f32,
    width: usize,
    height: usize,
) -> Result<(), OracleError> {
    let pixels = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("mask fill region overflows"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput("mask fill buffer misfits its region"));
    }
    unsafe {
        // SAFETY: the buffer holds exactly the count the wrapper fills.
        oracle_mask_image_fill(buffer.as_mut_ptr(), fill_value, width, height);
    }
    Ok(())
}

/// Verbatim `dt_iop_image_invert` (`src/common/imagebuf.c:399-425`) with the
/// channel fixed at 1: `buffer[k] = max_value - buffer[k]`.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_invert(
    buffer: &mut [f32],
    max_value: f32,
    width: usize,
    height: usize,
) -> Result<(), OracleError> {
    let pixels = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("mask invert region overflows"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask invert buffer misfits its region",
        ));
    }
    unsafe {
        // SAFETY: the buffer holds exactly the count the wrapper inverts.
        oracle_mask_image_invert(buffer.as_mut_ptr(), max_value, width, height);
    }
    Ok(())
}

/// Verbatim `dt_iop_image_mul_const` (`src/common/imagebuf.c:427-453`) with
/// the channel fixed at 1: `buffer[k] *= mul_value`.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_mul_const(
    buffer: &mut [f32],
    mul_value: f32,
    width: usize,
    height: usize,
) -> Result<(), OracleError> {
    let pixels = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("mask gain region overflows"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput("mask gain buffer misfits its region"));
    }
    unsafe {
        // SAFETY: the buffer holds exactly the count the wrapper scales.
        oracle_mask_image_mul_const(buffer.as_mut_ptr(), mul_value, width, height);
    }
    Ok(())
}

/// Verbatim `dt_develop_blendif_process_parameters`
/// (`src/develop/blend.c:162-217`) with the blend colorspace fixed at Lab
/// (2), the only one this wave reaches: it selects the A/B `offset = 0.5`.
/// Writes one six-item block per channel into `out`.
///
/// # Errors
///
/// A length error when `parameters_in` / `boost` / `out` are not 64 / 16 / 96
/// long.
#[expect(unsafe_code)]
pub fn probe_blendif_process_parameters(
    blendif: u32,
    parameters_in: &[f32],
    boost: &[f32],
    out: &mut [f32],
) -> Result<(), OracleError> {
    if parameters_in.len() != 64 {
        return Err(OracleError::BadInput("blendif parameters not 64 values"));
    }
    if boost.len() != 16 {
        return Err(OracleError::BadInput("blendif boost not 16 values"));
    }
    if out.len() != 96 {
        return Err(OracleError::BadInput("blendif output not 96 values"));
    }
    unsafe {
        // SAFETY: the three windows hold exactly the counts read above; the
        // wrapper writes the 96 output slots the function documents.
        oracle_blendif_process_parameters(
            blendif,
            parameters_in.as_ptr(),
            boost.as_ptr(),
            out.as_mut_ptr(),
        );
    }
    Ok(())
}

/// Verbatim `_blendif_compute_factor`
/// (`src/develop/blends/blendif_lab.c:60-92`): one channel's response at
/// `value` from its six-processed-parameter block.
///
/// # Errors
///
/// A length error when `parameters` is not six values.
#[expect(unsafe_code)]
pub fn probe_blendif_lab_factor(
    value: f32,
    invert_mask: bool,
    parameters: &[f32],
) -> Result<f32, OracleError> {
    if parameters.len() != 6 {
        return Err(OracleError::BadInput("blendif factor parameters not 6"));
    }
    unsafe {
        // SAFETY: the block holds exactly the six values the function reads.
        Ok(oracle_blendif_lab_factor(
            value,
            u32::from(invert_mask),
            parameters.as_ptr(),
        ))
    }
}

/// Verbatim `dt_develop_blendif_lab_make_mask`
/// (`src/develop/blends/blendif_lab.c:191-324`) with `roi_in == roi_out`
/// (`{0, 0, width, height, scale 1}`), the model's identity region, and
/// `piece->colors = 4` (Lab). `mask_io` is the caller's prefilled plane, in
/// and out; `guide_in` / `guide_out` are four-channel row-major.
///
/// # Errors
///
/// A length error when `parameters_in` / `boost` / the guides / `mask_io`
/// do not match 64 / 16 / `4*width*height` / `width*height`, or when
/// `width`/`height` do not fit `c_int`.
#[expect(unsafe_code)]
#[expect(clippy::too_many_arguments)] // one verbatim entry point; a struct would rename the upstream fields
pub fn probe_blendif_lab_make_mask(
    blendif: u32,
    parameters_in: &[f32],
    boost: &[f32],
    mask_mode: u32,
    mask_combine: u32,
    opacity: f32,
    guide_in: &[f32],
    guide_out: &[f32],
    width: usize,
    height: usize,
    mask_io: &mut [f32],
) -> Result<(), OracleError> {
    if parameters_in.len() != 64 {
        return Err(OracleError::BadInput("blendif parameters not 64 values"));
    }
    if boost.len() != 16 {
        return Err(OracleError::BadInput("blendif boost not 16 values"));
    }
    let pixels = width
        .checked_mul(height)
        .ok_or(OracleError::BadInput("blendif region overflows"))?;
    let lanes = pixels
        .checked_mul(4)
        .ok_or(OracleError::BadInput("blendif guide overflows"))?;
    if mask_io.len() != pixels {
        return Err(OracleError::BadInput(
            "blendif mask buffer misfits its region",
        ));
    }
    if guide_in.len() != lanes || guide_out.len() != lanes {
        return Err(OracleError::BadInput(
            "blendif guide is not four channels per pixel",
        ));
    }
    let width = c_int::try_from(width)
        .map_err(|_| OracleError::BadInput("blendif width does not fit c_int"))?;
    let height = c_int::try_from(height)
        .map_err(|_| OracleError::BadInput("blendif height does not fit c_int"))?;
    unsafe {
        // SAFETY: every window holds exactly the counts checked above; the
        // wrapper sizes both ROIs from `width`/`height`.
        oracle_blendif_lab_make_mask(
            blendif,
            parameters_in.as_ptr(),
            boost.as_ptr(),
            mask_mode,
            mask_combine,
            opacity,
            guide_in.as_ptr(),
            guide_out.as_ptr(),
            width,
            height,
            mask_io.as_mut_ptr(),
        );
    }
    Ok(())
}

/// Verbatim `_path_get_pts_border` (`src/develop/masks/path.c:1436-1937`)
/// with `source = FALSE` and `DT_DEV_TRANSFORM_DIR_BACK_INCL` (the loader
/// crop, through the verbatim rawprepare `distort_transform`).
///
/// `nodes` is the flat per-node array the C wrapper unpacks into
/// `dt_masks_point_path_t`: `corner[2], ctrl1[2], ctrl2[2], border[2], state`,
/// nine floats per node. Returns the interleaved `(x, y)` `points` array and,
/// when `with_border` is true, the `border` array; both keep upstream's
/// layout (the first `3 * node_count` points are the control head). The two
/// returned vectors hold floats (twice the upstream point counts).
///
/// # Errors
///
/// A length error when `nodes` is not nine floats per node; a length error
/// from the C side if the two-pass capacity negotiation fails.
#[expect(unsafe_code)]
pub fn probe_mask_path_pts(
    nodes: &[f32],
    image: (i32, i32),
    crop: (i32, i32),
    with_border: bool,
) -> Result<(Vec<f32>, Vec<f32>), OracleError> {
    if !nodes.len().is_multiple_of(9) {
        return Err(OracleError::BadInput(
            "mask path nodes are not nine floats each",
        ));
    }
    if image.0 < 0 || image.1 < 0 {
        return Err(OracleError::BadInput("mask path image size"));
    }
    let nb = c_int::try_from(nodes.len() / 9)
        .map_err(|_| OracleError::BadInput("mask path node count"))?;
    let mut counts = [0i32; 2];
    // First pass only measures; the wrapper frees its arrays either way.
    unsafe {
        // SAFETY: no output buffers are touched when the capacities are zero;
        // the wrapper writes exactly two counts.
        let _ = oracle_mask_path_pts(
            nodes.as_ptr(),
            nb,
            image.0,
            image.1,
            crop.0,
            crop.1,
            c_int::from(with_border),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            counts.as_mut_ptr(),
        );
    }
    let points_len =
        usize::try_from(counts[0]).map_err(|_| OracleError::BadInput("mask path point count"))?;
    let border_len =
        usize::try_from(counts[1]).map_err(|_| OracleError::BadInput("mask path border count"))?;
    let mut points = vec![0.0f32; points_len];
    let mut border = vec![0.0f32; border_len];
    let mut counts2 = [0i32; 2];
    let ok = unsafe {
        // SAFETY: the buffers are exactly the lengths the first pass reported;
        // the wrapper copies at most those counts.
        oracle_mask_path_pts(
            nodes.as_ptr(),
            nb,
            image.0,
            image.1,
            crop.0,
            crop.1,
            c_int::from(with_border),
            points.as_mut_ptr(),
            c_int::try_from(points_len)
                .map_err(|_| OracleError::BadInput("mask path point count"))?,
            border.as_mut_ptr(),
            c_int::try_from(border_len)
                .map_err(|_| OracleError::BadInput("mask path border count"))?,
            counts2.as_mut_ptr(),
        )
    };
    if ok == 0 || counts2 != counts {
        return Err(OracleError::BadInput("mask path buffer negotiation"));
    }
    Ok((points, border))
}

/// Verbatim `_path_get_mask_roi` (`src/develop/masks/path.c:5466-5826`) with
/// `_path_bounding_box_raw` (`:4881`), `_path_crop_to_roi` (`:5271`) and
/// `_path_falloff_roi` (`:5430`), and the loader crop as the chain's one
/// transform.
///
/// `nodes` is the flat nine-floats-per-node array [`probe_mask_path_pts`]
/// takes. `buffer` keeps the caller's prefill: upstream's contract is "all
/// zeros, unless extent is given", and this probe always passes an extent, so
/// the extent-bounded clear and both extent writes are part of the
/// comparison. Returns upstream's return value (`1` for a drawn stamp, `0`
/// when the path has fewer than three points) and the extent.
///
/// # Errors
///
/// A length error when `nodes` is not nine floats per node, the region is
/// negative-sized, or `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_path_roi(
    nodes: &[f32],
    region: &MaskRegion,
    buffer: &mut [f32],
) -> Result<(c_int, [i32; 4]), OracleError> {
    if !nodes.len().is_multiple_of(9) {
        return Err(OracleError::BadInput(
            "mask path nodes are not nine floats each",
        ));
    }
    if region.image_width < 0 || region.image_height < 0 {
        return Err(OracleError::BadInput("mask path image size"));
    }
    let pixels = usize::try_from(region.width)
        .ok()
        .and_then(|w| usize::try_from(region.height).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask region size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask buffer is not one value per pixel",
        ));
    }
    let nb = c_int::try_from(nodes.len() / 9)
        .map_err(|_| OracleError::BadInput("mask path node count"))?;
    let mut extent = [0i32; 4];
    let ok = unsafe {
        // SAFETY: the buffer holds exactly width*height f32; the TU writes
        // only that window and fills the four extent slots.
        oracle_mask_path_roi(
            nodes.as_ptr(),
            nb,
            region.image_width,
            region.image_height,
            region.crop_x,
            region.crop_y,
            region.x,
            region.y,
            region.width,
            region.height,
            region.scale,
            buffer.as_mut_ptr(),
            extent.as_mut_ptr(),
        )
    };
    Ok((ok, extent))
}

/// Verbatim `_path_crop_to_roi` (`src/develop/masks/path.c:5271-5428`):
/// clips the packed `[x, y]` run to the region, rewriting the outside
/// segments onto its edges in place. Returns upstream's return value
/// (`1` when a node sits clearly inside, `0` for a wholly enclosed region).
///
/// # Errors
///
/// A length error when `point_count` is not positive or `path` is not
/// exactly `2 * point_count` long.
#[expect(unsafe_code)]
pub fn probe_mask_path_crop_to_roi(
    path: &mut [f32],
    point_count: c_int,
    xmin: f32,
    xmax: f32,
    ymin: f32,
    ymax: f32,
) -> Result<c_int, OracleError> {
    let count =
        usize::try_from(point_count).map_err(|_| OracleError::BadInput("mask path clip count"))?;
    if count == 0 || path.len() != 2 * count {
        return Err(OracleError::BadInput("mask path clip length"));
    }
    let ok = unsafe {
        // SAFETY: the buffer holds exactly 2*point_count f32; the TU
        // rewrites at most that window and reads no other memory.
        oracle_mask_path_crop_to_roi(path.as_mut_ptr(), point_count, xmin, xmax, ymin, ymax)
    };
    Ok(ok)
}

/// Verbatim `_path_bounding_box_raw` (`src/develop/masks/path.c:4881-4926`):
/// the union box of the border samples (skip zones followed) and the path
/// points, both from the head on. Returns `[xmin, xmax, ymin, ymax]`, the
/// same order the Rust transcription returns its tuple in.
///
/// # Errors
///
/// A length error when `points` is not `2 * num_points` or `border` is not
/// `2 * num_borders` long.
#[expect(unsafe_code)]
pub fn probe_mask_path_bounding_box_raw(
    points: &[f32],
    border: &[f32],
    nb_corner: c_int,
    num_points: c_int,
    num_borders: c_int,
) -> Result<[f32; 4], OracleError> {
    let npts =
        usize::try_from(num_points).map_err(|_| OracleError::BadInput("mask path box count"))?;
    let nbds =
        usize::try_from(num_borders).map_err(|_| OracleError::BadInput("mask path box count"))?;
    if points.len() != 2 * npts || border.len() != 2 * nbds {
        return Err(OracleError::BadInput("mask path box length"));
    }
    let mut out = [0.0f32; 4];
    unsafe {
        // SAFETY: both inputs hold exactly their declared counts; the TU
        // reads at most those windows and fills the four output slots.
        oracle_mask_path_bounding_box_raw(
            points.as_ptr(),
            border.as_ptr(),
            nb_corner,
            num_points,
            num_borders,
            out.as_mut_ptr(),
        );
    }
    Ok(out)
}

/// Verbatim `_path_falloff_roi` (`src/develop/masks/path.c:5430-5462`): one
/// falloff segment, clipped to the buffer, with the two one-pixel-offset
/// writes that close integer-rounding gaps.
///
/// # Errors
///
/// A length error when `buffer` is not `width * height` long.
#[expect(unsafe_code)]
pub fn probe_mask_path_falloff_roi(
    buffer: &mut [f32],
    p0: [i32; 2],
    p1: [i32; 2],
    bw: c_int,
    bh: c_int,
) -> Result<(), OracleError> {
    let pixels = usize::try_from(bw)
        .ok()
        .and_then(|w| usize::try_from(bh).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask falloff size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask falloff buffer is not one value per pixel",
        ));
    }
    let mut a = p0;
    let mut b = p1;
    unsafe {
        // SAFETY: the buffer holds exactly width*height f32; the TU writes
        // only that window. The endpoint arrays are caller-owned locals the
        // TU only reads.
        oracle_mask_path_falloff_roi(buffer.as_mut_ptr(), a.as_mut_ptr(), b.as_mut_ptr(), bw, bh);
    }
    Ok(())
}

/// Verbatim `_path_get_mask_roi` with a NULL extent: the contract-external
/// input (a kept prefill, no clear) used only to pin the `v > 0.5` fill
/// comparator. Same contract as [`probe_mask_path_roi`] otherwise; the test
/// comment at the call site records why the prefill is not zero.
///
/// # Errors
///
/// The same length errors as [`probe_mask_path_roi`].
#[expect(unsafe_code)]
pub fn probe_mask_path_roi_no_extent(
    nodes: &[f32],
    region: &MaskRegion,
    buffer: &mut [f32],
) -> Result<c_int, OracleError> {
    if !nodes.len().is_multiple_of(9) {
        return Err(OracleError::BadInput(
            "mask path nodes are not nine floats each",
        ));
    }
    if region.image_width < 0 || region.image_height < 0 {
        return Err(OracleError::BadInput("mask path image size"));
    }
    let pixels = usize::try_from(region.width)
        .ok()
        .and_then(|w| usize::try_from(region.height).ok().map(|h| w * h))
        .ok_or(OracleError::BadInput("mask region size"))?;
    if buffer.len() != pixels {
        return Err(OracleError::BadInput(
            "mask buffer is not one value per pixel",
        ));
    }
    let nb = c_int::try_from(nodes.len() / 9)
        .map_err(|_| OracleError::BadInput("mask path node count"))?;
    let ok = unsafe {
        // SAFETY: the buffer holds exactly width*height f32; the TU writes
        // only that window and touches no extent storage.
        oracle_mask_path_roi_no_extent(
            nodes.as_ptr(),
            nb,
            region.image_width,
            region.image_height,
            region.crop_x,
            region.crop_y,
            region.x,
            region.y,
            region.width,
            region.height,
            region.scale,
            buffer.as_mut_ptr(),
        )
    };
    Ok(ok)
}

/// Verbatim `dt_develop_blend_params_t` blob length: `sizeof` in the
/// transcribed TU, not a Rust-side mirror (B14-0b layout gate).
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
pub fn blend_params_size() -> usize {
    // SAFETY: the TU helper reads no memory, it returns a constant.
    unsafe { oracle_blend_params_size() }
}

/// Verbatim `dt_develop_blend_params_t` layout: slot 0 is the blob size,
/// then the 23 field offsets in struct order (B14-0b layout gate).
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
pub fn blend_params_layout() -> [usize; 24] {
    let mut out = [0usize; 24];
    // SAFETY: the TU helper writes exactly 24 slots into our live array.
    unsafe { oracle_blend_params_layout(out.as_mut_ptr()) };
    out
}

/// Verbatim `dt_masks_point_parametric_t` size (`sizeof` in the transcribed
/// TU): the XMP writer's 340-byte member row mirrors it (B14-1c-c-2).
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
pub fn parametric_point_size() -> usize {
    // SAFETY: the TU helper reads no memory, it returns a constant.
    unsafe { oracle_parametric_point_size() }
}

/// Verbatim `dt_masks_point_parametric_t` layout: slot 0 is the struct size,
/// then the seven field offsets in struct order (blendif .. disabled).
#[must_use = "the oracle ran for its output"]
#[expect(unsafe_code)]
pub fn parametric_point_layout() -> [usize; 8] {
    let mut out = [0usize; 8];
    // SAFETY: the TU helper writes exactly 8 slots into our live array.
    unsafe { oracle_parametric_point_layout(out.as_mut_ptr()) };
    out
}

/// Level triples the rgblevels probes share: `[channel][black, grey, white]`.
pub const RGBLEVELS_CHANNELS: usize = 3;
/// Entries per channel (`black, grey, white`).
pub const RGBLEVELS_TRIPLE: usize = 3;
/// The level triples the rgblevels probes exchange.
pub type RgbLevels = [[f32; RGBLEVELS_TRIPLE]; RGBLEVELS_CHANNELS];

/// Verbatim rgblevels `init`: the shipped defaults the Rust module must
/// match (all three channels `0 / 0.5 / 1`, linked, luminance preservation).
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_rgblevels_defaults() -> (RgbLevels, i32, i32) {
    let mut levels = [[0.0f32; RGBLEVELS_TRIPLE]; RGBLEVELS_CHANNELS];
    let mut autoscale = 0i32;
    let mut preserve = 0i32;
    unsafe {
        // SAFETY: fixed-size stack buffers; the TU writes 3x3 floats and
        // two ints.
        oracle_rgblevels_defaults(
            levels.as_mut_ptr().cast(),
            &raw mut autoscale,
            &raw mut preserve,
        );
    }
    (levels, autoscale, preserve)
}

/// Verbatim rgblevels `commit_params` over a malloc'd data struct (like
/// `init_pipe`): three 65536-float tables plus three `inv_gamma` values.
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_rgblevels_commit(
    autoscale: i32,
    preserve: i32,
    levels: &RgbLevels,
) -> (Vec<f32>, [f32; RGBLEVELS_CHANNELS]) {
    let mut tables = vec![0.0f32; RGBLEVELS_CHANNELS * CURVE_TABLE_LEN];
    let mut inv_gamma = [0.0f32; RGBLEVELS_CHANNELS];
    unsafe {
        // SAFETY: fixed 3x3 input, 3x65536 plus 3 outputs; the TU reads
        // and writes exactly those windows.
        oracle_rgblevels_commit(
            autoscale,
            preserve,
            levels.as_ptr().cast(),
            tables.as_mut_ptr(),
            inv_gamma.as_mut_ptr(),
        );
    }
    (tables, inv_gamma)
}

/// Verbatim rgblevels `commit_params` then verbatim `process` over one
/// tight RGBA plane: the pixel arms always read the commit's own tables.
/// `profile` feeds the linked-arm `dt_rgb_norm` input leg; `None` selects
/// the NULL-profile leg. The independent arm leaves the fourth channel
/// unwritten upstream, so the caller must pre-fill `output` (in-place
/// equivalence) before comparing it.
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
pub fn probe_rgblevels_process(
    autoscale: i32,
    preserve: i32,
    levels: &RgbLevels,
    profile: Option<&CurveProfile>,
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
) {
    let width_c = c_int::try_from(width).unwrap_or(0);
    let height_c = c_int::try_from(height).unwrap_or(0);
    let owned;
    let (matrix, lut0, lut1, lut2, fit, size, nonlinear) = match profile {
        Some(selected) => {
            let ptrs = profile_lut_ptrs(&selected.luts);
            owned = flatten_coeffs(&selected.coeffs);
            (
                selected.matrix_in.as_ptr(),
                ptrs[0],
                ptrs[1],
                ptrs[2],
                owned.as_ptr(),
                selected.lutsize,
                c_int::from(selected.nonlinear),
            )
        }
        None => (
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
        ),
    };
    unsafe {
        // SAFETY: the caller sizes input/output at 4*w*h; the TU reads and
        // writes exactly that window. The LUT slices and the owned fit
        // outlive the call; the linear marker is 'static.
        oracle_rgblevels_process(
            autoscale,
            preserve,
            levels.as_ptr().cast(),
            matrix,
            lut0,
            lut1,
            lut2,
            fit,
            size,
            nonlinear,
            input.as_ptr(),
            output.as_mut_ptr(),
            width_c,
            height_c,
        );
    }
}

/// Tone-curve channels (L, a, b).
pub const TONECURVE_CHANNELS: usize = 3;
/// Node slots per channel (`MAX_ANCHORS`, shared with the curve sampler).
pub const TONECURVE_MAX_NODES: usize = CURVE_MAX_NODES;
/// The node pairs the tonecurve probes exchange
/// (`[channel][slot][x, y]`).
pub type ToneNodes = [[[f32; 2]; TONECURVE_MAX_NODES]; TONECURVE_CHANNELS];
/// Committed tonecurve tables plus the fifteen extrapolation fits: three
/// 65536-float tables back to back, three L-fit values, twelve ab-fit values.
pub type ToneCommitTables = (Vec<f32>, [f32; 3], [f32; 12]);

/// Verbatim tonecurve `init`: the shipped defaults the Rust module must
/// match (L two nodes, a/b three with the midpoint, monotone-Hermite,
/// RGB-linked, unbound a/b, average preservation).
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_tonecurve_defaults() -> (
    ToneNodes,
    [i32; TONECURVE_CHANNELS],
    [i32; TONECURVE_CHANNELS],
    i32,
    i32,
    i32,
) {
    let mut nodes = [[[0.0f32; 2]; TONECURVE_MAX_NODES]; TONECURVE_CHANNELS];
    let mut num = [0i32; TONECURVE_CHANNELS];
    let mut types = [0i32; TONECURVE_CHANNELS];
    let mut autoscale = 0i32;
    let mut unbound = 0i32;
    let mut preserve = 0i32;
    unsafe {
        // SAFETY: fixed-size stack buffers; the TU writes exactly
        // 3x20x2 floats, 3 + 3 ints, and three ints.
        oracle_tonecurve_defaults(
            nodes.as_mut_ptr().cast(),
            num.as_mut_ptr(),
            types.as_mut_ptr(),
            &raw mut autoscale,
            &raw mut unbound,
            &raw mut preserve,
        );
    }
    (nodes, num, types, autoscale, unbound, preserve)
}

/// Verbatim tonecurve `init` + `init_pipe` + `commit_params` over a fresh
/// data struct (malloc'd, like the pipe): three 65536-float tables, three
/// L-fit values, twelve ab-fit values.
///
/// # Errors
///
/// [`OracleError::BadInput`] when a channel count is outside 1..=20.
#[expect(unsafe_code)]
#[must_use = "the oracle ran for its output"]
pub fn probe_tonecurve_commit(
    nodes: &ToneNodes,
    num: &[i32; TONECURVE_CHANNELS],
    types: &[i32; TONECURVE_CHANNELS],
    autoscale: i32,
    unbound: i32,
    preserve: i32,
) -> Result<ToneCommitTables, OracleError> {
    for &n in num {
        if n < 1 || usize::try_from(n).is_ok_and(|u| u > TONECURVE_MAX_NODES) {
            return Err(OracleError::BadInput("tonecurve nodes exceed 1..=20"));
        }
    }
    let mut tables = vec![0.0f32; TONECURVE_CHANNELS * CURVE_TABLE_LEN];
    let mut coeffs_l = [0.0f32; 3];
    let mut coeffs_ab = [0.0f32; 12];
    let flat: Vec<f32> = nodes
        .iter()
        .flat_map(|ch| ch.iter().flat_map(|pair| [pair[0], pair[1]]))
        .collect();
    unsafe {
        // SAFETY: lengths checked above; the TU reads 3x20x2 floats and
        // writes 3x65536 floats plus 3 + 12 fits.
        oracle_tonecurve_commit(
            flat.as_ptr(),
            num.as_ptr(),
            types.as_ptr(),
            autoscale,
            unbound,
            preserve,
            tables.as_mut_ptr(),
            coeffs_l.as_mut_ptr(),
            coeffs_ab.as_mut_ptr(),
        );
    }
    Ok((tables, coeffs_l, coeffs_ab))
}

/// Verbatim tonecurve `commit_params` then verbatim `process` over one
/// tight Lab plane: the pixel arms always read the commit's own tables.
/// `profile` feeds the RGB-arm `dt_rgb_norm` prophoto leg; `None` selects
/// the null leg (only valid with `preserve == NONE`, which never reads it).
#[expect(unsafe_code)]
#[allow(clippy::too_many_arguments)]
pub fn probe_tonecurve_process(
    nodes: &ToneNodes,
    num: &[i32; TONECURVE_CHANNELS],
    types: &[i32; TONECURVE_CHANNELS],
    autoscale: i32,
    unbound: i32,
    preserve: i32,
    profile: Option<&CurveProfile>,
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
) {
    let flat: Vec<f32> = nodes
        .iter()
        .flat_map(|ch| ch.iter().flat_map(|pair| [pair[0], pair[1]]))
        .collect();
    let width_c = c_int::try_from(width).unwrap_or(0);
    let height_c = c_int::try_from(height).unwrap_or(0);
    let owned;
    let (matrix, lut0, lut1, lut2, fit, size, nonlinear) = match profile {
        Some(selected) => {
            let ptrs = profile_lut_ptrs(&selected.luts);
            owned = flatten_coeffs(&selected.coeffs);
            (
                selected.matrix_in.as_ptr(),
                ptrs[0],
                ptrs[1],
                ptrs[2],
                owned.as_ptr(),
                selected.lutsize,
                c_int::from(selected.nonlinear),
            )
        }
        None => (
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
        ),
    };
    unsafe {
        // SAFETY: the caller sizes input/output at 4*w*h; the TU reads and
        // writes exactly that window. The LUT slices and the owned fit
        // outlive the call; the linear marker is 'static.
        oracle_tonecurve_process(
            flat.as_ptr(),
            num.as_ptr(),
            types.as_ptr(),
            autoscale,
            unbound,
            preserve,
            matrix,
            lut0,
            lut1,
            lut2,
            fit,
            size,
            nonlinear,
            input.as_ptr(),
            output.as_mut_ptr(),
            width_c,
            height_c,
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use super::{
        BufferType, ColorFacts, ColorParams, ColoroutParams, DEMOSAIC_PASSTHROUGH_MONOCHROME,
        DT_IMAGE_MONOCHROME, DT_IMAGE_S_RAW, DemoFacts, DemoParams, Facts, GammaParams, HlParams,
        HotParams, OracleError, Params, PipeType, Roi, TempFacts, TempParams, TileInput,
        demosaic_roi_in, demosaic_roi_out, rawprepare_defaults, run_colorin, run_colorout,
        run_demosaic, run_gamma, run_highlights, run_hotpixels, run_rawprepare,
        run_rawprepare_hotpixels, run_temperature, segmentize_probe, temperature_bogus,
        temperature_find_coeffs, temperature_tint_xyz,
    };

    // ARW-shaped facts: RGGB Bayer, black 512, white 15360, no loader crop.
    fn argb_facts() -> Facts {
        Facts {
            width: 64,
            height: 64,
            p_width: 64,
            p_height: 64,
            crop: [0, 0, 0, 0],
            black: [512, 512, 512, 512],
            white: 15360,
            filters: 0x9494_9494,
            xtrans: [0; 36],
            flags: 64,
            buf_channels: 1,
            buf_datatype: BufferType::Uint16,
            id: 1,
        }
    }

    fn unit_params() -> Params {
        Params {
            crop: [0, 0, 0, 0],
            black: [512, 512, 512, 512],
            white: 15360,
            flat_field: false,
        }
    }

    #[test]
    fn checkpoint_runs_verbatim_process_on_a_synthetic_tile() {
        let facts = argb_facts();
        let params = unit_params();
        // 8x8 ramp straddling black (512) and white (15360).
        let input: Vec<f32> = (0..64i16).map(|i| 500.0 + f32::from(i) * 250.0).collect();
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let (output, state) =
            run_rawprepare(&facts, &params, TileInput::F32(&input), rin, rin).expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(state.filters, 0x9494_9494);
        assert_eq!(state.processed_maximum, [1.0; 4]);
        assert_eq!((state.p_width, state.p_height), (64, 64));
        // Hand-computed: (in - 512) / (15360 - 512), Bayer-uniform levels.
        for (i, pixel) in output.iter().enumerate() {
            let want = (input[i] - 512.0) / 14848.0;
            assert_eq!(*pixel, want, "pixel {i}");
        }
    }

    #[test]
    fn u16_leg_matches_f32_leg_on_exact_casts() {
        let facts = argb_facts();
        let params = unit_params();
        let words: Vec<u16> = (0..64)
            .map(|i| u16::try_from(500 + i * 250).unwrap())
            .collect();
        let floats: Vec<f32> = words.iter().map(|w| f32::from(*w)).collect();
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let (words_out, _) = run_rawprepare(&facts, &params, TileInput::U16(&words), rin, rin)
            .expect("u16 leg runs");
        let (floats_out, _) = run_rawprepare(&facts, &params, TileInput::F32(&floats), rin, rin)
            .expect("f32 leg runs");
        assert_eq!(words_out, floats_out);
    }

    #[test]
    fn defaults_come_from_the_image_facts() {
        let mut facts = argb_facts();
        facts.crop = [4, 6, 8, 10];
        let defaults = rawprepare_defaults(&facts).expect("defaults run");
        assert_eq!(defaults.crop, [4, 6, 8, 10]);
        assert_eq!(defaults.black, [512, 512, 512, 512]);
        assert_eq!(defaults.white, 15360);
        assert!(!defaults.flat_field);
    }

    #[test]
    fn hotpixels_fixes_an_isolated_hot_pixel() {
        let facts = argb_facts();
        let params = HotParams {
            strength: 0.25,
            threshold: 0.05,
            markfixed: false,
            permissive: false,
        };
        let mut input = vec![0.5f32; 64];
        input[3 * 8 + 3] = 5.0;
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let (output, state) =
            run_hotpixels(&facts, &params, PipeType::Full, &input, rin, rin).expect("oracle runs");
        assert!(state.enabled);
        // The hot pixel drops to the brightest same-color neighbor; the
        // flat field around it is untouched.
        assert_eq!(output[3 * 8 + 3], 0.5);
        for (i, pixel) in output.iter().enumerate() {
            if i != 3 * 8 + 3 {
                assert_eq!(*pixel, input[i], "pixel {i}");
            }
        }
    }

    #[test]
    fn markfixed_paints_on_full_and_drops_on_export() {
        let facts = argb_facts();
        let marked = HotParams {
            strength: 0.25,
            threshold: 0.05,
            markfixed: true,
            permissive: false,
        };
        let plain = HotParams {
            markfixed: false,
            ..marked
        };
        let mut input = vec![0.5f32; 64];
        input[3 * 8 + 3] = 5.0;
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let (full_out, _) =
            run_hotpixels(&facts, &marked, PipeType::Full, &input, rin, rin).expect("full runs");
        let (export_out, _) = run_hotpixels(&facts, &marked, PipeType::Export, &input, rin, rin)
            .expect("export runs");
        let (plain_out, _) =
            run_hotpixels(&facts, &plain, PipeType::Export, &input, rin, rin).expect("plain runs");
        // Same-color cross around (3,3): (3,1), (3,5), (3,7) at stride 2.
        assert_eq!(full_out[3 * 8 + 1], 5.0);
        assert_eq!(full_out[3 * 8 + 5], 5.0);
        assert_eq!(full_out[3 * 8 + 7], 5.0);
        assert_ne!(full_out, export_out);
        assert_eq!(export_out, plain_out);
    }

    // Mono small-RAW facts: no RAW bit, 4-wide float buffer.
    fn mono_facts() -> Facts {
        let mut facts = argb_facts();
        facts.filters = 0;
        facts.flags = DT_IMAGE_S_RAW | DT_IMAGE_MONOCHROME;
        facts.buf_channels = 4;
        facts.buf_datatype = BufferType::Float;
        facts
    }

    #[test]
    fn two_module_chain_refuses_mono() {
        let facts = mono_facts();
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let input = vec![0.5f32; 8 * 8 * 4];
        let params = HotParams {
            strength: 0.25,
            threshold: 0.05,
            markfixed: false,
            permissive: false,
        };
        let err = run_rawprepare_hotpixels(
            &facts,
            &unit_params(),
            &params,
            PipeType::Full,
            TileInput::F32(&input),
            rin,
        )
        .expect_err("mono chain refuses");
        assert!(
            matches!(err, OracleError::BadInput(_)),
            "loud refusal: {err}"
        );
    }

    #[test]
    fn disabled_four_wide_stage_passes_everything_through() {
        let facts = mono_facts();
        let params = HotParams {
            strength: 0.0,
            threshold: 0.05,
            markfixed: false,
            permissive: false,
        };
        let input: Vec<f32> = (0..256i16).map(|i| f32::from(i % 251) * 0.01).collect();
        let rin = Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        };
        let (output, state) =
            run_hotpixels(&facts, &params, PipeType::Full, &input, rin, rin).expect("oracle runs");
        assert!(!state.enabled, "strength zero disables the piece");
        assert_eq!(output, input, "all four lanes pass through");
    }

    fn temp_facts() -> TempFacts {
        TempFacts {
            base: argb_facts(),
            wb: [2.5273, 1.0, 1.7344, 0.0],
            xyz_to_cam: None,
        }
    }

    #[test]
    fn temperature_smoke_multiplies_and_publishes() {
        let facts = temp_facts();
        let params = TempParams {
            red: 2.0,
            green: 1.0,
            blue: 1.5,
            various: 1.0,
            // User mode: as-shot and camera reference apply the image's
            // own multipliers, not these stored ones.
            preset: 2,
            late_correction: false,
        };
        // 4x4 ones on RGGB: R cells double, B cells gain 1.5, G stays.
        let input = vec![1.0f32; 16];
        let rin = Roi {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
            scale: 1.0,
        };
        let (output, state) = run_temperature(&facts, &params, PipeType::Full, &input, rin, rin, 1)
            .expect("oracle runs");
        // RGGB rows: R G R G / G B G B, repeated.
        let want: [f32; 16] = [
            2.0, 1.0, 2.0, 1.0, //
            1.0, 1.5, 1.0, 1.5, //
            2.0, 1.0, 2.0, 1.0, //
            1.0, 1.5, 1.0, 1.5, //
        ];
        assert_eq!(output, want);
        assert!(state.temp_enabled);
        assert_eq!(state.temp_coeffs, [2.0, 1.0, 1.5, 1.0]);
        assert_eq!(state.processed_maximum, [2.0, 1.0, 1.5, 1.0]);
    }

    #[test]
    fn temperature_find_coeffs_prefers_sane_as_shot() {
        let coeffs = temperature_find_coeffs(&temp_facts()).expect("oracle runs");
        // Widened f32s, like the C `double` copy of `wb_coeffs`.
        let want = [f64::from(2.5273f32), 1.0, f64::from(1.7344f32), 0.0];
        assert_eq!(coeffs, want);
    }

    #[test]
    fn temperature_find_coeffs_falls_back_without_wb_or_matrix() {
        let mut facts = temp_facts();
        facts.wb = [0.0; 4];
        let coeffs = temperature_find_coeffs(&facts).expect("oracle runs");
        assert_eq!(coeffs, [2.0, 1.0, 1.5, 1.0]);
    }

    #[test]
    fn temperature_bogus_needs_a_matrix() {
        assert!(
            temperature_bogus(&temp_facts())
                .expect("oracle runs")
                .is_none(),
            "no matrix, no bogus daylight"
        );
    }

    #[test]
    fn temperature_tint_xyz_runs_finite() {
        let xyz = temperature_tint_xyz(5000.0, 1.0).expect("oracle runs");
        assert!(
            xyz.iter().all(|v| v.is_finite() && *v > 0.0),
            "positive finite XYZ: {xyz:?}"
        );
    }

    fn hl_params(mode: i32, clip: f32) -> HlParams {
        HlParams {
            mode,
            strength: 0.0,
            clip,
            noise_level: 0.0,
            iterations: 30,
            scales: 6,
            candidating: 0.4,
            combine: 2.0,
            recovery: 0,
            solid_color: 0.0,
        }
    }

    fn small_roi() -> Roi {
        Roi {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
            scale: 1.0,
        }
    }

    #[test]
    fn highlights_clip_clamps_a_flat_overexposed_tile() {
        let facts = argb_facts();
        let input = vec![5.0f32; 64];
        let roi = small_roi();
        let (output, state) =
            run_highlights(&facts, &hl_params(0, 1.0), PipeType::Full, &input, roi, roi)
                .expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output, vec![1.0f32; 64]);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_lch_passes_an_unclipped_tile_through() {
        let facts = argb_facts();
        let input = vec![0.5f32; 64];
        let roi = small_roi();
        let (output, state) =
            run_highlights(&facts, &hl_params(1, 1.0), PipeType::Full, &input, roi, roi)
                .expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_opposed_is_deterministic_and_not_clip() {
        let facts = argb_facts();
        let mut input = vec![0.5f32; 64];
        for row in 3..5 {
            for col in 3..5 {
                input[row * 8 + col] = 5.0;
            }
        }
        let roi = small_roi();
        let opposed = hl_params(5, 1.0);
        let (first, state) = run_highlights(&facts, &opposed, PipeType::Full, &input, roi, roi)
            .expect("oracle runs");
        assert!(state.enabled);
        let (second, _) = run_highlights(&facts, &opposed, PipeType::Full, &input, roi, roi)
            .expect("oracle runs again");
        assert_eq!(first, second, "opposed recomputes identically per run");
        // Clipped sensels keep scene-referred values (>= input), never 1.0.
        for row in 3..5 {
            for col in 3..5 {
                assert!(
                    first[row * 8 + col] >= 5.0,
                    "opposed holds the highlight: {}",
                    first[row * 8 + col]
                );
            }
        }
        let (clipped, _) =
            run_highlights(&facts, &hl_params(0, 1.0), PipeType::Full, &input, roi, roi)
                .expect("clip runs");
        assert_ne!(first, clipped, "opposed is not clip");
    }

    #[test]
    fn highlights_laplacian_passes_an_unclipped_tile_through() {
        let facts = argb_facts();
        let input = vec![0.5f32; 64];
        let roi = small_roi();
        let (output, state) =
            run_highlights(&facts, &hl_params(3, 1.0), PipeType::Full, &input, roi, roi)
                .expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_laplacian_is_deterministic_with_noise() {
        let facts = argb_facts();
        let mut input = vec![0.5f32; 64];
        for row in 2..6 {
            for col in 2..6 {
                input[row * 8 + col] = 5.0;
            }
        }
        let roi = small_roi();
        let laplacian = HlParams {
            noise_level: 0.1,
            iterations: 2,
            scales: 2,
            ..hl_params(3, 0.5)
        };
        let (first, state) = run_highlights(&facts, &laplacian, PipeType::Full, &input, roi, roi)
            .expect("oracle runs");
        assert!(state.enabled);
        let (second, _) = run_highlights(&facts, &laplacian, PipeType::Full, &input, roi, roi)
            .expect("oracle runs again");
        // Per-pixel splitmix32/xoshiro seeds: the noise leg recomputes
        // identically per run, so the transcription can match it bitwise.
        assert_eq!(first, second, "laplacian recomputes identically per run");
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_inpaint_passes_an_unclipped_tile_through() {
        let facts = argb_facts();
        let input = vec![0.5f32; 64];
        let roi = small_roi();
        let (output, state) =
            run_highlights(&facts, &hl_params(2, 1.0), PipeType::Full, &input, roi, roi)
                .expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_inpaint_rebuilds_a_clipped_block_deterministically() {
        let facts = argb_facts();
        let mut input = vec![0.5f32; 64];
        for row in 2..6 {
            for col in 2..6 {
                input[row * 8 + col] = 5.0;
            }
        }
        let roi = small_roi();
        let inpaint = hl_params(2, 1.0);
        let (first, state) = run_highlights(&facts, &inpaint, PipeType::Full, &input, roi, roi)
            .expect("oracle runs");
        assert!(state.enabled);
        let (second, _) = run_highlights(&facts, &inpaint, PipeType::Full, &input, roi, roi)
            .expect("oracle runs again");
        // No random source anywhere in the leg: ratio state walks each line
        // deterministically, so the transcription can match it bitwise.
        assert_eq!(first, second, "inpaint recomputes identically per run");
        // Unclipped sensels pass through; a block-edge sensel rebuilds from
        // neighbour ratios instead of clamping to the threshold (the block
        // centre has clipped neighbours in all four directions, so it lands
        // exactly on the threshold instead — no assertion there).
        assert_eq!(first[0], 0.5);
        assert_ne!(first[2 * 8 + 2], 1.0);
        assert!(first[2 * 8 + 2] < 5.0);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_segments_passes_an_unclipped_tile_through() {
        let facts = argb_facts();
        let input = vec![0.5f32; 64];
        let roi = small_roi();
        let (output, state) =
            run_highlights(&facts, &hl_params(4, 1.0), PipeType::Full, &input, roi, roi)
                .expect("oracle runs");
        assert!(state.enabled);
        // Nothing clips: the opposed pre-pass copies through and the
        // segmentation bails before touching a plane (`anyclipped < 20`).
        assert_eq!(output, input);
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn highlights_segments_rebuilds_a_clipped_block_deterministically() {
        let facts = argb_facts();
        let mut input = vec![0.5f32; 64];
        for row in 2..6 {
            for col in 2..6 {
                input[row * 8 + col] = 5.0;
            }
        }
        let roi = small_roi();
        let segments = hl_params(4, 1.0);
        let (first, state) = run_highlights(&facts, &segments, PipeType::Full, &input, roi, roi)
            .expect("oracle runs");
        assert!(state.enabled);
        let (second, _) = run_highlights(&facts, &segments, PipeType::Full, &input, roi, roi)
            .expect("oracle runs again");
        // The pre-pass, floodfill, and candidate search are all
        // deterministic, so the transcription can match them bitwise.
        assert_eq!(first, second, "segments recomputes identically per run");
        assert_eq!(first[0], 0.5);
        // Clipped sensels keep scene-referred values, never the threshold.
        for row in 2..6 {
            for col in 2..6 {
                assert!(
                    first[row * 8 + col] >= 5.0,
                    "segments holds the highlight: {}",
                    first[row * 8 + col]
                );
            }
        }
        assert_eq!(state.processed_maximum, [1.0; 4]);
    }

    #[test]
    fn segmentize_probe_segments_a_dilated_block() {
        // One 4x4 block in a 40x40 mask, combine radius 0 (= one 3x3
        // dilation, no erosion): the block grows to 6x6 = 36 cells and
        // fills segment id 2 with a marked border; slots 0/1 stay cleared.
        let mut mask = vec![0u32; 40 * 40];
        for row in 16..20 {
            for col in 16..20 {
                mask[row * 40 + col] = 1;
            }
        }
        let probe = segmentize_probe(&mask, 40, 40, 9, 0, 256).expect("probe runs");
        assert_eq!(probe.slots, 256);
        assert_eq!(probe.nr, 3);
        assert_eq!(probe.boxes[0], [0, 0, 0, 0, 0]);
        assert_eq!(probe.boxes[1], [0, 0, 0, 0, 0]);
        assert_eq!(probe.boxes[2][4], 36);
        assert!(probe.boxes[2][0] <= 16 && probe.boxes[2][1] >= 19);
        assert!(probe.boxes[2][2] <= 16 && probe.boxes[2][3] >= 19);
        for row in 16..20 {
            for col in 16..20 {
                assert_eq!(probe.data[row * 40 + col], 2);
            }
        }
    }

    fn demo_facts() -> DemoFacts {
        DemoFacts {
            base: argb_facts(),
            iso: 100.0,
        }
    }

    fn demo_roi() -> Roi {
        Roi {
            x: 0,
            y: 0,
            width: 64,
            height: 64,
            scale: 1.0,
        }
    }

    fn color_facts() -> ColorFacts {
        let mut base = argb_facts();
        base.buf_channels = 4;
        base.buf_datatype = BufferType::Float;
        ColorFacts {
            base,
            iso: 100.0,
            wb: [1.0, 1.0, 1.0, 1.0],
            xyz_to_cam: Some([
                0.4124, 0.3576, 0.1804, //
                0.2126, 0.7152, 0.0722, //
                0.0193, 0.1192, 0.9503, //
            ]),
            d65_color_matrix: None,
            profile: None,
            camera_makermodel: "oracle test".to_owned(),
        }
    }

    #[test]
    fn colorin_matrix_leg_runs_and_stays_finite() {
        let facts = color_facts();
        let params = ColorParams::defaults();
        let mut input = Vec::with_capacity(16 * 16 * 4);
        for i in 0..16 * 16 {
            let v = f32::from(u8::try_from(i % 251).unwrap_or(0)) / 255.0;
            input.extend_from_slice(&[v, 1.0 - v, 0.5 * v, 1.0]);
        }
        let roi = Roi {
            x: 0,
            y: 0,
            width: 16,
            height: 16,
            scale: 1.0,
        };
        let (output, state) =
            run_colorin(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output.len(), input.len());
        assert!(output.iter().all(|v| v.is_finite()));
        // Alpha is copied through.
        for (i, pixel) in output.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(pixel[3], 1.0, "alpha at {i}");
        }
        assert_ne!(output, input, "color conversion must change pixels");
    }

    #[test]
    fn colorout_srgb_runs_finite_and_zeroes_alpha() {
        let facts = color_facts();
        let params = ColoroutParams::defaults();
        let input = vec![50.0f32, 10.0, -20.0, 0.7, 20.0, 0.0, 0.0, 0.1];
        let roi = Roi {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            scale: 1.0,
        };
        let (output, state) =
            run_colorout(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert!(state.enabled);
        assert!(output.iter().all(|v| v.is_finite()), "{output:?}");
        // Upstream's matrix arm writes four lanes with the padded matrix's
        // zero fourth column; pinned so the Rust port matches.
        assert_eq!(output[3], 0.0);
        assert_eq!(output[7], 0.0);
    }

    #[test]
    fn colorout_lab_passes_all_four_lanes() {
        let facts = color_facts();
        let params = ColoroutParams {
            profile_type: 6, // DT_COLORSPACE_LAB
            filename: String::new(),
            intent: 0,
        };
        let input = vec![50.0f32, 10.0, -20.0, 0.3];
        let roi = Roi {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            scale: 1.0,
        };
        let (output, _) =
            run_colorout(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert_eq!(output, input);
    }

    #[test]
    fn gamma_copies_channels_and_sets_alpha() {
        let facts = color_facts();
        let params = GammaParams::defaults();
        let input = vec![0.1f32, 0.2, 0.3, 0.0, 2.0, -1.0, 0.5, 0.4];
        let roi = Roi {
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            scale: 1.0,
        };
        let (output, state) =
            run_gamma(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output, [0.1, 0.2, 0.3, 1.0, 2.0, -1.0, 0.5, 1.0]);
    }

    #[test]
    fn demosaic_passthrough_monochrome_replicates_a_flat_tile() {
        let facts = demo_facts();
        let mut params = DemoParams::defaults();
        params.method = DEMOSAIC_PASSTHROUGH_MONOCHROME;
        let input = vec![0.5f32; 64 * 64];
        let roi = demo_roi();
        let (output, state) =
            run_demosaic(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(output.len(), 64 * 64 * 4);
        for pixel in output.as_chunks::<4>().0 {
            assert_eq!(pixel, &[0.5, 0.5, 0.5, 0.0]);
        }
    }

    #[test]
    fn demosaic_rcd_is_deterministic_and_finite() {
        let facts = demo_facts();
        let params = DemoParams::defaults();
        let input: Vec<f32> = (0..64 * 64)
            .map(|i| f32::from(u8::try_from(i % 256).unwrap_or(0)) / 1024.0)
            .collect();
        let roi = demo_roi();
        let (first, state) =
            run_demosaic(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        let (second, _) =
            run_demosaic(&facts, &params, PipeType::Full, &input, roi, roi).expect("oracle runs");
        assert!(state.enabled);
        assert_eq!(first, second);
        assert!(first.iter().all(|v| v.is_finite()));
        for pixel in first.as_chunks::<4>().0 {
            assert_eq!(pixel[3], 0.0);
        }
    }

    #[test]
    fn demosaic_roi_zeroes_the_output_origin() {
        let facts = demo_facts();
        let params = DemoParams::defaults();
        let rin = Roi {
            x: 4,
            y: 6,
            width: 64,
            height: 64,
            scale: 1.0,
        };
        let rout = demosaic_roi_out(&facts.base, &params, rin).expect("oracle maps");
        assert_eq!((rout.x, rout.y, rout.width, rout.height), (0, 0, 64, 64));
        let back = demosaic_roi_in(&facts.base, &params, rout).expect("oracle maps");
        assert_eq!(
            (
                back.x,
                back.y,
                back.width,
                back.height,
                back.scale.to_bits()
            ),
            (0, 0, 64, 64, 1.0f32.to_bits())
        );
    }
}
