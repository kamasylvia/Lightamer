// SPDX-License-Identifier: GPL-3.0-or-later
//! Exposure through the pipe's streaming entry: with deflicker engaged
//! (whole-input statistics prepared once, then band-by-band process) and
//! in manual mode, streaming matches the whole-frame render bitwise.
//!
//! Lives here because the pipe plus the display crate meet only above L2:
//! testkit sits at L5 and may depend on both. A local mono-to-RGBA fake
//! stands in for the RAW head (it publishes the sensor levels from the
//! capture facts), so the test couples to no other module's pixels.

#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
// Test-side narrowing only (small exact extents).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]

use std::sync::Arc;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CfaColor, CfaPattern, ColorSpace, CommitData, ExifFacts, ImageInfo, IopModule, ModuleDesc,
    ModuleFlags, OrderKey, OrderKeys, ParamsDesc, PipeError, PipeKind as TraitsKind, PipeState,
    PixelFormat as WireFormat, Plane, PlaneMut, RawFacts, Roi, SensorLevels, SharedModule,
};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest, StreamPiece};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use serde_json::{Map, Value, json};

const EDGE: u32 = 256;
const BUDGET: u64 = 8 * 1024 * 1024;
const FLOOR: u64 = 1024 * 1024;

static EXPAND_DESC: ModuleDesc = ModuleDesc {
    id: "mod_expand",
    display_key: None,
    group: None,
    order: OrderKeys {
        raw: OrderKey {
            priority: 1.0,
            tie: 0,
        },
        jpg: OrderKey {
            priority: 1.0,
            tie: 0,
        },
    },
    params: ParamsDesc { fields: None },
    flags: Some(ModuleFlags::TILING),
    colorspaces: None,
    panel: None,
    history: None,
};

/// Mono-to-RGBA expander standing in for the RAW head: replicates the
/// lane, pins alpha, and publishes the sensor levels from the facts.
struct ExpandModule;

impl IopModule for ExpandModule {
    fn desc(&self) -> &ModuleDesc {
        &EXPAND_DESC
    }

    fn commit(
        &self,
        _params: &Map<String, Value>,
        image: &ImageInfo,
        state: &mut PipeState,
        _kind: TraitsKind,
    ) -> Result<CommitData, PipeError> {
        if let Some(raw) = image.raw {
            let blacks: Vec<u16> = raw
                .black
                .iter()
                .map(|&b| u16::try_from(b).expect("test black fits"))
                .collect();
            let white = u16::try_from(raw.white).expect("test white fits");
            let max_black = blacks.iter().copied().max().expect("four blacks");
            let white = if white <= max_black { u16::MAX } else { white };
            let sum: u32 = blacks.iter().map(|&b| u32::from(b)).sum();
            state.sensor_levels = Some(SensorLevels {
                black: ((sum + 2) / 4) as u16,
                white,
            });
        }
        Ok(Arc::new(()))
    }

    fn output_format(&self, input: WireFormat) -> WireFormat {
        match input {
            WireFormat::MonoF32 => WireFormat::RgbaF32Premul,
            other => other,
        }
    }

    fn process(
        &self,
        data: &CommitData,
        input: &Plane<'_>,
        output: &mut PlaneMut<'_>,
        rin: Roi,
        rout: Roi,
        _state: &mut PipeState,
    ) -> Result<(), PipeError> {
        if data.downcast_ref::<()>().is_none() {
            return Err(PipeError::Backend(
                "expand opened a foreign commit".to_owned(),
            ));
        }
        if input.channels() != 1 || output.channels() != 4 {
            return Err(PipeError::UnsupportedFormat(format!(
                "expand needs 1 in and 4 out, got {} and {}",
                input.channels(),
                output.channels()
            )));
        }
        if rin.width != rout.width || rin.height != rout.height {
            return Err(PipeError::RoiMismatch(
                "expand needs equal shapes".to_owned(),
            ));
        }
        let rows = usize::try_from(rout.height.max(0)).expect("test height fits");
        let width = usize::try_from(rout.width.max(0)).expect("test width fits");
        let (in_stride, out_stride) = (input.stride(), output.stride());
        let src = input.as_slice();
        let dst = output.as_mut_slice();
        if rows * in_stride > src.len() || rows * out_stride > dst.len() {
            return Err(PipeError::RoiMismatch(
                "expand tile overruns its planes".to_owned(),
            ));
        }
        for row in 0..rows {
            let line = &src[row * in_stride..row * in_stride + width];
            let out_line = &mut dst[row * out_stride..row * out_stride + width * 4];
            for (pixel, &sample) in out_line.as_chunks_mut::<4>().0.iter_mut().zip(line.iter()) {
                pixel[0] = sample;
                pixel[1] = sample;
                pixel[2] = sample;
                pixel[3] = 1.0;
            }
        }
        Ok(())
    }
}

fn lookup(id: &str) -> Option<SharedModule> {
    if id == "mod_expand" {
        return Some(Arc::new(ExpandModule));
    }
    lightamer_iop_display::lookup_implemented(id)
}

fn synth_image(edge: u32) -> ImageInfo {
    ImageInfo::new(edge, edge, ColorSpace::Raw)
        .with_format(WireFormat::MonoF32)
        .with_raw(RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
            crop_x: 0,
            crop_y: 0,
            p_width: i32::try_from(edge).expect("edge fits"),
            p_height: i32::try_from(edge).expect("edge fits"),
            uncropped_width: i32::try_from(edge).expect("edge fits"),
            uncropped_height: i32::try_from(edge).expect("edge fits"),
            linear_response_limit: 1.0,
            iso: 100.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        })
        .with_exif(ExifFacts {
            exposure_bias: 1.0 / 3.0,
            ..ExifFacts::empty()
        })
}

fn synth_frame(edge: u32) -> Frame {
    let mut frame = Frame::alloc(FrameExtent::new(0, 0, edge, edge), PixelFormat::MonoF32)
        .expect("frame allocates");
    let pitch = usize::try_from(edge).expect("edge fits");
    let pixels = frame.as_mut_slice();
    for (i, slot) in pixels.iter_mut().enumerate() {
        *slot = (i % 16384) as f32;
    }
    pixels[0] = 0.0;
    pixels[pitch * 7 + 5] = 15360.0;
    frame
}

fn exposure_params(cells: &Value) -> Map<String, Value> {
    cells.as_object().cloned().expect("object literal")
}

fn run_case(name: &str, params: Map<String, Value>) {
    let image = synth_image(EDGE);
    let input = synth_frame(EDGE);
    let nodes = vec![
        PipeNode {
            id: "mod_expand".to_owned(),
            multi: 0,
            params: Map::new(),
            blend: None,
        },
        PipeNode {
            id: "exposure".to_owned(),
            multi: 0,
            params,
            blend: None,
        },
    ];
    let edge_i32 = i32::try_from(EDGE).expect("edge fits");
    let frame = GeomRoi::new(0, 0, edge_i32, edge_i32, 1.0).expect("frame roi");
    let cancel = || false;
    let req = RenderRequest {
        nodes: &nodes,
        lookup: &lookup,
        image: &image,
        input: &input,
        input_id: 7,
        process: 1,
        final_out: frame,
        cancel: &cancel,
    };
    let mut whole_pipe = Pipe::new(TraitsKind::Full).expect("pipe builds");
    let want = whole_pipe.render(&req).expect("whole-frame renders");
    let want = want.frame().as_slice().to_vec();
    let edge = usize::try_from(EDGE).expect("edge fits");
    let mut streamed = vec![0.0f32; edge * edge * 4];
    let mut pieces = 0u32;
    let mut stream_pipe = Pipe::with_budget_and_floor(TraitsKind::Full, BUDGET, FLOOR);
    stream_pipe
        .render_stream(&req, |piece: StreamPiece| {
            let src = piece.plane.frame.as_slice();
            let pw = usize::try_from(piece.extent.width).expect("piece width");
            let ph = usize::try_from(piece.extent.height).expect("piece height");
            let ox = usize::try_from(piece.extent.x).expect("piece x");
            let oy = usize::try_from(piece.extent.y).expect("piece y");
            for r in 0..ph {
                let from = &src[r * pw * 4..(r + 1) * pw * 4];
                let base = ((oy + r) * edge + ox) * 4;
                streamed[base..base + pw * 4].copy_from_slice(from);
            }
            pieces += 1;
            Ok(())
        })
        .expect("exposure streams");
    eprintln!("{name}: streamed in {pieces} pieces");
    assert!(pieces > 1, "{name}: stream cut more than one piece");
    assert_eq!(streamed, want, "{name}: stream matches whole frame bitwise");
}

#[test]
fn deflicker_streams_bitwise() {
    run_case(
        "deflicker",
        exposure_params(&json!({
            "mode": {"type": "enum", "value": "automatic"},
            "deflicker_percentile": {"type": "float", "value": 50.0},
            "deflicker_target_level": {"type": "float", "value": -4.0},
        })),
    );
}

#[test]
fn manual_streams_bitwise() {
    run_case(
        "manual",
        exposure_params(&json!({
            "mode": {"type": "enum", "value": "manual"},
            "black": {"type": "float", "value": -0.5},
            "exposure": {"type": "float", "value": 1.0},
            "compensate_exposure_bias": {"type": "bool", "value": true},
        })),
    );
}
