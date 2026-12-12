// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered module chains: commit, geometry, negotiation.
//!
//! The caller supplies nodes in execution order (from the registry's default
//! chain) plus a [`ModuleLookup`]; this module commits each node, walks the
//! dimensions row down the list ([`dimensions`]) and the wanted regions back
//! up it ([`forward`]), and reports per-node regions. No module id is named
//! here: tests use `mod_a`-style fakes.
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    CommitData, ImageInfo, IopModule, PipeError, PipeKind, PipeState, PixelFormat as WireFormat,
    Roi as WireRoi, RoiCtx as WireCtx,
};
use lightamer_raster::PixelFormat as RasterFormat;
use serde_json::{Map, Value};

/// One module behind a shared pointer.
pub type SharedModule = Arc<dyn IopModule>;

/// Where the chain finds modules by id.
pub trait ModuleLookup {
    /// Returns the module registered as `id`, or [`None`].
    fn lookup(&self, id: &str) -> Option<SharedModule>;
}

/// Any closure shaped like a lookup is one.
impl<F> ModuleLookup for F
where
    F: Fn(&str) -> Option<SharedModule>,
{
    fn lookup(&self, id: &str) -> Option<SharedModule> {
        self(id)
    }
}

/// A plain id-keyed table is a lookup.
impl<S: std::hash::BuildHasher> ModuleLookup for HashMap<String, SharedModule, S> {
    fn lookup(&self, id: &str) -> Option<SharedModule> {
        self.get(id).cloned()
    }
}

/// One instance in execution order, as the caller passes it in.
#[derive(Debug, Clone)]
pub struct PipeNode {
    /// Module id (registry key).
    pub id: String,
    /// Multi-instance index; carried through untouched.
    pub multi: u32,
    /// Instance parameters as a JSON object.
    pub params: Map<String, Value>,
    /// Uniform blend settings; `None` means no blending (the module's
    /// output passes through). Carried through untouched like `multi`.
    pub blend: Option<lightamer_blend::BlendSettings>,
}

/// One committed node: module plus its opaque commit product.
pub struct CommittedNode {
    /// Module id.
    pub id: String,
    /// Multi-instance index.
    pub multi: u32,
    /// The module.
    pub module: SharedModule,
    /// This instance's commit product.
    pub data: CommitData,
    /// Uniform blend settings; `None` means no blending. Copied from the
    /// [`PipeNode`]: blending needs no commit, it only reads this at render.
    pub blend: Option<lightamer_blend::BlendSettings>,
}

impl std::fmt::Debug for CommittedNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommittedNode")
            .field("id", &self.id)
            .field("multi", &self.multi)
            .finish_non_exhaustive()
    }
}

/// Per-node geometry in execution order.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeGeometry {
    /// What this node must be fed.
    pub input: GeomRoi,
    /// What this node produces.
    pub output: GeomRoi,
}

/// One node's dimensions-row record: the full-frame anchors
/// (`piece->buf_in` / `piece->buf_out`) [`dimensions`] walks down the list.
/// The last record's `buf_out` is the chain's final frame; an empty chain
/// leaves the row empty (the final frame is the base then).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BufGeometry {
    /// This node's full-frame input anchor.
    pub buf_in: GeomRoi,
    /// This node's full-frame output anchor.
    pub buf_out: GeomRoi,
}

/// Why chain building or geometry failed.
#[derive(Debug)]
pub enum ChainError {
    /// No module is registered as this id.
    UnknownModule(String),
    /// This module's commit refused its parameters.
    Commit {
        /// Module id.
        id: String,
        /// What commit reported.
        source: PipeError,
    },
    /// This module returned a malformed region.
    BadRoi {
        /// Module id.
        id: String,
        /// What was wrong.
        detail: String,
    },
    /// Geometry and chain lengths differ.
    LengthMismatch {
        /// Chain length.
        chain: usize,
        /// Geometry length.
        geos: usize,
    },
    /// This node asks for blending in a colorspace B14-0 does not cover.
    /// Only display-RGB and Lab uniform normal blending exist; RAW, `JzCzhz`,
    /// and unspaced working buffers are refused here (never silently
    /// skipped), naming the space that owns them.
    BlendUnsupported {
        /// Module id.
        id: String,
        /// The working space blending would run in.
        space: lightamer_iop_traits::ColorSpace,
    },
    /// A drawn mask may only carry the loader crop as its transform, but a
    /// module before it (or the masked module itself) moves points: its
    /// coordinates would be wrong. Module coordinate transforms land in
    /// B14-3a; refuse instead of rendering a wrong mask. Only drawn members
    /// are gated: a parametric member reads pixels, not coordinates.
    MaskGeometry {
        /// The masked module.
        id: String,
        /// The module whose point transform is not the identity.
        distorter: String,
    },
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChainError::UnknownModule(id) => write!(f, "unknown module '{id}'"),
            ChainError::Commit { id, source } => write!(f, "module '{id}' commit failed: {source}"),
            ChainError::BadRoi { id, detail } => {
                write!(f, "module '{id}' returned a bad roi: {detail}")
            }
            ChainError::LengthMismatch { chain, geos } => {
                write!(f, "chain holds {chain} nodes but geometry holds {geos}")
            }
            ChainError::BlendUnsupported { id, space } => {
                write!(
                    f,
                    "module '{id}' blends in {space:?}, which B14-0 does not cover"
                )
            }
            ChainError::MaskGeometry { id, distorter } => {
                write!(
                    f,
                    "module '{id}' carries a drawn mask behind distorting module '{distorter}'; \
                     mask coordinate transforms land in B14-3a"
                )
            }
        }
    }
}

impl std::error::Error for ChainError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ChainError::Commit { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The full-frame region pair a distort probe runs with (the transform only
/// reports *whether* it moves points; the anchors it reads are the full
/// frame, which is where mask coordinates live).
fn mask_probe_ctx(image: &ImageInfo) -> Option<lightamer_iop_traits::RoiCtx> {
    let width = i32::try_from(image.width).ok()?;
    let height = i32::try_from(image.height).ok()?;
    let roi = lightamer_iop_traits::Roi {
        x: 0,
        y: 0,
        width,
        height,
        scale: 1.0,
    };
    Some(lightamer_iop_traits::RoiCtx::new(roi, roi))
}

/// Whether this module's point transform actually moves two asymmetric probe
/// points. A module that returns "transformed" without moving them (an
/// orientation-0 flip node) is the identity for mask purposes.
#[expect(clippy::cast_precision_loss)] // image dimensions stay far below 2^24
fn transforms_points(
    module: &dyn lightamer_iop_traits::IopModule,
    data: &CommitData,
    ctx: lightamer_iop_traits::RoiCtx,
) -> bool {
    let (w, h) = (ctx.buf_in.width as f32, ctx.buf_in.height as f32);
    let mut points = [0.25 * w, 0.25 * h, 0.75 * w, 0.75 * h];
    let before = points;
    if !module.distort_transform(data, &mut points, ctx) {
        return false;
    }
    points
        .iter()
        .zip(before)
        .any(|(after, before)| after.to_bits() != before.to_bits())
}

/// Whether `spec` has at least one drawn member — a circle, gradient,
/// ellipse or path.
///
/// The geometry gates (the [`build_chain`] mask probe and the blend step's
/// full-frame check) exist for drawn shapes, whose coordinates are image
/// points. A parametric member reads the module's own input / output pixels
/// instead (upstream `src/develop/masks/parametric.c:166-269` builds its
/// guide from the module roi and applies no point transform), so a pure
/// parametric group is exempt. The predicate lives here because
/// `lightamer-blend` is frozen this wave: the spec deliberately grows no
/// such method.
pub(crate) fn has_drawn_members(spec: &lightamer_blend::MaskSpec) -> bool {
    spec.shapes
        .iter()
        .any(|member| !matches!(member.shape, lightamer_blend::mask::Shape::Parametric(_)))
}

/// Commits every node in order, threading one chain state through.
///
/// `state` starts from the caller (the pipe seeds it from the image) and
/// each commit sees what earlier commits wrote; the pipe then runs
/// processing from the value this leaves behind. `kind` is the render the
/// pipe serves: it reaches every commit for kind-gated behavior.
///
/// # Errors
///
/// [`ChainError::UnknownModule`] for an unregistered id;
/// [`ChainError::Commit`] when a module refuses its parameters (earlier
/// commits are dropped with the returned error; nothing is cached in B1-a);
/// [`ChainError::BlendUnsupported`] when a node asks for blending in a
/// colorspace B14-0 does not cover;
/// [`ChainError::MaskGeometry`] when a drawn mask would sit behind a
/// point-transforming module.
pub fn build_chain<L: ModuleLookup>(
    lookup: &L,
    nodes: &[PipeNode],
    image: &ImageInfo,
    state: &mut PipeState,
    kind: PipeKind,
) -> Result<Vec<CommittedNode>, ChainError> {
    let mut out = Vec::with_capacity(nodes.len());
    // The first module whose `distort_transform` is not the identity: a mask
    // after it would need B14-3a's transform chain.
    let mut distorter: Option<String> = None;
    for node in nodes {
        let Some(module) = lookup.lookup(&node.id) else {
            return Err(ChainError::UnknownModule(node.id.clone()));
        };
        let data = module
            .commit(&node.params, image, state, kind)
            .map_err(|source| ChainError::Commit {
                id: node.id.clone(),
                source,
            })?;
        let probe_ctx = mask_probe_ctx(image);
        let masked = node
            .blend
            .as_ref()
            .and_then(|blend| blend.mask.as_ref())
            .is_some_and(has_drawn_members);
        if masked {
            // Shapes land in the uncropped frame; the loader crop is modeled
            // from the sensor facts, not by a module transform, and a real
            // rawprepare crop is a roi_out crop that the full-frame gate in
            // `apply_blend` refuses before any wrong pixel. Every other
            // module whose point transform actually moves points would put
            // the mask elsewhere; probe the transform itself rather than
            // trust flags (lens is the identity when it applies no
            // correction). Refuse loudly when it moves.
            if let Some(earlier) = &distorter {
                return Err(ChainError::MaskGeometry {
                    id: node.id.clone(),
                    distorter: earlier.clone(),
                });
            }
            match probe_ctx {
                Some(ctx) if !transforms_points(module.as_ref(), &data, ctx) => {}
                _ => {
                    return Err(ChainError::MaskGeometry {
                        id: node.id.clone(),
                        distorter: node.id.clone(),
                    });
                }
            }
        }
        if distorter.is_none()
            && probe_ctx.is_some_and(|ctx| transforms_points(module.as_ref(), &data, ctx))
        {
            distorter = Some(node.id.clone());
        }
        if node.blend.is_some() {
            // Blend space is the module's input face: RGB/HSL blend in the
            // working RGB buffer, Lab/LCH in Lab; anything else (RAW,
            // JzCzhz, unspaced) is refused here — B14-0 owns neither file.
            let (input, _) = module.colorspaces_for(&data);
            let covered = matches!(
                input,
                lightamer_iop_traits::ColorSpace::Rgb
                    | lightamer_iop_traits::ColorSpace::Hsl
                    | lightamer_iop_traits::ColorSpace::Lab
                    | lightamer_iop_traits::ColorSpace::Lch
            );
            if !covered {
                return Err(ChainError::BlendUnsupported {
                    id: node.id.clone(),
                    space: input,
                });
            }
        }
        out.push(CommittedNode {
            id: node.id.clone(),
            multi: node.multi,
            module,
            data,
            blend: node.blend.clone(),
        });
    }
    Ok(out)
}

/// Dimensions row: from the whole input frame, down execution order, each
/// node's full-frame anchors — the shape of `dt_dev_pixelpipe_get_dimensions`
/// calling `modify_roi_out` down the list
/// (`src/develop/pixelpipe_hb.c:4061-4099`).
///
/// `base` is the whole input frame (its extent, at scale 1.0); each record's
/// `buf_in` is the row value the node saw and `buf_out` what its `roi_out`
/// made of it. The row is data, not an assertion: lossy legs record whatever
/// they compute, and nothing here compares against [`forward`]. Returns
/// per-node records in execution order.
///
/// # Errors
///
/// [`ChainError::BadRoi`] when a module returns a malformed region (the
/// wire shape is validated at the geometry boundary, blaming the module).
pub fn dimensions(chain: &[CommittedNode], base: &GeomRoi) -> Result<Vec<BufGeometry>, ChainError> {
    let mut row = Vec::with_capacity(chain.len());
    let mut have_in = *base;
    for node in chain {
        let wire_out = node.module.roi_out(&node.data, to_wire(&have_in));
        let buf_out = from_wire(&wire_out).map_err(|detail| ChainError::BadRoi {
            id: node.id.clone(),
            detail,
        })?;
        row.push(BufGeometry {
            buf_in: have_in,
            buf_out,
        });
        have_in = buf_out;
    }
    Ok(row)
}

/// Final frame: commit `nodes`, walk the [`dimensions`] row, and return the
/// last record's `buf_out` re-origined to `(0, 0)` — the render coordinates
/// the pipe's own `forward` and the streaming sink want (the row's offsets
/// are input-relative bookkeeping, not render coordinates; feeding them to
/// `forward` would double-apply terms like crop's `x += iw * cx`). An empty
/// chain returns `base` re-origined the same way.
///
/// `kind` reaches every commit (kind-gated legs like crop's exporting arm
/// read it); the state is a scratch seeded from `image`, so this commits
/// twice per render (here plus the render itself) — cheap parameter work,
/// no pixels.
///
/// # Errors
///
/// [`ChainError`] exactly as [`build_chain`] plus [`dimensions`] report it
/// (the render would fail the same way one step later).
pub fn final_frame_for<L: ModuleLookup>(
    lookup: &L,
    nodes: &[PipeNode],
    image: &ImageInfo,
    kind: PipeKind,
    base: &GeomRoi,
) -> Result<GeomRoi, ChainError> {
    let mut state = PipeState::from_image(image);
    let chain = build_chain(lookup, nodes, image, &mut state, kind)?;
    let row = dimensions(&chain, base)?;
    let end = row.last().map_or(*base, |record| record.buf_out);
    let mut out = end;
    out.x = 0;
    out.y = 0;
    Ok(out)
}

/// Forward pass: from the wanted final output region, backward through
/// execution order, each node's needed input becomes the previous node's
/// wanted output — the shape of `_dev_pixelpipe_process_rec` calling
/// `modify_roi_in` from the end of the list
/// (`src/develop/pixelpipe_hb.c:2575`).
///
/// `dims` is the [`dimensions`] row for this chain (same length, same order):
/// each node's `roi_in` reads its own record's anchors. Returns per-node
/// geometry in execution order. Adjacent entries chain:
/// `geos[i].output == geos[i + 1].input`, with the last output equal to
/// `final_out`.
///
/// # Errors
///
/// [`ChainError::LengthMismatch`] for a misaligned `dims` slice;
/// [`ChainError::BadRoi`] when a module returns a malformed region (the
/// wire shape is validated at the geometry boundary, blaming the module).
pub fn forward(
    chain: &[CommittedNode],
    final_out: &GeomRoi,
    dims: &[BufGeometry],
) -> Result<Vec<NodeGeometry>, ChainError> {
    if chain.len() != dims.len() {
        return Err(ChainError::LengthMismatch {
            chain: chain.len(),
            geos: dims.len(),
        });
    }
    let mut rev: Vec<NodeGeometry> = Vec::with_capacity(chain.len());
    let mut want_out = *final_out;
    for (node, dim) in chain.iter().zip(dims.iter()).rev() {
        let ctx = WireCtx::new(to_wire(&dim.buf_in), to_wire(&dim.buf_out));
        let wire_in = node.module.roi_in(&node.data, to_wire(&want_out), ctx);
        let input = from_wire(&wire_in).map_err(|detail| ChainError::BadRoi {
            id: node.id.clone(),
            detail,
        })?;
        rev.push(NodeGeometry {
            input,
            output: want_out,
        });
        want_out = input;
    }
    rev.reverse();
    Ok(rev)
}

/// Geometry to the wire shape modules speak.
pub(crate) fn to_wire(roi: &GeomRoi) -> WireRoi {
    WireRoi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
}

/// Wire shape back to validated geometry.
pub(crate) fn from_wire(roi: &WireRoi) -> Result<GeomRoi, String> {
    GeomRoi::new(roi.x, roi.y, roi.width, roi.height, roi.scale)
        .map_err(|err| format!("{roi:?}: {err}"))
}

/// Raster format to the wire shape modules speak.
pub(crate) fn format_to_wire(format: RasterFormat) -> WireFormat {
    match format {
        RasterFormat::RgbaF32Premul => WireFormat::RgbaF32Premul,
        RasterFormat::RgbaU8 => WireFormat::RgbaU8,
        RasterFormat::RgbaU16 => WireFormat::RgbaU16,
        RasterFormat::MonoF32 => WireFormat::MonoF32,
    }
}

/// Wire format back to the raster format planes allocate.
pub(crate) fn format_from_wire(format: WireFormat) -> RasterFormat {
    match format {
        WireFormat::RgbaF32Premul => RasterFormat::RgbaF32Premul,
        WireFormat::RgbaU8 => RasterFormat::RgbaU8,
        WireFormat::RgbaU16 => RasterFormat::RgbaU16,
        WireFormat::MonoF32 => RasterFormat::MonoF32,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    #![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    use std::sync::Arc;

    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{ColorSpace, ImageInfo, PipeKind, PipeState};

    use super::{
        BufGeometry, ChainError, NodeGeometry, PipeNode, build_chain, dimensions, forward,
    };
    use crate::fakes::{
        FakeBadRoi, FakeCrop, FakeFail, FakeScale, FakeShift, FakeSink, no_params, table,
    };

    fn image() -> ImageInfo {
        ImageInfo::new(400, 400, ColorSpace::Rgb)
    }

    fn node(id: &str) -> PipeNode {
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params: no_params(),
            blend: None,
        }
    }

    fn geom(x: i32, y: i32, w: i32, h: i32) -> GeomRoi {
        GeomRoi::new(x, y, w, h, 1.0).unwrap()
    }

    fn frame() -> GeomRoi {
        geom(0, 0, 400, 400)
    }

    /// The dimensions row every [`forward`] call below walks against: the
    /// fakes ignore their context, so one shared base keeps the call shape
    /// honest without perturbing the hand walks.
    fn dims_of(chain: &[super::CommittedNode]) -> Vec<BufGeometry> {
        dimensions(chain, &frame()).unwrap()
    }

    /// Every node holds what it deserves: the caller hand-walks, per node,
    /// the input derived from the wanted final output and each fake's
    /// stated rule — never copied from `forward`'s return — and this checks
    /// equality plus mutual containment between the two independent
    /// derivations (never self-containment). Empty expectations are pinned
    /// by equality and `is_empty` only: any region contains the empty set,
    /// so a `contains` leg would carry no signal there.
    fn assert_chained(geos: &[NodeGeometry], expected_inputs: &[GeomRoi], final_out: &GeomRoi) {
        assert_eq!(
            geos.len(),
            expected_inputs.len(),
            "geometry/expected length"
        );
        for (index, (geo, expected)) in geos.iter().zip(expected_inputs.iter()).enumerate() {
            assert_eq!(
                geo.input, *expected,
                "node {index} input differs from the hand walk"
            );
            if expected.is_empty() {
                assert!(
                    geo.input.is_empty(),
                    "node {index}: expected empty, got {:?}",
                    geo.input
                );
            } else {
                assert!(
                    !geo.input.is_empty(),
                    "node {index}: expected non-empty, got empty"
                );
                assert!(
                    geo.input.contains(*expected),
                    "node {index}: input {:?} does not contain hand-walked {:?}",
                    geo.input,
                    expected
                );
                assert!(
                    expected.contains(geo.input),
                    "node {index}: hand-walked {:?} does not contain input {:?}",
                    expected,
                    geo.input
                );
            }
        }
        for pair in geos.windows(2) {
            assert_eq!(
                pair[0].output, pair[1].input,
                "adjacent handoff: upstream output must equal downstream input"
            );
        }
        if let Some(last) = geos.last() {
            assert_eq!(
                last.output, *final_out,
                "last output differs from wanted final"
            );
        }
    }

    #[test]
    fn identity_chain_keeps_every_region() {
        let lookup = table(vec![
            Arc::new(lightamer_testkit::IdentityModule::new()),
            Arc::new(FakeScale::new("mod_b", 1, 1)),
        ]);
        let chain = build_chain(
            &lookup,
            &[node("test_identity"), node("mod_b")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        assert_eq!(chain.len(), 2);
        let final_out = geom(10, 20, 100, 60);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        assert_eq!(geos.len(), 2);
        // Hand walk: both nodes are 1:1, so every input is the final itself.
        assert_chained(&geos, &[final_out, final_out], &final_out);
    }

    #[test]
    fn scale_up_grows_output_and_shrinks_input() {
        let lookup = table(vec![Arc::new(FakeScale::new("mod_up", 2, 1))]);
        let chain = build_chain(
            &lookup,
            &[node("mod_up")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let final_out = geom(0, 0, 100, 100);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        // Forward asks: what input yields 100x100 out? Half: 50x50.
        assert_chained(&geos, &[geom(0, 0, 50, 50)], &final_out);
    }

    #[test]
    fn scale_down_shrinks_output_and_grows_input() {
        let lookup = table(vec![Arc::new(FakeScale::new("mod_down", 1, 2))]);
        let chain = build_chain(
            &lookup,
            &[node("mod_down")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let final_out = geom(0, 0, 100, 100);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        // Forward asks: what input yields 100x100 out? Double: 200x200.
        assert_chained(&geos, &[geom(0, 0, 200, 200)], &final_out);
    }

    #[test]
    fn crop_up_down_chains_to_the_original() {
        let lookup = table(vec![
            Arc::new(FakeCrop::new("mod_crop", 10, 6, 20, 12)),
            Arc::new(FakeScale::new("mod_up", 2, 1)),
            Arc::new(FakeScale::new("mod_down", 1, 2)),
        ]);
        let nodes = [node("mod_crop"), node("mod_up"), node("mod_down")];
        let chain = build_chain(
            &lookup,
            &nodes,
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let final_out = geom(0, 0, 100, 100);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        // Hand walk, back to front: down needs 200x200 in; up needs 100x100
        // in; the crop needs +20/+12 at +10/+6. Execution order below.
        assert_chained(
            &geos,
            &[
                geom(10, 6, 120, 112),
                geom(0, 0, 100, 100),
                geom(0, 0, 200, 200),
            ],
            &final_out,
        );
    }

    #[test]
    fn non_integer_scale_rounds_as_stated_and_records_lossy_row() {
        let lookup = table(vec![Arc::new(FakeScale::new("mod_mid", 3, 2))]);
        let chain = build_chain(
            &lookup,
            &[node("mod_mid")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        // Out leg rounds half up: 100 * 3/2 = 150.
        let out = chain[0].module.roi_out(
            &chain[0].data,
            lightamer_iop_traits::Roi::new(0, 0, 100, 100, 1.0),
        );
        assert_eq!((out.width, out.height), (150, 150));
        // The row records the same 150: data, not an assertion.
        let base = geom(0, 0, 100, 100);
        let dims = dimensions(&chain, &base).unwrap();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].buf_in, base);
        assert_eq!(dims[0].buf_out, geom(0, 0, 150, 150));
        // In leg truncates: 100 * 2/3 = 66.
        let final_out = geom(0, 0, 100, 100);
        let geos = forward(&chain, &final_out, &dims).unwrap();
        assert_chained(&geos, &[geom(0, 0, 66, 66)], &final_out);
        // 66 back out would be 99, not 100: lossy scales stay legal, and the
        // row keeps the lossy record instead of refusing it.
    }

    #[test]
    fn empty_final_stays_empty_and_sink_needs_no_input() {
        let lookup = table(vec![
            Arc::new(lightamer_testkit::IdentityModule::new()),
            Arc::new(FakeSink::new("mod_sink")),
        ]);
        // Empty wanted out: identity echoes emptiness both ways.
        let id_chain = build_chain(
            &lookup,
            &[node("test_identity")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let empty = geom(0, 0, 0, 0);
        let geos = forward(&id_chain, &empty, &dims_of(&id_chain)).unwrap();
        assert!(geos[0].input.is_empty());
        // Empty deserved input: pinned by equality, never by containment.
        assert_chained(&geos, &[geom(0, 0, 0, 0)], &empty);
        // A sink reports it needs nothing, whatever is wanted; its row still
        // echoes the base (identity `roi_out`).
        let sink_chain = build_chain(
            &lookup,
            &[node("mod_sink")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let final_out = geom(0, 0, 100, 60);
        let sink_dims = dims_of(&sink_chain);
        assert_eq!(sink_dims.len(), 1);
        assert_eq!(sink_dims[0].buf_in, frame());
        assert_eq!(sink_dims[0].buf_out, frame());
        let geos = forward(&sink_chain, &final_out, &sink_dims).unwrap();
        assert!(geos[0].input.is_empty());
        assert_eq!(geos[0].output, final_out);
        // A sink deserves nothing: same empty-only pinning as above.
        assert_chained(&geos, &[geom(0, 0, 0, 0)], &final_out);
    }

    #[test]
    fn long_chain_holds_exact() {
        let lookup = table(vec![
            Arc::new(FakeScale::new("mod_up", 2, 1)),
            Arc::new(FakeScale::new("mod_down", 1, 2)),
        ]);
        let nodes: Vec<PipeNode> = (0..32)
            .flat_map(|_| [node("mod_up"), node("mod_down")])
            .collect();
        let chain = build_chain(
            &lookup,
            &nodes,
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        assert_eq!(chain.len(), 64);
        let final_out = geom(8, 4, 256, 256);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        // 32 exact up/down pairs: even nodes (up) are fed the final itself,
        // odd nodes (down) are fed its doubling. All sizes stay even, so
        // both legs divide exactly and error cannot accumulate.
        let expected: Vec<GeomRoi> = (0..32)
            .flat_map(|_| [final_out, geom(16, 8, 512, 512)])
            .collect();
        assert_chained(&geos, &expected, &final_out);
    }

    #[test]
    fn forward_chains_a_mixed_chain() {
        let lookup = table(vec![
            Arc::new(FakeShift::new("mod_shift_a", 6, 8)),
            Arc::new(FakeScale::new("mod_up", 2, 1)),
            Arc::new(FakeShift::new("mod_shift_b", 4, 2)),
        ]);
        let nodes = [node("mod_shift_a"), node("mod_up"), node("mod_shift_b")];
        let chain = build_chain(
            &lookup,
            &nodes,
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let final_out = geom(0, 0, 100, 100);
        let geos = forward(&chain, &final_out, &dims_of(&chain)).unwrap();
        // Back to front: shift_b needs (4,2,100,100); up halves to
        // (2,1,50,50); shift_a needs (8,9,50,50). Even offsets keep the
        // halving exact. Execution order below.
        assert_chained(
            &geos,
            &[geom(8, 9, 50, 50), geom(2, 1, 50, 50), geom(4, 2, 100, 100)],
            &final_out,
        );
    }

    #[test]
    fn unknown_module_commit_failure_and_bad_roi_are_typed() {
        let lookup = table(vec![
            Arc::new(FakeFail::new("mod_fail")),
            Arc::new(FakeBadRoi::new("mod_bad")),
        ]);
        let err = build_chain(
            &lookup,
            &[node("mod_missing")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(matches!(err, ChainError::UnknownModule(_)));
        assert!(err.to_string().contains("mod_missing"));

        let err = build_chain(
            &lookup,
            &[node("mod_fail")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(matches!(err, ChainError::Commit { .. }));
        assert!(err.to_string().contains("mod_fail"));

        let chain = build_chain(
            &lookup,
            &[node("mod_bad")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let dims = [BufGeometry {
            buf_in: frame(),
            buf_out: frame(),
        }];
        let err = forward(&chain, &geom(0, 0, 64, 64), &dims).unwrap_err();
        assert!(matches!(err, ChainError::BadRoi { .. }));
        assert!(err.to_string().contains("mod_bad"));

        let err = forward(&chain, &geom(0, 0, 64, 64), &[]).unwrap_err();
        assert!(matches!(err, ChainError::LengthMismatch { .. }));
    }

    fn blend_node(id: &str, opacity: f64) -> PipeNode {
        let mut blended = node(id);
        blended.blend = Some(lightamer_blend::BlendSettings::checked(opacity).unwrap());
        blended
    }

    #[test]
    fn blend_copies_settings_and_gates_the_space() {
        use lightamer_iop_traits::ColorSpace as Space;
        let lookup = table(vec![
            Arc::new(FakeScale::new("mod_rgb", 1, 1)),
            Arc::new(FakeScale::new("mod_lab", 1, 1).with_colors(Space::Lab, Space::Lab)),
            Arc::new(FakeScale::new("mod_raw", 1, 1).with_colors(Space::Raw, Space::Raw)),
        ]);
        // RGB and Lab blend this wave: settings ride into the committed node.
        for id in ["mod_rgb", "mod_lab"] {
            let chain = build_chain(
                &lookup,
                &[blend_node(id, 50.0)],
                &image(),
                &mut PipeState::from_image(&image()),
                PipeKind::Full,
            )
            .unwrap();
            assert_eq!(chain.len(), 1);
            assert_eq!(
                chain[0]
                    .blend
                    .as_ref()
                    .map(|settings| settings.opacity.to_bits()),
                Some(50.0f32.to_bits())
            );
        }
        // RAW has its own upstream row file: refused here, never skipped.
        let err = build_chain(
            &lookup,
            &[blend_node("mod_raw", 50.0)],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(matches!(err, ChainError::BlendUnsupported { ref id, .. } if id == "mod_raw"));
        assert!(err.to_string().contains("mod_raw"));
    }

    fn masked_node(id: &str) -> PipeNode {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let mut blended = blend_node(id, 100.0);
        if let Some(settings) = &mut blended.blend {
            settings.mask = Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
                shape: Shape::Circle(CircleShape {
                    center: [0.5, 0.5],
                    radius: 0.2,
                    border: 0.05,
                }),
                opacity: 1.0,
                invert: false,
            }]));
        }
        blended
    }

    #[test]
    fn a_drawn_mask_behind_a_distorting_module_is_refused() {
        let lookup = table(vec![
            Arc::new(FakeScale::new("mod_a", 1, 1)),
            Arc::new(FakeScale::new("mod_lens", 1, 1).with_distort()),
        ]);
        // Mask before the distorting module: identity still holds there.
        build_chain(
            &lookup,
            &[masked_node("mod_a"), node("mod_lens")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .expect("a mask ahead of the distortion is fine");
        // Mask after it: the points would move; typed refusal.
        let err = build_chain(
            &lookup,
            &[node("mod_lens"), masked_node("mod_a")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(
            matches!(err, ChainError::MaskGeometry { ref id, ref distorter }
                if id == "mod_a" && distorter == "mod_lens"),
            "{err}"
        );
        // A masked distorting module itself is refused too.
        let err = build_chain(
            &lookup,
            &[masked_node("mod_lens")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(
            matches!(err, ChainError::MaskGeometry { ref id, .. } if id == "mod_lens"),
            "{err}"
        );
    }

    fn parametric_member() -> lightamer_blend::MaskShapeSettings {
        use lightamer_blend::mask::{ParametricColorspace, ParametricShape, Shape};
        let mut parameters = [0.0f32; 64];
        for channel in parameters.as_chunks_mut::<4>().0 {
            *channel = [0.0, 0.0, 1.0, 1.0];
        }
        lightamer_blend::MaskShapeSettings {
            shape: Shape::Parametric(ParametricShape {
                blendif: 1,
                parameters,
                boost: [0.0; 16],
                colorspace: ParametricColorspace::Lab,
                channel: 0,
                in_out: 0,
                disabled: 0,
            }),
            opacity: 1.0,
            invert: false,
        }
    }

    fn parametric_masked_node(id: &str) -> PipeNode {
        let mut blended = blend_node(id, 100.0);
        if let Some(settings) = &mut blended.blend {
            settings.mask = Some(lightamer_blend::MaskSpec::new(vec![parametric_member()]));
        }
        blended
    }

    fn mixed_masked_node(id: &str) -> PipeNode {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let mut blended = blend_node(id, 100.0);
        if let Some(settings) = &mut blended.blend {
            settings.mask = Some(lightamer_blend::MaskSpec::new(vec![
                MaskShapeSettings {
                    shape: Shape::Circle(CircleShape {
                        center: [0.5, 0.5],
                        radius: 0.2,
                        border: 0.05,
                    }),
                    opacity: 1.0,
                    invert: false,
                },
                parametric_member(),
            ]));
        }
        blended
    }

    #[test]
    fn a_parametric_only_mask_is_exempt_from_the_geometry_gates() {
        let lookup = table(vec![
            Arc::new(FakeScale::new("mod_a", 1, 1)),
            Arc::new(FakeScale::new("mod_lens", 1, 1).with_distort()),
        ]);
        // Parametric members read pixels, not coordinates: no geometry gate
        // even after a point-moving module.
        build_chain(
            &lookup,
            &[node("mod_lens"), parametric_masked_node("mod_a")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .expect("a parametric-only mask is exempt behind a distorter");
        // Nor on the distorting module itself.
        build_chain(
            &lookup,
            &[parametric_masked_node("mod_lens")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .expect("a parametric-only mask is exempt on a distorter");
        // One drawn member in the group restores the gate.
        let err = build_chain(
            &lookup,
            &[node("mod_lens"), mixed_masked_node("mod_a")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(
            matches!(err, ChainError::MaskGeometry { ref id, ref distorter }
                if id == "mod_a" && distorter == "mod_lens"),
            "{err}"
        );
        let err = build_chain(
            &lookup,
            &[mixed_masked_node("mod_lens")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap_err();
        assert!(
            matches!(err, ChainError::MaskGeometry { ref id, .. } if id == "mod_lens"),
            "{err}"
        );
    }

    #[test]
    fn multi_index_is_carried_and_closure_lookup_works() {
        let module: Arc<dyn lightamer_iop_traits::IopModule> =
            Arc::new(FakeScale::new("mod_up", 1, 1));
        let chain = build_chain(
            &|id: &str| {
                if id == "mod_up" {
                    Some(module.clone())
                } else {
                    None
                }
            },
            &[PipeNode {
                id: "mod_up".to_owned(),
                multi: 3,
                params: no_params(),
                blend: None,
            }],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        assert_eq!((chain[0].id.as_str(), chain[0].multi), ("mod_up", 3));
        let boxed: Box<dyn std::error::Error> = Box::new(ChainError::UnknownModule("x".to_owned()));
        assert!(boxed.to_string().contains("unknown module"));
    }
    /// Geometry-only finalscale stand-in: `roi_in` consumes the output
    /// scale and resets to 1.0, `roi_out` shifts `x` by `shift` (0 for the
    /// faithful identity; upstream has no `modify_roi_out`).
    struct FakeFinal {
        shift: i32,
    }

    impl FakeFinal {
        fn new(shift: i32) -> Self {
            Self { shift }
        }
    }

    impl lightamer_iop_traits::IopModule for FakeFinal {
        fn desc(&self) -> &lightamer_iop_traits::ModuleDesc {
            use std::sync::LazyLock;
            static DESC: LazyLock<lightamer_iop_traits::ModuleDesc> = LazyLock::new(|| {
                lightamer_iop_traits::ModuleDesc::stub(
                    "fake_final",
                    lightamer_iop_traits::OrderKey {
                        priority: 69.4,
                        tie: 88,
                    },
                    lightamer_iop_traits::OrderKey {
                        priority: 69.5,
                        tie: 88,
                    },
                )
            });
            &DESC
        }

        fn commit(
            &self,
            _params: &serde_json::Map<String, serde_json::Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: PipeKind,
        ) -> Result<lightamer_iop_traits::CommitData, lightamer_iop_traits::PipeError> {
            Ok(Arc::new(()))
        }

        fn roi_out(
            &self,
            _data: &lightamer_iop_traits::CommitData,
            rin: lightamer_iop_traits::Roi,
        ) -> lightamer_iop_traits::Roi {
            lightamer_iop_traits::Roi::new(
                rin.x + self.shift,
                rin.y,
                rin.width,
                rin.height,
                rin.scale,
            )
        }

        fn roi_in(
            &self,
            _data: &lightamer_iop_traits::CommitData,
            rout: lightamer_iop_traits::Roi,
            _ctx: lightamer_iop_traits::RoiCtx,
        ) -> lightamer_iop_traits::Roi {
            lightamer_iop_traits::Roi::new(
                (rout.x as f32 / rout.scale) as i32,
                (rout.y as f32 / rout.scale) as i32,
                (rout.width as f32 / rout.scale).ceil() as i32,
                (rout.height as f32 / rout.scale).ceil() as i32,
                1.0,
            )
        }
        fn process(
            &self,
            _data: &lightamer_iop_traits::CommitData,
            _input: &lightamer_iop_traits::Plane<'_>,
            _output: &mut lightamer_iop_traits::PlaneMut<'_>,
            _rin: lightamer_iop_traits::Roi,
            _rout: lightamer_iop_traits::Roi,
            _state: &mut PipeState,
        ) -> Result<(), lightamer_iop_traits::PipeError> {
            Err(lightamer_iop_traits::PipeError::Backend(
                "geometry-only fake never processes".to_owned(),
            ))
        }
    }

    #[test]
    fn scale_consuming_node_records_identity_row() {
        let lookup = table(vec![
            Arc::new(lightamer_testkit::IdentityModule::new()),
            Arc::new(FakeFinal::new(0)),
        ]);
        let chain = build_chain(
            &lookup,
            &[node("test_identity"), node("fake_final")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        // Shift 0: the row echoes the base at both nodes.
        let dims = dims_of(&chain);
        assert_eq!(dims.len(), 2);
        for dim in &dims {
            assert_eq!(dim.buf_in, frame());
            assert_eq!(dim.buf_out, frame());
        }
        for scale in [0.5, 1.5] {
            let final_out = GeomRoi::new(0, 0, 64, 48, scale).unwrap();
            let geos = forward(&chain, &final_out, &dims).unwrap();
            assert_eq!(geos[1].output.scale.to_bits(), scale.to_bits());
            assert_eq!(geos[1].input.scale.to_bits(), 1.0f32.to_bits());
            assert_eq!(geos[0].input, geos[0].output);
        }
    }

    #[test]
    fn shifted_roi_out_propagates_through_dimensions_row() {
        // A scale change plus a shifting `roi_out`: the row records the
        // shift's propagation (data, not an assertion) instead of refusing.
        let lookup = table(vec![Arc::new(FakeFinal::new(4))]);
        let chain = build_chain(
            &lookup,
            &[node("fake_final")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let base = geom(0, 0, 64, 64);
        let dims = dimensions(&chain, &base).unwrap();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].buf_in, base);
        assert_eq!(dims[0].buf_out, GeomRoi::new(4, 0, 64, 64, 1.0).unwrap());
        let final_out = GeomRoi::new(0, 0, 64, 64, 0.5).unwrap();
        let geos = forward(&chain, &final_out, &dims).unwrap();
        assert_ne!(
            geos[0].input.scale.to_bits(),
            geos[0].output.scale.to_bits()
        );
    }

    #[test]
    fn dimensions_row_echoes_identity_chains() {
        let lookup = table(vec![
            Arc::new(lightamer_testkit::IdentityModule::new()),
            Arc::new(FakeScale::new("mod_b", 1, 1)),
        ]);
        let chain = build_chain(
            &lookup,
            &[node("test_identity"), node("mod_b")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let base = geom(0, 0, 400, 400);
        let dims = dimensions(&chain, &base).unwrap();
        assert_eq!(dims.len(), 2);
        for dim in &dims {
            assert_eq!(dim.buf_in, base);
            assert_eq!(dim.buf_out, base);
        }
    }

    #[test]
    fn dimensions_row_scales_down_the_list() {
        let lookup = table(vec![Arc::new(FakeScale::new("mod_up", 2, 1))]);
        let chain = build_chain(
            &lookup,
            &[node("mod_up")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let base = geom(0, 0, 100, 100);
        let dims = dimensions(&chain, &base).unwrap();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].buf_in, base);
        assert_eq!(dims[0].buf_out, geom(0, 0, 200, 200));
    }

    #[test]
    fn dimensions_row_records_crop_margins() {
        let lookup = table(vec![Arc::new(FakeCrop::new("mod_crop", 10, 6, 20, 12))]);
        let chain = build_chain(
            &lookup,
            &[node("mod_crop")],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        // `roi_out` undoes the offset and the margins: (0,0,400,400) reads
        // (-10,-6,380,388) back. Negative origins are legal records.
        let base = geom(0, 0, 400, 400);
        let dims = dimensions(&chain, &base).unwrap();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].buf_in, base);
        assert_eq!(
            dims[0].buf_out,
            GeomRoi::new(-10, -6, 380, 388, 1.0).unwrap()
        );
    }

    #[test]
    fn dimensions_row_of_an_empty_chain_is_empty() {
        let lookup = table(vec![]);
        let chain = build_chain(
            &lookup,
            &[],
            &image(),
            &mut PipeState::from_image(&image()),
            PipeKind::Full,
        )
        .unwrap();
        let dims = dimensions(&chain, &frame()).unwrap();
        assert_eq!(dims, [] as [BufGeometry; 0]);
    }

    #[test]
    fn format_mirrors_round_trip() {
        use super::{format_from_wire, format_to_wire};
        use lightamer_raster::PixelFormat as RasterFormat;

        for format in [
            RasterFormat::RgbaF32Premul,
            RasterFormat::RgbaU8,
            RasterFormat::RgbaU16,
            RasterFormat::MonoF32,
        ] {
            assert_eq!(format_from_wire(format_to_wire(format)), format);
        }
    }

    #[test]
    fn final_frame_reorigins_to_render_coordinates() {
        let lookup = table(vec![Arc::new(FakeCrop::new("mod_crop", 0, 0, 100, 100))]);
        let base = geom(10, 20, 400, 400);
        let end = super::final_frame_for(
            &lookup,
            &[node("mod_crop")],
            &image(),
            PipeKind::Full,
            &base,
        )
        .unwrap();
        assert_eq!(end, geom(0, 0, 300, 300));
        let empty = super::final_frame_for(&lookup, &[], &image(), PipeKind::Full, &base).unwrap();
        assert_eq!(empty, geom(0, 0, 400, 400));
    }
}
