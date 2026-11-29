#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Re-extracts verbatim upstream fragments into ../upstream/ (default), or
# verifies the committed copies byte-for-byte (--check).
#
# Usage: tools/extract.sh <module> [--check]
#        tools/extract.sh --pins        (list pin versions + fragment counts)
#        tools/extract.sh --pincheck    (assert non-waiting dt pins == NEW_PIN)
#
# The darktable reference clone arrives via LIGHTAMER_DT_REF (read-only; the
# script never writes there). rawspeed comes from the workspace submodule
# external/rawspeed. Either missing -> SKIP (exit 0), never a failure: the
# committed copies are the build input, extraction is only provenance.
set -eu

mod="${1:?usage: extract.sh (<module> [--check] | --pins | --pincheck)}"
mode="${2:-}"
here="$(cd "$(dirname "$0")" && pwd)"
crate_dir="$(cd "$here/.." && pwd)"
ws_root="$(cd "$crate_dir/../.." && pwd)"
tmp=
trap 'rm -rf "$tmp"' EXIT

# Manifest: repo|rev|path|blob|ranges|dest[|pending=<wave>]
# repo dt = $LIGHTAMER_DT_REF, rs = workspace external/rawspeed.
# Each line carries its own rev (a tag or a commit: git rev-parse takes
# either). Lines not yet re-pinned carry pending=<wave> naming the wave that
# moves them; --pincheck asserts every other dt line is at NEW_PIN.
# Re-pin rule (see README): a fragment moves only when its bytes are
# identical at both pins, or every module consuming it moves in the same wave.
# Current re-pin target (UP1-a..UP1-c keep this; the next re-pin updates it).
NEW_PIN=679d594f5d
manifest_for() {
  case "$1" in
    rawprepare)
      cat <<'EOF'
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|40-55,57-64,66-87|rawprepare_types.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|200-206|rawprepare_crop.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|258-291|rawprepare_roi.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|306-325|rawprepare_cfa.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|327-492|rawprepare_process.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|650-661|rawprepare_normalized.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|663-703|rawprepare_rawcrops.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|705-795|rawprepare_gainmaps.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|797-907|rawprepare_commit.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|909-918|rawprepare_pipe.inc
dt|679d594f5d|src/iop/rawprepare.c|79f724dec7cdbe24286dd694fb14a0d7d7c167c4|920-944|rawprepare_defaults.inc
dt|679d594f5d|src/common/image.c|f6f2e34e379f45d0eccab22d346e06e535433206|178-181,188-192,267-270|image_predicates.inc
dt|679d594f5d|src/imageio/imageio_rawspeed.cc|178eb830190f128cd577d635b3bcc8fa21495a48|144-152|rawspeed_crop.inc
dt|679d594f5d|src/common/dng_opcode.h|48019419db7fdda3a59610c2d308ceacdcebefac|27-45|dng_gainmap_struct.inc
rs|0c16fee7772594e98897bded01fc31bc3409b4cb|src/librawspeed/metadata/ColorFilterArray.cpp|f349c81a96650bb187ecc4bdd2e0e30034fcff8d|143-170|shift_dcraw.inc
EOF
      ;;
    hotpixels)
      cat <<'EOF'
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|36-42,44-51,53-62|hotpixels_types.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|111-164|hotpixels_bayer.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|167-222|hotpixels_mono.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|225-331|hotpixels_xtrans.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|333-364|hotpixels_process.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|464-472|hotpixels_defaults.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|474-491|hotpixels_commit.inc
dt|679d594f5d|src/iop/hotpixels.c|1e0a9a975a0615ed54b9e8d1ad376eb7055cd3ea|493-502|hotpixels_pipe.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|203-215|hotpixels_fcn.inc
dt|679d594f5d|src/develop/pixelpipe_hb.c|ee2e1eab84ce298033214f542e905656bc01bf13|1682-1697|piece_cfa.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|369-380|pipe_predicates.inc
dt|release-5.7.0|src/develop/pixelpipe.h|e0dce53737eeba5bf6ee8d61bb3ce111cdccde6b|41-57|pipe_type_enum.inc|pending=UP1-c
EOF
      ;;
    temperature)
      cat <<'EOF'
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|47-62|temperature_defs.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|66-74,76-98,100-103|temperature_types.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|215-229|temperature_array.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|231-266|temperature_ignore.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|311-433|temperature_spectrum.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|436-532|temperature_convert.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|534-728|temperature_process.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|776-817|temperature_commit.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|819-832|temperature_pipe.inc
dt|679d594f5d|src/iop/temperature.c|f99d70da1a419f6c2bd0c8a026d8353ca8e5ea1f|1484-1613|temperature_coeffs.inc
dt|679d594f5d|src/develop/imageop_math.h|5a44a62e16cffa7b3be4015679499751d7f55370|162-165,203-215|temperature_fcn.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|57-57,67-67,89-109|temperature_simd.inc
dt|679d594f5d|src/common/dttypes.h|c1d907c4e7e6dec72ec7532b8144139030634953|226-254|temperature_colormatrix.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|114-117|temperature_isnormal.inc
dt|679d594f5d|src/common/math.h|ff243dc67bcf9f41de972b7d4ead33bb8b947b75|127-132|temperature_feqf.inc
dt|679d594f5d|src/common/colorspaces.h|3c265cc1b60acbb3c8980d0aca0002a8fd23aeee|39-40|temperature_d65.inc
dt|679d594f5d|src/common/colorspaces.c|de9899962c79b5710a5241c0793b8e5e47bd5882|2637-2782|temperature_matrices.inc
dt|679d594f5d|src/common/image.c|f6f2e34e379f45d0eccab22d346e06e535433206|261-265|temperature_matrix_pred.inc
dt|679d594f5d|src/develop/pixelpipe_hb.h|925780b0bc726385d3360ec8c6bbd21e6ab88904|389-392|temperature_preview_pred.inc
dt|679d594f5d|src/develop/develop.c|7dd6090a999378bad5668cc749b06586bb62dbb3|4382-4388|temperature_equal_chroma.inc
dt|679d594f5d|src/develop/develop.c|7dd6090a999378bad5668cc749b06586bb62dbb3|4431-4440|temperature_wb_neutral.inc
dt|679d594f5d|src/develop/format.h|71bd682bce9771853fe77b0dbbfdecca66ff2178|32-39|temperature_wb_struct.inc
dt|679d594f5d|src/external/cie_colorimetric_tables.c|051340d06de32e69f2609496dc42cef33f51675d|1-230|temperature_cie_tables.inc
EOF
      ;;
    highlights)
      cat <<'EOF'
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|55-55|highlights_magics.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|57-102,104-122,124-139|highlights_types.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|315-317|highlights_oppstate.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|342-389|highlights_roi.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|707-757|highlights_clip.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|814-1009|highlights_process.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|1011-1047|highlights_commit.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|1103-1112|highlights_pipe.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/lch.c|c48534785541bc320a22241f1f190595bbddc21f|1-270|highlights_lch.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/opposed.c|be7566a1724fc60bdff4f7c43c6e39cb76930b2e|1-588|highlights_opposed.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/inpaint.c|a3ec401bbd6d100209e18e516c10d016a0e3c38b|1-287|highlights_inpaint.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/segbased.c|62545f631cb74bc2bf831346766eadc4c94611c5|186-222|highlights_refavg.inc|pending=UP1-c
dt|release-5.7.0|src/develop/imageop_math.h|8bc306cc396ee25ae5b9eb5c38fb6ddafadba96f|154-172,195-207,210-217|highlights_fcn.inc|pending=UP1-c
dt|release-5.7.0|src/common/dttypes.h|f875f6a6f1ee1f07c30dc8d970b0d7ede5af0ab1|43-51,56-57,68-72,94-114,266-274|highlights_simd.inc|pending=UP1-c
dt|release-5.7.0|src/common/darktable.h|e5987b8b72d705bf87f462b391b1efcd2e33ac7f|579-644|highlights_alloc.inc|pending=UP1-c
dt|release-5.7.0|src/common/darktable.h|e5987b8b72d705bf87f462b391b1efcd2e33ac7f|806-807,809-819|highlights_hash.inc|pending=UP1-c
dt|release-5.7.0|src/common/darktable.c|0d9d15a4b936858001e9552129e6c6e0e561a47f|2353-2381|highlights_aligned.inc|pending=UP1-c
dt|release-5.7.0|src/common/imagebuf.c|f2621b7e38292ae94a3a370a3cf4f48003239365|143-238|highlights_copy.inc|pending=UP1-c
dt|release-5.7.0|src/develop/pixelpipe_hb.h|0c0acea088195aa313d410cc76b2ce88157ec044|268-271|highlights_fast_pred.inc|pending=UP1-c
dt|release-5.7.0|src/iop/highlights.c|01ab23ad8bf02bc0976c35330dde07e79af135c5|45-47|highlights_ds.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/laplacian.c|c1e17dbd2df8268746bb814db724a81542c3c40c|1-686|highlights_laplacian.inc|pending=UP1-c
dt|release-5.7.0|src/common/bspline.h|6f70b239d1421ae420a97698068357f07cdd5165|28-52,69-139,178-220|highlights_bspline.inc|pending=UP1-c
dt|release-5.7.0|src/common/dwt.h|c8c88b45ed3c1b406553492c4de46a0800e2a04c|78-98|highlights_dwt.inc|pending=UP1-c
dt|release-5.7.0|src/common/fast_guided_filter.h|fd4efb175f390626d1a2087190e913becb7baab6|93-152|highlights_bilinear.inc|pending=UP1-c
dt|release-5.7.0|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|22-27,30-66,135-267|highlights_noise.inc|pending=UP1-c
dt|release-5.7.0|src/common/box_filters.h|8df4d1166318b2aa5131de3351c0eef595a75abb|1-57|highlights_boxfilters.inc|pending=UP1-c
dt|release-5.7.0|src/common/box_filters.cc|34f4cc9ef97a1ac3d6d6e5a73af1e2eec73c14bf|19-25,33-43,48-132,184-387|highlights_boxmean_tpl.inc|pending=UP1-c
dt|release-5.7.0|src/common/box_filters.cc|34f4cc9ef97a1ac3d6d6e5a73af1e2eec73c14bf|603-632|highlights_boxmean.inc|pending=UP1-c
dt|release-5.7.0|src/common/imagebuf.c|f2621b7e38292ae94a3a370a3cf4f48003239365|28-140|highlights_imgbuf.inc|pending=UP1-c
dt|release-5.7.0|src/common/darktable.h|e5987b8b72d705bf87f462b391b1efcd2e33ac7f|779-786,797-804,828-837,847-851,867-868|highlights_thread.inc|pending=UP1-c
dt|release-5.7.0|src/common/math.h|689dc1061abd42553ac066fffc3dd6645011ae7c|290-298|highlights_math.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/segmentation.c|51fb5456d47c1e6a56004ead31c85ff6b6ed7d37|1-664|highlights_segmentation.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/segbased.c|62545f631cb74bc2bf831346766eadc4c94611c5|62-184|highlights_segcand.inc|pending=UP1-c
dt|release-5.7.0|src/iop/hlreconstruct/segbased.c|62545f631cb74bc2bf831346766eadc4c94611c5|224-758|highlights_segbased.inc|pending=UP1-c
dt|release-5.7.0|src/common/distance_transform.h|bda4b16ad7cb9c340b463735b7c64bc94b36037e|1-38|highlights_distance_h.inc|pending=UP1-c
dt|release-5.7.0|src/common/distance_transform.c|76798b44185a612ce55ca716e54d7501ca06761f|59-155|highlights_distance.inc|pending=UP1-c
dt|release-5.7.0|src/common/gaussian.c|43fc05e681613619346c312d3e5b343834b6a71b|90-125,513-585,588-667,669-748,750-774|highlights_gauss.inc|pending=UP1-c
dt|release-5.7.0|src/develop/noise_generator.h|b3451f1a45ead25b75d193ea3a45b4f4c1913bb5|95-108|highlights_poisson.inc|pending=UP1-c
dt|release-5.7.0|src/common/math.h|689dc1061abd42553ac066fffc3dd6645011ae7c|80-80,127-132,135-138,386-403,405-412|highlights_segmath.inc|pending=UP1-c
dt|release-5.7.0|src/common/imagebuf.c|f2621b7e38292ae94a3a370a3cf4f48003239365|269-309|highlights_fill.inc|pending=UP1-c
EOF
      ;;
    *) echo "extract.sh: unknown module '$1'" >&2; exit 2 ;;
  esac
}

# Prints one sed program for a comma-separated range list ("40-55,65-82").
sed_prog() {
  echo "$1" | tr ',' '\n' | sed 's/^\([0-9][0-9]*\)-\([0-9][0-9]*\)$/\1,\2p;/g' | tr -d '\n'
}

tmp="$(mktemp -d)"
if [ "$mod" = "--pins" ] || [ "$mod" = "--pincheck" ]; then
  # Module list derived from manifest_for's own case labels (which must stay
  # `    name)` shaped), so a future module cannot silently escape --pins.
  mods="$(sed -n 's/^    \([a-z][a-z0-9-]*\))$/\1/p' "$0")"
  if [ -z "$mods" ]; then echo "extract.sh: no modules parsed from $0" >&2; exit 1; fi
  for m in $mods; do
    manifest_for "$m" | sed "s/^/$m|/"
  done >"$tmp/all.txt"
  # Total-guard: a mis-shaped new label would silently drop a module above.
  n="$(wc -l <"$tmp/all.txt" | tr -d ' ')"
  if [ "$n" != "90" ]; then echo "extract.sh: manifest has $n lines, want 90" >&2; exit 1; fi
  if [ "$mod" = "--pins" ]; then
    echo "fragments by version:"
    cut -d'|' -f2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    echo "fragments by module and version:"
    cut -d'|' -f1,2,3 <"$tmp/all.txt" | sort | uniq -c | awk '{printf "  %s: %d\n", $2, $1}'
    exit 0
  fi
  fail=0
  while IFS='|' read -r m repo rev _path _blob _ranges dest pending; do
    if [ "$repo" != "dt" ]; then continue; fi
    case "$pending" in
      pending=UP1-b|pending=UP1-c) continue;;
      pending=*) echo "PINCHECK FAIL: $m/$dest has unknown wait marker '$pending'" >&2; fail=1; continue;;
    esac
    if [ "$rev" != "$NEW_PIN" ]; then
      echo "PINCHECK FAIL: $m/$dest pinned at $rev, want $NEW_PIN (or pending=<wave>)" >&2
      fail=1
    fi
  done <"$tmp/all.txt"
  if [ "$fail" != "0" ]; then exit 1; fi
  echo "PINCHECK OK: all non-waiting dt fragments at $NEW_PIN"
  exit 0
fi
manifest_for "$mod" >"$tmp/manifest.txt"
while IFS='|' read -r repo rev path blob ranges dest pending; do
  if [ "$repo" = "dt" ]; then
    if [ -z "${LIGHTAMER_DT_REF:-}" ] || [ ! -d "${LIGHTAMER_DT_REF:-}" ]; then
      echo "SKIP: LIGHTAMER_DT_REF unset or missing ($dest)"
      continue
    fi
    src="$LIGHTAMER_DT_REF"
  else
    src="$ws_root/external/rawspeed"
    if [ ! -d "$src/.git" ] && [ ! -f "$src/.git" ]; then
      echo "SKIP: $src not a checkout ($dest)"
      continue
    fi
  fi
  # Guard against tag/submodule drift before reading a single line.
  actual="$(git -C "$src" rev-parse "$rev:$path" 2>/dev/null || true)"
  if [ "$actual" != "$blob" ]; then
    echo "MISMATCH: $path @$rev blob is $actual, manifest wants $blob" >&2
    exit 1
  fi
  git -C "$src" show "$rev:$path" | sed -n "$(sed_prog "$ranges")" >"$tmp/$dest"
  want="$crate_dir/upstream/$dest"
  if [ "$mode" = "--check" ]; then
    if cmp -s "$tmp/$dest" "$want"; then
      echo "OK: $dest"
    else
      echo "DIFFERS: $dest" >&2
      exit 1
    fi
  else
    cp "$tmp/$dest" "$want"
    echo "wrote: $dest"
  fi
done <"$tmp/manifest.txt"
