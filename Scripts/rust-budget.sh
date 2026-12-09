#!/bin/bash
# rust-budget.sh — 量六项并对照门；任一项越门 exit 1。计时类项在机器忙时报 UNRELIABLE 并跳门（见 load_busy）；其中 ③⑤ 两项走 B8-0 计时口径（见 timing_advisory）。
# 用法：Scripts/rust-budget.sh [--cold] [--timing strict|advisory|auto] [--timing-status]
#   --cold 时删 target 后全量量。--timing 覆盖 ③⑤ 的判门模式（strict 强制硬门，advisory 强制只报不拦，auto 默认按机器状态判）。
#   --timing-status 只打印采样到的 swap/load 与判出的模式就退出（零构建，供验证逻辑）。
# 六项：①核心冷构建（≤360s，仅 --cold，排除 lightamer-gpui）
#   ②界面冷构建（≤900s，仅 --cold；在核心冷构建之后量，共享依赖已暖，诚实标注）
#   ③界面重新构建（≤180s：touch 一个 lightamer-gpui 源文件后的增量构建）
#   ④界面发行版二进制体积（≤80MB；--cold 时现编现量，平时有就量、无则 N/A）
#   ⑤cargo check -p lightamer-iop-color（≤40s）
#   ⑥target/ 体积（>24GB 提示回收，>32GB 判失败）。
# A7b 修订：gpui 进来后全工作区冷构建必超 360s，而这条门保的是核心各波的
# 迭代速度，故核心与界面分门（核心门与命令不变，只排除 lightamer-gpui）。
set -u

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

COLD=0
TIMING_MODE="auto"
TIMING_STATUS=0
while [ $# -gt 0 ]; do
  case "$1" in
    --cold) COLD=1; shift ;;
    --timing)
      TIMING_MODE="${2:-}"
      case "$TIMING_MODE" in strict|advisory|auto) ;; *) echo "rust-budget: ERROR: --timing wants strict|advisory|auto, got '$TIMING_MODE'" >&2; exit 2 ;; esac
      shift 2 ;;
    --timing-status) TIMING_STATUS=1; shift ;;
    -h|--help) echo "usage: Scripts/rust-budget.sh [--cold] [--timing strict|advisory|auto] [--timing-status]"; exit 0 ;;
    *) echo "rust-budget: ERROR: unknown arg: $1" >&2; echo "usage: Scripts/rust-budget.sh [--cold] [--timing strict|advisory|auto] [--timing-status]" >&2; exit 2 ;;
  esac
done

# B12′-a 负载门：冷构建项（①②）在机器忙时报 UNRELIABLE 并跳过测量（③⑤ 自
# B8-0 起改走下面的计时口径：恒测量 + 不安静时标 advisory）。
# 阈值：1 分钟平均负载 / CPU 数 > 1.0，或 machine-guard.sh 不通过。
# 理由：人均可运行队列超过核数时，计时量的是争用不是构建（A9 同一步量到过
# 4s/63s/122s/267s，其中 267s 是别人在跑重活时量的，判失败是噪声）。
load_busy() { # load_busy <label>：记负载与守卫；忙则报 UNRELIABLE 并返回 1
  local label="$1" load1 ncpu guard_out guard_code
  load1="$(uptime 2>/dev/null | sed -n -e 's/^.*load averages: *\([0-9][0-9.]*\).*$/\1/p' -e 's/^.*load average: *\([0-9][0-9.]*\).*$/\1/p' | head -n1)"
  case "$load1" in ''|*[!0-9.]*) load1="unknown" ;; esac
  ncpu="$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 4)"
  case "$ncpu" in ''|*[!0-9]*) ncpu=4 ;; esac
  guard_out="$("$SCRIPT_DIR/machine-guard.sh" 2>&1)"; guard_code=$?
  echo "rust-budget: $label load: load1=$load1 ncpu=$ncpu guard_exit=$guard_code guard='$guard_out'"
  if [ "$guard_code" -ne 0 ]; then
    echo "rust-budget: $label = UNRELIABLE (guard refused; see load line) SKIP-GATE"
    return 1
  fi
  if [ "$load1" != "unknown" ] && awk -v l="$load1" -v n="$ncpu" 'BEGIN{ exit !(l/n > 1.0) }'; then
    echo "rust-budget: $label = UNRELIABLE (load1 $load1 on $ncpu cpus) SKIP-GATE"
    return 1
  fi
  return 0
}

FAIL=0
gate() { # gate <name> <value> <limit> <unit>
  if [ "$2" -le "$3" ]; then
    echo "rust-budget: $1 = $2$4 (gate <=$3$4) PASS"
  else
    echo "rust-budget: $1 = $2$4 (gate <=$3$4) FAIL"
    FAIL=1
  fi
}

# B8-0 计时口径（依据 A-36）：③⑤ 两门在测量前采样机器状态；不安静时照常
# 测量打印、行尾标 UNRELIABLE (advisory) 且不计入 overall，安静时维持硬门。
# 不安静 = swap 已用 > TIMING_SWAP_MB 或 load1 > TIMING_LOAD1。阈值可用环境
# 变量覆盖；RUST_BUDGET_FAKE_SWAP_MB / RUST_BUDGET_FAKE_LOAD1 覆盖采样值
# 本身（只供 --timing-status 验证逻辑，正常跑不要设）。
TIMING_SWAP_MB="${RUST_BUDGET_TIMING_SWAP_MB:-2048}"
TIMING_LOAD1="${RUST_BUDGET_TIMING_LOAD1:-2}"
sample_swap_mb() { # 回显 swap 已用 MB 数（整数；采不到回显 unknown）
  if [ -n "${RUST_BUDGET_FAKE_SWAP_MB:-}" ]; then echo "$RUST_BUDGET_FAKE_SWAP_MB"; return; fi
  local used
  used="$(sysctl -n vm.swapusage 2>/dev/null | sed -n 's/^.*used = \([0-9][0-9.]*\)M.*$/\1/p' | head -n1)"
  case "$used" in ''|*[!0-9.]*) echo "unknown"; return ;; esac
  printf '%.0f\n' "$used"
}
sample_load1() { # 回显 1 分钟负载（采不到回显 unknown）
  if [ -n "${RUST_BUDGET_FAKE_LOAD1:-}" ]; then echo "$RUST_BUDGET_FAKE_LOAD1"; return; fi
  local load1
  load1="$(uptime 2>/dev/null | sed -n -e 's/^.*load averages: *\([0-9][0-9.]*\).*$/\1/p' -e 's/^.*load average: *\([0-9][0-9.]*\).*$/\1/p' | head -n1)"
  case "$load1" in ''|*[!0-9.]*) echo "unknown"; return ;; esac
  echo "$load1"
}
# timing_advisory <label>：采样，打印采样行，并把判出的 hard|advisory 存入
# 全局 TIMING_SAMPLE_MODE（strict 强制 hard，advisory 强制 advisory，auto 按
# 阈值判；采不到按安静计，沿 B12′-a 未知不断言的惯例）。
TIMING_SAMPLE_MODE="hard"
timing_advisory() {
  local label="$1" swap load1 mode
  swap="$(sample_swap_mb)"
  load1="$(sample_load1)"
  mode="hard"
  if [ "$TIMING_MODE" = "advisory" ]; then
    mode="advisory"
  elif [ "$TIMING_MODE" != "strict" ]; then
    if [ "$swap" != "unknown" ] && [ "$swap" -gt "$TIMING_SWAP_MB" ]; then mode="advisory"; fi
    if [ "$load1" != "unknown" ] && awk -v l="$load1" -v t="$TIMING_LOAD1" 'BEGIN{ exit !(l > t) }'; then mode="advisory"; fi
  fi
  echo "rust-budget: $label sample: swap_used_mb=$swap load1=$load1 mode=$mode (thresholds swap>${TIMING_SWAP_MB}MB load1>${TIMING_LOAD1})"
  TIMING_SAMPLE_MODE="$mode"
}
timed_gate() { # timed_gate <name> <value> <limit> <unit> <mode>：advisory 只报不拦
  if [ "$5" = "advisory" ]; then
    echo "rust-budget: $1 = $2$4 (gate <=$3$4) UNRELIABLE (advisory)"
  else
    gate "$1" "$2" "$3" "$4"
  fi
}

if [ "$TIMING_STATUS" -eq 1 ]; then
  timing_advisory "timing-status"
  echo "rust-budget: timing-status mode=$TIMING_SAMPLE_MODE (flag --timing $TIMING_MODE)"
  exit 0
fi

# ① 核心冷构建（date +%s 起止戳；删后验 target/ 确已消失，否则判 FAIL。
# A2 注：计时器经 cargo 内置计时 + Compiling 行 + 删除验证三方互证诚实。）
if [ "$COLD" -eq 1 ]; then
  if load_busy "core cold-build"; then
    rm -rf "$ROOT/target"
    if [ -e "$ROOT/target" ]; then
      echo "rust-budget: core cold-build = TARGET-NOT-REMOVED FAIL"
      FAIL=1
    else
      T0=$(date +%s)
      if (cd "$ROOT" && cargo build --workspace --exclude lightamer-gpui --locked -j6); then
        gate "core cold-build (workspace minus lightamer-gpui)" "$(( $(date +%s) - T0 ))" 360 s
      else
        echo "rust-budget: core cold-build = BUILD-FAILED FAIL"
        FAIL=1
      fi
    fi
  fi
else
  echo "rust-budget: core cold-build = SKIP (pass --cold to measure)"
fi

# ② 界面冷构建（仅 --cold；紧随核心冷构建，界面独有依赖是冷的，与核心
# 共享的已暖——行名如实标注，不冒充全冷）。
if [ "$COLD" -eq 1 ]; then
  if load_busy "ui cold-build"; then
    T0=$(date +%s)
    if (cd "$ROOT" && cargo build -p lightamer-gpui --locked -j6); then
      gate "ui cold-build (shared deps warm)" "$(( $(date +%s) - T0 ))" 900 s
    else
      echo "rust-budget: ui cold-build = BUILD-FAILED FAIL"
      FAIL=1
    fi
  fi
else
  echo "rust-budget: ui cold-build = SKIP (pass --cold to measure)"
fi

# ③ 界面重新构建（touch 一个源文件后的增量时间；spike 实测 37–102s）。
# B8-0：恒测量；不安静时只报不拦（timed_gate），构建失败仍是硬 FAIL。
timing_advisory "ui rebuild"
MODE_3="$TIMING_SAMPLE_MODE"
touch "$ROOT/crates/lightamer-gpui/src/lib.rs"
T0=$(date +%s)
if (cd "$ROOT" && cargo build -p lightamer-gpui --locked -j6); then
  timed_gate "ui rebuild (one file touched)" "$(( $(date +%s) - T0 ))" 180 s "$MODE_3"
else
  echo "rust-budget: ui rebuild = BUILD-FAILED FAIL"
  FAIL=1
fi

# ④ 界面发行版二进制体积（--cold 现编现量；平时只量现成的）。
UI_BIN="$ROOT/target/release/lightamer-gpui"
if [ "$COLD" -eq 1 ]; then
  if (cd "$ROOT" && cargo build -p lightamer-gpui --release --locked -j6); then
    BYTES=$(stat -f%z "$UI_BIN")
    gate "release lightamer-gpui bytes" "$BYTES" 83886080 B
  else
    echo "rust-budget: release lightamer-gpui = BUILD-FAILED FAIL"
    FAIL=1
  fi
elif [ -f "$UI_BIN" ]; then
  BYTES=$(stat -f%z "$UI_BIN")
  gate "release lightamer-gpui bytes" "$BYTES" 83886080 B
else
  echo "rust-budget: release lightamer-gpui = N/A (no release binary; pass --cold to build) PASS"
fi

# ⑤ 增量检查（B8-0 口径同 ③）。
timing_advisory "check lightamer-iop-color"
MODE_5="$TIMING_SAMPLE_MODE"
T0=$(date +%s)
if (cd "$ROOT" && cargo check -p lightamer-iop-color --locked -j6); then
  timed_gate "check lightamer-iop-color" "$(( $(date +%s) - T0 ))" 40 s "$MODE_5"
else
  echo "rust-budget: check lightamer-iop-color = CHECK-FAILED FAIL"
  FAIL=1
fi

# ⑥ target/ 体积。两级（2026-12-10 用户裁决「调」）：回收之后仍然需要的活跃集
# 约 19.4GB（debug + release + 测试目标 + 文档），原 20GB 的门只剩零点几 GB 余量，
# 一次依赖升级引起的两个 profile 全量重编就会把它撞红。现在 >24GB 只提示在下个
# 空档跑回收，>32GB 才判失败。回收只走 Scripts/rust-target-gc.sh（它只删过期的
# 构建单元与 incremental 单元，不动活跃集）。
TARGET_WARN_KB=$(( 24 * 1024 * 1024 ))
TARGET_FAIL_KB=$(( 32 * 1024 * 1024 ))
if [ -d "$ROOT/target" ]; then
  KB=$(du -sk "$ROOT/target" | awk '{print $1}')
else
  KB=0
fi
MB=$(( KB / 1024 ))
echo "rust-budget: target/ = ${MB}MB (${KB}KB, warn >24GB, gate <=32GB)"
if [ "$KB" -gt "$TARGET_FAIL_KB" ]; then
  echo "rust-budget: target/ exceeds 32GB: run Scripts/rust-target-gc.sh --delete FAIL"
  FAIL=1
elif [ "$KB" -gt "$TARGET_WARN_KB" ]; then
  echo "rust-budget: target/ above 24GB: run Scripts/rust-target-gc.sh --delete at the next quiet slot WARN"
fi

if [ "$FAIL" -eq 0 ]; then echo "rust-budget: overall PASS"; else echo "rust-budget: overall FAIL"; fi
exit "$FAIL"
