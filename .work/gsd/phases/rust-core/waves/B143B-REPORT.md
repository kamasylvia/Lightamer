# B14-3b 报告（流式均匀混合 + 引擎代际用例 + 文档）

## 0 摘要

- 时间盒：23:45 开工，01:15 收官（**90 分钟**，线内）；主提交 `c8e1aa53`（流式均匀混合）与 `cd4d5071`（引擎代际用例）在 00:20 落地，两轮自审的处置提交 `7c9f4e94`、`e134c2c2` 在 01:12 前落地；收尾提交 = 本报告 + 三份评审日志。
- 提交清单：
  - `c8e1aa53` feat(pipeline): blend uniform settings inside streamed pieces——`crates/lightamer-pipeline/src/stream.rs`、`crates/lightamer-pipeline/README.md`、`docs/PIPELINE.md`。
  - `cd4d5071` test(engine): pin render generations for masked renders——`crates/lightamer-engine/tests/render_jobs.rs`（只加测试）。
  - `7c9f4e94` fix(pipeline): address the B14-3b self-review——自审 4 minor + 2 note 的处置（文档理由、拒收文案、Lab 用例换 LabGain、format-change 用例注释、引擎 calls 断言）。
  - `e134c2c2` test(pipeline): address the B14-3b second self-review——第二轮 3 minor 的处置（旧口径注释、删 ULP 断言、引擎 calls 时序去竞态）。
  - 收尾：`docs(rust-core): record the B14-3b lane`——本报告与 `B143B-design-review.log`、`B143B-review.log`、`B143B-review-2.log`。
- 各 crate 读数（`CI=1`）：
  - `cargo test -p lightamer-pipeline --lib --locked -- stream blend` → **65 passed / 0 failed / 2 ignored**（改动前 61/0/2；净 +4 条：三条逐位 + 一条正对照，旧 `blended_nodes_refuse_streaming` 改写为 `masked_nodes_refuse_streaming`）。
  - `cargo test -p lightamer-engine --lib --locked` → **126 passed / 0 failed / 0 ignored**（与基线逐值一致）。
  - `cargo test -p lightamer-engine --test render_jobs --locked -- latest supersede blend mask` → **5 passed / 0 failed**（含新用例）。
  - 静态门：`CI=1 cargo fmt --all --check` 绿；clippy（`-p lightamer-pipeline -p lightamer-engine --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented`）绿；`CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-pipeline --no-deps --locked` 绿；`CI=1 cargo xtask check-no-iop-names` → `OK (97 names, 4 roots clean)`。
- 全套：**未跑**。跑前读数（00:33 实测）：`vm.loadavg` = 4.79（< 5，过）；可用内存 = free 3526 + inactive 232110 + speculative 287 页 × 16384 ≈ **3.6 GiB**（线是 6 GiB，关）；`memory_pressure` 空闲 45%（< 50%，关）。内存线关着，按任务书 §0 第 6 条只跑按名字过滤的测试。

## 1 偏差（任务书/预检与源码实读不符处）

1. **§2.2 的蒙版方向写反**。任务书说「在『B 内、A 外』的位置等于**混合到输入**的结果（圆心处蒙版值为 1 → 输入原值）」；实读 `mix_rgb_normal(a, b, m) = a·(1−m) + b·m`（`crates/lightamer-blend/src/lib.rs:247-252`，`run_rgb` 把模块输入面作 `a`、模块输出面作 `b`），即 m=1 取**模块输出**、m=0 取**模块输入**（上游 dt 的蒙版语义：白色 = 应用模块效果；B14-2a 逐位门钉着这个方向）。测试按实现的真实语义断言：B 内（mask 1）= 6 倍输出、B 外（mask 0）= 输入原值；两个位置恰好互为 A/B 代际的对照（留下旧 A 则两点都翻转）。
2. **§2.3 的 `grep` 计数一致**：`grep -rn 'B14-3b' docs crates apps` 实读五处（`stream.rs` 的拒绝变体文档、Display、`admit` 文案、旧测试注释 + README 一处），全部清掉，现在**零命中**。
3. **§2.1 测试 2 的 Lab 段**：有可用测试模块（`FakeCopy::with_colors(ColorSpace::Lab, ColorSpace::Lab)`），已加一条 Lab 逐位测试。
4. **设计评审实例的三次启动**：第一次（宽任务书，`nohup` 后台）与第二次（900 s 前台）都被工具层 SIGTERM 结束、无产出（日志文件未生成）；第三次用精简任务书 + 1800 s 成功，结论 `GO`。前两次的失败只影响耗时（约 25 分钟墙钟），不影响结论。

## 2 设计

- **准入**：`admit` 的拒绝条件 = `node.blend.is_some() && blend.mask.is_some()`；只挂均匀混合设置（`mask` 不在）的节点放行。`StreamRefusal::Blend` 的文档与 Display 不再写「归 B14-3b」，改说「带蒙版；流式只混均匀混合设置」。
- **逐片混合**：`run_stream_piece` 中每节点 `process` 成功后、`calls`/`millis` 计数之前；两个切片 = `in_slice`（本片增长区、模块实际读过的输入面，已就地转过色彩空间）与 `out_slice`（同一 `gw × gh` 输出面）。分派照 `apply_blend`：Rgb|Hsl → `blend_uniform_rgb_mode`，Lab|Lch → `blend_uniform_lab_mode`；其它空间 → `RenderError::Frame`（与整幅的同一条不可达臂）。混合行错误包装成 `"node '{}' blend failed: {err}"`（与整幅一致）。
- **类型化拒绝的两种够不着情形**（`RenderError::Frame`，点名节点）：四通道不符（整幅面检查的对应物）；流式无输入链头（`first_without_input`，没有可混的输入面）。
- **引擎代际用例时序**：真夹具 → `develop.set` 挂 gain 6 + 圆蒙版 A（圆心 0.25，半径 4 px，羽化 0.8 px）→ request（gen 1）→ `wait_past_queued` → 睡 50 ms → `develop.set` 换蒙版 B（圆心 0.75）→ request（gen 2，先给 gen 1 置 cancel 旗标）→ `drain_all` → 断言事件只有 `RenderReady{generation:2}` → 断言 `(4,8)` = 输入原值（B 的 mask 0）、`(12,8)` = 6 倍输出（B 的 mask 1）→ 再 `collect` 一次重读，像素不变。
- **§2.2 那一问的答案**：旧一代是**晚到被丢**，不是被取消。单节点链在 `process` 睡醒后没有后续 cancel 检查点（`render_inner` 只在入口与每节点迭代头查，`crates/lightamer-pipeline/src/render.rs:418`、`:526`），旧一代走完并发送 Ok 投递；`apply_delivery` 的 `delivery.generation != slot.generation`（`crates/lightamer-engine/src/render.rs:1556`）整条丢弃（无像素、无 record、无事件）。因此没有追加「更短档位」用例。

## 3 读数

- **新/改写测试清单**：
  - `stream::tests::masked_nodes_refuse_streaming`（改写；三种组：画出来的 circle、parametric、混合同一个 MaskSpec；每组都断言 `StreamRefused{Blend}` + 预算 0 + 缓存 0 + trace 空）。
  - `stream::tests::stream_matches_whole_frame_with_uniform_blend`（normal2 / multiply / softlight × 条带 / 分块，逐位）。
  - `stream::tests::uniform_blend_changes_the_whole_frame`（正对照：带 blend 与不带 blend 的整幅最大绝对差 > 0）。
  - `stream::tests::stream_matches_whole_frame_with_uniform_blend_after_a_format_change`（mono → RGBA 格式变更在混合节点之前，分块计划逐位）。
  - `stream::tests::stream_matches_whole_frame_with_uniform_lab_blend`（Lab 段，条带逐位）。
  - `engine::tests::real_session_supersede_keeps_only_latest_mask`（新，真夹具；含 `calls == 2` 的「旧一代真的跑了 process」断言）。
  - 自审修复后加强：`stream_matches_whole_frame_with_uniform_lab_blend` 换自建 `LabGain`（`a != b`，跳过混合必红——`FakeCopy` 的 `a == b` 时混合是 no-op，负向对照抓不住），并删去靠 1 ULP 舍入的「两行不同」断言；`masked_nodes_refuse_streaming` 的 match 随 `StreamRefusal::Blend` 去字段；引擎用例在发第二请求前轮询到 `calls >= 1`（gen1 已进 `process` 的 300 ms 睡眠，之后无取消检查点）。
- **反向对照三处**（每处改 → 只跑一个过滤测试 → 看红 → `git checkout -- <文件>` → `git status` 干净）：
  1. 逐片混合条件临时恒假 → `stream_matches_whole_frame_with_uniform_blend`、`…_after_a_format_change`、`…_lab_blend` **三条全红**（字节差，左 = 整幅带混合、右 = 流式未混）。
  2. 准入条件临时恒假（放行带蒙版）→ `masked_nodes_refuse_streaming` 红：`unwrap_err()` 拿到 `Ok(StreamSummary{mode:Strip, pieces:1})`。
  3. `crates/lightamer-engine/src/render.rs:1556-1558` 的代际检查临时删除 → `real_session_supersede_keeps_only_latest_mask` 红：事件为 `[RenderReady{gen:1}, RenderReady{gen:2}]`（旧代际晚到落账）。
- **ohmyrust audit**（只读参考，不作门，按本仓 AGENTS 边界不处置）：`crates/lightamer-pipeline` 10 error / 5 warning，全属既有代码的体例不匹配（`fakes.rs` 测试 unwrap、`render.rs`/`stream.rs` 的多行 `// SAFETY (…)` 注记、bool 参数）；本批 diff 里 `unsafe` 零新增。

## 4 评审

- **设计评审**（`B143B-design-review.log`，首行 `GO`）：4 条 note，全部成立，无 error：
  1. Q1 成立——`process` 的 `&Plane` 只持 `&[f32]`，`in_plane`/`out_plane` 的借用分自同一 scratch 的 `a`/`b` 或 `split_at_mut` 两半，类型层面保证 `process` 期间与之后无人写 `in_slice`；唯一写点是其前的 `convert_rows_in_place`；混合读到的正是模块读过的已转换像素。
  2. Q2 成立——跨段两切片借用不相交、两段都已备好；`out_slice` 所在面在混合之后才更新 `head`，下游读的正是混合后的面；四通道时两切片长度必然一致。
  3. Q3 成立——单节点链旧一代走完发 Ok、被代际检查丢弃（晚到被丢）。
  - 附加 note：跨段混合与整幅 `apply_blend` 语义同构；唯一 `output_format` 覆写（demosaic）的输入是 Raw、被 `build_chain` 的空间门先拒。
  处置：无需改动。
- **自审第一轮**（`B143B-review.log`）：`PASS / 0 error + 4 minor + 2 note`。逐条处置（落在 `7c9f4e94`）：
  1. minor（文档理由不实）——原来说 parametric 的向导是「区域统计」，实读是模块自己的输入/输出面（同像素四通道）；`boost` 恒零，本波逐像素。已改：拒收理由 = 「蒙版面的光栅化本波只在整幅路接线」（画出来的蒙版另需整 ROI 一次，网格原点随 ROI）。`docs/PIPELINE.md` 与 `stream.rs` 的枚举文档同改。
  2. minor（拒收文案重复节点名）——`StreamRefused` 的 Display 已带模块 id，`detail` 又写「node 'x' carries a mask」。已改：`StreamRefusal::Blend` 去掉 `detail` 字段，Display = `carries a mask; streaming blends uniform settings only`。
  3. minor（Lab 用例钉不住行分派）——`FakeCopy(Lab,Lab)` 的 `a == b`，Lab 行与 RGB 行都退化成 identity（只剩 alpha 与 1 ulp 舍入）。已改：测试内自建 `LabGain`（声明 Lab/Lab、逐行复制并乘 2），`a != b`；并加断言 `blend_uniform_lab` 与 `blend_uniform_rgb` 对同一组 Lab 数据给出不同字节。
  4. minor（format-change 用例注释说错路径）——`mod_blur` 的输入面与输出面同段（格式变更在其前一个节点），不是「上一段」。已改注释；跨段 `s_in != s_out` 的混合读无 4→4 格式变更可构造（`PixelFormat` 里不存在），该分支只剩「四通道检查」错误臂，无行为缺口。
  5. note（引擎用例 `calls` 未断言）——已加 `assert_eq!(calls.load(Ordering::SeqCst), 2)`：两代各跑一次 process，旧一代确实走到投递（未来若改成 process 前取消会变成 1）。
  6. note（行带流式节的拒绝清单缺第四档）——`docs/PIPELINE.md` 行带流式一节补 `Blend` 档。
- **自审第二轮**（`B143B-review-2.log`，只审 `7c9f4e94`）：`PASS / 0 error + 3 minor`。逐条处置（落在 `e134c2c2`）：
  1. minor（旧口径注释残留）——`masked_nodes_refuse_streaming` 的组注释还写着「parametric guide is a region statistic」。已改成新口径（蒙版面的光栅化本波只在整幅路）。
  2. minor（`assert_ne!` 靠 1 ULP 舍入）——normal2 下 Lab 行与 RGB 行代数上同一 lerp，该断言只靠缩放舍入，日后化简会假红。已删；`LabGain` 保留（`a != b` 使跳过混合可观测），注释改为「本用例钉转换后输入面，行分派由整幅 `apply_blend_dispatches_on_lab` 钉住」。
  3. minor（`calls == 2` 依赖 50 ms 窗口）——gen1 可能在 `process` 前的检查点被取消（`run_tiles` 每 tile 头），届时 calls 停在 1 假红。已改：发第二请求前轮询 `calls >= 1`（gen1 已进 `process` 睡眠，之后无取消检查点），`calls == 2` 不再竞态。

## 5 技能偏差

- `rust-best-practices` 建议「一个测试一个断言」与类型状态：本仓不跟（同一测试内多断言是既有体例；类型状态不用于本批）。
- `rust-best-practices` 建议 `#[expect(clippy::lint, reason = "...")]`：本仓主要用 `#[expect(…)]` + 相邻理由注释，照本仓。
- `ohmyrust` 的 `gate`/`init`/`clean` 未跑（本仓边界：全套只认 `Scripts/rust-test.sh`，不改 lint/格式化配置）。
- 其余无偏差。

## 6 遗留

- 带蒙版的节点（画出来的 / parametric / 混合组）流式仍整段拒——将来给流式接蒙版时要把 `ChainSpace`（`crates/lightamer-pipeline/src/chain.rs`）一并接上，并在整 ROI 上一次光栅化（parametric 的向导要整幅统计）。
- 全套未跑（本机内存线关着，读数见 §0）；远程链不在本 lane 范围。
- 反向对照与自审都没有发现产品缺陷；自审若有 error 见 §4 的处置记录。
