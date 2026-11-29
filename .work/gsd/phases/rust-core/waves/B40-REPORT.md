# B4-0 执行报告：流式跨格式段（续做 lane 收口）

## -1. 盘点（续做 lane 接手时，HEAD=`fe73dc52`）

| 原任务书条目 | 状态 | 依据 |
|---|---|---|
| 要做 1：流式跨格式段（每段一对暂存、无过渡平面、多段） | 做了 | `stream.rs` diff：`ensure_segment_room` + `run_stream_piece` 分段循环 + `render_stream_from` 组 `formats[]` |
| 要做 2：规划按最大 bpp、按格式记账、落盘终格式确认 | 做了 | `planning_bpp=max(150,…)`、段对 `stream_alloc`、§2 落盘确认段 |
| 要做 2：200MP 内存测量（`/usr/bin/time -l` 常驻+占用） | 没做 | §3 留 XXX 占位；`stream_200mp_format_change_reports_peaks` 已写但未跑 |
| 要做 3：其余拒绝照旧在分配前、删 `FormatChange` | 做了 | 变体+Display 臂+拒绝循环三处删；`git grep FormatChange -- crates apps` 零命中已亲核 |
| 测试：条带 200MP 逐字节 | 做了 | `format_change_streams_strips_bitwise_at_200mp`，pipeline 137 全绿时已过 |
| 测试：方块（变化后 overlap≠0）逐字节 + 边长钉 150 规则 | 做了 | `format_change_streams_blocks_bitwise`（边长 1000、4 块、四角坐标） |
| 测试：多次换格式逐字节 | 做了 | `double_format_change_streams_bitwise`（三段对、终格式单通道断言） |
| 测试：预算记账（分类型+分配前判定） | 做了 | `second_segment_pair_fails_typed_before_it_allocates`（trace [1,0,0]） |
| 测试：取消（归还+清落盘） | 做了 | `cancel_after_format_change_returns_budget_and_spill`（已推 1 块后取消） |
| 测试：旧流式测试零改动全过 | 做了 | 除任务书明令转换的一处（拒绝测试改条带正向）外无旧测试 hunk；pipeline 137 通过亲核 |
| 验收：管线 clippy 复验 / 全量测试 / 五演示 / 文档 / xtask / deny / fmt | 没做 | 前 lane 在后台 clippy 在飞时结束（`B40.log` 末行） |
| 报告后半（§3 数、§5、§6）/ 提交 / 自审 | 没做 | §3/§5/§6 占位；工作树未提交；无复审日志 |

结论：生产代码 + 6 测试 + 文档改完且管线自绿；验证、测量、报告、提交、自审归本 lane。半成品不推倒：本 lane 零生产代码改动（除非复审发现）。

- 续做 lane：接手 HEAD `fe73dc52`，起始 HEAD 上同（`45e53fde` 系前 lane 开工时；中间落了 UP1-d 收口与记账提交，见 §-1）。
- 技能：`ponytail`（full）+ `rust-best-practices`（取舍见 §0）。
- 合成数据；未碰照片库；未读 darktable 工作树。
- 本段只动管线，不转写模块；C 边界：无 C 改动。

## 0. 取舍（Ponytail / Rust 实践）

- 公开项 `///`，其余注释只写为什么；错误走既有 `RenderError` 变体，无新错误类型；不引新依赖。
- 不跟「一测试一断言」（沿既有按维度列断言风格）与类型状态（段状态是运行时值，走分类型内部错误）。
- 没人要的不写：`plan_stream` 签名不动（调用方传入取大后的 bpp，旧测试零改动）；`stage_piece_input` / `crop_piece_output` / `emit_stream_piece` / `StreamSink` 零改动（本来就按帧格式算）；无过渡平面（§1）。
- 预检与分配的边界：准入拒绝照旧全部发生在分配前；预算沿用"先扣费后分配"（`budgeted.rs`），段对的扣费失败即分类型 `OutOfBudget`，不另造预检（§3）。

## 1. 格式段：怎么切、暂存怎么分配和记账

- 切段（`render_stream_from`）：从 `req.image.format` 起穿整条链的 `output_format`，得每平面线格式 `formats[0..=n]`（输入 + 每节点一输出）；`run_stream_piece` 内把相邻等值合并为段（`seg_of`）。纯计算，零分配。单通道→四通道→单通道切三段，不按格式名合并。
- 暂存（`StreamScratch` 结构不动）：每段一对，`Vec<Option<StreamScratch>>` 下标即段号，`ensure_segment_room` 按段内栅格格式分配、按 `gw×gh` 放大区（输入整链余量放大，两输出面同区）。段按链序懒分配：前段失败后段永不分配。
- 跨段读写：变格式节点从上一段头平面读、往下一段的 `a` 平面写（该段本块首写，`a` 必空闲），无过渡平面；段内节点交替读写。块收尾从末段头平面裁（`emit_stream_piece` 不动，宿平面恒为最终格式）。
- 状态：每节点 `process` 前 `state.set_input(本节点输入线格式)`（与整帧一致；旧代码每块只设一次，单格式链下逐位同值，多段链下游才读到对的通道数）。
- 记账：每对按自己格式经 `stream_alloc` 从预算领；规划 bpp 取 `max(STREAM_BYTES_PER-pixel=150, 链里最大格式字节数)`——现行最大 16，150 恒占优（偏保守，块只小不大）；注释写明 150 是四通道链量出、单通道段偏保守沿用。

## 2. 规划和拒绝各改了什么

- 规划（`plan_stream`、`block_side`）：零改动。`render_stream_from` 传入取大后的 bpp；`plan_stream` 仍是纯函数，不碰预算与缓存。
- 拒绝：删 `StreamRefusal::FormatChange`（变体 + Display 臂 + `render_stream_from` 内拒绝循环）；其余拒绝（整图统计、代理统计、几何变化、重叠矛盾）一字不动，照旧在分配前。落盘上限拒绝在 `StreamSink::new_with_format`（不动）。
- 落盘确认：宿平面由 `emit_stream_piece` 按收尾帧格式分配 = 最终格式；`StreamSink::push` 校验 piece 格式 == 宿格式（B3-0a 已有）；引擎侧 `chain_output_format` + `new_with_format`（B3-0a §6）已是最终格式，无需改引擎。

## 3. 内存

- B1d-b 同尺寸数（引擎路，`B1db-REPORT.md` 上限表，16GB 发行版 `stream-demo --mp` + `/usr/bin/time -l`）：条带 200MP（202 块）峰值常驻 4.58GB，方块 200MP（56 块）峰值常驻 7.02GB（含引擎侧整帧输入 + 落盘拼装；多租户负载下波动属 VM 噪声）。
- 本段（管线直连 + 落盘宿，`stream_200mp_format_change_reports_peaks`，release，单模式单进程，`LIGHTAMER_STREAM200MP_MODE` 分两次跑，load 约 4-5，`guard_ok=true`，命令与输出原文见 §6）：
- 条带（157 块，链 [增益→展开→增益]）：maximum resident set size = 2832416768 字节（2.64GB），peak memory footprint = 881872088 字节（841MB），5.05s。
- 方块（50 块，链 [增益→展开→8px 模糊]）：maximum resident set size = 2629320704 字节（2.45GB），peak memory footprint = 1371474248 字节（1.28GB），22.02s。
- 构成：输入单通道帧 800MB + 映射输出 3.2GB（mmap 宿，常驻只计触过的页，故峰值常驻远小于 4GB 名义）+ 工作集（条带约数十 MB，方块约数百 MB）+ 分配器滞留。与 B1d-b 的差 = 本段无引擎侧整帧 RGBA 输入复本与整帧拼装（B1d-c 起引擎亦直流），且落盘阈值/块划分不同（本段条带 157 vs B1d-b 202），非行为差异。
- 块数注：条带 157 = `ceil(10000/STRIP_ROWS)` 固定行带划分，与预算无关（故 §4 测试 8GiB 与本节 16GiB 机配额同为 157）；方块 50 = `block_side` 在该预算、余量 8、bpp 150 下的划分；两数皆由测试内断言钉住，非手算。

## 4. 测试（每个钉什么）

- `format_change_streams_strips_bitwise_at_200mp`（条带，原拒绝测试改正向）：200MP 单通道经 [增益→展开→增益]（overlap 全 0），157 条带，流式与整帧逐字节相等（检查宿， pieces 逐块比对后丢弃，不二次拼装）；钉模式/块数/每节点 157 次调用。
- `format_change_streams_blocks_bitwise`（方块）：[单通道 3×3 均值→展开→四通道 3×3 均值]（余量 1+0+1=2），边长 1000（`isqrt(605M/4/150)-2×2`；若按 16 算应为单块 3070，故 4 块即钉住 150 取大规则），四角输入区坐标 + 流式与整帧逐字节相等。
- `double_format_change_streams_bitwise`（多次换格式）：单通道→四通道→单通道三段对，条带，流式与整帧逐字节相等（含最终单通道格式断言）。
- `second_segment_pair_fails_typed_before_it_allocates`（预算记账）：204,800 字节预算 = 单通道对 102,400 + 余 102,400（不够第一张四通道面 204,800）；得 `OutOfBudget`，trace 为 [1,0,0]（增益跑一次、展开零次）→ 证四通道对按 16B/px 扣费且失败在分配前；预算/缓存归零。
- `cancel_after_format_change_returns_budget_and_spill`（取消）：3 条带，第二块检查处取消；已推送 1 块（证换格式之后），`Cancelled`，预算/缓存归零，宿目录零残留。
- `stream_200mp_format_change_reports_peaks`（默认不跑）：200MP 条带/方块双模式落盘计时（`LIGHTAMER_STREAM200MP_MODE` 选单模式），见 §6。
- 旧测试：流式既有测试一字未改，全过（`mono_stream_matches_whole_frame_bitwise` 等）。

## 5. 没做的 / 缺口

- 无。原任务书三条 + 六测试 + 验收清单逐项闭门（§6）。`B40.log`/`B40-2.log` 系前 lane 落盘的临时日志，未入提交、未删除（非本 lane 所建）。

## 6. 验收（命令和输出原文）

- 守卫（构建前）：`Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=61% swap=?M disk=?GB)`，EXIT=0。测量前复核两次皆 PASS（free=34%/36%）。
- 构建：`cargo build --workspace --all-targets --locked -j6` → `Finished dev profile [unoptimized + debuginfo] in 1m 57s`，EXIT=0。
- 管线：`cargo test -p lightamer-pipeline --locked -j6` → `137 passed; 0 failed; 4 ignored`，EXIT=0（含 5 新增正向 + 1 新增 ignored）。
- 全量：`cargo test --workspace --locked --no-fail-fast -j6` → 两轮皆 EXIT=0；第二轮汇总 `suites=107 passed=917 failed=0 ignored=9`（上一段 UP1-d 终值 913/8：删 1 拒绝测试 + 新增 5 正向 = 917，新增 1 ignored = 9）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` → `Finished dev profile in 1m 17s`，EXIT=0。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` → 零警告，EXIT=0。
- 格式：`cargo fmt --all --check` → EXIT=0。
- xtask 三件：`cargo xtask layers` → `OK: 30 crates, no layering violations`；`check-order-sync` → `OK (97 modules, fixture .../dt-order-679d594f5d.json)`；`check-no-iop-names` → `OK (97 names, 4 roots clean)`。
- 供应链：`cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`，EXIT=0（直连取到公告库，未用代理）。
- 五演示（逐个串行）：`rust-session-demo.sh` / `rust-history-demo.sh` / `rust-render-demo.sh` / `rust-decode-demo.sh` / `rust-stream-demo.sh` 皆 `demo: ALL GREEN` 且 EXIT=0；无「测不准」、无守卫拦截（stream demo 附带 `peak rss = 2078MB`）。
- 拒绝变体清零：`git grep -n 'FormatChange' -- crates apps` → 零命中（exit 1）。
- 文档：`docs/PIPELINE.md`「行带流式」+「预算」+ 状态三处已改（§1/§2 对应语义）。
- 路径门（待 squash 后复核）：预期 `git show --name-only HEAD` = 4 文件（`crates/lightamer-pipeline/src/stream.rs`、`docs/PIPELINE.md`、本报告、`B40-review.log`）；复审已实测 crates/docs 下 diff 仅前两者、`Cargo.lock` 零改动、apps 无改动（`B40-review.log` minor-2）。squash 后实测见 §7 末。
- 依赖：零新增依赖，`Cargo.lock` 零改动（`git diff --stat` 无该文件）。
- 内存（release 测试二进制直跑，`--ignored --exact stream::tests::stream_200mp_format_change_reports_peaks --nocapture`）：
- `LIGHTAMER_STREAM200MP_MODE=strip /usr/bin/time -l <binary>` → `test result: ok. 1 passed`（5.05s）+ `2832416768 maximum resident set size` + `881872088 peak memory footprint`。
- `LIGHTAMER_STREAM200MP_MODE=block /usr/bin/time -l <binary>` → `test result: ok. 1 passed`（22.02s）+ `2629320704 maximum resident set size` + `1371474248 peak memory footprint`。

## 7. 复审

- 自审：`omp -p --auto-approve` 只读实例（隔离：四份产物 + stream.rs 上下文；未读过程文件；未构建/测试/跑 cargo；唯一写动作 = 复审日志本身），结论见 `.work/gsd/phases/rust-core/waves/B40-review.log`，结论头 `PASS / 0 error + 2 minor`。日志一个字未改。
- minor-1（§-1 旧测试行与 diff 矛盾：diff 含恰一处旧测 hunk，即任务书明令转换的拒绝→正向）→ 本表该行依据改写为「除任务书明令转换的一处外无旧测试 hunk」。
- minor-2（§6 路径门系前瞻陈述，squash 尚未发生）→ 改写为收口要求（预期 4 文件）+ 复审已实测部分，squash 后实测闭门（见下）。
- 观察（不计数）：单节点/头/尾换格式链形无测试钉住，复审已逐臂读核正确，建议 B4 波补单节点正向测——非本波范围，不跟。
- 修完重跑（报告两行措辞改动后，第 2 步整套）：构建 EXIT=0；全量 `suites=107 passed=917 failed=0 ignored=9` EXIT=0；六 lint EXIT=0；文档零警告；fmt EXIT=0；xtask 三件 OK；deny 四 ok；五演示皆 ALL GREEN；FormatChange 零命中。代码零改动，重跑数字与 §6 初轮一致。
- 路径门实测（squash 落定后）：`git show --name-only --format="" HEAD` = 本报告 + `B40-review.log` + `crates/lightamer-pipeline/src/stream.rs` + `docs/PIPELINE.md`，4 文件无多无少；`Cargo.lock` 未在其中；零 push。
