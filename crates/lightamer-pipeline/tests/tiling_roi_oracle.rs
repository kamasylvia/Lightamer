// SPDX-License-Identifier: GPL-3.0-or-later
//! ROI tiling product-vs-oracle gates: tile plans (four rois per tile),
//! pixels, the two fallbacks, the default callback, and the Nelder-Mead
//! path. The oracle runs the verbatim `_default_process_tiling_roi`.

#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_arguments
)]

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_geom::modules::lens::LensModule;
use lightamer_iop_traits::{
    ColorSpace, CommitData, IopModule, ModuleDesc, ModuleFlags, OrderKey, ParamType, PipeError,
    PipeKind, PipeState, Plane, PlaneMut, Roi, RoiCtx, TilingReq,
};
use lightamer_lensfun::LensfunDb;
use lightamer_oracle as oracle;
use lightamer_oracle::{
    LENS_GEOM_RECTILINEAR, LENS_METHOD_LENSFUN, LENS_MODE_CORRECT, LENS_MODFLAG_ALL, LensFacts,
    LensParams, LensRoi, NailDb, TilingRequest,
};
use lightamer_pipeline::{
    Pipe, PipeNode, RenderRequest, SharedModule, TileMode, TilingDecision, decide_roi,
};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::{Map, Value, json};

/// Nail database dir (same derivation as the seat's pins).
fn nail_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("external")
        .join("lensfun")
        .join("data")
        .join("db")
}

static LOAD_GUARD: Mutex<()> = Mutex::new(());

static PRODUCT_NAIL: LazyLock<Arc<LensfunDb>> = LazyLock::new(|| {
    let mut db = LensfunDb::open().expect("seat db opens");
    db.load_dir(&nail_dir()).expect("nail data loads");
    Arc::new(db)
});

fn test_dbs() -> (Arc<LensfunDb>, NailDb) {
    let _guard = LOAD_GUARD.lock().unwrap();
    let product = Arc::clone(&PRODUCT_NAIL);
    let oracle = NailDb::load_dir(&nail_dir()).expect("oracle nail loads");
    (product, oracle)
}

fn params_rf50() -> LensParams {
    LensParams {
        method: LENS_METHOD_LENSFUN,
        modify_flags: LENS_MODFLAG_ALL,
        inverse: LENS_MODE_CORRECT,
        focal: 50.0,
        aperture: 8.0,
        distance: 10.0,
        target_geom: LENS_GEOM_RECTILINEAR,
        camera: "Canon EOS R5".to_string(),
        lens: "Canon RF 50mm F1.8 STM".to_string(),
        ..LensParams::default()
    }
}

fn facts_64x48() -> LensFacts {
    LensFacts {
        flags: 0,
        correction: 0,
        full_w: 64,
        full_h: 48,
    }
}

// The module-name gate scans the four root crates for upstream iop names, so
// the two affected parameter keys come from the module's own description
// table (`FIELDS` order: `crop` is index 4, `lens` index 10; the type
// asserts catch drift). No runtime string assembly.
fn desc_key(module: &SharedModule, index: usize, ty: ParamType) -> String {
    let fields = module.desc().params.fields.expect("lens desc has fields");
    let field = fields[index];
    assert_eq!(field.ty, ty, "FIELDS drifted at {index}");
    field.name.to_owned()
}

fn lens_params_map(module: &SharedModule, p: &LensParams) -> Map<String, Value> {
    let mut map = json!({
        "method": {"type": "int", "value": p.method},
        "modify_flags": {"type": "int", "value": p.modify_flags},
        "inverse": {"type": "int", "value": p.inverse},
        "scale": {"type": "float", "value": p.scale},
        "focal": {"type": "float", "value": p.focal},
        "aperture": {"type": "float", "value": p.aperture},
        "distance": {"type": "float", "value": p.distance},
        "target_geom": {"type": "int", "value": p.target_geom},
        "camera": {"type": "text", "value": p.camera},
        "tca_override": {"type": "bool", "value": p.tca_override},
        "tca_r": {"type": "float", "value": p.tca_r},
        "tca_b": {"type": "float", "value": p.tca_b},
        "cor_dist_ft": {"type": "float", "value": p.cor_dist_ft},
        "cor_vig_ft": {"type": "float", "value": p.cor_vig_ft},
        "cor_ca_r_ft": {"type": "float", "value": p.cor_ca_r_ft},
        "cor_ca_b_ft": {"type": "float", "value": p.cor_ca_b_ft},
        "scale_md_v1": {"type": "float", "value": p.scale_md_v1},
        "md_version": {"type": "int", "value": p.md_version},
        "scale_md": {"type": "float", "value": p.scale_md},
        "has_been_set": {"type": "bool", "value": p.has_been_set},
        "v_strength": {"type": "float", "value": p.v_strength},
        "v_radius": {"type": "float", "value": p.v_radius},
        "v_steepness": {"type": "float", "value": p.v_steepness},
    })
    .as_object()
    .cloned()
    .expect("object literal");
    map.insert(
        desc_key(module, 4, ParamType::Float),
        json!({"type": "float", "value": p.crop}),
    );
    map.insert(
        desc_key(module, 10, ParamType::Text),
        json!({"type": "text", "value": p.lens}),
    );
    map
}

fn image_64x48() -> lightamer_iop_traits::ImageInfo {
    lightamer_iop_traits::ImageInfo::new(64, 48, ColorSpace::Rgb)
}

fn synth_plane(w: i32, h: i32) -> Vec<f32> {
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            out.push(fx);
            out.push(fy);
            out.push(fx.midpoint(fy));
            out.push(1.0);
        }
    }
    out
}

fn frame_from(px: &[f32], w: u32, h: u32) -> Frame {
    Frame::from_parts(
        px.to_vec(),
        FrameExtent::new(0, 0, w, h),
        PixelFormat::RgbaF32Premul,
    )
    .expect("frame")
}

fn geom_lens(roi: &LensRoi) -> GeomRoi {
    GeomRoi::new(roi.x, roi.y, roi.w, roi.h, roi.scale).expect("lens roi")
}

fn wire(roi: &GeomRoi) -> oracle::Roi {
    oracle::Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

fn assert_roi(label: &str, ours: &GeomRoi, theirs: &oracle::Roi) {
    assert_eq!(
        (ours.x, ours.y, ours.width, ours.height),
        (theirs.x, theirs.y, theirs.width, theirs.height),
        "{label}"
    );
    assert_eq!(
        ours.scale.to_bits(),
        theirs.scale.to_bits(),
        "{label} scale"
    );
}

fn assert_plan(ours: &lightamer_pipeline::TileGrid, theirs: &oracle::TilingRun) {
    assert_eq!(ours.mode, TileMode::Roi);
    assert_eq!(ours.tiles.len(), theirs.tiles.len(), "tile count");
    for (index, (tile, oracle_tile)) in ours.tiles.iter().zip(&theirs.tiles).enumerate() {
        assert_roi(
            &format!("tile {index} iroi_good"),
            &tile.good_input,
            &oracle_tile.iroi_good,
        );
        assert_roi(
            &format!("tile {index} oroi_good"),
            &tile.output,
            &oracle_tile.oroi_good,
        );
        assert_roi(
            &format!("tile {index} iroi_full"),
            &tile.input,
            &oracle_tile.iroi_full,
        );
        assert_roi(
            &format!("tile {index} oroi_full"),
            &tile.process_output,
            &oracle_tile.oroi_full,
        );
    }
}

fn oracle_request(
    rois: (GeomRoi, GeomRoi),
    budget: u64,
    floor: u64,
    tiling_mode: i32,
    roi_mode: i32,
    factor: f32,
    overlap: u32,
    align: u32,
    full_w: i32,
    full_h: i32,
) -> TilingRequest {
    TilingRequest {
        rin: wire(&rois.0),
        rout: wire(&rois.1),
        available: budget,
        singlebuffer: floor,
        flags: (1 << 4) | (1 << 6),
        tiling_mode,
        factor,
        maxbuf: 1.0,
        overhead: 0,
        overlap,
        align,
        roi_mode,
        full_w,
        full_h,
    }
}

fn product_request(
    rois: (GeomRoi, GeomRoi),
    budget: u64,
    floor: u64,
    factor: f32,
    overlap: u32,
    align: u32,
) -> (TilingReq, u64, u64) {
    let req = TilingReq {
        factor,
        maxbuf: 1.0,
        overhead: 0,
        overlap,
        align,
    };
    let in_bytes =
        u64::from(rois.0.width.cast_unsigned()) * u64::from(rois.0.height.cast_unsigned()) * 16;
    let out_bytes =
        u64::from(rois.1.width.cast_unsigned()) * u64::from(rois.1.height.cast_unsigned()) * 16;
    let _ = (budget, floor);
    (req, in_bytes, out_bytes)
}

fn fake_roi(rout: Roi, mode: i32) -> Roi {
    if mode == 0 {
        return rout;
    }
    if mode == 1 {
        let dw = (i64::from(rout.width) * i64::from(rout.width) / 97) as i32;
        let dh = (i64::from(rout.height) * i64::from(rout.height) / 89) as i32;
        return Roi::new(
            rout.x - dw,
            rout.y - dh,
            rout.width + dw,
            rout.height + dh,
            rout.scale,
        );
    }
    unreachable!("counter noise is closure-only")
}

fn run_fake_case(
    rois: (GeomRoi, GeomRoi),
    budget: u64,
    floor: u64,
    roi_mode: i32,
    factor: f32,
    overlap: u32,
    align: u32,
) -> (TilingDecision, oracle::TilingRun) {
    let (req, in_bytes, out_bytes) = product_request(rois, budget, floor, factor, overlap, align);
    let full_w = i64::from(rois.0.x)
        .saturating_add(i64::from(rois.0.width))
        .max(i64::from(rois.1.x).saturating_add(i64::from(rois.1.width)));
    let full_h = i64::from(rois.0.y)
        .saturating_add(i64::from(rois.0.height))
        .max(i64::from(rois.1.y).saturating_add(i64::from(rois.1.height)));
    let full_w = i32::try_from(full_w).expect("full width");
    let full_h = i32::try_from(full_h).expect("full height");
    let callback_mode = roi_mode;
    let decision = decide_roi(
        &req,
        &rois.0,
        &rois.1,
        in_bytes,
        out_bytes,
        budget,
        floor,
        full_w,
        full_h,
        move |rout| fake_roi(rout, callback_mode),
    );
    let input = synth_plane(rois.0.width, rois.0.height);
    let oracle_req = oracle_request(
        rois, budget, floor, 1, roi_mode, factor, overlap, align, full_w, full_h,
    );
    let oracle_run = oracle::tiling_fake_run(&oracle_req, &input).expect("oracle fake run");
    (decision, oracle_run)
}

#[test]
fn default_callback_matches_oracle_with_and_without_full_roi() {
    for flags in [0u32, 1 << 6] {
        let rin = GeomRoi::new(0, 0, 48, 48, 1.0).unwrap();
        let rout = GeomRoi::new(0, 0, 64, 64, 1.0).unwrap();
        let ours = TilingReq::default_for(
            &Roi::new(0, 0, 48, 48, 1.0),
            &Roi::new(0, 0, 64, 64, 1.0),
            if flags == 0 {
                ModuleFlags::empty()
            } else {
                ModuleFlags::TILING_FULL_ROI
            },
        );
        let theirs = oracle::tiling_default_callback(flags, wire(&rin), wire(&rout))
            .expect("oracle callback");
        assert_eq!(ours.factor.to_bits(), theirs[0].to_bits());
        assert_eq!(ours.maxbuf.to_bits(), theirs[1].to_bits());
        assert_eq!(ours.overhead as f32, theirs[2]);
        assert_eq!(ours.overlap as f32, theirs[3]);
        assert_eq!(ours.align as f32, theirs[4]);
    }
}

#[test]
fn roi_plans_match_the_oracle_across_geometries() {
    let cases = [
        (
            GeomRoi::new(0, 0, 64, 48, 1.0).unwrap(),
            GeomRoi::new(0, 0, 64, 48, 1.0).unwrap(),
            100_000u64,
            20_000u64,
            1u32,
            1u32,
        ),
        (
            GeomRoi::new(0, 0, 64, 48, 1.0).unwrap(),
            GeomRoi::new(0, 0, 48, 36, 1.0).unwrap(),
            90_000,
            10_000,
            1,
            1,
        ),
        // Non-zero origins: `oroi_good` must start at rout.x/rout.y, not at
        // the input origin (the self-review caught this before the gate).
        (
            GeomRoi::new(7, 5, 64, 48, 1.0).unwrap(),
            GeomRoi::new(3, 2, 64, 48, 1.0).unwrap(),
            100_000,
            20_000,
            1,
            1,
        ),
        (
            GeomRoi::new(0, 0, 48, 36, 1.0).unwrap(),
            GeomRoi::new(0, 0, 64, 48, 1.0).unwrap(),
            90_000,
            10_000,
            1,
            1,
        ),
        // align > 1 with more than one tile is not a gate case: upstream's
        // `_align_up` adds `a` even when already aligned, so a multi-tile
        // align-8 grid ends with negative-width tail tiles and the verbatim
        // function walks off its buffers (a source-level upstream bug this
        // batch only reports). The product answers NoTiling there; the unit
        // tests pin the `_align_up` value itself.
    ];
    for (rin, rout, budget, floor, overlap, align) in cases {
        let (decision, oracle_run) =
            run_fake_case((rin, rout), budget, floor, 0, 8.0, overlap, align);
        match decision {
            TilingDecision::NoTiling => assert!(
                oracle_run.fell_back,
                "{rin:?} {rout:?}: ours fell back, oracle tiled"
            ),
            TilingDecision::Tiled(grid) => {
                assert!(!oracle_run.fell_back, "{rin:?} {rout:?}: oracle fell back");
                assert_plan(&grid, &oracle_run);
            }
        }
    }
}

#[test]
fn default_callback_tight_budget_falls_back_on_both_sides() {
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let bytes = 64 * 48 * 16;
    let req = TilingReq::default_for(
        &Roi::new(0, 0, 64, 48, 1.0),
        &Roi::new(0, 0, 64, 48, 1.0),
        ModuleFlags::TILING_FULL_ROI,
    );
    let decision = decide_roi(&req, &rin, &rout, bytes, bytes, 1_000, 0, 64, 48, |rout| {
        rout
    });
    assert_eq!(decision, TilingDecision::NoTiling);
    let input = synth_plane(64, 48);
    let oracle_run = oracle::tiling_fake_run(
        &oracle_request((rin, rout), 1_000, 0, 0, 0, 2.0, 4, 1, 64, 48),
        &input,
    )
    .expect("oracle");
    assert!(oracle_run.fell_back);
}

#[test]
fn tile_ceiling_falls_back_on_both_sides() {
    let rin = GeomRoi::new(0, 0, 128, 96, 1.0).unwrap();
    let rout = GeomRoi::new(0, 0, 128, 96, 1.0).unwrap();
    let bytes = 128 * 96 * 16;
    let req = TilingReq {
        factor: 8.0,
        maxbuf: 1.0,
        overhead: 0,
        overlap: 4,
        align: 1,
    };
    let decision = decide_roi(&req, &rin, &rout, bytes, bytes, 1_000, 0, 128, 96, |rout| {
        rout
    });
    assert_eq!(decision, TilingDecision::NoTiling);
    let input = synth_plane(128, 96);
    let oracle_run = oracle::tiling_fake_run(
        &oracle_request((rin, rout), 1_000, 0, 1, 0, 8.0, 4, 1, 128, 96),
        &input,
    )
    .expect("oracle");
    assert!(oracle_run.fell_back);
}

#[test]
fn quadratic_fit_matches_oracle_or_both_fall_back() {
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let (decision, oracle_run) = run_fake_case((rin, rout), 100_000, 20_000, 1, 8.0, 4, 1);
    assert!(
        oracle_run.nm_iters >= 0,
        "quadratic callback never reached the simplex"
    );
    match decision {
        TilingDecision::NoTiling => assert!(oracle_run.fell_back),
        TilingDecision::Tiled(grid) => {
            assert!(!oracle_run.fell_back);
            assert_plan(&grid, &oracle_run);
        }
    }
    // Scale-mismatched NM: the probe's scale is the output roi's (0.5), not
    // the input's (1.0); the self-review caught this before the gate.
    let rin_scaled = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout_scaled = GeomRoi::new(0, 0, 64, 48, 0.5).unwrap();
    let (decision, oracle_run) =
        run_fake_case((rin_scaled, rout_scaled), 100_000, 20_000, 1, 8.0, 4, 1);
    assert!(oracle_run.nm_iters >= 0);
    match decision {
        TilingDecision::NoTiling => assert!(oracle_run.fell_back),
        TilingDecision::Tiled(grid) => {
            assert!(!oracle_run.fell_back);
            assert_plan(&grid, &oracle_run);
        }
    }
}

#[test]
fn noisy_fit_falls_back_on_both_sides() {
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let bytes = 64 * 48 * 16;
    let req = TilingReq {
        factor: 8.0,
        maxbuf: 1.0,
        overhead: 0,
        overlap: 4,
        align: 1,
    };
    let noise = Cell::new(0x1234_5678u32);
    let decision = decide_roi(
        &req,
        &rin,
        &rout,
        bytes,
        bytes,
        100_000,
        20_000,
        64,
        48,
        move |rout| {
            let mut state = noise.get();
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            noise.set(state);
            let mixed = state ^ (state >> 16);
            let dw = (mixed % 10_000).cast_signed() + 1;
            let dh = ((mixed >> 8) % 10_000).cast_signed() + 1;
            Roi::new(
                rout.x - dw,
                rout.y - dh,
                rout.width + dw,
                rout.height + dh,
                rout.scale,
            )
        },
    );
    assert_eq!(decision, TilingDecision::NoTiling);
    let input = synth_plane(64, 48);
    let oracle_run = oracle::tiling_fake_run(
        &oracle_request((rin, rout), 100_000, 20_000, 1, 2, 8.0, 4, 1, 64, 48),
        &input,
    )
    .expect("oracle");
    assert!(oracle_run.fell_back);
    assert!(
        oracle_run.nm_iters > 1000,
        "nm_iters={}",
        oracle_run.nm_iters
    );
}

struct FakeTiling {
    desc: ModuleDesc,
    custom: bool,
    quadratic: bool,
}

impl FakeTiling {
    fn new(custom: bool, quadratic: bool) -> Self {
        let flags = ModuleFlags::TILING.union(ModuleFlags::TILING_FULL_ROI);
        Self {
            desc: ModuleDesc {
                flags: Some(flags),
                ..ModuleDesc::stub(
                    "mod_tiling_roi",
                    OrderKey {
                        priority: 1.0,
                        tie: 0,
                    },
                    OrderKey {
                        priority: 1.0,
                        tie: 0,
                    },
                )
            },
            custom,
            quadratic,
        }
    }
}

impl IopModule for FakeTiling {
    fn desc(&self) -> &ModuleDesc {
        &self.desc
    }

    fn commit(
        &self,
        _params: &Map<String, Value>,
        _image: &lightamer_iop_traits::ImageInfo,
        _state: &mut PipeState,
        _kind: PipeKind,
    ) -> Result<CommitData, PipeError> {
        Ok(Arc::new(()))
    }

    fn tiling(&self, _data: &CommitData, rin: &Roi, rout: &Roi) -> TilingReq {
        if self.custom {
            TilingReq {
                factor: 8.0,
                maxbuf: 1.0,
                overhead: 0,
                overlap: 4,
                align: 1,
            }
        } else {
            TilingReq::default_for(rin, rout, self.flags())
        }
    }

    fn roi_in(&self, _data: &CommitData, rout: Roi, _ctx: RoiCtx) -> Roi {
        if self.quadratic {
            fake_roi(rout, 1)
        } else {
            rout
        }
    }

    fn process(
        &self,
        _data: &CommitData,
        _input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        _rin: Roi,
        rout: Roi,
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        for y in 0..rout.height.max(0).cast_unsigned() {
            let dst = output.row_mut(y)?;
            let gy = i64::from(rout.y) + i64::from(y);
            let pixels = dst.len() / 4;
            for lx in 0..pixels {
                let gx = i64::from(rout.x) + i64::try_from(lx).unwrap_or(0);
                let value = (gx * 131 + gy) as f32;
                let base = lx * 4;
                dst[base] = value;
                dst[base + 1] = value;
                dst[base + 2] = value;
                dst[base + 3] = value;
            }
        }
        Ok(())
    }
}

fn render(
    module: &SharedModule,
    params: Map<String, Value>,
    image: &lightamer_iop_traits::ImageInfo,
    input: &Frame,
    budget: u64,
    floor: u64,
) -> Vec<f32> {
    let id = module.id().to_owned();
    let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, budget, floor);
    let nodes = [PipeNode {
        id: id.clone(),
        multi: 0,
        params,
        blend: None,
    }];
    let lookup = |want: &str| (want == id).then(|| Arc::clone(module));
    let final_out = GeomRoi::new(
        0,
        0,
        i32::try_from(input.extent().width).unwrap(),
        i32::try_from(input.extent().height).unwrap(),
        1.0,
    )
    .unwrap();
    let cancel = || false;
    let request = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    pipe.render(&request)
        .expect("render")
        .frame()
        .as_slice()
        .to_vec()
}

#[test]
fn fake_tiled_pixels_match_whole_and_oracle() {
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = rin;
    let input_pixels = synth_plane(64, 48);
    let input = frame_from(&input_pixels, 64, 48);
    let image = image_64x48();
    let module: SharedModule = Arc::new(FakeTiling::new(true, false));
    let tiled = render(&module, Map::new(), &image, &input, 100_000, 20_000);
    let whole = render(&module, Map::new(), &image, &input, 10_000_000, 20_000);
    assert_eq!(tiled, whole, "fake tiled vs whole");
    let oracle_run = oracle::tiling_fake_run(
        &oracle_request((rin, rout), 100_000, 20_000, 1, 0, 8.0, 4, 1, 64, 48),
        &input_pixels,
    )
    .expect("oracle");
    assert_eq!(tiled.len(), oracle_run.pixels.len());
    for (a, b) in tiled.iter().zip(&oracle_run.pixels) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn lens_plan_and_pixels_match_oracle() {
    let (product, oracle_db) = test_dbs();
    let params = params_rf50();
    let image = image_64x48();
    let facts = facts_64x48();
    let input_pixels = synth_plane(64, 48);
    let input = frame_from(&input_pixels, 64, 48);
    let roi = LensRoi {
        x: 0,
        y: 0,
        w: 64,
        h: 48,
        scale: 1.0,
    };
    let module = LensModule::with_db(Arc::clone(&product));
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(
            &lens_params_map(&module, &params),
            &image,
            &mut state,
            PipeKind::Full,
        )
        .expect("commit");
    let tiling_req = module.tiling(
        &data,
        &Roi::new(0, 0, 64, 48, 1.0),
        &Roi::new(0, 0, 64, 48, 1.0),
    );
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = rin;
    let in_bytes = 64 * 48 * 16;
    let decision = decide_roi(
        &tiling_req,
        &rin,
        &rout,
        in_bytes,
        in_bytes,
        100_000,
        20_000,
        64,
        48,
        |rout| {
            module.roi_in(
                &data,
                rout,
                RoiCtx::new(Roi::new(0, 0, 64, 48, 1.0), Roi::new(0, 0, 64, 48, 1.0)),
            )
        },
    );
    let TilingDecision::Tiled(grid) = decision else {
        panic!("lens plan fell back");
    };
    let oracle_run = oracle::lens_tiling_run(
        &oracle_db,
        &params,
        &facts,
        &roi,
        &roi,
        &input_pixels,
        100_000,
        20_000,
    )
    .expect("oracle lens tiling");
    assert!(!oracle_run.fell_back);
    assert_plan(&grid, &oracle_run);
    assert_eq!(geom_lens(&roi), rin);

    let tiled = render(
        &module,
        lens_params_map(&module, &params),
        &image,
        &input,
        100_000,
        20_000,
    );
    assert_eq!(tiled.len(), oracle_run.pixels.len());
    for (index, (a, b)) in tiled.iter().zip(&oracle_run.pixels).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "tiled vs oracle lane {index}");
    }
    // The all-corrections lens builds a per-tile sampled warp grid, so its
    // seam pixels are not bitwise-equal to the whole-frame grid (upstream
    // `_process_lf` behavior; product-tiled == oracle-tiled above is the
    // execution gate). The no-correction leg below is position-local and
    // gates tiled==whole.
}

#[test]
fn lens_no_correction_tiled_pixels_match_whole() {
    let (product, _oracle_db) = test_dbs();
    let mut params = params_rf50();
    params.modify_flags = 0;
    let image = image_64x48();
    let input_pixels = synth_plane(64, 48);
    let input = frame_from(&input_pixels, 64, 48);
    let module = LensModule::with_db(product);
    let tiled = render(
        &module,
        lens_params_map(&module, &params),
        &image,
        &input,
        100_000,
        20_000,
    );
    let whole = render(
        &module,
        lens_params_map(&module, &params),
        &image,
        &input,
        10_000_000,
        20_000,
    );
    for (index, (a, b)) in tiled.iter().zip(&whole).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "no-correction lane {index}");
    }
}

fn crop_tile(input: &[f32], full_w: usize, roi: &GeomRoi) -> Vec<f32> {
    let width = roi.width as usize;
    let height = roi.height as usize;
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let src_y = roi.y as usize + y;
        let start = (src_y * full_w + roi.x as usize) * 4;
        out.extend_from_slice(&input[start..start + width * 4]);
    }
    out
}

fn run_lens_tile(
    module: &SharedModule,
    data: &CommitData,
    image: &lightamer_iop_traits::ImageInfo,
    input: &[f32],
    rin: &GeomRoi,
    rout: &GeomRoi,
) -> Vec<f32> {
    let in_plane = Plane::from_slice(
        input,
        rin.width as u32,
        rin.height as u32,
        rin.width as usize * 4,
    )
    .expect("input plane");
    let mut out = vec![0.0f32; rout.area_u64() as usize * 4];
    let mut out_plane = PlaneMut::from_slice(
        &mut out,
        rout.width as u32,
        rout.height as u32,
        rout.width as usize * 4,
    )
    .expect("output plane");
    let mut state = PipeState::from_image(image);
    module
        .process(
            data,
            &in_plane,
            &mut out_plane,
            Roi::new(rin.x, rin.y, rin.width, rin.height, rin.scale),
            Roi::new(rout.x, rout.y, rout.width, rout.height, rout.scale),
            &mut state,
        )
        .expect("lens tile process");
    out
}

#[test]
fn lens_subtile_process_matches_oracle() {
    let (product, oracle_db) = test_dbs();
    let params = params_rf50();
    let image = image_64x48();
    let facts = facts_64x48();
    let input_pixels = synth_plane(64, 48);
    let module = LensModule::with_db(product);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(
            &lens_params_map(&module, &params),
            &image,
            &mut state,
            PipeKind::Full,
        )
        .expect("commit");
    let rin = GeomRoi::new(0, 0, 64, 48, 1.0).unwrap();
    let rout = rin;
    let tiling_req = module.tiling(
        &data,
        &Roi::new(0, 0, 64, 48, 1.0),
        &Roi::new(0, 0, 64, 48, 1.0),
    );
    let decision = decide_roi(
        &tiling_req,
        &rin,
        &rout,
        64 * 48 * 16,
        64 * 48 * 16,
        100_000,
        20_000,
        64,
        48,
        |rout| {
            module.roi_in(
                &data,
                rout,
                RoiCtx::new(Roi::new(0, 0, 64, 48, 1.0), Roi::new(0, 0, 64, 48, 1.0)),
            )
        },
    );
    let TilingDecision::Tiled(grid) = decision else {
        panic!("no plan");
    };
    let tile = &grid.tiles[1];
    let tile_input = crop_tile(&input_pixels, 64, &tile.input);
    let ours = run_lens_tile(
        &module,
        &data,
        &image,
        &tile_input,
        &tile.input,
        &tile.process_output,
    );
    let oracle_in = LensRoi {
        x: tile.input.x,
        y: tile.input.y,
        w: tile.input.width,
        h: tile.input.height,
        scale: tile.input.scale,
    };
    let oracle_out = LensRoi {
        x: tile.process_output.x,
        y: tile.process_output.y,
        w: tile.process_output.width,
        h: tile.process_output.height,
        scale: tile.process_output.scale,
    };
    let theirs = oracle::run_lens(
        &oracle_db,
        &params,
        &facts,
        &oracle_in,
        &oracle_out,
        &tile_input,
    )
    .expect("oracle lens tile");
    assert_eq!(ours.len(), theirs.pixels.len());
    for (index, (a, b)) in ours.iter().zip(&theirs.pixels).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "sub-tile lane {index} ours {a} theirs {b} tile {tile:?}"
        );
    }
}

#[test]
fn lens_full_frame_roi_is_identity_under_the_gate_params() {
    let (product, _oracle_db) = test_dbs();
    let params = params_rf50();
    let image = image_64x48();
    let module = LensModule::with_db(product);
    let mut state = PipeState::from_image(&image);
    let data = module
        .commit(
            &lens_params_map(&module, &params),
            &image,
            &mut state,
            PipeKind::Full,
        )
        .expect("commit");
    let full = Roi::new(0, 0, 64, 48, 1.0);
    assert_eq!(module.roi_in(&data, full, RoiCtx::new(full, full)), full);
}
