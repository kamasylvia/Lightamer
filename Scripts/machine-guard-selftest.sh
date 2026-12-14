#!/bin/bash
# machine-guard-selftest.sh — Scripts/machine-guard.sh 的自测。
#
# 用临时目录里的脚本文件当假进程（在 macOS 上复制系统二进制到别处再运行不可靠）：
#   * <tmp>/target/release/dummy-gate：启动 <tmp>/bin/darktable-cli 作子进程，再自己 sleep；
#   * <tmp>/bin/darktable-cli 另起一个不是 dummy-gate 子进程的实例（模拟用户自己的进程）。
# 验三件事：dry-run 的名单认得出 Rust 测试二进制（children=1）且不含独立的 darktable-cli、
# 不杀任何进程；G1 认得出名叫 cargo 的进程，它退出后守卫放行且 PASS 行的 swap/disk 是真读数。
#
# 只清自己建的临时目录与自己起的进程。用法：bash Scripts/machine-guard-selftest.sh
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GUARD="$ROOT/Scripts/machine-guard.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/mgd1-guard-selftest.XXXXXX") || exit 2
pids=""
FAILS=0

cleanup() {
  for p in $pids; do
    kill -9 "$p" 2>/dev/null
    disown "$p" 2>/dev/null
    wait "$p" 2>/dev/null
  done
  rm -rf "$tmp"
}
trap cleanup EXIT

ok() { echo "PASS: $1"; }
bad() { echo "FAIL: $1"; FAILS=$((FAILS + 1)); }

mkdir -p "$tmp/target/release" "$tmp/bin"
cat > "$tmp/target/release/dummy-gate" <<'EOF'
#!/bin/sh
"$1" &
echo $! > "$2"
sleep 60
EOF
cat > "$tmp/bin/darktable-cli" <<'EOF'
#!/bin/sh
sleep 60
EOF
chmod +x "$tmp/target/release/dummy-gate" "$tmp/bin/darktable-cli"

"$tmp/target/release/dummy-gate" "$tmp/bin/darktable-cli" "$tmp/child.pid" &
dummy=$!
pids="$pids $dummy"
"$tmp/bin/darktable-cli" &
indep=$!
pids="$pids $indep"
sleep 1
child=""
[ -f "$tmp/child.pid" ] && child=$(cat "$tmp/child.pid")
[ -n "$child" ] && pids="$pids $child"

out=$("$BASH" "$GUARD" --monitor-dry-run 1 2>&1)
code=$?
if [ "$code" -ne 0 ]; then
  bad "--monitor-dry-run exits $code, expected 0"
elif printf '%s\n' "$out" | grep -Eq "DRY-RUN would kill: pid=$dummy tree_mb=[0-9]+ children=1"; then
  ok "dry-run lists dummy-gate as pid=$dummy with children=1"
else
  bad "dry-run does not list dummy-gate (pid=$dummy) with children=1; output: $out"
fi
if printf '%s\n' "$out" | grep -Eq "pid=$indep([^0-9]|$)"; then
  bad "dry-run lists the independent darktable-cli (pid=$indep)"
else
  ok "dry-run does not list the independent darktable-cli (pid=$indep)"
fi
if kill -0 "$dummy" 2>/dev/null && kill -0 "$indep" 2>/dev/null; then
  ok "dry-run killed nothing"
else
  bad "dry-run killed a process it only listed"
fi
if printf '%s\n' "$out" | tail -1 | grep -Eq '^dry-run: would kill [0-9]+ test binaries$'; then
  ok "dry-run footer: $(printf '%s\n' "$out" | tail -1)"
else
  bad "dry-run footer malformed: $(printf '%s\n' "$out" | tail -1)"
fi

# 祖先链：从名为 cargo 的进程里调守卫，它不算重活（否则永远挡住自己）。
cat > "$tmp/cargo" <<EOF
#!/bin/sh
"$BASH" "$GUARD"
EOF
chmod +x "$tmp/cargo"
ancestor=$("$tmp/cargo" 2>&1)
code=$?
if [ "$code" -eq 0 ] && printf '%s\n' "$ancestor" | grep -q 'GUARD PASS'; then
  ok "a cargo ancestor of the guard is not counted as heavy: $ancestor"
else
  bad "a cargo ancestor of the guard was counted as heavy (exit $code): $ancestor"
fi

cat > "$tmp/cargo" <<'EOF'
#!/bin/sh
sleep 30
EOF
chmod +x "$tmp/cargo"
"$tmp/cargo" &
cargo_pid=$!
pids="$pids $cargo_pid"
sleep 1
blocked=$("$BASH" "$GUARD" 2>&1)
code=$?
kill -9 "$cargo_pid" 2>/dev/null
wait "$cargo_pid" 2>/dev/null
if [ "$code" -eq 1 ] && printf '%s\n' "$blocked" | grep -q 'GUARD BLOCK' && printf '%s\n' "$blocked" | grep -q 'G1'; then
  ok "a process named cargo blocks the guard on G1: $blocked"
else
  bad "cargo did not block the guard (exit $code): $blocked"
fi

sleep 1
passed=$("$BASH" "$GUARD" 2>&1)
code=$?
if [ "$code" -eq 0 ] && printf '%s\n' "$passed" | grep -q 'GUARD PASS'; then
  ok "guard passes once cargo is gone: $passed"
else
  bad "guard does not pass after cargo exits (exit $code): $passed"
fi
if printf '%s\n' "$passed" | grep -q 'swap=?'; then
  bad "PASS line still prints swap=?"
else
  ok "PASS line prints a real swap reading"
fi
if printf '%s\n' "$passed" | grep -q 'disk=?'; then
  bad "PASS line still prints disk=?"
else
  ok "PASS line prints a real disk reading"
fi

if [ "$FAILS" -eq 0 ]; then
  echo "selftest: all checks passed"
  exit 0
fi
echo "selftest: $FAILS check(s) failed"
exit 1
