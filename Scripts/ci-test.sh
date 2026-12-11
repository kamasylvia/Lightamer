#!/bin/sh
# Runs the whole test suite inside the `lightamer-ci` container on Linux (see
# AGENTS.md "Where the gate runs"). Upload and start it like ci-build.sh:
#   python3 Scripts/gate-runner.py start 'sh /mnt/lightamer/setup/ci-test.sh <tag>'
#
# This is a measurement run: the oracle comparison gates compare against
# libm bytes that only match on Apple's toolchain, and the darktable-cli
# gates need a binary the container does not have, so failures are expected
# from those two families. The run therefore uses --no-fail-fast and records
# the failing test names next to the totals:
#   <tag>-test.log, <tag>-failed.txt, <tag>.rc   (under /mnt/lightamer/setup)
# Tests marked #[ignore] stay ignored, as in the local suite.
#
# Stopping: the runner starts this script under setsid + nohup; the process
# group holds everything it spawns (cargo and the test binaries). Stop it with:
#   pkill -TERM -g "$(cat /mnt/lightamer/setup/<tag>.pgid)"
set -u
TAG=${1:-run}
ROOT=/mnt/lightamer
SRC=$ROOT/src
OUT=$ROOT/setup
export RUSTUP_HOME=$ROOT/rs/rustup
export CARGO_HOME=$ROOT/rs/cargo
export PATH=$ROOT/rs/cargo/bin:$PATH
export CARGO_TARGET_DIR=$ROOT/target
export CARGO_BUILD_JOBS=3
export CARGO_PROFILE_TEST_DEBUG=0
export CARGO_PROFILE_DEV_DEBUG=0
EXCL="--exclude lightamer-gpui --exclude lightamer-apple"
cd "$SRC" || exit 4
: > "$OUT/$TAG.rc"
ps -o pgid= -p $$ | tr -d " " > "$OUT/$TAG.pgid"
L=$OUT/$TAG-test.log
start=$(date +%s)
cargo test --workspace $EXCL --locked --no-fail-fast > "$L" 2>&1
rc=$?
end=$(date +%s)
echo "test rc=$rc seconds=$((end - start)) start=$start end=$end" >> "$OUT/$TAG.rc"
echo "tests passed=$(grep -oE '[0-9]+ passed' "$L" | awk '{s+=$1} END {print s+0}') failed=$(grep -oE '[0-9]+ failed' "$L" | awk '{s+=$1} END {print s+0}') ignored=$(grep -oE '[0-9]+ ignored' "$L" | awk '{s+=$1} END {print s+0}')" >> "$OUT/$TAG.rc"
grep -E "^test .* \.\.\. FAILED$" "$L" | sed -e "s/^test //" -e "s/ \.\.\. FAILED$//" > "$OUT/$TAG-failed.txt"
echo "failed names listed=$(grep -c "" "$OUT/$TAG-failed.txt")" >> "$OUT/$TAG.rc"
echo "DONE $(date '+%F %T')" >> "$OUT/$TAG.rc"
