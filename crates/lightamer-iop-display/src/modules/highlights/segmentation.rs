// SPDX-License-Identifier: GPL-3.0-or-later
// Transcribed from darktable src/iop/hlreconstruct/segmentation.c @
// 0217b5f1d5 (Copyright (C) 2022-2026 darktable developers).
// Modified for Lightamer: 2026-11-29 transcribed to safe Rust (morphological
// closing, scanline floodfill, segment table; allocation failures refuse
// typed instead of returning partial tables).
// Modified for Lightamer: 2026-11-29 re-pinned to 679d594f5d (one comment
// typo plus the candidate-mark bit, which only the GUI mask arm reads).
//! Segmentation for highlight reconstruction: verbatim table semantics.
//!
//! Anchors (`src/iop/hlreconstruct/segmentation.c` @ `0217b5f1d5`):
//! `DT_SEG_ID_MASK` `:31`, the table `:40-56`, the floodfill `:320-546`,
//! `dt_segmentize_plane` `:549-584`, `dt_segments_combine` `:586-604`,
//! `dt_segmentation_init_struct` `:621-659`, dilate `:105-228`, erode
//! `:230-299`, border fill `:301-318`.
//!
//! The dilate/erode rings read as `(row, col)` offset tables below
//! (`RING_1`..`RING_8`): the same cells as the upstream OR/AND trees, so
//! the truth values match while safe Rust never forms a raw offset. The
//! staged gating (evaluate ring `k`, stop early on a decided value or when
//! the radius runs out) is verbatim. One upstream ring-8 quirk is kept
//! byte-identical: `(-5, +6)` reads where `(-5, +7)` would mirror
//! (`:195`). (A second quirk, the `+7` row re-reading `(-7, +6)`, was
//! fixed upstream after 5.7.0; the table follows the fixed form.)
//!
//! Out-of-table reads (upstream is out of bounds there, unreachable behind
//! the border guards) read zero here; the oracle probe tests below pin the
//! tables against the verbatim C.

use lightamer_iop_traits::PipeError;
use rayon::prelude::*;

/// Segment-id border bit (`DT_SEG_ID_MASK`, `:31`): border cells carry
/// `MASK | id`, plain cells carry the bare id.
pub const SEG_ID_MASK: u32 = 0x40000;

/// Candidate-mark bit (`DT_SEG_ID_CANDIDATE`, `:32`): the driver sets it on
/// the winning candidate cell; only the GUI mask arm reads it back.
pub const SEG_ID_CANDIDATE: u32 = 0x80000;

/// Slot budget ceiling (`DT_SEG_ID_MASK - 2`, `:628`).
const MAX_SLOTS: u32 = SEG_ID_MASK - 2;

/// Floodfill stack entry (`dt_pos_t`, `:34-38`).
#[derive(Debug, Clone, Copy, Default)]
struct FloodPos {
    x: i32,
    y: i32,
}

/// Floodfill stack (`dt_ff_stack_t`, `:58-63`), with its push-full drop
/// (`:65-76`: a full stack drops the push and floods on).
struct FloodStack {
    cells: Vec<FloodPos>,
    pos: usize,
}

impl FloodStack {
    /// Pushes unless full (`_push_stack`, `:65-76`).
    fn push(&mut self, x: i32, y: i32) {
        if self.pos < self.cells.len().saturating_sub(1) {
            if let Some(slot) = self.cells.get_mut(self.pos) {
                *slot = FloodPos { x, y };
            }
            self.pos += 1;
        }
    }

    /// Pops (`_pop_stack`, `:87-94`): the driver only pops a live stack,
    /// so the empty-stack fallback never runs.
    fn pop(&mut self) -> FloodPos {
        if self.pos > 0 {
            self.pos -= 1;
        }
        self.cells.get(self.pos).copied().unwrap_or_default()
    }
}

/// Ring 1: the 3x3 block (`:108-110`).
const RING_1: &[(i32, i32)] = &[
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, -1),
    (0, 0),
    (0, 1),
    (1, -1),
    (1, 0),
    (1, 1),
];
/// Ring 2 (`:114-118`).
const RING_2: &[(i32, i32)] = &[
    (-2, -1),
    (-2, 0),
    (-2, 1),
    (-1, -2),
    (-1, 2),
    (0, -2),
    (0, 2),
    (1, -2),
    (1, 2),
    (2, -1),
    (2, 0),
    (2, 1),
];
/// Ring 3 (`:122-128`).
const RING_3: &[(i32, i32)] = &[
    (-3, -2),
    (-3, -1),
    (-3, 0),
    (-3, 1),
    (-3, 2),
    (-2, -3),
    (-2, -2),
    (-2, 2),
    (-2, 3),
    (-1, -3),
    (-1, 3),
    (0, -3),
    (0, 3),
    (1, -3),
    (1, 3),
    (2, -3),
    (2, -2),
    (2, 2),
    (2, 3),
    (3, -2),
    (3, -1),
    (3, 0),
    (3, 1),
    (3, 2),
];
/// Ring 4 (`:132-140`).
const RING_4: &[(i32, i32)] = &[
    (-4, -2),
    (-4, -1),
    (-4, 0),
    (-4, 1),
    (-4, 2),
    (-3, -3),
    (-3, 3),
    (-2, -4),
    (-2, 4),
    (-1, -4),
    (-1, 4),
    (0, -4),
    (0, 4),
    (1, -4),
    (1, 4),
    (2, -4),
    (2, 4),
    (3, -3),
    (3, 3),
    (4, -2),
    (4, -1),
    (4, 0),
    (4, 1),
    (4, 2),
];
/// Ring 5 (`:144-154`).
const RING_5: &[(i32, i32)] = &[
    (-5, -2),
    (-5, -1),
    (-5, 0),
    (-5, 1),
    (-5, 2),
    (-4, -4),
    (-4, -3),
    (-4, 3),
    (-4, 4),
    (-3, -4),
    (-3, 4),
    (-2, -5),
    (-2, 5),
    (-1, -5),
    (-1, 5),
    (0, -5),
    (0, 5),
    (1, -5),
    (1, 5),
    (2, -5),
    (2, 5),
    (3, -4),
    (3, 4),
    (4, -4),
    (4, -3),
    (4, 3),
    (4, 4),
    (5, -2),
    (5, -1),
    (5, 0),
    (5, 1),
    (5, 2),
];
/// Ring 6 (`:158-170`).
const RING_6: &[(i32, i32)] = &[
    (-6, -2),
    (-6, -1),
    (-6, 0),
    (-6, 1),
    (-6, 2),
    (-5, -4),
    (-5, -3),
    (-5, 3),
    (-5, 4),
    (-4, -5),
    (-4, 5),
    (-3, -5),
    (-3, 5),
    (-2, -6),
    (-2, 6),
    (-1, -6),
    (-1, 6),
    (0, -6),
    (0, 6),
    (1, -6),
    (1, 6),
    (2, -6),
    (2, 6),
    (3, -5),
    (3, 5),
    (4, -5),
    (4, 5),
    (5, -4),
    (5, -3),
    (5, 3),
    (5, 4),
    (6, -2),
    (6, -1),
    (6, 0),
    (6, 1),
    (6, 2),
];
/// Ring 7 (`:174-188`).
const RING_7: &[(i32, i32)] = &[
    (-7, -3),
    (-7, -2),
    (-7, -1),
    (-7, 0),
    (-7, 1),
    (-7, 2),
    (-7, 3),
    (-6, -4),
    (-6, -3),
    (-6, 3),
    (-6, 4),
    (-5, -6),
    (-5, -5),
    (-5, 5),
    (-5, 6),
    (-4, -6),
    (-4, 6),
    (-3, -7),
    (-3, -6),
    (-3, 6),
    (-3, 7),
    (-2, -7),
    (-2, 7),
    (-1, -7),
    (-1, 7),
    (0, -7),
    (0, 7),
    (1, -7),
    (1, 7),
    (2, -7),
    (2, 7),
    (3, -7),
    (3, -6),
    (3, 6),
    (3, 7),
    (4, -6),
    (4, 6),
    (5, -6),
    (5, -5),
    (5, 5),
    (5, 6),
    (6, -4),
    (6, -3),
    (6, 3),
    (6, 4),
    (7, -3),
    (7, -2),
    (7, -1),
    (7, 0),
    (7, 1),
    (7, 2),
    (7, 3),
];
/// Ring 8 (`:192-208`), quirk included (see the module docs).
const RING_8: &[(i32, i32)] = &[
    (-8, -4),
    (-8, -3),
    (-8, -2),
    (-8, -1),
    (-8, 0),
    (-8, 1),
    (-8, 2),
    (-8, 3),
    (-8, 4),
    (-7, -6),
    (-7, -5),
    (-7, -4),
    (-7, 4),
    (-7, 5),
    (-7, 6),
    (-6, -6),
    (-6, -5),
    (-6, 5),
    (-6, 6),
    (-5, -7),
    (-5, 6),
    (-4, -8),
    (-4, -7),
    (-4, 7),
    (-4, 8),
    (-3, -8),
    (-3, -7),
    (-3, 7),
    (-3, 8),
    (-2, -8),
    (-2, 8),
    (-1, -8),
    (-1, 8),
    (0, -8),
    (0, 8),
    (1, -8),
    (1, 8),
    (2, -8),
    (2, 8),
    (3, -8),
    (3, -7),
    (3, 7),
    (3, 8),
    (4, -8),
    (4, -7),
    (4, 7),
    (4, 8),
    (5, -7),
    (5, 7),
    (6, -6),
    (6, -5),
    (6, 5),
    (6, 6),
    (7, -6),
    (7, -5),
    (7, -4),
    (7, 4),
    (7, 5),
    (7, 6),
    (8, -4),
    (8, -3),
    (8, -2),
    (8, -1),
    (8, 0),
    (8, 1),
    (8, 2),
    (8, 3),
    (8, 4),
];
/// Rings 1..8 in stage order.
const RINGS: &[&[(i32, i32)]] = &[RING_1, RING_2, RING_3, RING_4, RING_5, RING_6, RING_7, RING_8];

/// Segment table (`dt_iop_segmentation_t`, `:40-56`): per-cell ids plus
/// one slot per segment (size, bounding box, two caller floats).
#[derive(Debug)]
pub struct Segmentation {
    /// Per-cell ids (bare id, or `MASK | id` on marked borders).
    pub data: Vec<u32>,
    /// Scratch plane for the morphological closing.
    tmp: Vec<u32>,
    /// Cell count per slot.
    pub size: Vec<i32>,
    /// Bounding box per slot.
    pub xmin: Vec<i32>,
    /// Bounding box per slot.
    pub xmax: Vec<i32>,
    /// Bounding box per slot.
    pub ymin: Vec<i32>,
    /// Bounding box per slot.
    pub ymax: Vec<i32>,
    /// Caller float per slot (the candidate value for highlights).
    pub val1: Vec<f32>,
    /// Caller float per slot (the candidate reference for highlights).
    pub val2: Vec<f32>,
    /// Next segment index (first free id, starts at 2).
    pub nr: i32,
    /// Border band the algorithms skip.
    pub border: i32,
    /// Allocated slot count.
    pub slots: i32,
    /// Plane width in cells.
    pub width: i32,
    /// Plane height in cells.
    pub height: i32,
}

/// Row-major cell offset, or out of range (reads zero, writes drop).
fn offset(width: i32, row: i32, col: i32) -> usize {
    usize::try_from(i64::from(row) * i64::from(width) + i64::from(col)).unwrap_or(usize::MAX)
}

/// One cell, zero outside the table (unreachable behind the guards).
fn peek(cells: &[u32], width: i32, row: i32, col: i32) -> u32 {
    cells.get(offset(width, row, col)).copied().unwrap_or(0)
}

/// Writes one cell, dropping out-of-range writes (unreachable).
fn poke(cells: &mut [u32], width: i32, row: i32, col: i32, value: u32) {
    if let Some(slot) = cells.get_mut(offset(width, row, col)) {
        *slot = value;
    }
}

/// Dilation test (`_test_dilate`, `:105-210`): whether rings `1..=radius`
/// (at least ring 1) hold any mark. Early-outs match the staged
/// `if(retval || (radius < k)) return` gates truth-for-truth.
fn test_dilate(cells: &[u32], width: i32, row: i32, col: i32, radius: i32) -> bool {
    let stages = usize::try_from(radius.clamp(1, 8)).unwrap_or(1);
    RINGS
        .get(..stages)
        .unwrap_or(&[])
        .iter()
        .any(|ring| ring.iter().any(|&(dy, dx)| peek(cells, width, row + dy, col + dx) != 0))
}

/// Erosion test (`_test_erode`, `:230-281`): whether rings `1..=radius`
/// (at least ring 1, at most ring 5 — upstream has no ring 6..8 here)
/// are all marks.
fn test_erode(cells: &[u32], width: i32, row: i32, col: i32, radius: i32) -> bool {
    let stages = usize::try_from(radius.clamp(1, 5)).unwrap_or(1);
    RINGS.get(..stages).unwrap_or(&[]).iter().all(|ring| {
        ring.iter()
            .all(|&(dy, dx)| peek(cells, width, row + dy, col + dx) != 0)
    })
}

/// Dilates the scan area into the scratch plane (`_dilating`, `:212-228`),
/// row-parallel over disjoint rows.
fn dilating(src: &[u32], dst: &mut [u32], width: i32, height: i32, border: i32, radius: i32) {
    let stride = usize::try_from(width).unwrap_or(0);
    dst.par_chunks_mut(stride.max(1))
        .enumerate()
        .for_each(|(row, out_row)| {
            let Ok(row) = i32::try_from(row) else {
                return;
            };
            if row < border || row >= height - border {
                return;
            }
            for (col, slot) in out_row.iter_mut().enumerate() {
                let Ok(col) = i32::try_from(col) else {
                    continue;
                };
                if col >= border && col < width - border {
                    *slot = u32::from(test_dilate(src, width, row, col, radius));
                }
            }
        });
}

/// Erodes the scan area (`_eroding`, `:283-299`), same parallel shape.
fn eroding(src: &[u32], dst: &mut [u32], width: i32, height: i32, border: i32, radius: i32) {
    let stride = usize::try_from(width).unwrap_or(0);
    dst.par_chunks_mut(stride.max(1))
        .enumerate()
        .for_each(|(row, out_row)| {
            let Ok(row) = i32::try_from(row) else {
                return;
            };
            if row < border || row >= height - border {
                return;
            }
            for (col, slot) in out_row.iter_mut().enumerate() {
                let Ok(col) = i32::try_from(col) else {
                    continue;
                };
                if col >= border && col < width - border {
                    *slot = u32::from(test_erode(src, width, row, col, radius));
                }
            }
        });
}

/// Fills the border bands (`_intimage_borderfill`, `:301-318`): verbatim,
/// including the bottom band starting at `height - border - 1`.
fn borderfill(cells: &mut [u32], width: i32, height: i32, value: u32, border: i32) {
    let stride = usize::try_from(width).unwrap_or(0);
    let band = usize::try_from(border).unwrap_or(0).saturating_mul(stride);
    let bottom = offset(width, height - border - 1, 0);
    for slot in cells.iter_mut().take(band) {
        *slot = value;
    }
    for i in 0..band {
        if let Some(slot) = bottom.checked_add(i).and_then(|at| cells.get_mut(at)) {
            *slot = value;
        }
    }
    for row in border..height - border {
        for i in 0..border {
            poke(cells, width, row, i, value);
            poke(cells, width, row, i + width - border, value);
        }
    }
}

/// Live floodfill state: the bounding box plus the filled count.
struct FloodState {
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    count: i32,
}

/// Allocates a zeroed integer slot lane, typed on failure.
fn slot_lane(lanes: usize) -> Result<Vec<i32>, PipeError> {
    let mut lane = Vec::new();
    lane.try_reserve_exact(lanes)
        .map_err(|_| PipeError::Backend("highlights segmentation slots over budget".to_owned()))?;
    lane.resize(lanes, 0);
    Ok(lane)
}

/// Allocates a zeroed float slot lane, typed on failure.
fn slot_floats(lanes: usize) -> Result<Vec<f32>, PipeError> {
    let mut lane = Vec::new();
    lane.try_reserve_exact(lanes)
        .map_err(|_| PipeError::Backend("highlights segmentation slots over budget".to_owned()))?;
    lane.resize(lanes, 0.0);
    Ok(lane)
}

impl Segmentation {
    /// Allocates a segment table (`dt_segmentation_init_struct`, `:621-659`):
    /// zeroed planes (upstream zeroes `data` via calloc; `tmp` and the slot
    /// arrays start uninitialized there but every cell the algorithms read
    /// is written first, so zeros read identically) and slots
    /// `clamp(islots, 256..=MASK-2)`, slots 0/1 cleared.
    ///
    /// # Errors
    ///
    /// [`PipeError::Backend`] when the planes cannot be allocated, and
    /// [`PipeError::InvalidParams`] for non-positive dimensions (upstream
    /// would divide by or index through them).
    pub fn init(width: i32, height: i32, border: i32, islots: i32) -> Result<Self, PipeError> {
        let cells = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .filter(|&area| area > 0 && width > 0 && height > 0)
            .ok_or_else(|| {
                PipeError::InvalidParams(format!(
                    "highlights segmentation needs positive dimensions, got {width}x{height}"
                ))
            })?;
        let ceiling = i32::try_from(MAX_SLOTS).unwrap_or(i32::MAX);
        let slots = islots.clamp(256, ceiling);
        let lanes = usize::try_from(slots).map_err(|_| {
            PipeError::Backend("highlights segmentation slot count overflows".to_owned())
        })?;
        let mut data = Vec::new();
        data.try_reserve_exact(cells)
            .map_err(|_| PipeError::Backend("highlights segmentation data over budget".to_owned()))?;
        data.resize(cells, 0);
        let mut tmp = Vec::new();
        tmp.try_reserve_exact(cells)
            .map_err(|_| PipeError::Backend("highlights segmentation tmp over budget".to_owned()))?;
        tmp.resize(cells, 0);
        let mut table = Self {
            data,
            tmp,
            size: slot_lane(lanes)?,
            xmin: slot_lane(lanes)?,
            xmax: slot_lane(lanes)?,
            ymin: slot_lane(lanes)?,
            ymax: slot_lane(lanes)?,
            val1: slot_floats(lanes)?,
            val2: slot_floats(lanes)?,
            nr: 2,
            border,
            slots,
            width,
            height,
        };
        table.clear_slot(0);
        table.clear_slot(1);
        Ok(table)
    }

    /// Clears one slot (`_clear_segment_slot`, `:78-85`).
    fn clear_slot(&mut self, id: i32) {
        if id > self.slots - 1 {
            return;
        }
        let Ok(slot) = usize::try_from(id) else {
            return;
        };
        if let Some(cell) = self.size.get_mut(slot) {
            *cell = 0;
        }
        if let Some(cell) = self.xmin.get_mut(slot) {
            *cell = 0;
        }
        if let Some(cell) = self.xmax.get_mut(slot) {
            *cell = 0;
        }
        if let Some(cell) = self.ymin.get_mut(slot) {
            *cell = 0;
        }
        if let Some(cell) = self.ymax.get_mut(slot) {
            *cell = 0;
        }
        if let Some(cell) = self.val1.get_mut(slot) {
            *cell = 0.0;
        }
        if let Some(cell) = self.val2.get_mut(slot) {
            *cell = 0.0;
        }
    }

    /// Segment id at one cell (`_get_segment_id`, `:96-103`): 0 outside the
    /// scan area or for the background and overflow ids.
    pub fn segment_id(&self, loc: usize) -> u32 {
        // Bit-exact C `(size_t)` conversion of the bound (wraps huge for
        // non-positive inputs, like `segmentation.c:98`); unreachable:
        // `init` refuses non-positive dimensions.
        #[expect(clippy::cast_sign_loss)]
        let bound = self.width.wrapping_mul(self.height - self.border) as usize;
        if loc >= bound {
            return 0;
        }
        let id = self.data.get(loc).copied().unwrap_or(0) & (SEG_ID_MASK - 1);
        if id < u32::try_from(self.nr.max(0)).unwrap_or(0) && id > 1 {
            id
        } else {
            0
        }
    }

    /// Morphological closing (`dt_segments_combine`, `:586-604`): dilate,
    /// then erode back when the radius exceeds 3, else keep the dilation.
    pub fn combine(&mut self, radius: i32) {
        let (width, height, border) = (self.width, self.height, self.border);
        borderfill(&mut self.data, width, height, 0, border);
        let (src, dst) = (&self.data, &mut self.tmp);
        dilating(src, dst, width, height, border, radius);
        if radius > 3 {
            borderfill(&mut self.tmp, width, height, 1, border);
            let (src, dst) = (&self.tmp, &mut self.data);
            eroding(src, dst, width, height, border, radius - 3);
        } else {
            self.data.copy_from_slice(&self.tmp);
        }
        borderfill(&mut self.data, width, height, 0, border);
    }

    /// Marks a segment border cell and grows the box: the shared tail of
    /// the eight guarded mark sites (`:364-371` and siblings).
    fn mark(&mut self, col: i32, row: i32, marked: u32, state: &mut FloodState) {
        if peek(&self.data, self.width, row, col) == 0 {
            state.min_x = state.min_x.min(col);
            state.max_x = state.max_x.max(col);
            state.min_y = state.min_y.min(row);
            state.max_y = state.max_y.max(row);
            poke(&mut self.data, self.width, row, col, marked);
        }
    }

    /// Fills the seed's vertical arms (`:355-391`): returns the first-push
    /// flags the left scan inherits. `last` flags stay local: the right
    /// scan starts them from these firsts.
    fn fill_vertical(
        &mut self,
        row: i32,
        col: i32,
        id: u32,
        marked: u32,
        stack: &mut FloodStack,
        state: &mut FloodState,
    ) -> (bool, bool) {
        let (height, border) = (self.height, self.border);
        let (mut first_up, mut first_down) = (false, false);
        poke(&mut self.data, self.width, row, col, id);
        state.count += 1;
        let up = row - 1;
        let down = row + 1;
        if up >= border && peek(&self.data, self.width, up, col) == 1 {
            stack.push(col, up);
            first_up = true;
        } else if col > border + 1 {
            self.mark(col, up, marked, state);
        }
        if down < height - border && peek(&self.data, self.width, down, col) == 1 {
            stack.push(col, down);
            first_down = true;
        } else if down < height - border - 2 {
            self.mark(col, down, marked, state);
        }
        (first_up, first_down)
    }

    /// Scans right from the seed (`:393-450`), pushing or marking the rows
    /// above and below each run cell, then marks past the run's end.
    #[allow(clippy::too_many_arguments)]
    fn scan_right(
        &mut self,
        row: i32,
        col: i32,
        id: u32,
        marked: u32,
        first_up: bool,
        first_down: bool,
        stack: &mut FloodStack,
        state: &mut FloodState,
    ) {
        let (width, height, border) = (self.width, self.height, self.border);
        let (mut last_up, mut last_down) = (first_up, first_down);
        let (up, down) = (row - 1, row + 1);
        let mut xr = col + 1;
        while xr < width - border && peek(&self.data, width, row, xr) == 1 {
            poke(&mut self.data, width, row, xr, id);
            state.count += 1;
            if up >= border && peek(&self.data, width, up, xr) == 1 {
                if !last_up {
                    stack.push(xr, up);
                    last_up = true;
                }
            } else {
                if up > border + 1 {
                    self.mark(xr, up, marked, state);
                }
                last_up = false;
            }
            if down < height - border && peek(&self.data, width, down, xr) == 1 {
                if !last_down {
                    stack.push(xr, down);
                    last_down = true;
                }
            } else {
                if down < height - border - 2 {
                    self.mark(xr, down, marked, state);
                }
                last_down = false;
            }
            xr += 1;
        }
        if xr < width - border - 2 {
            self.mark(xr, row, marked, state);
        }
    }

    /// Scans left from the seed (`:452-513`): the mirror run (its `last`
    /// flags restart from the vertical firsts), the redundant seed rewrite
    /// (`:501`), then the mark past the run's start (`:503-513`).
    #[allow(clippy::too_many_arguments)]
    fn scan_left(
        &mut self,
        row: i32,
        col: i32,
        id: u32,
        marked: u32,
        first_up: bool,
        first_down: bool,
        stack: &mut FloodStack,
        state: &mut FloodState,
    ) {
        let (width, height, border) = (self.width, self.height, self.border);
        let (mut last_up, mut last_down) = (first_up, first_down);
        let (up, down) = (row - 1, row + 1);
        let mut xl = col - 1;
        while xl >= border && peek(&self.data, width, row, xl) == 1 {
            poke(&mut self.data, width, row, xl, id);
            state.count += 1;
            if up >= border && peek(&self.data, width, up, xl) == 1 {
                if !last_up {
                    stack.push(xl, up);
                    last_up = true;
                }
            } else {
                if up > border + 1 {
                    self.mark(xl, up, marked, state);
                }
                last_up = false;
            }
            if down < height - border && peek(&self.data, width, down, xl) == 1 {
                if !last_down {
                    stack.push(xl, down);
                    last_down = true;
                }
            } else {
                if down < height - border - 2 {
                    self.mark(xl, down, marked, state);
                }
                last_down = false;
            }
            xl -= 1;
        }
        poke(&mut self.data, width, row, col, id);
        if xl > border + 1 {
            self.mark(xl, row, marked, state);
        }
    }

    /// Floodfills one segment (`_floodfill_segmentize`, `:320-546`):
    /// scanline fill from the seed with border marking, committed only past
    /// 3 cells (smaller runs revert to 1s and unmarked 0s, `:518-532`).
    fn floodfill(&mut self, yin: i32, xin: i32, id: i32, stack: &mut FloodStack) -> bool {
        if id >= self.slots - 2 {
            return false;
        }
        let uid = u32::try_from(id).unwrap_or(0);
        let marked = SEG_ID_MASK | uid;
        let mut state = FloodState {
            min_x: xin,
            max_x: xin,
            min_y: yin,
            max_y: yin,
            count: 0,
        };
        stack.pos = 0;
        self.clear_slot(id);
        stack.push(xin, yin);
        while stack.pos > 0 {
            let at = stack.pop();
            if peek(&self.data, self.width, at.y, at.x) == 1 {
                let (first_up, first_down) =
                    self.fill_vertical(at.y, at.x, uid, marked, stack, &mut state);
                self.scan_right(at.y, at.x, uid, marked, first_up, first_down, stack, &mut state);
                self.scan_left(at.y, at.x, uid, marked, first_up, first_down, stack, &mut state);
            }
        }
        if state.count <= 3 {
            for row in state.min_y..=state.max_y {
                for col in state.min_x..=state.max_x {
                    let here = peek(&self.data, self.width, row, col);
                    if here == uid {
                        poke(&mut self.data, self.width, row, col, 1);
                    } else if here == marked {
                        poke(&mut self.data, self.width, row, col, 0);
                    }
                }
            }
            return false;
        }
        let Ok(slot) = usize::try_from(id) else {
            return false;
        };
        if let Some(cell) = self.size.get_mut(slot) {
            *cell = state.count;
        }
        if let Some(cell) = self.xmin.get_mut(slot) {
            *cell = state.min_x;
        }
        if let Some(cell) = self.xmax.get_mut(slot) {
            *cell = state.max_x;
        }
        if let Some(cell) = self.ymin.get_mut(slot) {
            *cell = state.min_y;
        }
        if let Some(cell) = self.ymax.get_mut(slot) {
            *cell = state.max_y;
        }
        self.nr += 1;
        self.clear_slot(id + 1);
        true
    }

    /// Segments the plane (`dt_segmentize_plane`, `:549-584`): scanline
    /// seeds in row-major order with a `width * height / 32` stack, stopping
    /// past the slot budget (the trailing log stays silent here).
    ///
    /// # Errors
    ///
    /// [`PipeError::Backend`] when the floodfill stack cannot be allocated
    /// (upstream logs and segments nothing; this pipe refuses typed).
    pub fn segmentize(&mut self) -> Result<(), PipeError> {
        let cells = usize::try_from(self.width)
            .ok()
            .and_then(|w| usize::try_from(self.height).ok().and_then(|h| w.checked_mul(h)))
            .map(|area| area / 32)
            .ok_or_else(|| PipeError::Backend("highlights segmentation stack overflows".to_owned()))?;
        let mut stack = FloodStack {
            cells: Vec::new(),
            pos: 0,
        };
        stack
            .cells
            .try_reserve_exact(cells)
            .map_err(|_| PipeError::Backend("highlights segmentation stack over budget".to_owned()))?;
        stack.cells.resize(cells, FloodPos::default());
        let (width, height, border) = (self.width, self.height, self.border);
        let mut id = 2;
        'seeds: for row in border..height - border {
            for col in border..width - border {
                if id >= self.slots - 2 {
                    break 'seeds;
                }
                if peek(&self.data, width, row, col) == 1 && self.floodfill(row, col, id, &mut stack)
                {
                    id += 1;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]
    // Test-side mask painting only: coordinates stay in the positive plane.
    #![allow(clippy::cast_sign_loss)]
    use super::Segmentation;
    use lightamer_oracle::segmentize_probe;

    const EDGE: i32 = 64;
    const BORDER: i32 = 9;

    fn paint(mask: &mut [u32], rows: std::ops::Range<i32>, cols: std::ops::Range<i32>) {
        for row in rows {
            for col in cols.clone() {
                mask[(row * EDGE + col) as usize] = 1;
            }
        }
    }

    fn masks() -> Vec<(&'static str, Vec<u32>)> {
        let mut cases = Vec::new();
        cases.push(("empty", vec![0u32; (EDGE * EDGE) as usize]));
        let mut block = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut block, 20..26, 20..26);
        cases.push(("block", block));
        let mut pair = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut pair, 16..20, 16..20);
        paint(&mut pair, 40..44, 40..44);
        cases.push(("pair", pair));
        let mut close = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut close, 16..20, 16..20);
        paint(&mut close, 22..26, 16..20);
        cases.push(("close", close));
        let mut ell = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut ell, 16..30, 16..19);
        paint(&mut ell, 27..30, 16..30);
        cases.push(("ell", ell));
        let mut ring = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut ring, 16..28, 16..28);
        paint(&mut ring, 19..25, 19..25);
        for row in 19..25 {
            for col in 19..25 {
                ring[(row * EDGE + col) as usize] = 0;
            }
        }
        cases.push(("ring", ring));
        let mut diag = vec![0u32; (EDGE * EDGE) as usize];
        for k in 0..24 {
            diag[((16 + k) * EDGE + 16 + k) as usize] = 1;
        }
        cases.push(("diag", diag));
        let mut dots = vec![0u32; (EDGE * EDGE) as usize];
        dots[(20 * EDGE + 20) as usize] = 1;
        dots[(30 * EDGE + 34) as usize] = 1;
        dots[(40 * EDGE + 18) as usize] = 1;
        cases.push(("dots", dots));
        let mut thin3 = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut thin3, 24..25, 20..23);
        cases.push(("thin3", thin3));
        let mut thin4 = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut thin4, 24..25, 20..24);
        cases.push(("thin4", thin4));
        let mut full = vec![0u32; (EDGE * EDGE) as usize];
        paint(&mut full, BORDER..EDGE - BORDER, BORDER..EDGE - BORDER);
        cases.push(("full", full));
        cases
    }

    #[test]
    fn tables_match_the_verbatim_probe() {
        // The last plane row stays out of the `data` comparison: on the
        // copy combine path (radius <= 3) upstream memcpys uninitialized
        // scratch there, so the C bytes depend on heap history (fresh
        // heaps read zero, churned heaps read stale). No consumer loop
        // reads that row — every scan stops at `height - border` or
        // tighter — so the transcription's zeros match everywhere defined.
        let rows = usize::try_from(EDGE).expect("edge fits");
        let cols = rows;
        for (name, mask) in masks() {
            for radius in [0, 1, 2, 4, 6, 8] {
                let oracle = segmentize_probe(&mask, EDGE, EDGE, BORDER, radius, 256)
                    .expect("probe runs");
                let mut table = Segmentation::init(EDGE, EDGE, BORDER, 256).expect("table builds");
                table.data.copy_from_slice(&mask);
                table.combine(radius);
                table.segmentize().expect("table segments");
                assert_eq!(table.slots, oracle.slots, "{name} r{radius}: slots");
                assert_eq!(table.nr, oracle.nr, "{name} r{radius}: nr");
                for row in 0..rows - 1 {
                    assert_eq!(
                        table.data[row * cols..(row + 1) * cols],
                        oracle.data[row * cols..(row + 1) * cols],
                        "{name} r{radius}: data row {row}"
                    );
                }
                for (id, frame) in oracle.boxes.iter().enumerate() {
                    assert_eq!(
                        [
                            table.xmin[id],
                            table.xmax[id],
                            table.ymin[id],
                            table.ymax[id],
                            table.size[id]
                        ],
                        *frame,
                        "{name} r{radius}: slot {id}"
                    );
                }
            }
        }
    }

    #[test]
    fn slot_budget_clamps_like_init() {
        let tiny = Segmentation::init(32, 32, 4, 10).expect("table builds");
        assert_eq!(tiny.slots, 256);
        let wide = Segmentation::init(32, 32, 4, 300).expect("table builds");
        assert_eq!(wide.slots, 300);
        let oracle = segmentize_probe(&vec![0u32; 32 * 32], 32, 32, 4, 0, 300).expect("probe runs");
        assert_eq!(oracle.slots, 300);
        assert_eq!(wide.nr, oracle.nr);
    }

    #[test]
    fn degenerate_dimensions_refuse_typed() {
        assert!(Segmentation::init(0, 32, 4, 256).is_err());
        assert!(Segmentation::init(32, -1, 4, 256).is_err());
    }
}
