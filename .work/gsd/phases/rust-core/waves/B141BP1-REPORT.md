# B14-1b′-1 — path mask geometry (no self-intersection removal)

Lane: B14-1b′-1. Time box start: 2026-12-09 15:46 CST. Baseline commit
`42dbfe28`; `CI=1 Scripts/rust-test.sh` 1512 passed / 0 failed / 59 ignored;
`extract.sh mask` 20 fragments, `--check` and `--pincheck` OK.

## 1. Design

### D1. Rust module and public surface

New module `crates/lightamer-blend/src/path.rs` (declared `pub mod path;` in
`lib.rs`; no new crate, no change to `mask.rs`; not re-exported at the crate
root because only the gate and lane ③/④ consume it). The name follows the
upstream file (`masks/path.c`) and the module-per-shape convention that
`mask.rs` already states in its own doc comment.

- `pub struct PathNode { pub corner: [f32; 2], pub ctrl1: [f32; 2],
  pub ctrl2: [f32; 2], pub border: [f32; 2], pub state: u32 }` — the
  transcription of `dt_masks_point_path_t` (`masks.h:266-274`). `state`
  carries the upstream enum value (`DT_MASKS_POINT_STATE_NORMAL = 1`,
  `..._USER = 2`) but, like upstream, the renderer never reads it (the only
  reader is `_path_init_ctrl_points`, a GUI edit path); it is kept because
  the XMP reader (lane ④) produces it and dropping it would force a lossy
  round trip at the model boundary.
- `pub struct PathGeometry { pub points: Vec<f32>, pub border: Option<Vec<f32>> }`
  — the harvested `points` / `border` arrays, interleaved x,y, with upstream
  layout preserved: the first `3 * n` points of both arrays are the per-node
  control head (`ctrl1 / corner / ctrl2` in `points`; six floats per node in
  `border`, partially overwritten during the run), followed by the sampled
  outline. `with_border == false` gives `border: None`; `with_border == true`
  gives `Some` even when empty (`n == 0`) and when only the per-segment
  `(0, 0)` samples exist (`n < 3`, eight points for `n = 2`).
- `pub fn path_points(nodes: &[PathNode], image: (u32, u32), space: &dyn MaskSpace,
  with_border: bool) -> PathGeometry`, a line-by-line transcription of
  `_path_get_pts_border` with `source = FALSE`, `transf_direction =
  DT_DEV_TRANSFORM_DIR_BACK_INCL`, `iop_order` unused. `image` is the
  uncropped pipe input (`pipe->iwidth`, `pipe->iheight`), the same unit
  `RoiGeometry::image_width/height` carries for the rasterizers.
- `path_points` cannot fail: upstream's `return 0` arms are allocation
  failures, which Rust's `Vec` reports by aborting; the geometry itself has no
  other failure path. (The oracle probe still reports `BadInput` for mismatched
  buffer lengths.)

### D2. Private dynamic buffers

Two module-private types mirror the upstream API only where the transcribed
code calls it:

- `struct DynBuf { buf: Vec<f32> }` — `add_2`, `reserve_n(n) -> &mut [f32]`
  (pushes `n` zeros then returns that tail; upstream leaves it uninitialized
  and every caller fills it), `add_zeros(n)`, `get(offset: i32)` (negative
  offset from the end), `set(offset, value)`, `position()`, `reset()`.
  `reset` and `_path_fill_gaps` are transcribed here (not left to lane ②)
  because the function is part of the geometry text; it is unused by this
  lane and carries `#[expect(dead_code)] // lane B14-1b'-2 consumes it`.
  Capacity growth is irrelevant to values, so the growth-check branches are
  not transcribed.
- `struct IntBuf { buf: Vec<i32> }` — `add_2` only. The indices
  `_path_points_fill_border_gaps` records are consumed by the lane-② bitmap
  scan (`position` is only read by `_check_cutable` there), so this lane
  writes but never reads them.

`dt_masks_dynbuf_harvest` has no Rust counterpart: `path_points` moves the
`Vec` out of the buffer at the end. `get`/`set` index a slice directly under
the module's `clippy::indexing_slicing` expectation; a violated precondition
panics in every profile. Upstream's `assert` is compiled out because the
oracle TU builds with `NDEBUG`, so a violated precondition there is an
out-of-bounds read (UB), not a caught error: the Rust form is stricter, and
the gate's inputs never violate it.

### D3. List access

Upstream's `GList` walks become slice indexing: node `k`, its "next" node
`(k + 1) % n`, its "next-next" `(k + 2) % n`; `_path_is_clockwise` iterates
`0..n` with `(i + 1) % n`. `g_list_length(form->points)` is `nodes.len()`;
`g_list_shorter_than(points, 3)` is `nodes.len() < 3` (upstream returns
`TRUE` for exactly that). `cw = _path_is_clockwise(form)` is `1` or `0` in C;
the `if(cw == 0) cw = -1` conversion is kept as `if clockwise { 1 } else { -1 }`
(identical because the function is a `gboolean`). No linked list is
materialized.

### D4. The self-intersection stub

`_path_find_self_intersection` (`path.c:1145-1432`) is split:

- Transcribed now (the (a) prefix, `path.c:1151-1211`): the empty-input
  guard, the `last_valid` scan, the extrema scan with the in-place refill of
  invalid samples (`border[i*2] = border[src*2]`), and the ordered-index pass
  (`posextr_ord`). Its inputs are unobservable downstream in this lane, so
  the dead reads are closed with `let _ = (…)` and the dead array with
  `let _ = posextr_ord;`, both commented for lane ②. `_border_index_order`
  (`path.c:915-919`) belongs to this prefix and is transcribed here; the rest
  of the 899-1123 helper block stays with the bitmap scan.
- Left to lane B14-1b′-2: the bitmap scan (`(c)`, `path.c:1216-1432`) and its
  helpers `_find_closer_point`, `_optimize_intersection_points`,
  `_check_cutable` (already in the oracle TU, so lane ② only touches Rust).

The stub is `fn refill_invalid_border_samples(border: &mut [f32], nb_corners:
usize) -> usize`, carries `// lane B14-1b'-2 transcribes` and returns `0` (no
intersections). The skip-zone writer at `path.c:1884-1909` is transcribed
verbatim; with zero intersections its loops execute zero times. Domain guard:
a fixture is in-domain when the probe's border samples (index `3*n` onward)
contain no `DT_INVALID_COORDINATE` x; the test asserts that per fixture
before comparing.

### D5. Probe ABI

`csrc/mask_path_tu.c` compiles the fragments and exposes

```c
int oracle_mask_path_pts(const float *nodes, int nb,
                         int iwidth, int iheight,
                         int crop_x, int crop_y,
                         int with_border,
                         float *points_out, int points_cap,
                         float *border_out, int border_cap,
                         int *counts_out /* floats: [points, border] */);
```

`nodes` is the flat per-node array `corner[2], ctrl1[2], ctrl2[2], border[2],
state` (9 floats): the wrapper casts `state` with `(dt_masks_points_states_t)
(int)src[8]` (truncation) and the fixtures only pass 1 or 2. It builds a
`GList` chain and a `dt_masks_form_t` with `source = {0, 0, 0}` (unread with
`source = FALSE`), calls `_path_get_pts_border(NULL, &form, 0,
DT_DEV_TRANSFORM_DIR_BACK_INCL, &pipe, ..., FALSE)`. `counts_out` and both
capacities are in **floats** (twice the upstream point counts), so the Rust
side allocates the `Vec` directly from `counts_out`. Returns 1 when the
buffers were large enough and filled; 0 when short (the caller's retry path).
The harvested arrays are freed with `dt_free_align` inside the wrapper.
`src/lib.rs::probe_mask_path_pts` does the two-call capacity dance (empty
slices, then exact `Vec`s), length-checks the node array (`len % 9 == 0`) and
returns `(points: Vec<f32>, border: Vec<f32>)`, with `OracleError::BadInput`
for a malformed node array or negative image sizes.

### D6. Fixtures

Coordinates are normalized on the uncropped frame (0..1). Every fixture runs
twice: `IdentitySpace` over 5760x3840 and `CropSpace::new(140, 96)` over the
22 MP geometry (uncropped 5920x3950). The crop positive control runs on the
**same** frame size (5920x3950, identity vs crop), removing the frame-size
confound; the test additionally asserts the two arms differ at the first
sample. Fixture data is generated in Rust and formatted into the node array
for both sides, so both sides see bit-identical inputs; smooth control points
come from a helper that evaluates upstream's `_path_catmull_to_bezier`
(`path.c:546-563`) in the same f32 order.

| # | shape | branch pinned | border points 5760 / 5920 |
|---|---|---|---|
| F1 | sharp quadrilateral, no feather, no border array | recursion split, `_path_get_XY`, zero-radius border arithmetic | n/a (border not requested) |
| F2 | smooth loop, zero feather | curved closed shape, border on the path | 34915 / 35530 |
| F3 | sharp triangle, feather 0.0015 | sharp-corner gap -> `_path_points_fill_border_gaps` arc | 38125 / 37256 |
| F4 | F2 with feather 0.03 | smooth feather (`_smoothstep` radius) | 47087 / 47657 |
| F5 | F4 traversed backwards (order reversed, controls swapped) | `cw` sign: feather on the other side | 47085 / 47653 |
| F6 | 5-node sharp/smooth mix, feather 0.01 | mixed segments | 51939 / 52745 |
| F7 | 5 nodes with two coincident sharp ones, no border array | zero-length segment: derivative-zero branch (`with_border = false` skips the segment-end and INVALID-head patches, which are border-only and left to lane ②) | n/a (border not requested) |
| F8a | 40-node smooth loop, feather 0.005 | `nb >= 30`, `N = 1`, smoothed slerp tangents | 120354 / 122810 |
| F8b | 80-node smooth loop + one-corner spike, feather 0.001 | `N = 2`, `agrees == false` -> derivative fallback | 160580 / 164512 |
| F9 | 2 nodes, feather 0.01 | `nb < 3`: `withborder = false`; head 6n zeros + one `(0,0)` sample per segment (8 points) | 8 / 8 |
| F10 | 3 nodes, feather 0.015 | smallest `nb >= 3` border recursion | 33342 / 34396 |

The readings are the oracle border point counts (upstream units); the gate
compares the arrays, not these counts, but they document which sizes each
fixture reaches.

### D7. Bit-exact risk list

| risk | treatment |
|---|---|
| `f64` promotions in `_path_border_get_XY` (derivative, slerp, final `*xb`/`*yb` sum) | explicit `f64::from` at each promotion; the final sum runs in f64 and narrows once on assignment |
| `_path_points_fill_border_gaps` mixed `double`/`float`: `angle_2d` returns f32 then widens; `incra`/`incrr` narrow to f32; `aa = a1 + incra` is a double add narrowed to f32 | same promotion/narrowing points as upstream |
| `dt_fast_hypotf` is dt's own `sqrtf(x*x + y*y)`, not `hypotf`, and is called with `(y, x)` order | `fast_hypot(y_delta, x_delta)` = `(x*x + y*y).sqrt()` |
| C truncation `(int)value` (`arc_len`, `N = nb / 40`, indices) | Rust `as i32` truncates toward zero; out-of-range saturates on ARM64 like the C `fcvtzs`; noted as an accepted deviation |
| three implicit int/float conversions: `bmax[0] - rb[0] > 1` (int 1 -> float), extrema scan (`xmin as f32` compare, then `border as i32` truncating assign), recursion terminal `(int)path_min[0] - (int)path_max[0]` (each operand truncated, then int subtraction) | each is written as the two-step C form, never as a fused expression |
| libm: `atan2f`, `cosf`, `sinf`, `sqrtf`, `fabs`, `acos`, `sin`, `fmaxf` | `f32::atan2/cos/sin/sqrt/abs/max` and `f64::acos/sin` lower to the same system libm; the gate is bitwise |
| `MIN` (NaN passthrough) and operand order `cw * border[1] * MIN(wd, ht)` | `min_c` mirrored; left-to-right order kept |
| header bookkeeping stored as floats: slot 2 is `-pb` (`int`), **slot 4 is `-size_t`** (wraps to `2^64 - pos` before the float conversion) | slot 2 = `-(pb as f32)`; slot 4 = `(0u64.wrapping_sub(pos as u64)) as f32`; the gate caught this on the first run |
| `f32` vs `f64` in `_smoothstep` | all f32, `t` narrowed from the recursion's f64 exactly like the C call |
| zero-length segment sentinel | `==` comparison, no arithmetic on the sentinel before the guard |

## 2. Design review disposition

`B141BP1-design-review.log`: `GO / 17 issue` (16 numbered findings + scope
note; 17 numbered entries). Every item is dispositioned below; the design
text above already carries the rewrites.

| # | finding | disposition |
|---|---|---|
| 1 | slot-4 `size_t` negation missing from D7 | accepted; D7 now names it, and the implementation already wraps (`path.rs` slot-4 assignment) |
| 2 | D2/D4 contradiction on `reset`/`_path_fill_gaps` | accepted; design now states option (b): `_path_fill_gaps` transcribed here with `#[expect(dead_code)]`, lane ② consumes it |
| 3 | `get`/`set` shape vs crate lints; NDEBUG | accepted; D2 now fixes the form (direct indexing under the module expectation, panic at any profile) and the NDEBUG/UB note |
| 4 | `_border_index_order` ownership and dead readings | accepted; D4 names it as this lane's and documents `let _` |
| 5 | (a)/(c) intervals off by a few lines | accepted; (a) = `1151-1211`, (c) = `1216-1432` as recorded in §3 |
| 6 | `dt_fast_hypotf` missing from D7 | accepted; D7 row added, function transcribed as `fast_hypot` |
| 7 | three int/float implicit conversions missing | accepted; D7 row added |
| 8 | probe units (floats vs points) unspecified | accepted; D5 now fixes floats for capacities and counts, matching the C wrapper |
| 9 | `state` conversion unspecified | accepted; D5 names `(int)` truncation and the 1/2 fixture constraint |
| 10 | false "`Some(vec![])` never appears" | accepted; D1 now states the `n == 0` / `n < 3` cases |
| 11 | positive control confounded by frame size | accepted; D6 now uses identity over 5920x3950 vs crop over 5920x3950 |
| 12 | F9 "head only" wrong (border count is 8) | accepted; D6 row corrected |
| 13 | no machine check that F8b/F3 reach their branches | accepted in substance: the reverse controls (§5) are the proof (F3 red under 3/7, F8b red under 4/9); no extra assertion was added because the gate already fails when the branch is bypassed |
| 14 | stub signature/docs/naming not in D1/D4 | accepted; D1/D4 name the stub signature, module naming and the README/NOTICE call (NOTICE: no new entry, the existing "darktable attribution method" section covers source-level ports; B14-1b set the precedent) |
| 15 | list access (no finding) | confirmed; D3 now states the `cw` equivalence explicitly |
| 16 | `reserve_n` zeroing (no finding) | confirmed unchanged |
| 17 | domain argument (no finding) | confirmed unchanged |

## 3. Function → fragment intervals and Rust map

All ranges are from the pinned `0217b5f1d5`; each was re-read to the function
boundary (doc comment first line through the closing brace).

| upstream function | path.c range | fragment | Rust |
|---|---|---|---|
| `_path_centroid` | 55-91 | `mask_path_centroid.inc` | not transcribed (source branch only) |
| `_path_get_XY` | 114-134 | `mask_path_get_xy.inc` | `path_get_xy` |
| `_path_border_get_XY` | 136-255 | `mask_path_border_get_xy.inc` | `path_border_get_xy` |
| `angle_2d` | 258-272 | `mask_path_angle_2d.inc` | `angle_2d` |
| `_path_is_clockwise` | 633-654 | `mask_path_is_clockwise.inc` | `path_is_clockwise` |
| `_path_fill_gaps` | 656-714 | `mask_path_fill_gaps.inc` | `path_fill_gaps` (dead until lane ②) |
| `_path_points_fill_border_gaps` | 716-821 | `mask_path_fill_border_gaps.inc` | `path_points_fill_border_gaps` |
| `_smoothstep` + `_path_points_recurs` | 823-896 | `mask_path_recurs.inc` | `smoothstep`, `path_points_recurs` |
| `_dist_squared_2d`, `_border_index_wrap_around`, `_border_index_order`, `_find_closer_point`, `_optimize_intersection_points`, `_check_cutable` | 899-1123 | `mask_path_intersection_helpers.inc` | only `border_index_order` (lane ② gets the rest) |
| `_nb_wctrl_points` | 1126-1132 | `mask_path_nb_wctrl.inc` | `nb_wctrl_points` |
| `_path_find_self_intersection` | 1134-1432 | `mask_path_self_intersection.inc` | prefix `refill_invalid_border_samples`; `(c)` is lane ② |
| `_path_get_pts_border` | 1434-1937 | `mask_path_pts_border.inc` | `path_points` |
| `dt_masks_points_states_t`, `dt_masks_point_path_t`, `DT_INVALID_COORDINATE` | masks.h 171-175, 266-274, 670 | `mask_path_point.inc` | `PathNode`, `INVALID_COORDINATE` |
| `dt_masks_dynbuf_t` + float API | masks.h 551-557, 1496-1708 | `mask_dynbuf.inc` | `DynBuf` |
| `dt_masks_intbuf_t` + int API | masks.h 559-565, 1738-1821 | `mask_intbuf.inc` | `IntBuf` |
| `feqf` | math.h 130-135 | `mask_feqf.inc` | not transcribed (source branch only) |
| `dt_fast_hypotf` | math.h 432-438 | `mask_fast_hypot.inc` (existing fragment) | `fast_hypot` |
| `g_list_shorter_than`, `g_list_next_wraparound` | darktable.h 917-930, 938-942 | `mask_glist.inc` | slice indexing |

## 4. Use-case table (fixtures × configuration)

| fixture | identity 5760 (border points / invalid) | crop 5920 (border points / invalid) | result |
|---|---|---|---|
| F1 no border | points-only | points-only | bit-equal |
| F2 | 34915 / 0 | 35530 / 0 | bit-equal |
| F3 | 38125 / 0 | 37256 / 0 | bit-equal |
| F4 | 47087 / 0 | 47657 / 0 | bit-equal |
| F5 | 47085 / 0 | 47653 / 0 | bit-equal |
| F6 | 51939 / 0 | 52745 / 0 | bit-equal |
| F7 no border | points-only | points-only | bit-equal |
| F8a | 120354 / 0 | 122810 / 0 | bit-equal |
| F8b | 160580 / 0 | 164512 / 0 | bit-equal |
| F9 | 8 / 0 | 8 / 0 | bit-equal (head zero + two `(0,0)` samples) |
| F10 | 33342 / 0 | 34396 / 0 | bit-equal |

All arrays (head included) compare by `to_bits`; `points` lengths are twice
the point counts. The identity arm additionally runs for `with_border ==
false` (F1 sub-case and `points_without_border_match_oracle`).

## 5. Reverse controls

Each control was applied alone to `crates/lightamer-blend/src/path.rs`,
`cargo test -p lightamer-pipeline --test path_oracle` was run, and the file
was restored with `git checkout -- crates/lightamer-blend/src/path.rs`
(`git status --porcelain --untracked-files=no` empty after each restore).

| # | mutation | result |
|---|---|---|
| 1 | skip `space.input_to_roi` on both arrays | both crop arms red (`F1 crop points sample 0: 1184 != 1044`; `F5 reversed crop: 1627.9999 != 1487.9999`); the identity-only test stayed green |
| 2 | `cw` = 0 instead of -1 | only `reversed_order_moves_the_feather` red (F5) |
| 3 | never take the border-gap branch | `F3 sharp feather identity points: length` red |
| 4 | force `have_smoothed = false` | `F8a dense 40 identity points: length` red |
| 5 | recursion terminal `0.0001 -> 0.001` | `F1 sharp square identity points: length` red (all curves change count) |
| 6 | skip the `(a)` refill prefix | all green — honest negative: the in-domain fixtures have no invalid samples, so the refill has nothing to do; lane ②'s self-intersection fixtures must pin it |
| 7 | `incra / (l + 1)` | `F3 ... border sample 26096: 4900.8945 != 4900.9326` red |
| 8 | drop the post-transform falloff head restore (`border[k*6+i] = border_init[k*6+i]`) | F2/F5 identity border red (`sample 2: 0 != -24`), 2 of 3 tests — both arms, not the task book's predicted "crop red / identity green". Supplementary mutation: removing only the pre-transform INVALID head patch (`path.c:1759-1781`, `path.rs` head fix) is green here; it is border-only and lane ② pins it |
| 9 | force `agrees = true` | `F8b dense 80 spike identity points: length` red (proves F8b reaches the fallback branch; F8a stays green) |

## 6. The stub

`crates/lightamer-blend/src/path.rs`:

```rust
fn refill_invalid_border_samples(border: &mut [f32], nb_corners: usize) -> usize
```

- runs the (a) prefix (`path.c:1151-1211`) in place: `last_valid` search, the
  extrema scan and the refill of `INVALID_COORDINATE` samples;
- computes `posextr_ord` through `border_index_order` and discards it with
  `let _ = posextr_ord;` (comment: lane B14-1b′-2 consumes it);
- returns 0, so `inter_count == 0` and the transcribed skip-zone writer runs
  zero iterations.

Lane B14-1b′-2 must add the bitmap scan and the three helpers (they are
already extracted into the oracle TU), replace the stub's return value, and
add fixtures that actually write skip zones (the boundary guard in the gate
turns red for any fixture that does).

## 7. Test count

Baseline 1512 passed / 0 failed / 59 ignored. Added 3 non-ignored tests in
`crates/lightamer-pipeline/tests/path_oracle.rs`:
`path_geometry_matches_oracle_bitwise`, `reversed_order_moves_the_feather`,
`points_without_border_match_oracle`. Expected final: 1515 passed / 0 failed
/ 59 ignored (verified in §8).

## 8. Full checks

| # | command | result |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=48%)` |
| 2 | `CI=1 cargo build --workspace --all-targets --locked` | exit 0; the log has zero `warning` lines |
| 3 | `CI=1 Scripts/rust-test.sh` | exit 0; `tests total passed=1515 failed=0 ignored=59`; fmt/clippy/oracle-symbols clean (`465 global symbols, no duplicates`) |
| 4 | `cargo xtask layers` | `OK: 31 crates, no layering violations` |
| 5 | `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| 6 | `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| 7 | `cargo xtask check-order-sync --upstream …/refs/dt-master` | `OK (97 modules)` |
| 8 | `LIGHTAMER_DT_REF=… tools/extract.sh mask --check` / `--pincheck` | 37/37 `OK`; `PINCHECK OK: all dt fragments at 0217b5f1d5`; manifest guard 426 |
| 9 | `git diff 42dbfe28..HEAD --stat` | 31 files: the three allowed crate paths (`lightamer-blend`, `lightamer-oracle`, `lightamer-pipeline/tests`) plus this lane's three `.work/.../B141BP1-*` records |
| 10 | `git diff 42dbfe28..HEAD -- Cargo.lock` | empty |
| 11 | deleted function lines (`git diff … -- '*.rs' \| grep -E '^-[^-].*\bfn '`) | 0 |
| 12 | `node ohmyrust.mjs audit --cwd crates/lightamer-blend` | 90/100; the two `RAW_BOOL_PARAM` warnings are on pre-existing `mask.rs` fold lines, none in `path.rs` |

## 9. Deviations and fixture substitutions

- **Fixtures retuned against upstream reality.** The task book's F1 (sharp
  square, zero border), F3 (sharp feather 0.03), F5 (bare node reversal), F7
  (coincident nodes with border), F8a/F8b (feather sizes) and F10 all wrote
  skip zones in the pinned upstream under at least one frame size; the
  readouts were `F1 16 invalid`, `F5 9 invalid`, `F7 1`, `F8a 3` at 5920, and
  sharp triangles flip between 0 and 1 with feather size (the bitmap scan
  works on integer pixel centers, so borderline arcs flip per frame size).
  Final choices above are the smallest feathers that stay clean in both
  frames; F1 and F7 run with `with_border = false` (points-only), which still
  executes the zero-radius border arithmetic and the degenerate segment, but
  the border array is not gated for them. The skip-zone fixtures belong to
  lane ②.
- **F5 reversal.** A bare vector reversal mis-attaches the control points
  (each control belongs to one end), producing a different, self-intersecting
  shape. F5 reverses the order and swaps `ctrl1`/`ctrl2`, i.e. the same shape
  traversed backwards, which is what the clockwise-sign control needs.
- **Drawer order.** The task book listed `mask_path_get_xy` at 114-134 and
  `mask_path_angle_2d` at 258-272 (correct); `(a)`/`(c)` split is
  `1151-1211` / `1216-1432` (review finding 5).
- **`source` branch.** Not transcribed (render chain passes FALSE); the C TU
  still compiles it verbatim, which is why `_path_centroid`, `feqf` and the
  four transform-direction constants are in the oracle shim/TU.
- **Skill suggestions vs repo rules.** ohmyrust recommends `thiserror`,
  `clap`-era structure and nextest; this repo keeps hand-written errors, no
  new dependencies and `Scripts/rust-test.sh` (AGENTS.md "ohmyrust 在本仓
  的边界"). rust-best-practices suggests one assertion per test; the gate is
  intentionally one test per fixture family with bitwise assertions.
- **NDEBUG.** The oracle TU is built with `-DNDEBUG`, so upstream's `assert`
  in dynbuf `get`/`set` is compiled out; Rust panics instead (stricter).
- **ohmyrust audit.** `node /Users/kamasylvia/.agents/skills/ohmyrust/scripts/ohmyrust.mjs audit --cwd crates/lightamer-blend` was run after the last code edit; findings are recorded in §11.

## 10. Open items (not this lane)

- Lane B14-1b′-2: bitmap scan, `_find_closer_point`,
  `_optimize_intersection_points`, `_check_cutable`, `_path_fill_gaps`
  activation, skip-zone fixtures, border array gating for F1/F7 shapes. It
  must also pin the two border-only blocks this lane's in-domain fixtures
  never reach: the segment-end patch (`path.c:1662-1690`) and the INVALID head
  patch (`path.c:1759-1781`).
- Lane ③ (ROI rasterization) consumes the head layout this lane preserves.
- Lane ④ (shapes/XMP/CLI/22 MP gate/demo) owns `mask.rs` dispatch and the
  XMP member row.

## 11. Risks

- The gate's domain is "no skip zone"; self-intersecting inputs render
  differently until lane ② lands (documented, not silent).
- Border-point counts near the 22 MP frame are large (up to ~164k points per
  fixture); the gate is still sub-second.
- `as i32` saturation for out-of-range floats differs from C's undefined
  behavior; no in-domain input reaches it (sentinel equality guards first).

## 12. Self-review

`B141BP1-review.log`: `PASS / 2 error + 6 minor` (8 numbered findings, then 9
no-finding confirmations).

| # | finding | disposition |
|---|---|---|
| E1 | `upstream/MANIFEST.md` missing the 17 new fragments | fixed: new `## mask path` section with all 17 rows (path/blob/ranges); `ls *.inc \| wc -l` and the table count now agree |
| E2 | report §5 row 8 contradicted the meter (it described the wrong block) | fixed: row 8 now records the falloff-head-restore mutation (`F2/F5 identity border sample 2: 0 != -24`, both arms) plus the separate INVALID-head-patch mutation as supplementary |
| m3 | D5 promised negative-size validation that did not exist | fixed in code: `probe_mask_path_pts` now rejects negative image sizes; D5 and the function doc agree |
| m4 | F7 claimed the segment-end patch, which `with_border = false` skips | fixed in D6/§4 wording; the two border-only blocks are listed as lane-② obligations in §10 |
| m5 | `DynBuf::get` doc said "debug builds" | fixed: panics in every profile, matching D2 |
| m6 | §3 table missing `dt_fast_hypotf` | fixed: row added (existing fragment) |
| m7 | `mask_path_tu.c` header still said it calls the verbatim transform fragment | fixed: it now says it links mask_tu.c's single definition |
| m8 | READMEs uncommitted, report placeholders | fixed in the final commit: both READMEs, §8/§12/§13 are filled and committed with this report |

After the fixes the gate was rerun (3 passed), fmt/clippy were rerun (clean),
and the full `rust-test.sh` was rerun on the final tree (§8 row 3).

## 13. Acceptance

- [x] Oracle: 17 verbatim fragments (`--check` 37/37, `--pincheck` OK,
  manifest 426), `mask_path_tu.c` with 36/32 layout asserts, probe in
  `src/lib.rs`, fragment list in `build.rs`.
- [x] Rust: `path.rs` transcribes the geometry (recursion, head, gap arcs,
  cw sign, smoothed tangents, loader crop) and stubs only the (a) prefix +
  zero intersections, marked for B14-1b′-2.
- [x] Gate: 10 fixtures × {identity 5760, crop 5920} with the same-frame
  positive control, bitwise on both arrays (head included), domain guard per
  fixture; 3 tests, all green.
- [x] Reverse controls 1-9 recorded with actual readings; the two honest
  negatives (6, 8-adjacent) are stated, not papered over.
- [x] Docs: oracle README (B14-1b′-1 section), blend README, MANIFEST; NOTICE
  needs no new entry (existing darktable attribution method covers
  source-level ports; B14-1b precedent).
- [x] Checks: build all-targets zero warnings, rust-test 1515/0/59, static
  gates, extract check/pincheck, Cargo.lock untouched, no deleted function
  lines, ohmyrust audit has no new finding in `path.rs`.
- [x] Reviews: design `GO / 17 issue` dispositioned; self-review `PASS / 2
  error + 6 minor` dispositioned.
- [ ] 22 MP rendering: out of scope for this lane (no rendering).
- [ ] Lane ②: bitmap scan, skip-zone fixtures, segment-end + INVALID-head
  patches, border gating for F1/F7 forms.
