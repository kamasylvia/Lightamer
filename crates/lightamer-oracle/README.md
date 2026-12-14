# lightamer-oracle — verbatim upstream runner (test-only)

Runs darktable module code **byte-for-byte** as extracted from the pinned
tag, behind stub interfaces and a small chain runner, so Rust
transcriptions compare pixels against the real thing instead of a
re-implementation. Links into test binaries only (`cargo xtask layers`
refuses it as a normal dependency).

## Layout

- `upstream/*.inc` — verbatim fragments, one concern each. Provenance per
  file in `upstream/MANIFEST.md`; re-extracted by `tools/extract.sh`.
- `stubs/dt_shim.h` — minimal darktable interface: only the types, macros,
  and declarations the fragments touch. Struct layouts are oracle-local
  (behavior comes from verbatim logic, not ABI); enumerator *values* copy
  upstream with a citation each.
- `stubs/stubs.c` — pure-interface stand-ins (cache, log, GUI, glib list).
  No upstream logic; behavior differences (if any) are in the table below.
- `csrc/chain.c` — the mini pipe: one module table, build phase (init +
  `reload_defaults` + `commit_params` against the image snapshot, with the
  pipe type set from the caller's render kind), geometry phase
  (`modify_roi_out` threading), process phase (in chain order,
  `dt_dev_prepare_piece_cfa` then `process` per stage, `pipe->dsc`
  evolving). ABI in `csrc/oracle_abi.h`.
- `csrc/*_tu.c(pp)` — translation units: shim + fragments in dependency
  order. Upstream callback names collide across modules (every iop defines
  `process`), so each TU after the first macro-renames them
  (`hotpixels_process`, …) before the verbatim includes; the `.inc` bytes
  stay untouched. The box-mean TU (`boxmean_tu.cpp`) compiles the C++
  fragment as C++17 like upstream, with the shim under `extern "C"`.
  `*_glue.c` holds the scalar params fill/read pair so
  Rust never mirrors the C struct layout. Test-only conversions that call
  file-static upstream functions (temperature's temp/tint legs) live as a
  marked section at the end of their TU, since no other TU can see them;
  the highlights TU ends with the same kind of probe for the segment
  table (`oracle_segmentize_probe`, reached via `segmentize_probe`).
- `src/lib.rs` — the only `unsafe` boundary: `#[repr(C)]` mirrors (sizes
  asserted both sides), length checks before every call, owned results out.
  Thread-safe by construction: the one cross-call pointer
  (`oracle_active_image`) is thread-local and every call otherwise touches
  only its own stack, so parallel test threads share nothing. The bundled
  `shiftDcrawFilter` is a weak definition: binaries that also link decode's
  rawspeed (same pinned source) use the strong one with no duplicate-symbol
  complaint.

## Behavior stubs

Every stub that can differ observably from upstream, and why it cannot be
observed in this oracle's runs:

| Stub | Upstream behavior | Oracle behavior | Unobservable because |
|---|---|---|---|
| `dt_image_cache_get` / `write_release` | cache lookup + DB write of `p_width`/`p_height` | returns the chain's working image; release is a no-op | the DB has no reader here; the in-memory write lands identically (reported in `StateOut`) |
| `DT_CONTROL_SIGNAL_RAISE` | GUI metadata-update signal | no-op | no GUI, no signal bus |
| `dt_print`, `dt_iop_set_module_trouble_message` | log + GUI badge | silent | tests use valid params; trouble paths stay silent but pixels/state still compare |
| `dt_dev_write_scharr_mask` | detail mask write | `abort()` | chain pins `want_detail_mask = 0`; `process` is the only caller |
| `gtk_stack_set_visible_child_name` | panel switch | `abort()` | widget is always NULL behind `if(self->widget)` |
| `g_list_length`, `g_list_nth_data` | glib list walk | same walk, NULL-safe | identical semantics incl. NULL input |
| `MIN`/`MAX`/`CLAMP` | glib statement expressions | plain ternaries | every extracted call site passes side-effect-free arguments |
| `DT_OMP_FOR(SIMD)` / `DT_OMP_FOR_CAP_THREADS` | OpenMP parallel loops | serial | matches a no-OpenMP upstream build; pixel math identical |
| `dng_gain_maps = NULL` | DNG opcodes from EXIF | always empty | ARW carries none; flat-field stays off in every run |
| `dt_iop_image_copy_by_size` | copy, parallel past a threshold | serial `memcpy` | bytes out equal bytes in either way |
| hotpixels roi pair | inherited identity defaults | identity glue | byte-equal to `_iop_modify_roi_out/in` (`imageop.c`) |
| temperature roi pair + `reload_defaults` | inherited identity defaults; heavy GUI/dev/history defaults | identity glue + chroma-only default-fill (verbatim `_find_coeffs` / `_calculate_bogus_daylight_wb` over the already-extracted legs; GUI/preset-table parts stay out) | byte-equal roi; callers always pass explicit params, so only the chroma fill runs — and only when the chain holds a temperature stage |
| module colorspace callbacks | per-module `input/default_colorspace` | always `IOP_CS_RAW` | hotpixels answers RAW on both upstream; rawprepare never reads piece CFA (no reference in its fragments); temperature's CFA read goes through the derived piece table either way |
| `dt_wb_presets_count` / `dt_wb_preset` | rows in the WB preset store | count 0; lookup `abort()`s | the store is GUI menu data; the one extracted caller (`_find_coeffs`) loops under the count, so the preset leg is empty and falls through to the hardcoded fallback, compared exactly |
| `d65_color_matrix` invalid | DNG-embedded 3x3 when present | always invalid | ARW carries none; the matrix legs take the adobe branch on both sides |
| `camera_maker/model`, `filename`, `load_status` | EXIF strings + load result | constants (`""`, `"oracle.arw"`, OK) | only read through log gates (silent stubs) and the zero-count preset loop |
| `dt_control_log` | GUI toast | silent | like `dt_print` |
| `g_str_has_suffix` | glib suffix check | same semantics, NULL-safe | identical truth table; only `_ignore_missing_wb` calls it |
| `DT_OMP_DECLARE_SIMD` | OpenMP SIMD hint | empty | matches a no-OpenMP upstream build, like `DT_OMP_FOR` |
| lcms2 | system library | same system library (`/opt/homebrew/opt/lcms2`) | the Rust side links it dynamically too, so `cmsWhitePointFromTemp` computes identically |
| disabled stage (chain behavior, not a stub) | piece skipped whole (pixels + geometry pass through) | float tiles pass through incl. nonzero crop; `rc=2` refuses u16 input | float runs match upstream exactly (tested); u16 passthrough is inexpressible in the f32-only ABI, so it errors loudly instead of diverging |
| `dt_dev_pixelpipe_piece_hash` | cache key over the pipe history | constant 0 | the opposed GUI cache it keys is never read with a NULL GUI struct, so the value never surfaces |
| `dt_iop_clip_and_zoom_roi` | ROI zoom for non-mosaic buffers | `abort()` | mosaic runs only; all three call sites sit on `filters == 0` legs |
| `dt_iop_is_raster_mask_used` + `set/clear_raster` | mask broadcast | FALSE + no-ops | no blending here; the mask legs never run |
| `_provide_raster_mask`, `process_visualize` (TU-local) | mask/GUI legs of `process` | `abort()` | `gui_data` is NULL and the raster gate reads FALSE |
| `dt_dev_pixelpipe_type_to_str` | pipe-type name for logs | constant `"oracle"` | only feeds the silent segmentation-report `dt_print` |
| pipe `iwidth`/`iheight`/`iscale` | input-buffer size + downscale | facts dims at scale 1 | tiles run as their own image with no downscaling, like a full pipe on that image |
| `dt_print_pipe` | leveled pipe log | silent macro | like `dt_print` |
| opposed chrominance cache | GUI-struct slot, keyed by the piece hash | NULL GUI struct, so every run recomputes | each run computes from its own tile like a fresh upstream process; parallel test threads share nothing |
| `dt_unreachable_codepath` | log-and-trap marker | `abort()` | the box-mean dispatcher only calls it for unsupported channel counts, which never arrive |
| `darktable.dump_pfm_module` + `dt_dump_pfm` | debug PFM dumps | NULL switch + `abort()` | the switch stays NULL, so the dump legs never run |
| `NDEBUG` on verbatim TUs | asserts live in debug builds | defined (release policy) | upstream ships Release; the X-Trans inpaint leg legitimately reaches `roff[f0][f0]` (uniform diagonal neighborhood) and computes through with the unit ratio there |
| chroma without a temperature stage | open-time reload values | `dt_dev_init_chroma` ones | the late flag stays clear on those chains, so the pair is unread either way |
| `dt_iop_clear_module_trouble_message` | clear GUI warning badge | silent | like `dt_iop_set_module_trouble_message` (upstream implements it as that call with NULLs) |
| `dt_iop_gui_enter/leave_critical_section` | GUI mutex | no-op | every call site short-circuits first (detached GUI / NULL `gui_data`); linked but never called |
| `dt_dng_gain_map_opcode3` | OpcodeList3 GainMap lookup | always NULL | ARW carries none; commit stores NULL and the map leg skips, like upstream on map-less images |
| `dt_dng_gain_map_apply` | multiply map into float data | `abort()` | the lookup above always returns NULL, so the `if(d->gainmap_opcode3)` leg never runs |
| `dt_image_altered` | history-dirt flag from the DB | `abort()` | read only inside the highlights commit's GUI block, which short-circuits on the detached GUI |
| `dt_get_available_mem` | free host memory | fixed 8 GiB | test tiles are kilobytes, which upstream would not tile at this budget either, so the demosaic tiling check answers untiled on both sides |
| `dt_opencl_get_device_available` | free OpenCL memory | `abort()` | every oracle run takes the CPU tiling branch (`gpu = FALSE`) |
| `dt_dev_clear_scharr_mask` | detail-mask reset | no-op | the chain pins `want_detail_mask = 0`, so no mask state exists |
| `dt_mipmap_cache_get_matching_size` / `get_min_mip_from_pref` + `dt_conf_get_string_const` | thumbnail-quality rungs | fixed full quality (`FULL` outranks `0`) | the oracle always demosaics full scale; there is no reduced pipeline to compare against |
| `amaze_demosaic` | the AMaZE CPU path | `abort()` | the AMAZE arm is never selected here |
| `dt_iop_clip_and_zoom_demosaic_*` (3 legs) | approximated-zoom shortcut | `abort()` | the oracle always demosaics full scale, never the shortcut |
| `dt_colorspaces_cygm_to_rgb` | 4-Bayer CYGM leg | `abort()` | no oracle run carries the 4-Bayer flag (the matrix leg lives verbatim in the temperature TU) |
| `vng_interpolate`, `xtrans_*`, `lmmse_demosaic`, `_capture_*`, `dual_demosaic` (TU-local) | untranscribed demosaicers | `abort()` | tests select RCD, the passthroughs, or the monochrome leg only |
| `dt_iop_image_copy` | float copy | verbatim (highlights TU) | the demosaic tiled copy calls the same bytes |
| `darktable.unmuted` | debug-report gate | fixed 0 | the demosaic tiling report stays silent, like `dt_print` |
| disabled widener (chain behavior, not a stub) | skipped piece passes pixels through | `rc=2` refuses the run | a skipped demosaic would hand a 1-wide buffer to a 4-wide reader, so it errors loudly instead of diverging |
| demosaic `reload_defaults` ISO | EXIF ISO from the image | per-run `DemoFacts.iso` (0.0 on the roi/default helpers) | the helpers never read it (roi geometry ignores ISO); runs set it from the capture |
| colorin measured-matrix tables | `cameras.xml` measured matrices (`colormatrices.c`) | three empty tables (`_cnt` 0) | the A7R5 has no entry upstream, so both sides take the embedded/standard-matrix fallback; a camera that does have one would differ (the tables are not shipped) |
| colorin `reload_defaults` | GUI/dev/history profile pick | no-op | callers pass explicit params, exactly the values those defaults carry after reload for the tested images |
| colorin input-profile bookkeeping | records pipe descriptors and rewrites the image colorspace | returns NULL, records nothing | no oracle run reads `pipe->input_profile_info`; only colorin's commit calls it |
| colorin profile registry concurrency | registry guarded by `xprofile_lock` at callers | every colorin entry point serializes on one Rust mutex | upstream locks at call sites, not inside the verbatim `_get_profile`; the test fixture has no lock, so the Rust wrappers serialize the whole call |
| embedded ICC bytes | image cache `profile` blob | `ColorFacts.profile` (NULL on ARW; the DNG leg carries the matrix instead) | the pipe has no embedded-ICC fact yet, so the EMBEDDED_ICC arm falls back exactly like upstream on a profile-less image |
| colorin lcms2 transforms | `cmsCreateTransform` flags 0, called from the parallel row loop | flags 0, one mutex per transform | the mutex serializes the same `cmsDoTransform` calls; float transforms do not use lcms2's 8/16-bit cache, so bytes agree |
| `dt_iop_have_required_input_format` | refuses non-4-channel colorin input | TRUE when `colors == required_ch` | every oracle run hands colorin 4-wide float buffers |
| `g_file_test` | glib regular-file test | `access(R_OK)` | the FILE-profile tests register real ICC paths |
| HDR transfer decode/encode | PQ/HLG transfer functions | `abort()` | the registry holds no PQ/HLG profile, so `dt_colorspaces_hdr_transfer` answers NONE and the branches never run |
| colorin `_commit_hsm` | copies the DNG look table | image fields stay NULL | no oracle run carries a look table (the DNG sample has none) |
| `dt_mipmap_cache_get` / `release` | locks the mipmap buffer | hands the test's raw buffer over; release is a no-op | the exposure entry sets the thread-local buffer per call; size/flags are the FULL/BLOCKING constants |
| `dt_is_scene_referred` | workflow preference lookup | the test's answer | the exposure entry sets it per call |
| `dt_iop_is_first_instance` | chain-order scan | the test's answer | the exposure entry sets it per call |
| `dt_bauhaus_toggle_set_default` | widget default marker | `abort()` | `reload_defaults` calls it behind `if(gui_data)`; NULL here |
| `g_idle_add` | main-loop callback enqueue | `abort()` | the process setup calls it behind `if(gui_data && preview)`; NULL here |
| `_show_computed` (TU-local) | deflicker label update | `abort()` | same guard as `g_idle_add` (its address is taken, so the TU defines it) |
| `dt_ioppr_compensate_middle_grey`, `dt_Lab_2_LCH` (TU-local) | RGB/Lab histogram workers | `abort()` | gates pass `IOP_CS_RAW` only; linked because the verbatim switch takes every worker's address |
| exposure gui-data shape (TU-local) | full GTK struct | the three touched fields | `gui_data` is NULL, so the layout is never observed |

| `dt_get_debug_wtime` | monotonic wall time (gated by `unmuted`) | constant 0.0 | only feeds the silent lens perf log (`unmuted` is 0 here) |
| `dt_pthread_mutex_lock/unlock` + `darktable.plugin_threadsafe` | release-build pthread calls | same pthread calls (inline in the shim) on a statically initialized mutex | identical semantics; the verbatim lens pairs serialize lensfun access like upstream |
| md path callees (7, TU-local) | embedded-metadata correction | `abort()` | no oracle run selects the md method; linked because the verbatim dispatch takes every address |
| lens `reload_defaults` GUI tail | combobox + message reset behind `if(g)` | dropped (mid-function cut at lens.cc:3934) | `gui_data` is NULL, so the tail is dead on both sides |
| `lfDatabase` lifecycle | `init_global` loads at startup, `cleanup_global` frees | entries receive a caller-owned handle | each entry wires `global_data.db` per call, like one chain stage |
| `dt_alloc_aligned` | `posix_memalign`, contents uninitialized | zeroed on success (stub in `stubs.c`) | defined behavior below: uninitialized memory reads as zero |

## Adding another module

1. Append its manifest lines to `tools/extract.sh` (`repo|rev|path|blob|
   ranges|dest`), run it, confirm `upstream/` gains the fragments.
2. Declare its callbacks in `csrc/chain.c`, add one `MODULES` row plus its
   `output_dsc` hook (channels/datatype it leaves behind).
3. Add `csrc/<module>_glue.c`: scalar params fill/read + params-size
   helper, same shape as `rawprepare_glue.c`.
4. Add a `csrc/<module>_tu.c` including shim + fragments in dependency
   order, macro-renaming the colliding callback names first (see
   `hotpixels_tu.c`); list every new file in `build.rs` (`GLUE_SOURCES` /
   `VERBATIM_TUS` / `UPSTREAM_SOURCES` / rerun guards). Glue compiles
   with warnings on, verbatim TUs with `-w`.
5. Extend `src/lib.rs`: one `run_<module>` (+ chain entries as needed)
   reusing the same `Facts`/`Roi`/`StateOut`/`PipeType` vocabulary
   (`Facts` stays frozen once tests construct it — temperature's extras
   ride the separate `TempFacts`, see `oracle_run_temp`).
6. Extend `upstream/MANIFEST.md` and this README's tables; run
   `tools/extract.sh <module> --check`.

## Re-extract and verify

```sh
LIGHTAMER_DT_REF=/path/to/refs/dt-master tools/extract.sh rawprepare [--check]
```

Without the variable (or without `external/rawspeed`), the script skips
with a message and exits 0: the committed copies are the build input,
extraction is only provenance. `--check` re-extracts to a temp dir and
fails on the first byte difference. The manifest blob hashes guard
against tag drift before a single line is read.

## Re-pinning (one pin per line)

Each manifest line carries its own `rev` (a tag or a commit:
`git rev-parse` takes either). A fragment moves from the old pin to the
new pin only when its bytes are identical at both pins, or every module
consuming it moves in the same wave. A fragment shared with modules that
move later stays behind, marked `pending=<wave>` in the manifest naming
the wave that moves it. UP1-a..UP1-c moved all four modules to
`679d594f5d`; UP2-a moved every fragment to the then-current darktable pin
(and rawspeed to `b94b92bf6`; the exact rev lives in the dated wave
reports); UP3-2 moved every non-flip fragment to `932be3daa` (rawspeed
`0247e2382`) and left the five changed `flip` fragments behind; UP3-3
re-transcribed `flip` and moved them, so the manifest carries no waiting
fragments. `tools/extract.sh --pins` lists the pins (plus the rawspeed `rs`
line, which pins rawspeed, not darktable), and `--pincheck` fails on any
`rev` other than `NEW_PIN` and on any `pending=` line. The next re-pin sets
a new `NEW_PIN` and repeats the wave rule above.

## UP3-3: flip re-transcribed (scaled mirror)

Darktable's flip rewrite (`932be3daa:src/iop/flip.c`) dropped the corner
helpers, the `backtransform` and `dt_imageio_flip_buffers` copy, and sizes
edges through one scaled mirror axis (`_size`/`_mirror_axis`) with a gather
that replicates edge pixels. The oracle follows: `flip_corners.inc`,
`flip_backtransform.inc` and `flip_buffers.inc` are gone,
`flip_helpers.inc` (`_size`/`_mirror_axis`/`_axis`/`_mirror`/`_gather`)
joins, the distort/roi-in/process ranges moved, and `flip_distort_mask.inc`
is carried for reference (no chain slot). `flip_tu.c` pins
`piece.iscale = 1.0f` (a zeroed piece would take `_mirror`'s v1-migration
arm), gains `processed_roi_out.scale`, `dev->full.pipe` and the
`dt_dev_distort_get_iop_pipe` stub, extends `oracle_flip_distort` with
`processed_scale`, and adds `oracle_flip_process`, which feeds `process`
explicit `rin`/`rout` regions (the chain derives `rout` from `rin` and
cannot express the narrower input a downscaled mirror returns).
`chain.c` keeps the full-frame `buf_in`/`buf_out` at process time and rides
the actual regions on `processed_roi_*`, like upstream's
`dt_dev_pixelpipe_get_dimensions` / `_dev_pixelpipe_process_rec`.

## License

Verbatim fragments stay under their upstream licenses (darktable
GPL-3.0-or-later; rawspeed `shiftDcrawFilter` LGPL-2.1-or-later),
distributed as part of this GPL-3.0-or-later whole; see `NOTICE` and
`docs/LICENSE-AUDIT.md`. Glue, stubs, and Rust are Lightamer
GPL-3.0-or-later.

## B5-2 additions (colorout, gamma, the CPU RGB <-> Lab transform)

- `csrc/colorout_tu.c` compiles the verbatim colorout fragments and carries
  a documented glue commit: it pins the **normal export arm** (requested
  type/filename/intent in; the same profile lookup, `_matrix_path`, lcms2
  fallback, sRGB substitution and unbounded fits as `_build_transforms`).
  Soft proofing, the gamut check, display windows and HDR PQ/HLG stay out:
  the glue sets `mode = DT_PROFILE_NORMAL`, `clip = FALSE`,
  `hdr_transfer = DT_HDR_NONE` and passes a NULL mark sink to `_to_output`.
- `csrc/gamma_tu.c` compiles `gamma_types/desc/copy` and a glue `process`
  that runs upstream's 4-channel/equal-shape gate then `_copy_output`; the
  mask/channel display arms are not extracted (B14).
- `csrc/chain.c` now tracks `cur_cst` per stage through each row's
  `input_cst`/`output_cst` callbacks (verbatim for colorin/colorout/gamma,
  RAW for the raw modules, RAW-in/RGB-out for demosaic) and calls the
  verbatim `dt_ioppr_transform_image_colorspace` on the stage input when
  they disagree. The work profile is the one colorin's commit publishes.
- `csrc/iop_profile_tu.c` additionally compiles the CPU transform path
  (`iopprofile_hdr/lcms2rgb/lcms2/matrix/matrixdispatch/transform.inc`)
  plus `iop_instance_id`/`iop_colorspace_name`. The perf timers and
  `dt_cacheline_chunks` are shim stand-ins (their only reader is a silent
  perf log); `dt_hdr_hlg_luminance`/`dt_hdr_hlg_scene_scale` are stubs
  reachable only from a gamut check, which never runs.
- The profile registry now also registers `DT_COLORSPACE_REC709` (20),
  `DT_COLORSPACE_PROPHOTO_RGB` (21) and `DT_COLORSPACE_DISPLAY_P3` (26), so
  colorin work-profile and colorout output tests can name them.

## B6-1 additions (interpolation, finalscale, dither)

- `csrc/finalscale_tu.c` compiles the verbatim interpolation fragments
  (border/clip/maketaps/table/kernels/mirror/pixel4c/new/plan/resample)
  plus `clip_zoom` and the finalscale fragments (types/gui/factor/roi/
  process/commit/pipe). `dt_interpolator[]` is indexed directly by the
  resample entries (`dt_interpolation_new` cannot select LANCZOS2/3:
  USERPREF/USERPREF_WARP alias their enum values 2/3 upstream); the
  pixel4c stride passes in floats (`overlay.c:699`), not bytes as the
  header claims. The tiling callback replays `finalscale.c:159-174`
  field by field from the verbatim `_tiling_factor`.
- `csrc/dither_tu.c` compiles the verbatim tea + dither fragments
  (types/quant/poster-levels/parameters/FS/random/posterize/process/
  commit/pipe) and a direct `oracle_dither_run` entry (commit + process
  at explicit levels, pipe type, scale, and FAST bit).
- `csrc/chain.c` gains the `dither` row and `oracle_run_display`
  (levels + FAST bit per run; the old `run_impl` delegates with zeros).
  Every run now also points `darktable.develop` at its own dev (NULL at
  rest), so finalscale's gui-fullpipe gate reads a zeroed switch.
- New stub surface: `dt_get_times`/`dt_show_times_f` (silent perf),
  `dt_round_size` (verbatim, defined once in the highlights TU),
  `M_PI_F`, `G_BEGIN/END_DECLS`, `pipe->tiling`, `pipe->levels`,
  `dev->late_scaling`, `darktable.develop`, and the per-call
  interpolator preference behind `dt_conf_get_string_const`. The old
  aborting `dt_iop_clip_and_zoom_roi` stub retired (verbatim now).

## B6-2 additions (overexposed, the CPU RGB <-> RGB transform)

- `csrc/overexposed_tu.c` compiles the verbatim overexposed fragments
  (colors/desc/process/tiling/commit) plus the RGB conversion pieces
  (matrix/lcms2 legs, the same-content rule, the RGB transform, the
  device-to-output indicator conversion, the pipe-position lookup, the
  output setter, the scope-dev enums, `dt_color_encoding_same_content`,
  `dt_alloc1_align_type`) and a direct `oracle_overexposed_run` entry
  (settings + scope/output profiles + pipe type in, pixels out). The
  scope (histogram) lookup is TU-local glue pinned per call (normal
  display mode only: no proof state); the window-device end pins to
  sRGB like the product, so the indicator conversion matches on both
  sides. Per-call dev/module/scope state is thread-local (parallel
  gate tests); the process-static registry init stays shared.
- `iopprofile_inline.inc` widens 327-405 → 327-424
  (`dt_ioppr_rgb_to_xyz`/`dt_ioppr_rgb_luminance` for the luminance
  modes); `extract.sh` gains the `overexposed` module (14 lines),
  manifest 221 → 235.
- New stub surface: `pipe->output_profile_info`, `pipe->output`,
  `pipe->output_encoding`, `dev->overexposed`, `dev->iop_order_list`
  (NULL), `module->iop_order`, `dt_ioppr_get_iop_order` (colorin/out
  below `INT_MAX`), `dt_mm_enable/restore_flush_zero` (no-op, the
  no-SSE2 leg), `dt_iop_alpha_copy` (aborts; `mask_display` stays 0),
  `dt_iop_copy_image_roi` (aborts; the gate always takes TRUE),
  `DT_DEVICE_NONE`, `IOP_GROUP_BASIC`, `IOP_FLAGS_NO_HISTORY_STACK`.

## B7-1 additions (gaussian IIR, bilinear direct entries)

- `csrc/gaussian_tu.c` compiles the verbatim gaussian fragments
  (types/params/init/blur/blur4c/free/clampf) plus the shared
  `alloc_align_float.inc` wrapper (the raw allocator links from the
  highlights TU); `extract.sh` gains the `gaussian` module (7 lines),
  manifest 235 → 242.
- `csrc/gaussian_glue.c` carries the four direct entries:
  `oracle_gaussian_params` (the eight IIR coefficients),
  `oracle_gaussian_blur` / `oracle_gaussian_blur_4c` (init + blur +
  free, init failure as `rc` 1), and `oracle_interpolate_bilinear`
  over the existing `highlights_bilinear.inc` (no new fragment: the
  `static inline` body compiles once per TU by design, and the
  bilinear gate consumes that file directly).
- The coefficient entry needs the `static` `_compute_gauss_params`, so
  the glue TU includes `gaussian_params.inc` for its own internal copy
  (no clash with the verbatim TU).
- No new stub surface.

## B7-2 additions (cacorrect)

- `csrc/cacorrect_tu.c` compiles the verbatim cacorrect fragments
  (types/lineq/process/roi/defaults/commit/pipe/median9/scaled-copy/
  bayer-pred) plus reused shared fragments (`pipe_type_enum`,
  `highlights_fast_pred`, `temperature_preview_pred`, `highlights_simd`,
  `demosaic_alloc`, `gaussian_types`, `gaussian_clampf`, `demosaic_math`,
  `processed_max`); the roi copy and the gaussian bodies link from the
  highlights and gaussian TUs. `extract.sh` gains the `cacorrect`
  module (10 lines), manifest 242 → 252.
- `csrc/cacorrect_glue.c` carries the scalar params fill plus the
  params-size helper; the direct entries live in the TU (dither
  precedent): `oracle_cacorrect_run` (verbatim commit + process over
  one tight mono plane at explicit params, pipe type, FAST bit,
  processed maxima, and CFA; a disabled piece copies through like the
  scheduler skipping it) and `oracle_cacorrect_roi_out` /
  `oracle_cacorrect_roi_in` (the latter takes `buf_in` explicitly,
  which `oracle_roi_map` leaves zeroed). `chain.c` gains the
  `cacorrect` row (verbatim roi pair and `reload_defaults`,
  descriptor-identity `output_dsc`); `src/lib.rs` gains `CaParams`,
  `run_cacorrect`, `run_rawprepare_cacorrect`, and the roi pair.
- New stub surface: `dt_image_is_bayerRGB` (verbatim in the cacorrect
  TU, new fragment) and `dt_image_is_monochrome` (verbatim in the
  demosaic TU, existing fragment) declared in `stubs/dt_shim.h`;
  both are verbatim logic, not behavior stubs.

## B7-3 additions (cacorrectrgb)

- `csrc/cacorrectrgb_tu.c` compiles the verbatim cacorrectrgb fragments
  (types/fcn/process/tiling/defaults) plus reused shared fragments
  (`highlights_simd`, `demosaic_alloc`, `gaussian_types`,
  `highlights_bilinear`); the gaussian bodies and the raw allocator link
  from the gaussian and highlights TUs, and the input-format gate links
  from stubs.c (exact for 4-channel runs). `extract.sh` gains the
  `cacorrectrgb` module (5 lines), manifest 252 → 257.
- `csrc/cacorrectrgb_glue.c` carries the scalar params fill plus the
  params-size helper; the direct entries live in the TU (dither
  precedent): `oracle_cacorrectrgb_run` (verbatim commit + process over
  one tight RGBA plane at explicit params, iscale, and roi scale) and
  `oracle_cacorrectrgb_tiling` (the five tiling floats).
  `chain.c` gains the `cacorrectrgb` row (RGB colorspace hooks, identity
  rois, descriptor-identity `output_dsc`); `src/lib.rs` gains
  `CaRgbParams`, `run_cacorrectrgb`, the seven-module chain entry
  `run_rawprepare_temperature_highlights_cacorrect_hotpixels_demosaic_cacorrectrgb`,
  and `cacorrectrgb_tiling`.
- Glue, not verbatim: `commit_params` (`memcpy` of `params_size`, which is
  always the introspected struct size — `imageop.c:237-241` — so the glue
  copies `sizeof` bytes; no TU carries `params_size`), `init_pipe` /
  `cleanup_pipe` (upstream defines neither; the glue allocates
  `piece->data`), the roi pair (upstream implements neither; identity
  defaults), and the colorspace callback (RGB, like
  `default_colorspace`).
- New stub surface: none (the gate and every macro it needs already
  exist).

## B8-2 additions (exposure, the raw histogram)

- `csrc/exposure_tu.c` compiles the verbatim exposure fragments
  (types/defaults/histprep/ev/setup/process/bias/commit/pipe) plus the
  verbatim histogram fragments (`_bin_raw`, the RGB/Lab/LCh workers for
  the switch, `_hist_worker`, `_histogram_max`, `dt_histogram_helper`)
  and the small type fragments (linear record, histogram
  collection/stats structs, histogram ROI, EXIF sentinel, sqrt2
  constant); reused shared fragments are `highlights_simd`,
  `pipe_type_enum`, `temperature_preview_pred`, and `image_predicates`
  (linked from the predicates TU). `extract.sh` gains the `exposure`
  module (15 lines), manifest 257 → 272.
- The direct entries live in the TU (dither precedent):
  `oracle_exposure_run` (verbatim init/commit/process over one RGBA
  tile at explicit params, image facts, buffer descriptor, and sensor
  levels, reporting black/scale/correction/linear/pmax plus the
  optional 65536-bin histogram) and `oracle_exposure_defaults`
  (verbatim `reload_defaults` with sentinel percentile/target proving
  them untouched). `src/lib.rs` gains `ExposureParams`,
  `ExposureFacts`, `ExposureOut`, `ExposureDefaults`, `run_exposure`,
  and `exposure_defaults`.
- Glue, not verbatim: the TU-local `_show_computed` and GUI-data shape
  (unreached: `gui_data` is NULL), the two unreached histogram-worker
  declarations, and the entry storage (automatic, race-free under
  parallel tests — unlike the older `static` entries).
- New stub surface: the mipmap pair, the two workflow/instance answers
  (all thread-local, set per call), the `iop`/`linear`/EXIF image
  fields, `DT_MIPMAP_BLOCKING`, and the two GUI `abort()` stubs (see
  the table above).

## B8-3 additions (lens, the Lensfun path)

- `csrc/lens_tu.cpp` compiles the verbatim lens.cc fragments (types/helpers,
  modifier/autoscale, the 8px grid family, the CPU process, distort x2, mask,
  modroi, commit, the manual-vignette triple, commit/tiling/modroi for the
  vignette leg, process/tiling/distort/mask/modroi dispatch, method+commit,
  the pipe pair, sanitize, and the non-GUI defaults) plus `hypotf_refined`
  and `dt_strlcpy_to_fixed`; reused shared fragments are `highlights_simd`,
  `alloc_align_float`, `highlights_hash/thread`, `mixf`, `pipe_type_enum`,
  `pipe_predicates`, `temperature_preview_pred`, and the interpolation
  types/border/mirror/kernels plus the new `interpolation_compute_sample`
  (compiled in the lens TU so the finalscale TU stays untouched).
  `extract.sh` gains the `lens` module (24 lines) and one interpolation
  line, manifest 272 -> 297.
- The direct entries live in the TU (dither precedent): `oracle_lens_db_load`
  /`unload` (explicit-dir database handles), `oracle_lens_db_stats` /
  `oracle_lens_default_db_stats` (counts + known queries; the latter is the
  isolation child's bare `Load()`), `oracle_lens_sanitize`,
  `oracle_lens_defaults`, `oracle_lens_commit` (params + defaults + the
  modifier/autoscale probes), `oracle_lens_run` (pixels + probes),
  `oracle_lens_roi_in`, `oracle_lens_tiling`, `oracle_lens_distort` (both
  directions), and `oracle_lens_distort_mask`. `src/lib.rs` gains `NailDb`
  (RAII, `Send` but not `Sync`), the `Lens*` param/result types, the
  `LENS_*`/`LF_MODIFY_*` constants, and the matching safe wrappers.
- Glue, not verbatim: the seven unreachable md stubs, the TU-local tiling
  struct, the `extern "C"` `dt_interpolation_new` declaration, the
  `LF_VERSION` pre-0.3.95 lock, the defaults' closing brace (mid-function
  cut: the fragment ends at lens.cc:3934, the GUI tail stays out), the
  autoscale/modifier probes (behind the upstream bypass guard on mismatch),
  and the entry storage (automatic shells; committed data, grids, and row
  buffers on the heap like upstream).
- New stub surface: the eight EXIF image fields, `global_data`, the real
  `plugin_threadsafe` lock, `GtkBox`, the display-mask typedef, and the
  `dt_get_debug_wtime` zero stub (see the table above). The older entries'
  function-`static` shells are now `_Thread_local` (cacorrect,
  cacorrectrgb, dither, finalscale, overexposed; qualifier-only diff).
- Link note: the seat's `rustc-link-lib` lines do not propagate to this
  crate's targets (only `-L` arrives), so `build.rs` re-emits the static
  lensfun + glib lines itself, deriving the lib dir from the include dir
  the seat reports.

## Uninitialized memory reads as zero

Rule (B8-3b): inside this oracle, uninitialized memory reads as zero.
Stack via `-ftrivial-auto-var-init=zero` on all three `cc::Build`s in
`build.rs`; heap via the zeroing `dt_alloc_aligned` stub in `stubs.c`
(`dt_round_size` moved with it; the verbatim `highlights_aligned.inc`
retired, manifest 297 → 296).

Why: a reference must be deterministic, and an upstream path that reads
uninitialized memory has no "upstream answer" to match — zero is the only
value consistent with both fresh-process behavior and the product's
zero-initialized ports. Paths that write before reading are unaffected
(their initial contents never surface).

Two known upstream read points, both hit by `filters == 0` RCD runs:

- `demosaic_ppg.inc:65-66,111-112`: the `color` array is never fully
  written when every pixel takes the `c == 0` leg (`color[2]` stays
  uninitialized) yet all four lanes store back; the second pass spreads
  it to neighbors. (Bayer images overwrite it, so only `filters == 0`
  shows it.)
- `demosaic_rcd.inc:193,250,282` (writes) vs `:259-268,301-314`
  (reads): steps 3/4.2/4.3 write `rgb[1]`/`rgb[2]` on even columns only,
  then read diagonal/orthogonal neighbors on odd columns. Upstream's own
  TODO at `:125` marks the same gap.

Test-only: the product crates never see this rule; their ports
zero-initialize by construction.

## B8-3b additions (uninitialized memory reads as zero)

- All three `cc::Build`s in `build.rs` gain
  `-ftrivial-auto-var-init=zero` (Apple clang accepts it for C and C++
  alike); the stale "link lines propagate from the seat" comment now
  matches the re-emit below it.
- `dt_alloc_aligned`/`dt_round_size` move from the verbatim
  `highlights_aligned.inc` to zeroing stubs in `stubs.c` (same
  alignment/rounding/NULL-on-failure shape, contents zeroed);
  `extract.sh` drops the manifest line, manifest 297 → 296.
- New test `tests/alloc_oracle.rs` pins the stub shape (zeroed,
  cacheline-aligned, upstream rounding); `lens_oracle.rs`
  `spawn_self_stats` passes `--include-ignored` so the ignored
  `user_snapshot_differs` child no longer filters itself out.

## B8-4b additions (roi tiling)

- `csrc/tiling_tu.c` compiles the verbatim `src/develop/tiling.c` fragments
  (RESERVE, alignment/MAX_TILES helpers, `_nm_fitness` + Hutt simplex,
  `_nm_fit`/`_fit`, ptp/roi tiling, the `default_process_tiling` dispatch,
  and `default_tiling_callback`) plus `dt_iop_buffer_dsc_to_bpp` from
  `src/develop/format.c`; `extract.sh` gains the `tiling` module (11 lines),
  manifest 296 -> 307. `_print_roi` is debug-only and replaced by a
  same-signature recorder that captures the four rois per tile.
- The tiling TU owns `oracle_tiling_execute` (wires a caller-built module and
  piece into the verbatim dispatcher; records `oracle_tile[]`, the last
  `_simplex: N` iteration count, the fallback marker, and
  `processed_maximum`) and `oracle_tiling_default_callback`. The fake entry
  (`oracle_tiling_fake_run`) drives identity/quadratic/noisy
  `modify_roi_in` with position-written pixels.
- `csrc/lens_tu.cpp` appends `oracle_lens_tiling_run`: init/commit the lens
  module, point process/modify_roi_in/tiling_callback at the verbatim lens
  functions, use glue `flags`/`output_format`/colorspace callbacks, then run
  the verbatim tiling dispatcher over the full frame.
- Shim additions are append-only: `dt_iop_module_t` gains the five tiling
  function pointers, the piece gains `iwidth/iheight`, `dt_darktable_t` gains
  a minimal `dt_sys_resources_t { level }`, `IOP_FLAGS_TILING_FULL_ROI` is
  added (the legacy `IOP_FLAGS_ALLOW_TILING` value is untouched), and the
  tiling TU defines thread-local `dt_get_available_pipe_mem`/
  `dt_get_singlebuffer_mem`. `oracle_abi.h` gains an `extern "C"` guard and
  the shared `oracle_tile`/entry declarations.
- The two hygiene fixes from B8-3b's review: `dt_alloc_aligned` checks the
  `posix_memalign` result before `memset` (a zero-byte request cannot crash),
  and `tests/alloc_oracle.rs` pins the zero-byte request. `Scripts/rust-test.sh`
  now prints its summary line on a failing run and exits with the test status.

## B9-1 additions (flip, crop, the dimensions row)

- `extract.sh` gains three modules: `flip` (11 lines: params, corner
  helpers, backtransform, the distort pair, roi pair, process, commit,
  pipe, `dt_imageio_flip_buffers`, the orientation enum + reader),
  `cropgeom` (10 lines: types, `_reduce_aligners`, the offset helper, the
  distort pair, roi pair, process, commit, pipe, `dt_image_get_sensor_ratio`;
  the pixel copy reuses `highlights_copy.inc` through the existing shim
  declaration), and `dims` (2 lines: `dt_dev_pixelpipe_get_dimensions` +
  `_skip_piece_on_tags`); manifest 307 -> 330. The introspection lines
  stay out (they expand to global `dt_module_*` symbols no oracle run
  needs), as do `legacy_params`, presets, OpenCL, and the GUIs.
- `csrc/flip_tu.c` / `csrc/cropgeom_tu.c` (the `crop_tu.cpp` name already
  holds the rawspeed CFA helper) compile the fragments with `flip_*` /
  `cropgeom_*` renames, plus `reload_defaults` glue (flip: NULL + enabled;
  crop: full box + -1/-1 + disabled), RGB colorspace glue, params fill,
  and direct roi/distort probes that commit inside. The crop offset helper
  compiles outside the rename block (it calls back through the module's
  `modify_roi_out` member), and the probes wire that member. `chain.c`
  gains the two MODULES rows (RGB/RGB, carried width).
- `csrc/dims_tu.c` runs the verbatim row walk over flip/crop/`finalscale`
  stages (`finalscale` wires identity sizing: it has no `modify_roi_out`
  upstream): the probe commits each stage, pins `enabled`/`iop_order` so
  nothing skips, inits the pipe mutex, builds the two GLists, and reads
  the `buf_in`/`buf_out` anchors back.
- Shim additions are append-only, except the `dt_pthread_mutex_t` typedef
  moving up (byte-identical; the pipe embeds `busy_mutex` and must see it
  first): `dt_image_t` gains `orientation` (plain `int`), the pipe gains
  `busy_mutex`/`iop`/`nodes`, the piece gains `buf_out`, the module gains
  `modify_roi_out`, `CLAMPF` joins the clamp macros, and `stubs.c` gains
  the skipped/focus/modified trio (FALSE/
  FALSE/FALSE — the focus value equals upstream's on a detached GUI, the
  modified value is dead behind the muted debug gate). `oracle_abi.h`
  gains `oracle_dims_row` and the probe declarations. The crop TU reuses
  `pipe_predicates.inc` + `pipe_canvas_pred.inc` + `highlights_simd.inc`
  (no new lines).

## B10-1 additions (ashift, manual path)

- `csrc/ashift_tu.c` compiles the verbatim ashift fragments (constants/enums/params,
  commit data, `_mat3mulv_fma`, `_homography`, `_isneutral`, the distort pair, the roi pair,
  the CPU `process` without its GUI preview block, `commit_params`, the default-value half
  of `reload_defaults`, and the pipe pair) plus the `mat3mulv`/`mat3mul`/`deg2radf` helpers.
  `extract.sh` gains the `ashift` module (11 lines), manifest 330 → 341.
- Probe entries live in the TU (the highlights segmentize-probe precedent):
  `oracle_ashift_homography`, `oracle_ashift_commit`, `oracle_ashift_defaults`,
  `oracle_ashift_roi`, `oracle_ashift_distort`, `oracle_ashift_process`; the chain row is
  `"ashift"` (full-frame `run_ashift` / `run_ashift_crop` entries).
- `chain.c` now writes `piece.buf_in` before `modify_roi_out` and `piece.buf_out` after it
  (upstream's dimensions row, `pixelpipe_hb.c:4072/4094`), and mirrors both into the process
  phase. No earlier module reads `buf_in` in `modify_roi_out`, so their behavior is unchanged.
- New shim surface: `dt_iop_module_t.name` (`self->name()` in ashift's insane-data log) plus
  `oracle_module_name`, `dt_conf_get_int` (autocrop preference, GUI-only).
  `mat3inv` and the interpolation entry points are declared `extern` in the TU and link the
  existing colorspaces/finalscale definitions; `feqf`, `dt_isnan`, `DT_ALIGNED_*`, the
  orientation enum, and pipe predicates reuse carried fragments.

## B11-0 additions (curves, direct probes only)

- `csrc/curves_tu.c` compiles the verbatim curve fragments (`curve_tools`
  set/val/sample, `draw.h` new/destroy/add/set-point/calc-values, `dt_rgb_norm`
  plus its two luminance helpers and the middle-grey uncompensation) plus
  reused carried fragments (`highlights_simd`, `copy_pixel`, `mixf`,
  `colorspaces_apply`, `iopprofile_inline`); `extract.sh` gains the `curves`
  module (17 lines), manifest 341 → 358.
- Probe entries live in the TU: `oracle_curve_table` (verbatim new + add +
  `CurveDataSample` + smaple + destroy, `CT_*` code out, table only on
  success), `oracle_curve_eval` (bare set + val, failed set reads 0.0),
  `oracle_rgb_norm` (NULL or stack-built profile; linear channels ride a
  `-1.0f`-marked LUT, upstream's `_clear_lut_curves` marker), and
  `oracle_uncompensate` (stack-built output profile). No chain row, no glue
  file, no `run_*` entry: sampling and norms are pure functions, so the
  direct probes are the whole module surface.
- No new stub surface.

## B11-1 additions (rgbcurve, direct probes only)

- `csrc/rgbcurve_tu.c` compiles the verbatim rgbcurve fragments (params /
  data / nodes / init / lut / commit / process) plus the forward middle-grey
  compensation, with reused carried fragments (`highlights_simd`,
  `pipe_type_enum`, `temperature_preview_pred`, `iopprofile_pipeget`,
  `copy_pixel`, `mixf`, `colorspaces_apply`, `iopprofile_inline`,
  `estimate_exp`, the `curve_tools` / `draw.h` set, the luminance pair,
  `rgb_norms`, both middle-grey legs); `extract.sh` gains the `rgbcurve`
  module (8 lines), manifest 358 → 366. Upstream callback names collide
  across modules, so `process` / `commit_params` / `init` ride
  `rgbcurve_*`-renaming macros; the `.inc` bytes stay untouched.
- Probe entries live in the TU: `oracle_rgbcurve_defaults` (verbatim `init`
  over a stack module, shipped defaults out), `oracle_rgbcurve_commit`
  (verbatim commit + LUT generation over a fresh piece, three float tables
  plus three fit triples out), `oracle_rgbcurve_process` (verbatim process
  over caller-supplied tables and fits, pixels in/out), `oracle_estimate_exp`
  (verbatim fit, four pairs in, triple out), and `oracle_compensate`
  (verbatim forward compensation against the input leg). No chain row, no
  glue file, no `run_*` entry.
- Shared glue (additive): `request_histogram` on the piece and module
  structs, `histogram_middle_grey` on the module struct, `DT_REQUEST_ON` /
  `DT_REQUEST_EXPANDED` bits, and a no-op `dt_iop_default_init` (the probe
  pre-points `default_params`); the pipe predicates come from their verbatim
  fragments, not stubs.

## B111F: one definition per external (the `curves_decls.h` rule)

- Extern-linkage functions live in exactly one TU. The `curve_tools.c`
  externals (11 symbols: `d3_np_fs`, the set/val pairs, `interpolate_*`,
  `CurveDataSample`, `spline_val[]`/`spline_set[]`) are defined once in
  `csrc/curves_tu.c`; `csrc/curves_decls.h` carries their hand-written
  prototypes, and `curves_tu.c` includes it AFTER the verbatim bodies so
  a wrong prototype fails at the definition site. Later TUs needing the
  evaluator (`rgbcurve_tu.c`, next `tonecurve`) include
  `curve_tools_header.inc` (types) + `curves_decls.h` (declarations) and
  never the body fragments. `static inline` families (`draw.h`,
  `rgb_norms.h`, the TRC legs) compile per TU by design and may be
  included wherever needed (the B7-1 `interpolate_bilinear` precedent).
- New TUs land with `cargo xtask check-oracle-symbols` green (B111F gate).
- Same rule, second family (found by the gate itself): `iopprofile_pipeget.inc`
  (3 verbatim getters) is defined once in `csrc/overexposed_tu.c`;
  `csrc/rgbcurve_tu.c` dropped the include and declares via `stubs/dt_shim.h`
  (the B7-2 `dt_iop_image_copy` precedent).

## B11-2 additions (rgblevels, direct probes only)

- `csrc/rgblevels_tu.c` compiles the verbatim rgblevels fragments (params /
  data / compute / commit / init / process), with reused carried fragments
  (`highlights_simd`, `pipe_type_enum`, `temperature_preview_pred`,
  `copy_pixel`, `mixf`, `colorspaces_apply`, `iopprofile_inline`, the
  luminance pair, `rgb_norms`); `extract.sh` gains the `rgblevels` module
  (6 lines), manifest 366 -> 372. Upstream callback names collide across
  modules, so `process` / `commit_params` / `init` ride `rgblevels_*`-renaming
  macros; the `.inc` bytes stay untouched. `RGBLEVELS_MIN/MID/MAX` sit above
  the extracted params range and ride TU-local defines (upstream values).
- Probe entries live in the TU: `oracle_rgblevels_defaults` (verbatim `init`
  over a stack module), `oracle_rgblevels_commit` (verbatim commit over a
  malloc'd data struct like `init_pipe`, three float tables plus three
  `inv_gamma` out), `oracle_rgblevels_process` (verbatim commit then verbatim
  process over one tight RGBA plane, single optional work-profile leg for
  the linked-arm `dt_rgb_norm`). No chain row, no glue file, no `run_*` entry.
- Unreached with NULL `gui_data` (every probe passes NULL): the minimal
  `dt_iop_rgblevels_gui_data_t` shape (`params` / `call_auto_levels` /
  `channel`, the only fields the verbatim `process` names), TU-local
  `_get_selected_area` / `_auto_levels` abort stubs (same signatures as
  upstream, called only inside the `if(g && ...)` preview block), and
  `DT_IN_GUI_UPDATE() 0`. `src/lib.rs` gains `RGBLEVELS_CHANNELS` /
  `RGBLEVELS_TRIPLE`, `RgbLevels`, and the three `probe_rgblevels_*`
  wrappers (independent arm leaves alpha unwritten upstream: the caller
  pre-fills `output` for in-place equivalence).

## B11-3 additions (tonecurve, direct probes only)

- `csrc/tonecurve_tu.c` compiles the verbatim tonecurve fragments (params /
  data / legacy / process / nodes / commit / init-pipe / init) plus the two
  prophoto Lab wrappers (`tonecurve_prophoto.inc`), with reused carried
  fragments (`highlights_simd`, `pipe_type_enum`, `temperature_preview_pred`,
  `copy_pixel`, `curve_tools_header` + `curves_decls.h` (declarations only,
  B111F rule), the `draw_curve_*` quartet, `mixf`, `colorspaces_apply`,
  `colorspaces_prophoto`, `iopprofile_inline`, the luminance pair,
  `rgb_norms`, `estimate_exp`); `extract.sh` gains the `tonecurve` module
  (9 lines), manifest 372 -> 381. Upstream callback names collide across
  modules, so `process` / `commit_params` / `init` / `init_pipe` ride
  `tonecurve_*`-renaming macros (the `init_pipe` rename is load-bearing:
  `chain.c` declares a raw `init_pipe` for rawprepare); the `.inc` bytes stay
  untouched. `legacy_params` rides along singly with no rename (no other TU
  defines that symbol) and no probe. `DT_IOP_TONECURVE_MAXNODES` is
  `MAX_ANCHORS` (TU-local define, the rgbcurve precedent).
- Probe entries live in the TU: `oracle_tonecurve_defaults` (verbatim `init`
  over a stack module), `oracle_tonecurve_commit` (verbatim `init` +
  `init_pipe` + `commit_params` over a malloc'd data struct like the pipe,
  three float tables plus 3 + 12 fits out; `init_pipe` must run verbatim
  first because `dt_draw_curve_destroy(NULL)` dereferences NULL), and
  `oracle_tonecurve_process` (verbatim commit then verbatim process over one
  tight Lab plane, single optional prophoto-profile leg for the RGB-arm
  `dt_rgb_norm`). No chain row, no glue file, no `run_*` entry. The verbatim
  `process` resolves its RGB-arm profile through
  `dt_ioppr_add_profile_info_to_list(self->dev, PROPHOTO_RGB, ...)`; the TU
  redirects that call to a TU-local injector returning the caller's stack
  profile (the rgbcurve `pipe.work_profile_info` injection precedent), so the
  pixel math stays verbatim while upstream-leg equality is pinned by the
  22 MP end-to-end gate instead. `src/lib.rs` gains `TONECURVE_CHANNELS` /
  `TONECURVE_MAX_NODES`, `ToneNodes`, and the three `probe_tonecurve_*`
  wrappers.

## B14-0 additions (blend, direct probes only)

- `csrc/blend_tu.c` compiles the verbatim uniform-normal row functions
  (`blend_rgb_normal_unbounded.inc`, `blend_lab_normal_unbounded.inc`) plus
  the Lab scale pair (`blend_lab_scale.inc`); `extract.sh` gains the `blend`
  module (3 lines), manifest 381 -> 384. The two files spell `_BLEND_FUNC`
  differently (five parameters for RGB, seven for Lab), so the TU defines
  each flavor as glue with `#undef` between and macro-renames the row
  functions to `oracle_blend_{rgb,lab}_normal`; the `.inc` bytes stay
  untouched. Channel counts ride TU-local defines (upstream values);
  `for_each_channel` rides a TU-local plain loop (the non-OpenMP leg).
- Probe entries live in the TU (`oracle_blend_{rgb,lab}_normal`): non-static
  doors calling the renamed verbatim rows (`blend_{rgb,lab}_normal_row`),
  with no wrapper math of their own. `src/lib.rs` gains the two
  `probe_blend_*_normal` callers (four faces: input, module output, output
  starting as a copy of the module output, per-pixel mask; the Lab leg
  passes zeroed `min`/`max`, which the unbounded row never reads). No chain
  row, no glue file, no `run_*` entry.

## B14-0b additions (blend params struct, layout pins only)

- `csrc/blend_params_tu.c` compiles the verbatim `dt_develop_blend_params_t`
  (v15) plus the types its fields name (blendif channel enum for
  `DEVELOP_BLENDIF_SIZE`, `dt_mask_id_t`, `dt_dev_operation_t`; `gboolean`
  rides the shim's `typedef int gboolean`); `extract.sh` gains the
  `blend-params` module (5 lines), manifest 384 -> 389. The TU pins
  `sizeof == 420` and all 23 field `offsetof`s at compile time and exposes
  `oracle_blend_params_size` / `oracle_blend_params_layout` (24 slots:
  size + offsets in struct order); `src/lib.rs` gains the two
  `blend_params_*` callers. No chain row, no glue file, no `run_*` entry.
## B14-1a additions (drawn masks: circle / gradient)

- `csrc/mask_tu.c` compiles the verbatim `_circle_get_mask_roi`
  (`masks/circle.c:1151-1374`), `dt_gradient_lookup` and `_gradient_get_mask_roi`
  (`masks/gradient.c:1069-1078`, `:1238-1386`), and the helpers they call
  (`dt_masks_roundup`, `CLIP`, `sqf`, `dt_fast_hypotf`, `deg2radf`,
  `dt_isnormal`) plus the two rawprepare crop transforms. `extract.sh` gains
  the `mask` module (16 lines), manifest 389 -> 405.
- `csrc/mask_shim.h` carries only the fake pipe/module/roi/form/glib-list type
  surface and the empty OpenMP macros; the point structs, the gradient state
  enum, the refinement and the group point come from verbatim `.inc`
  fragments, and the TU `_Static_assert`s their layout (group point 240 bytes,
  `group_opacity` at 172, circle 16, gradient 28, refinement 28) so the XMP
  fixture writer's bytes are pinned at compile time.
- The two `dt_dev_distort_*` helpers model the loader crop. The modeled chain
  has exactly one transform module: rawprepare with the loader's `left/top`,
  whose verbatim `distort_transform` / `distort_backtransform` fragments
  (`mask_rawprepare_transform.inc`, `mask_rawprepare_backtransform.inc`,
  `src/iop/rawprepare.c:208-231` / `:233-256`) the stubs call with the
  pipeline's scaling (`buf_in.scale = iscale = 1`). The wrappers zero the
  buffer first, which is the flexi group's first-member extent fold outside
  the drawn rectangle.
- B14-1a carried the opposite premise ("no geometry module on the chain, so
  the transforms are identity"). The 22 MP gate refuted it: that DNG's
  uncropped sensor is 5920x3950 with a 140/96 loader crop, and the baseline
  circle lands at (2820, 1879), not (2880, 1920). `MaskRegion` therefore
  carries `crop_x`/`crop_y` and the probes feed them through the fragments.
- Probe entries `oracle_mask_circle_roi` / `oracle_mask_gradient_roi` take the
  shape, the pipe image size and the region `(x, y, w, h, scale)`; `src/lib.rs`
  gains `probe_mask_circle_roi` / `probe_mask_gradient_roi` (length-checked,
  returning the drawn extent). No chain row, no glue file, no `run_*` entry.
## B14-1b additions (ellipse)

- `csrc/mask_tu.c` compiles the verbatim `_fill_mask`
  (`masks/ellipse.c:1472-1537`) and `_ellipse_get_mask_roi` (`:1790-1998`), the
  ellipse point struct and its flags enum (`masks.h:240-247`, `:200-204`).
  `extract.sh`'s `mask` entry gains four fragments (16 -> 20 lines, manifest
  405 -> 409; the `--pins` total-guard moves with it).
- The TU `_Static_assert`s `sizeof(dt_masks_point_ellipse_t) == 28` and
  `offsetof(..., flags) == 24`, so the XMP writer's 28-byte member row is
  pinned at compile time next to the circle (16) and gradient (28) rows.
- `run_ellipse` / `oracle_mask_ellipse_roi` follow `run_circle`: the buffer is
  zeroed, the extent pointer is passed, and the two `dt_dev_distort_*` stubs
  carry the loader crop through the verbatim rawprepare fragments.
- `src/lib.rs` gains `probe_mask_ellipse_roi(center, radius, rotation,
  border, proportional, region, buffer)` (length-checked, returns the drawn
  extent). `proportional` selects `DT_MASKS_ELLIPSE_PROPORTIONAL`.
- The Rust rasterizer keeps the ROI leg's rules: no axis swap, no 90-degree
  rotation shift, `M_PI` in the outline-count expression runs in double, and
  the feather ratio uses upstream `CLIP` (NaN -> 0) rather than glib `CLAMP`.

## B14-1b'-1 additions (path geometry, no self-intersection removal)

- `csrc/mask_path_tu.c` compiles the verbatim path geometry: `_path_get_pts_border`
  (`masks/path.c:1434-1937`) and its helpers (`:55-91`, `:114-134`, `:136-255`,
  `:258-272`, `:633-654`, `:656-714`, `:716-821`, `:823-896`, `:899-1123`,
  `:1126-1132`), the dynbuf/intbuf inline API and the path point struct
  (`masks.h:171-175`, `:266-274`, `:670`, `:551-557`, `:1496-1708`, `:559-565`,
  `:1738-1821`), `feqf` (`common/math.h:141-146`) and the two list helpers
  (`common/darktable.h:933-946`, `:938-942`). `extract.sh`'s `mask` entry gains
  17 fragments (20 -> 37 lines, manifest 409 -> 426).
- The self-intersection bitmap scan is still compiled verbatim here
  (`mask_path_self_intersection.inc`); only the Rust side stubs it for
  B14-1b'-2, so lane ② needs no oracle change.
- The TU `_Static_assert`s `sizeof(dt_masks_point_path_t) == 36` and
  `offsetof(..., state) == 32` (four float pairs + the 4-byte enum).
- `mask_shim.h` gains the path-only surface: `guint`, `g_list_next` (glib's
  unchecked field access), `g_list_length`, `g_strlcpy`, the other
  transform-direction constants, `DT_IS_ALIGNED` (identity: a codegen hint,
  no value change), `dt_alloc_align_int`, `dt_calloc_align_float`, and
  `dt_masks_form_t.source[3]`.
- `oracle_mask_path_pts` takes the flat nine-floats-per-node array and does a
  two-pass capacity negotiation in floats (twice the upstream point counts);
  `src/lib.rs::probe_mask_path_pts` does the allocation dance and returns the
  `points`/`border` arrays.
- One upstream surprise is pinned by the gate: `border_init[k*6+4]` negates a
  `size_t`, so the stored float is `2^64 - position`, not `-position`.

## B14-1b'-3 additions (path ROI rasterizer)

- `csrc/mask_path_tu.c` also compiles `_path_bounding_box_raw`
  (`masks/path.c:4881-4926`), `_path_crop_to_roi` (`:5271-5428`),
  `_path_falloff_roi` (`:5430-5463`) and `_path_get_mask_roi` (`:5465-5827`),
  all from upstream `path.c` at the pinned revision.
  `extract.sh`'s `mask` entry gains four fragments (37 -> 41 lines, manifest
  426 -> 430).
- The node list / `GList` / `dt_masks_form_t` / pipe / piece / module
  construction is now one static helper (`path_world_init` / `path_world_clear`)
  shared by `run_path` and `run_path_roi`, so the two probes cannot unpack the
  nodes differently. `_path_get_pts_border` sees the same values as before
  (`module.dev = NULL`, `iop_order = 0`).
- `oracle_mask_path_roi` / `src/lib.rs::probe_mask_path_roi(nodes, region,
  buffer)` keep the caller's buffer prefill (no `memset`) and always pass a
  real `dt_masks_extent_t`, so the extent-bounded clear and both extent writes
  are part of the comparison. The probe returns upstream's return value and
  the extent; the Rust entry maps `0` to `PathRoiOutcome::NotEnoughPoints`.
- `mask_shim.h` already carried `dt_masks_extent_t`, `dt_iop_roi_t`,
  `dt_alloc_align_int` and the no-op OMP macros; no shim change was needed
  (`dt_get_num_threads` appears only as a discarded macro argument).

## B14-1b'-3g additions (direct probes for the ROI helpers)

- `csrc/mask_path_tu.c` gains four non-static wrappers past
  `oracle_mask_path_pts`, each a pure forward to the verbatim fragment
  function in the same TU (no logic copied): `oracle_mask_path_crop_to_roi`
  (returns `_path_crop_to_roi`'s value, path rewritten in place),
  `oracle_mask_path_bounding_box_raw` (`out = {xmin, xmax, ymin, ymax}`, the
  fragment's output-pointer order), `oracle_mask_path_falloff_roi` (upstream
  `int *` endpoint signature kept verbatim), and
  `oracle_mask_path_roi_no_extent` (calls `_path_get_mask_roi` with a NULL
  extent directly: routing through `run_path_roi` would dereference its
  unconditional `extent_out` writes; every upstream extent write is guarded
  by `if(extent)`, so NULL is safe).
- `src/lib.rs` gains the four matching probes
  (`probe_mask_path_crop_to_roi` / `probe_mask_path_bounding_box_raw` /
  `probe_mask_path_falloff_roi` / `probe_mask_path_roi_no_extent`) with the
  same length checks and `// SAFETY:` shape as `probe_mask_path_roi`. The
  no-extent probe is the only contract-external input (a kept 0.5 prefill,
  no clear); its call site records why. `oracle_mask_path_pts` /
  `oracle_mask_path_roi` signatures and behavior are unchanged
  (`check-oracle-symbols`: 466 -> 470, no duplicates).

## B14-1c additions (flexi group fold operators, output invert, group opacity)

- `csrc/mask_group_tu.c` compiles the verbatim fold functions of
  `_group_get_mask_roi_flexi` (`masks/group.c:643-667`, `:669-693`,
  `:695-700`, `:702-726`, `:728-752`, `:754-785`, `:905-932`, `:935-964`,
  `:967-991`) and the two imagebuf tail helpers (`common/imagebuf.c:399-425`,
  `:427-453`). `extract.sh`'s `mask` entry gains 11 fragments (41 -> 52
  lines, manifest 430 -> 441; the `--pins` total-guard moves with it).
- `dt_iop_image_fill` (`imagebuf.c:273-313`) is **not** re-extracted: it is
  already `upstream/highlights_fill.inc` at the same pin (identical bytes),
  and a second definition would duplicate the global symbol. The new TU
  declares it and links `highlights_tu.c`'s definition.
- Two upstream functions are `static` and get non-static pure forwarding
  wrappers: `_fold_first_maximum` (as `oracle_mask_fold_first`) and
  `both_positive` (as `oracle_mask_both_positive`, pinning its `int` 0/1
  contract). The seven combines and the two imagebuf helpers are already
  non-static; their entries only fix `ch = 1` and drop the `restrict`
  qualifiers.
- `src/lib.rs` gains **one probe per operator**
  (`probe_mask_combine_maximum/minimum/product/sum/difference/exclusion/screen`)
  rather than an operator-enum dispatch: an enum would add a second mapping
  that can be misread the same way in the driver and the implementation, and
  reusing `lightamer-blend`'s enum would add a dependency row this wave
  freezes. Plus `probe_mask_fold_first`, `probe_mask_both_positive`,
  `probe_mask_fill`, `probe_mask_invert`, `probe_mask_mul_const`.
- The imagebuf `#ifdef _OPENMP` leg is not compiled (the oracle never defines
  it), so `dt_iop_image_fill` takes the scalar tail: `memset` at `0.0f`,
  otherwise the per-element store.
- `oracle_mask_image_invert` / `_mul_const` pass `max_value` / `mul_value`
  straight through; the group applies them as `1.0f` and `head->group_opacity`
  exactly as upstream does.

## B14-1c-c-1 additions (Lab L parametric mask)

- `csrc/blendif_lab_tu.c` compiles the verbatim Lab parametric make-mask
  chain: `dt_develop_blendif_process_parameters` (`blend.c:162-217`),
  `_blendif_compute_factor` / `_blendif_lab_l` / `_a` / `_b` /
  `_blendif_combine_channels` / `dt_develop_blendif_lab_make_mask`
  (`blendif_lab.c:60-324`), `clamp_simd` (`openmp_maths.h:83-87`), and the
  enum / macro surface from `blend.h`. `extract.sh`'s `mask` entry gains 11
  fragments (52 -> 63 lines, manifest 441 -> 452; the `--pins` total-guard
  moves with it).
- `_blendif_lch` (`blendif_lab.c:133-150`) and `dt_Lab_2_LCH`
  (`colorspaces_inline_conversions.h:689-702`) are compiled **only for the
  linker**: the Rust transcription refuses an active C or h channel
  (`BlendError::MaskInvalid`), and neither fragment is probed. The
  `blendif_lab.c:19-27` `#pragma GCC optimize(... "fast-math" ...)` block is
  not extracted (the verbatim build passes `-fno-fast-math
  -ffp-contract=off`).
- `mask_shim.h` gains, append-only: `DT_OMP_PRAGMA`, the
  `dt_aligned_pixel_t` / `DT_ALIGNED_PIXEL` vocabulary, and the
  `piece->colors` field (only `make_mask` reads it; zero in the shape TUs).
  `dt_iop_image_fill` / `dt_iop_image_mul_const` are declared, not
  re-defined: they already live in `highlights_tu.c` / `mask_group_tu.c`.
- `src/lib.rs` gains `probe_blendif_process_parameters` (Lab colorspace
  fixed: it selects the A/B `offset = 0.5`), `probe_blendif_lab_factor`, and
  `probe_blendif_lab_make_mask` (`roi_in == roi_out`, `piece->colors = 4`,
  guides four channels per pixel, the caller's mask plane in and out). The
  arm64 `dt_mm_enable_flush_zero()` leg is a no-op upstream and is stubbed,
  not transcribed.

## B14-2a additions (the eleven remaining mode rows per space)

- `csrc/blend_tu.c` grows from the two uniform-normal rows to every row the
  twelve `lightamer-blend` modes need: the eleven remaining RGB rows
  (`blend_rgb_{normal_bounded,lighten,darken,multiply,average,add,subtract,
  difference,screen,overlay,softlight}.inc`) and the eleven Lab rows
  (`blend_lab_{...,difference2,...}.inc`), plus three `static inline`
  helpers the rows call: `clamp_simd` (`blendif_clamp_simd.inc`, already in
  the build list; the TU now includes it), `_CLAMP`
  (`blendif_lab_clamp.inc`) and `max3f` (`blend_max3f.inc`). Every row is
  macro-renamed to `blend_{rgb,lab}_<mode>_row` inside the two
  `_BLEND_FUNC` blocks, so all 24 rows live in one TU. `extract.sh`'s
  `blend` entry gains 25 fragments (3 -> 28 lines, manifest 453 -> 478; the
  `--pins` total-guard moves with it).
- The mode codes come from a verbatim enum fragment
  (`blend_mode_enum.inc`, `blend.h:50-97`): `oracle_blend_mode_codes`
  writes the twelve enumerators in the fixed GUI order (normal2, average,
  difference2, bounded, lighten, darken, screen, multiply, add, subtract,
  overlay, softlight), so no number is hand-copied. `oracle_blend_max3f`
  is the non-static door to the `static inline` reducer.
- Twenty-two non-static doors (`oracle_blend_{rgb,lab}_<mode>`) call the
  renamed rows directly; the Lab doors pass the entry's fixed bounds
  (`blendif_lab.c:1481-1482`, `min = {0,-1,-1,0}`, `max = {1,1,1,1}`) the
  way `dt_develop_blendif_lab_blend` does. `src/lib.rs` gains the
  twenty-two `probe_blend_*_<mode>` callers (four faces: input, module
  output, output starting as a copy of the module output, per-pixel mask),
  `probe_blend_max3f`, and `blend_mode_codes`.
- `for_each_channel` stays the TU-local four-lane loop; the Lab rows that
  loop all four channels write channel 3 before `_blend_Lab_rescale`, but
  the row's final `out[j+3] = local_opacity` overwrites it on every mode,
  so the Rust transcription computes three colour lanes and stamps the
  mask — the oracle gate proves the bits.
- Not probed: RGB `difference2` has no row of its own — `_choose_blend_func`
  (`blendif_rgb_hsl.c:1013-1017`) maps both `DIFFERENCE` and `DIFFERENCE2`
  to `_blend_difference`, which is what `blend_rgb_difference.inc` carries.
  Lab's deprecated `_blend_difference` (`:562-590`) is not extracted.
