#!/bin/bash
# machine-guard.sh — 重活（xcodebuild / test-direct 全套 / cargo 测试与构建 / GUI 走查）起跑前的机器级守门。
# 根因背景（2026-10-20 LESSONS L0xx-e）：三次 watchdog 重启 = 16GB 机器上并行重活致内存/交换饥饿，
#   系统守护（configd 等）被饿到 60s 无响应 → 用户态 watchdog 杀 GUI 会话 / 内核 watchdog 重启。
# 用法：Scripts/machine-guard.sh [--wait <秒>]   通过=exit 0；不满足=exit 1（--wait 则轮询等到满足或超时 exit 2）
#       Scripts/machine-guard.sh --monitor <秒>  运行时看门狗：随重活伴跑，每 5 秒采一拍（v1.5）。
#       用法：nohup Scripts/machine-guard.sh --monitor 21600 & （随全套/验收轮起停）
#       Scripts/machine-guard.sh --monitor-dry-run <上限 MB>  只采一拍、打印会杀的名单、不杀。
#
# v1.5（2026-12-14，MGD1）：
#   - G1 的重活名单加上 cargo / rustc / rust-test.sh；守卫进程自己的祖先链（$PPID 走到 1）
#     不算重活——否则从 cargo 或测试脚本里调守卫时会永远挡住自己。
#   - 看门狗盯两类进程：旧名字（Lightamer.app 的 GUI 二进制、xctest）任一实例 ≥9GB；
#     Rust 测试二进制（argv0 落在 target/{debug,release}/ 下，shell 脚本取 argv1）自身 RSS
#     加上以它为父进程的 darktable-cli 的 RSS，合计 ≥9GiB → 只 kill 那个测试二进制。
#     别处的 darktable-cli / darktable-bin 永远不碰（可能属于用户自己）。用 argv 而不是
#     ps 的 comm：macOS 对 shell 脚本的 comm 只显示解释器（/bin/sh），argv 才认得出脚本路径，
#     自测因此能用脚本文件当假进程。
#   - --monitor-dry-run 用同一套规则算出名单并打印（不动手），用来验规则本身；上限只作用于
#     Rust 测试二进制，旧名字仍按 9GB 判。
#   - 显示：PASS 行印真实的 swap 已用与 Data 卷可用（旧版这两个显示变量从未赋值）。
#   - memory_pressure 的「System-wide memory free percentage」只当 G2 的下限（≥30%）用，
#     不当起跑线：任何一次重活之后被挤压的页留在压缩器里不回来，它会长期低着，而 vm_stat
#     口径的可用内存没变。Rust 门自己的起跑线在测试里（ashift_gate.rs 走 vm_stat 可用内存）。
#   - 兼容 macOS 自带的 /bin/bash 3.2：无关联数组、无 mapfile、无 ${var,,}。
#   - 看门狗规则在自测里按 WATCH-AWK-BEGIN/END 哨兵原样抽出、喂合成 ps 行核阈值（改规则别删哨兵）。
# 判据（全部满足才放行）：
#   G1 无其它 xcodebuild / test-direct 宿主 / cargo / rustc / Rust 测试脚本 / Lightamer 测试宿主在跑（机器级单重活）
#   G2 系统可用内存 ≥ 30%（memory_pressure 口径，只作下限）
#   G3 = 已撤（v1.3 2026-10-22：静态 swapused 阈值三次校准〔1→4→7G〕仍被地板棘轮〔2.1→6.6→7.5G〕
#      结构性击穿——本机常驻用户进程惰性冷页随使用只增不减，健康态与病态在此指标上不可分。
#      病理判据全权移交：G2〔可用内存≥30%〕+ G4〔Data 卷≥25GB〕+ MEMFAIL 机检 + G1 单重活）
#   G4 Data 卷可用 ≥ 25GB
set -u
WAIT=0; [ "${1:-}" = "--wait" ] && WAIT="${2:-1800}"
WATCH_COUNT=0

# G1 的重活名单：旧 Swift 时代 + Rust 时代。cargo / rustc 要按词首认，避免路径里带这几个字母就中。
HEAVY_RE='xcodebuild|test-direct\.sh|xctest|Lightamer\.app/Contents/MacOS/Lightamer|(^|[ /])cargo( |$)|(^|[ /])rustc( |$)|rust-test\.sh'

ancestor_pids() {
  # 从 $PPID 走到 1：这些 PID 是调用者自己的进程树，不算重活。
  local pid="$PPID" chain=" "
  while [ -n "$pid" ] && [ "$pid" -gt 1 ] 2>/dev/null; do
    chain="$chain$pid "
    pid=$(ps -o ppid= -p "$pid" 2>/dev/null | tr -d ' ')
    case "$pid" in '' | *[!0-9]*) break ;; esac
  done
  printf '%s' "$chain"
}

swap_used_mb() {
  sysctl -n vm.swapusage 2>/dev/null | awk '{for (i = 1; i < NF; i++) if ($i == "used") {v = $(i + 2); gsub(/[^0-9.]/, "", v); printf "%d\n", v; exit}}'
}

check() {
  local fails=()
  local ancestors heavy; ancestors=$(ancestor_pids)
  heavy=$(ps -axo pid=,command= | grep -E "$HEAVY_RE" | grep -v -E "grep|machine-guard|awk -v skip" | awk -v skip="$ancestors" '
    BEGIN { n = split(skip, a, " "); for (i = 1; i <= n; i++) if (a[i] != "") seen[a[i]] = 1 }
    { if (!($1 in seen)) count++ }
    END { print count + 0 }')
  [ "$heavy" -gt 0 ] && fails+=("G1 并发重活进程=$heavy")
  local freepct; freepct=$(memory_pressure 2>/dev/null | awk '/System-wide memory free percentage/{gsub("%","",$NF); print $NF}')
  [ -n "$freepct" ] && [ "$freepct" -lt 30 ] && fails+=("G2 可用内存=${freepct}%<30%")
  # G3 已撤（v1.3）——静态 swapused 非压力指标（见头注）
  local availmb; availmb=$(df -m /System/Volumes/Data 2>/dev/null | awk 'NR==2{print $4}')
  [ -n "$availmb" ] && [ "${availmb}" -lt 25600 ] && fails+=("G4 Data 卷可用=${availmb}MB<25GB")
  if [ ${#fails[@]} -eq 0 ]; then
    local swapmb availgb=; swapmb=$(swap_used_mb)
    [ -n "$availmb" ] && availgb=$((availmb / 1024))
    echo "GUARD PASS (heavy=0 free=${freepct:-?}% swap=${swapmb:-?}M disk=${availgb:-?}GB)"
    return 0
  fi
  echo "GUARD BLOCK: ${fails[*]}"; return 1
}

# 一拍扫描。mode=kill 动手，mode=dry 只打印；命中数累加进 WATCH_COUNT。
# Rust 测试二进制的判据 = argv0（shell 跑脚本时 argv1）落在 target/{debug,release}/；
# 树 = 自身 RSS + 直接子进程里的 darktable-cli。旧名字按自身 RSS ≥9GB。
watch_sample() {
  local mode="$1" limit_kb="$2" pid mb kids
  while read -r pid mb kids; do
    [ -n "${pid:-}" ] || continue
    if [ "$mode" = "dry" ]; then
      echo "DRY-RUN would kill: pid=$pid tree_mb=$mb children=$kids"
    else
      echo "RSS-KILL: pid=$pid tree_mb=$mb children=$kids ($(date '+%H:%M:%S'))"
      kill -9 "$pid" 2>/dev/null
    fi
    WATCH_COUNT=$((WATCH_COUNT + 1))
  done < <(ps -axo pid=,ppid=,rss=,command= | awk -v limit="$limit_kb" '
    # WATCH-AWK-BEGIN — 自测按这两个哨兵把规则原样抽出来喂合成 ps 行（改规则别删）。
    function argv0(line,   w) { split(line, w, /[[:space:]]+/); return w[1] }
    function argv1(line,   w) { split(line, w, /[[:space:]]+/); return w[2] }
    function base(path,   b) { b = path; sub(/.*\//, "", b); return b }
    function is_shell(path) { return base(path) == "sh" || base(path) == "bash" || base(path) == "zsh" || base(path) == "dash" }
    {
      pid = $1; ppid = $2; rss = $3
      line = $0
      sub(/^[[:space:]]*[0-9]+[[:space:]]+[0-9]+[[:space:]]+[0-9?]+[[:space:]]+/, "", line)
      command[pid] = line; parent[pid] = ppid
      mem[pid] = (rss ~ /^[0-9]+$/) ? rss : 0
      order[++n] = pid
    }
    END {
      for (i = 1; i <= n; i++) {
        p = order[i]
        if (command[p] ~ /machine-guard/) continue
        a0 = argv0(command[p])
        target = is_shell(a0) ? argv1(command[p]) : a0
        if (target ~ /(^|\/)target\/(debug|release)\// && base(target) != "darktable-cli" && base(target) != "darktable-bin") {
          tree = mem[p]; kids = 0
          for (j = 1; j <= n; j++) {
            q = order[j]
            if (parent[q] != p) continue
            c0 = argv0(command[q])
            ctarget = is_shell(c0) ? argv1(command[q]) : c0
            if (ctarget ~ /darktable-cli/) { tree += mem[q]; kids++ }
          }
          if (tree >= limit) print p, int(tree / 1024), kids
        } else if (a0 ~ /Lightamer\.app\/Contents\/MacOS\/Lightamer/ || base(a0) == "xctest") {
          if (mem[p] >= 9216 * 1024) print p, int(mem[p] / 1024), 0
        }
      }
    }
    # WATCH-AWK-END
    ')
}

monitor_loop() {
  local deadline=$(( $(date +%s) + WAIT ))
  echo "RSS-MONITOR start ceiling=9GB ($(date '+%H:%M:%S'))"
  while [ "$(date +%s)" -lt "$deadline" ]; do
    watch_sample kill 9437184
    sleep 5
  done
  echo "RSS-MONITOR exit ($(( WAIT / 60 ))min)"
}

case "${1:-}" in
  --monitor) WAIT="${2:-21600}"; monitor_loop; exit 0 ;;
  --monitor-dry-run)
    LIMIT_MB="${2:-1}"
    case "$LIMIT_MB" in '' | *[!0-9]*) echo "usage: Scripts/machine-guard.sh --monitor-dry-run <limit MB>" >&2; exit 2 ;; esac
    watch_sample dry $(( LIMIT_MB * 1024 ))
    echo "dry-run: would kill $WATCH_COUNT test binaries"
    exit 0
    ;;
esac

if [ "$WAIT" -eq 0 ]; then check; exit $?; fi
deadline=$(( $(date +%s) + WAIT ))
while ! check; do
  [ "$(date +%s)" -ge "$deadline" ] && { echo "GUARD TIMEOUT after ${WAIT}s"; exit 2; }
  sleep 30
done
exit 0
