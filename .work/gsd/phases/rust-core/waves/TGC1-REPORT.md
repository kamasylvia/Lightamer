# TGC-1 target/ 回收脚本（`Scripts/rust-target-gc.sh`）

> 状态：收口。基线 `e6f9f3e3`；`Scripts/rust-test.sh` 基线 1348/0/32。本 lane 零 Rust 改动、零新依赖、不跑全套。

## 0 结论头

新增 `Scripts/rust-target-gc.sh`：默认只报告；`--delete` 删分类出的过期目录；`--delete --verify` 删后重跑同一批命令并断言零重编。四步 = 取活跃集（六组命令 + 31 逐包测试，任一失败继续跑完再中止、不删）→ 分类 → 报告 → 删除（删前二次查构建锁、逐条路径守卫）。`Scripts/rust-budget.sh` 第 ⑥ 项超门提示改指新脚本。

真树实测：首轮（树不新鲜，收集命令先补编）单元 2056 个——活跃 1643 JSON + 31 空 `out/` + 3 顶层副本，过期 379（4100MB）；增量目录 304 个（0 活跃 / 304 过期，1704MB）；`target/debug` 15025MB。`--delete` 后 9894MB；修复 bin 单元漏项后 `--delete --verify` 通过（零重编），终态 `target/debug` 9923MB。人造过期单元测试：恰好 1 单元 + 1 增量目录被列出，删后双双消失、其余 1678 个单元不动。`CARGO=/usr/bin/false` 中止路径：FAIL、1710→1710 个单元目录，零删除。零 Rust 改动（`git diff --stat` 只有 `Scripts/rust-budget.sh` 1 行；新增脚本未跟踪）。

## 1 做法

### 1.1 取活跃集

七组命令（任务书第 6 节逐字，全部加 `--message-format=json`）：
`cargo test --workspace --locked -j6 --no-run`；`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf …`（`--message-format=json` 必须在 `--` 之前，放后面会原样传给 clippy-driver 报 `Unrecognized option: 'message-format'` 并退 101）；`cargo build --workspace --exclude lightamer-gpui`；`cargo build -p lightamer-gpui`；`cargo check -p lightamer-iop-color`；`RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps`；逐包 `cargo test -p <成员> --no-run`（31 个）。成员名只取 `cargo metadata --no-deps --offline` 的 `.packages[].name`，不 grep 所有 `"name"`（测试目标/依赖也叫 `name`，塔台曾因此拿到 187 个假成员并多编 23 个单元目录）。

收集从全部 JSON 取 `target/debug/build/<包>/<16 位十六进制>/` 形态路径的并集（`compiler-artifact.filenames` 与 `build-script-executed.out_dir` 都在内）。任何一条命令失败：继续跑完其余，最后统一中止、零删除（红线 5）。

与塔台的偏离：塔台对逐包测试产物做「工作区成员全收 / 依赖只收 lib·custom-build·proc-macro」过滤；本脚本改为 JSON 全量并集。理由：命令集固定，并集是这些命令真实产物集的保守上界（只会多留、不会误删）；塔台的过滤是为它误用 187 个成员名编出的依赖测试单元善后，本脚本没有这个误编来源。

### 1.2 分类

单元目录（只认 `build/<包>/<16hex>/` 深度 2）。活跃 = ① JSON 并集；② `out/` 为空或不存在（指纹目录，rustdoc 单元在这里）；③ 指纹文件名是 `bin-<名>` 且 `target/debug/<名>` 存在的单元；④ `out/` 里有文件与 `target/debug` 顶层某个最终产物逐字节相同（先按大小建索引，同大小才 `cmp`）。其余判过期。

第 ③ 类是首轮 `--verify` 失败后补的：同一 bin 在不同特性解析下会产生多个内容略异的单元（本机 `lightamer-cli` 两个 `bin-` 单元，输出 29,951,680 vs 29,950,128 字节，只有最近那个与顶层副本相同），单靠逐字节副本规则只认得出一个，另一个被删后 verify 重编。bin 单元有界（本机 7 个、195MB），全留的代价远小于漏删。

增量目录：crate 名取自活跃单元指纹文件名（`lib-`/`bin-`/`test-lib-`/`test-bin-`/`test-integration-test-` 前缀剥掉；`dep-`/`output-`/`*.json`/`invoked.timestamp` 跳过），与单元 `out/` mtime 相差 ≤6s 的 `s-*` 会话算同一单元；没有更可靠的账面对应，沿用塔台 B9 收口验证过的连法。

实测偏差（单列）：本机 cargo 1.100 在当前环境下默认不产增量会话——`/tmp` scratch 探针默认 `cargo build -v` 无 `-C incremental`、不建 `target/debug/incremental`；显式 `CARGO_INCREMENTAL=1` 才有。`target/debug/incremental` 里最新的 `s-*` 停在 08:48（B9 基线轮），13:xx 的编译没有写任何新会话。因此首轮 304 个增量目录全部判过期——这是当前环境的真实结论，不是匹配规则失灵；`--verify` 证明删除后零重编。删净后终态增量目录 0 个。

### 1.3 报告

活跃/过期个数与体积、`target/debug` 现体积与删后预计、过期单元按包 Top 10；行首 `rust-target-gc:`，末行 `overall PASS/FAIL`，退出码一致。

### 1.4 删除

仅 `--delete`：`lsof -t target/debug/.cargo-build-lock` 再查一次（有持有人即拒绝；不用 `pgrep cargo`）；逐条 `guard_unit`（`<包>/<16hex>` 形状）/`guard_incr`（无 `/`、非 `.`/`..`），追加 DEL 时再查 `[ -d ] && [ ! -L ]`；一次 `rm -rf -- "${DEL[@]}"`；删后重报体积。删除路径只可能来自这两个列表；`target/release` 在脚本里没有任何路径构造（唯一字面出现是头注的不变量声明）。

### 1.5 验证

`--verify` 用同一批命令重跑，抓 `^[[:space:]]*(Compiling|Checking|Documenting) `；有一行即 FAIL 并打印；命令失败也 FAIL。

真树第一轮 `--delete --verify` 报错：删后重编 1 个 `bin-lightamer-cli` 单元（根因见 §1.2 第 ③ 类）。修复后 `--delete --verify` 零重编（§2 第 4 项）。

## 2 验收清单

**1）语法与帮助。** `bash -n Scripts/rust-target-gc.sh` → `SYNTAX-OK`；`--help` 打印头注（用途/用法/四步/不变量/三类规则）后退出 0；未知参数退 2；`--verify` 不带 `--delete` → `rust-target-gc: --verify requires --delete`，退 2。

**2）只报告、零删除。** 冷树首轮（树不新鲜，收集命令先补编）：`unit dirs: 2056 total; active 1643 (json) + 31 (fingerprint-only) + 3 (top-level-copy); stale 379 (4100MB)`；`incremental: 304 total; active 0; stale 304 (1704MB)`；`target/debug = 15025MB; after delete ~9219MB (5805MB reclaimable)`；末行 `dry run (no deletion); pass --delete to remove the stale set` + `overall PASS`，退出 0。冷树这轮全部目录数 1710→2056 是收集命令补编缺单元（头注已写明），不是删除。热树人造测试轮：跑前/跑后 `find target/debug/build -mindepth 2 -maxdepth 2 -type d | wc -l` 都是 1679，`git status --porcelain` 前后 `diff` 无差异，两个假目录原样在。

**3）人造过期单元。** 取真单元 `lightamer-ai/ba180a80b6b9390c`（24KB，`out/` 有 rmeta + `.d`）拷成同包 `lightamer-ai/0000000000000000`；`target/debug/incremental/tgc1fake-0000000000000/s-tgc1-session/dep-graph.bin` 造一个假增量目录。不带参数跑：`unit dirs: 1679 total; … stale 1 (0MB)`、`incremental: 1 total; active 0; stale 1 (0MB)`、`stale units by package: lightamer-ai x1`、dry run + PASS。`--delete` 跑：`deleted 1 unit dirs + 1 incremental dirs`、PASS；`ls` 两路径均 `No such file or directory`；其余 1678 个单元目录未动。

**4）真树 `--delete --verify`。** 首轮 FAIL（见 §1.5，1 个 bin 单元重编）。修复后：`unit dirs: 1678 total; active 1643 (json) + 31 (fingerprint-only) + 4 (bin-unit) + 0 (top-level-copy); stale 0 (0MB)`、`incremental: 0 total`、`nothing to delete`、`verify: no unit rebuilt`、`overall PASS`，退出 0，耗时 575s。首轮真正删除了 683 个目录（5944768KB，`target/debug` 15025→9894MB）。

**5）中止路径。** `CARGO=/usr/bin/false Scripts/rust-target-gc.sh --delete` → `rust-target-gc: collect: cargo metadata` + `rust-target-gc: overall FAIL: cargo metadata failed; active set incomplete, nothing deleted`，退出 1；`target/debug/build` 单元目录数 1710→1710。

**6）`--timing-status` 与提示文字。** `Scripts/rust-budget.sh --timing-status` → `swap_used_mb=6206 load1=2.42 mode=advisory`、退出 0；`grep -n 'exceeds 20GB' Scripts/rust-budget.sh` → `210:  echo "rust-budget: target/ exceeds 20GB: run Scripts/rust-target-gc.sh --delete FAIL"`。

**7）合成树自检（零构建）。** `/tmp/tgc1-synth`：4 个单元（JSON 活跃 / 空 `out/` / `bin-` 单元 / 顶层副本各 1）+ 2 个增量目录（1 活跃 1 过期）。报告 `active 1+1+1+1; stale 0`；删除真过期单元后剩活跃三件；verify 通过；把 stub cargo 改成打印 `Compiling bogus` 后 `--verify` 退出 1 并打印命中行（证明验证闸门不是空转）。

**8）零 Rust 改动与收尾。** 本 lane 交付物 = `Scripts/rust-budget.sh`（`git diff --stat` 恰 1 行）+ 新增未跟踪脚本；`git status` 无 target/ 假目录、pid、`/tmp` 残留（`waves/*-prompt.md`、omp 日志按任务书不提交）；两个子模块在钉点（`external/lensfun 101c745e`、`external/rawspeed b94b92bf`）。

## 3 挂账

- 增量连法是启发式（crate 名 + 6s），无账面依据；连错只多编一次。本机当前默认无增量会话，该规则只在启用增量的环境有区分力。
- `du` 全树扫描慢：热树一次报告约 218s、一次删除+验证约 575-790s（主要花在 cargo 指纹检查与 `du target/debug`）；冷树首轮 1495s。
- 脚本不并发安全：删前查锁与 `rm` 之间存在竞态窗口（外部 cargo 恰好此刻启动）。
- 过期集合跨目录有硬链接时，删除实际释放量小于各目录 `du` 之和：本次预测 5805MB，实际 15025→9894 = 5131MB。
- 第 ③ 类只覆盖 bin；若将来别的 target kind 也出现「同一产物多单元、只有一个与顶层逐字节相同」的情形，同样会误删后重编（`--verify` 能兜住并报错）。

## 4 风险

- 活跃集漏项 → 误删活跃单元 → 下次重建（不损坏数据，但浪费时间与内存线）；`--verify` 零重编是最强证据。
- 无增量会话时 304 个增量目录全删安全（cargo 只当缓存）；日后启用增量，这些旧会话本就不可复用（unit 指纹已不同）。
- `target/release` 与 `target/debug` 顶层产物不在任何删除列表中（脚本里无路径可达；`grep -n release` 唯一命中是头注不变量）。
- 首跑在树不新鲜时会先编译补齐缺失单元（头注已写明）；本机冷树实测：workspace test 首跑 1m46s、doc 49 单元、build-core 15、build-gpui 3、逐包测试 30+ 次。
- 删除期间磁盘 IO 重；脚本只做单线程 `rm`，机械盘上数 GB 需数分钟。

## 5 自审处置

独立只读 omp 实例（无 `--model`，默认路由）结论：`PASS / 0 error + 6 minor`。日志 = `.work/gsd/phases/rust-core/waves/TGC1-review.log`；捕获时首行被模型收尾句污染（`PASS / 0 er写完 …`），权威结论在日志第 3 行，日志内容未改。审查核验：target 唯一删除 = `rm -rf -- "${DEL[@]}"`，DEL 只由 `target/debug/build/<包>/<16hex>` 与 `target/debug/incremental/<目录>` 构造，`target/release` 全脚本仅头注一处字面量；三类活跃规则齐；clippy `--message-format=json` 在 `--` 前；成员名只取 `.packages[].name`；中止全部在删除之前；删前 `lsof` 二次查锁、无 `pgrep`；`--verify` 命中三关键字或命令失败均非零退出。

6 条 minor 全部处置（1-3 改脚本，4-6 改报告）：

1. 顶层产物枚举失败 fail-open → 脚本加 `[ -s "$TMP/top_files.txt" ] || fail`（`:174`）。
2. 活跃集为空无断言 → 加 `[ -s "$TMP/active.txt" ] || fail "active set is empty; refusing to classify"`（`:125`）。
3. 删除计数用分类预计算值 → 改为实际追加 DEL 的计数（`DEL_UNITS`/`DEL_INCR`，`:298-318`）。
4. 报告 §1.5 交叉引用「§2 第 5 项」→ 改为第 4 项。
5. 报告 §2 第 8 项「`git diff --stat` 只列 … + 新增脚本」不准确 → 改为「1 行 diff + 未跟踪新脚本；无 target/ 假目录、pid、/tmp 残留」。
6. 报告 §1.4 把「非符号链接」归给 `guard_incr` → 移到「追加 DEL 时再查 `[ -d ] && [ ! -L ]`」。

修复后校验：`bash -n` = `SYNTAX-OK`；真树 report-only 再跑一次 = `unit dirs: 1678 total; active 1643 (json) + 31 (fingerprint-only) + 4 (bin-unit) + 0 (top-level-copy); stale 0`、`incremental: 0 total`、`target/debug = 9923MB`、`dry run` + `overall PASS`，退出 0，249s。复审按禁令未复跑真树 `--delete --verify`；其只读计数（1678 单元 / 0 增量 / 7 个 bin 指纹单元）与本报告一致。
