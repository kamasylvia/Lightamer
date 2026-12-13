// SPDX-License-Identifier: GPL-3.0-or-later
//! `develop-probe`: the six-module export chain (rawprepare -> temperature
//! -> highlights -> demosaic -> colorin -> RGB/Lab -> colorout, optionally
//! `gamma`, optionally `lens` between demosaic and colorin), rendered from
//! a real RAW and written as a 16-bit RGB PNG.
//!
//! Developer tool for the oracle tolerance gate: the same decode the pipe
//! gets, the same quantization upstream's imageio uses
//! (`src/imageio/imageio.c:1446`), and a deterministic file (no timestamp,
//! no metadata), so two runs compare byte for byte.

use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

use lightamer_decode::decode_file;
use lightamer_iop_traits::{ImageInfo, PipeKind, RenderNotice};
use lightamer_pipeline::{Pipe, PipeNode, RenderRequest};
use lightamer_raster::Frame;
use serde_json::{Map, Value, json};

use crate::util::{self, Error};

/// `map_err` hands the encoder error by value; it is only formatted.
#[expect(clippy::needless_pass_by_value)]
fn png_error(err: png::EncodingError) -> Error {
    Error(format!("develop-probe: png: {err}"))
}

/// One `develop-probe` request.
pub struct ProbeRequest {
    /// RAW input file.
    pub input: PathBuf,
    /// Destination 16-bit RGB PNG.
    pub out: PathBuf,
    /// Append the `gamma` stage after `colorout`.
    pub with_gamma: bool,
    /// Insert the `lens` stage between `demosaic` and `colorin`
    /// (unset leg: Lensfun auto-resolve from the decoded EXIF).
    pub with_lens: bool,
    /// Insert the `flip` stage after `lens` with these orientation bits
    /// (`None` omits the node, matching a baseline whose flip history is
    /// empty on an orientation-1 capture).
    pub flip: Option<u32>,
    /// Insert the `crop` stage after `flip` with this box (`None` omits
    /// the node, matching a baseline whose crop history is empty).
    pub crop: Option<crate::xmp::CropParams>,
    /// Insert the `ashift` stage after `lens` with these manual cells
    /// (`None` omits the node; the module is disabled by default).
    pub ashift: Option<crate::xmp::AshiftParams>,
    /// Insert the `rgbcurve` stage after `colorin` with these typed params
    /// (`None` omits the node; the module is disabled by default).
    pub rgbcurve: Option<crate::xmp::RgbCurveParams>,
    /// Insert the `rgblevels` stage after `rgbcurve` (or right after
    /// `colorin` without one) with these typed params (`None` omits the
    /// node; the module is disabled by default).
    pub rgblevels: Option<crate::xmp::RgbLevelsParams>,
    /// Insert the `exposure` stage after `flip` with this EV (`None` omits
    /// the node, matching a baseline whose exposure history is empty).
    pub exposure: Option<f32>,
    /// Insert the `tonecurve` stage after `rgblevels` (or right after
    /// `rgbcurve`/`colorin` without them) with these typed params (`None`
    /// omits the node; the module is disabled by default).
    pub tonecurve: Option<crate::xmp::ToneCurveParams>,
    /// Blends to hang on chain nodes: `(module id, opacity percent, mode)`.
    /// Unknown modules and modules without blending are render errors.
    pub blends: Vec<(String, f64, lightamer_blend::BlendMode)>,
    /// Mask (drawn and/or parametric) attached to the single `--blend` module
    /// (`None` = uniform blending or no blending at all).
    pub mask: Option<lightamer_blend::MaskSpec>,
}

/// What one probe printed, for callers that want the numbers back.
#[derive(Debug, Clone)]
pub struct ProbeReport {
    /// Output width.
    pub width: u32,
    /// Output height.
    pub height: u32,
    /// Total wall time in milliseconds.
    pub total_ms: f64,
    /// Per-node `(id, process_calls, millis)` in chain order.
    pub nodes: Vec<(String, u32, f64)>,
    /// Per-node `(id, notices)` in chain order (empty when every node
    /// rendered without substitutions).
    pub notices: Vec<(String, Vec<RenderNotice>)>,
}

pub(crate) fn lookup(id: &str) -> Option<lightamer_iop_traits::SharedModule> {
    lightamer_iop_raw::lookup_implemented(id)
        .or_else(|| lightamer_iop_color::lookup_implemented(id))
        .or_else(|| lightamer_iop_geom::lookup_implemented(id))
        .or_else(|| lightamer_iop_display::lookup_implemented(id))
}

/// Upstream's `dt_iop_temperature` defaults for a RAW: the module's own
/// per-image defaults hook, first (and only) instance. Non-RAW captures
/// read empty params.
pub(crate) fn temperature_params(image: &ImageInfo) -> Map<String, Value> {
    let module = lightamer_iop_color::modules::temperature::create();
    lightamer_iop_traits::IopModule::image_defaults(module.as_ref(), image, true, PipeKind::Export)
        .params
}

/// Zero-crop `rawprepare` params: the decoder hands the pipe a mosaic
/// already cropped to the active area, so the loader crop (which
/// `resolve_crop` would otherwise reread from `crop_x`/`crop_y`) is
/// already applied. Without this the plan asks for margin pixels outside
/// the mosaic on every cropped capture (all RAFs). Levels still resolve
/// from sensor facts; uncropped captures read the same zeros by default.
pub(crate) fn rawprepare_params() -> Map<String, Value> {
    Map::from_iter(
        ["left", "top", "right", "bottom"]
            .map(|side| (side.to_owned(), json!({"type": "int", "value": 0}))),
    )
}

/// Export pipe sized for the frame: the 16%-of-RAM quota fits 61 MP but
/// not 100 MP whole-frame nodes (demosaic in+out+scratch, lens in+out+tmp),
/// so the budget grows to four RGBA f32 planes when the quota falls short.
/// Growing geometry (`ashift`) can make the output bigger than the input,
/// so the budget takes the larger of the two frames. A cap, not an
/// allocation; the gate's memory precheck still guards the run.
pub(crate) fn export_pipe(
    width: u32,
    height: u32,
    out_width: u32,
    out_height: u32,
) -> Result<Pipe, Error> {
    let total = lightamer_pipeline::kinds::system_physical_memory()
        .map_err(|err| Error(format!("develop-probe: cannot read memory: {err}")))?;
    let quota = lightamer_pipeline::kinds::quota_for(PipeKind::Export, total).memory_budget;
    let frame = |w: u32, h: u32| u64::from(w).saturating_mul(u64::from(h)).saturating_mul(16);
    let frame = frame(width, height).max(frame(out_width, out_height));
    let budget = quota.max(frame.saturating_mul(4));
    let floor = lightamer_pipeline::kinds::singlebuffer_floor(PipeKind::Export, total);
    Ok(Pipe::with_budget_and_floor(PipeKind::Export, budget, floor))
}

fn node(id: &str, params: Map<String, Value>) -> PipeNode {
    PipeNode {
        id: id.to_owned(),
        multi: 0,
        params,
        blend: None,
    }
}

/// The forced export chain: rawprepare, temperature, highlights, demosaic,
/// ([lens,] [ashift,] [flip,] [crop,] in that order,) colorin, [rgbcurve,]
/// [rgblevels,] [tonecurve,] colorout (+ gamma). Defaults carry upstream's
/// chain defaults (highlights demosaic RCD, colorin enhanced matrix / linear
/// Rec2020, colorout sRGB); temperature gets the as-shot coefficients. One
/// chain, one render: the shrinking legs ride `render()` like every other
/// node (upstream runs no round-trip check either).
// The parameter bundle grows per optional stage (one more per curve module);
// a struct would touch all seven end-to-end gates' call sites, so the
// bundle stays positional (the B11-2 `too_many_arguments` precedent).
#[expect(clippy::too_many_arguments)]
pub(crate) fn chain(
    image: &ImageInfo,
    with_lens: bool,
    with_gamma: bool,
    flip: Option<u32>,
    crop: Option<crate::xmp::CropParams>,
    ashift: Option<crate::xmp::AshiftParams>,
    rgbcurve: Option<&crate::xmp::RgbCurveParams>,
    rgblevels: Option<&crate::xmp::RgbLevelsParams>,
    tonecurve: Option<&crate::xmp::ToneCurveParams>,
    exposure: Option<f32>,
) -> Vec<PipeNode> {
    let mut nodes = vec![
        node("rawprepare", rawprepare_params()),
        node("temperature", temperature_params(image)),
        node("highlights", Map::new()),
        node("demosaic", Map::new()),
    ];
    if with_lens {
        nodes.push(node("lens", lens_params()));
    }
    if let Some(params) = ashift {
        nodes.push(node("ashift", ashift_params(&params)));
    }
    if let Some(orientation) = flip {
        nodes.push(node("flip", flip_params(orientation)));
    }
    if let Some(ev) = exposure {
        nodes.push(node("exposure", exposure_params(ev)));
    }
    if let Some(box_params) = crop {
        nodes.push(node("crop", crop_params(box_params)));
    }
    nodes.push(node("colorin", Map::new()));
    if let Some(params) = rgbcurve {
        nodes.push(node("rgbcurve", rgbcurve_params(params)));
    }
    if let Some(params) = rgblevels {
        nodes.push(node("rgblevels", rgblevels_params(params)));
    }
    if let Some(params) = tonecurve {
        nodes.push(node("tonecurve", tonecurve_params(params)));
    }
    nodes.push(node("colorout", Map::new()));
    if with_gamma {
        nodes.push(node("gamma", Map::new()));
    }
    nodes
}

/// `ashift` params: the thirteen manual cells (the commit defaults any
/// missing key, and `cropmode` never enters the param table).
#[must_use]
pub fn ashift_params(params: &crate::xmp::AshiftParams) -> Map<String, Value> {
    let mut map = Map::new();
    for (name, value) in [
        ("rotation", params.rotation),
        ("lensshift_v", params.lensshift_v),
        ("lensshift_h", params.lensshift_h),
        ("shear", params.shear),
        ("f_length", params.f_length),
        ("crop_factor", params.crop_factor),
        ("orthocorr", params.orthocorr),
        ("aspect", params.aspect),
        ("cl", params.cl),
        ("cr", params.cr),
        ("ct", params.ct),
        ("cb", params.cb),
    ] {
        map.insert(name.to_owned(), json!({"type": "float", "value": value}));
    }
    map.insert(
        "mode".to_owned(),
        json!({"type": "int", "value": params.mode}),
    );
    map
}

/// `exposure` params: manual cells at this EV (the commit defaults any
/// missing key; the deflicker cells ride the manual defaults).
#[must_use]
pub fn exposure_params(ev: f32) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        "mode".to_owned(),
        json!({"type": "enum", "value": "manual"}),
    );
    map.insert("black".to_owned(), json!({"type": "float", "value": 0.0}));
    map.insert("exposure".to_owned(), json!({"type": "float", "value": ev}));
    map.insert(
        "deflicker_percentile".to_owned(),
        json!({"type": "float", "value": 50.0}),
    );
    map.insert(
        "deflicker_target_level".to_owned(),
        json!({"type": "float", "value": -4.0}),
    );
    map.insert(
        "compensate_exposure_bias".to_owned(),
        json!({"type": "bool", "value": false}),
    );
    map.insert(
        "compensate_hilite_pres".to_owned(),
        json!({"type": "bool", "value": true}),
    );
    map
}

/// Hangs blends on the named chain nodes: each triple is a module id, an
/// opacity in percent and a mode. A repeat names the last opacity and mode
/// (last-wins). Unknown modules and modules without blending are render
/// errors, so a typo fails loudly instead of rendering unblended.
pub(crate) fn apply_blends(
    nodes: &mut [PipeNode],
    blends: &[(String, f64, lightamer_blend::BlendMode)],
) -> Result<(), Error> {
    use lightamer_iop_traits::ModuleFlags;
    for (id, opacity, mode) in blends {
        let Some(module) = lookup(id) else {
            return Err(Error(format!(
                "develop-probe: --blend module '{id}' is unknown"
            )));
        };
        if !module.flags().contains(ModuleFlags::BLEND) {
            return Err(Error(format!(
                "develop-probe: --blend module '{id}' declares no blending"
            )));
        }
        let Some(node) = nodes.iter_mut().find(|node| &node.id == id) else {
            return Err(Error(format!(
                "develop-probe: --blend module '{id}' is not on the chain"
            )));
        };
        node.blend = Some(
            lightamer_blend::BlendSettings::with_mode(*opacity, *mode)
                .map_err(|err| Error(format!("develop-probe: --blend '{id}': {err}")))?,
        );
    }
    Ok(())
}

/// Hangs one drawn mask on the single blended chain node. The mask belongs
/// to the `--blend` module, so zero or several blends are a usage error: the
/// caller cannot express which module owns the mask.
pub(crate) fn apply_mask(
    nodes: &mut [PipeNode],
    mask: Option<&lightamer_blend::MaskSpec>,
    blends: &[(String, f64, lightamer_blend::BlendMode)],
) -> Result<(), Error> {
    let Some(spec) = mask else {
        return Ok(());
    };
    if blends.len() != 1 {
        return Err(Error(
            "develop-probe: --mask-* needs exactly one --blend MOD:OPACITY[:MODE]".to_owned(),
        ));
    }
    let Some((id, ..)) = blends.first() else {
        return Err(Error(
            "develop-probe: --mask-* needs exactly one --blend MOD:OPACITY[:MODE]".to_owned(),
        ));
    };
    let Some(node) = nodes.iter_mut().find(|node| &node.id == id) else {
        return Err(Error(format!(
            "develop-probe: --mask module '{id}' is not on the chain"
        )));
    };
    let Some(blend) = node.blend.as_mut() else {
        return Err(Error(format!(
            "develop-probe: --mask module '{id}' carries no blend"
        )));
    };
    blend.mask = Some(spec.clone());
    Ok(())
}

/// `rgbcurve` params: three node lists (only the first `num` pairs), the
/// three spline codes, the linked/independent switch, the middle-grey
/// switch, and the preservation code (the commit validates and clamps).
#[must_use]
pub fn rgbcurve_params(params: &crate::xmp::RgbCurveParams) -> Map<String, Value> {
    fn floats(nodes: &[[f32; 2]; 20], num: i32) -> Value {
        let end = usize::try_from(num.max(0)).unwrap_or(0).min(20);
        let flat: Vec<Value> = nodes
            .iter()
            .take(end)
            .flat_map(|pair| [Value::from(pair[0]), Value::from(pair[1])])
            .collect();
        json!({"type": "floats", "value": flat})
    }
    let mut map = Map::new();
    for (name, nodes, num) in [
        ("curve_nodes_r", &params.nodes[0], params.num[0]),
        ("curve_nodes_g", &params.nodes[1], params.num[1]),
        ("curve_nodes_b", &params.nodes[2], params.num[2]),
    ] {
        map.insert(name.to_owned(), floats(nodes, num));
    }
    for (name, value) in [
        ("curve_type_r", params.types[0]),
        ("curve_type_g", params.types[1]),
        ("curve_type_b", params.types[2]),
        ("curve_autoscale", params.autoscale),
        ("preserve_colors", params.preserve),
    ] {
        map.insert(name.to_owned(), json!({"type": "int", "value": value}));
    }
    map.insert(
        "compensate_middle_grey".to_owned(),
        json!({"type": "bool", "value": params.compensate != 0}),
    );
    map
}

/// `rgblevels` params: three flat `[black, grey, white]` triplets, the
/// linked/independent switch, and the preservation code (the commit
/// validates; degenerate triplets are refused at the parse layer).
#[must_use]
pub fn rgblevels_params(params: &crate::xmp::RgbLevelsParams) -> Map<String, Value> {
    fn triple(triplet: &[f32; 3]) -> Value {
        json!({"type": "floats", "value": [triplet[0], triplet[1], triplet[2]]})
    }
    let mut map = Map::new();
    for (name, triplet) in [
        ("levels_r", &params.levels[0]),
        ("levels_g", &params.levels[1]),
        ("levels_b", &params.levels[2]),
    ] {
        map.insert(name.to_owned(), triple(triplet));
    }
    map.insert(
        "autoscale".to_owned(),
        json!({"type": "int", "value": params.autoscale}),
    );
    map.insert(
        "preserve_colors".to_owned(),
        json!({"type": "int", "value": params.preserve}),
    );
    map
}

/// `tonecurve` params: three node lists (only the first `num` pairs), the
/// three spline codes, the mode, the unbound switch, and the preservation
/// code (the commit validates and clamps; the preset slot never enters the
/// map because the UI exposes no such control).
#[must_use]
pub fn tonecurve_params(params: &crate::xmp::ToneCurveParams) -> Map<String, Value> {
    fn floats(nodes: &[[f32; 2]; 20], num: i32) -> Value {
        let end = usize::try_from(num.max(0)).unwrap_or(0).min(20);
        let flat: Vec<Value> = nodes
            .iter()
            .take(end)
            .flat_map(|pair| [Value::from(pair[0]), Value::from(pair[1])])
            .collect();
        json!({"type": "floats", "value": flat})
    }
    let mut map = Map::new();
    for (name, nodes, num) in [
        ("curve_nodes_l", &params.nodes[0], params.num[0]),
        ("curve_nodes_a", &params.nodes[1], params.num[1]),
        ("curve_nodes_b", &params.nodes[2], params.num[2]),
    ] {
        map.insert(name.to_owned(), floats(nodes, num));
    }
    for (name, value) in [
        ("curve_type_l", params.types[0]),
        ("curve_type_a", params.types[1]),
        ("curve_type_b", params.types[2]),
        ("tonecurve_autoscale", params.autoscale),
        ("unbound_ab", params.unbound),
        ("preserve_colors", params.preserve),
    ] {
        map.insert(name.to_owned(), json!({"type": "int", "value": value}));
    }
    map
}

/// `flip` params: the single orientation cell (the commit maps it through).
pub(crate) fn flip_params(orientation: u32) -> Map<String, Value> {
    Map::from_iter([(
        "orientation".to_owned(),
        json!({"type": "int", "value": orientation}),
    )])
}

/// `crop` params: the unit box plus the ratio pair (the commit clamps).
pub(crate) fn crop_params(box_params: crate::xmp::CropParams) -> Map<String, Value> {
    Map::from_iter(
        [
            ("cx", box_params.cx),
            ("cy", box_params.cy),
            ("cw", box_params.cw),
            ("ch", box_params.ch),
        ]
        .map(|(name, edge)| (name.to_owned(), json!({"type": "float", "value": edge})))
        .into_iter()
        .chain(
            [
                ("ratio_n", box_params.ratio_n),
                ("ratio_d", box_params.ratio_d),
            ]
            .map(|(name, ratio)| (name.to_owned(), json!({"type": "int", "value": ratio}))),
        )
        .collect::<Vec<_>>(),
    )
}

/// Unset-leg `lens` params: Lensfun auto-resolve. The commit's unset leg
/// reads exactly these two cells; every other key falls back harmlessly.
pub(crate) fn lens_params() -> Map<String, Value> {
    Map::from_iter([
        ("method".to_owned(), json!({"type": "int", "value": 1})),
        (
            "has_been_set".to_owned(),
            json!({"type": "bool", "value": false}),
        ),
    ])
}

/// One rendered node's trace row (owned: the pipe drops with the run).
#[derive(Debug, Clone)]
pub(crate) struct ChainTrace {
    /// Module id.
    pub id: String,
    /// Whole-frame process calls.
    pub calls: u32,
    /// Milliseconds in process.
    pub millis: f64,
    /// Typed remarks this commit rendered with.
    pub notices: Vec<RenderNotice>,
}

/// One chain render: the frame plus the per-node trace.
pub(crate) struct ChainOutput {
    /// Rendered frame.
    pub frame: Frame,
    /// Per-node trace in chain order.
    pub trace: Vec<ChainTrace>,
}

/// Renders `nodes` over `input` into `final_out` through a frame-sized
/// export pipe. One chain, one [`Pipe::render`]: shrinking legs ride the
/// product path (the pipe crops its own base buffer).
///
/// # Errors
///
/// Pipe sizing, render, or (impossible here) cancel failures.
pub(crate) fn render_chain(
    image: &ImageInfo,
    input: &Frame,
    nodes: &[PipeNode],
    final_out: lightamer_geom::Roi,
    tag: &str,
) -> Result<ChainOutput, Error> {
    let mut pipe = export_pipe(
        image.width,
        image.height,
        u32::try_from(final_out.width).unwrap_or(u32::MAX),
        u32::try_from(final_out.height).unwrap_or(u32::MAX),
    )?;
    render_pipe(&mut pipe, image, input, nodes, final_out, tag)
}

/// One render of already-committed `nodes` through `pipe` (the caller owns
/// the pipe so its budget and plane cache survive across calls).
///
/// # Errors
///
/// Render failures, tagged with `tag`.
fn render_pipe(
    pipe: &mut Pipe,
    image: &ImageInfo,
    input: &Frame,
    nodes: &[PipeNode],
    final_out: lightamer_geom::Roi,
    tag: &str,
) -> Result<ChainOutput, Error> {
    let cancel = || false;
    let request = RenderRequest {
        nodes,
        lookup: &lookup,
        image,
        input,
        input_id: 1,
        process: 1,
        final_out,
        cancel: &cancel,
    };
    let rendered = pipe
        .render(&request)
        .map_err(|err| Error(format!("{tag}: render failed: {err}")))?;
    let trace = pipe
        .last_trace()
        .iter()
        .map(|node| ChainTrace {
            id: node.id.clone(),
            calls: node.process_calls,
            millis: node.millis,
            notices: node.notices.clone(),
        })
        .collect();
    Ok(ChainOutput {
        frame: rendered.frame().clone(),
        trace,
    })
}

/// Upstream's 16-bit export quantization (`src/imageio/imageio.c:1446`):
/// `(v * 65535).clamp(0, 65535).round()`. NaN lands on 0 through the
/// saturating cast.
#[must_use]
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
// The clamp bounds the value to 0..=65535 and rounding makes it integral,
// so the saturating cast is exact (NaN lands on 0).
pub fn quantize(v: f32) -> u16 {
    (v * 65535.0_f32).clamp(0.0, 65535.0).round() as u16
}

/// Writes the first three channels of `frame` as a 16-bit RGB PNG.
///
/// # Errors
///
/// The filesystem or PNG encoder error.
pub fn write_rgb16_png(path: &Path, frame: &Frame) -> Result<(), Error> {
    let extent = frame.extent();
    let file = std::fs::File::create(path).map_err(|err| util::io_error(path, err))?;
    let mut writer = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut writer, extent.width, extent.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Sixteen);
    // No timestamp/metadata chunks: the bytes depend on pixels alone.
    let mut png = encoder.write_header().map_err(png_error)?;
    // Three 16-bit samples per pixel: len / 4 pixels, 6 bytes each.
    let mut raw = Vec::with_capacity(frame.as_slice().len() / 4 * 6);
    for pixel in frame.as_slice().as_chunks::<4>().0 {
        for sample in pixel.iter().take(3) {
            raw.extend_from_slice(&quantize(*sample).to_be_bytes());
        }
    }
    png.write_image_data(&raw).map_err(png_error)?;
    png.finish().map_err(png_error)?;
    writer.flush().map_err(|err| util::io_error(path, err))?;
    Ok(())
}

/// Runs the probe and prints its one-line-per-fact summary.
///
/// # Errors
///
/// Decode, chain-commit, render, or PNG-write failures.
pub fn run(req: &ProbeRequest) -> Result<ProbeReport, Error> {
    let started = Instant::now();
    let prepared = prepare(req)?;
    let mut pipe = export_pipe(
        prepared.image.width,
        prepared.image.height,
        u32::try_from(prepared.final_out.width).unwrap_or(u32::MAX),
        u32::try_from(prepared.final_out.height).unwrap_or(u32::MAX),
    )?;
    let out = render_pipe(
        &mut pipe,
        &prepared.image,
        &prepared.input,
        &prepared.nodes,
        prepared.final_out,
        "develop-probe",
    )?;
    finish_probe(req, out, started)
}

/// The half of [`run`] that precedes the render: decode, chain commit,
/// blend and mask wiring, and the dimensions row's final frame.
struct Prepared {
    image: ImageInfo,
    input: Frame,
    nodes: Vec<PipeNode>,
    final_out: lightamer_geom::Roi,
}

fn prepare(req: &ProbeRequest) -> Result<Prepared, Error> {
    let decoded = decode_file(&req.input)
        .map_err(|err| Error(format!("develop-probe: decode failed: {err}")))?;
    let extent = lightamer_raster::FrameExtent::new(0, 0, decoded.meta.width, decoded.meta.height);
    let (input, image) = decoded
        .pipe_input(extent)
        .map_err(|err| Error(format!("develop-probe: pipe input failed: {err}")))?;
    let base = lightamer_geom::Roi::new(
        0,
        0,
        i32::try_from(image.width).map_err(|_| Error("develop-probe: width overflows".into()))?,
        i32::try_from(image.height).map_err(|_| Error("develop-probe: height overflows".into()))?,
        1.0,
    )
    .map_err(|err| Error(format!("develop-probe: bad output region: {err}")))?;
    let mut nodes = chain(
        &image,
        req.with_lens,
        req.with_gamma,
        req.flip,
        req.crop,
        req.ashift,
        req.rgbcurve.as_ref(),
        req.rgblevels.as_ref(),
        req.tonecurve.as_ref(),
        req.exposure,
    );
    apply_blends(&mut nodes, &req.blends)?;
    apply_mask(&mut nodes, req.mask.as_ref(), &req.blends)?;
    // The wanted frame comes from the dimensions row (a flip swaps it, a
    // crop truncates it); the probe always renders the Export kind.
    let final_out = lightamer_pipeline::final_frame_for(
        &lookup,
        &nodes,
        &image,
        lightamer_pipeline::PipeKind::Export,
        &base,
    )
    .map_err(|err| Error(format!("develop-probe: final frame failed: {err}")))?;
    Ok(Prepared {
        image,
        input,
        nodes,
        final_out,
    })
}

/// The half of [`run`] that follows the render: the 16-bit PNG, the printed
/// summary and the report. `started` is the caller's clock so `run` and
/// [`render_with_pipe`] report the same span.
fn finish_probe(
    req: &ProbeRequest,
    out: ChainOutput,
    started: Instant,
) -> Result<ProbeReport, Error> {
    let (frame, trace) = (out.frame, out.trace);
    write_rgb16_png(&req.out, &frame)?;
    let report = ProbeReport {
        width: frame.extent().width,
        height: frame.extent().height,
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        nodes: trace
            .iter()
            .map(|node| (node.id.clone(), node.calls, node.millis))
            .collect(),
        notices: trace
            .iter()
            .map(|node| (node.id.clone(), node.notices.clone()))
            .collect(),
    };
    println!(
        "develop-probe: out={} {}x{} 16-bit rgb",
        req.out.display(),
        report.width,
        report.height
    );
    for (id, calls, millis) in &report.nodes {
        println!("develop-probe: node {id}: {}x, {:.1} ms", calls, millis);
    }
    for (id, notices) in &report.notices {
        for notice in notices {
            println!("develop-probe: node {id}: notice {notice:?}");
        }
    }
    println!("develop-probe: total {:.1} ms", report.total_ms);
    Ok(report)
}

/// Renders one probe request through a caller-owned pipe (budget and plane
/// cache survive across calls), writing the same 16-bit PNG and printing the
/// same summary as [`run`]. The integration gates use it to force tiling
/// (`Pipe::with_budget_and_floor`) and to render twice through one cache.
/// The final frame always comes from the dimensions row for `PipeKind::Export`,
/// like [`run`]; the pipe's own kind still reaches the chain commit (kind-gated
/// module behavior), so a caller that swaps the kind gets that kind's chain but
/// the Export-shaped frame the request asked for.
///
/// # Errors
///
/// Decode, chain-commit, render, or PNG-write failures.
pub fn render_with_pipe(pipe: &mut Pipe, req: &ProbeRequest) -> Result<ProbeReport, Error> {
    let started = Instant::now();
    let prepared = prepare(req)?;
    let out = render_pipe(
        pipe,
        &prepared.image,
        &prepared.input,
        &prepared.nodes,
        prepared.final_out,
        "develop-probe",
    )?;
    finish_probe(req, out, started)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    use super::{quantize, write_rgb16_png};
    use lightamer_raster::{Frame, FrameExtent, PixelFormat};

    #[test]
    fn quantization_pins_the_upstream_formula() {
        assert_eq!(quantize(-1.0), 0);
        assert_eq!(quantize(0.0), 0);
        assert_eq!(quantize(0.5), 32768);
        assert_eq!(quantize(1.0), 65535);
        assert_eq!(quantize(2.0), 65535);
        assert_eq!(quantize(f32::NAN), 0);
        assert_eq!(quantize(0.25), 16384);
    }

    #[test]
    fn png_round_trip_is_16_bit_rgb_and_deterministic() {
        let pixels = [
            0.0f32,
            0.5,
            1.0,
            1.0, //
            0.25,
            f32::NAN,
            -1.0,
            0.0,
        ];
        let frame = Frame::from_parts(
            pixels.to_vec(),
            FrameExtent::new(0, 0, 2, 1),
            PixelFormat::RgbaF32Premul,
        )
        .expect("frame");
        let dir = crate::util::make_temp_dir("lightamer-cli-develop-probe").expect("temp dir");
        let a = dir.join("a.png");
        let b = dir.join("b.png");
        write_rgb16_png(&a, &frame).expect("write a");
        write_rgb16_png(&b, &frame).expect("write b");
        let bytes_a = std::fs::read(&a).expect("read a");
        let bytes_b = std::fs::read(&b).expect("read b");
        assert_eq!(bytes_a, bytes_b, "two runs write identical bytes");
        let image = crate::cmp::read_png(&a).expect("read png");
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.bit_depth, 16);
        assert_eq!(image.channels, 3);
        assert_eq!(image.samples, vec![0, 32768, 65535, 16384, 0, 0]);
        std::fs::remove_dir_all(&dir).ok();
    }
    #[test]
    fn temperature_params_match_the_hook_formula() {
        use lightamer_iop_traits::{CfaColor, CfaPattern, ColorSpace, ImageInfo, RawFacts};
        use serde_json::{Map, Value};
        let facts = RawFacts {
            black: [512, 512, 512, 512],
            white: 15360,
            wb: [2.5273, 1.0, 1.7344, 0.0],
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
            p_width: 64,
            p_height: 64,
            uncropped_width: 64,
            uncropped_height: 64,
            linear_response_limit: 1.0,
            iso: 0.0,
            hdr: false,
            four_bayer: false,
            s_raw: false,
            monochrome: false,
            monochrome_bayer: false,
            load_ok: true,
            camera_missing_sample: false,
        };
        let image = ImageInfo::new(64, 64, ColorSpace::Raw).with_raw(facts);
        // Pre-move inline formula, kept as the move oracle: any drift in
        // the hook body's arithmetic fails here before the pixels move.
        let coeffs = lightamer_iop_color::modules::temperature::default_coeffs(&facts);
        let normed = [
            coeffs[0] / coeffs[1],
            1.0,
            coeffs[2] / coeffs[1],
            coeffs[3] / coeffs[1],
        ];
        let fourth = if normed[3].is_finite() {
            normed[3]
        } else {
            1.0
        };
        let mut expected = Map::new();
        for (name, value) in [
            ("red", normed[0]),
            ("green", 1.0),
            ("blue", normed[2]),
            ("various", fourth),
        ] {
            #[expect(clippy::cast_possible_truncation)]
            let cell: Value = serde_json::json!({"type": "float", "value": value as f32});
            expected.insert(name.to_owned(), cell);
        }
        expected.insert(
            "preset".to_owned(),
            serde_json::json!({"type": "int", "value": 0}),
        );
        expected.insert(
            "late_correction".to_owned(),
            serde_json::json!({"type": "bool", "value": false}),
        );
        assert_eq!(super::temperature_params(&image), expected);
        let rgb = ImageInfo::new(8, 8, ColorSpace::Rgb);
        assert!(super::temperature_params(&rgb).is_empty());
    }

    fn ids(nodes: &[lightamer_pipeline::PipeNode]) -> Vec<&str> {
        nodes.iter().map(|n| n.id.as_str()).collect()
    }

    fn geometry_sample() -> crate::xmp::AshiftParams {
        crate::xmp::AshiftParams {
            rotation: 3.0,
            lensshift_v: 0.2,
            lensshift_h: -0.1,
            shear: 0.05,
            f_length: 50.0,
            crop_factor: 1.5,
            orthocorr: 80.0,
            aspect: 1.25,
            mode: 1,
            cl: 0.05,
            cr: 0.95,
            ct: 0.1,
            cb: 0.9,
        }
    }

    #[test]
    fn exposure_slot_sits_between_flip_and_crop() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo};
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        let crop = crate::xmp::CropParams {
            cx: 0.0,
            cy: 0.0,
            cw: 1.0,
            ch: 1.0,
            ratio_n: -1,
            ratio_d: -1,
        };
        let nodes = super::chain(
            &image,
            false,
            false,
            Some(6),
            Some(crop),
            None,
            None,
            None,
            None,
            Some(1.0),
        );
        assert_eq!(
            ids(&nodes),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "flip",
                "exposure",
                "crop",
                "colorin",
                "colorout"
            ]
        );
        let exposure = nodes
            .iter()
            .find(|node| node.id == "exposure")
            .expect("exposure node");
        assert_eq!(exposure.params, super::exposure_params(1.0));
    }

    #[test]
    fn exposure_params_carry_the_manual_cells() {
        use serde_json::json;
        let params = super::exposure_params(1.0);
        assert_eq!(params["mode"], json!({"type": "enum", "value": "manual"}));
        assert_eq!(params["exposure"], json!({"type": "float", "value": 1.0}));
        assert_eq!(params["black"], json!({"type": "float", "value": 0.0}));
        assert_eq!(
            params["compensate_exposure_bias"],
            json!({"type": "bool", "value": false})
        );
        assert_eq!(
            params["compensate_hilite_pres"],
            json!({"type": "bool", "value": true})
        );
        assert_eq!(
            params["deflicker_percentile"],
            json!({"type": "float", "value": 50.0})
        );
        assert_eq!(
            params["deflicker_target_level"],
            json!({"type": "float", "value": -4.0})
        );
        assert_eq!(params.len(), 7);
    }

    #[test]
    fn apply_blends_hangs_opacity_and_last_wins() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo};
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        let mut nodes = super::chain(
            &image,
            false,
            false,
            None,
            None,
            None,
            None,
            None,
            Some(&crate::xmp::ToneCurveParams::defaults()),
            Some(0.0),
        );
        super::apply_blends(
            &mut nodes,
            &[
                (
                    "exposure".to_owned(),
                    25.0,
                    lightamer_blend::BlendMode::Normal2,
                ),
                (
                    "tonecurve".to_owned(),
                    50.0,
                    lightamer_blend::BlendMode::Normal2,
                ),
                (
                    "exposure".to_owned(),
                    75.0,
                    lightamer_blend::BlendMode::Screen,
                ),
            ],
        )
        .expect("blends apply");
        let exposure = nodes
            .iter()
            .find(|node| node.id == "exposure")
            .expect("exposure node");
        assert_eq!(
            exposure.blend,
            Some(lightamer_blend::BlendSettings {
                opacity: 75.0,
                mode: lightamer_blend::BlendMode::Screen,
                mask: None
            })
        );
        let tonecurve = nodes
            .iter()
            .find(|node| node.id == "tonecurve")
            .expect("tonecurve node");
        assert_eq!(
            tonecurve.blend,
            Some(lightamer_blend::BlendSettings {
                opacity: 50.0,
                mode: lightamer_blend::BlendMode::Normal2,
                mask: None
            })
        );
        let colorin = nodes
            .iter()
            .find(|node| node.id == "colorin")
            .expect("colorin node");
        assert!(colorin.blend.is_none(), "untouched nodes keep no blend");
    }

    #[test]
    fn apply_mask_hangs_on_the_single_blend() {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let mut nodes = vec![
            super::node("exposure", serde_json::Map::new()),
            super::node("colorin", serde_json::Map::new()),
        ];
        super::apply_blends(
            &mut nodes,
            &[(
                "exposure".to_owned(),
                50.0,
                lightamer_blend::BlendMode::Normal2,
            )],
        )
        .expect("blends");
        let spec = lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius: 0.2,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        }]);
        super::apply_mask(
            &mut nodes,
            Some(&spec),
            &[(
                "exposure".to_owned(),
                50.0,
                lightamer_blend::BlendMode::Normal2,
            )],
        )
        .expect("mask applies");
        assert!(
            nodes[0]
                .blend
                .as_ref()
                .and_then(|b| b.mask.as_ref())
                .is_some()
        );
        assert!(nodes[1].blend.is_none());
        // Zero or two blends cannot name the mask's owner.
        assert!(
            super::apply_mask(&mut nodes, Some(&spec), &[]).is_err(),
            "mask without a blend is a usage error"
        );
        assert!(
            super::apply_mask(
                &mut nodes,
                Some(&spec),
                &[
                    (
                        "exposure".to_owned(),
                        50.0,
                        lightamer_blend::BlendMode::Normal2
                    ),
                    (
                        "colorin".to_owned(),
                        50.0,
                        lightamer_blend::BlendMode::Normal2
                    )
                ]
            )
            .is_err(),
            "two blends are ambiguous"
        );
        // No mask flag leaves the blends alone.
        super::apply_mask(&mut nodes, None, &[]).expect("no mask is fine");
    }

    #[test]
    fn apply_blends_rejects_bad_targets() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo};
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        let chain = |exposure: Option<f32>| {
            super::chain(
                &image, false, false, None, None, None, None, None, None, exposure,
            )
        };
        let blend = |id: &str, opacity: f64| {
            vec![(id.to_owned(), opacity, lightamer_blend::BlendMode::Normal2)]
        };
        let failure = |result: Result<(), super::Error>| result.expect_err("must fail").0;

        // Unknown module id.
        assert!(
            failure(super::apply_blends(
                &mut chain(Some(0.0)),
                &blend("nosuchmodule", 50.0)
            ))
            .contains("is unknown")
        );
        // Modules without `ModuleFlags::BLEND`.
        for id in ["rawprepare", "colorin", "colorout"] {
            let message = failure(super::apply_blends(&mut chain(Some(0.0)), &blend(id, 50.0)));
            assert!(message.contains("declares no blending"), "{id}: {message}");
        }
        // Legal module absent from the chain.
        assert!(
            failure(super::apply_blends(
                &mut chain(None),
                &blend("exposure", 50.0)
            ))
            .contains("is not on the chain")
        );
        // Out-of-range and non-finite opacities.
        for opacity in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
            let message = failure(super::apply_blends(
                &mut chain(Some(0.0)),
                &blend("exposure", opacity),
            ));
            assert!(
                message.contains("opacity is outside 0-100"),
                "opacity {opacity}: {message}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)] // One table of chain orders.
    fn single_chain_table_orders_geometry_between_demosaic_and_colorin() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo};
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        assert_eq!(
            ids(&super::chain(
                &image, false, false, None, None, None, None, None, None, None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image, true, false, None, None, None, None, None, None, None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "lens",
                "colorin",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image, false, true, None, None, None, None, None, None, None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "colorout",
                "gamma"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image, true, true, None, None, None, None, None, None, None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "lens",
                "colorin",
                "colorout",
                "gamma"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image,
                true,
                false,
                Some(5),
                Some(crate::xmp::CropParams {
                    cx: 0.25,
                    cy: 0.25,
                    cw: 0.75,
                    ch: 0.75,
                    ratio_n: -1,
                    ratio_d: -1,
                }),
                None,
                None,
                None,
                None,
                None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "lens",
                "flip",
                "crop",
                "colorin",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image,
                true,
                false,
                None,
                None,
                Some(geometry_sample()),
                None,
                None,
                None,
                None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "lens",
                "ashift",
                "colorin",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image,
                true,
                false,
                Some(5),
                Some(crate::xmp::CropParams {
                    cx: 0.25,
                    cy: 0.25,
                    cw: 0.75,
                    ch: 0.75,
                    ratio_n: -1,
                    ratio_d: -1,
                }),
                Some(geometry_sample()),
                None,
                None,
                None,
                None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "lens",
                "ashift",
                "flip",
                "crop",
                "colorin",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image,
                false,
                false,
                None,
                None,
                None,
                Some(&crate::xmp::RgbCurveParams::defaults()),
                None,
                None,
                None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "rgbcurve",
                "colorout"
            ]
        );
        assert_eq!(
            ids(&super::chain(
                &image,
                false,
                false,
                None,
                None,
                None,
                None,
                Some(&crate::xmp::RgbLevelsParams::defaults()),
                None,
                None,
            )),
            [
                "rawprepare",
                "temperature",
                "highlights",
                "demosaic",
                "colorin",
                "rgblevels",
                "colorout"
            ]
        );
    }

    /// `tonecurve` rides the Lab leg end to end: committing the chain and
    /// running the negotiator must yield zero conversion steps, while the
    /// RGB `rgbcurve` control yields some. Pure unit test: no rendering,
    /// no sample files.
    #[test]
    fn tonecurve_chain_negotiates_zero_color_steps() {
        use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState};
        use lightamer_pipeline::negotiate::negotiate;
        fn steps(
            nodes: &[lightamer_pipeline::PipeNode],
            image: &ImageInfo,
        ) -> Vec<lightamer_pipeline::negotiate::ColorStep> {
            let mut state = PipeState::from_image(image);
            let mut committed = Vec::with_capacity(nodes.len());
            assert!(nodes.len() >= 3, "chain has stages to negotiate");
            // Skip the RAW legs (rawprepare/temperature/highlights/demosaic
            // refuse a bare `ImageInfo` without mosaic facts); the tail
            // (colorin on) is what negotiates the RGB/Lab steps.
            for node in nodes.iter().skip(4) {
                let module = super::lookup(&node.id).expect("module implemented");
                let data = module
                    .commit(&node.params, image, &mut state, PipeKind::Full)
                    .expect("commit");
                committed.push(lightamer_pipeline::CommittedNode {
                    id: node.id.clone(),
                    multi: node.multi,
                    module,
                    data,
                    blend: None,
                });
            }
            negotiate(&committed).steps
        }
        let image = ImageInfo::new(64, 64, ColorSpace::Raw);
        let tonecurve_nodes = super::chain(
            &image,
            false,
            false,
            None,
            None,
            None,
            None,
            None,
            Some(&crate::xmp::ToneCurveParams::defaults()),
            None,
        );
        let tone_steps = steps(&tonecurve_nodes, &image);
        assert_eq!(
            tone_steps.len(),
            1,
            "tail is colorin..tonecurve..colorout: {tone_steps:?}"
        );
        assert_eq!(
            (tone_steps[0].from, tone_steps[0].to),
            (
                lightamer_iop_traits::ColorSpace::Rgb,
                lightamer_iop_traits::ColorSpace::Lab
            )
        );
        let rgbcurve_nodes = super::chain(
            &image,
            false,
            false,
            None,
            None,
            None,
            Some(&crate::xmp::RgbCurveParams::defaults()),
            None,
            None,
            None,
        );
        assert_ne!(steps(&rgbcurve_nodes, &image).len(), 0);
    }
}
