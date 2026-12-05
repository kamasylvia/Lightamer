#!/bin/bash
# rust-b8-lens-demo.sh — B8-4c wave demo: lens distortion before/after.
#
# Runs the release-built `lens-demo` subcommand on the GFX100S RAF (default
# Fujifilm-GFX100S-14bits-uncompress-4_3.RAF; override with $1): a synthetic
# grid through the calibrated XF18mmF2 R pair plus the RAW chain with/without
# native 400x400 corner pairs and four nearest-4x corner strips into
# .work/.../b8-evidence/. Fails unless the grid pair differs (mean_lsb >=
# 1.0) and two runs are byte-identical.
#
# Release, not debug: the chain renders a 100 MP Bayer frame twice (plus
# the module-direct grid), far too slow on debug (develop-gate precedent).
# Everything runs in temp dirs; only the fifteen evidence PNGs land in the
# wave directory.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/Fujifilm-GFX100S-14bits-uncompress-4_3.RAF}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b8-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/lightamer-lens-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"
export LIGHTAMER_LENSFUN_DB="$ROOT/external/lensfun/data/db"
[ -d "$LIGHTAMER_LENSFUN_DB" ] || fail "nail db missing: $LIGHTAMER_LENSFUN_DB"

FILES="grid_before.png grid_after.png grid_strip.png"
for c in tl tr bl br; do
  FILES="$FILES chain_before_$c.png chain_after_$c.png chain_${c}_zoom4.png"
done

say "lens-demo on $(basename "$SAMPLE") (release build, two runs)"
mkdir -p "$TMP/run1" "$TMP/run2"
"$CLI" lens-demo --input "$SAMPLE" --out "$TMP/run1" | tee "$TMP/demo.log" || fail "lens-demo run 1"
"$CLI" lens-demo --input "$SAMPLE" --out "$TMP/run2" > "$TMP/demo2.log" || fail "lens-demo run 2"
grep -q "lens-demo: displace 4:" "$TMP/demo.log" || fail "displacement table missing"
grep -q "lens-demo: grid mean_lsb=" "$TMP/demo.log" || fail "grid stat missing"
grep -q "lens-demo: corner 3 mean_lsb=" "$TMP/demo.log" || fail "corner stats missing"

say "gate: grid pair differs (mean_lsb >= 1.0)"
grid="$(sed -n 's/^lens-demo: grid mean_lsb=\([0-9.]*\).*/\1/p' "$TMP/demo.log")"
[ -n "$grid" ] || fail "could not parse grid mean_lsb"
awk -v grid="$grid" 'BEGIN { if (!(grid >= 1.0)) exit 1 }' \
  || fail "grid mean_lsb ($grid) < 1.0 (lens bypassed?)"

say "gate: two runs byte-identical"
for f in $FILES; do
  [ -f "$TMP/run1/$f" ] || fail "run 1 missing $f"
  [ -f "$TMP/run2/$f" ] || fail "run 2 missing $f"
  cmp -s "$TMP/run1/$f" "$TMP/run2/$f" || fail "$f differs between runs"
done

say "evidence: fifteen PNGs to b8-evidence/"
mkdir -p "$EVIDENCE"
for f in $FILES; do
  cp "$TMP/run1/$f" "$EVIDENCE/$f"
done
ls -la "$EVIDENCE"
du -sh "$EVIDENCE" | awk '{ print "evidence size:", $1 }'

say "hygiene: no leftover temp dirs"
leftovers="$(ls "${TMPDIR:-/tmp}" 2>/dev/null | grep -E "lightamer-lens-demo-" | grep -v "^$(basename "$TMP")\$" || true)"
[ -z "$leftovers" ] || fail "leftover temp dirs: $leftovers"

rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
