#!/bin/bash
# rust-b7-ca-demo.sh — B7-3 wave demo: chromatic-aberration before/after.
#
# Runs the release-built `ca-demo` subcommand on a real Bayer RAW (default
# the 45 MP Z8 NEF; override with $1): four whole-frame renders (baseline,
# cacorrect, cacorrectrgb, both), auto-selected 400x400 window, five PNGs
# (four singles + the four-wide strip) into .work/.../b7-evidence/. Fails
# unless "both on" scores strictly below the baseline.
#
# Release, not debug (unlike the B6 script): the chain runs opposed
# highlights full-frame, which the debug build renders far too slowly
# (develop-gate precedent). Everything runs in a temp dir; only the five
# evidence PNGs land in the wave directory.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/Nikon_Z8_raw_14_bit_lossless_compression.NEF}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b7-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/lightamer-ca-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"

say "ca-demo auto-select on $(basename "$SAMPLE") (release build)"
# --size 256: the evidence budget (each PNG ~= 0.5 MB, total <= 3 MB)
# fails at the default 400 (the 1600x400 strip alone is 1.1 MB).
"$CLI" ca-demo --input "$SAMPLE" --out "$TMP" --size 256 | tee "$TMP/demo.log" || fail "ca-demo run"
grep -q "ca-demo: variant 0:" "$TMP/demo.log" || fail "score table missing"
grep -q "ca-demo: candidate 1:" "$TMP/demo.log" || fail "candidate list missing"

say "gate: both-on scores strictly below the baseline"
base="$(sed -n 's/^ca-demo: variant 0: score=\([0-9.]*\).*/\1/p' "$TMP/demo.log")"
both="$(sed -n 's/^ca-demo: variant 3: score=\([0-9.]*\).*/\1/p' "$TMP/demo.log")"
[ -n "$base" ] && [ -n "$both" ] || fail "could not parse scores"
awk -v base="$base" -v both="$both" 'BEGIN { if (!(both < base)) exit 1 }' \
  || fail "both-on ($both) not below baseline ($base)"

say "evidence: five PNGs to b7-evidence/"
mkdir -p "$EVIDENCE"
for f in ca0_baseline.png ca1_cacorrect.png ca2_cacorrectrgb.png ca3_both.png ca_strip.png; do
  [ -f "$TMP/$f" ] || fail "missing $f"
  cp "$TMP/$f" "$EVIDENCE/$f"
done
ls -la "$EVIDENCE"
du -sh "$EVIDENCE" | awk '{ print "evidence size:", $1 }'

say "hygiene: no leftover temp dirs"
leftovers="$(ls "${TMPDIR:-/tmp}" 2>/dev/null | grep -E "lightamer-ca-demo-" | grep -v "^$(basename "$TMP")\$" || true)"
[ -z "$leftovers" ] || fail "leftover temp dirs: $leftovers"

rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
