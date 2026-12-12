#!/bin/bash
# rust-b14-mask-demo.sh — B14-1c-d wave demo: drawn-mask evidence.
#
# Runs the release-built `mask-demo` subcommand on the CC0 22 MP DNG
# (default below; override with $1) twice: 15 full frames (two references,
# four shapes, seven flexi operators, output invert and 0.6 group opacity)
# plus a full-size mask plane per masked frame. Fails unless every frame and
# plane is the decoded size, the log reports all 13 masked frames consistent
# with their own planes, and two runs are byte-identical.
#
# Sample provenance: CC0 (Public Domain), the same 22 MP DNG the gates use.
# Read-only; nothing is written beside it.
#
# Full 16-bit PNGs stay in the temp dir for the size and byte checks; only
# the 8-bit evidence strips (<=1200 px wide) land in waves/b14-evidence/.
# With a second argument those full frames are copied out before cleanup.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/5G4A9394-compressed-lossless.DNG}"
KEEP="${2:-}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b14-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/b141cd-mask-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "mask-demo: FAIL: $1" >&2; exit 1; }

# PNG IHDR dimensions without decoding pixels (bytes 16-23, big-endian).
png_size() {
  set -- $(od -An -j16 -N8 -tu1 "$1")
  echo "$(( $1 * 16777216 + $2 * 65536 + $3 * 256 + $4 )) $(( $5 * 16777216 + $6 * 65536 + $7 * 256 + $8 ))"
}

FRAMES=(mask_original mask_exposure mask_shape_circle mask_shape_gradient
  mask_shape_ellipse mask_shape_path mask_op_maximum mask_op_screen
  mask_op_minimum mask_op_product mask_op_sum mask_op_difference
  mask_op_exclusion mask_group_invert mask_group_opacity)
MASKS=(mask_shape_circle mask_shape_gradient mask_shape_ellipse mask_shape_path
  mask_op_maximum mask_op_screen mask_op_minimum mask_op_product mask_op_sum
  mask_op_difference mask_op_exclusion mask_group_invert mask_group_opacity)
COMPARES=(mask_compare_circle mask_compare_gradient mask_compare_ellipse
  mask_compare_path mask_compare_op-maximum mask_compare_op-screen
  mask_compare_op-minimum mask_compare_op-product mask_compare_op-sum
  mask_compare_op-difference mask_compare_op-exclusion
  mask_compare_group-invert mask_compare_group-opacity)

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"
AVAIL="$(df -m "$TMP" | awk 'NR==2{print $4}')"
[ "${AVAIL:-0}" -ge 8192 ] || fail "temp volume has ${AVAIL}MB free (<8192MB for two 15-frame runs)"

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

say "mask-demo on $(basename "$SAMPLE") (release build, two runs)"
mkdir -p "$TMP/run1" "$TMP/run2" "$TMP/evidence1" "$TMP/evidence2"
# Both runs carry --evidence: the strips are compared between runs too.
"$CLI" mask-demo --input "$SAMPLE" --out "$TMP/run1" --evidence "$TMP/evidence1" \
  | tee "$TMP/demo.log" || fail "mask-demo run 1"
"$CLI" mask-demo --input "$SAMPLE" --out "$TMP/run2" --evidence "$TMP/evidence2" \
  > "$TMP/demo2.log" || fail "mask-demo run 2"
grep -q "mask-demo: all 13 masked frames consistent" "$TMP/demo.log" \
  || fail "log lacks 'mask-demo: all 13 masked frames consistent'"

say "gate: decoded size from the log"
DECODED="$(sed -n 's/^mask-demo: decoded \([0-9][0-9]*x[0-9][0-9]*\) .*/\1/p' "$TMP/demo.log")"
[ -n "$DECODED" ] || fail "log lacks the 'mask-demo: decoded WxH ...' line"
WANT_W="${DECODED%x*}"
WANT_H="${DECODED#*x}"
echo "  decoded: $DECODED"
if [ "$SAMPLE" = "$HOME/Library/Application Support/Lightamer/TestRAW/5G4A9394-compressed-lossless.DNG" ]; then
  [ "$DECODED" = "5760x3840" ] || fail "default sample decoded ${DECODED} (want 5760x3840)"
fi

say "gate: 15 frames + 13 mask planes at the decoded size"
COUNT="$(find "$TMP/run1" -name '*.png' | wc -l | tr -d ' ')"
[ "$COUNT" = 28 ] || fail "run 1 wrote ${COUNT} pngs (want 15 frames + 13 planes = 28)"
for f in "${FRAMES[@]}"; do
  [ -f "$TMP/run1/$f.png" ] || fail "run 1 missing $f.png"
  size="$(png_size "$TMP/run1/$f.png")"
  [ "$size" = "$WANT_W $WANT_H" ] || fail "$f.png is ${size} (want $WANT_W $WANT_H)"
  echo "  $f.png: $size OK"
done
for f in "${MASKS[@]}"; do
  [ -f "$TMP/run1/${f}_mask.png" ] || fail "run 1 missing ${f}_mask.png"
  size="$(png_size "$TMP/run1/${f}_mask.png")"
  [ "$size" = "$WANT_W $WANT_H" ] || fail "${f}_mask.png is ${size} (want $WANT_W $WANT_H)"
  echo "  ${f}_mask.png: $size OK"
done

say "gate: two runs byte-identical"
for f in "${FRAMES[@]}"; do
  cmp -s "$TMP/run1/$f.png" "$TMP/run2/$f.png" || fail "$f.png differs between runs"
done
for f in "${MASKS[@]}"; do
  cmp -s "$TMP/run1/${f}_mask.png" "$TMP/run2/${f}_mask.png" || fail "${f}_mask.png differs between runs"
done
for f in "${COMPARES[@]}"; do
  cmp -s "$TMP/evidence1/$f.png" "$TMP/evidence2/$f.png" || fail "$f.png differs between runs"
done
echo "  frames, planes and strips identical"

say "gate: 13 comparison strips, width and budget"
COUNT="$(find "$TMP/evidence1" -name '*.png' | wc -l | tr -d ' ')"
[ "$COUNT" = 13 ] || fail "evidence count is ${COUNT} (want 13)"
for f in "${COMPARES[@]}"; do
  [ -f "$TMP/evidence1/$f.png" ] || fail "run 1 missing $f.png"
  size="$(png_size "$TMP/evidence1/$f.png")"
  width="${size% *}"
  [ "$width" -le 1200 ] || fail "$f.png is ${size} (width over 1200)"
  echo "  $f.png: $size"
done
du -sk "$TMP/evidence1" | awk '{ print "evidence size:", $1 " KB"; if ($1 > 5120) exit 1 }' \
  || fail "evidence budget over 5 MB"

say "evidence: strips to b14-evidence/"
mkdir -p "$EVIDENCE"
rm -f "$EVIDENCE"/mask_compare_*.png
cp "$TMP"/evidence1/*.png "$EVIDENCE/"
for f in "${COMPARES[@]}"; do
  echo "  $f.png: $(png_size "$EVIDENCE/$f.png")"
done

if [ -n "$KEEP" ]; then
  say "keep: full frames and planes to $KEEP"
  mkdir -p "$KEEP"
  cp "$TMP"/run1/*.png "$KEEP"/
  echo "  $(find "$KEEP" -name '*.png' | wc -l | tr -d ' ') pngs kept"
fi

say "hygiene: no leftover temp dirs"
rm -rf "$TMP"
[ ! -e "$TMP" ] || fail "temp dir survived cleanup: $TMP"
echo "  tmp removed"
