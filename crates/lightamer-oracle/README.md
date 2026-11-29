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
| `DT_OMP_FOR(SIMD)` | OpenMP parallel loops | serial | matches a no-OpenMP upstream build; pixel math identical |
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
| `dt_dev_pixelpipe_piece_hash` | cache key over the pipe history | constant 0 | the opposed cache resets before every highlights run, so the recompute path always runs and the value never surfaces |
| `dt_iop_clip_and_zoom_roi` | ROI zoom for non-mosaic buffers | `abort()` | mosaic runs only; all three call sites sit on `filters == 0` legs |
| `dt_iop_piece_is_raster_mask_used` + `set/clear_raster` | mask broadcast | FALSE + no-ops | no blending here; the mask legs never run |
| mipmap/config trio (`dt_mipmap_cache_*`, `dt_conf_get_string_const`) | thumbnail quality branch | `abort()` | every run is full/export/preview; `dt_pipe_is_thumb` stays false |
| `_provide_raster_mask`, `process_visualize` (TU-local) | mask/GUI legs of `process` | `abort()` | `gui_data` is NULL and the raster gate reads FALSE |
| `dt_dev_pixelpipe_type_to_str` | pipe-type name for logs | constant `"oracle"` | only feeds the silent segmentation-report `dt_print` |
| pipe `iwidth`/`iheight`/`iscale` | input-buffer size + downscale | facts dims at scale 1 | tiles run as their own image with no downscaling, like a full pipe on that image |
| `dt_print_pipe` | leveled pipe log | silent macro | like `dt_print` |
| opposed `img_opp*` globals | per-process chrominance cache | reset per run under a Rust-side lock | each run recomputes from its own tile like a fresh upstream process; the lock keeps reset-plus-run atomic across test threads |
| `dt_mipmap_size_t` | upstream enum | oracle-local `int` | only compared on the unreachable thumbnail branch |
| `dt_unreachable_codepath` | log-and-trap marker | `abort()` | the box-mean dispatcher only calls it for unsupported channel counts, which never arrive |
| `darktable.dump_pfm_module` + `dt_dump_pfm` | debug PFM dumps | NULL switch + `abort()` | the switch stays NULL, so the dump legs never run |
| `NDEBUG` on verbatim TUs | asserts live in debug builds | defined (release policy) | upstream ships Release; the X-Trans inpaint leg legitimately reaches `roff[f0][f0]` (uniform diagonal neighborhood) and computes through with the unit ratio there |
| chroma without a temperature stage | open-time reload values | `dt_dev_init_chroma` ones | the late flag stays clear on those chains, so the pair is unread either way |
| `dt_iop_clear_module_trouble_message` | clear GUI warning badge | silent | like `dt_iop_set_module_trouble_message` (upstream implements it as that call with NULLs) |
| `dt_iop_gui_enter/leave_critical_section` | GUI mutex | no-op | every call site short-circuits first (detached GUI / NULL `gui_data`); linked but never called |
| `dt_dng_gain_map_opcode3` | OpcodeList3 GainMap lookup | always NULL | ARW carries none; commit stores NULL and the map leg skips, like upstream on map-less images |
| `dt_dng_gain_map_apply` | multiply map into float data | `abort()` | the lookup above always returns NULL, so the `if(d->gainmap_opcode3)` leg never runs |
| `pipe->wb` late bridge (chain behavior, not a stub) | new temperature publishes late to `pipe->wb`; 5.7.0 highlights reads `dev->chroma.late_correction` | chain copies `pipe.wb.late_correction` onto `chroma.late_correction` after the build phase; chroma publishes before commits now (the new commit reads the pair) | UP1-c retires this with old highlights; both sides read the same flag, and old highlights reads at process time either way (tested) |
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
the wave that moves it (UP1-a: `pipe_type_enum.inc`, whose enumerator
*values* are unchanged but whose text was reformatted; it moves when the
last consumer does in UP1-c). `tools/extract.sh --pins` lists every pin in
use with fragment counts; `tools/extract.sh --pincheck` fails unless every
non-waiting `dt` line is at `NEW_PIN` (the `rs` line pins rawspeed, not
darktable, and is exempt).

## License

Verbatim fragments stay under their upstream licenses (darktable
GPL-3.0-or-later; rawspeed `shiftDcrawFilter` LGPL-2.1-or-later),
distributed as part of this GPL-3.0-or-later whole; see `NOTICE` and
`docs/LICENSE-AUDIT.md`. Glue, stubs, and Rust are Lightamer
GPL-3.0-or-later.
