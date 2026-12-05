#!/bin/bash
# rust-b9-crop-demo.sh — B9-2 wave demo: crop variants at asserted sizes.
#
# Runs the release-built `crop-demo` subcommand on the 22 MP DNG (default
# 5G4A9394-compressed-lossless.DNG; override with $1): four fixed crop
# variants through the export chain into .work/.../b9-evidence/. Fails
# unless every variant's output size equals its hand-derived value (crop
# commit clamp + roi_out truncation + export aligner trim) and two runs
# are byte-identical.
#
# Release, not debug: each variant renders a 22 MP chain (develop-gate
# precedent). Everything runs in temp dirs; only the four evidence PNGs
# land in the wave directory.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/5G4A9394-compressed-lossless.DNG}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b9-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/lightamer-crop-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

# PNG IHDR dimensions without decoding pixels (bytes 16-23, big-endian).
png_size() {
  set -- $(od -An -j16 -N8 -tu1 "$1")
  echo "$(( $1 * 16777216 + $2 * 65536 + $3 * 256 + $4 )) $(( $5 * 16777216 + $6 * 65536 + $7 * 256 + $8 ))"
}

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"

say "crop-demo on $(basename "$SAMPLE") (release build, two runs)"
mkdir -p "$TMP/run1" "$TMP/run2"
"$CLI" crop-demo --input "$SAMPLE" --out "$TMP/run1" | tee "$TMP/demo.log" || fail "crop-demo run 1"
"$CLI" crop-demo --input "$SAMPLE" --out "$TMP/run2" > "$TMP/demo2.log" || fail "crop-demo run 2"
grep -q "crop-demo: variant free " "$TMP/demo.log" || fail "variant table missing"

say "gate: four variants at hand-derived sizes"
check_size() {
  [ -f "$TMP/run1/$1" ] || fail "run 1 missing $1"
  size="$(png_size "$TMP/run1/$1")"
  [ "$size" = "$2" ] || fail "$1 is ${size} (want $2)"
  echo "  $1: $size OK"
}
check_size crop_free.png "2880 1920"
check_size crop_16x9.png "5760 3240"
check_size crop_3x1.png "5760 1920"
check_size crop_aligner.png "4319 2880"

say "gate: two runs byte-identical"
for f in crop_free.png crop_16x9.png crop_3x1.png crop_aligner.png; do
  [ -f "$TMP/run2/$f" ] || fail "run 2 missing $f"
  cmp -s "$TMP/run1/$f" "$TMP/run2/$f" || fail "$f differs between runs"
done

say "evidence: four PNGs to b9-evidence/"
mkdir -p "$EVIDENCE"
for f in crop_free.png crop_16x9.png crop_3x1.png crop_aligner.png; do
  cp "$TMP/run1/$f" "$EVIDENCE/$f"
done
ls -la "$EVIDENCE"
du -sh "$EVIDENCE" | awk '{ print "evidence size:", $1 }'

say "hygiene: no leftover temp dirs"
leftovers="$(ls "${TMPDIR:-/tmp}" 2>/dev/null | grep -E "lightamer-crop-demo-" | grep -v "^$(basename "$TMP")\$" || true)"
[ -z "$leftovers" ] || fail "leftover temp dirs: $leftovers"

rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
