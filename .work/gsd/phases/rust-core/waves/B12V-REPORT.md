# B12V Report：坏库短路——完整性检查出发现即直接返回报告

> lane B12V（2026-12-08 13:45 派出，时间盒 1.5h）。全程中文；代码与标识符英文；commit message 英文。
> 基线（塔台派发前核过）：`CI=1 Scripts/rust-test.sh` = 1428 通过 / 0 失败 / 48 忽略。

## 结论头

- Q1：`verify_session` 完整性检查出发现即短路返回（内容检查跳过，`opened_unlocked` 照旧追加）+ 文档注释与 `docs/SESSION.md` 同步。
- Q2：新用例撕 `photos` 表页（`sqlite_master` 查 rootpage，不硬编码）+ 裸 `integrity_check` 预检 + `Ok` 恰一条 `integrity`/Error/`session.restore` + 反向对照零发现；B12R 索引页用例不动。
- Q3：两个反向对照（去短路必红；静默查询失败支必红）真实输出见下。
- Q4：CLI 实跑输出与退出码见下。
- 设计评审：首轮 `NO-GO / 7 issue`（`B12V-design-review.log`：ERROR-1 预检证不出 `Err` 支 + MINOR-1..4 + NIT-1..2）→ 按意见收紧设计（镜像闭包 + `saw_err` + checkpoint/rootpage/照片拷贝/`unlocked=false` 钉死/文档两句/布尔旗单追加点）→ 复评 `GO / 1 issue`（`B12V-design-review-2.log`：残留 MINOR-1 `unlocked=false` 未具名，实现时补一句关环）。三样核对（首行/编号数/UTF-8 perl 严格解码）两轮全过。
- 自审：`PASS / 0 error + 1 minor`（`B12V-review.log`）：MINOR-1 模块级文档 5–8 行门后不精确（一行措辞，范围外，挂账留后波）；Q3a/Q3b 自审实例亲跑，输出贴进日志，与本 lane 自跑一致。
- 全套：`rust-test.sh` = **1429 通过 / 0 失败 / 48 忽略**（基线 1428 + 本批 1）；其余门全绿，见"全套校验"。

## 设计

### 短路放在哪一行

`verify_session`（`crates/lightamer-catalog/src/verify.rs`）现在是：

```rust
let mut findings = Vec::new();
check_integrity(conn, &mut findings);
check_orphan_snapshots(conn, &mut findings)?;
// …其余四道内容检查…
```

改成在 `check_integrity` 之后、`check_orphan_snapshots` 之前加一道门：

```rust
let mut findings = Vec::new();
check_integrity(conn, &mut findings);
// check_integrity is the only writer above, so a non-empty vec means
// integrity fired (no content check has run yet).
let integrity_failed = !findings.is_empty();
if !integrity_failed {
    check_orphan_snapshots(conn, &mut findings)?;
    // …其余四道内容检查（原样缩进一层）…
}
if unlocked { /* 原 opened_unlocked 追加，原地不动 */ }
Ok(VerifyReport { findings })
```

即：短路点 = `check_integrity` 返回后的第一行。`check_integrity` 本身不动（签名、两条发现路都不动）。布尔旗形态只为不复制 `opened_unlocked` 字面量第二份（单追加点仍在原处）。`opened_unlocked` 的追加逻辑复用（它与库内容无关：锁状态来自打开时，不读表页）。

### 为什么内容检查不该在坏库上继续跑

1. 它们读的是同一份坏库的表页。`photos` 表页撕裂时，`check_orphan_snapshots` 等的第一条 `SELECT` 就直接 `Err`（`database disk image is malformed`），`?` 把函数带成 `Err`，`check_integrity` 刚攒下的一条 `integrity` 发现随 `Vec` 一起丢掉——调用方拿到的是失败，不是报告。塔台 CLI 实测即此（`session.verify FAIL … malformed`，退出码 1，零发现）。
2. 即使某道内容检查在坏库上碰巧没报错，它的结论也不可信：页损坏意味着读到的行集是残缺的，"悬空/越界/不匹配" 的计数是在残缺输入上算的，属于噪声，不是诊断。
3. 短路不丢信息：完整性失败时唯一可执行的修法就是 `session.restore`（整库恢复），内容级发现（游标、镜像、路径）要等恢复后重跑 `verify` 才会重新算出来。现在把它们和坏库一起算出来，既不准，也送不到用户面前。

### Q2 夹具步骤（B12R 形态复用，页换成 `photos` 表页）

- 建会话 → 写一行快照 + 一行照片 + 一个步 + 落盘照片文件（与 B12R 健康 harness 同配比）→ 反向对照：pristine `verify_session` 零发现。
- `checkpoint` 合并 WAL（B12R 同款：不合 WAL，翻的是过期镜像——MINOR-2）。
- `SELECT rootpage FROM sqlite_master WHERE name = 'photos'` 查表得页号（**不硬编码**），`(rootpage - 1) * page_size` 算偏移，翻目标页头两字节（文件头前 100 字节与第 1 页不动；目标页不可能是第 1 页，`photos` 表页在数据页区——若查到页号 ≤1 则 `panic!`，不静默过）。
- 拷到第二个根目录：库文件 + 照片文件同行，会话名与目录名匹配（B12R 同款：缺照片文件会坏掉 pristine 反向对照的 `missing_file` 不对称——MINOR-3）。
- 预检（ERROR-1 定式）：**镜像 `check_integrity` 的闭包**——`prepare` + `query_map` + `collect` 包在一个闭包里统一 `match`（不许 `raw.prepare(...)?` 把 prepare 阶段拒收漏成 harness 错），记 `saw_err`（查询任一阶段报错）与 `healthy`（行全 ok）。断言 `saw_err`（不只是 `!healthy`）：只有查询自己失败才证明走的是 `Err` 支；行非 ok 而查询成功走的是旧路，本夹具不接受。
- 打开撕坏的库 → `verify_session(torn_conn, torn_root, false)`（`unlocked = false` 钉死：`true` 会追加第二条 `opened_unlocked` 把 `== 1` 冲红——MINOR-1 复评）→ 返回 `Ok`；断言发现**恰好一条**（`Err` 支单 push 无 overflow，天然一条——MINOR-1），且 `code == "integrity"`、`severity == Error`、`repair == "session.restore"`、`detail` 非空。

### 文档同步两句（MINOR-4）

- `verify.rs` 的 `verify_session` rustdoc：首段 "runs every check …" 改成"先跑完整性检查；它出发现则直接返回报告并跳过内容检查"，`# Errors` 段追加"库坏到内容检查读不动时不 `Err`（发现已在报告里），只剩内容检查自己特有的读错才 `Err`"。
- `docs/SESSION.md` Verify 表 `integrity` 行：`integrity_check` 非 `ok` 后加"（查询自己被拒也算）"，表下追加一句"完整性出发现则跳过其余内容检查直接返回报告（`opened_unlocked` 照旧追加）"。

## 改动

- `crates/lightamer-catalog/src/verify.rs`：只动 `verify_session`——控制流加布尔旗短路门（`check_integrity` 后、首道内容检查前；门内六道原样缩进一层；`opened_unlocked` 追加点原地不动仍在最后）+ rustdoc 首段与 `# Errors` 段改写。`check_integrity` 与其余五检查函数零 diff（自审已逐 hunk 确认）。
- `crates/lightamer-catalog/tests/verify.rs`：纯追加 `verify_reports_torn_table_page_as_integrity_finding`（88 行）；既有用例零 diff（含 B12R 索引页用例）。
- `docs/SESSION.md`：Verify 表 `integrity` 行加"（查询自己被拒也算）" + 表下一句短路说明；被误覆盖的"`… and N more`…"行已恢复（实现中一次 `PUT` 越界，复读核对后补回）。

## Q3 反向对照真实输出

以下两轮均为本 lane 自跑（2026-12-08 13:53），命令 `CI=1 cargo test -p lightamer-catalog --test verify --locked verify_reports_torn_table_page`（单测过滤），改完即还原，还原后 `git status --porcelain --untracked-files=no` 只剩三改动文件、`cargo test -p lightamer-catalog --test verify` 6/6 绿。自审实例另各跑一遍（见 `B12V-review.log` Q3a/Q3b 节，结论一致）。

### (a) 去掉短路 → 新测试必须红（应是 `Err`）

临时改动：`verify_session` 门 `if !integrity_failed` → `if true`（内容检查恒跑）。

```text
running 1 test
test verify_reports_torn_table_page_as_integrity_finding ... FAILED

failures:

---- verify_reports_torn_table_page_as_integrity_finding stdout ----
Error: Sql(SqliteFailure(Error { code: DatabaseCorrupt, extended_code: 11 }, Some("database disk image is malformed")))


failures:
    verify_reports_torn_table_page_as_integrity_finding

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.03s
```

红在 `Err`（`verify_session(...)?` 抛 `malformed`），不是条数不对——与设计预测一致。已还原。

### (b) 短路在、静默查询失败支 → 新测试必须红

临时改动：`check_integrity` 的 `Err(source)` 支改成裸 `return`（静默吞掉查询失败）。

```text
running 1 test
test verify_reports_torn_table_page_as_integrity_finding ... FAILED

failures:

---- verify_reports_torn_table_page_as_integrity_finding stdout ----
Error: Sql(SqliteFailure(Error { code: DatabaseCorrupt, extended_code: 11 }, Some("database disk image is malformed")))


failures:
    verify_reports_torn_table_page_as_integrity_finding

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.03s
```

红在同一 `Err`：门看到空发现而放行，首道内容检查读坏页 `?` 抛出——证明测试走的正是查询失败那一支（若夹具走旧路，掐掉 `Err` 支后测试仍绿）。已还原。

## Q4 CLI 实跑

`CI=1 cargo build -p lightamer-cli --locked` 后（13:59 新编，含本批门），`LIGHTAMER_APP_SUPPORT_DIR=/tmp/b12v-cli-support`，会话建在 `/tmp/b12v-cli-work/Sess`：

- 建会话：`session new --name Sess --parent /tmp/b12v-cli-work` → `ok`，exit 0。
- 反向对照（pristine）：`session verify --path` → `count:0` 空报告，exit 0（`open`/`close` 行正常，扫描作业 `success=true`）。
- 撕页：`sqlite_master` 查 `photos` rootpage = 页 4（不硬编码），`page_size` 4096，翻页内头两字节；裸 `sqlite3 "PRAGMA integrity_check;"` 预检 → `Error: … database disk image is malformed` + `Tree 4 page 4: btreeInitPage() returns error code 11`（查询自己失败，确为 `Err` 支场景）。
- 实跑（撕坏后 `session verify --path`），完整输出：

```text
line 1: session.open ok outcome={"database":"/tmp/b12v-cli-work/Sess/Sess.lmsessiondb","job":1,"root":"/tmp/b12v-cli-work/Sess","unlocked":false,"uuid":"944394eb-431b-420b-8cb6-5812aacb35fc"} photos=[] digest=9202290972924318218
line 1: job 1 started
line 1: job 1 finished success=false cancelled=false reason=database error: database disk image is malformed
line 2: session.verify ok outcome={"count":1,"findings":[{"code":"integrity","detail":"database integrity check refused: database disk image is malformed","repair":"session.restore","severity":"error"}]} photos=[] digest=11993796175458111104
line 3: session.close ok outcome={"closed":true,"root":"/tmp/b12v-cli-work/Sess"} photos=[] digest=11993796175458111104
EXIT=0
```

解读：打开那一步的扫描作业仍报失败（引擎没动，如实记录）；`session.verify` 由 FAIL 变 ok，恰一条 `integrity`/error/`session.restore`；`close` 正常；exit 0（只记录：退出码语义是用户的裁决项，本批不动）。

## 技能与扫描

- 三份技能已读：`ohmyrust`（`SKILL.md` + `references/agent-pitfalls.md` + `references/idiomatic-and-lints.md`）、`rust-best-practices`（`SKILL.md`）、`ponytail`（`SKILL.md`）。
  落点：公开项 `///` 文档注释（`verify_session` 的检查顺序注释属公开 API 面，写 `///`）；实现内注释只写为什么（短路理由一行）；不加新抽象/新依赖/新参数（短路是三行控制流，`opened_unlocked` 追加逻辑复用）；错误类型不动（`CatalogError` 手写复用，不引 `thiserror`/`anyhow`）；测试内 `unwrap`/`expect` 沿用文件头既有 `allow`，生产代码零 `unwrap`。
- `ohmyrust audit`：`node /Users/kamasylvia/.agents/skills/ohmyrust/scripts/ohmyrust.mjs audit --cwd crates/lightamer-catalog`（经分发器调用，13:53）。
  输出 `FAIL (score: 0/100, 29 files, 5 errors, 9 warnings)`，与 B12R 同谱系、全部既有：`src/backup.rs` bool 参数 1 warn + best-effort `let _` 3 error（B12R 已核为既有惯例）、`src/lock.rs` best-effort `let _` 2 error（既有关锁释放面）、`tests/common/mod.rs` 的 `Box<dyn Error>` + 无理由 `allow` 9 warn（测试 helper 惯例）。**本批三处改动（`src/verify.rs` 门 + rustdoc、`tests/verify.rs` 新用例、`docs/SESSION.md` 两句）零命中**。按 AGENTS.md 边界：只作参考，不作门；不改配置，不装工具，不动 `Cargo.lock`。
- 「技能建议 X，本仓 Y，按 Y」：① rust-best-practices 要结构化错误/禁测试外 `unwrap`——本仓测试 helper 的 `Box<dyn Error>` + `unwrap` 沿用文件头既有 `allow`（B12R 同款），生产代码零 `unwrap`，按本仓；② ohmyrust `BeautifulRust` 对 bool 参数/静默丢错的零容忍——命中全在既有文件，本批不碰，按本仓（AGENTS.md 边界：只读参考）；③ rust-best-practices `?` 上抛惯例 vs 门内"坏库内容检查不跑"——诊断语义优先，不静默丢发现，按后者（B12R 四评同款裁决的延续）。

## 挂账

- 自审 MINOR-1：`src/verify.rs` 模块级文档第 5–8 行（"`verify_session` runs every check …"）经本批门后已不精确（完整性出发现时只跑完整性 + `opened_unlocked`）。单行措辞，非阻塞，留后波（与 B12R 残留注记 `tests/verify.rs:232-235` 同性质：门前真、门后 stale；B12R 用例按纯追加规则逐字节保留，注记修复属后波）。
- B12R 残留注记 `tests/verify.rs:232-235`（"torn table page … fails verify outright"）：门后已 stale，自审未编号注记确认；同上留后波（纯追加规则不许动旧用例）。
- `session.open` 拒收坏库（头页/元数据页撕裂）仍无报告可拿：`verify` 无连接故无报告可测，属已知挂账（B12R 同款），不在本批。
- `session verify` 有 error 级发现时退出码仍 0（Q4 实测 EXIT=0）：退出码语义待用户裁，本批只记录不动。

## 风险

- 门谓词 `!findings.is_empty()` 与"integrity 出发现"等价，依赖"门上游唯一写者是 `check_integrity`"（注释已钉）。后波若在门上游加新检查/新 push，门会把它们的发现也当短路条件——注释是唯一的护栏，无机检。接受：当前门上游确唯一，后波加检查时读到注释即知。
- 夹具依赖 pinned rusqlite（bundled）+ 固定行内容下 `photos` rootpage 落点；任一变则预检 `panic!` 大声失败，不静默过（B12R 同款纪律）。
- 时间盒：13:45 派出；设计两轮约 6 分钟；实现 + 自跑反向对照约 8 分钟；自审约 4 分钟；Q4 约 5 分钟；全套约 12 分钟。未触发取舍（Q4 已跑）。

## 自审处置

自审 `PASS / 0 error + 1 minor`（`B12V-review.log`，三样：首行/1 条/UTF-8 全过）。

| 日志编号 | 内容 | 处置 |
|---|---|---|
| MINOR-1 | 模块级文档 5–8 行"runs every check"门后不精确，一行措辞 | 接受但不修：`verify.rs` 允许范围是 `verify_session` 的控制流与文档注释，模块级文档属范围外；挂账留后波（见上） |
| 未编号注记 | B12R 旧注记 232–235 门后 stale；Q3a/Q3b 同红签名属预期 | 前者挂账（纯追加规则不许动旧用例）；后者设计已写明，无需处置 |

自己补的意见（日志外，另列）：无。门位置/单追加点/rustdoc/SESSION 两句/预检镜像/`unlocked=false`/旧用例零 diff，自审已逐项核过（日志第 6–14 行），本 lane 不再复述。

## 验收清单

- [x] Q1：短路 + 文档注释 + `docs/SESSION.md` Verify 一节一句。
- [x] Q2：新用例纯追加，既有用例断言不动；B12R 索引用例不动。
- [x] Q3：(a)(b) 真实输出贴进报告；两处还原后 `git status --porcelain` 干净、`cargo test -p lightamer-catalog --test verify` 全绿。
- [x] Q4：CLI 实跑完整输出 + 退出码（只记录不改）。
- [x] 全套校验逐项真实命令与结果。
- [x] 报告 + 设计评审 + 自审日志齐；两提交；零 push；临时目录/进程清零。

## 全套校验（逐项真实命令与结果）

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=69% swap=?M disk=?GB)`，exit 0（13:54）。
- `CI=1 cargo build --workspace --all-targets --locked` → exit 0（4m12s；`/tmp/b12v-build.log` 全文 `warning|linker|duplicate` 命中 0）。
- `CI=1 cargo rustc -p lightamer-catalog --test verify --locked -- -C debuginfo=0` → 强制重编 `warning|error` 命中 0（构建新鲜看不到警告，按任务书强制重编核）。
- `CI=1 Scripts/rust-test.sh` → `tests total passed=1429 failed=0 ignored=48`，exit 0（约 12 分钟；基线 1428 + 本批 1；日志全文 `warning|linker stderr|duplicate symbol` 命中 0；内含 fmt 检查 + workspace clippy `-D warnings` 六 lint，全过）。
- `CI=1 cargo fmt --all --check` → 干净（实现后 + 提交前各跑一遍）。
- `RUSTDOCFLAGS="-D warnings" CI=1 cargo doc --workspace --no-deps` → exit 0。
- `CI=1 cargo xtask layers` → `OK: 31 crates, no layering violations.`；`check-order-sync` → OK（97 modules）；`check-no-iop-names` → `OK (97 names, 4 roots clean)`；`check-ashift-manual` → OK（13 manual fields）；`check-oracle-symbols` → OK（3 archives, 455 symbols, no duplicates）。
- `CI=1 cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`，exit 0。
- `CI=1 Scripts/rust-budget.sh` → `overall PASS`，exit 0（`target/` 16479MB ≤ 20GB；iop-color check 1s UNRELIABLE advisory 一处，机器负载口径，与 B12R 同类）。

## 塔台收割记录（2026-12-08 14:26 → 14:58；本节是塔台写的，上面各节保持 lane 原文）

- **结论**：收下。上一条 lane 欠的「对照不成立」补上了——塔台自己做的两个反向对照都成立。
- **塔台自己跑的**（最终提交；代码同 `9c212430`）：`verify` 测试 6 / 6；全套 **1429 / 0 / 48**（测试二进制 145 个、文档测试 30 组），`rust-test.sh` 全程 718 秒（含反向对照后的重编），零警告行；rustdoc、五个 xtask 检查、`cargo deny check` 四项、预算门（`target/` 16.5 GB）全过。
- **反向对照两处，都成立**：(a) 短路去掉 → 恰好 `verify_reports_torn_table_page_as_integrity_finding` 变红（5 过 1 败，`Err: database disk image is malformed`）；(b) `check_integrity` 的 `Err(source)` 那一支改成静默返回 → 同样恰好这一道变红。两处还原后 `git status` 干净。
- **CLI 实跑**：撕 `photos` 表页 → `line 2: session.verify ok outcome={"count":1,"findings":[{"code":"integrity","detail":"database integrity check refused: database disk image is malformed","repair":"session.restore","severity":"error"}]}`，退出码 0；撕 `favorites` 索引页的输出与修复前相同。
- **评审日志三份核对**：首行 `NO-GO / 7 issue`、`GO / 1 issue`、`PASS / 0 error + 1 minor`；带编号条数与首行一致（7 / 1 / 1）；处置表按日志编号 1:1；三份都是合法 UTF-8（`perl -MEncode`）。自审实例自己跑的两个反向对照，输出在日志里，与塔台的结果一致。
- **边界**：只动了允许的三个文件加报告与三份评审日志；没有提交 prompt。
- **小项**：过时的注释两处（上面挂账节列的）归清理批；`session verify` 有 error 级发现时退出码仍是 0，待用户裁。
