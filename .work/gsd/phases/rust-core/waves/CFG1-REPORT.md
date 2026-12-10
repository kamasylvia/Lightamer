# CFG-1 收口报告：四件小的门与配置

## 0 摘要

- 时间盒：12:52:23 派出，13:20 前收口（含自审），≤ 75 分钟。
- 基线：`c6ca6068`（派发时 `git log -1`）；5 个提交全部在其上，未 push。
- 提交清单（各恰一文件）：
  - `89f1c1bf` test(pipeline): mask_oracle 追加 `ellipse_degenerate_axis_matches_oracle_bitwise`（§2.1）
  - `939b0d7c` test(blend): mask.rs 追加 `ellipse_validate_single_axis_degenerate`（§2.2）
  - `970c680e` test(blend): path.rs 追加 `box_ignores_the_control_head`（§2.3）
  - `663f9b50` docs(iop-raw): demosaic_mem 头注释 120ms→250ms 参考线（§2.4）
  - `e96cd040` fix(cli): curve_demo 两处 levels 取值（§2.5）
- 验证：`cargo fmt --all --check` OK；workspace clippy（rust-test.sh 同款 flags）OK；
  `cargo test -p lightamer-blend` 24/24，`-p lightamer-pipeline --test mask_oracle` 9/9、
  `--test path_oracle` 20/20，`-p lightamer-cli --test curve_demo` 0 跑 1 忽略（编译过）。
- 自审：omp 评审实例 PASS（0 error + 0 minor），日志 `waves/CFG1-review.log`。

## 1 偏差（实读为准）

1. 基线读数与任务书三处出入：blend 单元测试实测 24/24（含新增 2 门，改前 22），任务书称
   20/20；path_oracle 实测 20/20，任务书称 22/22；mask_oracle 8→9 与任务书一致。
2. §2.2 四例中「两轴皆零 border=0 等距 → Err」已被既有
   `ellipse_validate_refuses_negative_or_empty_shapes` 覆盖，按「只补缺」未重复，新门只收
   三例（双零比例宽 feather Err、单零无 feather Ok、极小有 feather Ok）。
3. §2.2 `||` 反向对照只红一半：单零 Ok 在 mask.rs:1208 变红（`left: Err, right: Ok`），
   极小 Ok 保持绿——其两 totals（0.30/0.050001）皆正，`||` 下仍为 Ok，属构造使然而非门虚；
   任务书「两个 Ok 都变红」的预期不成立，单零变红已证明 `&&`/`||` 区分被钉住。
4. §2.1 正对照 ROI 必须移窗：中心 96×96 窗在 radius[1]=0.02 下全为 1.0（无 partial），
   窗上移至 y=1795（跨上沿 1843.2）才得到 ones/band/zeros 三态（4224/288）。
5. clippy 合闸修了 7 错才过：`too_many_lines`（测试函数 111/100，helper 提文件级）、
   `float_cmp`（4 处 `== 1.0` 改 `to_bits`）、`cast_possible_wrap`（2 处 `as i32` 改
   `i32::try_from().expect`）；另 fmt 自动折叠两处。产品行零触碰（见 §2 各表）。

## 2 四件读数

### 2.1 椭圆单轴退化（mask_oracle.rs:966 起，`ellipse_degenerate_axis_matches_oracle_bitwise`）

探针先行、后钉断言，四例 ours vs 对照架 diff 全 0（逐位相等）：

| 用例 | 对照架读数 | 断言 |
|---|---|---|
| 单轴恰零（[0.25,0.0], border 0, 等距） | extent [0,44,96,56], nonzero 0 | 双面全零 + extent 钉死 + 逐位 |
| 正对照（radius[1]=0.02, 移窗） | extent [0,44,96,96], nonzero 4512, band 288, ones 4224, rows 49..=95 | ones/band=(4224,288) + 逐位 |
| 单轴极小（1e-6, border 0.05） | nonzero 9216, band 9120, ones 96, rows 0..=95, 中心行 96/96 全 1.0 | 整窗非零/单行 core/行跨盖 48 + 逐位 |
| 比例羽化单轴零（border 0.5, proportional） | extent [0,44,96,56], nonzero 0 | 全零 + extent 钉死 + 逐位 |

### 2.2 validate 单测（mask.rs:1187 起）

| 状态 | 结果 |
|---|---|
| 基线 `&&` | 2 passed（含既有 refuses…） |
| 改坏 `&&`→`||` | 新门红（1208 行单零 Ok），既有门绿；极小例未执行到（首错停），见 §1.3 |
| 还原后 | 2 passed；diff 仅 `+31` 行，产品行字节不变 |

### 2.3 包围盒控制头（path.rs:2359 起，`box_ignores_the_control_head`）

nb_corner=2 → head 6 点；头 12 浮点 ±1e5（有限、非哨兵），保留段 points
(10,10)/(20,10)/(10,20)/(20,20)、border 12..18；手算 [10,20,10,20]（xmin/xmax/ymin/ymax
注进注释）；oracle==手算、ours==oracle 皆绿。

| 改坏 | 主断言读数 |
|---|---|
| border 循环 `let mut i = head` → `0` | 红：left [-1e5,1e5,-1e5,1e5] right [10,20,10,20]（2376 行） |
| points 循环 `head..num_points` → `0..num_points` | 红：同上 |
| 还原后 | 3 passed；diff 无 `-` 行 |

### 2.4 去马赛克参考线注释（demosaic_mem.rs:2-7）

`grep -n '120\|250'` 全文件仅第 4 行命中（注释），无代码引用，符合改动条件。
改后：250ms 参考线（10 线程全程 ≤250ms、2026-12-10 用户裁定 A-30 追记二、只参考不拦）。

### 2.5 rgblevels 演示取值（curve_demo.rs:92,108）

两处 `[[0.01,0.45,0.99];3]` → `[[0.0,0.47,0.998];3]`。
`apps/lightamer-cli/tests/curve_demo.rs` 亲读（79-147 行）：只查 dims、
与 original 不等 + mad>0、双跑逐字节相同、thumb 尺寸与 5MB 预算，**不钉哈希**，
无需更新；且该测试为 `#[ignore]`（7 分钟级），本次只编译未跑。
`waves/b11-evidence/` 五张缩略图未动——其中 rgblevels/chain 两张对应旧取值（报告注记）。

## 3 评审

- 评审实例（任务书 `/tmp/cfg1-review-task.md`，仓外，已清）只读 5 提交，
  结论 **PASS（0 error + 0 minor）**，日志 `waves/CFG1-review.log`（评审实例自写）。
- 评审为静态：未跑测试、未做改坏验证（按任务纪律，改坏验证需先请示）。
  数值互锁已亲核：control 4512=4224+288、tiny 9216=96²/9120=9216-96、
  `&&`→`||` 变红主张经 validate 逻辑验算成立、curve_demo 测试无哈希断言亲读确认。
- 信息级两条（不计 minor）：zero_eq 的 ours 光栅化做两次（直写一次 + helper 内一次），
  无害冗余，保留。

## 4 技能偏差（本仓优先）

- ohmyrust：只取知识（`agent-pitfalls`/`idiomatic-and-lints`），未跑任何子命令
  （audit/doctor/gate/clean/init 均未跑；Mimosa 未拦任何命令，无「未跑」项）。
- rust-best-practices：「一个测试一个断言」不跟（本仓门习惯多断言钉值）；
  错误类型手写（不引 thiserror，本仓现状）；类型状态不采用；
  测试模块沿用文件既有 `#![allow(...)]`（本仓口径，不用 `#[expect]`）。
- ponytail：复用既有形态（`assert_ellipse_matches` 体例、`region`/`roi` helper），
  无新增抽象依赖；clippy/fmt 修复取最小改法。

## 5 遗留

无。退出状态：5 提交已落盘未推；`git diff --cached` 空、`git status`（tracked）空；
我派的 omp 实例已退出（`ps` 无残留，塔台自有 lane 进程未碰）；`/tmp/cfg1-*` 已清。
