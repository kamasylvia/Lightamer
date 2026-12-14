// SPDX-License-Identifier: GPL-3.0-or-later
//! Execution: running a committed chain into an output plane.
//!
//! [`Pipe`] is one pipe instance (see [`PipeKind`]):
//! it holds the memory budget and the plane cache across renders.
//! [`Pipe::render`] runs the darktable main-flow shape
//! (`_dev_pixelpipe_process_rec`, `src/develop/pixelpipe_hb.c:2323-2480` for
//! the cache-first recursion plus `:2575-2600` for the
//! `modify_roi_in`/recurse/process order), minus what B1-b does not have yet
//! (no decode leg — the caller hands in the input plane; no colorspace
//! transforms — a non-empty [`ColorPlan`] is a typed
//! error; no `OpenCL`, blending, masks, or histograms):
//!
//! build the chain and commit → push geometry forward (check it backward) →
//! refuse oversized frames before allocating anything → negotiate formats
//! (plan only) → per node: peek the cache (hit: reuse the plane, no `process`
//! call, no realloc); miss: decide whole-frame vs tiled, make room by
//! evicting unhit entries oldest-first, allocate the output plane, run
//! `process` once (or once per tile), insert the finished plane at once. A
//! cancelled or failed run keeps every completed plane (content-determined
//! keys stay valid); only a node that never finished leaves nothing behind.
//!
//! Tiles run serially in B1-b (tile-level parallelism is future work); rows
//! inside one `process` call parallelize through
//! [`par_map_rows`](lightamer_iop_traits::par_map_rows). Tiled execution
//! follows `_default_process_tiling_ptp` (`src/develop/tiling.c:690-806`):
//! one reusable input/output scratch pair, per-tile input copied out of the
//! full upstream plane (overlap included, frame-clamped), `process` per tile,
//! then only the good part (leading overlap trimmed) copied back.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use lightamer_color::profile::{BuiltinProfile, LUT_SAMPLES, Profile, builtin_profile};
use lightamer_color::transform::{LabConverter, LabDirection};
use lightamer_geom::Roi as GeomRoi;
use lightamer_iop_traits::{
    ColorSpace, ImageInfo, ModuleFlags, PipeError, PipeState, PixelFormat as WireFormat, Plane,
    PlaneMut, RenderNotice, RoiCtx as WireCtx, StatsNeeds, WorkProfile,
};
use lightamer_raster::{Frame, FrameExtent, PixelFormat};
use lightamer_sysmem::Budget;

use super::budgeted::{BudgetedError, SharedFrame, alloc_shared};
use super::cache::{PlaneCache, chain_keys_with_image};
use super::chain::{
    ChainError, ChainSpace, CommittedNode, ModuleLookup, NodeGeometry, PipeNode, build_chain,
    dimensions, format_from_wire, format_to_wire, forward, to_wire,
};
use super::kinds::{PipeKind, quota, quota_for, singlebuffer_floor, system_physical_memory};
use super::negotiate::{ColorPlan, negotiate as negotiate_plan};
use super::stream::StreamRefusal;
use super::tiling::{Tile, TileGrid, TileMode, TilingDecision, decide, decide_roi};

/// What one node did in the latest render: cache hit or recompute, how many
/// `process` calls it took, and how long they took. The engine copies these
/// into its per-render record for demos and tests; `millis` is wall time on
/// the calling thread (0.0 for hits, which call nothing).
#[derive(Debug, Clone)]
pub struct NodeReport {
    /// Module id.
    pub id: String,
    /// Multi-instance index.
    pub multi: u32,
    /// Whether the output plane came from the cache (`process` not called).
    pub hit: bool,
    /// `process` calls for this node (0 on a hit, 1 untiled, tile count tiled).
    pub process_calls: u32,
    /// Milliseconds spent running this node (0.0 on a hit).
    pub millis: f64,
    /// Typed remarks this node rendered with (substitutions the caller
    /// should know about). Commit-derived, so hits report them too.
    pub notices: Vec<RenderNotice>,
}

impl NodeReport {
    fn for_node(node: &CommittedNode, hit: bool, process_calls: u32, millis: f64) -> Self {
        Self {
            id: node.id.clone(),
            multi: node.multi,
            hit,
            process_calls,
            millis,
            notices: node.module.notices(&node.data),
        }
    }
}
/// One pipe instance: a budget and a plane cache shared across renders.
///
/// The budget cap, cache slots, and single-tile floor come from the kind's
/// quota ([`quota_for`]); the constructor reads live
/// physical memory, the test constructor takes explicit numbers.
#[derive(Debug)]
pub struct Pipe {
    kind: PipeKind,
    budget: Arc<Budget>,
    floor: u64,
    cache: PlaneCache,
    last_trace: Vec<NodeReport>,
}

/// What one render needs. The caller defines `input_id` (any change to the
/// decoded input changes it, e.g. image id mixed with a decode generation)
/// and passes the process version as a plain integer, so the pipeline never
/// depends on the history model's types.
pub struct RenderRequest<'a, L: ModuleLookup + ?Sized> {
    /// Nodes in execution order.
    pub nodes: &'a [PipeNode],
    /// Where committed modules come from, by id.
    pub lookup: &'a L,
    /// Decoded-image facts for `commit`.
    pub image: &'a ImageInfo,
    /// Caller-built input plane (decoding is B2; B1-b renders from this).
    pub input: &'a Frame,
    /// Caller-defined input identity (image id mixed with decode generation).
    pub input_id: u64,
    /// Process version, as a plain integer (mirrors history's `u32`).
    pub process: u32,
    /// Wanted final output region.
    pub final_out: GeomRoi,
    /// Cancellation probe, consulted between nodes and between tiles.
    pub cancel: &'a dyn Fn() -> bool,
}

impl<L: ModuleLookup + ?Sized> fmt::Debug for RenderRequest<'_, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenderRequest")
            .field("nodes", &self.nodes)
            .field("image", &self.image)
            .field("input", &self.input)
            .field("input_id", &self.input_id)
            .field("process", &self.process)
            .field("final_out", &self.final_out)
            .finish_non_exhaustive()
    }
}

/// A rendered output plane: an [`Arc`] over a budget-paired frame.
///
/// Cloning shares the plane (no copy, no realloc); the budget bytes return
/// when the last holder — cache entry or output — drops.
#[derive(Debug, Clone)]
pub struct OutputFrame {
    inner: Arc<SharedFrame>,
}

impl OutputFrame {
    /// The output pixels.
    #[must_use]
    pub fn frame(&self) -> &Frame {
        &self.inner.frame
    }

    /// Budget bytes this output holds.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.inner.bytes()
    }
}

/// Why a render failed. Every path is typed and human-readable; no path
/// panics. A failure returns every transient byte and caches no partial
/// plane; planes of nodes that already finished stay cached under their
/// content-determined keys.
#[derive(Debug)]
pub enum RenderError {
    /// Chain building or geometry failed (unknown module, refused commit,
    /// bad region).
    Chain(ChainError),
    /// The format plan needs a conversion this wave cannot run (B5).
    ColorGap {
        /// Index of the node whose output would convert.
        after: usize,
        /// That node's output space.
        from: ColorSpace,
        /// The next node's input space.
        to: ColorSpace,
    },
    /// A module's `process` failed, whole-frame (`tile` none) or tiled.
    Node {
        /// Module id.
        id: String,
        /// Tile position for tiled runs.
        tile: Option<(u32, u32)>,
        /// What the module reported.
        source: PipeError,
    },
    /// The budget refused a plane this run needs.
    OutOfBudget {
        /// Which plane, and the budget numbers.
        detail: String,
    },
    /// One node's footprint (its charged planes plus the tiling scratch
    /// reserve) exceeds this pipe's budget. The run refuses before
    /// allocating anything, so the budget and the cache sit exactly as found.
    FrameTooLarge {
        /// Index of the first node that does not fit.
        node: usize,
        /// That node's footprint in bytes.
        need_bytes: u64,
        /// This pipe's budget in bytes.
        budget_bytes: u64,
    },
    /// A frame or plane would not build (shapes the geometry made
    /// unbuildable, or bytes that overflow `u64`).
    Frame {
        /// What would not build.
        detail: String,
    },
    /// The caller's input plane does not cover the chain's first input.
    InputMismatch {
        /// Expected vs handed-in extents.
        detail: String,
    },
    /// The cancel probe fired between nodes or between tiles.
    Cancelled,
    /// Streaming refused before allocating anything: one module cannot
    /// stream. The budget and the cache sit exactly as found.
    StreamRefused {
        /// Module id.
        id: String,
        /// Why it cannot stream.
        reason: StreamRefusal,
    },
    /// Streaming output assembly failed (spill file, byte limit, piece shape).
    Spill {
        /// What failed.
        detail: String,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::Chain(source) => write!(f, "render chain: {source}"),
            RenderError::ColorGap { after, from, to } => write!(
                f,
                "render needs a colorspace conversion after node {after} ({from:?} to {to:?}); conversions land in B5"
            ),
            RenderError::Node { id, tile, source } => match tile {
                Some((tx, ty)) => write!(f, "render node '{id}' tile ({tx},{ty}): {source}"),
                None => write!(f, "render node '{id}': {source}"),
            },
            RenderError::OutOfBudget { detail } => write!(f, "render out of budget: {detail}"),
            RenderError::FrameTooLarge {
                node,
                need_bytes,
                budget_bytes,
            } => write!(
                f,
                "render frame too large: node {node} needs {need_bytes} bytes (its planes plus the tiling scratch reserve) over the {budget_bytes}-byte budget; shrink the frame or grow the budget"
            ),
            RenderError::Frame { detail } => write!(f, "render frame: {detail}"),
            RenderError::InputMismatch { detail } => write!(f, "render input: {detail}"),
            RenderError::Cancelled => write!(f, "render cancelled"),
            RenderError::StreamRefused { id, reason } => {
                write!(f, "streaming refused module '{id}': {reason}")
            }
            RenderError::Spill { detail } => write!(f, "streaming spill: {detail}"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RenderError::Chain(source) => Some(source),
            RenderError::Node { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Pipe {
    /// Builds one pipe instance of `kind`, deriving its budget, cache slots,
    /// and single-tile floor from live physical memory.
    ///
    /// # Errors
    ///
    /// [`std::io::Error`] when physical memory is unreadable; the caller
    /// falls back to [`Pipe::with_budget_and_floor`] with a conservative
    /// constant then.
    pub fn new(kind: PipeKind) -> Result<Self, std::io::Error> {
        let total = system_physical_memory()?;
        let quota = quota_for(kind, total);
        Ok(Self::with_budget_and_floor(
            kind,
            quota.memory_budget,
            singlebuffer_floor(kind, total),
        ))
    }

    /// Builds one pipe instance with an explicit budget and single-tile
    /// floor (tests and callers that manage memory themselves). Cache slots
    /// still come from the kind's quota. The cache keeps at most half the
    /// budget in bytes, so a re-render's working set always has room beside
    /// a full cache; a plane bigger than that half is never cached (the
    /// render that made it still succeeds).
    #[must_use]
    pub fn with_budget_and_floor(kind: PipeKind, memory_budget: u64, floor: u64) -> Self {
        Self {
            kind,
            budget: Arc::new(Budget::new(memory_budget)),
            floor,
            cache: PlaneCache::new(quota(kind).cache_slots, memory_budget / 2),
            last_trace: Vec::new(),
        }
    }

    /// This pipe's kind.
    #[must_use]
    pub fn kind(&self) -> PipeKind {
        self.kind
    }

    /// This pipe's budget (live bytes are observable for tests).
    #[must_use]
    pub fn budget(&self) -> &Arc<Budget> {
        &self.budget
    }

    /// Cached planes currently held.
    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Drops every cached plane.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Per-node report of the latest render on this pipe, in execution order.
    /// A hit reports `process_calls: 0`; a completed miss reports how many
    /// `process` calls it took and how long they took. A cancelled or failed
    /// run leaves the prefix it completed (a node that never finished leaves
    /// no entry); an empty chain leaves nothing.
    #[must_use]
    pub fn last_trace(&self) -> &[NodeReport] {
        &self.last_trace
    }

    /// Allocates one streaming scratch or sink plane of `format`, evicting
    /// unhit cache entries oldest-first until it fits. The protected set
    /// stays empty: streaming never peeks the cache, so no entry is a live
    /// input.
    pub(crate) fn stream_alloc(
        &mut self,
        extent: FrameExtent,
        format: PixelFormat,
        why: &str,
    ) -> Result<SharedFrame, RenderError> {
        alloc_room(
            &self.budget,
            &mut self.cache,
            &HashSet::new(),
            extent,
            format,
            why,
        )
    }

    /// Replaces the last-trace report (streaming writes node totals on every
    /// exit, including cancel and failure).
    pub(crate) fn set_last_trace(&mut self, trace: Vec<NodeReport>) {
        self.last_trace = trace;
    }

    /// Largest uniform frame this pipe renders: `(budget − 2 × floor) / 2`,
    /// saturating at zero.
    ///
    /// One node holds its input and output together (two frames); the
    /// `2 × floor` reserve margins a tiled node's scratch pair at the
    /// per-node form (node 0 needs its output plus the base crop, later
    /// nodes input + output, each plus the reserve) and refuses the run as
    /// [`RenderError::FrameTooLarge`] before allocating anything. A tiled
    /// node whose tiles exceed the reserve can still refuse mid-run
    /// ([`RenderError::OutOfBudget`]); both errors return every transient
    /// byte and cache no partial plane.
    #[must_use]
    pub fn max_frame_bytes(&self) -> u64 {
        self.budget
            .cap()
            .saturating_sub(self.floor.saturating_mul(2))
            / 2
    }

    /// Runs `req` into an output plane.
    ///
    /// Order: commit → dimensions row → forward geometry → base buffer →
    /// footprint check ([`RenderError::FrameTooLarge`] before anything
    /// allocates) → format plan (any conversion step is
    /// [`RenderError::ColorGap`]) → per node: cache peek (hit: reuse, no
    /// `process`, no realloc), else whole-input statistics prep for
    /// `WholeImage` nodes, tiling decision, make room, and one `process` run
    /// whole-frame or per tile, inserted at once. Cancel is consulted before
    /// every node and every tile; cancel or any error drops the run's
    /// transients (budget back) and keeps every completed plane cached —
    /// never a partial one.
    ///
    /// # Errors
    ///
    /// [`RenderError`] for every failure above; see its variants.
    pub fn render<L: ModuleLookup>(
        &mut self,
        req: &RenderRequest<'_, L>,
    ) -> Result<OutputFrame, RenderError> {
        self.render_inner(req)
    }

    #[expect(clippy::too_many_lines)] // one render pass (commit, geometry, footprints, per-node loop); splitting would scatter the cache/budget state
    fn render_inner<L: ModuleLookup>(
        &mut self,
        req: &RenderRequest<'_, L>,
    ) -> Result<OutputFrame, RenderError> {
        if (req.cancel)() {
            return Err(RenderError::Cancelled);
        }
        self.last_trace.clear();
        let mut state = PipeState::from_image(req.image);
        let chain = build_chain(req.lookup, req.nodes, req.image, &mut state, self.kind)
            .map_err(RenderError::Chain)?;
        if chain.is_empty() {
            return self.render_empty(req);
        }
        let input_wire = format_to_wire(req.input.format());
        let base = base_roi(req.input.extent())?;
        let dims = dimensions(&chain, &base).map_err(RenderError::Chain)?;
        let geos = forward(&chain, &req.final_out, &dims).map_err(RenderError::Chain)?;
        let first = geos
            .first()
            .ok_or(RenderError::Chain(ChainError::LengthMismatch {
                chain: chain.len(),
                geos: 0,
            }))?;
        // Base buffer (upstream's recursion base case, `pixelpipe_hb.c:2418-2476`):
        // the head node's input region is data, not an assertion — the run
        // crops the caller's frame down to it (zero-filling what the frame
        // does not cover) instead of demanding an exact fit.
        if first.input.scale.to_bits() != 1.0f32.to_bits() {
            let head = chain.first().ok_or_else(|| RenderError::Frame {
                detail: "internal: a non-empty chain rendered no head node".to_owned(),
            })?;
            return Err(RenderError::InputMismatch {
                detail: format!(
                    "node '{}' needs its input at scale {}, the pipe input is scale 1.0 (clip&zoom is not ported)",
                    head.id, first.input.scale,
                ),
            });
        }
        let want_base = geo_extent(&first.input)?;
        let base_bytes = if req.input.extent() == want_base {
            None
        } else {
            Some(extent_bytes(
                &want_base,
                format_from_wire(input_wire).bytes_per_pixel(),
            )?)
        };
        // One converter for the whole run, built from the working profile
        // the commits published (never per tile).
        let converter = work_converter(&state.work_profile);
        let convert_before =
            plan_conversions(&negotiate_plan(&chain), chain.len(), converter.as_ref())?;
        let keys = chain_keys_with_image(
            self.kind,
            req.input_id,
            req.process,
            req.image,
            req.nodes,
            &geos,
        );

        // Footprints before work: a frame no budget this size can host
        // refuses here, typed, with nothing allocated and nothing cached.
        check_footprints(
            self.budget.cap(),
            self.floor,
            &chain,
            &geos,
            input_wire,
            base_bytes,
        )?;
        // The roi fit's Nelder-Mead normalizer is the pipe input buffer size
        // (`piece->iwidth/iheight`, `pipe->iwidth/iheight` upstream), not the
        // decoded image or the node's own region.
        let pipe_input_w = i32::try_from(req.input.extent().width).ok();
        let pipe_input_h = i32::try_from(req.input.extent().height).ok();
        // Base crop, now that the footprints cleared it: budgeted, dropped
        // right after node 0 consumes it (never cached).
        let mut base_plane = if base_bytes.is_some() {
            Some(crop_base(
                &self.budget,
                &mut self.cache,
                req.input,
                &want_base,
                format_from_wire(input_wire),
            )?)
        } else {
            None
        };

        // The loader crop mask coordinates shift through (upstream rawprepare
        // is the chain's first transform module; this pipe models the crop in
        // the decoder, so it has no node here).
        let crop = req
            .image
            .raw
            .as_ref()
            .map_or((0, 0), |raw| (raw.crop_x, raw.crop_y));
        let mut prev: Option<Arc<SharedFrame>> = None;
        let mut protected: HashSet<u64> = HashSet::new();
        // Running input format: node 0 reads the caller's frame (or the base
        // crop when the head region is a sub-frame), later nodes read the
        // previous node's output. Advanced on hits and misses alike.
        let mut in_wire = input_wire;
        for (index, (((node, geo), dim), key)) in chain
            .iter()
            .zip(geos.iter())
            .zip(dims.iter())
            .zip(keys.iter())
            .enumerate()
        {
            if (req.cancel)() {
                return Err(RenderError::Cancelled);
            }
            let want = geo_extent(&geo.output)?;
            let out_wire = node.module.output_format(in_wire);
            let out_format = format_from_wire(out_wire);
            if let Some(hit) = self.cache.peek(*key) {
                // A key collision with different geometry recomputes (never a
                // wrong plane): upstream invalidates size-mismatched cachelines
                // the same way (`pixelpipe_cache.c`, `_get_by_hash`). A format
                // mismatch recomputes for the same reason.
                if hit.plane.frame.extent() == want && hit.plane.frame.format() == out_format {
                    self.cache.touch(*key);
                    protected.insert(*key);
                    self.last_trace
                        .push(NodeReport::for_node(node, true, 0, 0.0));
                    // The plane resumes with the state its run left behind.
                    state = hit.state.clone();
                    prev = Some(hit.plane);
                    in_wire = out_wire;
                    if index == 0 {
                        base_plane = None;
                    }
                    continue;
                }
            }
            // A drawn mask's coordinates ride the point transform chain of
            // the modules up to this one, itself included
            // (`DT_DEV_TRANSFORM_DIR_BACK_INCL`); a parametric member reads
            // pixels, not coordinates, so only drawn groups build it. The
            // identity is a ZST: nodes without a drawn mask pay nothing.
            let drawn = node
                .blend
                .as_ref()
                .and_then(|blend| blend.mask.as_ref())
                .is_some_and(crate::chain::has_drawn_members);
            let chain_space = drawn.then(|| {
                let (prefix, _) = chain.split_at(index + 1);
                let (row, _) = dims.split_at(index + 1);
                ChainSpace::new(prefix, row, crop.0, crop.1)
            });
            let points_space: &dyn lightamer_blend::MaskSpace = match &chain_space {
                Some(space) => space,
                None => &lightamer_blend::IdentitySpace,
            };
            let input: &Frame = match prev.as_ref() {
                Some(upstream) => &upstream.frame,
                None => base_plane.as_ref().map_or(req.input, |plane| &plane.frame),
            };
            // The node reads the descriptor of the buffer it is given, like
            // `output_format` feeding `pipe->dsc` (`pixelpipe_hb.c:2006`).
            state.set_input(in_wire);
            if node.module.stats() == StatsNeeds::WholeImage && !req.input.extent().is_empty() {
                // Whole-chain-input statistics, once per run on a miss: the
                // module seals them into its own commit product, so the run
                // below still processes band by band. `state` here carries
                // prior nodes' processing mutations; the streaming entry
                // instead feeds the pristine commit state. The hook reads
                // commit-stable publications only (see its docs), which both
                // values carry verbatim, so the two entries agree.
                let full = whole_plane(req.input, input_wire, &node.id)?;
                node.module
                    .prepare_full_stats(&node.data, &full, req.image, &state)
                    .map_err(|source| RenderError::Node {
                        id: node.id.clone(),
                        tile: None,
                        source,
                    })?;
            }
            let convert = convert_before.get(index).copied().flatten();
            // Tiling needs the module's blessing first (`_piece_may_tile`,
            // `src/develop/pixelpipe_hb.c:1496-1501`): only a node carrying
            // `ModuleFlags::TILING` (upstream `IOP_FLAGS_ALLOW_TILING`,
            // `src/develop/imageop.c:2549-2551`) enters the budget decision.
            // The detail-mask half of `_piece_may_tile` has no counterpart
            // here (no detail masks), and `commit_params` legs that switch
            // tiling off per mode (e.g. highlights opposed/segments) live
            // inside the module's whole-frame gate instead.
            let may_tile = node
                .module
                .desc()
                .flags
                .is_some_and(|flags| flags.contains(ModuleFlags::TILING));
            let mut treq =
                node.module
                    .tiling(&node.data, &to_wire(&geo.input), &to_wire(&geo.output));
            if convert.is_some() && may_tile {
                // A whole-frame run needs one more full plane for the
                // converted copy (the upstream plane is never mutated), so
                // big frames route to the tiled path, where the conversion
                // happens in the tile scratch.
                treq.factor += 1.0;
            }
            let frame_bytes = plane_bytes(&geo.output, out_format.bytes_per_pixel())?;
            let input_bytes = plane_bytes(&geo.input, format_from_wire(in_wire).bytes_per_pixel())?;
            // darktable dispatches ptp-vs-roi by bitwise roi equality or the
            // module's `TILING_FULL_ROI` flag (`tiling.c:1187`).
            let same_bits = geo.input.x == geo.output.x
                && geo.input.y == geo.output.y
                && geo.input.width == geo.output.width
                && geo.input.height == geo.output.height
                && geo.input.scale.to_bits() == geo.output.scale.to_bits();
            let use_roi = !same_bits || node.module.flags().contains(ModuleFlags::TILING_FULL_ROI);
            let decision = if !may_tile {
                TilingDecision::NoTiling
            } else if use_roi {
                match (pipe_input_w, pipe_input_h) {
                    (Some(w), Some(h)) => {
                        let ctx = WireCtx::new(to_wire(&dim.buf_in), to_wire(&dim.buf_out));
                        decide_roi(
                            &treq,
                            &geo.input,
                            &geo.output,
                            input_bytes,
                            frame_bytes,
                            self.budget.cap(),
                            self.floor,
                            w,
                            h,
                            |rout| node.module.roi_in(&node.data, rout, ctx),
                        )
                    }
                    _ => TilingDecision::NoTiling,
                }
            } else {
                decide(
                    &treq,
                    &geo.input,
                    &geo.output,
                    frame_bytes,
                    self.budget.cap(),
                    self.floor,
                )
            };
            // The node's full-frame input anchor (`piece->buf_in`, the
            // dimensions row record): flip measures its mirror axes and input
            // regions against it, so it must be the row's value, never the
            // render's own region (a rawprepare crop sits between them).
            state.buf_in = to_wire(&dim.buf_in);
            let started = Instant::now();
            let (plane, process_calls) = match decision {
                TilingDecision::NoTiling => {
                    let plane = run_untiled(
                        &self.budget,
                        &mut self.cache,
                        &protected,
                        node,
                        geo,
                        input,
                        format_from_wire(in_wire),
                        out_format,
                        &mut state,
                        convert,
                        converter.as_ref(),
                        req.image,
                        points_space,
                    )?;
                    (plane, 1)
                }
                TilingDecision::Tiled(grid) => run_tiled(
                    &self.budget,
                    &mut self.cache,
                    &protected,
                    node,
                    geo,
                    &grid,
                    input,
                    req.cancel,
                    format_from_wire(in_wire),
                    out_format,
                    &mut state,
                    convert,
                    converter.as_ref(),
                    req.image,
                    points_space,
                )?,
            };
            self.last_trace.push(NodeReport::for_node(
                node,
                false,
                process_calls,
                started.elapsed().as_secs_f64() * 1000.0,
            ));
            let plane = Arc::new(plane);
            // The plane is complete, so it lands in the cache at once with the
            // state the node left: the next node (or the next render) reuses
            // both, and a later cancel or failure keeps them. `false` = no
            // room: the render still succeeds, uncached.
            let _ = self.cache.insert(*key, Arc::clone(&plane), state.clone());
            prev = Some(plane);
            in_wire = out_wire;
            if index == 0 {
                base_plane = None;
            }
        }
        // Upstream entries land most-recently-used (B1-b rule): a downstream
        // edit reuses them while the reverse never holds. Keys refused or
        // evicted mid-run are simply unknown here and ignored.
        for key in keys.iter().rev() {
            self.cache.touch(*key);
        }
        let Some(last) = prev else {
            return Err(RenderError::Frame {
                detail: "internal: a non-empty chain rendered no plane".to_owned(),
            });
        };
        Ok(OutputFrame { inner: last })
    }

    /// An empty chain copies the input plane (which must already sit at the
    /// wanted region: no module can reshape it). Uncached by design.
    fn render_empty<L: ModuleLookup>(
        &mut self,
        req: &RenderRequest<'_, L>,
    ) -> Result<OutputFrame, RenderError> {
        let want = geo_extent(&req.final_out)?;
        if req.input.extent() != want {
            return Err(RenderError::InputMismatch {
                detail: format!(
                    "empty chain needs input at {want:?}, caller gave {:?}",
                    req.input.extent()
                ),
            });
        }
        let protected = HashSet::new();
        let mut out = alloc_room(
            &self.budget,
            &mut self.cache,
            &protected,
            want,
            req.input.format(),
            "empty chain",
        )?;
        out.frame
            .copy_from(req.input)
            .map_err(|err| RenderError::Frame {
                detail: format!("empty chain cannot copy its input: {err}"),
            })?;
        Ok(OutputFrame {
            inner: Arc::new(out),
        })
    }
}

/// Geometry rect to frame extent (rois are validated non-negative, so the
/// conversion only guards the impossible).
pub(crate) fn geo_extent(roi: &GeomRoi) -> Result<FrameExtent, RenderError> {
    let width = u32::try_from(roi.width).map_err(|_| RenderError::Frame {
        detail: format!("region width {} is not a frame width", roi.width),
    })?;
    let height = u32::try_from(roi.height).map_err(|_| RenderError::Frame {
        detail: format!("region height {} is not a frame height", roi.height),
    })?;
    Ok(FrameExtent::new(roi.x, roi.y, width, height))
}

/// Input extent to dimensions-row base: the whole frame at scale 1.0
/// (upstream's `(0, 0, iwidth, iheight, 1.0f)` in the frame's own origin).
fn base_roi(extent: FrameExtent) -> Result<GeomRoi, RenderError> {
    let width = i32::try_from(extent.width).map_err(|_| RenderError::Frame {
        detail: format!(
            "input width {} does not fit the pipe's regions",
            extent.width
        ),
    })?;
    let height = i32::try_from(extent.height).map_err(|_| RenderError::Frame {
        detail: format!(
            "input height {} does not fit the pipe's regions",
            extent.height
        ),
    })?;
    GeomRoi::new(extent.x, extent.y, width, height, 1.0).map_err(|err| RenderError::Frame {
        detail: format!("input extent is not a region: {err}"),
    })
}

/// Crops the caller's frame down to `want`: upstream's `1:1 copy` base case
/// (`pixelpipe_hb.c:2438-2476`) — the intersection copies over, everything
/// else stays zero (the allocation arrives zeroed). Budgeted through
/// `alloc_room`, so an unaffordable crop refuses typed.
fn crop_base(
    budget: &Arc<Budget>,
    cache: &mut PlaneCache,
    input: &Frame,
    want: &FrameExtent,
    format: PixelFormat,
) -> Result<SharedFrame, RenderError> {
    let mut out = alloc_room(budget, cache, &HashSet::new(), *want, format, "base buffer")?;
    let have = input.extent();
    let fail = |detail: String| RenderError::Frame { detail };
    let x0 = i64::from(want.x).max(i64::from(have.x));
    let y0 = i64::from(want.y).max(i64::from(have.y));
    let x1 = i64::from(want.x)
        .saturating_add(i64::from(want.width))
        .min(i64::from(have.x).saturating_add(i64::from(have.width)));
    let y1 = i64::from(want.y)
        .saturating_add(i64::from(want.height))
        .min(i64::from(have.y).saturating_add(i64::from(have.height)));
    if x1 <= x0 || y1 <= y0 {
        return Ok(out);
    }
    let channels = usize::try_from(format.channel_count())
        .map_err(|_| fail("base crop channels".to_owned()))?;
    let rows = u32::try_from(y1 - y0).map_err(|_| fail("base crop rows".to_owned()))?;
    let src_x =
        usize::try_from(x0 - i64::from(have.x)).map_err(|_| fail("base crop x".to_owned()))?;
    let dst_x =
        usize::try_from(x0 - i64::from(want.x)).map_err(|_| fail("base crop x".to_owned()))?;
    let take = usize::try_from(x1 - x0).map_err(|_| fail("base crop width".to_owned()))?;
    let src_y =
        u32::try_from(y0 - i64::from(have.y)).map_err(|_| fail("base crop y".to_owned()))?;
    let dst_y =
        u32::try_from(y0 - i64::from(want.y)).map_err(|_| fail("base crop y".to_owned()))?;
    for row in 0..rows {
        let src = input
            .row(
                src_y
                    .checked_add(row)
                    .ok_or_else(|| fail("base crop row".to_owned()))?,
            )
            .map_err(|err| fail(format!("base crop source unreadable: {err}")))?;
        let dst = out
            .frame
            .row_mut(
                dst_y
                    .checked_add(row)
                    .ok_or_else(|| fail("base crop row".to_owned()))?,
            )
            .map_err(|err| fail(format!("base crop row unwritable: {err}")))?;
        let src_off = src_x
            .checked_mul(channels)
            .ok_or_else(|| fail("base crop offset".to_owned()))?;
        let dst_off = dst_x
            .checked_mul(channels)
            .ok_or_else(|| fail("base crop offset".to_owned()))?;
        let len = take
            .checked_mul(channels)
            .ok_or_else(|| fail("base crop span".to_owned()))?;
        let src_end = src_off
            .checked_add(len)
            .ok_or_else(|| fail("base crop span".to_owned()))?;
        let dst_end = dst_off
            .checked_add(len)
            .ok_or_else(|| fail("base crop span".to_owned()))?;
        let Some(src_seg) = src.get(src_off..src_end) else {
            return Err(fail("base crop span leaves its row".to_owned()));
        };
        let Some(dst_seg) = dst.get_mut(dst_off..dst_end) else {
            return Err(fail("base crop span leaves its row".to_owned()));
        };
        dst_seg.copy_from_slice(src_seg);
    }
    Ok(out)
}

/// Borrows a whole input frame as one [`Plane`]: the full-chain-input view
/// `prepare_full_stats` reads. Callers skip empty frames first.
pub(crate) fn whole_plane<'a>(
    frame: &'a Frame,
    format: WireFormat,
    node_id: &str,
) -> Result<Plane<'a>, RenderError> {
    Plane::from_slice_channels(
        frame.as_slice(),
        frame.extent().width,
        frame.extent().height,
        frame.row_stride(),
        format.channel_count(),
    )
    .map_err(|err| RenderError::Frame {
        detail: format!("node '{node_id}' full-input plane would not build: {err}"),
    })
}

/// Builds the RGB <-> Lab converter from the working profile a `colorin`
/// commit published (`pipe->work_profile_info`). [`None`] until one is
/// published; a published profile that will not build also yields [`None`],
/// so the caller's plan check keeps refusing the step as [`RenderError::ColorGap`].
pub(crate) fn work_converter(profile: &WorkProfile) -> Option<LabConverter> {
    let builtin = match profile {
        WorkProfile::None => return None,
        WorkProfile::Builtin(kind) => builtin_profile(BuiltinProfile::from_dt_type(*kind)?)?,
        WorkProfile::File(path) => Profile::new_file(&**path).ok()?,
    };
    LabConverter::new(
        &builtin,
        LUT_SAMPLES,
        lightamer_color::profile::Intent::Perceptual,
    )
    .ok()
}

/// Maps each plan step onto the node that consumes the converted plane.
///
/// Only the pixel-local RGB <-> Lab pair is executable; every other space
/// pair (and either pair without a working profile) keeps the typed gap.
pub(crate) fn plan_conversions(
    plan: &ColorPlan,
    chain_len: usize,
    converter: Option<&LabConverter>,
) -> Result<Vec<Option<LabDirection>>, RenderError> {
    let mut before = vec![None; chain_len];
    for step in &plan.steps {
        let direction = match (step.from, step.to) {
            (ColorSpace::Rgb, ColorSpace::Lab) => LabDirection::RgbToLab,
            (ColorSpace::Lab, ColorSpace::Rgb) => LabDirection::LabToRgb,
            _ => {
                return Err(RenderError::ColorGap {
                    after: step.after,
                    from: step.from,
                    to: step.to,
                });
            }
        };
        if converter.is_none() {
            return Err(RenderError::ColorGap {
                after: step.after,
                from: step.from,
                to: step.to,
            });
        }
        let Some(slot) = before.get_mut(step.after.saturating_add(1)) else {
            return Err(RenderError::ColorGap {
                after: step.after,
                from: step.from,
                to: step.to,
            });
        };
        *slot = Some(direction);
    }
    Ok(before)
}

/// Bytes of one full plane at `roi` at `bpp` bytes per pixel.
fn plane_bytes(roi: &GeomRoi, bpp: u64) -> Result<u64, RenderError> {
    let width = u64::try_from(roi.width).map_err(|_| RenderError::Frame {
        detail: format!("region width {} overflows its byte count", roi.width),
    })?;
    let height = u64::try_from(roi.height).map_err(|_| RenderError::Frame {
        detail: format!("region height {} overflows its byte count", roi.height),
    })?;
    width
        .checked_mul(height)
        .and_then(|area| area.checked_mul(bpp))
        .ok_or_else(|| RenderError::Frame {
            detail: format!("region {roi:?} overflows its byte count"),
        })
}

/// Maps a budgeted-allocation failure onto the render error for node `id`.
fn map_budgeted(id: &str, err: BudgetedError) -> RenderError {
    match err {
        BudgetedError::Budget(source) => RenderError::OutOfBudget {
            detail: format!("node '{id}' needs a plane: {source}"),
        },
        BudgetedError::Raster(source) => RenderError::Frame {
            detail: format!("node '{id}' plane would not build: {source}"),
        },
    }
}

/// Refuses runs whose frames no budget this size can host: node 0 charges
/// its output plus the base crop (its input is the caller's uncharged plane,
/// or the crop when the head region is a sub-frame), later nodes charge
/// input + output, and every node margins `2 × floor` for a tiled scratch
/// pair. Each plane counts at its own format's byte size, threaded from
/// `input` through the nodes' `output_format`. Runs before any allocation,
/// so a refusal leaves the budget and the cache exactly as found.
fn check_footprints(
    cap: u64,
    floor: u64,
    chain: &[CommittedNode],
    geos: &[NodeGeometry],
    input: WireFormat,
    base_bytes: Option<u64>,
) -> Result<(), RenderError> {
    let reserve = floor.saturating_mul(2);
    let mut in_wire = input;
    for (index, (node, geo)) in chain.iter().zip(geos.iter()).enumerate() {
        let out_wire = node.module.output_format(in_wire);
        let out = plane_bytes(&geo.output, format_from_wire(out_wire).bytes_per_pixel())?;
        let upstream = if index == 0 {
            base_bytes.unwrap_or(0)
        } else {
            plane_bytes(&geo.input, format_from_wire(in_wire).bytes_per_pixel())?
        };
        let need = upstream.saturating_add(out).saturating_add(reserve);
        if need > cap {
            return Err(RenderError::FrameTooLarge {
                node: index,
                need_bytes: need,
                budget_bytes: cap,
            });
        }
        in_wire = out_wire;
    }
    Ok(())
}

/// Output raster format of a node list: threads `input` through each node's
/// `output_format`. Unknown ids resolve to identity (the pipe reports them
/// as [`ChainError::UnknownModule`] when it builds, so this never invents
/// a second error for them).
#[must_use]
pub fn chain_output_format<L: ModuleLookup>(
    lookup: &L,
    nodes: &[PipeNode],
    input: WireFormat,
) -> PixelFormat {
    let mut format = input;
    for node in nodes {
        if let Some(module) = lookup.lookup(&node.id) {
            format = module.output_format(format);
        }
    }
    format_from_wire(format)
}

/// Allocates one plane, evicting cache entries this run has not hit (oldest
/// first) until it fits. Hit entries are the run's live inputs and never
/// yield; when nothing evictable remains and the plane still does not fit,
/// the budget refusal surfaces typed.
pub(crate) fn alloc_room(
    budget: &Arc<Budget>,
    cache: &mut PlaneCache,
    protected: &HashSet<u64>,
    extent: FrameExtent,
    format: PixelFormat,
    node_id: &str,
) -> Result<SharedFrame, RenderError> {
    match alloc_shared(budget, extent, format) {
        Ok(frame) => Ok(frame),
        Err(BudgetedError::Budget(_)) => {
            let need = extent_bytes(&extent, format.bytes_per_pixel())?;
            while budget.remaining() < need {
                if cache.evict_oldest_except(protected).is_none() {
                    break;
                }
            }
            alloc_shared(budget, extent, format).map_err(|err| map_budgeted(node_id, err))
        }
        Err(err) => Err(map_budgeted(node_id, err)),
    }
}

/// Bytes of one plane at `extent` at `bpp` bytes per pixel.
fn extent_bytes(extent: &FrameExtent, bpp: u64) -> Result<u64, RenderError> {
    extent
        .area_u64()
        .checked_mul(bpp)
        .ok_or_else(|| RenderError::Frame {
            detail: format!("extent {extent:?} overflows its byte count"),
        })
}

/// Checks the upstream plane covers exactly the node's input region.
fn check_input(id: &str, input: &Frame, geo: &NodeGeometry) -> Result<(), RenderError> {
    let want = geo_extent(&geo.input)?;
    if input.extent() != want {
        return Err(RenderError::InputMismatch {
            detail: format!(
                "node '{id}' needs input at {want:?}, upstream gave {:?}",
                input.extent()
            ),
        });
    }
    Ok(())
}
/// Blends a node's output against the face the module actually ate (B14-0).
///
/// Runs once over the whole output region, after `process` (or after tile
/// assembly): upstream's `_piece_wants_blending` leg the same way
/// (`src/develop/pixelpipe_hb.c:2026-2032`). `input` is the converted copy
/// when the chain negotiated one — the same buffer the module read. Faces
/// with different extents or strides are a typed refusal: every BLEND
/// module this wave covers is roi-identity, so this only fires for a future
/// geometry-changing blender.
///
/// `points_space` moves drawn-mask coordinates from the output region to the
/// uncropped input frame (the render's [`ChainSpace`]; the identity when the
/// group has no drawn member, which is all a parametric member needs).
#[expect(clippy::too_many_lines)] // one seam: space gate, face checks, mask rasterize, uniform path
fn apply_blend(
    node: &CommittedNode,
    input: &Frame,
    out: &mut Frame,
    geo: &NodeGeometry,
    image: &ImageInfo,
    points_space: &dyn lightamer_blend::MaskSpace,
) -> Result<(), RenderError> {
    let Some(blend) = &node.blend else {
        return Ok(());
    };
    let fail = |detail: String| RenderError::Frame { detail };
    // Same space match as `build_chain`'s gate: RGB/HSL blend in the working
    // RGB buffer, Lab/LCH in Lab.
    let (space, _) = node.module.colorspaces_for(&node.data);
    let rgb = matches!(space, ColorSpace::Rgb | ColorSpace::Hsl);
    let lab = matches!(space, ColorSpace::Lab | ColorSpace::Lch);
    if !rgb && !lab {
        // Unreachable: `build_chain` refuses these before any pixel runs.
        return Err(fail(format!(
            "node '{}' blends in {space:?}, which B14-0 does not cover",
            node.id
        )));
    }
    if input.format().channel_count() != 4 || out.format().channel_count() != 4 {
        return Err(fail(format!(
            "node '{}' blend needs four-channel faces",
            node.id
        )));
    }
    if input.extent() != out.extent() || input.row_stride() != out.row_stride() {
        return Err(fail(format!(
            "node '{}' blend faces disagree ({:?} vs {:?})",
            node.id,
            input.extent(),
            out.extent()
        )));
    }
    let result = match &blend.mask {
        None => {
            if rgb {
                lightamer_blend::blend_uniform_rgb_mode(
                    input.as_slice(),
                    out.as_mut_slice(),
                    blend.opacity,
                    blend.mode,
                )
            } else {
                lightamer_blend::blend_uniform_lab_mode(
                    input.as_slice(),
                    out.as_mut_slice(),
                    blend.opacity,
                    blend.mode,
                )
            }
        }
        Some(spec) => {
            // A parametric member reads the module's own input / output
            // pixels, not image coordinates, and this wave transcribes only
            // its Lab make-mask: upstream's display-RGB / JzCzhz / RAW arms
            // (`src/develop/masks/parametric.c:251-266`) are not here yet, so
            // rendering one as 1.0 would be a wrong mask.
            let has_parametric = spec
                .shapes
                .iter()
                .any(|member| matches!(member.shape, lightamer_blend::mask::Shape::Parametric(_)));
            if has_parametric && !lab {
                return Err(fail(format!(
                    "node '{}' carries a parametric mask on a {space:?} blend; \
                     parametric members require Lab",
                    node.id
                )));
            }
            // Drawn members read image coordinates, which `points_space`
            // moves through the modules ahead; a scaled region has no
            // full-resolution input pixels at all (the pipe has no scaled
            // rendering path), so refuse it before any wrong mask.
            let has_drawn = crate::chain::has_drawn_members(spec);
            let scaled = geo.input.scale.to_bits() != 1.0f32.to_bits()
                || geo.output.scale.to_bits() != 1.0f32.to_bits();
            if has_drawn && scaled {
                return Err(fail(format!(
                    "node '{}' carries a drawn mask on a region at scale {:?} in / {:?} out; \
                     the pipe has no scaled rendering path, mask coordinates are \
                     full-resolution input pixels",
                    node.id, geo.input.scale, geo.output.scale
                )));
            }
            let extent = out.extent();
            // A RAW capture normalizes against the whole sensor; anything
            // else is the effective frame itself.
            let (mask_width, mask_height) = match image.raw.as_ref() {
                Some(raw) => (
                    u32::try_from(raw.uncropped_width).map_err(|_| RenderError::Frame {
                        detail: format!("node '{}' uncropped width is negative", node.id),
                    })?,
                    u32::try_from(raw.uncropped_height).map_err(|_| RenderError::Frame {
                        detail: format!("node '{}' uncropped height is negative", node.id),
                    })?,
                ),
                None => (image.width, image.height),
            };
            let roi = lightamer_blend::RoiGeometry {
                x: geo.output.x,
                y: geo.output.y,
                width: geo.output.width,
                height: geo.output.height,
                scale: geo.output.scale,
                image_width: mask_width,
                image_height: mask_height,
            };
            let width = usize::try_from(extent.width).map_err(|_| RenderError::Frame {
                detail: format!("node '{}' mask width overflows", node.id),
            })?;
            let height = usize::try_from(extent.height).map_err(|_| RenderError::Frame {
                detail: format!("node '{}' mask height overflows", node.id),
            })?;
            let pixels = width
                .checked_mul(height)
                .ok_or_else(|| RenderError::Frame {
                    detail: format!("node '{}' mask region overflows", node.id),
                })?;
            let mut mask_plane = vec![0.0f32; pixels];
            // A parametric member reads the module's input / output faces in
            // the blend colorspace (`piece->blend_refine_guide_in/_out`,
            // `src/develop/blend.c:1177-1180`). Both are roi-identical here,
            // so the guide is four lanes per pixel with no offsets; drawn
            // shapes ignore it.
            let guides = has_parametric.then(|| lightamer_blend::mask::ParametricGuides {
                input: input.as_slice(),
                output: out.as_slice(),
                width,
                height,
            });
            lightamer_blend::mask::rasterize_with_guides(
                spec,
                &roi,
                points_space,
                guides.as_ref(),
                &mut mask_plane,
            )
            .map_err(|err| fail(format!("node '{}' mask failed: {err}", node.id)))?;
            if rgb {
                lightamer_blend::blend_masked_rgb_mode(
                    input.as_slice(),
                    out.as_mut_slice(),
                    blend.opacity,
                    &mask_plane,
                    blend.mode,
                )
            } else {
                lightamer_blend::blend_masked_lab_mode(
                    input.as_slice(),
                    out.as_mut_slice(),
                    blend.opacity,
                    &mask_plane,
                    blend.mode,
                )
            }
        }
    };
    result.map_err(|err| fail(format!("node '{}' blend failed: {err}", node.id)))
}

/// Runs one node whole-frame: make room, allocate the output plane, call
/// `process` once.
///
/// An empty input region still calls `process` (with empty planes): the
/// module reports it needs no input, not that it does nothing.
#[expect(clippy::too_many_arguments)] // one whole-frame run with its budget, cache, geometry, formats, and input; a params struct would just rename the args
fn run_untiled(
    budget: &Arc<Budget>,
    cache: &mut PlaneCache,
    protected: &HashSet<u64>,
    node: &CommittedNode,
    geo: &NodeGeometry,
    input: &Frame,
    in_format: PixelFormat,
    out_format: PixelFormat,
    state: &mut PipeState,
    convert: Option<LabDirection>,
    converter: Option<&LabConverter>,
    image: &ImageInfo,
    points_space: &dyn lightamer_blend::MaskSpace,
) -> Result<SharedFrame, RenderError> {
    check_input(&node.id, input, geo)?;
    let mut out = alloc_room(
        budget,
        cache,
        protected,
        geo_extent(&geo.output)?,
        out_format,
        &node.id,
    )?;
    let in_extent = input.extent();
    // A colorspace step feeds this node a converted copy: the upstream
    // plane may sit in the cache, so it is never mutated in place. The copy
    // is budgeted and dropped when this node returns.
    let converted_plane = match (convert, converter) {
        (Some(direction), Some(conv)) if !in_extent.is_empty() => {
            let mut plane = alloc_room(budget, cache, protected, in_extent, in_format, &node.id)?;
            plane
                .frame
                .copy_from(input)
                .map_err(|err| RenderError::Frame {
                    detail: format!("node '{}' converted copy would not build: {err}", node.id),
                })?;
            let width = usize::try_from(in_extent.width).map_err(|_| RenderError::Frame {
                detail: format!("node '{}' conversion width overflows", node.id),
            })?;
            conv.convert_in_place(direction, plane.frame.as_mut_slice(), width);
            Some(plane)
        }
        _ => None,
    };
    let input_frame = converted_plane.as_ref().map_or(input, |plane| &plane.frame);
    let in_plane = if geo.input.is_empty() {
        Plane::from_slice_channels(&[], 0, 0, 0, in_format.channel_count()).map_err(|err| {
            RenderError::Frame {
                detail: format!(
                    "node '{}' empty input plane would not build: {err}",
                    node.id
                ),
            }
        })?
    } else {
        Plane::from_slice_channels(
            input_frame.as_slice(),
            in_extent.width,
            in_extent.height,
            input_frame.row_stride(),
            in_format.channel_count(),
        )
        .map_err(|err| RenderError::Frame {
            detail: format!("node '{}' input plane would not build: {err}", node.id),
        })?
    };
    let out_extent = out.frame.extent();
    let out_stride = out.frame.row_stride();
    let mut out_plane = PlaneMut::from_slice_channels(
        out.frame.as_mut_slice(),
        out_extent.width,
        out_extent.height,
        out_stride,
        out_format.channel_count(),
    )
    .map_err(|err| RenderError::Frame {
        detail: format!("node '{}' output plane would not build: {err}", node.id),
    })?;
    node.module
        .process(
            &node.data,
            &in_plane,
            &mut out_plane,
            to_wire(&geo.input),
            to_wire(&geo.output),
            state,
        )
        .map_err(|source| RenderError::Node {
            id: node.id.clone(),
            tile: None,
            source,
        })?;
    apply_blend(node, input_frame, &mut out.frame, geo, image, points_space)?;
    Ok(out)
}

/// Runs one node per tile: copy each tile's input (overlap included) out of
/// the full upstream plane, call `process` per tile, copy each good part back.
///
/// ptp follows `_default_process_tiling_ptp` (`src/develop/tiling.c:690-806`):
/// one reusable input/output scratch pair sized to the largest tile; per-tile
/// absolute-coordinate rois (`iroi`/`oroi`, `:740-741`); only the good part
/// (leading overlap trimmed) copied back (`:780-790`). roi follows
/// `_default_process_tiling_roi` (`:839-1170`): scratch planes sized to the
/// largest `iroi_full`/`oroi_full`, and each tile processed through **tight**
/// `Plane` views (`stride == width * channels`) because upstream allocates
/// per-tile buffers and lens rejects strided planes. Each tile restarts the
/// maxima from the node's entry value; every other state field carries
/// across tiles, and the node leaves its last tile's value behind.
#[expect(clippy::too_many_arguments)] // one tiled run with its budget, cache, geometry, and input; splitting would scatter the tiling loop
fn run_tiled(
    budget: &Arc<Budget>,
    cache: &mut PlaneCache,
    protected: &HashSet<u64>,
    node: &CommittedNode,
    geo: &NodeGeometry,
    grid: &TileGrid,
    input: &Frame,
    cancel: &dyn Fn() -> bool,
    in_format: PixelFormat,
    out_format: PixelFormat,
    state: &mut PipeState,
    convert: Option<LabDirection>,
    converter: Option<&LabConverter>,
    image: &ImageInfo,
    points_space: &dyn lightamer_blend::MaskSpace,
) -> Result<(SharedFrame, u32), RenderError> {
    check_input(&node.id, input, geo)?;
    let mut out = alloc_room(
        budget,
        cache,
        protected,
        geo_extent(&geo.output)?,
        out_format,
        &node.id,
    )?;
    if grid.tiles.is_empty() {
        // An empty grid leaves the entry state alone; upstream would clamp
        // the maxima to 1.0 here (`tiling.c:715` seeds `new` to 1.0 and
        // `:800-801` writes it back over zero tiles). Unreachable in
        // practice (tile (0,0) never skips, `:733`; empty frames stay
        // untiled), and keeping the entry value is the saner wart-free read.
        return Ok((out, 0));
    }
    // Two scratch planes, each sized to its own largest tile: input to the
    // input rois, output to the process-output rois (roi's oroi_full can be
    // larger than its good block and than the input tile).
    let mut in_widest: u32 = 1;
    let mut in_tallest: u32 = 1;
    let mut out_widest: u32 = 1;
    let mut out_tallest: u32 = 1;
    for tile in &grid.tiles {
        let (width, height) = tile_dims(&node.id, tile)?;
        in_widest = in_widest.max(width);
        in_tallest = in_tallest.max(height);
        let (width, height) = tile_out_dims(&node.id, tile)?;
        out_widest = out_widest.max(width);
        out_tallest = out_tallest.max(height);
    }
    // Scratch planes charge the budget while the node runs (transient, like
    // upstream's per-tile `input`/`output` buffers); each yields unhit cache
    // entries first, and a refusal past that is a typed out-of-budget, where
    // upstream falls back to untiled processing with a log line.
    let mut scratch_in = alloc_room(
        budget,
        cache,
        protected,
        FrameExtent::new(0, 0, in_widest, in_tallest),
        in_format,
        &node.id,
    )?;
    let mut scratch_out = alloc_room(
        budget,
        cache,
        protected,
        FrameExtent::new(0, 0, out_widest, out_tallest),
        out_format,
        &node.id,
    )?;
    let entry_maximum = state.processed_maximum;
    let mut run = TileRun {
        node,
        input,
        scratch_in: &mut scratch_in.frame,
        scratch_out: &mut scratch_out.frame,
        out: &mut out.frame,
        state,
        convert,
        converter,
    };
    let tight = grid.mode == TileMode::Roi;
    let mut calls: u32 = 0;
    for tile in &grid.tiles {
        if cancel() {
            return Err(RenderError::Cancelled);
        }
        // Every tile starts from the node's entry maxima, like upstream
        // (`tiling.c:757-758`): the last tile's value wins by simply being
        // the last write (`:764-775` aggregate the same way; their
        // differs-between-tiles warning has no log home here).
        run.state.processed_maximum = entry_maximum;
        run_tile(&mut run, tile, tight)?;
        calls += 1;
    }
    // The tile loop is done (`run` is dead past this point): return the two
    // scratch budgets before the whole-frame converted copy below asks the
    // same budget for another full plane.
    drop(scratch_in);
    drop(scratch_out);
    if node.blend.is_some() {
        // Tiled blending still runs once over the whole assembled output
        // (upstream blends after tile assembly, not per tile). The module ate
        // converted per-tile copies, so a whole-frame converted face is
        // materialized here — budgeted and dropped with the node, exactly
        // like `run_untiled`'s copy.
        let in_extent = input.extent();
        let mut converted_plane = match (convert, converter) {
            (Some(direction), Some(conv)) if !in_extent.is_empty() => {
                let mut plane =
                    alloc_room(budget, cache, protected, in_extent, in_format, &node.id)?;
                plane
                    .frame
                    .copy_from(input)
                    .map_err(|err| RenderError::Frame {
                        detail: format!("node '{}' converted copy would not build: {err}", node.id),
                    })?;
                let width = usize::try_from(in_extent.width).map_err(|_| RenderError::Frame {
                    detail: format!("node '{}' conversion width overflows", node.id),
                })?;
                conv.convert_in_place(direction, plane.frame.as_mut_slice(), width);
                Some(plane)
            }
            _ => None,
        };
        let input_frame = converted_plane.as_mut().map_or(input, |plane| &plane.frame);
        apply_blend(node, input_frame, &mut out.frame, geo, image, points_space)?;
    }
    Ok((out, calls))
}

/// Scratch state one tiled node reuses across its tiles.
struct TileRun<'a> {
    node: &'a CommittedNode,
    input: &'a Frame,
    scratch_in: &'a mut Frame,
    scratch_out: &'a mut Frame,
    out: &'a mut Frame,
    state: &'a mut PipeState,
    /// Colorspace step this node's input needs (applied to the tile copy).
    convert: Option<LabDirection>,
    converter: Option<&'a LabConverter>,
}

/// One tile's input dimensions as frame widths.
fn tile_dims(id: &str, tile: &Tile) -> Result<(u32, u32), RenderError> {
    let width = u32::try_from(tile.input.width).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile width overflows"),
    })?;
    let height = u32::try_from(tile.input.height).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile height overflows"),
    })?;
    Ok((width, height))
}

/// One tile's process-output dimensions as frame widths.
fn tile_out_dims(id: &str, tile: &Tile) -> Result<(u32, u32), RenderError> {
    let width = u32::try_from(tile.process_output.width).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile output width overflows"),
    })?;
    let height = u32::try_from(tile.process_output.height).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile output height overflows"),
    })?;
    Ok((width, height))
}

/// Scratch stride for one tile: tight for the roi path (lens and upstream's
/// per-tile buffers), the frame's own stride for ptp's reused pair.
fn scratch_stride(frame: &Frame, width: u32, tight: bool) -> usize {
    if tight {
        width as usize * frame.format().channel_count() as usize
    } else {
        frame.row_stride()
    }
}

/// Runs one tile: fill its input, call `process`, copy its good part back.
fn run_tile(run: &mut TileRun<'_>, tile: &Tile, tight: bool) -> Result<(), RenderError> {
    let in_len = fill_tile_input(run, tile, tight)?;
    // The tile's copied input is piece-local, so the colorspace step runs in
    // place here (no extra plane).
    if let (Some(direction), Some(converter)) = (run.convert, run.converter) {
        let (width, height) = tile_dims(&run.node.id, tile)?;
        let width = usize::try_from(width).map_err(|_| RenderError::Frame {
            detail: format!("node '{}' tile width overflows", run.node.id),
        })?;
        let height = usize::try_from(height).map_err(|_| RenderError::Frame {
            detail: format!("node '{}' tile height overflows", run.node.id),
        })?;
        let stride = scratch_stride(
            run.scratch_in,
            tile.input.width.max(0).cast_unsigned(),
            tight,
        );
        let slice = run
            .scratch_in
            .as_mut_slice()
            .get_mut(..in_len)
            .ok_or_else(|| RenderError::Frame {
                detail: format!("node '{}' tile input exceeds its scratch", run.node.id),
            })?;
        converter.convert_rows_in_place(direction, slice, height, width, stride);
    }
    process_tile(run, tile, in_len, tight)?;
    // Good part back into the full output plane (leading overlap trimmed on
    // ptp; roi copies the whole good rect).
    copy_good_part(run, tile, tight)
}

/// Copies one tile's input (overlap included, frame-clamped by the grid
/// builder) out of the full upstream plane into the scratch input.
/// Returns the scratch elements the tile occupies.
fn fill_tile_input(run: &mut TileRun<'_>, tile: &Tile, tight: bool) -> Result<usize, RenderError> {
    let id = &run.node.id;
    let (width, height) = tile_dims(id, tile)?;
    let tile_extent = FrameExtent::new(tile.input.x, tile.input.y, width, height);
    let view = run
        .input
        .view(tile_extent)
        .map_err(|err| RenderError::Frame {
            detail: format!(
                "node '{id}' tile ({},{}) input is outside its plane: {err}",
                tile.tx, tile.ty
            ),
        })?;
    let rows = usize::try_from(height).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile height overflows its row count"),
    })?;
    let stride = scratch_stride(run.scratch_in, width, tight);
    let channels = run.scratch_in.format().channel_count();
    let in_len = rows.checked_mul(stride).ok_or_else(|| RenderError::Frame {
        detail: format!("node '{id}' tile input rows overflow"),
    })?;
    let in_sub = run
        .scratch_in
        .as_mut_slice()
        .get_mut(0..in_len)
        .ok_or_else(|| RenderError::Frame {
            detail: format!("node '{id}' tile input exceeds its scratch"),
        })?;
    let mut in_plane = PlaneMut::from_slice_channels(in_sub, width, height, stride, channels)
        .map_err(|err| RenderError::Frame {
            detail: format!("node '{id}' tile input plane would not build: {err}"),
        })?;
    for row in 0..height {
        let src = view.row(row).map_err(|err| RenderError::Frame {
            detail: format!("node '{id}' tile input row {row} unreadable: {err}"),
        })?;
        let dst = in_plane.row_mut(row).map_err(|err| RenderError::Frame {
            detail: format!("node '{id}' tile input row {row} unwritable: {err}"),
        })?;
        if dst.len() != src.len() {
            return Err(RenderError::Frame {
                detail: format!("node '{id}' tile input row {row} lengths disagree"),
            });
        }
        dst.copy_from_slice(src);
    }
    Ok(in_len)
}

/// Calls the module's `process` on one filled tile.
fn process_tile(
    run: &mut TileRun<'_>,
    tile: &Tile,
    in_len: usize,
    tight: bool,
) -> Result<(), RenderError> {
    let id = run.node.id.clone();
    let (width, height) = tile_dims(&id, tile)?;
    let (out_width, out_height) = tile_out_dims(&id, tile)?;
    let rows = usize::try_from(out_height).map_err(|_| RenderError::Frame {
        detail: format!("node '{id}' tile output height overflows its row count"),
    })?;
    let stride_out = scratch_stride(run.scratch_out, out_width, tight);
    let out_channels = run.scratch_out.format().channel_count();
    let out_len = rows
        .checked_mul(stride_out)
        .ok_or_else(|| RenderError::Frame {
            detail: format!("node '{id}' tile output rows overflow"),
        })?;
    let out_sub = run
        .scratch_out
        .as_mut_slice()
        .get_mut(0..out_len)
        .ok_or_else(|| RenderError::Frame {
            detail: format!("node '{id}' tile output exceeds its scratch"),
        })?;
    let mut tile_out =
        PlaneMut::from_slice_channels(out_sub, out_width, out_height, stride_out, out_channels)
            .map_err(|err| RenderError::Frame {
                detail: format!("node '{id}' tile output plane would not build: {err}"),
            })?;
    let stride_in = scratch_stride(run.scratch_in, width, tight);
    let in_sub = run
        .scratch_in
        .as_slice()
        .get(0..in_len)
        .ok_or_else(|| RenderError::Frame {
            detail: format!("node '{id}' tile input exceeds its scratch"),
        })?;
    let tile_in = Plane::from_slice_channels(
        in_sub,
        width,
        height,
        stride_in,
        run.scratch_in.format().channel_count(),
    )
    .map_err(|err| RenderError::Frame {
        detail: format!("node '{id}' tile input plane would not build: {err}"),
    })?;
    run.node
        .module
        .process(
            &run.node.data,
            &tile_in,
            &mut tile_out,
            to_wire(&tile.input),
            to_wire(&tile.process_output),
            run.state,
        )
        .map_err(|source| RenderError::Node {
            id,
            tile: Some((tile.tx, tile.ty)),
            source,
        })?;
    Ok(())
}

/// Copies one tile's good part from the scratch output into the full output.
fn copy_good_part(run: &mut TileRun<'_>, tile: &Tile, tight: bool) -> Result<(), RenderError> {
    let node = run.node;
    let out = &mut *run.out;
    let scratch = &*run.scratch_out;
    let fail = |what: &str| RenderError::Frame {
        detail: format!("node '{}' tile ({},{}): {what}", node.id, tile.tx, tile.ty),
    };
    let (tile_w, tile_h) = tile_out_dims(&node.id, tile)?;
    let stride = scratch_stride(scratch, tile_w, tight);
    let ox = i64::from(tile.output.x) - i64::from(tile.process_output.x);
    let oy = i64::from(tile.output.y) - i64::from(tile.process_output.y);
    let (Ok(ox), Ok(oy)) = (u32::try_from(ox), u32::try_from(oy)) else {
        return Err(fail("good part starts before its tile"));
    };
    let good_w = u32::try_from(tile.output.width).map_err(|_| fail("good width overflows"))?;
    let good_h = u32::try_from(tile.output.height).map_err(|_| fail("good height overflows"))?;
    let rows = usize::try_from(tile_h).map_err(|_| fail("tile height overflows its row count"))?;
    let sub_len = rows
        .checked_mul(stride)
        .ok_or_else(|| fail("tile rows overflow"))?;
    let sub = scratch
        .as_slice()
        .get(0..sub_len)
        .ok_or_else(|| fail("good part exceeds its scratch"))?;
    let channels = usize::try_from(scratch.format().channel_count())
        .map_err(|_| fail("good channels overflow"))?;
    let src_plane = Plane::from_slice_channels(
        sub,
        tile_w,
        tile_h,
        stride,
        scratch.format().channel_count(),
    )
    .map_err(|err| fail(&err.to_string()))?;
    let good_extent = FrameExtent::new(tile.output.x, tile.output.y, good_w, good_h);
    let mut dst = out
        .view_mut(good_extent)
        .map_err(|err| fail(&err.to_string()))?;
    let ox_px = usize::try_from(ox).map_err(|_| fail("good offset overflows"))?;
    let good_px = usize::try_from(good_w).map_err(|_| fail("good width overflows"))?;
    let (Some(ox_lanes), Some(good_lanes)) =
        (ox_px.checked_mul(channels), good_px.checked_mul(channels))
    else {
        return Err(fail("good columns overflow"));
    };
    for row in 0..good_h {
        let src_row = oy
            .checked_add(row)
            .ok_or_else(|| fail("good rows overflow"))?;
        let src = src_plane
            .row(src_row)
            .map_err(|err| fail(&err.to_string()))?;
        let seg = src
            .get(ox_lanes..ox_lanes + good_lanes)
            .ok_or_else(|| fail("good columns leave their row"))?;
        let dst_row = dst.row_mut(row).map_err(|err| fail(&err.to_string()))?;
        if dst_row.len() != seg.len() {
            return Err(fail("good row lengths disagree"));
        }
        dst_row.copy_from_slice(seg);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    use lightamer_color::profile::{BuiltinProfile, Intent, LUT_SAMPLES, builtin_profile};
    use lightamer_color::transform::{LabConverter, LabDirection};
    use lightamer_geom::Roi as GeomRoi;
    use lightamer_iop_traits::{
        ColorSpace, CommitData, ImageInfo, IopModule, ModuleDesc, ModuleFlags, PipeError,
        PipeState, Plane, PlaneMut, Roi, TilingReq, WorkProfile, get_float,
    };
    use lightamer_raster::{Frame, FrameExtent, PixelFormat};
    use lightamer_testkit::IdentityModule;
    use serde_json::{Map, Value, json};
    use std::sync::{Arc, Mutex};

    use super::{Pipe, RenderError, RenderRequest};
    use crate::chain::{BufGeometry, PipeNode, dimensions, forward};
    use crate::fakes::{
        FakeBackendFail, FakeBadRoi, FakeCopy, FakeFail, FakeGain, FakeMem, FakePosition,
        FakeScale, FakeScaleCopy, FakeSource, FakeStateReader, FakeStateWriter, Probe,
        desc_with_flags, no_params, table,
    };
    use crate::kinds::PipeKind;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Rgb)
    }

    fn extent(x: i32, y: i32, w: u32, h: u32) -> FrameExtent {
        FrameExtent::new(x, y, w, h)
    }

    fn filled_frame(x: i32, y: i32, w: u32, h: u32, value: f32) -> Frame {
        let len = w as usize * h as usize * 4;
        Frame::from_parts(
            vec![value; len],
            extent(x, y, w, h),
            PixelFormat::RgbaF32Premul,
        )
        .unwrap()
    }

    #[expect(clippy::cast_precision_loss)] // test frames are small; the conversion is exact
    fn pattern_frame(w: u32, h: u32) -> Frame {
        let len = w as usize * h as usize * 4;
        let buf: Vec<f32> = (0..len).map(|i| i as f32 * 0.125 - 3.0).collect();
        Frame::from_parts(buf, extent(0, 0, w, h), PixelFormat::RgbaF32Premul).unwrap()
    }

    fn geom(x: i32, y: i32, w: i32, h: i32) -> GeomRoi {
        GeomRoi::new(x, y, w, h, 1.0).unwrap()
    }

    /// The dimensions row direct [`forward`] calls walk against: the fakes
    /// ignore their context, so one shared base keeps the call shape honest.
    fn test_dims(chain: &[crate::chain::CommittedNode]) -> Vec<BufGeometry> {
        dimensions(chain, &geom(0, 0, 64, 64)).unwrap()
    }

    fn node(id: &str) -> PipeNode {
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params: no_params(),
            blend: None,
        }
    }

    fn gain_node(id: &str, gain: f64) -> PipeNode {
        let mut params = no_params();
        params.insert("gain".to_owned(), json!({"type": "float", "value": gain}));
        PipeNode {
            id: id.to_owned(),
            multi: 0,
            params,
            blend: None,
        }
    }

    /// Renders `nodes` on `pipe` with no cancellation; panics only on
    /// unexpected render errors (tests assert the error cases separately).
    fn render_ok(
        pipe: &mut Pipe,
        nodes: &[PipeNode],
        lookup: &impl crate::chain::ModuleLookup,
        image: &ImageInfo,
        input: &Frame,
        final_out: GeomRoi,
    ) -> super::OutputFrame {
        let no_cancel = || false;
        let req = RenderRequest {
            nodes,
            lookup,
            image,
            input,
            input_id: 7,
            process: 1,
            final_out,
            cancel: &no_cancel,
        };
        pipe.render(&req).unwrap()
    }

    #[test]
    fn identity_chain_renders_bitwise() {
        let module = Arc::new(IdentityModule::new());
        let lookup = table(vec![module]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("test_identity")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(out.frame().extent(), input.extent());
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn two_and_three_node_chains_match_input() {
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeCopy::new("mod_c", Arc::clone(&probes[2]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes: Vec<PipeNode> = ["mod_a", "mod_b", "mod_c"]
            .iter()
            .map(|id| node(id))
            .collect();
        let out = render_ok(
            &mut pipe,
            &nodes[0..2],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 1, 0)
        );
        pipe.clear_cache();
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (2, 2, 1)
        );
    }

    #[test]
    fn empty_chain_copies_input_uncached() {
        let lookup = table(vec![]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(&mut pipe, &[], &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(pipe.cache_len(), 0);
        drop(out);
        assert_eq!(pipe.budget().used(), 0);
    }

    #[test]
    fn scale_chain_nodes_receive_forward_geometry() {
        // [up 2/1, down 1/2], final 64: forward gives node0 (64 -> 128) and
        // node1 (128 -> 64); both directions round-trip on even sizes.
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeScaleCopy::new("mod_up", Arc::clone(&probes[0]), 2, 1)),
            Arc::new(FakeScaleCopy::new("mod_down", Arc::clone(&probes[1]), 1, 2)),
        ]);
        let image = image();
        let input = filled_frame(0, 0, 64, 64, 0.5);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_up"), node("mod_down")];
        let out = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(out.frame().extent(), extent(0, 0, 64, 64));
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 1.0f32.to_bits())
        );
        // Each node saw exactly the forward pass's regions.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 64, 64), &dims).unwrap();
        assert_eq!(geos[0].input, geom(0, 0, 64, 64));
        assert_eq!(geos[0].output, geom(0, 0, 128, 128));
        assert_eq!(geos[1].input, geom(0, 0, 128, 128));
        assert_eq!(geos[1].output, geom(0, 0, 64, 64));
        for (probe, geo) in probes.iter().zip(geos.iter()) {
            assert_eq!(probe.calls(), 1);
            let regions = probe.regions();
            assert_eq!(regions.len(), 1);
            let (rin, rout) = regions[0];
            assert_eq!(
                (rin.x, rin.y, rin.width, rin.height),
                (geo.input.x, geo.input.y, geo.input.width, geo.input.height)
            );
            assert_eq!(
                (rout.x, rout.y, rout.width, rout.height),
                (
                    geo.output.x,
                    geo.output.y,
                    geo.output.width,
                    geo.output.height
                )
            );
        }
    }

    #[test]
    fn empty_input_node_still_runs() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeSource::new(
            "mod_src",
            Arc::clone(&probe),
            8,
            8,
        ))]);
        let image = image();
        let input = filled_frame(0, 0, 0, 0, 0.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("mod_src")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(out.frame().extent(), extent(0, 0, 8, 8));
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 3.0f32.to_bits())
        );
        assert_eq!(probe.calls(), 1);
        let (rin, rout) = probe.regions()[0];
        assert_eq!((rin.width, rin.height), (0, 0));
        assert_eq!((rout.width, rout.height), (8, 8));
    }

    #[test]
    fn second_identical_render_calls_no_process() {
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_a"), node("mod_b")];
        let first = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(pipe.cache_len(), 2);
        let second = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!((probes[0].calls(), probes[1].calls()), (1, 1));
        assert_eq!(second.frame().as_slice(), first.frame().as_slice());
    }

    #[test]
    fn param_change_recomputes_node_and_downstream_only() {
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let lookup = table(vec![
            Arc::new(FakeGain::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeGain::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeGain::new("mod_c", Arc::clone(&probes[2]))),
        ]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![
            gain_node("mod_a", 2.0),
            gain_node("mod_b", 3.0),
            gain_node("mod_c", 4.0),
        ];
        let first = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert!(
            first
                .frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 24.0f32.to_bits())
        );
        // Only the middle gain changes: node 0 hits, nodes 1-2 recompute.
        let nodes = vec![
            gain_node("mod_a", 2.0),
            gain_node("mod_b", 5.0),
            gain_node("mod_c", 4.0),
        ];
        let second = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 2, 2)
        );
        assert!(
            second
                .frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 40.0f32.to_bits())
        );
    }

    fn blend_node(id: &str, opacity: f64) -> PipeNode {
        let mut node = gain_node(id, 2.0);
        node.blend = Some(lightamer_blend::BlendSettings::checked(opacity).unwrap());
        node
    }

    #[test]
    fn blended_gain_renders_blend_of_faces() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[blend_node("mod_a", 50.0)],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        // The module doubles every lane; the blend step mixes the input face
        // with that doubled face through the Rust twin, same op order.
        let mut doubled = input.as_slice().to_vec();
        for value in &mut doubled {
            *value *= 2.0;
        }
        let mut expected = doubled.clone();
        lightamer_blend::blend_uniform_rgb(input.as_slice(), &mut expected, 50.0).unwrap();
        assert_eq!(out.frame().as_slice(), expected.as_slice());
    }

    #[test]
    fn absent_blend_leaves_module_output_untouched() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[gain_node("mod_a", 2.0)],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        let mut doubled = input.as_slice().to_vec();
        for value in &mut doubled {
            *value *= 2.0;
        }
        assert_eq!(out.frame().as_slice(), doubled.as_slice());
    }

    #[test]
    fn apply_blend_dispatches_on_lab() {
        use crate::fakes::FakeScale;
        use lightamer_iop_traits::ColorSpace;
        let module =
            Arc::new(FakeScale::new("mod_lab", 1, 1).with_colors(ColorSpace::Lab, ColorSpace::Lab));
        let node = crate::chain::CommittedNode {
            id: "mod_lab".to_owned(),
            multi: 0,
            module,
            data: Arc::new(crate::fakes::FakeCommit),
            blend: Some(lightamer_blend::BlendSettings::checked(25.0).unwrap()),
        };
        let input = pattern_frame(8, 8);
        let mut out = input.clone();
        let geo = super::NodeGeometry {
            input: geom(0, 0, 8, 8),
            output: geom(0, 0, 8, 8),
        };
        super::apply_blend(
            &node,
            &input,
            &mut out,
            &geo,
            &ImageInfo::new(8, 8, ColorSpace::Rgb),
            &lightamer_blend::IdentitySpace,
        )
        .unwrap();
        let mut expected = input.as_slice().to_vec();
        lightamer_blend::blend_uniform_lab(input.as_slice(), &mut expected, 25.0).unwrap();
        assert_eq!(out.as_slice(), expected.as_slice());
    }

    #[test]
    fn apply_blend_refuses_mismatched_faces() {
        use crate::fakes::FakeScale;
        let module = Arc::new(FakeScale::new("mod_a", 1, 1));
        let node = crate::chain::CommittedNode {
            id: "mod_a".to_owned(),
            multi: 0,
            module,
            data: Arc::new(crate::fakes::FakeCommit),
            blend: Some(lightamer_blend::BlendSettings::checked(50.0).unwrap()),
        };
        let input = pattern_frame(8, 8);
        let mut out = pattern_frame(4, 4);
        let geo = super::NodeGeometry {
            input: geom(0, 0, 8, 8),
            output: geom(0, 0, 8, 8),
        };
        let err = super::apply_blend(
            &node,
            &input,
            &mut out,
            &geo,
            &ImageInfo::new(8, 8, ColorSpace::Rgb),
            &lightamer_blend::IdentitySpace,
        )
        .unwrap_err();
        assert!(matches!(err, RenderError::Frame { .. }));
    }

    fn mask_node(id: &str, gain: f64, radius: f32) -> PipeNode {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let mut node = gain_node(id, gain);
        let mut blend = lightamer_blend::BlendSettings::checked(100.0).unwrap();
        blend.mask = Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius,
                border: 0.1,
            }),
            opacity: 1.0,
            invert: false,
        }]));
        node.blend = Some(blend);
        node
    }

    #[test]
    fn blended_mask_applies_only_inside_the_shape() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_a", Arc::clone(&probe)))]);
        let image = ImageInfo::new(8, 8, ColorSpace::Rgb);
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[mask_node("mod_a", 2.0, 0.3)],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        let mut doubled = input.as_slice().to_vec();
        for value in &mut doubled {
            *value *= 2.0;
        }
        // The 8x8 mask is a circle centered at (4, 4) with radius 2.4 px:
        // the center pixel keeps the module output, the top-left corner the
        // module input, and the alpha lane carries the mask value.
        let ours = out.frame().as_slice();
        // The row function overwrites the alpha lane with the mask value, so
        // only the three color lanes compare against the faces.
        assert_eq!(&ours[0..3], &input.as_slice()[0..3], "corner stays input");
        let center = (4 * 8 + 4) * 4;
        assert_eq!(&ours[center..center + 3], &doubled[center..center + 3]);
        assert_eq!(ours[center + 3].to_bits(), 1.0f32.to_bits());
        assert_eq!(ours[3].to_bits(), 0.0f32.to_bits(), "corner mask is zero");
    }

    /// A circle on a RAW frame whose uncropped size (200x100) differs from
    /// the active area (160x90) and whose loader crop is (40,10): shapes
    /// normalize against the uncropped frame, so the center lands at
    /// (100 - 40, 50 - 10) = (60, 40) in frame pixels.
    #[test]
    fn blended_mask_normalizes_against_the_uncropped_sensor() {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        use lightamer_iop_traits::{CfaColor, CfaPattern};
        let facts = lightamer_iop_traits::RawFacts {
            black: [0; 4],
            white: 1,
            wb: [1.0; 4],
            xyz_to_cam_d65: None,
            cam_to_xyz_d65: None,
            cfa: CfaPattern::Bayer([
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ]),
            crop_x: 40,
            crop_y: 10,
            p_width: 160,
            p_height: 90,
            uncropped_width: 200,
            uncropped_height: 100,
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
        let image = ImageInfo::new(160, 90, ColorSpace::Rgb).with_raw(facts);
        let mut blend = lightamer_blend::BlendSettings::checked(100.0).unwrap();
        blend.mask = Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius: 0.2,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        }]));
        let mut node = gain_node("mod_a", 2.0);
        node.blend = Some(blend);
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_a", Arc::clone(&probe)))]);
        let input = pattern_frame(160, 90);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node],
            &lookup,
            &image,
            &input,
            geom(0, 0, 160, 90),
        );
        let ours = out.frame().as_slice();
        let alpha = |x: usize, y: usize| ours[(y * 160 + x) * 4 + 3];
        // Uncropped center (100, 50) shifted by the loader crop.
        assert_eq!(alpha(60, 40).to_bits(), 1.0f32.to_bits());
        // The point symmetric about the active-area center (80, 45): under
        // the B14-1a wiring both points read a partial mask, never 0.
        assert_eq!(alpha(100, 50).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn apply_blend_refuses_a_drawn_mask_on_a_scaled_region() {
        use crate::fakes::FakeScale;
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let module = Arc::new(FakeScale::new("mod_a", 1, 1));
        let mut blend = lightamer_blend::BlendSettings::checked(50.0).unwrap();
        blend.mask = Some(lightamer_blend::MaskSpec::new(vec![MaskShapeSettings {
            shape: Shape::Circle(CircleShape {
                center: [0.5, 0.5],
                radius: 0.2,
                border: 0.05,
            }),
            opacity: 1.0,
            invert: false,
        }]));
        let node = crate::chain::CommittedNode {
            id: "mod_a".to_owned(),
            multi: 0,
            module,
            data: Arc::new(crate::fakes::FakeCommit),
            blend: Some(blend),
        };
        let input = pattern_frame(8, 8);
        // A half-scale region has no full-resolution input pixels: the pipe
        // has no scaled rendering path, so a drawn mask is refused typed.
        let scaled = GeomRoi::new(0, 0, 8, 8, 0.5).unwrap();
        let geo = super::NodeGeometry {
            input: scaled,
            output: scaled,
        };
        let mut out = input.clone();
        let err = super::apply_blend(
            &node,
            &input,
            &mut out,
            &geo,
            &ImageInfo::new(8, 8, ColorSpace::Rgb),
            &lightamer_blend::IdentitySpace,
        )
        .unwrap_err();
        assert!(matches!(&err, RenderError::Frame { .. }), "{err:?}");
        assert!(err.to_string().contains("scaled rendering path"), "{err}");
        // An offset region at scale 1 renders: the transform chain (the
        // identity here) owns every coordinate move, not a gate.
        let offset = super::NodeGeometry {
            input: geom(1, 0, 8, 8),
            output: geom(1, 0, 8, 8),
        };
        let mut out = input.clone();
        super::apply_blend(
            &node,
            &input,
            &mut out,
            &offset,
            &ImageInfo::new(8, 8, ColorSpace::Rgb),
            &lightamer_blend::IdentitySpace,
        )
        .expect("an offset region renders through the mask space");
    }

    /// An 8x8 Lab frame whose L runs with x (`L = (x + 0.5) * 100 / 8`),
    /// a/b neutral, alpha one.
    #[expect(clippy::cast_precision_loss)] // test frame is small; the conversion is exact
    fn lab_gradient_8() -> Frame {
        let (width, height) = (8u32, 8u32);
        let mut pixels = vec![0.0f32; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let at = ((y * width + x) * 4) as usize;
                pixels[at] = (x as f32 + 0.5) * 100.0 / width as f32;
                pixels[at + 3] = 1.0;
            }
        }
        Frame::from_parts(
            pixels,
            extent(0, 0, width, height),
            PixelFormat::RgbaF32Premul,
        )
        .unwrap()
    }

    fn parametric_member(range: [f32; 4]) -> lightamer_blend::MaskShapeSettings {
        use lightamer_blend::mask::{ParametricColorspace, ParametricShape, Shape};
        let mut parameters = [0.0f32; 64];
        for channel in parameters.as_chunks_mut::<4>().0 {
            *channel = [0.0, 0.0, 1.0, 1.0];
        }
        parameters[0..4].copy_from_slice(&range);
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

    #[test]
    fn apply_blend_parametric_members_ignore_geometry_and_mix_with_drawn_ones() {
        use lightamer_blend::mask::{CircleShape, MaskShapeSettings, Shape};
        let module =
            Arc::new(FakeScale::new("mod_a", 1, 1).with_colors(ColorSpace::Lab, ColorSpace::Lab));
        let node = |mask: lightamer_blend::MaskSpec| crate::chain::CommittedNode {
            id: "mod_a".to_owned(),
            multi: 0,
            module: module.clone(),
            data: Arc::new(crate::fakes::FakeCommit),
            blend: Some(lightamer_blend::BlendSettings {
                opacity: 100.0,
                mode: lightamer_blend::BlendMode::Normal2,
                mask: Some(mask),
            }),
        };
        let input = lab_gradient_8();
        let image = ImageInfo::new(8, 8, ColorSpace::Lab);
        let offset = super::NodeGeometry {
            input: geom(1, 0, 8, 8),
            output: geom(1, 0, 8, 8),
        };
        let pure = node(lightamer_blend::MaskSpec::new(vec![parametric_member([
            0.4, 0.6, 1.0, 1.0,
        ])]));
        let mut out = input.clone();
        super::apply_blend(
            &pure,
            &input,
            &mut out,
            &offset,
            &image,
            &lightamer_blend::IdentitySpace,
        )
        .expect("a parametric-only mask renders on an offset region");
        // The mask plane reads the input L ((x + 0.5) * 12.5): below 40 the
        // range is off, above 60 it is full, and the feather is partial.
        for y in 0..8 {
            for x in 0..8 {
                let mask = out.as_slice()[(y * 8 + x) * 4 + 3];
                if x <= 2 {
                    assert_eq!(mask.to_bits(), 0.0f32.to_bits(), "({x}, {y}): clear");
                } else if x >= 5 {
                    assert_eq!(mask.to_bits(), 1.0f32.to_bits(), "({x}, {y}): full");
                } else {
                    assert!(
                        mask > 0.0 && mask < 1.0,
                        "({x}, {y}): the feather must be partial, got {mask}"
                    );
                }
            }
        }
        // The identity geometry renders the very same plane bit for bit.
        let identity = super::NodeGeometry {
            input: geom(0, 0, 8, 8),
            output: geom(0, 0, 8, 8),
        };
        let mut full = input.clone();
        super::apply_blend(
            &pure,
            &input,
            &mut full,
            &identity,
            &image,
            &lightamer_blend::IdentitySpace,
        )
        .expect("identity geometry renders");
        for (offset, identity) in out.as_slice().iter().zip(full.as_slice()) {
            assert_eq!(offset.to_bits(), identity.to_bits());
        }
        // One drawn member in the group renders too: the old geometry gate
        // is gone, and the fetched chain space (the identity here) places it.
        let mixed = node(lightamer_blend::MaskSpec::new(vec![
            MaskShapeSettings {
                shape: Shape::Circle(CircleShape {
                    center: [0.5, 0.5],
                    radius: 0.2,
                    border: 0.05,
                }),
                opacity: 1.0,
                invert: false,
            },
            parametric_member([0.4, 0.6, 1.0, 1.0]),
        ]));
        let mut out = input.clone();
        super::apply_blend(
            &mixed,
            &input,
            &mut out,
            &offset,
            &image,
            &lightamer_blend::IdentitySpace,
        )
        .expect("a mixed group renders on an offset region");
        // The circle covers the region's center (pixel 4,4), where the
        // parametric member alone stays partial: the fold is full there.
        let center = (4 * 8 + 4) * 4 + 3;
        assert_eq!(out.as_slice()[center].to_bits(), 1.0f32.to_bits());
        assert!(full.as_slice()[center] < 1.0, "parametric stays partial");
    }

    #[test]
    fn upstream_hit_reuses_plane_without_realloc() {
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeGain::new("mod_b", Arc::clone(&probes[1]))),
        ]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_a"), gain_node("mod_b", 2.0)];
        render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        let before = pipe.cache.peek(keys[0]).unwrap().plane;
        let nodes = vec![node("mod_a"), gain_node("mod_b", 3.0)];
        render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        // Node 0's key is unchanged (its params and upstream are): the cached
        // plane is the same allocation, not a fresh copy.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        let after = pipe.cache.peek(keys[0]).unwrap().plane;
        assert!(Arc::ptr_eq(&before, &after));
        assert_eq!(probes[0].calls(), 1);
    }

    #[test]
    fn cache_isolated_across_pipe_kinds() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a")];
        let mut preview = Pipe::with_budget_and_floor(PipeKind::Preview, GIB, 0);
        render_ok(
            &mut preview,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(probe.calls(), 1);
        // Same settings on Full: the Preview plane must not serve it.
        let mut full = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(&mut full, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(probe.calls(), 2);
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn cache_isolated_across_process_versions() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        for process in [1u32, 1, 2] {
            let req = RenderRequest {
                nodes: &nodes,
                lookup: &lookup,
                image: &image,
                input: &input,
                input_id: 7,
                process,
                final_out: geom(0, 0, 8, 8),
                cancel: &no_cancel,
            };
            pipe.render(&req).unwrap();
        }
        // Same version hits; the new version misses everything.
        assert_eq!(probe.calls(), 2);
    }

    #[test]
    fn input_id_change_recomputes_everything() {
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a"), node("mod_b")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        for input_id in [7u64, 7, 9] {
            let req = RenderRequest {
                nodes: &nodes,
                lookup: &lookup,
                image: &image,
                input: &input,
                input_id,
                process: 1,
                final_out: geom(0, 0, 8, 8),
                cancel: &no_cancel,
            };
            pipe.render(&req).unwrap();
        }
        assert_eq!((probes[0].calls(), probes[1].calls()), (2, 2));
    }
    #[test]
    fn tight_budget_skips_cache_renders_ok_and_returns_bytes() {
        // One 8x8 plane is 1024 bytes; a 1024-byte budget renders one node
        // but keeps nothing (the plane tops the 512-byte half-budget cap, so
        // the immediate insert refuses it).
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 1_024, 0);
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(pipe.cache_len(), 0);
        // The grant follows the frame: held while the caller holds the
        // output, back once the last holder drops.
        assert_eq!(pipe.budget().used(), 1_024);
        drop(out);
        assert_eq!(pipe.budget().used(), 0);
        // And the second render recomputes (nothing was kept).
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(probe.calls(), 2);
        drop(out);
        assert_eq!(pipe.budget().used(), 0);
    }

    #[test]
    fn render_level_cache_evicts_least_recently_used() {
        // 8x8 planes (1024 bytes), one node, 4096-byte budget: the cache keeps
        // half the budget (two planes); older gains evict in order.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_g", Arc::clone(&probe)))]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 4_096, 0);
        for gain in [1.0, 2.0, 3.0, 4.0, 5.0] {
            render_ok(
                &mut pipe,
                &[gain_node("mod_g", gain)],
                &lookup,
                &image,
                &input,
                geom(0, 0, 8, 8),
            );
        }
        assert_eq!(probe.calls(), 5);
        assert_eq!(pipe.cache_len(), 2);
        // Gains 1-3 are gone (miss), gain 5 is cached (hit).
        render_ok(
            &mut pipe,
            &[gain_node("mod_g", 1.0)],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(probe.calls(), 6);
        render_ok(
            &mut pipe,
            &[gain_node("mod_g", 5.0)],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(probe.calls(), 6);
    }

    #[test]
    fn tiled_copy_matches_untiled_bitwise() {
        // 64x64 frame (65_536 bytes), factor 8: a 200_000 budget tiles 3x3
        // (see the hand computation below); a 4 GiB budget stays untiled.
        let probe_tiled = Arc::new(Probe::new());
        let tiled_lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe_tiled),
            8.0,
            0,
        ))]);
        let probe_plain = Arc::new(Probe::new());
        let plain_lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe_plain),
            8.0,
            0,
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![node("mod_m")];
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let tiled_out = render_ok(
            &mut tiled,
            &nodes,
            &tiled_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        let mut plain = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let plain_out = render_ok(
            &mut plain,
            &nodes,
            &plain_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(tiled_out.frame().as_slice(), plain_out.frame().as_slice());
        assert_eq!(tiled_out.frame().as_slice(), input.as_slice());
        // available = 200_000 - 2 * 65_536 = 68_928; singlebuffer = 8_616;
        // scale = 8_616 / 65_536 = 0.131 < 0.333, so sqrt shrink: 23x23
        // tiles, ceil(64 / 23) = 3 per side, 9 tiles, one process call each.
        assert_eq!(probe_tiled.calls(), 9);
        assert_eq!(probe_plain.calls(), 1);
        let regions = probe_tiled.regions();
        assert_eq!(regions.len(), 9);
        // The last column is boundary-clamped: 2 * 23 + 23 > 64, so 18 wide.
        assert!(
            regions
                .iter()
                .any(|(rin, _)| rin.x == 46 && rin.width == 18)
        );
    }

    #[test]
    fn module_without_tiling_flag_never_tiles() {
        // Same 64x64 frame (65_536 bytes), factor 8, 200_000 budget: the
        // flagged twin tiles 3x3 (see above), but this module carries no
        // flags, so the pipe renders it whole-frame with one process call.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeMem::without_tiling(
            "mod_m",
            Arc::clone(&probe),
            8.0,
            0,
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![node("mod_m")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let out = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(probe.calls(), 1);
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].process_calls, 1);
        assert!(!trace[0].hit);
    }

    #[test]
    fn module_with_tiling_flag_tiles_as_before() {
        // The flagged twin of the test above: same frame, budget, and
        // factor — the grid is the 3x3 from `tiled_copy_matches_untiled`,
        // proving the flag gate is the only change in behavior.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe),
            8.0,
            0,
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![node("mod_m")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let out = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(probe.calls(), 9);
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].process_calls, 9);
        assert!(!trace[0].hit);
    }

    #[test]
    fn tiled_position_matches_untiled_and_tiles_carry_overlap() {
        // FakePosition (factor 8, overlap 4) on 100x100 (160_000 bytes):
        // budget 400_000 tiles 6x6 (25x25 tiles, stride 17); the last column
        // clamps to 15 wide. Values depend only on absolute coordinates, so
        // tiled and untiled agree bitwise iff the good parts assemble right.
        let probe_tiled = Arc::new(Probe::new());
        let tiled_lookup = table(vec![Arc::new(FakePosition::new(
            "mod_p",
            Arc::clone(&probe_tiled),
        ))]);
        let probe_plain = Arc::new(Probe::new());
        let plain_lookup = table(vec![Arc::new(FakePosition::new(
            "mod_p",
            Arc::clone(&probe_plain),
        ))]);
        let image = image();
        let input = filled_frame(0, 0, 100, 100, 0.0);
        let nodes = vec![node("mod_p")];
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, 400_000, 0);
        let tiled_out = render_ok(
            &mut tiled,
            &nodes,
            &tiled_lookup,
            &image,
            &input,
            geom(0, 0, 100, 100),
        );
        let mut plain = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let plain_out = render_ok(
            &mut plain,
            &nodes,
            &plain_lookup,
            &image,
            &input,
            geom(0, 0, 100, 100),
        );
        assert_eq!(tiled_out.frame().as_slice(), plain_out.frame().as_slice());
        assert_eq!(probe_tiled.calls(), 36);
        assert_eq!(probe_plain.calls(), 1);
        let regions = probe_tiled.regions();
        // Every tile ran with its full input (overlap included): full tiles
        // are 25 wide, the clamped last column is 15.
        assert!(
            regions
                .iter()
                .all(|(rin, rout)| rin.width == rout.width && rin.height == rout.height)
        );
        assert!(regions.iter().any(|(rin, _)| rin.x == 0 && rin.width == 25));
        assert!(
            regions
                .iter()
                .any(|(rin, _)| rin.x == 85 && rin.width == 15)
        );
        // Overlap reaches the module: a middle tile's input starts a full
        // stride (17) in, so its first 4 columns overlap the neighbor.
        assert!(
            regions
                .iter()
                .any(|(rin, _)| rin.x == 17 && rin.width == 25)
        );
    }

    #[test]
    fn cancel_after_first_node_keeps_completed_planes() {
        // B1-b2 meaning: node 0's plane is complete under its
        // content-determined key, so the cancelled run keeps it; nodes 1-2
        // never ran and leave nothing behind.
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeCopy::new("mod_c", Arc::clone(&probes[2]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a"), node("mod_b"), node("mod_c")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        // Checks: entry, node 0, node 1...: firing on the third check cancels
        // after the first node ran.
        let checks = std::cell::Cell::new(0);
        let cancel = || {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        };
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Cancelled));
        assert_eq!(err.to_string(), "render cancelled");
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 0, 0)
        );
        // Node 0's plane is cached, complete: its key resolves and its bytes
        // equal the copied input. Nodes 1-2 have no entries.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(
            pipe.cache.peek(keys[0]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
        assert!(pipe.cache.peek(keys[1]).is_none());
        assert!(pipe.cache.peek(keys[2]).is_none());
        assert_eq!(pipe.budget().used(), 1_024);
        // A clean re-render hits node 0 and runs nodes 1-2 once each.
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 1, 1)
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn cancel_between_tiles_aborts_cleanly() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe),
            8.0,
            0,
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![node("mod_m")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        // Checks: entry, node, tile 0, tile 1...: firing on the fourth check
        // cancels after the first tile ran (9 tiles without cancel). The node
        // never finished, so its half-written plane stays out of the cache:
        // cancel keeps completed planes, never partial ones.
        let checks = std::cell::Cell::new(0);
        let cancel = || {
            checks.set(checks.get() + 1);
            checks.get() >= 4
        };
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 64, 64),
            cancel: &cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Cancelled));
        assert_eq!(probe.calls(), 1);
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }
    #[test]
    fn error_unknown_module_is_typed_and_restores_budget() {
        let lookup = table(vec![]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_missing")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(
            err,
            RenderError::Chain(crate::chain::ChainError::UnknownModule(_))
        ));
        assert!(err.to_string().contains("unknown module 'mod_missing'"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn error_invalid_params_is_typed_and_restores_budget() {
        let lookup = table(vec![Arc::new(FakeFail::new("mod_fail"))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_fail")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(
            err,
            RenderError::Chain(crate::chain::ChainError::Commit { .. })
        ));
        assert!(err.to_string().contains("mod_fail"));
        assert!(err.to_string().contains("invalid parameters"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn error_bad_roi_is_typed_and_restores_budget() {
        let lookup = table(vec![Arc::new(FakeBadRoi::new("mod_bad"))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_bad")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(
            err,
            RenderError::Chain(crate::chain::ChainError::BadRoi { .. })
        ));
        assert!(err.to_string().contains("bad roi"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn lossy_geometry_renders_without_a_round_trip_gate() {
        // 3/2 scaling loses pixels both ways (100 in, 66 needed): no gate
        // refuses it anymore — the run crops the base and processes.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeScaleCopy::new(
            "mod_mid",
            Arc::clone(&probe),
            3,
            2,
        ))]);
        let image = image();
        let input = filled_frame(0, 0, 150, 100, 0.5);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("mod_mid")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 100, 100),
        );
        assert_eq!(out.frame().extent(), extent(0, 0, 100, 100));
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 1.0f32.to_bits())
        );
        assert_eq!(probe.calls(), 1);
        let regions = probe.regions();
        assert_eq!(regions.len(), 1);
        assert_eq!(
            (
                regions[0].0.x,
                regions[0].0.y,
                regions[0].0.width,
                regions[0].0.height
            ),
            (0, 0, 66, 66)
        );
        // The base crop dropped after node 0: only the output stays cached.
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(pipe.budget().used(), 100 * 100 * 16);
    }

    #[test]
    fn error_color_gap_names_both_spaces() {
        let lookup = table(vec![
            Arc::new(
                FakeScale::new("mod_first", 1, 1).with_colors(ColorSpace::Rgb, ColorSpace::Lab),
            ),
            Arc::new(FakeScale::new("mod_second", 1, 1)),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_first"), node("mod_second")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(
            matches!(err, RenderError::ColorGap { .. }),
            "expected ColorGap, got {err:?}"
        );
        if let RenderError::ColorGap { after, from, to } = &err {
            assert_eq!(*after, 0);
            assert_eq!((*from, *to), (ColorSpace::Lab, ColorSpace::Rgb));
        }
        assert!(err.to_string().contains("Lab"));
        assert!(err.to_string().contains("Rgb"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    fn rec2020_converter() -> LabConverter {
        let profile = builtin_profile(BuiltinProfile::LinearRec2020).expect("profile");
        LabConverter::new(&profile, LUT_SAMPLES, Intent::Perceptual).expect("converter")
    }

    #[test]
    fn working_profile_step_converts_the_next_node_input() {
        let lookup = table(vec![
            Arc::new(
                FakeCopy::new("mod_pub", Arc::new(Probe::new()))
                    .with_work_profile(WorkProfile::Builtin(4)),
            ),
            Arc::new(
                FakeCopy::new("mod_lab", Arc::new(Probe::new()))
                    .with_colors(ColorSpace::Lab, ColorSpace::Lab),
            ),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut expected = input.as_slice().to_vec();
        rec2020_converter().convert_in_place(LabDirection::RgbToLab, &mut expected, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_pub"), node("mod_lab")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let out = pipe.render(&req).expect("render");
        assert_eq!(out.frame().as_slice(), expected.as_slice(), "untiled");
        // The upstream Rgb plane is never mutated: a single-node re-render
        // returns the source bytes again.
        let single = table(vec![Arc::new(
            FakeCopy::new("mod_pub", Arc::new(Probe::new()))
                .with_work_profile(WorkProfile::Builtin(4)),
        )]);
        let single_req = RenderRequest {
            nodes: &[node("mod_pub")],
            lookup: &single,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let cached = pipe.render(&single_req).expect("cached render");
        assert_eq!(cached.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn tiled_conversion_matches_the_whole_frame() {
        let lookup = table(vec![
            Arc::new(
                FakeCopy::new("mod_pub", Arc::new(Probe::new()))
                    .with_work_profile(WorkProfile::Builtin(4)),
            ),
            Arc::new(
                FakeCopy::new("mod_lab", Arc::new(Probe::new()))
                    .with_colors(ColorSpace::Lab, ColorSpace::Lab),
            ),
        ]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = [node("mod_pub"), node("mod_lab")];
        let no_cancel = || false;
        let frame_bytes = 64 * 64 * 4 * 4;
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, frame_bytes * 5 / 2, 0);
        let tiled_req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 64, 64),
            cancel: &no_cancel,
        };
        let tiled_out = tiled.render(&tiled_req).expect("tiled render");
        assert!(
            tiled
                .last_trace()
                .get(1)
                .is_some_and(|report| report.process_calls > 1),
            "the conversion step routes big frames to tiles"
        );
        let mut whole = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let whole_out = whole.render(&tiled_req).expect("whole render");
        assert_eq!(
            tiled_out.frame().as_slice(),
            whole_out.frame().as_slice(),
            "tiles and whole frame agree bitwise"
        );
    }

    #[test]
    fn unsupported_space_pair_still_gaps_with_a_profile() {
        let lookup = table(vec![
            Arc::new(
                FakeCopy::new("mod_hsl", Arc::new(Probe::new()))
                    .with_colors(ColorSpace::Hsl, ColorSpace::Hsl)
                    .with_work_profile(WorkProfile::Builtin(4)),
            ),
            Arc::new(
                FakeCopy::new("mod_lab", Arc::new(Probe::new()))
                    .with_colors(ColorSpace::Lab, ColorSpace::Lab),
            ),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_hsl"), node("mod_lab")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(
            matches!(
                err,
                RenderError::ColorGap {
                    from: ColorSpace::Hsl,
                    ..
                }
            ),
            "expected an Hsl gap, got {err:?}"
        );
    }

    #[test]
    fn error_module_backend_is_typed_and_restores_budget() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeBackendFail::new(
            "mod_boom",
            Arc::clone(&probe),
        ))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("mod_boom")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(
            matches!(err, RenderError::Node { .. }),
            "expected Node, got {err:?}"
        );
        if let RenderError::Node { id, tile, source } = &err {
            assert_eq!(id, "mod_boom");
            assert_eq!(*tile, None);
            assert!(matches!(
                source,
                lightamer_iop_traits::PipeError::Backend(_)
            ));
        }
        assert!(err.to_string().contains("backend error"));
        assert_eq!(probe.calls(), 1);
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn error_out_of_budget_returns_transient_bytes_after_full_eviction() {
        // B1-b2 meaning: the footprint pre-check now refuses frames no
        // budget this size can host, so a mid-run out-of-budget only happens
        // past evictable bytes — here two caller-held outputs pin the whole
        // 2048-byte budget while the cache holds one of their planes.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 2_048, 0);
        let no_cancel = || false;
        // Two photos, one 8x8 node each; the caller holds both outputs.
        let mut held = Vec::new();
        for input_id in [7u64, 8] {
            let req = RenderRequest {
                nodes: &[node("mod_a")],
                lookup: &lookup,
                image: &image,
                input: &input,
                input_id,
                process: 1,
                final_out: geom(0, 0, 8, 8),
                cancel: &no_cancel,
            };
            held.push(pipe.render(&req).unwrap());
        }
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(pipe.budget().used(), 2_048);
        // A third photo: its footprint fits, but make-room evicts the last
        // cache entry (freeing nothing — the caller holds that plane) and the
        // allocation still refuses, typed.
        let req = RenderRequest {
            nodes: &[node("mod_a")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 9,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::OutOfBudget { .. }));
        assert!(err.to_string().contains("out of budget"));
        assert_eq!(probe.calls(), 2);
        assert_eq!(pipe.cache_len(), 0);
        // The failed render leaves nothing: only the caller's two planes are
        // charged, and dropping them returns every byte.
        assert_eq!(pipe.budget().used(), 2_048);
        drop(held);
        assert_eq!(pipe.budget().used(), 0);
    }

    #[test]
    fn error_scale_mismatch_is_typed_and_restores_budget() {
        let lookup = table(vec![Arc::new(IdentityModule::new())]);
        let image = image();
        // Identity chain wanting 8x8 at scale 0.5: the head region keeps the
        // scale, and only scale-1.0 bases render (clip&zoom is not ported).
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("test_identity")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: GeomRoi::new(0, 0, 8, 8, 0.5).unwrap(),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::InputMismatch { .. }));
        assert!(err.to_string().contains("scale"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn base_crop_feeds_a_shrunk_head_from_the_subframe() {
        // ScaleCopy 2/1 wanting 8x8 needs 4x4 in: the run crops the 8x8
        // input down and the node processes from the crop.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeScaleCopy::new(
            "mod_shrink",
            Arc::clone(&probe),
            2,
            1,
        ))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("mod_shrink")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(out.frame().extent(), extent(0, 0, 8, 8));
        assert_eq!(probe.calls(), 1);
        let regions = probe.regions();
        assert_eq!(regions.len(), 1);
        assert_eq!(
            (
                regions[0].0.x,
                regions[0].0.y,
                regions[0].0.width,
                regions[0].0.height
            ),
            (0, 0, 4, 4)
        );
    }

    #[test]
    fn base_crop_feeds_a_shifted_head_the_matching_pixels() {
        // Identity wanting (2,1,4,4) of an 8x8 input: the cropped pixels
        // equal the input's sub-region, lane for lane.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_c", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("mod_c")],
            &lookup,
            &image,
            &input,
            geom(2, 1, 4, 4),
        );
        assert_eq!(out.frame().extent(), extent(2, 1, 4, 4));
        let src = input.as_slice();
        let dst = out.frame().as_slice();
        assert_eq!(dst.len(), 4 * 4 * 4);
        for y in 0..4 {
            for x in 0..4 {
                for c in 0..4 {
                    let want = src[((y + 1) * 8 + (x + 2)) * 4 + c];
                    assert_eq!(
                        dst[(y * 4 + x) * 4 + c].to_bits(),
                        want.to_bits(),
                        "pixel ({x},{y}) lane {c}"
                    );
                }
            }
        }
    }

    #[test]
    fn base_crop_zero_fills_what_the_frame_does_not_cover() {
        // Identity wanting 16x16 of an 8x8 input: covered pixels copy over,
        // everything else renders zero.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_c", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(
            &mut pipe,
            &[node("mod_c")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 16, 16),
        );
        assert_eq!(out.frame().extent(), extent(0, 0, 16, 16));
        let src = input.as_slice();
        let dst = out.frame().as_slice();
        assert_eq!(dst.len(), 16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                for c in 0..4 {
                    let got = dst[(y * 16 + x) * 4 + c];
                    if x < 8 && y < 8 {
                        let want = src[(y * 8 + x) * 4 + c];
                        assert_eq!(got.to_bits(), want.to_bits(), "pixel ({x},{y}) lane {c}");
                    } else {
                        assert_eq!(got.to_bits(), 0.0f32.to_bits(), "pixel ({x},{y}) lane {c}");
                    }
                }
            }
        }
    }

    #[test]
    fn sink_head_renders_without_reading_the_input() {
        // A source needs no input: the head region is empty, the base crop
        // is empty, and the output still lands on the row's final frame.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeSource::new(
            "mod_src",
            Arc::clone(&probe),
            8,
            8,
        ))]);
        let image = image();
        let input = pattern_frame(4, 4);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = [node("mod_src")];
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().extent(), extent(0, 0, 8, 8));
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 3.0f32.to_bits())
        );
        assert_eq!(probe.calls(), 1);
        // The row's final record agrees with the landed frame.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = dimensions(&chain, &geom(0, 0, 4, 4)).unwrap();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].buf_out, geom(0, 0, 8, 8));
    }

    #[test]
    fn repeated_renders_agree_bitwise_hit_or_miss() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeGain::new("mod_g", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(16, 16);
        let nodes = vec![gain_node("mod_g", 1.5)];
        // Miss, then hit on the same pipe.
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let miss = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 16, 16),
        );
        let hit = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 16, 16),
        );
        assert_eq!(probe.calls(), 1);
        assert_eq!(hit.frame().as_slice(), miss.frame().as_slice());
        // A second miss on a fresh pipe agrees too.
        let mut fresh = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let again = render_ok(
            &mut fresh,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 16, 16),
        );
        assert_eq!(again.frame().as_slice(), miss.frame().as_slice());
    }

    #[test]
    fn one_thread_and_many_threads_agree_bitwise() {
        // Identity copies rows through the rayon helper: one lane or many,
        // the bytes are the same.
        let lookup = table(vec![Arc::new(IdentityModule::new())]);
        let image = image();
        let input = pattern_frame(32, 32);
        let nodes = vec![node("test_identity")];
        let one = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap();
        let many = rayon::ThreadPoolBuilder::new()
            .num_threads(8)
            .build()
            .unwrap();
        let solo = one.install(|| {
            let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
            render_ok(
                &mut pipe,
                &nodes,
                &lookup,
                &image,
                &input,
                geom(0, 0, 32, 32),
            )
        });
        let parallel = many.install(|| {
            let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
            render_ok(
                &mut pipe,
                &nodes,
                &lookup,
                &image,
                &input,
                geom(0, 0, 32, 32),
            )
        });
        assert_eq!(solo.frame().as_slice(), parallel.frame().as_slice());
        assert_eq!(solo.frame().as_slice(), input.as_slice());
    }
    /// Quiet-machine probe mirroring `Scripts/rust-budget.sh:load_busy`:
    /// returns the load line when the machine is quiet, `None` when the gate
    /// must not run (guard refuses or load1 per cpu tops 1.0).
    fn quiet_line(label: &str) -> Option<String> {
        let uptime = std::process::Command::new("uptime").output().ok()?;
        let text = String::from_utf8_lossy(&uptime.stdout).into_owned();
        let load_text = text
            .split("load averages:")
            .nth(1)
            .or_else(|| text.split("load average:").nth(1))?;
        let one_minute: f64 = load_text
            .split([',', ' '])
            .find_map(|part| part.trim().parse().ok())?;
        let ncpu = std::process::Command::new("sysctl")
            .args(["-n", "hw.ncpu"])
            .output()
            .ok()
            .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse().ok())
            .or_else(|| {
                std::process::Command::new("nproc")
                    .output()
                    .ok()
                    .and_then(|out| String::from_utf8_lossy(&out.stdout).trim().parse().ok())
            })
            .unwrap_or(4u32);
        let guard = format!(
            "{}/../../Scripts/machine-guard.sh",
            env!("CARGO_MANIFEST_DIR")
        );
        let guard_ok = std::process::Command::new(&guard)
            .output()
            .is_ok_and(|out| out.status.success());
        let line = format!("{label} load: load1={one_minute} ncpu={ncpu} guard_ok={guard_ok}");
        if !guard_ok || one_minute / f64::from(ncpu) > 1.0 {
            return None;
        }
        Some(line)
    }

    /// Peak resident set of this process in bytes (macOS `ru_maxrss`).
    #[expect(unsafe_code)] // one getrusage call; the contract is in the SAFETY comment below
    fn peak_rss_bytes() -> u64 {
        // SAFETY: `getrusage` writes a plain struct through a live pointer;
        // a failure (never observed) reports zero instead of a number.
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        let ok = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) == 0 };
        if !ok {
            return 0;
        }
        let usage = unsafe { usage.assume_init() };
        u64::try_from(usage.ru_maxrss).unwrap_or(0)
    }

    fn median_ms(mut samples: Vec<std::time::Duration>) -> f64 {
        samples.sort_unstable();
        let mid = samples.len() / 2;
        samples[mid].as_secs_f64() * 1_000.0
    }

    /// The 61 MP caller-built input shared by the idle timing tests (9504x6336
    /// float32 RGBA, ≈0.9 GiB; building it stays out of the clock).
    fn mp61_input() -> Frame {
        const WIDTH: u32 = 9504;
        const HEIGHT: u32 = 6336;
        let len = WIDTH as usize * HEIGHT as usize * 4;
        let mut buf = vec![0.25f32; len];
        buf[0] = 1.0;
        buf[len - 1] = -3.0;
        Frame::from_parts(buf, extent(0, 0, WIDTH, HEIGHT), PixelFormat::RgbaF32Premul).unwrap()
    }

    /// Idle timing: one 61 MP identity render (9504x6336 float32 RGBA), miss
    /// and hit medians over five rounds each, plus peak RSS. Ignored by
    /// default; run it on a quiet machine in release mode:
    /// `cargo test --release -p lightamer-pipeline --locked -- --ignored idle_61mp`.
    #[test]
    #[ignore = "timing bench: needs a quiet machine and a release build"]
    fn idle_61mp_reports_miss_and_hit_medians() {
        const WIDTH: u32 = 9504;
        const HEIGHT: u32 = 6336;
        const GATE_MISS_MS: f64 = 200.0;
        const STOP_RSS_BYTES: u64 = 4 * 1024 * 1024 * 1024;
        let Some(line) = quiet_line("idle 61mp") else {
            println!("idle-61mp = UNRELIABLE (machine busy; see load line) SKIP-GATE");
            return;
        };
        println!("idle-61mp {line}");
        // Input and decode stay out of the clock: the frame is caller-built.
        let len = WIDTH as usize * HEIGHT as usize * 4;
        let mut buf = vec![0.25f32; len];
        buf[0] = 1.0;
        buf[len - 1] = -3.0;
        let input = Frame::from_parts(buf, extent(0, 0, WIDTH, HEIGHT), PixelFormat::RgbaF32Premul)
            .unwrap();
        let lookup = table(vec![Arc::new(IdentityModule::new())]);
        let image = image();
        let nodes = vec![node("test_identity")];
        let final_out = GeomRoi::new(0, 0, 9504, 6336, 1.0).unwrap();
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out,
            cancel: &no_cancel,
        };
        // Misses: a fresh pipe every round (cold cache). The floor is the
        // Full value at 16 GiB (128 MiB); the fit check keeps this untiled.
        let mut misses = Vec::with_capacity(5);
        for _ in 0..5 {
            let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 4 * GIB, 128 * 1024 * 1024);
            let start = std::time::Instant::now();
            let out = pipe.render(&req).unwrap();
            misses.push(start.elapsed());
            assert_eq!(out.frame().as_slice(), input.as_slice());
        }
        // Hits: one warm pipe, re-rendered.
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 4 * GIB, 128 * 1024 * 1024);
        let warm = pipe.render(&req).unwrap();
        assert_eq!(warm.frame().as_slice(), input.as_slice());
        let mut hits = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let out = pipe.render(&req).unwrap();
            hits.push(start.elapsed());
            assert_eq!(out.frame().as_slice(), input.as_slice());
        }
        let miss_ms = median_ms(misses);
        let hit_ms = median_ms(hits);
        let peak = peak_rss_bytes();
        println!(
            "idle-61mp miss median = {miss_ms:.1}ms over 5 rounds (gate <={GATE_MISS_MS:.0}ms)"
        );
        println!("idle-61mp hit median = {hit_ms:.3}ms over 5 rounds");
        println!("idle-61mp peak rss = {}MB", peak / 1024 / 1024);
        assert!(
            peak < STOP_RSS_BYTES,
            "peak rss {peak} tops the 4 GiB stop line"
        );
        assert!(
            miss_ms <= GATE_MISS_MS,
            "miss median {miss_ms:.1}ms tops the 200ms gate"
        );
    }
    /// Idle timing, five nodes: 61 MP through five identity nodes on the Full
    /// quota a 16 GiB machine derives (`2_748_779_069` B budget, 128 MiB floor).
    /// B1-b stages every node's plane to the end of the run, so this peaks at
    /// five frames (≈4.5 GiB) and fails out of budget; B1-b2 inserts each
    /// plane as its node completes and must render it. Ignored by default; run
    /// it on a quiet machine in release mode:
    /// `cargo test --release -p lightamer-pipeline --locked -- --ignored idle_61mp_five_nodes`.
    #[test]
    #[ignore = "timing bench: needs a quiet machine and a release build"]
    fn idle_61mp_five_nodes_reports_miss_median() {
        const BUDGET_16GIB_FULL: u64 = 2_748_779_069;
        const FLOOR_16GIB_FULL: u64 = 128 * 1024 * 1024;
        const GATE_MISS_MS: f64 = 1_000.0;
        const STOP_RSS_BYTES: u64 = 4 * 1024 * 1024 * 1024;
        let Some(line) = quiet_line("idle 61mp five nodes") else {
            println!("idle-61mp-five = UNRELIABLE (machine busy; see load line) SKIP-GATE");
            return;
        };
        println!("idle-61mp-five {line}");
        let input = mp61_input();
        let lookup = table(vec![Arc::new(IdentityModule::new())]);
        let image = image();
        let nodes = vec![node("test_identity"); 5];
        let final_out = GeomRoi::new(0, 0, 9504, 6336, 1.0).unwrap();
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out,
            cancel: &no_cancel,
        };
        // Misses: a fresh pipe every round (cold cache).
        let mut misses = Vec::with_capacity(5);
        for _ in 0..5 {
            let mut pipe =
                Pipe::with_budget_and_floor(PipeKind::Full, BUDGET_16GIB_FULL, FLOOR_16GIB_FULL);
            let start = std::time::Instant::now();
            let out = pipe.render(&req).unwrap();
            misses.push(start.elapsed());
            assert_eq!(out.frame().as_slice(), input.as_slice());
        }
        let miss_ms = median_ms(misses);
        let peak = peak_rss_bytes();
        println!(
            "idle-61mp-five miss median = {miss_ms:.1}ms over 5 rounds (gate <={GATE_MISS_MS:.0}ms)"
        );
        println!("idle-61mp-five peak rss = {}MB", peak / 1024 / 1024);
        assert!(
            peak < STOP_RSS_BYTES,
            "peak rss {peak} tops the 4 GiB stop line"
        );
        assert!(
            miss_ms <= GATE_MISS_MS,
            "miss median {miss_ms:.1}ms tops the 1000ms gate"
        );
    }

    #[test]
    fn error_frame_overflow_is_typed_and_restores_budget() {
        // i32::MAX squared fits u64 but not times 16 bytes: the byte count
        // overflows before any plane is allocated.
        let lookup = table(vec![Arc::new(IdentityModule::new())]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &[node("test_identity")],
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: GeomRoi::new(0, 0, i32::MAX, i32::MAX, 1.0).unwrap(),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Frame { .. }));
        assert!(err.to_string().contains("overflows"));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn warm_cache_cancel_keeps_completed_planes() {
        // B1-b2 meaning: same assertions as B1-b, new reason — node 0 hits
        // (no process call, recency touched at once) and node 1 never runs,
        // so both completed planes stay cached, complete.
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes = vec![node("mod_a"), node("mod_b")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(pipe.cache_len(), 2);
        // Same request, cancelled at the second node: node 0 hits, node 1
        // never runs and adds nothing.
        let checks = std::cell::Cell::new(0);
        let cancel = || {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        };
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Cancelled));
        assert_eq!((probes[0].calls(), probes[1].calls()), (1, 1));
        assert_eq!(pipe.cache_len(), 2);
        assert_eq!(pipe.budget().used(), 2 * 1_024);
        // Both entries resolve under their keys with the copied bytes.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        assert_eq!(
            pipe.cache.peek(keys[0]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
        assert_eq!(
            pipe.cache.peek(keys[1]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
    }
    /// Renders `nodes` on `pipe` under `input_id` with no cancellation.
    fn render_with_id(
        pipe: &mut Pipe,
        nodes: &[PipeNode],
        lookup: &impl crate::chain::ModuleLookup,
        image: &ImageInfo,
        input: &Frame,
        input_id: u64,
        final_out: GeomRoi,
    ) -> super::OutputFrame {
        let no_cancel = || false;
        let req = RenderRequest {
            nodes,
            lookup,
            image,
            input,
            input_id,
            process: 1,
            final_out,
            cancel: &no_cancel,
        };
        pipe.render(&req).unwrap()
    }

    /// Six chained copy fakes (`mod_a`..`mod_f`) with one probe each.
    fn six_copies() -> (
        [Arc<Probe>; 6],
        std::collections::HashMap<String, crate::chain::SharedModule>,
        Vec<PipeNode>,
    ) {
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeCopy::new("mod_c", Arc::clone(&probes[2]))),
            Arc::new(FakeCopy::new("mod_d", Arc::clone(&probes[3]))),
            Arc::new(FakeCopy::new("mod_e", Arc::clone(&probes[4]))),
            Arc::new(FakeCopy::new("mod_f", Arc::clone(&probes[5]))),
        ]);
        let nodes = vec![
            node("mod_a"),
            node("mod_b"),
            node("mod_c"),
            node("mod_d"),
            node("mod_e"),
            node("mod_f"),
        ];
        (probes, lookup, nodes)
    }

    /// Six chained gain fakes with per-node gains and one probe each.
    fn six_gains(
        gains: [f64; 6],
    ) -> (
        [Arc<Probe>; 6],
        std::collections::HashMap<String, crate::chain::SharedModule>,
        Vec<PipeNode>,
    ) {
        let ids = ["mod_a", "mod_b", "mod_c", "mod_d", "mod_e", "mod_f"];
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let lookup = table(vec![
            Arc::new(FakeGain::new(ids[0], Arc::clone(&probes[0]))),
            Arc::new(FakeGain::new(ids[1], Arc::clone(&probes[1]))),
            Arc::new(FakeGain::new(ids[2], Arc::clone(&probes[2]))),
            Arc::new(FakeGain::new(ids[3], Arc::clone(&probes[3]))),
            Arc::new(FakeGain::new(ids[4], Arc::clone(&probes[4]))),
            Arc::new(FakeGain::new(ids[5], Arc::clone(&probes[5]))),
        ]);
        let nodes = vec![
            gain_node(ids[0], gains[0]),
            gain_node(ids[1], gains[1]),
            gain_node(ids[2], gains[2]),
            gain_node(ids[3], gains[3]),
            gain_node(ids[4], gains[4]),
            gain_node(ids[5], gains[5]),
        ];
        (probes, lookup, nodes)
    }

    #[test]
    fn six_node_chain_renders_within_three_frame_budget() {
        // Six 8x8 planes (1024 bytes each) on a 3072-byte budget: B1-b staged
        // all six to the end of the run and refused; B1-b2 inserts each
        // finished plane at once, so the peak is two frames plus the
        // half-budget cache and the render succeeds.
        let (probes, lookup, nodes) = six_copies();
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 3_072, 0);
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().as_slice(), input.as_slice());
        for probe in &probes {
            assert_eq!(probe.calls(), 1);
        }
        // The 1536-byte half-budget cap keeps one plane: the last insert
        // evicted the rest, and the output shares it.
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(pipe.budget().used(), 1_024);
    }

    #[test]
    fn cancel_after_third_node_keeps_completed_planes() {
        // Cancelling at the fourth node keeps the first three planes — each
        // complete under its key — and nothing else.
        let (probes, lookup, nodes) = six_copies();
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        // Checks: entry, nodes 0-2, node 3...: firing on the fifth check
        // cancels before the fourth node runs.
        let checks = std::cell::Cell::new(0);
        let cancel = || {
            checks.set(checks.get() + 1);
            checks.get() >= 5
        };
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Cancelled));
        assert_eq!(
            (
                probes[0].calls(),
                probes[1].calls(),
                probes[2].calls(),
                probes[3].calls(),
                probes[4].calls(),
                probes[5].calls()
            ),
            (1, 1, 1, 0, 0, 0)
        );
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        assert_eq!(pipe.cache_len(), 3);
        for key in keys.iter().take(3) {
            assert_eq!(
                pipe.cache.peek(*key).unwrap().plane.frame.as_slice(),
                input.as_slice()
            );
        }
        for key in keys.iter().skip(3) {
            assert!(pipe.cache.peek(*key).is_none());
        }
        assert_eq!(pipe.budget().used(), 3_072);
        // A clean re-render hits the first three and runs the last three.
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        for probe in &probes {
            assert_eq!(probe.calls(), 1);
        }
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn error_after_completed_nodes_keeps_completed_planes() {
        // Nodes 0-1 finish, node 2 fails its process: the error is typed and
        // the two finished planes stay cached, complete; swapping in a
        // working node 2 reuses them (their keys never changed).
        let probes = [
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
            Arc::new(Probe::new()),
        ];
        let failing = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeBackendFail::new("mod_boom", Arc::clone(&probes[2]))),
        ]);
        let fixed = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeCopy::new("mod_c", Arc::clone(&probes[2]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let nodes_failing = vec![node("mod_a"), node("mod_b"), node("mod_boom")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &nodes_failing,
            lookup: &failing,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(err, RenderError::Node { .. }));
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 1, 1)
        );
        let chain = crate::chain::build_chain(
            &failing,
            &nodes_failing,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(
            PipeKind::Full,
            7,
            1,
            &image,
            &nodes_failing,
            &geos,
        );
        assert_eq!(pipe.cache_len(), 2);
        assert_eq!(
            pipe.cache.peek(keys[0]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
        assert_eq!(
            pipe.cache.peek(keys[1]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
        assert!(pipe.cache.peek(keys[2]).is_none());
        assert_eq!(pipe.budget().used(), 2_048);
        // The fixed chain reuses nodes 0-1 (same keys) and runs only node 2.
        let nodes_fixed = vec![node("mod_a"), node("mod_b"), node("mod_c")];
        let chain = crate::chain::build_chain(
            &fixed,
            &nodes_fixed,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let fixed_keys =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes_fixed, &geos);
        assert_eq!(fixed_keys[0], keys[0]);
        assert_eq!(fixed_keys[1], keys[1]);
        let out = render_ok(
            &mut pipe,
            &nodes_fixed,
            &fixed,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(
            (probes[0].calls(), probes[1].calls(), probes[2].calls()),
            (1, 1, 2)
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn render_level_eviction_takes_oldest_first() {
        // 4096-byte budget: the cache keeps two 8x8 planes. Photo A fills it
        // with two nodes; photo B's single node then evicts A's oldest entry
        // while its newer one survives.
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 4_096, 0);
        let nodes_a = vec![node("mod_a"), node("mod_a")];
        render_with_id(
            &mut pipe,
            &nodes_a,
            &lookup,
            &image,
            &input,
            7,
            geom(0, 0, 8, 8),
        );
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes_a,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys_a =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes_a, &geos);
        assert_eq!(pipe.cache_len(), 2);
        let nodes_b = vec![node("mod_a")];
        let out = render_with_id(
            &mut pipe,
            &nodes_b,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes_b,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys_b =
            crate::cache::chain_keys_with_image(PipeKind::Full, 9, 1, &image, &nodes_b, &geos);
        // Oldest first: A's node 1 entry (oldest after the success-touch
        // reversal) yields, node 0 survives beside B.
        assert!(pipe.cache.peek(keys_a[1]).is_none());
        assert_eq!(
            pipe.cache.peek(keys_a[0]).unwrap().plane.frame.as_slice(),
            input.as_slice()
        );
        assert!(pipe.cache.peek(keys_b[0]).is_some());
        assert_eq!(pipe.cache_len(), 2);
        assert_eq!(pipe.budget().used(), 2_048);
    }

    #[test]
    fn allocation_evicts_cache_until_plane_fits() {
        // 2560-byte budget: photo A caches one 8x8 plane (1024 bytes); photo
        // B's 8x16 plane (2048 bytes) does not fit beside it, so make-room
        // evicts A's entry and the render succeeds uncached (2048 tops the
        // 1280-byte half-budget cap).
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 2_560, 0);
        let input_a = pattern_frame(8, 8);
        let nodes = vec![node("mod_a")];
        render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input_a,
            7,
            geom(0, 0, 8, 8),
        );
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys_a =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(pipe.budget().used(), 1_024);
        let input_b = pattern_frame(8, 16);
        let out = render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input_b,
            9,
            geom(0, 0, 8, 16),
        );
        assert_eq!(out.frame().as_slice(), input_b.as_slice());
        assert_eq!(probe.calls(), 2);
        assert!(pipe.cache.peek(keys_a[0]).is_none());
        assert_eq!(pipe.cache_len(), 0);
        assert_eq!(pipe.budget().used(), 2_048);
        drop(out);
        assert_eq!(pipe.budget().used(), 0);
    }

    #[test]
    fn make_room_evicts_around_planes_hit_this_run() {
        // 10240-byte budget, half-budget cache of 5120: photo A caches two
        // 8x8 planes; the same photo scaled 3x then hits node 0 (protected)
        // and make-room evicts only the stale node 1 entry for the 24x24
        // plane (9216 bytes), which stays uncached past the cap.
        let copy_probe = Arc::new(Probe::new());
        let scale_probe = Arc::new(Probe::new());
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&copy_probe))),
            Arc::new(FakeScaleCopy::new("mod_s", Arc::clone(&scale_probe), 3, 1)),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 10_240, 0);
        let nodes_a = vec![node("mod_a"), node("mod_a")];
        render_with_id(
            &mut pipe,
            &nodes_a,
            &lookup,
            &image,
            &input,
            7,
            geom(0, 0, 8, 8),
        );
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes_a,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys_a =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes_a, &geos);
        let held_a0 = pipe.cache.peek(keys_a[0]).unwrap().plane;
        let nodes_b = vec![node("mod_a"), node("mod_s")];
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes_b,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &GeomRoi::new(0, 0, 24, 24, 1.0).unwrap(), &dims).unwrap();
        let keys_b =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes_b, &geos);
        // Same photo, same node 0 prefix: the hit key never moved.
        assert_eq!(keys_b[0], keys_a[0]);
        let out = render_with_id(
            &mut pipe,
            &nodes_b,
            &lookup,
            &image,
            &input,
            7,
            GeomRoi::new(0, 0, 24, 24, 1.0).unwrap(),
        );
        assert_eq!(out.frame().as_slice().len(), 24 * 24 * 4);
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 1.0f32.to_bits())
        );
        // Node 0 hit (no third copy call); the scaler ran once.
        assert_eq!(copy_probe.calls(), 2);
        assert_eq!(scale_probe.calls(), 1);
        // Make-room took the stale entry; the hit entry survived with the
        // same allocation.
        assert!(pipe.cache.peek(keys_a[1]).is_none());
        let kept = pipe.cache.peek(keys_a[0]).unwrap().plane;
        assert!(Arc::ptr_eq(&held_a0, &kept));
        assert_eq!(pipe.cache_len(), 1);
        assert_eq!(pipe.budget().used(), 10_240);
        drop(out);
        drop(held_a0);
        drop(kept);
        assert_eq!(pipe.budget().used(), 1_024);
    }

    #[test]
    fn pipe_reports_max_frame_bytes_per_kind() {
        // (budget − 2 × floor) / 2 at the 16 GiB derivations, pinned exactly.
        const MIB: u64 = 1024 * 1024;
        let total = 1024 * MIB * 16;
        for (kind, budget, floor, max) in [
            (PipeKind::Full, 2_748_779_069, 128 * MIB, 1_240_171_806),
            (PipeKind::Export, 2_748_779_069, 128 * MIB, 1_240_171_806),
            (PipeKind::Preview, 858_993_459, 64 * MIB, 362_387_865),
            (PipeKind::Thumbnail, 515_396_075, 32 * MIB, 224_143_605),
        ] {
            let quota = crate::kinds::quota_for(kind, total);
            assert_eq!(quota.memory_budget, budget, "{kind:?}");
            let floor_got = crate::kinds::singlebuffer_floor(kind, total);
            assert_eq!(floor_got, floor, "{kind:?}");
            let pipe = Pipe::with_budget_and_floor(kind, budget, floor);
            assert_eq!(pipe.max_frame_bytes(), max, "{kind:?}");
        }
        // Floor zero: exactly half the budget. A floor past half the budget
        // saturates the maximum at zero instead of underflowing.
        let pipe = Pipe::with_budget_and_floor(PipeKind::Full, 2_048, 0);
        assert_eq!(pipe.max_frame_bytes(), 1_024);
        let pipe = Pipe::with_budget_and_floor(PipeKind::Full, 2_048, 2_048);
        assert_eq!(pipe.max_frame_bytes(), 0);
    }

    #[test]
    fn renders_at_max_frame_boundary_succeed_per_kind() {
        // Budget 2048, floor 0: the maximum is 1024, and a two-node 8x8 chain
        // (node 1 needs exactly input + output = 2048) renders on every kind.
        for kind in [
            PipeKind::Full,
            PipeKind::Export,
            PipeKind::Preview,
            PipeKind::Thumbnail,
        ] {
            let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
            let lookup = table(vec![
                Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
                Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
            ]);
            let image = image();
            let input = pattern_frame(8, 8);
            let nodes = vec![node("mod_a"), node("mod_b")];
            let mut pipe = Pipe::with_budget_and_floor(kind, 2_048, 0);
            assert_eq!(pipe.max_frame_bytes(), 1_024, "{kind:?}");
            let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
            assert_eq!(out.frame().as_slice(), input.as_slice(), "{kind:?}");
            assert_eq!((probes[0].calls(), probes[1].calls()), (1, 1), "{kind:?}");
            assert!(pipe.budget().used() <= 2_048, "{kind:?}");
        }
    }

    #[test]
    fn oversized_frame_is_typed_and_leaves_no_trace() {
        // Node 1 needs input + output = 2048 bytes; a 2047-byte budget
        // refuses before anything runs: no process call, no bytes charged,
        // nothing cached.
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeCopy::new("mod_b", Arc::clone(&probes[1]))),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 2_047, 0);
        let no_cancel = || false;
        let nodes = vec![node("mod_a"), node("mod_b")];
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(
            err,
            RenderError::FrameTooLarge {
                node: 1,
                need_bytes: 2_048,
                budget_bytes: 2_047
            }
        ));
        assert!(err.to_string().contains("too large"));
        assert_eq!((probes[0].calls(), probes[1].calls()), (0, 0));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
        // A single node that alone tops the budget names node 0.
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 1_023, 0);
        let nodes = vec![node("mod_a")];
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        let err = pipe.render(&req).unwrap_err();
        assert!(matches!(
            err,
            RenderError::FrameTooLarge {
                node: 0,
                need_bytes: 1_024,
                budget_bytes: 1_023
            }
        ));
        assert_eq!(pipe.budget().used(), 0);
        assert_eq!(pipe.cache_len(), 0);
    }

    #[test]
    fn cross_photo_eviction_then_selective_recompute() {
        // Fix 1 + fix 2 strung together on a budget that fits three 8x8
        // frames (3072 bytes): photo A fills the cache, photo B's six-node
        // chain renders through it (A's entries yield), and — on a roomy pipe
        // holding the same six-node shape — editing node 2 recomputes only
        // nodes 2-5. One pipe cannot show both: the tight pipe's half-budget
        // cache keeps a single plane, so no six-node prefix survives it; the
        // roomy leg pins the recompute shape the tight leg's keys already
        // determine.
        let (probes, lookup, nodes) = six_gains([2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut tight = Pipe::with_budget_and_floor(PipeKind::Full, 3_072, 0);
        // Photo A fills the cache (one plane: the half-budget cap binds).
        let out_a = render_with_id(
            &mut tight,
            &nodes,
            &lookup,
            &image,
            &input,
            7,
            geom(0, 0, 8, 8),
        );
        assert_eq!(tight.cache_len(), 1);
        // Photo B's six-node chain renders through A's entries.
        let out_b = render_with_id(
            &mut tight,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let product = 2.0f32 * 3.0 * 4.0 * 5.0 * 6.0 * 7.0;
        assert!(
            out_b
                .frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == product.to_bits())
        );
        // A's entries are all gone; the budget never topped.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys_a =
            crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        for key in &keys_a {
            assert!(tight.cache.peek(*key).is_none());
        }
        assert_eq!(tight.cache_len(), 1);
        assert!(tight.budget().used() <= 3_072);
        for probe in &probes {
            assert_eq!(probe.calls(), 2);
        }
        drop(out_a);
        drop(out_b);
        // Roomy leg: the same six-node shape, editing node 2 hits nodes 0-1
        // and recomputes nodes 2-5.
        let (probes, lookup, nodes) = six_gains([2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let mut roomy = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_with_id(
            &mut roomy,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let mut edited = nodes.clone();
        edited[2] = gain_node("mod_c", 8.0);
        let out = render_with_id(
            &mut roomy,
            &edited,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let calls: Vec<usize> = probes.iter().map(|probe| probe.calls()).collect();
        assert_eq!(calls, vec![1, 1, 2, 2, 2, 2]);
        let product = 2.0f32 * 3.0 * 8.0 * 5.0 * 6.0 * 7.0;
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == product.to_bits())
        );
    }
    #[test]
    fn trace_reports_miss_then_hit_with_matching_call_counts() {
        let (probes, lookup, nodes) = six_gains([2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 6);
        for (index, report) in trace.iter().enumerate() {
            assert!(!report.hit, "node {index} should miss cold");
            assert_eq!(report.process_calls, 1);
            assert!(report.millis >= 0.0);
            assert_eq!(report.multi, 0);
        }
        assert_eq!(trace[0].id, "mod_a");
        assert_eq!(trace[5].id, "mod_f");
        render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 6);
        for (index, report) in trace.iter().enumerate() {
            assert!(report.hit, "node {index} should hit warm");
            assert_eq!(report.process_calls, 0);
            assert_eq!(report.millis.to_bits(), 0.0f64.to_bits());
        }
        for probe in &probes {
            assert_eq!(probe.calls(), 1);
        }
    }

    #[test]
    fn trace_reports_partial_recompute_after_param_edit() {
        let (probes, lookup, nodes) = six_gains([2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let mut edited = nodes.clone();
        edited[2] = gain_node("mod_c", 8.0);
        render_with_id(
            &mut pipe,
            &edited,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let trace = pipe.last_trace();
        let hits: Vec<bool> = trace.iter().map(|report| report.hit).collect();
        assert_eq!(hits, vec![true, true, false, false, false, false]);
        let calls: Vec<usize> = probes.iter().map(|probe| probe.calls()).collect();
        assert_eq!(calls, vec![1, 1, 2, 2, 2, 2]);
        for report in trace.iter().filter(|report| !report.hit) {
            assert_eq!(report.process_calls, 1);
        }
    }

    #[test]
    fn trace_counts_tiles_for_tiled_nodes() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe),
            8.0,
            0,
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        render_ok(
            &mut pipe,
            &[node("mod_m")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 1);
        assert!(!trace[0].hit);
        assert_eq!(trace[0].process_calls, 9);
        assert_eq!(probe.calls(), 9);
        assert!(trace[0].millis >= 0.0);
    }

    #[test]
    fn trace_keeps_completed_prefix_on_failure() {
        let probe_ok = Arc::new(Probe::new());
        let probe_boom = Arc::new(Probe::new());
        let lookup = table(vec![
            Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe_ok))),
            Arc::new(FakeBackendFail::new("mod_boom", Arc::clone(&probe_boom))),
        ]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_a"), node("mod_boom")];
        let no_cancel = || false;
        let req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 8, 8),
            cancel: &no_cancel,
        };
        assert!(pipe.render(&req).is_err());
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].id, "mod_a");
        assert!(!trace[0].hit);
        assert_eq!(trace[0].process_calls, 1);
        assert_eq!(probe_ok.calls(), 1);
    }

    #[test]
    fn trace_is_empty_for_empty_chain() {
        let lookup = table(vec![]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_ok(&mut pipe, &[], &lookup, &image, &input, geom(0, 0, 8, 8));
        assert!(pipe.last_trace().is_empty());
    }
    fn mono_image() -> ImageInfo {
        ImageInfo::new(64, 64, ColorSpace::Raw)
            .with_format(lightamer_iop_traits::PixelFormat::MonoF32)
    }

    fn mono_filled_frame(x: i32, y: i32, w: u32, h: u32, value: f32) -> Frame {
        let len = w as usize * h as usize;
        Frame::from_parts(vec![value; len], extent(x, y, w, h), PixelFormat::MonoF32).unwrap()
    }

    #[expect(clippy::cast_precision_loss)] // test frames are small; the conversion is exact
    fn mono_pattern_frame(w: u32, h: u32) -> Frame {
        let len = w as usize * h as usize;
        let buf: Vec<f32> = (0..len).map(|i| i as f32 * 0.125 - 3.0).collect();
        Frame::from_parts(buf, extent(0, 0, w, h), PixelFormat::MonoF32).unwrap()
    }

    #[test]
    fn mono_empty_chain_copies_bitwise() {
        let lookup = table(vec![]);
        let image = mono_image();
        let input = mono_pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(&mut pipe, &[], &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().format(), PixelFormat::MonoF32);
        assert_eq!(out.frame().as_slice(), input.as_slice());
    }

    #[test]
    fn mono_gain_chain_doubles_every_lane() {
        let lookup = table(vec![Arc::new(FakeGain::new(
            "mod_g",
            Arc::new(Probe::new()),
        ))]);
        let image = mono_image();
        let input = mono_pattern_frame(8, 8);
        let nodes = vec![gain_node("mod_g", 2.0)];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().format(), PixelFormat::MonoF32);
        let got = out.frame().as_slice();
        let want: Vec<f32> = input.as_slice().iter().map(|v| v * 2.0).collect();
        assert_eq!(got, want.as_slice());
        assert_eq!(pipe.budget().used(), 8 * 8 * 4);
    }

    #[test]
    fn mono_tiled_copy_matches_untiled_bitwise() {
        // 64x64 mono (16_384 bytes), factor 8: a 40_000 budget tiles 5x5
        // (available = 40_000 - 2 * 16_384 = 7_232; single = 904; scale =
        // 904 / 16_384 = 0.055 < 0.333, so sqrt shrink: 15x15 tiles,
        // ceil(64 / 15) = 5 per side, 25 tiles); a 4 GiB budget stays untiled.
        let probe_tiled = Arc::new(Probe::new());
        let tiled_lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe_tiled),
            8.0,
            0,
        ))]);
        let probe_plain = Arc::new(Probe::new());
        let plain_lookup = table(vec![Arc::new(FakeMem::new(
            "mod_m",
            Arc::clone(&probe_plain),
            8.0,
            0,
        ))]);
        let image = mono_image();
        let input = mono_pattern_frame(64, 64);
        let nodes = vec![node("mod_m")];
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, 40_000, 0);
        let tiled_out = render_ok(
            &mut tiled,
            &nodes,
            &tiled_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        let mut plain = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let plain_out = render_ok(
            &mut plain,
            &nodes,
            &plain_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(tiled_out.frame().format(), PixelFormat::MonoF32);
        assert_eq!(tiled_out.frame().as_slice(), plain_out.frame().as_slice());
        assert_eq!(tiled_out.frame().as_slice(), input.as_slice());
        assert_eq!(probe_tiled.calls(), 25);
        assert_eq!(probe_plain.calls(), 1);
    }

    /// Test module declaring mono-in/RGBA-out: replicates its single lane.
    struct MonoToRgba {
        desc: lightamer_iop_traits::ModuleDesc,
    }

    struct MonoToRgbaCommit;

    impl lightamer_iop_traits::IopModule for MonoToRgba {
        fn desc(&self) -> &lightamer_iop_traits::ModuleDesc {
            &self.desc
        }

        fn commit(
            &self,
            _params: &serde_json::Map<String, serde_json::Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: lightamer_iop_traits::PipeKind,
        ) -> Result<lightamer_iop_traits::CommitData, lightamer_iop_traits::PipeError> {
            Ok(Arc::new(MonoToRgbaCommit))
        }

        fn output_format(
            &self,
            input: lightamer_iop_traits::PixelFormat,
        ) -> lightamer_iop_traits::PixelFormat {
            match input {
                lightamer_iop_traits::PixelFormat::MonoF32 => {
                    lightamer_iop_traits::PixelFormat::RgbaF32Premul
                }
                other => other,
            }
        }

        fn process(
            &self,
            data: &lightamer_iop_traits::CommitData,
            input: &lightamer_iop_traits::Plane<'_>,
            output: &mut lightamer_iop_traits::PlaneMut<'_>,
            rin: lightamer_iop_traits::Roi,
            rout: lightamer_iop_traits::Roi,
            _state: &mut lightamer_iop_traits::PipeState,
        ) -> Result<(), lightamer_iop_traits::PipeError> {
            if data.downcast_ref::<MonoToRgbaCommit>().is_none() {
                return Err(lightamer_iop_traits::PipeError::Backend(
                    "mono-to-rgba opened a foreign commit".to_owned(),
                ));
            }
            if rin.width != rout.width || rin.height != rout.height {
                return Err(lightamer_iop_traits::PipeError::RoiMismatch(
                    "mono-to-rgba needs equal shapes".to_owned(),
                ));
            }
            for y in 0..rout.height.max(0).cast_unsigned() {
                let src = input.row(y)?.to_vec();
                let dst = output.row_mut(y)?;
                let rep = dst.len() / src.len().max(1);
                for (x, lane) in src.iter().enumerate() {
                    let base = x * rep;
                    for slot in dst.iter_mut().skip(base).take(rep) {
                        *slot = *lane;
                    }
                }
            }
            Ok(())
        }
    }

    #[test]
    fn format_change_mid_chain_threads_plane_formats() {
        let key = lightamer_iop_traits::OrderKey {
            priority: 1.0,
            tie: 0,
        };
        let lookup = table(vec![
            Arc::new(MonoToRgba {
                desc: lightamer_iop_traits::ModuleDesc::stub("mod_expand", key, key),
            }),
            Arc::new(FakeGain::new("mod_g", Arc::new(Probe::new()))),
        ]);
        let image = mono_image();
        let input = mono_filled_frame(0, 0, 8, 8, 3.0);
        let nodes = vec![node("mod_expand"), gain_node("mod_g", 2.0)];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().format(), PixelFormat::RgbaF32Premul);
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 6.0f32.to_bits())
        );
        // The helper threads the same declarations the run used.
        assert_eq!(
            super::chain_output_format(&lookup, &nodes, lightamer_iop_traits::PixelFormat::MonoF32),
            PixelFormat::RgbaF32Premul
        );
        assert_eq!(
            super::chain_output_format(
                &lookup,
                &[node("__missing__")],
                lightamer_iop_traits::PixelFormat::MonoF32
            ),
            PixelFormat::MonoF32
        );
    }

    #[test]
    fn cache_hit_with_other_format_recomputes() {
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeCopy::new("mod_a", Arc::clone(&probe)))]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let nodes = vec![node("mod_a")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(probe.calls(), 1);
        // Poison the entry with a mono plane under the same key: the next
        // render recomputes instead of serving the wrong format.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 8, 8), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        let poison =
            crate::budgeted::alloc_shared(pipe.budget(), extent(0, 0, 8, 8), PixelFormat::MonoF32)
                .unwrap();
        assert!(
            pipe.cache
                .insert(keys[0], Arc::new(poison), PipeState::from_image(&image))
        );
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(probe.calls(), 2);
        assert_eq!(out.frame().format(), PixelFormat::RgbaF32Premul);
        assert!(
            out.frame()
                .as_slice()
                .iter()
                .all(|v| v.to_bits() == 1.0f32.to_bits())
        );
    }

    #[test]
    fn chain_state_flows_from_writer_to_reader_in_order() {
        let commits = Arc::new(Mutex::new(Vec::new()));
        let processes = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probes = [Arc::new(Probe::new()), Arc::new(Probe::new())];
        let lookup = table(vec![
            Arc::new(FakeStateWriter::new(
                "mod_w",
                Arc::clone(&probes[0]),
                2.0,
                4.0,
                2.0,
                Arc::clone(&seen),
            )),
            Arc::new(FakeStateReader::new(
                "mod_r",
                Arc::clone(&probes[1]),
                Arc::clone(&commits),
                Arc::clone(&processes),
                false,
            )),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_w"), node("mod_r")];
        let out = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        assert_eq!(out.frame().as_slice(), input.as_slice());
        // Commits thread in order: the reader's commit saw the writer's mark.
        assert_eq!(*commits.lock().unwrap(), vec![2.0]);
        // Processing starts from the commit phase's end value: the writer's
        // own process saw its commit mark, the reader saw the writer's
        // process mark.
        assert_eq!(*processes.lock().unwrap(), vec![4.0]);
        assert_eq!(*seen.lock().unwrap(), vec![2.0]);

        // Without the writer, the reader sees the seeded start in both phases.
        let lookup = table(vec![Arc::new(FakeStateReader::new(
            "mod_r",
            Arc::new(Probe::new()),
            Arc::clone(&commits),
            Arc::clone(&processes),
            false,
        ))]);
        render_ok(
            &mut pipe,
            &[node("mod_r")],
            &lookup,
            &image,
            &input,
            geom(0, 0, 8, 8),
        );
        assert_eq!(*commits.lock().unwrap(), vec![2.0, 1.0]);
        assert_eq!(*processes.lock().unwrap(), vec![4.0, 1.0]);
    }

    #[test]
    fn tiled_node_restarts_maxima_from_its_entry_value() {
        // Same grid as `tiled_copy_matches_untiled_bitwise`: 64x64, factor 8,
        // 200_000 budget tiles 3x3, one process call per tile.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Probe::new());
        let lookup = table(vec![Arc::new(FakeStateWriter::new(
            "mod_w",
            Arc::clone(&probe),
            2.0,
            9.0,
            8.0,
            Arc::clone(&seen),
        ))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![node("mod_w")];
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let out = render_ok(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(out.frame().as_slice(), input.as_slice());
        assert_eq!(probe.calls(), 9);
        // Every tile started from the node's entry maxima (the commit mark),
        // never from the previous tile's write.
        assert_eq!(*seen.lock().unwrap(), vec![2.0; 9]);
        // The node left its last tile's value beside its plane.
        let chain = crate::chain::build_chain(
            &lookup,
            &nodes,
            &image,
            &mut PipeState::from_image(&image),
            PipeKind::Full,
        )
        .unwrap();
        let dims = test_dims(&chain);
        let geos = forward(&chain, &geom(0, 0, 64, 64), &dims).unwrap();
        let keys = crate::cache::chain_keys_with_image(PipeKind::Full, 7, 1, &image, &nodes, &geos);
        assert_eq!(
            pipe.cache.peek(keys[0]).unwrap().state.processed_maximum,
            [9.0; 4]
        );
    }

    #[test]
    fn cache_resume_restores_upstream_state_for_downstream() {
        // The reader scales its output by the observed maxima: downstream
        // bytes depend on upstream state, so a stale resume would show.
        let commits = Arc::new(Mutex::new(Vec::new()));
        let processes = Arc::new(Mutex::new(Vec::new()));
        let lookup = table(vec![
            Arc::new(FakeStateWriter::new(
                "mod_w",
                Arc::new(Probe::new()),
                2.0,
                4.0,
                2.0,
                Arc::new(Mutex::new(Vec::new())),
            )),
            Arc::new(FakeStateReader::new(
                "mod_r",
                Arc::new(Probe::new()),
                Arc::clone(&commits),
                Arc::clone(&processes),
                true,
            )),
        ]);
        let image = image();
        let input = pattern_frame(8, 8);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![node("mod_w"), node("mod_r")];
        let first = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        // Re-key only the reader with a dummy param its commit ignores: the
        // writer hits, the reader recomputes against the restored state.
        let mut params = no_params();
        params.insert("note".to_owned(), json!({"type": "text", "value": "b"}));
        let nodes = vec![
            node("mod_w"),
            PipeNode {
                id: "mod_r".to_owned(),
                multi: 0,
                params,
                blend: None,
            },
        ];
        let second = render_ok(&mut pipe, &nodes, &lookup, &image, &input, geom(0, 0, 8, 8));
        let trace = pipe.last_trace();
        assert_eq!(trace.len(), 2);
        assert!(trace[0].hit);
        assert!(!trace[1].hit);
        assert_eq!(second.frame().as_slice(), first.frame().as_slice());
        assert_eq!(*processes.lock().unwrap(), vec![4.0, 4.0]);
        assert_eq!(*commits.lock().unwrap(), vec![2.0, 2.0]);
    }

    /// Gain with a heavy tiling request: [`FakeGain`] never tiles (its
    /// default factor 2.0 trips the 2.2 no-gain gate), so the tiled blend leg
    /// needs a gain that carries [`FakeMem`]'s factor 8.
    struct TiledGain {
        desc: ModuleDesc,
        colors: Option<(ColorSpace, ColorSpace)>,
    }

    impl TiledGain {
        fn new(id: &'static str) -> Self {
            Self {
                desc: desc_with_flags(id, Some(ModuleFlags::TILING)),
                colors: None,
            }
        }

        /// Overrides the colorspace pair this fake declares.
        #[must_use]
        fn with_colors(mut self, input: ColorSpace, output: ColorSpace) -> Self {
            self.colors = Some((input, output));
            self
        }
    }

    #[derive(Debug)]
    struct TiledGainCommit {
        gain: f32,
    }

    impl IopModule for TiledGain {
        fn desc(&self) -> &ModuleDesc {
            &self.desc
        }

        fn colorspaces(&self) -> (ColorSpace, ColorSpace) {
            self.colors.unwrap_or((ColorSpace::Rgb, ColorSpace::Rgb))
        }

        fn commit(
            &self,
            params: &Map<String, Value>,
            _image: &ImageInfo,
            _state: &mut PipeState,
            _kind: PipeKind,
        ) -> Result<CommitData, PipeError> {
            #[expect(clippy::cast_possible_truncation)]
            // test gains are small; the downcast cannot lose them
            let gain = get_float(params, "gain")? as f32;
            Ok(Arc::new(TiledGainCommit { gain }))
        }

        fn tiling(&self, _data: &CommitData, _rin: &Roi, _rout: &Roi) -> TilingReq {
            TilingReq {
                factor: 8.0,
                maxbuf: 1.0,
                overhead: 0,
                overlap: 0,
                align: 1,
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
            let Some(commit) = data.downcast_ref::<TiledGainCommit>() else {
                return Err(PipeError::Backend(
                    "tiled gain opened a foreign commit".to_owned(),
                ));
            };
            FakeCopy::copy_planes(input, output, rin, rout)?;
            for y in 0..rout.height.max(0).cast_unsigned() {
                let dst = output.row_mut(y)?;
                for value in dst.iter_mut() {
                    *value *= commit.gain;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn tiled_blend_matches_untiled_bitwise() {
        // 64x64 frame (65_536 bytes), factor 8: the same 200_000 budget as
        // `tiled_copy_matches_untiled_bitwise` tiles 3x3; a 4 GiB budget
        // stays untiled.
        let tiled_lookup = table(vec![Arc::new(TiledGain::new("mod_g"))]);
        let plain_lookup = table(vec![Arc::new(TiledGain::new("mod_g"))]);
        let image = image();
        let input = pattern_frame(64, 64);
        let nodes = vec![blend_node("mod_g", 50.0)];
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let tiled_out = render_ok(
            &mut tiled,
            &nodes,
            &tiled_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        let mut plain = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let plain_out = render_ok(
            &mut plain,
            &nodes,
            &plain_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_eq!(tiled_out.frame().as_slice(), plain_out.frame().as_slice());
        // The blend really ran on the tiled leg: without it the doubled
        // face would survive untouched.
        let mut bare = Pipe::with_budget_and_floor(PipeKind::Full, 200_000, 0);
        let bare_out = render_ok(
            &mut bare,
            &[gain_node("mod_g", 2.0)],
            &tiled_lookup,
            &image,
            &input,
            geom(0, 0, 64, 64),
        );
        assert_ne!(tiled_out.frame().as_slice(), bare_out.frame().as_slice());
        let trace = tiled.last_trace();
        assert_eq!(trace.len(), 1);
        assert!(trace[0].process_calls > 1);
        let plain_trace = plain.last_trace();
        assert_eq!(plain_trace.len(), 1);
        assert_eq!(plain_trace[0].process_calls, 1);
    }

    #[test]
    fn tiled_blend_with_conversion_matches_untiled_bitwise() {
        // Same two-node conversion chain as
        // `tiled_conversion_matches_the_whole_frame`, but the Lab node also
        // doubles its lanes under opacity 50: the tiled leg blends the
        // whole-frame converted copy, the untiled leg its per-node copy —
        // bitwise equal only if both copy legs convert identically.
        let lookup = table(vec![
            Arc::new(
                FakeCopy::new("mod_pub", Arc::new(Probe::new()))
                    .with_work_profile(WorkProfile::Builtin(4)),
            ),
            Arc::new(TiledGain::new("mod_lab").with_colors(ColorSpace::Lab, ColorSpace::Lab)),
        ]);
        let image = image();
        let input = pattern_frame(64, 64);
        let mut lab_params = no_params();
        lab_params.insert("gain".to_owned(), json!({"type": "float", "value": 2.0}));
        let nodes = vec![
            node("mod_pub"),
            PipeNode {
                id: "mod_lab".to_owned(),
                multi: 0,
                params: lab_params,
                blend: Some(lightamer_blend::BlendSettings::checked(50.0).unwrap()),
            },
        ];
        let no_cancel = || false;
        let frame_bytes = 64 * 64 * 4 * 4;
        // Four frames, not two and a half: the tiled blend leg holds the
        // output plane and the whole-frame converted copy at once (plus tile
        // scratch), while factor 8 + 1 (conversion) still forces tiles.
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, frame_bytes * 4, 0);
        let tiled_req = RenderRequest {
            nodes: &nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 64, 64),
            cancel: &no_cancel,
        };
        let tiled_out = tiled.render(&tiled_req).expect("tiled render");
        assert!(
            tiled
                .last_trace()
                .get(1)
                .is_some_and(|report| report.process_calls > 1),
            "the conversion step routes big frames to tiles"
        );
        let mut whole = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let whole_out = whole.render(&tiled_req).expect("whole render");
        assert_eq!(
            tiled_out.frame().as_slice(),
            whole_out.frame().as_slice(),
            "tiles and whole frame agree bitwise"
        );
        // The blend step is what the two legs share: the unblended tiled
        // chain (same grid, doubled face untouched) differs.
        let bare_nodes = [node("mod_pub"), gain_node("mod_lab", 2.0)];
        let mut bare = Pipe::with_budget_and_floor(PipeKind::Full, frame_bytes * 4, 0);
        let bare_req = RenderRequest {
            nodes: &bare_nodes,
            lookup: &lookup,
            image: &image,
            input: &input,
            input_id: 7,
            process: 1,
            final_out: geom(0, 0, 64, 64),
            cancel: &no_cancel,
        };
        let bare_out = bare.render(&bare_req).expect("bare render");
        assert_ne!(tiled_out.frame().as_slice(), bare_out.frame().as_slice());
    }

    #[test]
    fn tiled_blend_behind_a_crop_matches_untiled_bitwise() {
        use lightamer_iop_geom::modules::crop::CropModule;
        let lookup = table(vec![
            Arc::new(CropModule),
            Arc::new(TiledGain::new("mod_g")),
        ]);
        let image = image();
        let input = pattern_frame(64, 64);
        let mut crop_params = no_params();
        crop_params.insert("cx".to_owned(), json!({"type": "float", "value": 0.25}));
        crop_params.insert("cy".to_owned(), json!({"type": "float", "value": 0.25}));
        crop_params.insert("cw".to_owned(), json!({"type": "float", "value": 0.75}));
        crop_params.insert("ch".to_owned(), json!({"type": "float", "value": 0.75}));
        crop_params.insert("ratio_n".to_owned(), json!({"type": "int", "value": 0}));
        crop_params.insert("ratio_d".to_owned(), json!({"type": "int", "value": 1}));
        let nodes = vec![
            PipeNode {
                id: CropModule.desc().id.to_owned(),
                multi: 0,
                params: crop_params,
                blend: None,
            },
            mask_node("mod_g", 2.0, 0.2),
        ];
        let final_out = geom(0, 0, 32, 32);
        // The 32x32 masked frame is 16_384 bytes per plane: factor 8 needs
        // 131_072, so 100_000 tiles while input, output and the two tile
        // scratches (65_536) still fit.
        let mut tiled = Pipe::with_budget_and_floor(PipeKind::Full, 100_000, 0);
        let tiled_out = render_ok(&mut tiled, &nodes, &lookup, &image, &input, final_out);
        let mut plain = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let plain_out = render_ok(&mut plain, &nodes, &lookup, &image, &input, final_out);
        assert_eq!(tiled_out.frame().as_slice(), plain_out.frame().as_slice());
        let trace = tiled.last_trace();
        assert_eq!(trace.len(), 2);
        assert!(
            trace.last().is_some_and(|report| report.process_calls > 1),
            "the masked node must tile"
        );
        assert_eq!(
            plain.last_trace().last().map(|report| report.process_calls),
            Some(1)
        );
    }

    #[test]
    fn mask_edit_rekeys_the_masked_node_and_downstream_only() {
        let probes: Vec<Arc<Probe>> = (0..4).map(|_| Arc::new(Probe::new())).collect();
        let lookup = table(vec![
            Arc::new(FakeGain::new("mod_a", Arc::clone(&probes[0]))),
            Arc::new(FakeGain::new("mod_b", Arc::clone(&probes[1]))),
            Arc::new(FakeGain::new("mod_c", Arc::clone(&probes[2]))),
            Arc::new(FakeGain::new("mod_d", Arc::clone(&probes[3]))),
        ]);
        let image = image();
        let input = filled_frame(0, 0, 8, 8, 1.0);
        let mut pipe = Pipe::with_budget_and_floor(PipeKind::Full, GIB, 0);
        let nodes = vec![
            gain_node("mod_a", 2.0),
            mask_node("mod_b", 3.0, 0.2),
            gain_node("mod_c", 5.0),
            gain_node("mod_d", 7.0),
        ];
        let first = render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        assert!(pipe.last_trace().iter().all(|report| !report.hit));
        // A mask edit rekeys the masked node and everything downstream; the
        // upstream node keeps its plane and its cache key.
        let mut edited = nodes.clone();
        edited[1] = mask_node("mod_b", 3.0, 0.3);
        render_with_id(
            &mut pipe,
            &edited,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let hits: Vec<bool> = pipe.last_trace().iter().map(|report| report.hit).collect();
        assert_eq!(hits, vec![true, false, false, false]);
        let calls: Vec<usize> = probes.iter().map(|probe| probe.calls()).collect();
        assert_eq!(calls, vec![1, 2, 2, 2]);
        // Reverting the radius hits everything again and reproduces the
        // first render bit for bit.
        let third = render_with_id(
            &mut pipe,
            &nodes,
            &lookup,
            &image,
            &input,
            9,
            geom(0, 0, 8, 8),
        );
        let hits: Vec<bool> = pipe.last_trace().iter().map(|report| report.hit).collect();
        assert_eq!(hits, vec![true, true, true, true]);
        assert_eq!(third.frame().as_slice(), first.frame().as_slice());
    }
}
