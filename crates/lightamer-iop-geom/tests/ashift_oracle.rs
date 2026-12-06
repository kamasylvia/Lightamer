// SPDX-License-Identifier: GPL-3.0-or-later
//! `ashift` (manual path) against the verbatim upstream oracle: the
//! homography matrix (the load-bearing gate), commit and defaults, the roi
//! pair, the distort pair, and resampled pixels. Every float gate is bitwise
//! (`to_bits` per cell).

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]

use lightamer_iop_geom::modules::ashift::{
    AshiftCommit, AshiftModule, homography, resolve_crop_box,
};
use lightamer_iop_traits::{
    ColorSpace, CommitData, ImageInfo, IopModule, PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx,
};
use lightamer_oracle as oracle;
use oracle::{AshiftData, AshiftParams, BufferType, Facts};
use serde_json::{Map, Value, json};

fn params_map(p: &AshiftParams) -> Map<String, Value> {
    json!({
        "rotation": {"type": "float", "value": p.rotation},
        "lensshift_v": {"type": "float", "value": p.lensshift_v},
        "lensshift_h": {"type": "float", "value": p.lensshift_h},
        "shear": {"type": "float", "value": p.shear},
        "f_length": {"type": "float", "value": p.f_length},
        "crop_factor": {"type": "float", "value": p.crop_factor},
        "orthocorr": {"type": "float", "value": p.orthocorr},
        "aspect": {"type": "float", "value": p.aspect},
        "mode": {"type": "int", "value": p.mode},
        "cl": {"type": "float", "value": p.cl},
        "cr": {"type": "float", "value": p.cr},
        "ct": {"type": "float", "value": p.ct},
        "cb": {"type": "float", "value": p.cb},
    })
    .as_object()
    .expect("obj")
    .clone()
}

fn neutral() -> AshiftParams {
    AshiftParams {
        rotation: 0.0,
        lensshift_v: 0.0,
        lensshift_h: 0.0,
        shear: 0.0,
        f_length: 28.0,
        crop_factor: 1.0,
        orthocorr: 100.0,
        aspect: 1.0,
        mode: 0,
        cl: 0.0,
        cr: 1.0,
        ct: 0.0,
        cb: 1.0,
    }
}

fn image(w: u32, h: u32) -> ImageInfo {
    ImageInfo::new(w, h, ColorSpace::Rgb)
}

fn product(p: &AshiftParams, img: &ImageInfo) -> CommitData {
    let mut state = PipeState::from_image(img);
    AshiftModule
        .commit(&params_map(p), img, &mut state, PipeKind::Full)
        .expect("commit")
}

fn commit_of(p: &AshiftParams, img: &ImageInfo) -> AshiftCommit {
    *product(p, img)
        .downcast_ref::<AshiftCommit>()
        .expect("ashift commit product")
}

fn facts(w: i32, h: i32) -> Facts {
    Facts {
        width: w,
        height: h,
        p_width: w,
        p_height: h,
        crop: [0, 0, 0, 0],
        black: [0, 0, 0, 0],
        white: 16383,
        filters: 0,
        xtrans: [0; 36],
        flags: 0,
        buf_channels: 4,
        buf_datatype: BufferType::Float,
        id: 1,
    }
}

fn our_roi(r: &oracle::Roi) -> Roi {
    Roi::new(r.x, r.y, r.width, r.height, r.scale)
}

fn oracle_roi(r: Roi) -> oracle::Roi {
    oracle::Roi {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        scale: r.scale,
    }
}

/// Deterministic LCG in `[0, 1)`.
fn next_unit(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*state >> 40) as u32 & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Deterministic RGBA pattern with distinct lanes.
fn pattern(w: i32, h: i32, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let n = w as usize * h as usize * 4;
    (0..n).map(|_| next_unit(&mut state)).collect()
}

fn assert_matrix_bits(got: [f32; 9], want: [f32; 9], what: &str) {
    for (k, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "{what} cell {k}: {g} vs {w}");
    }
}

fn assert_roi_bits(got: Roi, want: Roi, what: &str) {
    assert_eq!(
        (got.x, got.y, got.width, got.height),
        (want.x, want.y, want.width, want.height),
        "{what}: {got:?} vs {want:?}"
    );
    assert_eq!(got.scale.to_bits(), want.scale.to_bits(), "{what} scale");
}

fn assert_pixels_bits(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what} lane count");
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert_eq!(g.to_bits(), w.to_bits(), "{what} lane {i}: {g} vs {w}");
    }
}

fn homography_case(
    angle: f32,
    sv: f32,
    sh: f32,
    shear: f32,
    fk: f32,
    ortho: f32,
    aspect: f32,
    width: i32,
    height: i32,
) {
    for inverted in [false, true] {
        let rust = homography(
            angle, sv, sh, shear, fk, ortho, aspect, width, height, inverted,
        );
        let c = oracle::ashift_homography(
            angle,
            sv,
            sh,
            shear,
            fk,
            ortho,
            aspect,
            width,
            height,
            i32::from(inverted),
        )
        .expect("oracle homography");
        assert_matrix_bits(
            rust,
            c,
            &format!(
                "angle={angle} sv={sv} sh={sh} shear={shear} fk={fk} ortho={ortho} aspect={aspect} {width}x{height} inverted={inverted}"
            ),
        );
    }
}

#[test]
fn homography_matches_oracle_bitwise() {
    let sizes = [(1920, 1080), (1000, 1000), (37, 23)];
    let angles = [0.0f32, 3.5, -3.5, 10.0, -10.0, 180.0, -180.0];
    for angle in angles {
        for &(w, h) in &sizes {
            homography_case(angle, 0.0, 0.0, 0.0, 28.0, 100.0, 1.0, w, h);
        }
    }
    // Singular composition: shear 1 zeroes the third step's determinant, so
    // the inverted arm falls back to identity upstream.
    for &(w, h) in &sizes {
        homography_case(0.0, 0.0, 0.0, 1.0, 28.0, 100.0, 1.0, w, h);
        let inverted = homography(0.0, 0.0, 0.0, 1.0, 28.0, 100.0, 1.0, w, h, true);
        assert_eq!(
            inverted,
            [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            "a singular homography inverts to identity"
        );
    }
    // Soft-limit corners.
    for &(w, h) in &sizes {
        homography_case(180.0, 2.0, -2.0, 0.5, 12.0, 0.0, 0.5, w, h);
        homography_case(-180.0, -2.0, 2.0, -0.5, 42.0, 50.0, 2.0, w, h);
    }
    let mut state = 0x1234_5678_9abc_def0u64;
    for _ in 0..240 {
        let angle = (next_unit(&mut state) * 2.0 - 1.0) * 180.0;
        let sv = (next_unit(&mut state) * 2.0 - 1.0) * 2.0;
        let sh = (next_unit(&mut state) * 2.0 - 1.0) * 2.0;
        let shear = (next_unit(&mut state) * 2.0 - 1.0) * 0.5;
        let fk = 12.0 + next_unit(&mut state) * 30.0;
        let ortho = next_unit(&mut state) * 100.0;
        let aspect = 0.5 + next_unit(&mut state) * 1.5;
        let pick = (next_unit(&mut state) * sizes.len() as f32) as usize % sizes.len();
        let (w, h) = sizes[pick];
        homography_case(angle, sv, sh, shear, fk, ortho, aspect, w, h);
    }
}

#[test]
fn commit_matches_oracle_cells() {
    let img = image(640, 480);
    let cases = [
        neutral(),
        AshiftParams {
            rotation: 4.0,
            lensshift_v: 0.2,
            lensshift_h: -0.3,
            shear: 0.05,
            ..neutral()
        },
        AshiftParams {
            mode: 1,
            f_length: 50.0,
            crop_factor: 1.5,
            orthocorr: 80.0,
            aspect: 0.8,
            ..neutral()
        },
        AshiftParams {
            mode: 2,
            f_length: 12.0,
            crop_factor: 2.0,
            orthocorr: 33.0,
            aspect: 1.7,
            ..neutral()
        },
    ];
    for p in &cases {
        let got = commit_of(p, &img);
        let want: AshiftData = oracle::ashift_commit(p).expect("oracle commit");
        let got_cells = [
            got.rotation,
            got.lensshift_v,
            got.lensshift_h,
            got.shear,
            got.f_length_kb,
            got.orthocorr,
            got.aspect,
            got.cl,
            got.cr,
            got.ct,
            got.cb,
        ];
        let want_cells = [
            want.rotation,
            want.lensshift_v,
            want.lensshift_h,
            want.shear,
            want.f_length_kb,
            want.orthocorr,
            want.aspect,
            want.cl,
            want.cr,
            want.ct,
            want.cb,
        ];
        for (k, (g, w)) in got_cells.iter().zip(want_cells.iter()).enumerate() {
            assert_eq!(g.to_bits(), w.to_bits(), "cell {k} ({p:?})");
        }
    }
    // Missing cells take the upstream struct defaults.
    let mut state = PipeState::from_image(&img);
    let data = AshiftModule
        .commit(&Map::new(), &img, &mut state, PipeKind::Full)
        .expect("sparse commit");
    let sparse = *data.downcast_ref::<AshiftCommit>().expect("product");
    assert_eq!(sparse.f_length_kb.to_bits(), 28.0f32.to_bits());
    assert_eq!(sparse.orthocorr.to_bits(), 0.0f32.to_bits());
    assert_eq!(sparse.aspect.to_bits(), 1.0f32.to_bits());
    for (g, w) in [sparse.cl, sparse.cr, sparse.ct, sparse.cb]
        .iter()
        .zip([0.0f32, 1.0, 0.0, 1.0].iter())
    {
        assert_eq!(g.to_bits(), w.to_bits());
    }
}

#[test]
fn image_defaults_matches_oracle_reload_defaults() {
    let cases = [
        (0.0f32, 0.0f32),
        (24.0, 1.5),
        (1_000_000.0, 1000.0),
        (1_000_000.5, 1000.5),
        (-5.0, -1.0),
    ];
    for (focal, crop) in cases {
        let mut img = image(640, 480);
        img.exif.focal_length = focal;
        img.exif.crop = crop;
        let defaults = AshiftModule.image_defaults(&img, false, PipeKind::Full);
        assert!(!defaults.enabled, "ashift stays off by default");
        let got_f = defaults
            .params
            .get("f_length")
            .and_then(|v| v.get("value"))
            .and_then(Value::as_f64)
            .expect("f_length cell") as f32;
        let got_c = defaults
            .params
            .get("crop_factor")
            .and_then(|v| v.get("value"))
            .and_then(Value::as_f64)
            .expect("crop_factor cell") as f32;
        let (want_f, want_c, enabled) =
            oracle::ashift_defaults(focal, crop, -1).expect("oracle defaults");
        assert_eq!(got_f.to_bits(), want_f.to_bits(), "f_length for {focal}");
        assert_eq!(got_c.to_bits(), want_c.to_bits(), "crop_factor for {crop}");
        assert!(!enabled);
    }
}

fn roi_cases() -> [AshiftParams; 3] {
    [
        neutral(),
        AshiftParams {
            rotation: 4.0,
            lensshift_v: 0.2,
            lensshift_h: 0.0,
            shear: 0.0,
            f_length: 28.0,
            crop_factor: 1.0,
            orthocorr: 100.0,
            aspect: 1.0,
            mode: 0,
            cl: 0.0,
            cr: 1.0,
            ct: 0.0,
            cb: 1.0,
        },
        AshiftParams {
            rotation: -7.5,
            lensshift_v: 0.0,
            lensshift_h: 0.0,
            shear: 0.05,
            f_length: 50.0,
            crop_factor: 1.5,
            orthocorr: 80.0,
            aspect: 0.9,
            mode: 1,
            cl: 0.1,
            cr: 0.9,
            ct: 0.05,
            cb: 0.95,
        },
    ]
}

#[test]
fn roi_pair_matches_oracle_bitwise() {
    let img = image(64, 48);
    let buf_in = Roi::new(0, 0, 64, 48, 1.0);
    for p in &roi_cases() {
        let data = product(p, &img);
        let commit = *data.downcast_ref::<AshiftCommit>().expect("product");
        let (want_out, enabled) = oracle::ashift_roi_map(
            p,
            oracle_roi(buf_in),
            oracle_roi(buf_in),
            true,
            oracle_roi(buf_in),
        )
        .expect("oracle roi_out");
        let want_out = our_roi(&want_out);
        let got_out = AshiftModule.roi_out(&data, buf_in);
        assert_roi_bits(got_out, want_out, "roi_out full");
        assert_roi_bits(commit.buf_out, want_out, "sealed buf_out");
        assert_eq!(!commit.bypass, enabled, "bypass mirrors enabled");

        let buf_out = want_out;
        let routs = [
            buf_out,
            Roi::new(buf_out.x, buf_out.y, buf_out.width, buf_out.height, 0.5),
            Roi::new(3, 5, 17, 11, 1.0),
            Roi::new(0, 0, 8, 6, 1.7),
        ];
        for rout in routs {
            let (want_in, _) = oracle::ashift_roi_map(
                p,
                oracle_roi(buf_in),
                oracle_roi(buf_out),
                false,
                oracle_roi(rout),
            )
            .expect("oracle roi_in");
            let got_in = AshiftModule.roi_in(&data, rout, RoiCtx::new(buf_in, buf_out));
            assert_roi_bits(got_in, our_roi(&want_in), "roi_in");
        }
    }
    // Sub-window roi_out: the whole-frame input anchor stays `buf_in`.
    let p = &roi_cases()[1];
    let data = product(p, &img);
    let sub = Roi::new(8, 6, 32, 24, 1.0);
    let (want, _) = oracle::ashift_roi_map(
        p,
        oracle_roi(buf_in),
        oracle_roi(buf_in),
        true,
        oracle_roi(sub),
    )
    .expect("oracle sub");
    assert_roi_bits(
        AshiftModule.roi_out(&data, sub),
        our_roi(&want),
        "roi_out subwindow",
    );
}

#[test]
fn insane_roi_bypasses_like_upstream_disabled_piece() {
    let img = image(64, 48);
    // A crop box narrower than four pixels triggers the upstream bypass
    // (`ashift.c:1249`); rotation alone keeps the box large.
    let p = AshiftParams {
        cl: 0.0,
        cr: 0.03,
        ..neutral()
    };
    let data = product(&p, &img);
    let commit = *data.downcast_ref::<AshiftCommit>().expect("product");
    assert!(commit.bypass, "small warped output clears the enabled bit");
    let buf_in = Roi::new(0, 0, 64, 48, 1.0);
    let (want_out, enabled) = oracle::ashift_roi_map(
        &p,
        oracle_roi(buf_in),
        oracle_roi(buf_in),
        true,
        oracle_roi(buf_in),
    )
    .expect("oracle roi_out");
    assert!(!enabled);
    assert_roi_bits(our_roi(&want_out), buf_in, "upstream echoes the input roi");
    assert_roi_bits(
        AshiftModule.roi_out(&data, buf_in),
        buf_in,
        "roi_out bypass",
    );
    let rout = Roi::new(1, 1, 5, 3, 1.0);
    assert_roi_bits(
        AshiftModule.roi_in(&data, rout, RoiCtx::new(buf_in, buf_in)),
        rout,
        "roi_in bypass",
    );
    let mut pts = [1.0f32, 2.0, 3.0, 4.0];
    let before = pts;
    assert!(AshiftModule.distort_transform(&data, &mut pts, RoiCtx::new(buf_in, buf_in)));
    assert_eq!(pts, before, "distort bypass is a no-op");

    // process: upstream's skipped piece copies the input through.
    let input = pattern(64, 48, 99);
    let mut out = vec![0.0f32; 64 * 48 * 4];
    {
        let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("input");
        let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("out");
        let mut state = PipeState::from_image(&img);
        AshiftModule
            .process(&data, &plane, &mut out_plane, buf_in, buf_in, &mut state)
            .expect("bypass process");
    }
    assert_pixels_bits(&out, &input, "bypass copy");
}

#[test]
fn distort_pair_matches_oracle_bitwise() {
    let img = image(64, 48);
    let buf_in = Roi::new(0, 0, 64, 48, 1.0);
    let base_pts = [
        0.0f32, 0.0, 63.0, 0.0, 0.0, 47.0, 63.0, 47.0, 10.5, 20.25, 31.0, 7.0, 50.25, 41.5,
    ];
    for p in &roi_cases() {
        let data = product(p, &img);
        let (want_out, _) = oracle::ashift_roi_map(
            p,
            oracle_roi(buf_in),
            oracle_roi(buf_in),
            true,
            oracle_roi(buf_in),
        )
        .expect("oracle roi_out");
        let buf_out = our_roi(&want_out);
        let ctx = RoiCtx::new(buf_in, buf_out);
        for back in [false, true] {
            let mut want = base_pts;
            let ran =
                oracle::ashift_distort(p, oracle_roi(buf_in), oracle_roi(buf_out), back, &mut want)
                    .expect("oracle distort");
            let mut got = base_pts;
            let got_ran = if back {
                AshiftModule.distort_backtransform(&data, &mut got, ctx)
            } else {
                AshiftModule.distort_transform(&data, &mut got, ctx)
            };
            assert_eq!(got_ran, ran, "ran flag");
            assert_pixels_bits(
                &got,
                &want,
                if back { "backtransform" } else { "transform" },
            );
        }
    }
    // Odd point counts refuse without touching the points.
    let mut odd = [1.0f32, 2.0, 3.0];
    assert!(!AshiftModule.distort_transform(
        &product(&roi_cases()[1], &img),
        &mut odd,
        RoiCtx::new(buf_in, buf_in)
    ));
    assert_eq!(odd, [1.0, 2.0, 3.0]);
}

fn run_process_case(p: &AshiftParams, buf_in: Roi, rin: Roi, rout: Roi, input: &[f32]) -> Vec<f32> {
    let img = image(buf_in.width as u32, buf_in.height as u32);
    let data = product(p, &img);
    let commit = *data.downcast_ref::<AshiftCommit>().expect("product");
    let want = oracle::ashift_process(
        p,
        oracle_roi(buf_in),
        oracle_roi(commit.buf_out),
        oracle_roi(rin),
        oracle_roi(rout),
        input,
    )
    .expect("oracle process");
    let mut got = vec![0.0f32; rout.width as usize * rout.height as usize * 4];
    {
        let plane = Plane::from_slice(
            input,
            rin.width as u32,
            rin.height as u32,
            rin.width as usize * 4,
        )
        .expect("input plane");
        let mut out = PlaneMut::from_slice(
            &mut got,
            rout.width as u32,
            rout.height as u32,
            rout.width as usize * 4,
        )
        .expect("output plane");
        let mut state = PipeState::from_image(&img);
        AshiftModule
            .process(&data, &plane, &mut out, rin, rout, &mut state)
            .expect("process");
    }
    assert_pixels_bits(&got, &want, "process");
    got
}

#[test]
fn process_matches_oracle_bitwise() {
    let buf_in = Roi::new(0, 0, 64, 48, 1.0);
    let cases = [
        neutral(),
        AshiftParams {
            rotation: 5.0,
            ..neutral()
        },
        AshiftParams {
            lensshift_v: 0.3,
            ..neutral()
        },
        AshiftParams {
            lensshift_v: 0.3,
            lensshift_h: -0.4,
            ..neutral()
        },
        AshiftParams {
            shear: 0.07,
            ..neutral()
        },
        AshiftParams {
            aspect: 1.3,
            mode: 1,
            orthocorr: 70.0,
            f_length: 35.0,
            crop_factor: 1.2,
            ..neutral()
        },
        AshiftParams {
            rotation: -3.0,
            lensshift_v: 0.1,
            mode: 1,
            f_length: 45.0,
            crop_factor: 1.5,
            orthocorr: 90.0,
            aspect: 0.85,
            cl: 0.08,
            cr: 0.92,
            ct: 0.04,
            cb: 0.96,
            ..neutral()
        },
    ];
    for p in &cases {
        let img = image(64, 48);
        let data = product(p, &img);
        let commit = *data.downcast_ref::<AshiftCommit>().expect("product");
        let rout = commit.buf_out;
        let input = pattern(64, 48, 7);
        run_process_case(p, buf_in, buf_in, rout, &input);
        // Sub-window: both buf anchors stay the full frame; the regions walk.
        if rout.width >= 12 && rout.height >= 12 {
            let sub = Roi::new(rout.x + 2, rout.y + 2, rout.width - 6, rout.height - 6, 1.0);
            let (want_rin, _) = oracle::ashift_roi_map(
                p,
                oracle_roi(buf_in),
                oracle_roi(rout),
                false,
                oracle_roi(sub),
            )
            .expect("oracle roi_in");
            let rin = our_roi(&want_rin);
            let input = pattern(rin.width, rin.height, 13);
            run_process_case(p, buf_in, rin, sub, &input);
        }
    }
    // Odd 37x23 frame (the arithmetic must not assume even extents).
    let img = image(37, 23);
    let p = ROICasesOdd::value();
    let data = product(&p, &img);
    let commit = *data.downcast_ref::<AshiftCommit>().expect("product");
    let buf_in = Roi::new(0, 0, 37, 23, 1.0);
    let input = pattern(37, 23, 21);
    run_process_case(&p, buf_in, buf_in, commit.buf_out, &input);
}

/// One odd-frame case outside the const table (`AshiftParams` is const-copyable).
struct ROICasesOdd;

impl ROICasesOdd {
    fn value() -> AshiftParams {
        AshiftParams {
            rotation: 2.5,
            lensshift_h: 0.15,
            shear: 0.03,
            ..neutral()
        }
    }
}

#[test]
fn process_refuses_malformed_planes() {
    let img = image(64, 48);
    let p = &roi_cases()[1];
    let data = product(p, &img);
    let buf_in = Roi::new(0, 0, 64, 48, 1.0);
    let mut input = pattern(64, 48, 3);
    let mut state = PipeState::from_image(&img);

    // Mono input refuses.
    {
        let mono = vec![0.0f32; 64 * 48];
        let plane = Plane::from_slice_channels(&mono, 64, 48, 64, 1).expect("mono");
        let mut out = vec![0.0f32; 64 * 48 * 4];
        let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("out");
        let err = AshiftModule
            .process(&data, &plane, &mut out_plane, buf_in, buf_in, &mut state)
            .expect_err("mono refused");
        assert!(matches!(
            err,
            lightamer_iop_traits::PipeError::RoiMismatch(_)
        ));
    }
    // Roi/plane mismatch refuses.
    {
        let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("plane");
        let mut out = vec![0.0f32; 16 * 16 * 4];
        let mut out_plane = PlaneMut::from_slice(&mut out, 16, 16, 16 * 4).expect("out");
        let err = AshiftModule
            .process(
                &data,
                &plane,
                &mut out_plane,
                Roi::new(0, 0, 32, 32, 1.0),
                Roi::new(0, 0, 16, 16, 1.0),
                &mut state,
            )
            .expect_err("mismatch refused");
        assert!(matches!(
            err,
            lightamer_iop_traits::PipeError::RoiMismatch(_)
        ));
    }
    // Padded stride refuses.
    {
        let stride = 64 * 4 + 4;
        let padded = vec![0.0f32; stride * 48];
        let plane = Plane::from_slice(&padded, 64, 48, stride).expect("padded");
        let mut out = vec![0.0f32; 64 * 48 * 4];
        let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("out");
        let err = AshiftModule
            .process(&data, &plane, &mut out_plane, buf_in, buf_in, &mut state)
            .expect_err("padded refused");
        assert!(matches!(
            err,
            lightamer_iop_traits::PipeError::RoiMismatch(_)
        ));
    }
    // A foreign commit product degrades to identity/Backend, never a panic.
    let foreign: CommitData = std::sync::Arc::new(7u8);
    assert_roi_bits(
        AshiftModule.roi_out(&foreign, buf_in),
        buf_in,
        "foreign echo",
    );
    {
        let plane = Plane::from_slice(&input, 64, 48, 64 * 4).expect("plane");
        let mut out = vec![0.0f32; 64 * 48 * 4];
        let mut out_plane = PlaneMut::from_slice(&mut out, 64, 48, 64 * 4).expect("out");
        let err = AshiftModule
            .process(&foreign, &plane, &mut out_plane, buf_in, buf_in, &mut state)
            .expect_err("foreign refused");
        assert!(matches!(err, lightamer_iop_traits::PipeError::Backend(_)));
    }
    let _ = (&mut input, &mut state);
}

#[test]
fn oracle_chain_entry_matches_our_pipeline_shape() {
    // The single-module verbatim chain: full-frame process over the odd-size
    // pattern. This is the entry the cli chain gate reuses.
    let p = ROICasesOdd::value();
    let f = facts(37, 23);
    let input = pattern(37, 23, 31);
    let buf_in = Roi::new(0, 0, 37, 23, 1.0);
    let commit = *product(&p, &image(37, 23))
        .downcast_ref::<AshiftCommit>()
        .expect("product");
    let (want, _) = oracle::run_ashift(
        &f,
        &p,
        &input,
        oracle_roi(buf_in),
        oracle_roi(commit.buf_out),
    )
    .expect("chain");
    let got = run_process_case(&p, buf_in, buf_in, commit.buf_out, &input);
    assert_pixels_bits(&got, &want, "chain process");
}

#[test]
fn nan_crop_box_falls_back_to_full_frame() {
    // JSON cannot carry NaN, so the arm is exercised through the resolver
    // the commit calls; the oracle takes the NaN struct cells directly.
    let cases = [
        (f32::NAN, 0.8f32, 0.2f32, 0.9f32),
        (0.1, f32::NAN, 0.2, 0.9),
        (0.1, 0.8, f32::NAN, 0.9),
        (0.1, 0.8, 0.2, f32::NAN),
        (0.1, 0.8, 0.2, 0.9),
    ];
    for (cl, cr, ct, cb) in cases {
        let got = resolve_crop_box(cl, cr, ct, cb);
        let p = AshiftParams {
            cl,
            cr,
            ct,
            cb,
            ..neutral()
        };
        let want = oracle::ashift_commit(&p).expect("oracle commit");
        let want = (want.cl, want.cr, want.ct, want.cb);
        assert_eq!(got.0.to_bits(), want.0.to_bits());
        assert_eq!(got.1.to_bits(), want.1.to_bits());
        assert_eq!(got.2.to_bits(), want.2.to_bits());
        assert_eq!(got.3.to_bits(), want.3.to_bits());
    }
}
