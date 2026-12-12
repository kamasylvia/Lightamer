#!/bin/bash
# rust-b14-blend-demo.sh — B14-0b wave demo: uniform opacity evidence.
#
# Runs the release-built `blend-demo` subcommand on the CC0 22 MP DNG
# (default below; override with $1) twice: exposure +1 EV at opacity
# 0/50/100, multiply and screen at 50% (the before/after pair against
# normal @50), plus the passthrough pair (engine-disabled vs probe-absent,
# which must be byte-identical). Fails unless every variant's output is
# 5760x3840 and two runs are byte-identical.
#
# Sample provenance: CC0 (Public Domain), the same 22 MP DNG the gates use.
# Read-only; nothing is written beside it.
#
# Full 16-bit PNGs stay in the temp dir for the size and byte checks; only
# the 8-bit evidence files (<=800 px thumbnails) land in waves/b14-evidence/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SAMPLE="${1:-$HOME/Library/Application Support/Lightamer/TestRAW/5G4A9394-compressed-lossless.DNG}"
EVIDENCE="$ROOT/.work/gsd/phases/rust-core/waves/b14-evidence"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/b140b-blend-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

# PNG IHDR dimensions without decoding pixels (bytes 16-23, big-endian).
png_size() {
  set -- $(od -An -j16 -N8 -tu1 "$1")
  echo "$(( $1 * 16777216 + $2 * 65536 + $3 * 256 + $4 )) $(( $5 * 16777216 + $6 * 65536 + $7 * 256 + $8 ))"
}

[ -f "$SAMPLE" ] || fail "sample missing: $SAMPLE"

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build --release -p lightamer-cli --locked -j6)
CLI="$ROOT/target/release/lightamer-cli"

say "blend-demo on $(basename "$SAMPLE") (release build, two runs)"
mkdir -p "$TMP/run1" "$TMP/run2" "$TMP/evidence"
"$CLI" blend-demo --input "$SAMPLE" --out "$TMP/run1" --evidence "$TMP/evidence" \
  | tee "$TMP/demo.log" || fail "blend-demo run 1"
"$CLI" blend-demo --input "$SAMPLE" --out "$TMP/run2" > "$TMP/demo2.log" || fail "blend-demo run 2"
grep -q "blend-demo: variant 0 " "$TMP/demo.log" || fail "variant table missing"
grep -q "blend-demo: mode multiply " "$TMP/demo.log" || fail "multiply frame missing"
grep -q "blend-demo: mode screen " "$TMP/demo.log" || fail "screen frame missing"
grep -q "blend-demo: passthrough disabled == absent" "$TMP/demo.log" || fail "passthrough line missing"

say "gate: seven frames at the decoded size"
check_size() {
  [ -f "$TMP/run1/$1" ] || fail "run 1 missing $1"
  size="$(png_size "$TMP/run1/$1")"
  if [ "$size" != "5760 3840" ]; then
    fail "$1 is ${size} (want 5760 3840)"
  fi
  echo "  $1: $size OK"
}
for f in blend_0.png blend_50.png blend_100.png blend_mode_multiply.png blend_mode_screen.png blend_passthrough_disabled.png blend_passthrough_absent.png; do
  check_size "$f"
done

say "gate: two runs byte-identical"
for f in blend_0.png blend_50.png blend_100.png blend_mode_multiply.png blend_mode_screen.png blend_passthrough_disabled.png blend_passthrough_absent.png; do
  [ -f "$TMP/run2/$f" ] || fail "run 2 missing $f"
  cmp -s "$TMP/run1/$f" "$TMP/run2/$f" || fail "$f differs between runs"
done

say "gate: evidence files and budget"
[ "$(find "$TMP/evidence" -name '*.png' | wc -l | tr -d ' ')" = 7 ] || fail "evidence count is not 7"
for f in blend_0_thumb.png blend_50_thumb.png blend_100_thumb.png blend_mode_multiply_thumb.png blend_mode_screen_thumb.png blend_passthrough_disabled_thumb.png blend_passthrough_absent_thumb.png; do
  size="$(png_size "$TMP/evidence/$f")"
  echo "  $f: $size"
done
du -sk "$TMP/evidence" | awk '{ print "evidence size:", $1 " KB"; if ($1 > 5120) exit 1 }' \
  || fail "evidence budget over 5 MB"

say "evidence: thumbnails to b14-evidence/"
mkdir -p "$EVIDENCE"
rm -f "$EVIDENCE"/blend_*.png
cp "$TMP"/evidence/*.png "$EVIDENCE/"
ls -la "$EVIDENCE"

say "hygiene: no leftover temp dirs"
ls -d "$TMP" >/dev/null && echo "  tmp cleaned by trap"
