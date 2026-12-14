# MGD1 报告 — 守卫看见 Rust 时代的进程，61 MP 引擎门换成可用内存口径

## §0 摘要

本 lane 做三件事：

1. **§5 PATH-1 漏网（refs #46）**：`Scripts/check-local-paths.sh` 的粗筛、分类器与打码 gsub 都改成「`var/folders/<xx>/<id>/` 带不带前导斜杠都算」；修掉 `.work/gsd/phases/m9-4-smallpool/all-runs/m1p-fix-app.log:3` 里那一段 Darwin 用户临时目录（换成 `$TMPDIR/…`，行数不变）。
2. **守卫 v1.5（refs #49）**：`Scripts/machine-guard.sh` 的 G1 加上 `cargo` / `rustc` / `rust-test.sh` 并排除调用者自己的祖先链；`--monitor` 改 5 秒一拍，Rust 测试二进制按「自身 RSS + 直接子 `darktable-cli` ≥9 GiB」只杀测试二进制；新增 `--monitor-dry-run <上限 MB>`；PASS 行印真实的 swap 与 Data 卷读数。新增 `Scripts/machine-guard-selftest.sh`。
3. **61 MP 引擎门的内存线（refs #49）**：`apps/lightamer-cli/tests/ashift_gate.rs` 的 `GATE_FREE_PERCENT_MIN`（`memory_pressure` 空闲百分比）换成 `GATE_AVAIL_GIB_MIN = 5.0`（`vm_stat` 可用内存）；五条 `#[ignore]` 字符串与三处文档同步。

提交（按顺序）：

|提交|内容|尾注|
|---|---|---|
|`d72c625a`|check-local-paths 不带斜杠也认 + 日志那一行|`refs #46`|
|`50b1f0e8`|machine-guard v1.5 + 自测|`refs #49`|
|`8acf6d18`|61 MP 引擎门可用内存口径 + 三处文档|`refs #49`|
|`70fe9761`|自审修复：旧名字阈值 9 MiB → 9 GiB、target 内 darktable-cli 排除、自测规则级用例与清理|`refs #49`|
|`c6ed8c30`|二轮自审 minor：自测的 fake cargo 也走 kill_tree；ORACLE §12 第 5 条的 40% 旧口径同步|`refs #49`|

## §1 改了什么（逐文件）

- `Scripts/check-local-paths.sh`：粗筛 `git grep -E` 的 `/var/folders/` 改成 `var/folders/`；awk 分类器从 `index(s, "/var/folders/")` 改成 `index(s, "var/folders/")`（消费长度 13→12，偏移同步 `+12`→`+11`）；打码 `gsub` 的 `/var/folders/` 一段前面加可选斜杠 `\/?`；头注释判据同步（「with or without the leading slash」）。
- `.work/gsd/phases/m9-4-smallpool/all-runs/m1p-fix-app.log`：第 3 行里 `var/folders/<xx>/<id>/T/` 那一段换成 `$TMPDIR/`。行数 16 → 16。
- `Scripts/machine-guard.sh`（v1.5）：
  - G1 名单加上 `cargo` / `rustc`（按词首 `[ /]cargo( |$)`，避免路径里带这几个字母就中）与 `rust-test.sh`。
  - G1 排除守卫自己的祖先链：`ancestor_pids()` 从 `$PPID` 走到 1，awk 把这串 PID 从重活计数里剔掉——从 `cargo` 或测试脚本里调守卫不会挡住自己。
  - `--monitor` 每 5 秒一拍（原 60 秒）。旧名字（`Lightamer.app/Contents/MacOS/Lightamer`、`xctest`）任一实例 ≥9 GB → `kill -9`；Rust 测试二进制（argv0 在 `target/{debug,release}/` 下，shell 跑脚本时取 argv1）自身 RSS 加上以它为父进程的 `darktable-cli` 的 RSS，合计 ≥9437184 KB → 只 `kill -9` 那个测试二进制。别处的 `darktable-cli` / `darktable-bin` 不进名单。动手时写 `RSS-KILL: pid=<pid> tree_mb=<mb> children=<n> (<时间>)`，不动手不打印。
  - 规则级回归：`watch_sample` 的 awk 规则用 `# WATCH-AWK-BEGIN` / `# WATCH-AWK-END` 哨兵包住，自测原样抽出、喂合成 ps 行核阈值。旧名字阈值 `9216 * 1024`（KiB）（见 §2.8 的自审修复）；`darktable-cli` / `darktable-bin` 即使自己住在 `target/{debug,release}/` 下也不进测试二进制分支。
  - `--monitor-dry-run <上限 MB>`：同一套规则采一拍、打印 `DRY-RUN would kill: …`、末行 `dry-run: would kill N test binaries`、exit 0；上限只作用于 Rust 测试二进制，旧名字仍按 9 GB 判。
  - PASS 行印真实读数：`swap=<vm.swapusage 已用 MB>M`、`disk=<availmb/1024>GB`。G2（`memory_pressure` 空闲 ≥30%）与 G4（Data ≥25 GB）的判据与阈值不变。
  - 头注释更新：v1.5 的改动、G1 新名单与祖先链、看门狗盯谁（为什么用 argv 不用 `ps` 的 comm：macOS 对 shell 脚本的 comm 只显示 `/bin/sh`）、dry-run 用途、`memory_pressure` 空闲百分比只当 G2 下限不当线的三行理由；明确兼容 `/bin/bash` 3.2。
- `Scripts/machine-guard-selftest.sh`（新）：`<tmp>/target/release/dummy-gate`（脚本，启动一个子 `<tmp>/bin/darktable-cli`，再自己 sleep）、一个不是它子进程的 `<tmp>/bin/darktable-cli`、一个名叫 `<tmp>/cargo` 的脚本。验：规则级合成 ps 行（97 MB 的 Lightamer.app 不进名单、9277 MB 的进；target 本地与散落的 darktable-cli 都不进；测试二进制 + 子 darktable-cli 合计 `children=1`；shell 脚本取 argv1）；dry-run 名单里有 dummy-gate（`children=1`）且没有独立的 darktable-cli、dry-run 不杀；`cargo` 祖先不算重活；`cargo` 进程挡住 G1（`GUARD BLOCK` + G1），它退出后 `GUARD PASS` 且 `swap=` / `disk=` 不是 `?`。共 14 项，每项打 `PASS` / `FAIL`，全过 exit 0；清理用 `kill_tree` 只打自己起的进程树（先清后代，`disown` 抑制 job 通知）与自己建的临时目录。
- `apps/lightamer-cli/tests/ashift_gate.rs`（只动内存线那几处）：
  - `GATE_FREE_PERCENT_MIN: u32 = 55` → `GATE_AVAIL_GIB_MIN: f64 = 5.0`；`GATE_SWAP_USED_MB_MAX` 不变。文档注释写实测依据（5.67 GiB `…_61mp_chain_matches_probe`、6.10 GiB `ashift_engine_export_61mp_matches_probe`、12-10 的 5091 MB、地板 5.04–5.30 GiB、约 1.1 GiB 由压缩与交换吸收、未在最低占用下量过）与为什么不再用空闲百分比（重活后压缩器页不回来，3.8 GiB 的 22 MP 门把它从 64% 压到 41–50%，可用内存没变）。
  - `memory_reading() -> (Option<f64>, Option<f64>)`：第一个值 = `vm_stat` 的 `Pages free` + `Pages inactive` + `Pages speculative`，各去掉句点求和 × 16384 ÷ 1073741824；第二个仍是 `vm.swapusage` 已用 MB。
  - `describe_memory` 印 `avail=<x.xx>GiB swap_used=<x.xx>MiB`；`memory_line_open(avail, swap)` 两个读数缺一个都算关。
  - 调用点两处的局部变量 `free` → `avail`；五条 `#[ignore]` 字符串：三道基线门写 `the runner's 61 MP line (available memory >= 4.5 GiB, swap used < 8.5 GB)`，两道引擎门写 `(available memory >= 5.0 GiB, swap used < 8.5 GB)`；`// 61 MP compound gates` 分节注释同步。
- `apps/lightamer-cli/README.md`：ASH61 引擎门那一行补上「按 61 MP 内存线（`vm_stat` 可用内存 ≥5.0 GiB、swap 已用 <8.5 GB）择机跑」。
- `docs/ORACLE-BASELINE.md` §12 第 6 条：`memory_pressure` 空闲 ≥55% → `vm_stat` 可用内存 ≥5.0 GiB。§12 第 5 条（三道基线门）的旧「空闲 ≥40%」也一并换成 runner 的 61 MP 线（`vm_stat` 可用内存 ≥4.5 GiB）——二轮自审指出的同批残留。
- `AGENTS.md`「Where the gate runs」本机线条目末尾那一句：把「`ashift_gate.rs` 里门自带的线……SKIPPED below memory line」整段换成「`ashift_gate.rs` 里门自带的线自 MGD1 起也是可用内存口径（`GATE_AVAIL_GIB_MIN = 5.0`）」。

## §2 读数

### 2.1 守卫自测（最后一次，`bash Scripts/machine-guard-selftest.sh`）

```
PASS: dry-run lists dummy-gate as pid=44217 with children=1
PASS: dry-run does not list the independent darktable-cli (pid=44218)
PASS: dry-run killed nothing
PASS: dry-run footer: dry-run: would kill 1 test binaries
PASS: a cargo ancestor of the guard is not counted as heavy: GUARD PASS (heavy=0 free=65% swap=6102M disk=27GB)
PASS: a 97 MB Lightamer.app instance is not listed
PASS: a 9277 MB Lightamer.app instance is listed
PASS: darktable-cli processes outside the tree are not listed
PASS: a test binary plus its darktable-cli child is summed (children=1)
PASS: a shell-run script takes argv1 as the binary path
PASS: a process named cargo blocks the guard on G1: GUARD BLOCK: G1 并发重活进程=1
PASS: guard passes once cargo is gone: GUARD PASS (heavy=0 free=65% swap=6102M disk=27GB)
PASS: PASS line prints a real swap reading
PASS: PASS line prints a real disk reading
selftest: all checks passed
```

同一份自测在 `/bin/bash`（3.2.57）下也全过；`bash -n` 两个脚本都干净。pid 每次不同。

### 2.2 静态检查与常跑测试（修改后最后一次）

- `CI=1 cargo fmt --all --check`：通过。
- 工作区 clippy（`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented`）：通过（第一轮抓到 `redundant_closure_for_method_calls`，改成 `char::is_ascii_digit` 后绿）。
- `CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-cli --no-deps --locked`：通过。
- `CI=1 cargo test -p lightamer-cli --test ashift_gate --locked`：`1 passed; 0 failed; 8 ignored`（唯一非忽略的会话库往返）。
- `Scripts/check-local-paths.sh`：`0 hit(s) in 0 file(s)`，exit 0。

### 2.3 门内线的反向对照（§2.2）

把 `GATE_AVAIL_GIB_MIN` 临时改成 `1000.0`，跑 `ashift_engine_export_61mp_matches_probe`（debug）：原文行

```
ashift-gate: 61mp-engine memory line before (avail=5.99 GiB swap_used=6142.75 MiB)
ashift-gate: SKIPPED below memory line (avail=5.99 GiB swap_used=6142.75 MiB)
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out
```

说明：线关时测试函数按设计直接 `return`（注释「never run a 61 MP render blind」），所以测试 harness 报 `ok`，实际一次 61 MP 渲染都没发生——「失败」指的是门没跑，不是 assertion 红。还原后 `git hash-object` 与改动前记录的哈希相同（`RESTORED`），提交后 `git hash-object` 与 `git rev-parse HEAD:apps/lightamer-cli/tests/ashift_gate.rs` 相同（`RESTORED-AT-HEAD`）。

### 2.4 正向一遍（§2.4，两道引擎门里的第一道，至多一遍）

起跑条件：可用内存 6.40 GiB（≥5.0）、swap 已用 6142.75 MB（<8500）、`Scripts/machine-guard.sh` 通过（`GUARD PASS (heavy=0 free=76% swap=6142M disk=27GB)`）。`defaults export org.darktable` 前后两次逐字节相同（`cmp` 无输出）。

```
ashift-gate: 61mp-engine memory line before (avail=5.94 GiB swap_used=6142.75 MiB)
ashift-gate: 61mp-engine engine export took 10.5 s, probe took 9.6 s (total 20.2 s)
ashift-gate: 61mp-engine memory line after (avail=4.58 GiB swap_used=6134.75 MiB)
ashift-gate: 61mp-engine engine == probe at 9888x6867
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out
```

这是这两道引擎门第一次在新线下实跑：起跑 5.94 GiB（比 5.0 GiB 线只高 0.94 GiB，接近地板 5.04–5.30 GiB），20.2 秒逐字节相等；跑完可用内存掉到 4.58 GiB（门自己吃掉约 1.4 GiB）。第二道 `…_chain_matches_probe` 与它共用 `run_engine_61mp_gate`，本 lane 没有单独再跑（「各至多一遍」，不要求）。

### 2.5 PATH-1 漏网的反向对照（§5）

修 `check-local-paths.sh` 之后、修日志之前跑门：exit 1，只有一命中（打码原文）：

```
.work/gsd/phases/m9-4-smallpool/all-runs/m1p-fix-app.log:3:<repo>/Tests/LightamerTests/SmallPoolUITests.swift:205: error: -[LightamerTestsApp.SmallPoolUITests testFinderDoorsResolveAllThreePathKindsBeforeReveal] : XCTAssertTrue failed - kind 1 (/var/folders/<xx>/<id>/T/m94-finder-resolve-…/abs-DSC00012.ARW) must resolve and reveal
check-local-paths: 1 hit(s) in 1 file(s)
```

修日志（`$TMPDIR/…`，行数 16 → 16）后再跑：`0 hit(s) in 0 file(s)`，exit 0。

### 2.6 残留说法

`grep -rn 'GATE_FREE_PERCENT_MIN\|free >= *55\|free >=55\|free >=40\|free >= 40' apps docs AGENTS.md`：零命中（exit 1）。

### 2.7 ohmyrust 只读扫描（经分发器）

`node ~/.agents/skills/ohmyrust/scripts/ohmyrust.mjs audit --cwd . --json`：407 文件、380 error / 309 warning（全仓既有代码与 `.work/` 里的 spike 源占绝大多数，本仓约定与它的规则不匹配的已知情况）。本 lane 触达的 `apps/lightamer-cli/tests/ashift_gate.rs` 只有 1 条：`:82` 的 `ALLOW_WITHOUT_REASON`——既有代码，不在本 lane 允许改动的范围内，未动。

### 2.8 只读自审（omp）

第一轮（只读 omp 实例，审三笔提交与上面读数）结论 **FAIL / 1 error + 2 minor**：

- **error**：`Scripts/machine-guard.sh` 的旧名字分支把 KiB 的 RSS 直接与 MB 常数 `9216` 比——实际阈值 9 MiB，任何活着的 GUI 实例都会在 `--monitor` 第一拍被 `kill -9`。自测当时只造了 `target/release` 假进程，没盖旧名字分支。
- **minor**：`target/{debug,release}/` 下自带的 `darktable-cli` 会被第一分支当测试二进制；自测退出后 3 个 `sleep 60` 孙进程会成孤儿（最多一分钟）。

三条都在 `70fe9761` 修掉：阈值改 `9216 * 1024`；第一分支排除 basename 为 `darktable-cli` / `darktable-bin` 的 argv0；自测清理改 `kill_tree`（先清后代），并新增规则级合成 ps 行用例（97 MB GUI 不中、9277 MB 中——第一条在旧代码下必红）。修复后自测 14 项全过（§2.1），Bash 3.2 与 5.3 各一遍。

第二轮只读自审：**PASS / 0 error + 2 minor**。error 已清；两个 minor 是：①自测 mid-run 用裸 `kill -9` 杀 fake cargo，它的 `sleep 30` 会成孤儿（最长半分钟）——`c6ed8c30` 改用 `kill_tree`，复查后无残留；②`docs/ORACLE-BASELINE.md` §12 第 5 条仍写「空闲 ≥40%」——`c6ed8c30` 同步成 runner 的 61 MP 线（`vm_stat` 可用内存 ≥4.5 GiB）。

第三轮（终审，只读 omp 实例，HEAD = `c6ed8c30`）结论 **PASS / 0 error + 0 minor**：两个 minor 均已修（两 shell 实跑自测后无孤儿 sleep；ORACLE:232 已同步）；回归项全绿；提交边界干净。日志原文在 `MGD1-review.log`。终审另核：`GATE_FREE_PERCENT_MIN` 只剩带日期的历史台账（`ASH61-REPORT.md:243`、`VERIFY.md:3072`），按「历史状态行不可改写」保留。

## §3 偏差

1. **看门狗用 argv 而不是 `ps` 的 `comm`**：任务书写「`comm` 含 `/target/debug/` 或 `/target/release/`」。macOS 对 `#!/bin/sh` 脚本的 `comm` 只显示解释器（`/bin/sh`），而任务书要求自测用脚本文件当假进程，按 `comm` 永远认不出。改成按 argv0 认（shell 跑脚本时取 argv1）；对真实测试二进制（Mach-O，argv0 = 二进制路径）与 `comm` 口径等价。头注释已写明。
2. **反向对照的「失败」**：测试 harness 报 `ok`——线关路径按设计 `return`，不渲染也不 panic（既有注释与 README 都写「线关打印 SKIPPED 不跑」）。没有为了制造红灯去改门的语义。
3. **`apps/lightamer-cli/README.md`**：它没有 55% 的字样；只有 ASH61 那一行提到「61 MP 内存线」但不带数字。按内容给那一行补上新数字；`default_gate` 那行仍是无数字的「需样张与内存线」，未动。
4. **技能建议 vs 本仓**：ohmyrust / rust-best-practices 建议 `thiserror` / `anyhow`、一测一断言、type-state 等，本仓口径优先——不引依赖、测试风格照旧；`init` / `clean` / `gate` 未跑（按本仓边界），`audit` 只读取读数。
5. **G1 的 `cargo` / `rustc` 用词首匹配**：`(^|[ /])cargo( |$)` 而不是裸子串，避免路径或参数里带这几个字母就误挡；已知代价是靠参数里恰好出现 ` /cargo ` 的无关进程可能误中（守卫宁严勿松）。

## §4 遗留

- `Scripts/rust-budget.sh` 与 `Scripts/rust-gui-viewport-probe.sh` 仍读 `memory_pressure`；本批按任务书不动。
- 三道 61 MP 基线门（`ashift_61mp_*_baseline`）没有门内检查，仍由跑门的人守 runner 线（ignore 字符串已写明）；要门内化是另一批。
- 看门狗只对测试二进制设 9 GiB 树上限；22 MP 门的 RSS 天花板仍由 MEMFAIL 机检管。
- `Scripts/rust-test.sh` 不调守卫（任务书明确不动），它的调用者要自己先过门。
- 第二道引擎门 `ashift_engine_export_61mp_chain_matches_probe` 本 lane 没有做正向实跑（共用同一函数，可选）。
- 自审第一轮抓到的旧名字阈值 9 MiB bug 说明自测的进程级用例盖不住「大阈值」分支（不能为验证真起一个吃 9 GB 的进程）；规则级合成 ps 行用例是这一类阈值的回归通道。

## §5 收工

- 收工时间：2026-12-14 12:22（开工 11:28:40，墙钟约 54 分钟）。
- 提交：`d72c625a`（refs #46）、`50b1f0e8` / `8acf6d18` / `70fe9761` / `c6ed8c30`（refs #49）、本报告与终审日志（refs #49）。HEAD 无未提交的跟踪文件改动。
- 终审：`PASS / 0 error + 0 minor`（见 `MGD1-review.log`）。
- `bash Scripts/machine-guard-selftest.sh` 最后一次输出：

```
PASS: dry-run lists dummy-gate as pid=46877 with children=1
PASS: dry-run does not list the independent darktable-cli (pid=46878)
PASS: dry-run killed nothing
PASS: dry-run footer: dry-run: would kill 1 test binaries
PASS: a cargo ancestor of the guard is not counted as heavy: GUARD PASS (heavy=0 free=66% swap=6102M disk=27GB)
PASS: a 97 MB Lightamer.app instance is not listed
PASS: a 9277 MB Lightamer.app instance is listed
PASS: darktable-cli processes outside the tree are not listed
PASS: a test binary plus its darktable-cli child is summed (children=1)
PASS: a shell-run script takes argv1 as the binary path
PASS: a process named cargo blocks the guard on G1: GUARD BLOCK: G1 并发重活进程=1
PASS: guard passes once cargo is gone: GUARD PASS (heavy=0 free=66% swap=6102M disk=27GB)
PASS: PASS line prints a real swap reading
PASS: PASS line prints a real disk reading
selftest: all checks passed
```

- `bash Scripts/check-local-paths.sh` 最后一次输出：

```
check-local-paths: 0 hit(s) in 0 file(s)
```
