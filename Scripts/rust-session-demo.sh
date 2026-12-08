#!/bin/bash
# rust-session-demo.sh — B12' wave-one demo: new/verify/backup/restore/dual-open/adopt.
#
# Everything runs in the script's own temp dir with empty placeholder files:
# no user photo library reads, no real Application Support writes (the
# templates override points at the temp dir too). Exits 0 on success.
#
# Steps 1-5 and 7 use the `session`/`template` subcommands (one line each);
# step 6 keeps one `run --file --hold` holder to prove that road still works.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/lightamer-session-demo-XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT
export LIGHTAMER_APP_SUPPORT_DIR="$TMP/app-support"

"$ROOT/Scripts/machine-guard.sh"
(cd "$ROOT" && cargo build -p lightamer-cli --locked -j6)
CLI="$ROOT/target/debug/lightamer-cli"

say() { printf '\n==> %s\n' "$1"; }
fail() { echo "demo: FAIL: $1" >&2; exit 1; }
line() { printf '{"id": "%s", "params": %s}\n' "$1" "$2"; }

say "1. create a session (subcommand)"
"$CLI" session new --name Demo --parent "$TMP" || fail "session new"
find "$TMP/Demo" -mindepth 1 | sort
[ -f "$TMP/Demo/Demo.lmsessiondb" ] || fail "database missing"

say "2. verify it: no findings (subcommand)"
"$CLI" session verify --path "$TMP/Demo" | tee "$TMP/verify.log" || fail "verify run"
grep -q '"count":0' "$TMP/verify.log" || fail "expected zero findings"

say "3. drop an empty placeholder in Capture/"
touch "$TMP/Demo/Capture/placeholder.txt"
[ ! -s "$TMP/Demo/Capture/placeholder.txt" ] || fail "placeholder not empty"

say "4. back up, list it, check the database (subcommand)"
"$CLI" session backup --path "$TMP/Demo" --dest "$TMP/Demo-backup" || fail "backup run"
find "$TMP/Demo-backup" -mindepth 1 | sort
[ -f "$TMP/Demo-backup/Capture/placeholder.txt" ] || fail "placeholder did not travel"
[ "$(sqlite3 "$TMP/Demo-backup/Demo-backup.lmsessiondb" 'PRAGMA integrity_check;')" = "ok" ] \
  || fail "backup database corrupt"

say "5. restore elsewhere, open it, verify (subcommands)"
"$CLI" session restore --backup "$TMP/Demo-backup" --dest "$TMP/Demo-restored" \
  | tee "$TMP/restore.log" || fail "restore run"
grep -q 'session.restore ok' "$TMP/restore.log" || fail "restore not ok"
"$CLI" session verify --path "$TMP/Demo-restored" | tee "$TMP/restore-verify.log" \
  || fail "restored verify run"
grep -q '"count":0' "$TMP/restore-verify.log" || fail "restored session has findings"
[ -f "$TMP/Demo-restored/Capture/placeholder.txt" ] || fail "placeholder lost in restore"

say "6. double open refused; kill the holder; open again"
line "session.open" "{\"path\": \"$TMP/Demo\"}" > "$TMP/hold.jsonl"
"$CLI" run --file "$TMP/hold.jsonl" --hold 20 > "$TMP/hold.log" 2>&1 &
HOLDER=$!
for _ in $(seq 1 300); do
  grep -q "hold: keeping" "$TMP/hold.log" 2>/dev/null && break
  sleep 0.2
done
grep -q "hold: keeping" "$TMP/hold.log" || {
  kill -9 "$HOLDER" 2>/dev/null || true
  wait "$HOLDER" 2>/dev/null || true
  fail "holder never opened"
}
if "$CLI" session open --path "$TMP/Demo" > "$TMP/double.log" 2>&1; then
  kill -9 "$HOLDER" 2>/dev/null || true
  wait "$HOLDER" 2>/dev/null || true
  fail "second open was accepted"
fi
cat "$TMP/double.log"
grep -q "already open" "$TMP/double.log" || fail "refusal names no holder"
grep -q "process" "$TMP/double.log" || fail "refusal names no process"
kill -9 "$HOLDER" 2>/dev/null || true
wait "$HOLDER" 2>/dev/null || true
"$CLI" session open --path "$TMP/Demo" > "$TMP/reopen.log" 2>&1 || fail "reopen after kill"
grep -q "session.open ok" "$TMP/reopen.log" || fail "reopen did not succeed"
echo "reopen after kill: ok"

say "7. adopt an existing folder; originals untouched (subcommand)"
mkdir -p "$TMP/Adopt/sub"
echo "keep me" > "$TMP/Adopt/keep.txt"
echo "data" > "$TMP/Adopt/sub/blob.bin"
sha_before=$(shasum -a 256 "$TMP/Adopt/keep.txt" "$TMP/Adopt/sub/blob.bin")
"$CLI" session open --path "$TMP/Adopt" || fail "adopt run"
sha_after=$(shasum -a 256 "$TMP/Adopt/keep.txt" "$TMP/Adopt/sub/blob.bin")
[ "$sha_before" = "$sha_after" ] || fail "adopt moved original files"
echo "originals unchanged"

say "8. clean up"
rm -rf "$TMP"
trap - EXIT
echo "demo: ALL GREEN"
