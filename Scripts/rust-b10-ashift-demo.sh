#!/bin/bash
# rust-b10-ashift-demo.sh — B10-3 wave demo: perspective before/after evidence.
#
# Runs the release-built `ashift-demo` subcommand on the 24 MP Panasonic
# DC-S9 RW2 (default below; override with $1) twice: original frame,
# 2-degree rotation, vertical lens shift 0.2, and that shift cropped to trim
# the black border. Fails unless every variant's output size equals its
# hand-derived value (`_homography` + `modify_roi_out` + the crop box) and
# two runs are byte-identical.
#
# Sample provenance: raw.pixls.us entry 7702, page link
# https://raw.pixls.us/getfile.php/7702/nice/Panasonic%20-%20DC-S9%20-%203:2.RW2
# License: CC0 (Public Domain). 27,680,768 bytes,
# sha256 290ad5b4e396cb241a59459b2613d2b0659a03ff654e5d5368b3376d35812e50
# (matches the site record). The sample is read-only; nothing is written
# beside it.
#
# Full 16-bit PNGs (about 120 MB each) stay in the temp dir for the size
# and byte checks; only the 8-bit evidence files (<=1600 px thumbnails and
# 800 px original-resolution crop pairs) land in waves/b10-evidence/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/Panasonic_DC-S9_ISO200_3_2.RW2}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b10-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/b103-ashift-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

SAMPLE_SHA="290ad5b4e396cb241a59459b2613d2b0659a03ff654e5d5368b3376d35812e50"
SAMPLE_BYTES=27680768

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

# PNG IHDR dimensions without decoding pixels (bytes 16-23, big-endian).
png_size() {
  set -- $(od -An -j16 -N8 -tu1 "$1")
  echo "$(( $1 * 16777216 + $2 * 65536 + $3 * 256 + $4 )) $(( $5 * 16777216 + $6 * 65536 + $7 * 256 + $8 ))"
}

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"
[ "$(stat -f%z "$SAMPLE")" = "$SAMPLE_BYTES" ] || fail "sample is not $SAMPLE_BYTES bytes: $SAMPLE"
[ "$(shasum -a 256 "$SAMPLE" | awk '{ print $1 }')" = "$SAMPLE_SHA" ] || fail "sample sha256 mismatch: $SAMPLE"

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

say "ashift-demo on $(basename "$SAMPLE") (release build, two runs)"
mkdir -p "$TMP/run1" "$TMP/run2" "$TMP/evidence"
"$CLI" ashift-demo --input "$SAMPLE" --out "$TMP/run1" --evidence "$TMP/evidence" \
  | tee "$TMP/demo.log" || fail "ashift-demo run 1"
"$CLI" ashift-demo --input "$SAMPLE" --out "$TMP/run2" > "$TMP/demo2.log" || fail "ashift-demo run 2"
grep -q "ashift-demo: variant original " "$TMP/demo.log" || fail "variant table missing"

say "gate: four variants at hand-derived sizes"
# original: the decoded frame.
# rot2: bbox of the 2-degree rotation over 6016x4016 -> floor(6152.457) x
#       floor(4223.474) (corner span plus the one-pixel extent).
# vshift: generic mode zeroes orthocorr, so no compression; bbox of the
#       vertical shift -> floor(6615.503) x floor(4016.181).
# vshift_crop: crop box 0.09..0.91 on each axis ->
#       floor(6615 * 0.82) x floor(4016 * 0.82).
check_size() {
  [ -f "$TMP/run1/$1" ] || fail "run 1 missing $1"
  size="$(png_size "$TMP/run1/$1")"
  if [ "$size" != "$2" ]; then
    fail "$1 is ${size} (want $2)"
  fi
  echo "  $1: $size OK"
}
check_size ashift_original.png "6016 4016"
check_size ashift_rot2.png "6152 4223"
check_size ashift_vshift.png "6615 4016"
check_size ashift_vshift_crop.png "5424 3293"

say "gate: two runs byte-identical"
for f in ashift_original.png ashift_rot2.png ashift_vshift.png ashift_vshift_crop.png; do
  [ -f "$TMP/run2/$f" ] || fail "run 2 missing $f"
  cmp -s "$TMP/run1/$f" "$TMP/run2/$f" || fail "$f differs between runs"
done

say "gate: evidence files and budget"
[ "$(find "$TMP/evidence" -name '*.png' | wc -l | tr -d ' ')" = 10 ] || fail "evidence count is not 10"
# Thumbnail sizes: integer box factor ceil(long_edge / 1600), so the four
# outputs are fixed by the variant sizes above (floor(w/factor), floor(h/factor)).
check_thumb() {
  size="$(png_size "$TMP/evidence/$1")"
  if [ "$size" != "$2" ]; then fail "$1 is ${size} (want $2)"; fi
  echo "  $1: $size OK"
}
check_thumb ashift_original_thumb.png "1504 1004"
check_thumb ashift_rot2_thumb.png "1538 1055"
check_thumb ashift_vshift_thumb.png "1323 803"
check_thumb ashift_vshift_crop_thumb.png "1356 823"
for f in "$TMP"/evidence/ashift_{left,mid,right}_{before,after}.png; do
  size="$(png_size "$f")"
  [ "$size" = "800 800" ] || fail "$(basename "$f") is ${size} (want 800 800)"
done

say "evidence: thumbnails + crop pairs to b10-evidence/"
mkdir -p "$EVIDENCE"
rm -f "$EVIDENCE"/ashift_*.png
cp "$TMP"/evidence/*.png "$EVIDENCE/"
ls -la "$EVIDENCE"
du -sm "$EVIDENCE" | awk '{ print "evidence size:", $1 " MB"; if ($1 > 20) exit 1 }' \
  || fail "evidence budget over 20 MB"

say "hygiene: no leftover temp dirs"
leftovers="$(ls "${TMPDIR:-/tmp}" 2>/dev/null | grep -E "^b103-ashift-demo-" | grep -v "^$(basename "$TMP")\$" || true)"
[ -z "$leftovers" ] || fail "leftover temp dirs: $leftovers"

rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
