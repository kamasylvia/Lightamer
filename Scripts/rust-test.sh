#!/bin/bash
# rust-test.sh — 格式检查 + clippy（非增量：增量编译下 clippy 会漏报，HYG-1 观察；-D warnings + 六条不崩溃 lint，自 rust-ci-lite.sh 并入，B12′-a）+ 全工作区测试，并打印测试总数。
# 用法：Scripts/rust-test.sh
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

case "${1:-}" in
  "") ;;
  -h|--help) echo "usage: Scripts/rust-test.sh"; exit 0 ;;
  *) echo "rust-test: ERROR: unknown arg: $1" >&2; echo "usage: Scripts/rust-test.sh" >&2; exit 2 ;;
esac

(cd "$ROOT" && cargo fmt --all --check)
echo "rust-test: fmt OK"
(cd "$ROOT" && CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented)
echo "rust-test: clippy OK"
(cd "$ROOT" && cargo xtask check-oracle-symbols)
echo "rust-test: oracle-symbols OK"

OUT="$(mktemp -t rust-test.XXXXXX)"
trap 'rm -f "$OUT"' EXIT
set +e
(cd "$ROOT" && cargo test --workspace --locked -j6 --no-fail-fast 2>&1 | tee "$OUT")
TEST_STATUS=$?
set -e
TOTAL_PASSED=$(grep -oE '[0-9]+ passed' "$OUT" | awk '{s+=$1} END {print s+0}' || true)
TOTAL_FAILED=$(grep -oE '[0-9]+ failed' "$OUT" | awk '{s+=$1} END {print s+0}' || true)
TOTAL_IGNORED=$(grep -oE '[0-9]+ ignored' "$OUT" | awk '{s+=$1} END {print s+0}' || true)
echo "rust-test: tests total passed=$TOTAL_PASSED failed=$TOTAL_FAILED ignored=$TOTAL_IGNORED"
exit "$TEST_STATUS"
