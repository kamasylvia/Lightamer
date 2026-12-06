#!/bin/bash
# rust-target-gc.sh — 回收 target/debug 下 cargo 不再使用的构建单元目录与增量编译目录。
# cargo 1.100 每个编译单元一个目录且从不自动回收；B9 一波把 target/ 顶过 20GB 门。
# 用法：Scripts/rust-target-gc.sh                  只报告，零删除（默认）
#       Scripts/rust-target-gc.sh --delete         删除分类出的过期目录
#       Scripts/rust-target-gc.sh --delete --verify  删完重跑同一批命令，断言零重编
#       Scripts/rust-target-gc.sh -h | --help
#
# 四步：① 取活跃集——七组命令全跑一遍（任何一条失败：继续跑完其余，然后中止不删；
#       树不新鲜时这些命令会先补齐缺的单元，这是取活跃集的代价）；② 分类；③ 报告；
#       ④ 仅 --delete 时删，删前再查一次构建锁。
#
# 不变量（自审清单）：只可能删 target/debug/build/<包>/<16 位十六进制>/ 与
# target/debug/incremental/<目录>/；target/release、target/debug 顶层产物、其余一切不动；
# 不做 cargo clean；有进程持有 target/debug/.cargo-build-lock（cargo 在编本仓）不删；
# 取活跃集有任何命令失败不删。
#
# 为什么多三类「活跃」：开发 profile 的 bin 只报 target/debug/<名>、rustdoc 单元只报
# target/doc/<crate>/index.html，单元目录都认不出来。指纹为 bin-<名> 且顶层有同名产物
# 的单元一律保留（同一 bin 在不同特性解析下会有多个单元，内容略异，靠逐字节比较只认得出
# 最近那个）；其余用「out/ 里有与顶层产物逐字节相同的文件」认（先按大小筛再 cmp）；
# rustdoc 用「out/ 为空（只含指纹）」保留（合计 MB 级）。bin 单元全机只有个位数、百 MB 级。
# 增量目录没有账面对应：crate 名取自活跃单元指纹文件名，与 out/ mtime 相差 ≤6s 的 s-* 会话
# 算同一单元——B9 收口手工清（300 活跃 / 450 过期，第二遍零重编）验证过的连法。
set -u

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

CARGO="${CARGO:-cargo}"
DEBUG="$ROOT/target/debug"
BUILD="$DEBUG/build"
INCR="$DEBUG/incremental"
LOCK="$DEBUG/.cargo-build-lock"

DELETE=0
VERIFY=0
for arg in "$@"; do
  case "$arg" in
    --delete) DELETE=1 ;;
    --verify) VERIFY=1 ;;
    -h|--help)
      awk 'NR > 1 { if ($0 !~ /^#/) exit; sub(/^# ?/, ""); print }' "$0"
      exit 0
      ;;
    *)
      echo "rust-target-gc: unknown argument: $arg (see --help)" >&2
      exit 2
      ;;
  esac
done
if [ "$VERIFY" -eq 1 ] && [ "$DELETE" -eq 0 ]; then
  echo "rust-target-gc: --verify requires --delete" >&2
  exit 2
fi

TMP="$(mktemp -d /tmp/rust-target-gc.XXXXXX)" || exit 1
trap 'rm -rf "$TMP"' EXIT

NL=$'\n'
fail() { echo "rust-target-gc: overall FAIL: $*"; exit 1; }

check_lock() {
  [ -e "$LOCK" ] || return 0
  command -v lsof >/dev/null 2>&1 || fail "lsof missing; cannot check $LOCK"
  local pids
  pids="$(lsof -t "$LOCK" 2>/dev/null | tr '\n' ' ')"
  [ -z "$pids" ] || fail "cargo is using this repo's target dir (pids: ${pids% }); refusing to touch target/"
}

# ---- 活跃集 -------------------------------------------------------------------
PHASE=collect
COLLECT_FAILED=0
VERIFY_FAILED=0
run_one() { # run_one <label> <cmd...>
  local label="$1"; shift
  local log="$TMP/$PHASE-$label.log" rc
  echo "rust-target-gc: $PHASE: $label"
  if [ "$PHASE" = collect ]; then
    "$@" >"$TMP/$label.json" 2>"$log"
  else
    "$@" >/dev/null 2>"$log"
  fi
  rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "rust-target-gc: $PHASE: $label FAILED (exit $rc)"
    tail -n 5 "$log" | sed 's/^/rust-target-gc:   /'
    if [ "$PHASE" = collect ]; then COLLECT_FAILED=1; else VERIFY_FAILED=1; fi
  fi
}

run_all() {
  run_one test-workspace "$CARGO" test --workspace --locked -j6 --no-run --message-format=json
  run_one clippy env CARGO_INCREMENTAL=0 "$CARGO" clippy --workspace --all-targets --locked -j6 \
    --message-format=json -- \
    -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used \
    -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented
  run_one build-core "$CARGO" build --workspace --exclude lightamer-gpui --locked -j6 --message-format=json
  run_one build-gpui "$CARGO" build -p lightamer-gpui --locked -j6 --message-format=json
  run_one check-iop "$CARGO" check -p lightamer-iop-color --locked -j6 --message-format=json
  run_one doc env RUSTDOCFLAGS=-Dwarnings "$CARGO" doc --workspace --no-deps --locked --message-format=json
  while IFS= read -r m; do
    [ -n "$m" ] && run_one "test-$m" "$CARGO" test -p "$m" --locked -j6 --no-run --message-format=json
  done < "$TMP/members.txt"
}

check_lock

echo "rust-target-gc: collect: cargo metadata"
if ! "$CARGO" metadata --no-deps --format-version 1 --locked --offline \
     >"$TMP/metadata.json" 2>"$TMP/metadata.log"; then
  tail -n 5 "$TMP/metadata.log" | sed 's/^/rust-target-gc:   /'
  fail "cargo metadata failed; active set incomplete, nothing deleted"
fi
command -v jq >/dev/null 2>&1 || fail "jq missing; cannot list workspace members"
jq -r '.packages[].name' "$TMP/metadata.json" > "$TMP/members.txt" ||
  fail "jq failed on cargo metadata output"
[ -s "$TMP/members.txt" ] || fail "cargo metadata listed no workspace members"

run_all
[ "$COLLECT_FAILED" -eq 0 ] || fail "active-set collection failed; nothing deleted"

grep -h -oE 'target/debug/build/[^/"]+/[0-9a-f]{16}/' "$TMP"/*.json 2>/dev/null |
  sed -E 's#^target/debug/build/##; s#/$##' | sort -u > "$TMP/active.txt"
[ -s "$TMP/active.txt" ] || fail "active set is empty; refusing to classify"

# ---- 分类 ---------------------------------------------------------------------
if [ ! -d "$BUILD" ]; then
  echo "rust-target-gc: target/debug/build absent; nothing to classify"
  echo "rust-target-gc: overall PASS"
  exit 0
fi

find "$BUILD" -mindepth 2 -maxdepth 2 -type d 2>/dev/null |
  sed "s#^$BUILD/##" | sort > "$TMP/units.txt"
find "$BUILD" -mindepth 3 -maxdepth 3 -type d -name out -empty 2>/dev/null |
  sed "s#^$BUILD/##; s#/out\$##" > "$TMP/empty_out.txt"

ACTIVE_STR="$NL$(cat "$TMP/active.txt")$NL"
EMPTY_STR="$NL$(cat "$TMP/empty_out.txt")$NL"
: > "$TMP/kept_all.txt"
: > "$TMP/cand.txt"
KEP_JSON=0
KEP_EMPTY=0
KEP_BIN=0
while IFS= read -r rel; do
  [ -n "$rel" ] || continue
  case "$rel" in
    */*/*) printf '%s\n' "$rel" >> "$TMP/kept_all.txt"; continue ;;
  esac
  case "$ACTIVE_STR" in
    *"$NL$rel$NL"*) KEP_JSON=$((KEP_JSON + 1)); printf '%s\n' "$rel" >> "$TMP/kept_all.txt"; continue ;;
  esac
  case "$EMPTY_STR" in
    *"$NL$rel$NL"*) KEP_EMPTY=$((KEP_EMPTY + 1)); printf '%s\n' "$rel" >> "$TMP/kept_all.txt"; continue ;;
  esac
  if [ ! -e "$BUILD/$rel/out" ]; then
    KEP_EMPTY=$((KEP_EMPTY + 1)); printf '%s\n' "$rel" >> "$TMP/kept_all.txt"; continue
  fi
  for f in "$BUILD/$rel"/fingerprint/bin-*; do
    [ -e "$f" ] || continue
    t=${f##*/}; t=${t#bin-}
    case "$t" in *.json) continue ;; esac
    if [ -f "$DEBUG/$t" ]; then
      KEP_BIN=$((KEP_BIN + 1)); printf '%s\n' "$rel" >> "$TMP/kept_all.txt"
      continue 2
    fi
  done
  printf '%s\n' "$rel" >> "$TMP/cand.txt"
done < "$TMP/units.txt"

# 顶层最终产物（=target/debug 下直接的文件）；按大小索引，候选 out/ 先比大小再 cmp。
find "$DEBUG" -maxdepth 1 -type f -exec stat -f '%z %N' {} + > "$TMP/top_files.txt" 2>/dev/null
[ -s "$TMP/top_files.txt" ] || fail "cannot enumerate target/debug top-level artifacts"
SIZE_SET=" "
while IFS=' ' read -r sz path; do
  [ "$sz" -gt 0 ] || continue
  printf '%s\n' "$path" >> "$TMP/top-$sz"
  case "$SIZE_SET" in *" $sz "*) ;; *) SIZE_SET="$SIZE_SET$sz " ;; esac
done < "$TMP/top_files.txt"
: > "$TMP/copy_keep.txt"
if [ -s "$TMP/cand.txt" ] && [ "$SIZE_SET" != " " ]; then
  CAND_PATHS=()
  while IFS= read -r rel; do CAND_PATHS+=("$BUILD/$rel"); done < "$TMP/cand.txt"
  find "${CAND_PATHS[@]}" -type f -path '*/out/*' -exec stat -f '%z %N' {} + \
    > "$TMP/out_files.txt" 2>/dev/null
  while IFS=' ' read -r sz path; do
    case "$SIZE_SET" in *" $sz "*) ;; *) continue ;; esac
    rest=${path#"$BUILD"/}
    rel=${rest%%/out/*}
    for top in $(cat "$TMP/top-$sz"); do
      if cmp -s "$path" "$top"; then
        printf '%s\n' "$rel" >> "$TMP/copy_keep.txt"
        break
      fi
    done
  done < "$TMP/out_files.txt"
fi
sort -u "$TMP/copy_keep.txt" > "$TMP/copy_keep.sorted"
KEP_COPY=$(wc -l < "$TMP/copy_keep.sorted" | tr -d ' ')
if [ -s "$TMP/copy_keep.sorted" ]; then
  grep -Fxv -f "$TMP/copy_keep.sorted" "$TMP/cand.txt" > "$TMP/stale_units.txt" || true
else
  cp "$TMP/cand.txt" "$TMP/stale_units.txt"
fi
while IFS= read -r rel; do printf '%s\n' "$rel" >> "$TMP/kept_all.txt"; done < "$TMP/copy_keep.sorted"

# 增量目录：crate 名 + 与单元 out/ mtime 相差 ≤6s 的 s-* 会话。
: > "$TMP/unit_times.txt"
while IFS= read -r rel; do
  d="$BUILD/$rel"
  [ -e "$d/out" ] || continue
  mt=$(stat -f %m "$d/out" 2>/dev/null) || continue
  for f in "$d"/fingerprint/*; do
    [ -e "$f" ] || continue
    b=${f##*/}
    case "$b" in
      *.json|invoked.timestamp|dep-*|output-*) continue ;;
      test-integration-test-*) printf '%s %s\n' "${b#test-integration-test-}" "$mt" >> "$TMP/unit_times.txt" ;;
      test-lib-*) printf '%s %s\n' "${b#test-lib-}" "$mt" >> "$TMP/unit_times.txt" ;;
      test-bin-*) printf '%s %s\n' "${b#test-bin-}" "$mt" >> "$TMP/unit_times.txt" ;;
      lib-*) printf '%s %s\n' "${b#lib-}" "$mt" >> "$TMP/unit_times.txt" ;;
      bin-*) printf '%s %s\n' "${b#bin-}" "$mt" >> "$TMP/unit_times.txt" ;;
    esac
  done
done < "$TMP/kept_all.txt"
[ -s "$TMP/unit_times.txt" ] || fail "no active unit timestamps; refusing to classify incremental dirs"

INC_TOTAL=0
INC_ACTIVE=0
: > "$TMP/stale_incr.txt"
for d in "$INCR"/*; do
  [ -d "$d" ] || continue
  INC_TOTAL=$((INC_TOTAL + 1))
  b=${d##*/}
  crate=${b%-*}
  newest=0
  for s in "$d"/s-*; do
    [ -e "$s" ] || continue
    m=$(stat -f %m "$s" 2>/dev/null) || continue
    [ "$m" -gt "$newest" ] && newest=$m
  done
  [ "$newest" -gt 0 ] || newest=$(stat -f %m "$d")
  if awk -v c="$crate" -v t="$newest" '
      $1 == c { d = $2 - t; if (d < 0) d = -d; if (d <= 6) { ok = 1; exit } }
      END { exit(ok ? 0 : 1) }' "$TMP/unit_times.txt"; then
    INC_ACTIVE=$((INC_ACTIVE + 1))
  else
    printf '%s\n' "$b" >> "$TMP/stale_incr.txt"
  fi
done

# ---- 报告 ---------------------------------------------------------------------
UNITS_TOTAL=$(wc -l < "$TMP/units.txt" | tr -d ' ')
STALE_UNITS=$(wc -l < "$TMP/stale_units.txt" | tr -d ' ')
INC_STALE=$(wc -l < "$TMP/stale_incr.txt" | tr -d ' ')

while IFS= read -r rel; do printf '%s\n' "$BUILD/$rel"; done < "$TMP/stale_units.txt" > "$TMP/stale_unit_paths.txt"
while IFS= read -r b; do printf '%s\n' "$INCR/$b"; done < "$TMP/stale_incr.txt" > "$TMP/stale_incr_paths.txt"

sum_du() { # sum_du <file of paths>：输出 KB 整数
  [ -s "$1" ] || { echo 0; return; }
  tr '\n' '\0' < "$1" | xargs -0 du -sk 2>/dev/null | awk '{ s += $1 } END { print s + 0 }'
}
STALE_UNIT_KB=$(sum_du "$TMP/stale_unit_paths.txt")
STALE_INCR_KB=$(sum_du "$TMP/stale_incr_paths.txt")
STALE_KB=$((STALE_UNIT_KB + STALE_INCR_KB))
DEBUG_KB=$(du -sk "$DEBUG" | awk '{ print $1 }')
AFTER_KB=$((DEBUG_KB - STALE_KB))
[ "$AFTER_KB" -ge 0 ] || AFTER_KB=0

echo "rust-target-gc: unit dirs: ${UNITS_TOTAL} total; active ${KEP_JSON} (json) + ${KEP_EMPTY} (fingerprint-only) + ${KEP_BIN} (bin-unit) + ${KEP_COPY} (top-level-copy); stale ${STALE_UNITS} ($((STALE_UNIT_KB / 1024))MB)"
echo "rust-target-gc: incremental: ${INC_TOTAL} total; active ${INC_ACTIVE}; stale ${INC_STALE} ($((STALE_INCR_KB / 1024))MB)"
echo "rust-target-gc: target/debug = $((DEBUG_KB / 1024))MB; after delete ~$((AFTER_KB / 1024))MB ($((STALE_KB / 1024))MB reclaimable)"
if [ "$STALE_UNITS" -gt 0 ]; then
  BY_PKG=$(cut -d/ -f1 "$TMP/stale_units.txt" | sort | uniq -c | sort -rn | head -10 |
    awk '{ printf "%s%s x%s", sep, $2, $1; sep = ", " }')
  echo "rust-target-gc: stale units by package: $BY_PKG"
fi

# ---- 删除 ---------------------------------------------------------------------
guard_unit() { # guard_unit <pkg/hash>
  local rel="$1" hash
  case "$rel" in */*/*|./*|../*|*/..|*/.|.) fail "unsafe unit path: $rel" ;; esac
  hash=${rel#*/}
  case "$hash" in ""|*[!0-9a-f]*) fail "unsafe unit hash: $rel" ;; esac
  [ ${#hash} -eq 16 ] || fail "unsafe unit hash length: $rel"
}
guard_incr() {
  case "$1" in ""|*/*|.|..) fail "unsafe incremental path: $1" ;; esac
}

if [ "$DELETE" -eq 1 ]; then
  check_lock
  if [ "$STALE_UNITS" -eq 0 ] && [ "$INC_STALE" -eq 0 ]; then
    echo "rust-target-gc: nothing to delete"
  else
    DEL=()
    DEL_UNITS=0
    DEL_INCR=0
    while IFS= read -r rel; do
      guard_unit "$rel"
      if [ -d "$BUILD/$rel" ] && [ ! -L "$BUILD/$rel" ]; then
        DEL+=("$BUILD/$rel"); DEL_UNITS=$((DEL_UNITS + 1))
      fi
    done < "$TMP/stale_units.txt"
    while IFS= read -r b; do
      guard_incr "$b"
      if [ -d "$INCR/$b" ] && [ ! -L "$INCR/$b" ]; then
        DEL+=("$INCR/$b"); DEL_INCR=$((DEL_INCR + 1))
      fi
    done < "$TMP/stale_incr.txt"
    echo "rust-target-gc: deleting ${#DEL[@]} directories (${STALE_KB}KB); this can take minutes on a mechanical disk"
    if [ ${#DEL[@]} -gt 0 ]; then
      rm -rf -- "${DEL[@]}" || fail "rm failed"
    fi
    DEBUG_KB=$(du -sk "$DEBUG" | awk '{ print $1 }')
    echo "rust-target-gc: deleted ${DEL_UNITS} unit dirs + ${DEL_INCR} incremental dirs; target/debug = $((DEBUG_KB / 1024))MB"
  fi
else
  echo "rust-target-gc: dry run (no deletion); pass --delete to remove the stale set"
fi

# ---- 验证 ---------------------------------------------------------------------
if [ "$VERIFY" -eq 1 ]; then
  echo "rust-target-gc: verify: re-running the active-set commands"
  PHASE=verify
  run_all
  HITS=$(grep -hE '^[[:space:]]*(Compiling|Checking|Documenting) ' "$TMP"/verify-*.log 2>/dev/null || true)
  if [ -n "$HITS" ]; then
    printf '%s\n' "$HITS" | sed 's/^/rust-target-gc:   /'
    fail "verify: units were rebuilt after GC"
  fi
  [ "$VERIFY_FAILED" -eq 0 ] || fail "verify: an active-set command failed"
  echo "rust-target-gc: verify: no unit rebuilt"
fi

echo "rust-target-gc: overall PASS"
exit 0
