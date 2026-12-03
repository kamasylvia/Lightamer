#!/bin/bash
# rust-b6-display-demo.sh — B6-2 wave demo: the clipping indicator end to end.
#
# Runs the debug-built `display-demo` subcommand: a quiet Full baseline,
# display.set switching the indicator on (red/blue marks, history untouched),
# a tightened threshold (strictly more marks), the same thresholds on the
# second photo, an Export bitwise-equal to the baseline, history refusals,
# and a close/reopen round-trip. Everything runs in the demo's own temp dir
# with synthetic pixels: no user photo library reads, no real Application
# Support writes. Exits 0.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/lightamer-display-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build -p lightamer-cli --locked -j6)
CLI="$ROOT/target/debug/lightamer-cli"

say "display-demo on synthetic pixels (debug build)"
"$CLI" display-demo --size 96 | tee "$TMP/demo.log" || fail "display-demo run"
grep -q "demo: ALL GREEN" "$TMP/demo.log" || fail "demo did not report green"
grep -q "step 2: quiet Full render" "$TMP/demo.log" || fail "step 2 missing"
grep -q "step 3: display.set switches the indicator on" "$TMP/demo.log" || fail "step 3 missing"
grep -q "history steps after display.set: 1" "$TMP/demo.log" || fail "history moved"
grep -q "step 4: tighten upper to 40" "$TMP/demo.log" || fail "step 4 missing"
grep -q "step 5: second photo keeps the same thresholds" "$TMP/demo.log" || fail "step 5 missing"
grep -q "step 6: Export render is the quiet baseline" "$TMP/demo.log" || fail "step 6 missing"
grep -q "export == quiet baseline: ok" "$TMP/demo.log" || fail "export drifted"
grep -q "step 8: close and reopen" "$TMP/demo.log" || fail "step 8 missing"
grep -q "reopened: enabled=true" "$TMP/demo.log" || fail "reopen lost the entry"

say "hygiene: no leftover temp dirs, no held processes"
leftovers="$(ls "${TMPDIR:-/tmp}" 2>/dev/null | grep -E "lightamer-display-demo-" | grep -v "^$(basename "$TMP")\$" || true)"
[ -z "$leftovers" ] || fail "leftover temp dirs: $leftovers"

rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
