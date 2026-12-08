# B14-0F 报告：B14-0 收割四缺口补齐

> 结论头：设计评审 GO / 4 issues（§2 处置全闭合）；自审 `PASS / 0 error + 1 minor`
> （纯文字漂移，接受现状）；全套 `1459 passed / 0 failed / 49 ignored`。

## 1 设计（先行；Q1–Q4）

改动点（只碰 6 处源码/文档 + 本报告与两份评审日志，其余不动）：
- Q1 `pipeline/tests/blend_oracle.rs:61`：`OPACITIES` 由 0–1 六值改 0–100 量纲
  `[0.0, 25.0, 50.0, 75.0, 100.0, 33.3]`，与 `BlendSettings::checked` 百分比语义对齐，
  覆盖 `m = 1.0`（`inv = 0` 乘 Inf/NaN）IEEE 边界。
- Q2 `pipeline/src/render.rs:1313` 前插 `drop(scratch_in); drop(scratch_out);`
  （循环结束、整面转换副本 `alloc_room` 之前先还两张分块缓冲预算；任务书原写
  三句含 `drop(run)`，实测 `TileRun` 未实现 `Drop`，`clippy::drop_non_drop`
  在 `-D warnings` 下是硬错，删 `drop(run)` 只留两 guard——借用本就 NLL 结束，
  预算归还语义不变；附带注释同步改写）；纯追加两测试：
  (a) `tiled_blend_matches_untiled_bitwise`（TiledGain 本地夹具：gain×2 + factor 8，
  复用 `tiled_copy` 网格数学 64×64/budget 200_000；断言 calls>1、与整幅逐位等、
  与不混合分块输出不等）；(b) `tiled_blend_with_conversion_matches_untiled_bitwise`
  （复用 `tiled_conversion` 双节点 + budget；断言 trace[1].calls>1、三向比较；
  同时钉 `run_untiled` 转换副本腿）。
- Q3 引擎两测试（纯追加，不碰 `engine/src/**`）：
  (a) `render_jobs.rs::develop_set_blend_changes_rendered_pixels_and_clears_back`
  （复用 GainModule/TestInput::gradient/draft_rig + `set_flag_lookup(BLEND)`；
  基线→挂 blend 50→断言变且逐位等 `blend_uniform_rgb(输入, 基线, 50)`→清回逐字节等基线）；
  (b) `real_session_edits.rs::blend_rides_fast_slow_drag_and_survives_reopen`
  （`open_real_fixture` + flag BLEND；未加载断言 `!is_photo_loaded` 走 `:400` 快路径挂 50；
  begin/end 后已加载走 `:435` 慢路径改 75 再清；begin→update 25→end；关会话重开断言 25 原样读回）。
- Q4 (a) `pipeline/src/cache.rs:628-629` 删重复注释（保留两断言）；
  (b) `docs/PIPELINE.md` 文末纯追加 4–8 行（均匀混合两条路/管线 `apply_blend`/
  流式 `StreamRefusal::Blend`/`develop.set` 三态 blend）。

反向对照输出见 §3（A 经 checkout 还原后重做 Q2，B 经 surgical revert；均核 `git status` 干净）：
- A：`render.rs` 的 `if node.blend.is_some()` 改 `if false && …` → Q2 两新测试全红。
- B：`real.rs` 三处 `&args.blend` 改 `&BlendPatch::Keep` → Q3b 新测试红。

## 2 实现（与 §1 的偏差）

- Q1：与设计一致，一行。
- Q2：产品语句与设计一致；测试侧偏差两处（均已在实现中消化）：① `FakeGain`
  永不分块（默认 factor 2.0 < 2.2 no-gain 门），新增本地 `TiledGain` 夹具
  （`render.rs` tests 内：gain×2 + factor 8 + 可配 colorspace，
  `desc_with_flags(TILING)`）；② `Probe::record` 对 tests 非公开，
  分块断言改走 `pipe.last_trace().process_calls`；(b) 预算由 2.5 帧提到 4 帧
  （混合分块腿同时持有输出面 + 整面转换副本 + tile scratch，
  `factor 8 + 1` 仍分块）。
- Q3：与设计一致；(b) 读回断言用闭包 `blend_of(&Engine) -> Option<u32>`
  （`opacity.to_bits()`），调用点 `&*engine` 显式降级借用。
- Q4：与设计一致。
- 设计评审 `B140F-design-review.log` 首行 `GO / 4 issues`：① `blend_uniform_rgb`
  第三参实为 `f32`（实现侧字面量推断通过，无改动）；② 路径计数 7→6（§1 已改）；
  ③ cache.rs 两注释非逐字重复（仍删后段，断言保留）；④ `is_photo_loaded` 系
  Engine 方法（实现未受影响）。

## 3 反向对照（实测输出）

- A（2026-12-08 19:43）：`if false && node.blend.is_some()` →
  `test result: FAILED. 0 passed; 2 failed`（两新测试全红），随后
  `git checkout -- crates/lightamer-pipeline/src/render.rs` 还原并重做 Q2 改动
  （checkout 抹掉整文件 WIP，教训：反向变异只配 `edit` 级 surgical revert），
  `git status` 仅 6 预期文件。
- B（2026-12-08 19:48）：`real.rs` 三处 `&args.blend` →
  `&crate::develop::BlendPatch::Keep` → Q3b
  `test result: FAILED. 0 passed; 1 failed`（红），三处 surgical revert，
  `git diff crates/lightamer-engine/src/real.rs` 空。

## 4 自审（`B140F-review.log` 首行 `PASS / 0 error + 1 minor`，1:1 照抄）

- 1. (minor) Diff-stat prose drift：PIPELINE.md 实际 +7 行（:659-665）、
  render_jobs.rs import 顺手 rewrap 2 行；报告 §1 “4–8 行”区间仍成立，
  纯文字漂移不改代码。处置：接受现状，不改。
- ohmyrust audit（自审前实跑，只读参考）：`pipeline` 新增行（TiledGain/两测试/
  两 drop）零命中；`engine` 命中 4 条全是既有文件头 `#![allow]` 无 reason，
  非本批引入。`init --apply`/`clean --apply`/`gate` 未跑（红线禁跑）。

## 5 全套校验（最终代码提交上实测，2026-12-08）

- `Scripts/machine-guard.sh`：PASS ×2（19:24 heavy=0 free=30%；19:49 heavy=0 free=67%）。
- `CI=1 cargo build --workspace --all-targets --locked`：零 warning/error/linker 行。
- `CI=1 cargo test -p lightamer-pipeline --test blend_oracle --locked` ×3：
  3 passed ×3（Q1 百分比网格全绿）。
- `CI=1 Scripts/rust-test.sh`：`tests total passed=1459 failed=0 ignored=49`
  （基线 1455 + 本批 4：Q2×2、Q3a×1、Q3b×1；零警告行）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：零 warning/error。
- `cargo xtask layers`：`OK: 31 crates, no layering violations`。
- `cargo xtask check-no-iop-names`：`OK (97 names, 4 roots clean)`。
- `cargo xtask check-oracle-symbols`：`OK: 3 archives, 457 global symbols, no duplicates`。
- `CI=1 Scripts/rust-budget.sh`：`overall PASS`（两 advisory UNRELIABLE：
  ui rebuild 209s、iop-color check 12s；target/ 19155MB ≤ 20GB）。
- 对照架与依赖未动：`extract.sh` 与 `cargo deny` 未重跑（无上游/依赖变更）。
- `/tmp/b140f-*`：本批未建（无需临时文件），退出前复核无残留。

## 6 提交记录（显式路径，`refs #32`，未 push）

- `b19a8396` Q1：`crates/lightamer-pipeline/tests/blend_oracle.rs`
- `f18fc72d` Q2：`crates/lightamer-pipeline/src/render.rs`
- `4d8485b8` Q3：`crates/lightamer-engine/tests/{render_jobs,real_session_edits}.rs`
- 本提交 Q4 + 报告：`crates/lightamer-pipeline/src/cache.rs`、
  `docs/PIPELINE.md`、`waves/B140F-REPORT.md`、
  `waves/B140F-design-review.log`、`waves/B140F-review.log`
  （`waves/B140F-prompt.md`、`waves/B140F-omp.log` 系派发附带落盘，不提交）。

## 塔台收割记录（2026-12-08）

- 边界与日志：4 提交（`b19a8396..2941e102`，9 文件 +475/-9）严格在许可路径内；设计评审 `GO / 4 issues` 与自审 `PASS / 0 error + 1 minor` 均合法 UTF-8。
- 塔台复验反向对照全红并还原干净：`run_tiled` 禁混合 → 2/2 新分块测全败；`real.rs` 三处改 `Keep` → 真会话测败；`engine/src/render.rs:922` 去携带 → 引擎端到端测败。
- 合并 B14-0 终态 `2941e102` 塔台独立重跑：`extract.sh blend --check` 3/3 OK + `--pincheck` OK；`blend_oracle` × 3 全绿；全套 **1459 / 0 / 49**（148 二进制 / 30 组文档测试，1393 s，0 警告行）；静态门全绿（`oracle-symbols` 457，`target/` 19154 MB PASS）。收割通过。
