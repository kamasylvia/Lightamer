#!/usr/bin/env bash
# check-local-paths.sh — reject machine-local absolute paths in tracked text files.
#
# Why: this repository is public. A path that only exists on one machine (an
# external volume name, a home-directory user name, a Darwin per-user temp or
# cache id) must not appear in a tracked file. Write a placeholder instead;
# the real locations live in the untracked .work/local-paths.toml (listed in
# .gitignore). Rule source: AGENTS.md, Conventions "跟踪文件里不写本机绝对路径".
#
# What counts as a hit:
#   * /Volumes/<name>  unless <name> is X, X2 or Field, or a placeholder such
#     as <disk> / * / ... (the name strips to empty or starts with <).
#   * /Users/<name>    unless <name> is someone, username, Shared (the
#     standard macOS shared folder) or USER (anonymised sample output).
#   * [private/]var/folders/<xx>/<id>/ with a real-looking id (8+ chars),
#     with or without the leading slash (shell error messages drop it);
#     <id> and ... placeholders are not hits.
#   * /System/Volumes/... is a system mount and never a hit.
#
# To fix a hit, use the matching placeholder from .work/local-paths.toml.
# Only a file whose tracked content must keep the real path to work belongs
# in Scripts/local-paths-allow.txt, with the reason written above the entry.
#
# Output: one "file:line:content" line per hit, with the volume name, user
# name and Darwin id blanked to <volume> / <user> / <xx>/<id>, so CI logs and
# pasted reports stay free of the real path. Last line:
#   check-local-paths: N hit(s) in M file(s)
# Exit 0 when N = 0, exit 1 on hits, exit 2 when the check cannot run.
#
# Scope: the tracked text files git grep searches (binary files are skipped
# with -I). Shortcut: a file whose own path contains ":" is not supported —
# rename it or allow it.
#
# Usage: Scripts/check-local-paths.sh   (from anywhere inside the repository)
set -u

root=$(git rev-parse --show-toplevel 2>/dev/null) || {
  echo "check-local-paths: not inside a git repository" >&2
  exit 2
}
allow="$root/Scripts/local-paths-allow.txt"
prog=$(mktemp "${TMPDIR:-/tmp}/check-local-paths.XXXXXX") || exit 2
raw=$(mktemp "${TMPDIR:-/tmp}/check-local-paths.XXXXXX") || exit 2
trap 'rm -f "$prog" "$raw"' EXIT

cat > "$prog" <<'AWK'
BEGIN {
  while ((getline l < allowfile) > 0) {
    if (l ~ /^[[:space:]]*#/ || l ~ /^[[:space:]]*$/) continue
    sub(/[[:space:]]+$/, "", l)
    if (l != "") allow[l] = 1
  }
}
{
  i = index($0, ":")
  if (i == 0) next
  file = substr($0, 1, i - 1)
  rest = substr($0, i + 1)
  j = index(rest, ":")
  if (j == 0) next
  line = substr(rest, 1, j - 1)
  content = substr(rest, j + 1)
  if (file in allow) next

  bad = 0

  # /Volumes/<name>, skipping /System/Volumes/...
  s = content; off = 0
  while ((k = index(s, "/Volumes/")) > 0) {
    abs = off + k
    pre = (abs > 7) ? substr(content, abs - 7, 7) : substr(content, 1, abs - 1)
    name = substr(content, abs + 9)
    n = 0
    while (n < length(name) && substr(name, n + 1, 1) ~ /[A-Za-z0-9._ -]/) n++
    name = substr(name, 1, n)
    sub(/[ .]+$/, "", name)
    if (name != "" && name != "X" && name != "X2" && name != "Field" && pre != "/System") bad = 1
    s = substr(s, k + 9)
    off = abs + 8
  }

  # /Users/<name>
  s = content; off = 0
  while ((k = index(s, "/Users/")) > 0) {
    abs = off + k
    name = substr(content, abs + 7)
    n = 0
    while (n < length(name) && substr(name, n + 1, 1) ~ /[A-Za-z0-9._-]/) n++
    name = substr(name, 1, n)
    if (name != "" && name != "someone" && name != "username" && name != "Shared" && name != "USER") bad = 1
    s = substr(s, k + 7)
    off = abs + 6
  }

  # [private/]var/folders/<xx>/<id>/ with a real-looking id, with or without
  # the leading slash (shell error messages drop it).
  s = content; off = 0
  while ((k = index(s, "var/folders/")) > 0) {
    abs = off + k
    rest2 = substr(content, abs + 12)
    q = index(rest2, "/")
    if (q > 0) {
      c1 = substr(rest2, 1, q - 1)
      rest3 = substr(rest2, q + 1)
      q2 = index(rest3, "/")
      c2 = (q2 > 0) ? substr(rest3, 1, q2 - 1) : rest3
      if (length(c1) >= 1 && length(c1) <= 4 && length(c2) >= 8 && c2 ~ /^[A-Za-z0-9_-]+$/) bad = 1
    }
    s = substr(s, k + 12)
    off = abs + 11
  }

  if (!bad) next

  out = content
  gsub(/\/Volumes\/[A-Za-z0-9._ -]+/, "/Volumes/<volume>", out)
  gsub(/\/Users\/[A-Za-z0-9._-]+/, "/Users/<user>", out)
  gsub(/(\/private)?\/?var\/folders\/[^\/[:space:]]+\/[^\/[:space:]]+/, "/var/folders/<xx>/<id>", out)
  print file ":" line ":" out
  hits++
  files[file] = 1
}
END {
  for (f in files) m++
  printf "check-local-paths: %d hit(s) in %d file(s)\n", hits, m
  exit (hits > 0) ? 1 : 0
}
AWK

git -C "$root" grep -n -I -E '(/Volumes/|/Users/|var/folders/)' -- . > "$raw"
st=$?
case $st in
  0 | 1) ;;
  *)
    echo "check-local-paths: git grep failed (exit $st)" >&2
    exit 2
    ;;
esac

awk -v allowfile="$allow" -f "$prog" "$raw"
