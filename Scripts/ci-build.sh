#!/bin/sh
# Builds the Lightamer workspace inside the `lightamer-ci` container on Linux
# (see AGENTS.md "Where the gate runs"). Upload this file to the container
# with Scripts/gate-runner.py, then start it detached:
#   python3 Scripts/gate-runner.py put <tar name> /mnt/lightamer/setup
#   python3 Scripts/gate-runner.py start 'sh /mnt/lightamer/setup/ci-build.sh <tag>'
# The tag names the run: logs, the result file and the process-group file
# land under /mnt/lightamer/setup as <tag>-*.log, <tag>.rc and <tag>.pgid.
#
# Four steps, each timed, stopping at the first failure: a workspace check,
# the same check again (should be a no-op), a check of every target, and the
# test build. The target directory is reused, so the timings read as
# "incremental" unless it was emptied first. The flags are the fixed remote
# ones; do not change them between runs (a change means a full rebuild).
#
# --exclude lightamer-apple only skips that crate's own tests: lightamer-cli's
# default `apple` feature still builds it as a dependency, and it builds
# clean on Linux.
#
# Stopping: the runner starts this script under setsid + nohup; the process
# group holds everything it spawns (cargo, rustc, cc). Stop it with:
#   pkill -TERM -g "$(cat /mnt/lightamer/setup/<tag>.pgid)"
# ("kill -TERM -- -<id>" returns 2 from the runner's exec shell; pkill works.)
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
step() {
  name="$1"
  shift
  start=$(date +%s)
  "$@" > "$OUT/$TAG-$name.log" 2>&1
  rc=$?
  end=$(date +%s)
  echo "$name rc=$rc seconds=$((end - start)) start=$start end=$end" >> "$OUT/$TAG.rc"
  if [ "$rc" -ne 0 ]; then
    echo "STOP after $name $(date '+%F %T')" >> "$OUT/$TAG.rc"
    exit 0
  fi
}
step check cargo check --workspace $EXCL --locked
step noop-check cargo check --workspace $EXCL --locked
step all-targets-check cargo check --workspace $EXCL --all-targets --locked
step test-build cargo test --workspace $EXCL --no-run --locked
echo "DONE $(date '+%F %T')" >> "$OUT/$TAG.rc"
