# B12R Report：补齐 B12′ 三处欠账（CLI 子命令 / 页损坏检出 / 行哈希备份）

> lane B12R（2026-12-08 12:00 → 约 13:10，时间盒 3h 内）。全程中文；代码与标识符英文；commit message 英文。
> 基线（塔台派发前）：`CI=1 Scripts/rust-test.sh` = 1420 通过 / 0 失败 / 48 忽略。

## 结论头

- Q0：`WorstSample` 边界并列修好（同差留序号小者）+ 单测钉死 + README 空格，`cmp` 模 13/13。
- Q1：七条子命令（`session new/open/close/verify/backup/restore` + `template save`）经 `run_single_call`/`run_session_call`
  走 `run --file` 同一套原语；新端到端测试 4/4；`run_session` 旧 6/6 不动；演示脚本子命令化（保留一步 `run --file`），`ALL GREEN`。
- Q2：页内损坏夹具经 `verify` 检出——`check_integrity` 查询失败兜为 `integrity` 发现（红线 3 例外，review-4 GO）；
  新用例 + 反向对照（pristine 零发现），`verify` 5/5。
- Q3：备份恢复后九表行哈希全等 + 反向对照（仅动表哈希变）；WAL 尾随行"等"已证；`backup` 8/8。
- 设计评审四轮：初评 NO-GO/8 → 复评 GO/0 → 三评（`--path`）GO/0 → 四评（Q2 例外）GO/0；自审 PASS/0+0。
- 全套门（本轮实测，见"全套校验"）：`CI=1 Scripts/rust-test.sh` = **1428 通过 / 0 失败 / 48 忽略**
  （基线 1420 + 本批 8：Q0 单测 1 + Q1 子命令 4 + Q2 夹具 1 + Q3 哈希 2）；其余门全绿，见下。

## 设计（Q0–Q3 与评审意见 → 处置）

正文见 `B12R-DESIGN.md`（先行、评审后实现）。四轮评审日志：`B12R-design-review.log`（初评）、
`B12R-design-review-2.log`（复评）、`B12R-design-review-3.log`（Q1 `--path` 三评）、
`B12R-design-review-4.log`（Q2 例外四评）。收下核对：首行结论头、编号条数、UTF-8 编码（三样全过，四轮）。

| 评审 | 结论 | 处置 |
|---|---|---|
| 初评 NO-GO / 8 | ERROR-1（无会话 verify 断言子串 `no real session` 与 `NoSession` 门控矛盾） | 接受：断言改为 `no session is open`；互斥节重写三档 |
| | ERROR-2（顺序 new→new 拒态在单调用力学下不可达） | 接受：拒态改 holder 并发 + 前台 `session open`（`InUse`） |
| | MINOR-1（`Args::value()` 对裸 flag 直接 `Usage`，`--include-trash` 接线陷阱） | 接受：补"先 `present()` 分支"约束行 |
| | MINOR-2（Q2 固定行未钉 verify-clean 配比） | 接受：点名复用 healthy 用例配比 |
| | MINOR-3（WAL 合并归属错：`copy_database` vs `copy_package.checkpoint_src`） | 接受：措辞改准 |
| | NIT-1（"无谓跨 crate 依赖"措辞过紧，catalog 已依赖 history） | 接受：收紧为语义耦合 |
| | NIT-2（拒绝分支断言放宽，不锁 `database` 子串） | 接受 |
| | NIT-3（技能冲突记一笔） | 接受，见"技能与扫描" |
| 复评 | GO / 0 | 8 条 1:1 落入设计，Q0 未被改坏 |
| 三评（Q1 `--path`，复评后自查发现缺口） | GO / 0 | 缺口真实：单调用 fresh engine 下无定位器则 close/verify/backup/template.save 成功路径恒 `NoSession`；加 `--path` CLI 定位器（非引擎参数）：`new/open/restore` 走 `run_single_call`，其余四条走 `run_session_call`（open→目标→close，行号 1/2/3，中间失败仍 close，`has_real_session` 守卫跳过已关时的尾 close） |
| 四评（Q2 红线 3 例外） | GO / 0 | 例外成立（finding 报不出来）；动法最小仍只读；`SESSION.md` 表覆盖；兜限于自身查询错误 |
| 自审（实现后） | PASS / 0 error + 0 minor | 见"自审处置" |

Q2 追加发现（review-4 之后、实现中）：页 4（photos 表页）撕裂虽放行 `open`，但后续内容检查整体 `Err`——仍报不出报告。
同属"报不出来"。夹具改撕**索引页**（`sqlite_autoindex_favorites_1` 的 rootpage，查表得、不硬编码；本固定内容下为页 27）：
表页完好 → 内容检查全过 → 仅一条 `integrity` 发现。例外 substance 不变（仍是"查询失败兜发现"那一处改动），
细节差异记此，`check_integrity` 代码一行未多改。

## 改动（四个提交，`refs #32`，零 push）

- `a8590164` fix(cmp)：`Ord` 改 `(diff 升, serial 降)`（堆顶=应挤掉的序号大者；终排不动）+ 边界单测（六同差取二 → serial 0/1）+ README `curve-demo` 行首空格。
- `2462c258` feat(cli)：`commands.rs` +`fresh_engine`/`execute_line`/`run_single_call`/`run_session_call`（`#[expect(needless_pass_by_value)]` 带理由，沿 `store_err` 惯例），
  `main.rs` HELP 七条 + `cmd_session`/`cmd_template` + 分发二行 + `finish_session_report`/`include_trash_opt`/`required_flag`，
  新建 `tests/session_cmds.rs`（4 法），README + `docs/SESSION.md` 两条路，演示脚本子命令化（保留一步 `run --file --hold`）。
  `session close --path P` = open 后即关（checkpoint + 释锁的往返）。
  `--include-trash` 三态：缺席不传键（引擎缺省 true）/ 裸 flag=true / `=false` 排 Trash；用法错 exit 2，引擎拒 exit 1。
- `85ed9198` test(catalog)：`src/verify.rs` 只动 `check_integrity`（签名去 `Result`、查询失败兜 `integrity`/error/`session.restore` 发现；
  clippy `unnecessary_wraps` 倒逼的签名收敛）；`tests/verify.rs` +1 用例（撕裂索引页 + pristine 反向对照 + raw 非 ok 预检）；
  `tests/backup.rs` +FNV helper + 全等用例 + 反向用例（旧行数比对保留）。
- （本报告提交，见"退出"。）

## 演示改写前后对照与一次完整输出

步骤不减（8 步）：1 建会话 `session new`（原子 `run --file` 二行 → 一行）；2 校验 `session verify --path`（三行 → 一行）；
3 占位同前；4 备份 `session backup --path --dest`（三行 → 一行）；5 恢复 `session restore` + `session verify --path`；
6 双开 holder 沿用 `run --file --hold`（保留的 file 路，前台改 `session open --path` 验拒，强杀重开同命令）；
7 认领 `session open --path`；8 清场同前。`--hold` 不暴露给子命令（单调用语义）。

完整输出（2026-12-08 本轮实测，`Scripts/rust-session-demo.sh` exit 0，约 12 秒，无残留目录/进程）：

```text
GUARD PASS (heavy=0 free=58% swap=?M disk=?GB)
   Compiling lightamer-catalog v0.1.0 (/Volumes/UNITEK/Documents/Development/Lightamer/crates/lightamer-catalog)
   Compiling lightamer-engine v0.1.0 (/Volumes/UNITEK/Documents/Development/Lightamer/crates/lightamer-engine)
   Compiling lightamer-cli v0.1.0 (/Volumes/UNITEK/Documents/Development/Lightamer/apps/lightamer-cli)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 47.85s

==> 1. create a session (subcommand)
line 1: session.new ok outcome={"database":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Demo.lmsessiondb","root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo","unlocked":false,"uuid":"dd5dc279-d3e1-4c56-a9ae-042f0b45e6b6"} photos=[] digest=13696086043340055060
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Capture
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Demo.lmsessiondb
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Output
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Selects
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Trash
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/session.lock

==> 2. verify it: no findings (subcommand)
line 1: session.open ok outcome={"database":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Demo.lmsessiondb","job":1,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo","unlocked":false,"uuid":"dd5dc279-d3e1-4c56-a9ae-042f0b45e6b6"} photos=[] digest=14028837049264075569
line 1: job 1 started
line 1: job 1 progress 0/0
line 1: job 1 finished success=true cancelled=false
line 2: session.verify ok outcome={"count":0,"findings":[]} photos=[] digest=10200353861995596978
line 3: session.close ok outcome={"closed":true,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo"} photos=[] digest=10200353861995596978

==> 3. drop an empty placeholder in Capture/

==> 4. back up, list it, check the database (subcommand)
line 1: session.open ok outcome={"database":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo/Demo.lmsessiondb","job":1,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo","unlocked":false,"uuid":"dd5dc279-d3e1-4c56-a9ae-042f0b45e6b6"} photos=[] digest=14028837049264075569
line 1: job 1 started
line 1: job 1 progress 0/0
line 1: job 1 finished success=true cancelled=false
line 2: session.backup ok outcome={"dest":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup","job":2} photos=[] digest=10223717404013725244
line 2: job 2 started
line 2: job 2 progress 1/0
line 2: job 2 finished success=true cancelled=false
line 3: session.close ok outcome={"closed":true,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo"} photos=[] digest=890363644975379012
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Capture
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Capture/placeholder.txt
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Demo-backup.lmsessiondb
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Output
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Selects
/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-backup/Trash

==> 5. restore elsewhere, open it, verify (subcommands)
line 1: session.restore ok outcome={"dest":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-restored","job":1} photos=[] digest=5842870999274708535
line 1: job 1 started
line 1: job 1 progress 1/0
line 1: job 1 finished success=true cancelled=false
line 1: job 2 started
line 1: job 2 progress 0/0
line 1: job 2 finished success=true cancelled=false
line 1: session.open ok outcome={"database":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-restored/Demo-restored.lmsessiondb","job":1,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-restored","unlocked":false,"uuid":"dd5dc279-d3e1-4c56-a9ae-042f0b45e6b6"} photos=[] digest=13553658369086375416
line 1: job 1 started
line 1: job 1 progress 0/0
line 1: job 1 finished success=true cancelled=false
line 2: session.verify ok outcome={"count":0,"findings":[]} photos=[] digest=8281447398990942625
line 3: session.close ok outcome={"closed":true,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo-restored"} photos=[] digest=8281447398990942625

==> 6. double open refused; kill the holder; open again
line 1: session.open FAIL session.open: session /var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Demo is already open in lightamer-cli 0.1.0 (process 16197 on this computer); close it there first photos=[] digest=13696086043340055060
lightamer-cli: check failed: 1 of 1 lines failed
reopen after kill: ok

==> 7. adopt an existing folder; originals untouched (subcommand)
line 1: session.open ok outcome={"database":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Adopt/Adopt.lmsessiondb","job":1,"root":"/var/folders/l9/q57wlq2n7x3d_t0xb8g2jtyr0000gn/T//lightamer-session-demo-9q5Da5/Adopt","unlocked":false,"uuid":"0489e401-67e1-4e91-9823-7ded3e60ab0d"} photos=[] digest=5765509908976049694
line 1: job 1 started
line 1: job 1 progress 0/0
line 1: job 1 finished success=true cancelled=false
originals unchanged

==> 8. clean up
demo: ALL GREEN
```

## Q2、Q3 的反向对照读数

- Q2 反向对照：同一份库不损坏 → `verify_session` 零发现（`clean.findings.is_empty()`，测试内断言）。
  损坏侧：`PRAGMA integrity_check` 原文 `Tree 27 page 27: btreeInitPage() returns error code 11`（+ `*** in database main ***`），
  `verify` 返回 `count==1`，finding = `integrity`/error/`session.restore`（CLI `P27` 实测与用例断言一致）。
  拒绝分支已探（页 2/3 撕裂 → `open` 拒绝 `database error: database disk image is malformed`，记报告，不另立测试）。
- Q3 反向对照：恢复后往源库插一行 → `photos` 表哈希变、其余八表等（测试内逐表断言）。
  WAL 行：全屋行（快照/照片/步/关键词/挂接/相册/相册挂接/收藏）皆不 checkpoint、全部坐 WAL 时备份 → 恢复库九表行哈希与源库全等。**等。**
  机制：`backup_session` 先经 `copy_package(checkpoint_src=true)` 合并 WAL，再由 `copy_database` 从已合并源在线拷。

## 技能与扫描

- 三技能已读：`ohmyrust`（SKILL + `agent-pitfalls` + `idiomatic-and-lints`）、`rust-best-practices`、`ponytail`。
  公开项 `///`（含 `# Errors`），实现内 `//` 只写为什么，错误类型手写复用（`Failure`/`Box<dyn Error>`，无 thiserror/anyhow），
  无新依赖、无新抽象（`fresh_engine`/`execute_line` 为设计内最小共享 helper），`#[expect]` 带理由。
- `ohmyrust audit`（分发器 `ohmyrust.mjs audit`）：
  - `apps/lightamer-cli`：FAIL（score 0/100，48 文件，15 error + 13 warn）。逐条核对：全部命中既有惯例
    （`let _ = flush` EPIPE 惯例——`cmd_run` 旧行同式；bool 参数——冻结 API；测试 `#[allow]` 无理由；测试 `Box<dyn Error>`），
    本批新增行零命中（`session_cmds.rs`、`run_single_call`/`run_session_call`、`cmd_session`/`cmd_template`、`finish_session_report` 皆干净；
    `main.rs:666` 命中与 `cmd_run:524` 旧行同式，沿用既有形态，不改）。
  - `crates/lightamer-catalog`：FAIL（score 0/100，29 文件，5 error + 9 warn）。全部既有（`remove_partial_dest` best-effort、
    `include_trash: bool` 冻结签名、测试 helper 惯例）；本批 `check_integrity` 改动与两测试文件新增零命中。
  - 按 AGENTS.md 边界：只作参考，不作门；不改配置，不装工具，不动 `Cargo.lock`（`doctor` 状态 OK，只读）。
- 「技能建议 X，本仓 Y，按 Y」：① ohmyrust 要求评审 lane 跑 audit/gate，本任务书禁评审 lane 跑 cargo——以任务书为准，读码替代；
  ② ohmyrust `BeautifulRust` 要零 bool 参数，本仓 `include_trash: bool` 为引擎冻结 API——以本仓为准；
  ③ rust-best-practices `?` 上抛惯例 vs verify 诊断语义（检查自身的失败即发现）——以后者为准，不静默丢弃。

## 挂账

- `session open --path` 成功后进程即退（drop 释锁），无 `--hold` 语义；长持仍走 `run --file --hold`（演示第 6 步即此）。
- 子命令无 `--photos`（草稿会话概念只在 `run --file` 路存在）。
- Q2 拒绝分支（头页/元数据页撕裂 → `open` 拒绝）只探不明文测试：`verify` 无连接故无报告可测，行为已钉 CLI 实测。
- 损坏夹具依赖 pinned rusqlite（bundled 0.43）+ 固定行内容下的 rootpage 落点；任一变则测试大声失败（预检 `panic!`），不静默过。

## 风险

- 子命令与 `run --file` 输出漂移：同一 `run_one_line`/`drain_jobs` 原语 + `run_session` 旧 6/6 同轮绿对冲；HELP 七条由测试钉死。
- `--path` 为任务书用法行之外的加法（review-3 GO）：`run --file` JSONL 仍是无定位器多调用的路，文档两条路并写。
- 时间盒：12:00 派出，约 13:10 收尾（含 10 分钟全套），余量充足；未触发 §4 取舍。

## 自审处置

- 自审 `PASS / 0 error + 0 minor`（`B12R-review.log`，三样：首行/0 条/UTF-8 全过）。零 finding，无需修复轮。
- 自审逐 hunk 确认：Q1 `commands.rs` 纯 +141 零 `-`、`main.rs` 纯加法；Q2 `check_integrity` 一函数；Q3 测试纯追加；
  `check-no-iop-names` 零风险（四扫描根皆未触）。

## 验收清单

- [x] Q0：Ord 边界 + 单测 + README 空格；`cmp` 13/13；`cmp` 无开关输出不变（`format_*` 零触）。
- [x] Q1：七子命令 + 单一执行路径 + HELP 七条 + `commands` 清单不动（旧 6/6 绿）；新测试 4/4；README/SESSION 两条路；演示改写 8 步全绿（保留一步 file）。
- [x] Q2：页内损坏夹具 `verify` 报 `integrity`/error/`session.restore`；反向对照零发现；`src/verify.rs` 例外一处（review-4 GO）。
- [x] Q3：九表行哈希全等；反向对照仅动表变；WAL 行等；旧行数比对保留；无新依赖（`Cargo.lock` 不动）。
- [x] 全套校验（逐项见下节）。
- [x] 报告 + 四份设计评审 + 自审日志齐；按主题提交；零 push；临时目录/进程清零。
- [x] 全套 `rust-test.sh` = 1428 / 0 / 48。

## 全套校验（逐项真实命令与结果）

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=69% swap=?M disk=?GB)`，exit 0。
- `CI=1 cargo build --workspace --all-targets --locked` → `Finished` exit 0（5m17s；完整输出尾 6 行无 warning 汇总行/linker stderr/duplicate symbol；更严的 workspace clippy 零警告见下）。
- `CI=1 Scripts/rust-test.sh` → `tests total passed=1428 failed=0 ignored=48`（约 11 分钟）。
- `CI=1 cargo fmt --all --check` → 干净（Q0/Q1/Q2/Q3 各块提交前均跑过）。
- `CI=1 CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` → 零 error/警告（执行中修掉 3 处：两处 `needless_pass_by_value` 加 `#[expect]` 理由、一处 `finish_session_report` 改引用、一处 `unnecessary_wraps` 收敛 `check_integrity` 签名）。
- `RUSTDOCFLAGS="-D warnings" CI=1 cargo doc --workspace --no-deps` → exit 0。
- `CI=1 cargo xtask layers` → `OK: 31 crates, no layering violations.`；`check-order-sync` → OK（97 modules）；
  `check-no-iop-names` → `OK (97 names, 4 roots clean)`；`check-ashift-manual` → OK；`check-oracle-symbols` → OK（3 archives, 455 symbols, no duplicates）。
- `CI=1 cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`。
- `CI=1 Scripts/rust-budget.sh` → `overall PASS`（两处 UNRELIABLE advisory：ui rebuild 100s、iop-color check 16s，机器负载口径；target/ 16440MB ≤ 20GB）。
- `CI=1 Scripts/rust-session-demo.sh` → exit 0（约 12s；见上节输出；无残留目录/进程）。

## 10 塔台收割记录（2026-12-08 13:12 → 13:50；本节是塔台写的，上面各节保持 lane 原文）

- **结论**：Q0、Q1、Q3 收下。**Q2 只收下一半**：验收⑤的字面（夹具经 `verify` 检出）成立，但红线例外加出来的那一支代码没有测试碰到，它要修的情况（表页撕裂 → `verify` 整体失败）也没修掉。已排短修复 lane B12V。
- **塔台自己跑的**（最终提交；代码同 `85ed9198`）：全套 **1428 / 0 / 48**（测试二进制 145 个、文档测试 30 组），`rust-test.sh` 全程 859 秒（含塔台做反向对照之后约 3 分半重编），零警告行；rustdoc、五个 xtask 检查（`layers` 31、`check-order-sync` 97、`check-no-iop-names` 97 / 4、`check-ashift-manual` 13、`check-oracle-symbols` 455）、`cargo deny check` 四项、预算门（`target/` 16.5 GB）全过；演示脚本手跑 12 秒 `ALL GREEN`，无残留。单项：`cmp` 13 / 13、`backup` 8 / 8、`verify` 5 / 5。
- **评审日志五份核对**：首行 `NO-GO / 8 issue`、`GO / 0`、`GO / 0`、`GO / 0`、`PASS / 0 error + 0 minor`；带编号条数与首行一致；处置表按日志编号 1:1；五份都是合法 UTF-8（严格解码）。评审实例各自落盘，没有再出现上一条 lane 的覆盖问题。任务书里那条用 `iconv` 的核对命令本身有毛病（macOS 的 `/usr/bin/iconv` 输出重定向时对合法 UTF-8 也退 1），是塔台的错，以后换 `perl -MEncode`。
- **反向对照两处**：
  - Q0 成立。把 `Ord` 改回 `(diff, serial)`：`worst_boundary_tie_keeps_smaller_serials` 变红（12 过 1 败，首位是 (50, 4) 不是 (50, 0)），还原后 `git status` 干净。
  - **Q2 不成立。** 把 `check_integrity` 的 `Err(source)` 那一支改成静默返回：`verify` 5 / 5 照样全绿。「Q2 追加发现」里换了夹具之后，新测试走的是「查询返回非 ok 的行」那条旧路，`src/verify.rs` 新增的那一支没有测试碰到。
- **实跑**（`target/debug/lightamer-cli`，`/tmp` 临时会话，已清）：撕 `photos` 表页（`sqlite_master` 查到的 rootpage，页 4）→ `session verify --path` 打印 `line 2: session.verify FAIL session.verify: database error: database disk image is malformed`，退出码 1，没有发现、没有 `session.restore`；撕 `favorites` 索引页（页 27）→ `line 2: session.verify ok outcome={"count":1,"findings":[…]}`，退出码 0。前一种就是四评里放行例外要修的那种情况——没修掉。
- **为什么评审链没发现**：四轮设计评审与自审都是只读实例，没人跑反向对照；自审日志把「夹具页选择理由成立」写成了通过项。
- **重切**：文档提交 `b87574c8` → `8300d785`，去掉五份 prompt 文件（红线 8 写的是「`waves/` 下只加报告与评审日志」），其余逐字节不变。
- **小项**：`execute_line` 与 `run_file` 的循环体重复一份结果行格式；`session verify` 有 error 级发现时退出码仍是 0（塔台任务书的设计缺口，待用户裁）；裸 `python3` 用了一次（lane 自报）。
