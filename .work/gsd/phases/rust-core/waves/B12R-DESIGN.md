# B12R 设计节（先行，评审后再实现）

> 时间盒 3h（派出 2026-12-08 12:00 CST）。只改任务书 §0.3 路径。会话只建 `/tmp`/`$TMPDIR` 下 `b12r-` 前缀。

## Q0：`WorstSample` 排序（先做，单独提交）

- 现状：`Ord::cmp = (diff, serial)` 升序。`worst_samples` 用 `BinaryHeap<Reverse<WorstSample>>`（最小堆，堆顶 = 最小 kept，超 `n` 即弹堆顶）。
  同差边界上堆顶是序号小者 → 被挤掉的是序号小、留下序号大。终排 `sort_by(diff 降、serial 升)` 是对的，所以 bug 只在"留谁"不在"怎么排"。
- 改法：`Ord::cmp = self.diff.cmp(&other.diff).then_with(|| other.serial.cmp(&self.serial))`（差值升序、序号降序）。
  堆顶 = 差值最小、或同差中序号最大 → 挤掉的正是应丢的序号大者；终排不动。`PartialEq`（`(diff,serial)` 相等）不动，与新 `Ord` 一致（相等 ⟺ 两维相等）。
- 单测（模内追加，既有不动）：三同差样本（serial 0/1/2，diff 全等，构造 `Image` 直测不走 PNG）取 2 → 断言返回 serial 0、1（长度 2 + 终排差降序 serial 升序）。
  反向可验：改坏即红（B11-6 同款手法）。
- 另：`apps/lightamer-cli/README.md` 第 10 行 `curve-demo` 行首多一空格，删掉。`cmp` 不带开关输出不变（`format_*` 不动）。

## Q1：CLI 会话子命令（七条）

- 用法（选项名照引擎参数名；`--path` 是 CLI 定位器，非引擎参数）：
  `session new --name N --parent D` / `session open --path P` / `session close --path P` /
  `session verify --path P` / `session backup --path P --dest D [--include-trash]` /
  `session restore --backup B --dest D` / `template save --path P --name N`。
  即 `lightamer-cli session …` 与 `lightamer-cli template …` 两组位置参数（`session`/`template` 为首位置参数，其后动词）。
  偏离说明：任务书用法行没给 close/verify/backup/template.save 定位器，但单调用恒 fresh engine，
  无定位器则这四条成功路径不可达（恒 `NoSession`）；`--path` 是使子命令可用的最小加法（CWD 隐式定位不取：
  脚本换目录即错，不如显式）。`run --file` 仍是多调用流程的路。
- 单一执行路径：`commands.rs` 新增两个 `pub fn`（同一原语 `run_one_line` + `drain_jobs`/`flush_job_events`，
  同一 outcome 行格式 `line N: …` 与 `failed` 计数；`run_file` 单行循环体一字符不动；`main.rs` 不写第二套引擎逻辑）：
  ① `run_single_call(id, params, sink)`——fresh engine 上一次引擎调用 + 排空（给 `new/open/restore` 三条建立者；
  `open` 的扫描作业同样排空；结束不显式 close，与 `run_file` 尾同样 drop 语义）。
  ② `run_session_call(path, id, params, sink)`——fresh engine 上 `session.open{path}` + 排空 → `id(params)` + 排空 →
  `session.close{}` + 排空（中间失败仍走 close，保证锁释放；行号 1/2/3 递增）。给 `close/verify/backup` +
  `template.save` 四条（`close --path P` = open 后即关，效果即 checkpoint + 释锁）。
  `hold` 不暴露（单调用无 `--hold`；双开演示的 holder 沿用 `run --file --hold` 的那一步保留）。
  `main.rs` 只做参数拼装（缺参/坏参 → `Failure::Usage` exit 2）+ 调用上二者之一 + `failed>0 → Failure::Check`。
- `--include-trash` 接线约束：先 `present("--include-trash")` 分支再读值（裸 flag 即 `true`；`Args::value()` 对裸 flag
  直接返 `Usage`，不许照抄）；显式值仅接受 `true`/`false`（大小写不敏感），其它值 → `Failure::Usage`（exit 2）。
- `--include-trash`：`present("--include-trash")` 且无值 → 传 `true`；`--include-trash=false/true` 显式值 → 传对应布尔；
  缺席 → 不传该键（引擎 `flag_opt` 缺省 `true`）。即命令行只表达"带"（显式或缺省），"不带"（`false`）仍走
  `run --file` JSONL。HELP 与文档写明这一句，不发明 `--no-include-trash`。
- 互斥/失败呈现（三者皆同一 outcome 行 `line N: <id> FAIL <reason>`（stdout）+ `Failure::Check`（stderr，exit 1），
  与 `run --file` 同形；用法错 → `Failure::Usage` exit 2）：定位器四条先 `session.open{path}`——坏路径/无会话即此行
  FAIL（如 `Missing`/`BadPath`，`verify --path <不存在>` 即此）；跨进程双开走 `InUse`
  （`"session … is already open in …"`，前台 `open` 拒）；进程内 `Disabled`（草稿语义）单调用永不可达。
  `NoSession` 只在 `run --file` 路出现，子命令路不测它。
- 测试（新建 `apps/lightamer-cli/tests/session_cmds.rs`，经 `env!("CARGO_BIN_EXE_lightamer-cli")`，全程 `b12r-` 临时目录，
  `LIGHTAMER_APP_SUPPORT_DIR` 指临时目录）：`new` → `verify --path`（`count==0`）→ 占位文件 →
  `backup --path --dest` → `restore --backup --dest` 第三位置 → `open` 恢复包 + `verify --path` + `close --path`；
  `template save --path --name` 落文件；holder 并发下前台 `session open --path` 被拒（exit 1 + `already open`，跨进程
  `InUse`：holder 用 `run --file --hold` 在飞）；`verify --path <不存在>` 被拒（exit 1，`Missing`）；
  HELP 含七条字样；`commands` 清单不断言（既有测试不动）。
- 文档：`README.md` + `docs/SESSION.md` 的 CLI 一节两条路并写：`run --file` = 批量/确定性/CI（多行一次跑完、逐行排空作业）；
  子命令 = 交互/单步（一次一行、同一输出格式）。演示脚本改写见下。

## Q2：页内损坏夹具经 `verify` 检出

- 先查路径（2026-12-08 实测冻结）：27 页小库 `rootpage` 落点：`_meta`=2、`sqlite_autoindex__meta_1`=3、`photos`=4。
  页 2/3 首 2 字节翻转 → `open` 拒绝（`ensure_session_meta` 读 `_meta` 撞墙）；页 4（`photos` 表页）首 2 字节翻转 →
  `open` 放行但 `verify` 整体 `Err`（表坏后 `check_dangling` 等内容检查的 `SELECT` 同样撞墙——报告仍出不来）。
  夹具取**索引页**（`sqlite_autoindex_favorites_1` 的 `rootpage`，查表得、不硬编码；本固定内容下为页 27）：
  表页完好 → 内容检查全过，`integrity_check` 报 `Tree 27 page 27: btreeInitPage() returns error code 11`，
  `verify` 返回报告且仅一条 `integrity`/error/`session.restore` 发现（CLI 实测 `count==1`）。
- 实测反转（红线 3 例外触发）：放行后 `verify` 并**没有**报出 `integrity` 发现——`check_integrity` 的
  `prepare/query_map/collect` 在坏页上直接返回 `rusqlite::Error`，`verify_session` 整体 `Err`，
  引擎 `session.verify` 落为 FAIL（无报告）。即"页内损坏这种情况现有的 finding 报不出来"，符合红线 3
  "只有…才许动 `src/verify.rs`" 的例外条件。动法：`check_integrity` 内把 integrity_check 查询自身的失败
  兜成一条 `integrity`/error/`session.restore` 发现（detail 含 sqlite 原文），仍只读（`prepare` + 行读，
  零写）；`verify_session` 签名与其它检查不动，`run_verify`/引擎语义不动，表/迁移/锁不动。
  `SESSION.md` 的 Verify 表已定义 `integrity | error | session.restore | integrity_check 非 ok`——查询被拒即"非 ok"。
  review-4 GO / 0，已按点头实现。
- 夹具做法（确定、可重复）：建会话 → 写固定行（复用 `verify_healthy_session_reports_nothing` 配比：
  快照 `{"process": 1}` + 照片 `(uuid-1, Capture/a1.arw, kind 0, current_hash=h1, process=1, cursor=0)` +
  步 `(photo 1, idx 0, label 'import', hash h1)` + 落盘 `Capture/a1.arw`）→ `checkpoint`（WAL 落盘；`drop` 释锁，
  目录由 `ScratchDir` 清）→ 拷库文件到第二根（同名 `Torn/Torn.lmsessiondb`，库名须配目录名；照片文件同行）→
  在**页内**改字节：上述索引页首 2 字节异或 `0xFF`（偏移 `(rootpage-1)*page_size`，两值皆读出、不硬编码；
  前 100 字节与第 1 页不动）。预检：该拷贝上 `PRAGMA integrity_check` 非 `ok`（行非 ok 或查询被拒皆算撕裂），
  否则 `panic!`（夹具构造失败大声报）。
- 反向对照：同一份库不损坏 → 同一 `verify_session` 零发现。两步都记报告（`integrity_check` 原文 + `finding.code`）。
- `src/verify.rs` 动否：**动**（红线 3 例外已触发，review-4 GO / 0，已实现）：只动 `check_integrity` 一处——把
  integrity_check 查询自身的 `rusqlite::Error` 兜成 `integrity`/error/`session.restore` 发现；其余检查、
  `verify_session` 签名、`Finding` 形状、引擎 `run_verify`、表/迁移/锁都不动。

## Q3：备份恢复后全表行哈希全等

- 辅助函数（`tests/backup.rs` 内新增，不动 `db_row_counts`）：`db_row_hashes(db) -> Vec<(String, u64)>`，
  九表同序（`_meta/photos/snapshots/history_steps/keywords/photo_keywords/albums/album_photos/favorites`），
  每表 `SELECT * ORDER BY rowid`（schema v1 全表有 rowid，顺序即落盘序；列序即 schema 序，v1 冻结故稳定），
  逐列按类型规范成字节后喂 FNV-1a 64：`NULL→0x00`；整数→`0x01 + BE64`；实数→`0x02 + BE64(bits)`；
  文本→`0x03 + BE64(len) + utf8`；BLOB→`0x04 + BE64(len) + bytes`。初值 `0xcbf29ce484222325`，步进 `*0x100000001b3`。
- FNV 选址：**测试文件内手写 15 行**，不用仓内既有。理由：既有稳定哈希是领域型的
  （`lightamer-history::PhotoSettings::hash64` 只啃规范 JSON；`history_store` 快照键同源），不是字节槽；
  复用会把行编码绑到设置类型（`catalog` 已依赖 `history`，故不是新增 Cargo 边的问题）。手写 FNV 常量与
  `settings.rs:488-495` 同源并注释出处。`std::hash::DefaultHasher` 禁用（进程内随机种子，跨进程不稳定）。零新依赖，`Cargo.lock` 不动。
- 断言：`backup → restore_package` 后 `db_row_hashes(源) == db_row_hashes(恢复)` 九表全等（原有行数比对保留）。
- 反向对照：恢复后往源库 `photos` 插一行 → `photos` 表哈希不等、其余八表仍等。记报告。
- WAL 行问题（只查不改）：既有用例在备份前故意留一行在 WAL（不断言落盘），`backup_session` 先经
  `copy_package` 的 `checkpoint_src=true` 合并 WAL，再由 `copy_database` 从已合并源在线拷，
  故恢复库含该行 → 行哈希与源库等。新增的哈希测试直接复用该场景断言之，报告写明等/不等实测读数。

## 评审意见 → 处置（初评 NO-GO / 8 → 复评 GO / 0 → 三评 GO / 0 → 四评 GO / 0，2026-12-08）

| 编号 | 处置 |
|---|---|
| ERROR-1（无会话 verify 断言子串） | 接受：测试断言改为 `no session is open`（`NoSession`）；互斥节已重写三档，测试节同步。 |
| ERROR-2（顺序 new→new 拒态不可达） | 接受：拒态场景改为 holder 并发 + 前台 `session open`（`InUse`/`already open`）；顺序 new→new 不测。 |
| MINOR-1（裸 flag 陷阱） | 接受：已补接线约束行（先 `present()` 分支；显式值仅 `true`/`false`；其它 → `Usage` exit 2）。 |
| MINOR-2（Q2 固定行配比） | 接受：已点名复用 healthy 用例配比（process 对齐/cursor 0/label `import`）。 |
| MINOR-3（WAL 合并归属） | 接受：合并 WAL 的是 `copy_package` 的 `checkpoint_src=true`；Q3 措辞已改。 |
| NIT-1（跨 crate 措辞） | 接受：理由收紧为语义耦合；`catalog` 已依赖 `history`，无新增 Cargo 边。 |
| NIT-2（分支 B 断言放宽） | 接受：若落拒绝分支只锁 `is_err` + 原文记报告。 |
| NIT-3（技能冲突记一笔） | 接受：记报告「技能建议 X，本仓 Y，按 Y」（ohmyrust 要评审跑 audit/gate，任务书禁跑，以任务书为准）。 |
| Q1-追加（`--path` 定位器，复评后自查发现） | 单调用恒 fresh engine，无定位器则 close/verify/backup/template.save 成功路径不可达（恒 `NoSession`）；加 `--path` CLI 定位器（非引擎参数）：`new/open/restore` 走 `run_single_call`，其余四条走新增 `run_session_call`（open→目标→close 三段行号 1/2/3，同一原语同一格式）；用法/互斥/测试/演示四节已同步。review-3 GO / 0。 |
| Q2-例外（`check_integrity` 兜查询失败为发现） | review-4 GO / 0，已实现；夹具页随后从表页换为索引页（表页撕裂使后续内容检查整体 `Err`，仍报不出报告——同属"报不出来"；索引页才是可报告的撕裂位；例外 substance 不变，此细节由自审覆盖）。 |

## 改动面

- Q0：`apps/lightamer-cli/src/cmp.rs`（`Ord` 一处 + 模内单测一道）+ `apps/lightamer-cli/README.md`（1 空格）。
- Q1：`apps/lightamer-cli/src/commands.rs`（+`run_single_call` + `run_session_call`）+ `src/main.rs`（HELP/接线/分发）+
  `apps/lightamer-cli/tests/session_cmds.rs`（新建）+ `apps/lightamer-cli/README.md` + `docs/SESSION.md`（CLI 一节）+
  `Scripts/rust-session-demo.sh`（子命令重写 + 保留一步 `run --file`）。
- Q2：`crates/lightamer-catalog/tests/verify.rs`（追加 1 用例）+ `crates/lightamer-catalog/src/verify.rs`（红线 3 例外：只动 `check_integrity`，查询失败兜为 `integrity` 发现；review-4 GO / 0）；
- Q3：`crates/lightamer-catalog/tests/backup.rs`（追加 helper + 2 用例：全等 + 反向）+ `tests/common/`（若需行插入 helper 则追加新函数，不动旧函数）。
- 不动：引擎、建表/迁移/锁/备份实现、其余 crate、`Cargo.lock`/`Cargo.toml`、其余 Scripts、`VERIFY.md`、`PLAN-*.md`。

## 演示改写对照（步骤不减）

- 1 建会话：`session new` 子命令；2 校验：`session verify --path`；3 占位同前；4 备份：`session backup --path --dest`；
  5 恢复：`session restore` + `session verify --path`；6 双开：holder 沿用 `run --file --hold`（保留的 file 路）+
  前台用 `session open --path` 子命令验拒 + 强杀重开用子命令；7 认领：`session open --path` 子命令；8 清场同前。

## 技能与扫描

- 三技能已读（见报告）；`ohmyrust audit` 对改动的每个 crate 跑分发器调用，输出与逐条处置记报告。

## 风险

- 页损坏候选 8 试全 `ok`（SQLite 对纯载荷改动不敏感）：换单元指针/页头候选已覆盖最敏感处；仍全 ok 则改动 Freeman 位图页，
  再不行如实报 Q2 降级（行级损坏夹具 + `integrity_check` 机理说明），不硬凑。
- 子命令与 `run --file` 输出漂移：同一 `run_one_line`/`drain_jobs` 原语 + 新建端到端测试钉 `session.* ok`/`FAIL` 字样。
- 时间盒：按 §4 取舍（演示 → Q3 → Q2 → 文档），Q1 + 测试 + 设计评审不舍。
