# B14-2a 报告：十二个混合模式的运算本体

## 0 摘要

- 时间盒：开始 2026-12-12 15:48:39；结束见提交与全套读数（总墙钟在 150 分钟内）。
- 提交（`e83ad089..HEAD`）：
  - `8544b4ba` test(blend): pin the mode-less snapshot bytes and chain keys（§2.1 钉子）
  - `6fb31a9e` feat(oracle): extract every blend row the twelve modes need（§2.2 对照架）
  - `03ded722` feat(blend): twelve blend modes bitwise against the oracle（§2.3 模型与运算）
  - `e40955df` test(blend): mode-by-mode bitwise gates over both spaces（§2.4 规格级门）
  - `24b5c082` fix(oracle): drop the stale lab-normal bounds from the FFI door（自审 error 修复 + 两条 minor）
  - `b0048e82` docs(work): B14-2a lane report and review logs
- 对照架两个计数的新值：
  - `sh crates/lightamer-oracle/tools/extract.sh --pins` → `dt|0217b5f1d5: 477` + `rs|…: 1` = **478**（`blend` 模块 3 → 28 段）。
  - `CI=1 cargo xtask check-oracle-symbols` → `oracle-symbols OK: 3 archives, 522 global symbols, no duplicates`（基线 498）。
- 测试读数：`lightamer-blend` 56 → **61**；`blend_oracle` 3 → **6**；`lightamer-pipeline --lib` 182 → **184**（4 忽略）；`lightamer-history --lib` **51**；`lightamer-engine --lib` **117**；全套 `CI=1 Scripts/rust-test.sh` → **passed=1648 failed=0 ignored=68**（RC=0；修 FFI 后重跑一轮；基线预期约 1636/0/68）。

## 1 偏差

1. **`crates/lightamer-pipeline/tests/parametric_render.rs` 不在派发清单内**：加 `mode` 字段后 6 处 `BlendSettings { … }` 字面量编译不过。按与 history/engine/CLI 相同的最小纯增行处理（每处只加一行 `mode: lightamer_blend::BlendMode::Normal2,`），未改任何既有断言。
2. **对照架片段数 +25 而非 +24**：任务书 §2.2 要求模式码「来自钉版枚举、不许手抄数字」，故另收 `blend_mode_enum.inc`（`src/develop/blend.h:50-97` 整块）作唯一来源；`--pins` 守卫与 `check-oracle-symbols` 相应各 +25。
3. **任务书 §1 的签名行号实读全部吻合**（22 个行函数首行/收尾行、`_CLAMP` 48-52、`max3f` 261-264、Lab `min/max` 1481-1482）。`_choose_blend_func`（`blendif_rgb_hsl.c:988-1077`）实读确认 `DIFFERENCE`/`DIFFERENCE2` 共落 `_blend_difference`。
4. **塔台手算表与实跑一致**：§2.3 的 12 模式 × 3 组（两向 m = 0.5 + 一组 m = 1）全部逐位通过（`rgb_modes_match_the_hand_table` 首跑即绿）。
5. **工具失误（如实记）**：开工早期为把 `--pins` 守卫从 453 改成 478，用过一次**裸 `python3` 内联脚本**改数字（未建临时文件、无外发）。此后所有 Python 场景未再出现；数字改动本身已由 `--pins`/`--pincheck`/`extract.sh blend --check` 三方复核。
6. **`cargo fmt` 顺带重排**：`subtract` 等长表达式被格式化拆行；语义零变（测试与门逐位复核）。`clippy` 的 `manual_midpoint`/`manual_clamp` 以 `#[expect(..., reason = …)]` 压制而非改写法——`f32::midpoint`/`clamp` 的舍入与 NaN 行为与上游拼写不同（见 §2）。

## 2 设计

### 2.1 模式枚举

```rust
pub enum BlendMode {
    Normal2, Average, Difference2, Bounded, Lighten, Darken,
    Screen, Multiply, Add, Subtract, Overlay, SoftLight,
}
```

- `Default = Normal2`；派生 `Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize`；`#[serde(rename_all = "lowercase")]`，`SoftLight` 线上拼写 = `"softlight"`（上游 GUI 名）。
- `pub const ALL: [BlendMode; 12]` 次序 = 上游 GUI 表（`src/develop/blend_gui.c:59-145`）里这十二个出现的次序：normal2、average、difference2、bounded、lighten、darken、screen、multiply、add、subtract、overlay、softlight。
- 文档注释逐变体写清上游常量与行函数；并写明其余 25 个 GUI 模式与 `DEVELOP_BLEND_REVERSE` 不在枚举内。

### 2.2 `BlendSettings`

- 新字段 `#[serde(default, skip_serializing_if = "is_normal2")] pub mode: BlendMode`；`is_normal2` 是私有自由函数（serde 以 `&T` 调用，`#[expect(trivially_copy_pass_by_ref)]`）。
- `checked(opacity)` 签名不变，置 `Normal2`；新增 `with_mode(opacity, mode)`，仍走 0–100 校验。
- 缺省模式不落键：§2.1 的规范 JSON 钉子逐字节仍绿。

### 2.3 行函数与入口

- 22 个私有行函数：RGB 11（`mix_rgb_{normal,bounded,lighten,darken,multiply,average,add,subtract,difference2,screen,overlay,softlight}`；`difference2` 即上游 `_blend_difference`）+ Lab 11（含真正的 `_blend_difference2`）。另一个 `mix_lab_normal` 与既有 `mix_rgb_normal` 是第 12 个模式的两条路。
- 公开入口：既有 `blend_{uniform,masked}_{rgb,lab}` 不动签名，内部转调新增的 `blend_{uniform,masked}_{rgb,lab}_mode(…, mode)`（`BlendMode::Normal2`）；normal2 输出逐位不变（既有门零改动仍绿）。
- 逐像素循环用 `run_rgb`/`run_lab` 泛型 + `apply_rgb`/`apply_lab` 一次 match 分派（每个臂对各自的 mix 函数单态化，像素循环里没有模式判断）。
- Lab 细节：每个像素先 `LAB_SCALE`（L/100、a/b/128），算完 `finish_lab` 回 rescale 并写 `m` 到第四通道；`LAB_MIN/LAB_MAX` = 上游入口的固定常量 `{0,−1,−1,0}` / `{1,1,1,1}`；`clamp_lab` = 上游 `_CLAMP`。
- 六族 Lab 式子的 a/b 消费**更新后的 `tb[0]`**：lighten、darken（`|tb0−ta0|` 混合）、multiply、screen、overlay、softlight（后三者 a/b 走 `l0`/`f = max(ta0, 0.01)`）。
- `max3f` = `fmaxf(fmaxf(a,b),c)` → `d0.max(d1).max(d2)`，有对 oracle 的直门（含 NaN/±0/±inf）。

### 2.4 ±0 与钳位

先量后写：同一台机器上 C（clang `-O2 -ffp-contract=off -fno-fast-math`，与对照架编译参数一致）与 Rust `-O` 各跑一份探针：

| 输入 | `fmaxf` | `f32::max` | `fminf` | `f32::min` |
|---|---|---|---|---|
| `(-0, +0)` | `+0` (00000000) | `+0` | `-0` (80000000) | `-0` |
| `(+0, -0)` | `+0` | `+0` | `-0` | `-0` |
| NaN 任一 | 非 NaN 侧 | 同 | 同 | 同 |

`clamp_simd(-0) = +0`；Rust 侧 `x.max(0.0).min(1.0)` 同值。结论：直接用 `f32::max`/`min`（即 `clamp01`/`clamp_lab`），**不用** `f32::clamp`（NaN 传播语义不同）与 `f32::midpoint`（舍入不同），全部式子左结合、无 `mul_add`。夹具含 `-0.0` 与 1.5/−0.5 等域外值。

### 2.5 缓存键

- `crates/lightamer-pipeline/src/cache.rs`：`blend.mode != Normal2` 时折 `b"mode"` + 一字节 `mode_tag(mode)`（显式 match 0..11，不用 `as u8`；避开既有 `b"blend"`/`b"mask"` 标签）。
- 负测 `blend_mode_rekeys_only_its_node_and_downstream`：只改模式 → 上游节点键不变、本节点与下游全变；换另一模式再变；回 `Normal2` = 原键（同时印证缺省不折）。
- §2.1 的键钉子（三个 u64 字面量）在模式缺省时仍逐位相等。

## 3 门清单

| 门 | 钉什么 |
|---|---|
| `settings.rs::blend_without_mode_serializes_the_b14_2a_baseline` | 缺省模式的规范 JSON 逐字节（不含 `mode` 键）+ 往返相等 |
| `settings.rs::blend_mode_wire_names_round_trip` | 12 个线上名往返、`softlight` 拼写、normal2 不落键、未知/null 名报错 |
| `cache.rs::blend_without_mode_keeps_the_b14_2a_chain_keys` | 缺省模式的链键三个 u64 字面量 |
| `cache.rs::blend_mode_rekeys_only_its_node_and_downstream` | 模式折键只影响本节点与下游 |
| `blend::tests::rgb_modes_match_the_hand_table` | 12 模式 × 3 组手算值（逐位） |
| `blend::tests::rgb_modes_keep_the_input_at_zero_mask` | 每模式 m = 0 输出逐位 = 输入面 |
| `blend::tests::max3f_matches_the_oracle` | `max3f` 对 oracle（NaN/±0/±inf） |
| `blend::tests::mode_codes_follow_the_all_order` | 12 个枚举码与 `ALL` 次序 |
| `blend::tests::with_mode_keeps_the_checked_range` | `with_mode` 保留 0–100 校验 |
| `blend_oracle.rs::every_rgb_mode_matches_oracle_bitwise` | 12 模式 × 均匀 6 档 × 成形 3 组 × 随机 2 尺寸，逐位含 alpha |
| `blend_oracle.rs::every_lab_mode_matches_oracle_bitwise` | 同上（Lab 15625 px 全对 + 13/37 px 随机） |
| `blend_oracle.rs::every_mode_changes_the_pixels` | 非平凡性：非 normal2 至少一处异于 normal2，成形输出异于输入面 |

### 3.1 「改坏会红」自查（每次改坏后 `git checkout --` 还原）

| 改坏 | 结果（红在哪个门） |
|---|---|
| bounded 去掉钳位 | 红 `every_rgb_mode_matches_oracle_bitwise` |
| lighten/darken 的 `fmaxf`/`fminf` 对调 | 红 `every_rgb_mode_matches_oracle_bitwise` |
| multiply 写成 `a + b` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| average 的 `/2` 挪进括号 | 红 `every_rgb_mode_matches_oracle_bitwise` |
| add 漏掉 `a·(1 − m)` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| subtract 写成 `b − a` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| difference 去掉 `fabsf` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| screen 的 `(1−la)(1−lb)` 改成 `1−la−lb` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| overlay 的 `m²` 改成 `m` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| softlight 的 `m²` 改成 `m` | 红 `every_rgb_mode_matches_oracle_bitwise` |
| overlay 分支 `>` 改成 `>=` | **不红**：阈值处两分支值相等（`2·0.5·lb = lb = 1−(1−0)(1−lb)`），属连续分段，改边界无可观测差异 |
| Lab difference2 把 `max3f` 换成只看 L | 红 `every_lab_mode_matches_oracle_bitwise` |
| Lab overlay 的 a/b 改用 `ta[0]`（不用更新后的 `tb[0]`） | 红 `every_lab_mode_matches_oracle_bitwise` |
| 一处用 `mul_add` | 红 `every_rgb_mode_matches_oracle_bitwise` |

这条门证不到的：均匀与成形路径共用同一 mix 函数（改坏只红一次）；缓存键负测在 `cache.rs`；枚举 serde 名在 history 单测。

## 4 评审

### 4.1 设计评审（动代码前）

`omp -p --auto-approve --thinking max`（任务书 `/tmp/b142a-design-review-task.md`）结论 **NO-GO**，13 条 issue 全部处置：

1. 非平凡性只对子集断言（opacity 50、m∈(0,1)、非 normal2，逐位）——已按此实现。
2. 「m = 0 ⇒ 逐位 = 输入」只对有限、非 `-0`、无 NaN/±inf 的夹具成立——夹具按此取。
3. Lab 的 lighten/darken/screen 也消费更新后的 `tb[0]`（六族，不是三族）——实现按六族。
4. 计数口径：22 = 11+11 新 mix（normal 两条既有）。
5. `with_mode` 返回 `Result`——已。
6. `BlendMode` 与 `is_normal2` 同模块——已。
7. `max3f` 加非静态转发 + 探针——已。
8. 不用 `mode as u8`，显式 `mode_tag`——已。
9. 枚举按 `ALL` 次序声明、去 `#[repr(u8)]`——已。
10. `parametric_render.rs` 六处最小纯增行 + 报告偏差——已。
11. 钉子用 `checked`/`blend_node` 现有构造——已。
12. 片段包含次序（clamp_simd → RGB 行；`_CLAMP` → Lab 行；`max3f` → Lab difference2）——已。
13. `oracle_blend_mode_codes` 次序 = `ALL`，数值仅来自枚举片段——已。
另：评审给出的期望符号数 521/522 与实际（522）吻合；§2.3 手算表复算一致。

### 4.2 自审（实现与门提交后）

`omp -p --auto-approve --thinking max`（任务书 `/tmp/b142a-review-task.md`，禁读设计评审日志；等进程退出后才继续），结论 `FAIL / 1 error + 2 minor`，写入 `.work/gsd/phases/rust-core/waves/B142A-review.log`。处置：

1. **error（已修，`24b5c082`）**：`oracle_blend_lab_normal` 的 C 门本批改成五参（`min`/`max` 收进编译单元常量），Rust `extern` 与 `probe_blend_lab_normal` 仍是七参——跨语言声明不一致，属 UB；`check-oracle-symbols` 与逐位门都兜不住。修复 = extern 删两参、探针删 `unused` 指针、SAFETY/文档改为「门把入口固定边界烘进编译单元」。修后 `blend_oracle` 6/6、`lightamer-blend` 61/61 仍逐位绿。
2. **minor 1（已修）**：`BlendMode::ALL` 文档原写「panel description iterate this」——本波无面板。改为「单测与门 iterate；面板描述归引擎命令/XMP lane」。
3. **minor 2（已修）**：Lab 行把 scale 后的第四道交给会丢弃它的 `finish_lab`。补文档：第四道不被读、上游同样无条件盖写，传 scaled 或零 alpha 等价，返回第四道恒为 `m`。

error 仅此一处、修后机检闭环，未开第二轮（`B142A-review-2.log` 不存在）。

## 5 技能偏差

- `ohmyrust`：只读 `audit` 作参考（不跑 `init`/`clean --apply`/`gate`）；其 `manual_midpoint`/`manual_clamp` 一类建议在本仓会破坏逐位性，按本仓口径压制并写明理由（见 §2.4）。
- `rust-best-practices`：错误类型仍手写 `BlendError`（不引 `thiserror`）；公开项全量文档注释，私有项只写为什么。
- `ponytail`：没有为「未来可能的模式子集」造抽象；`run_rgb`/`run_lab` 泛型是单态化所需的最小形态，未引入 trait 对象或表驱动函数指针（那会在像素循环里多一层间接）。

## 6 遗留

- **B14-2b**：引擎命令的 `mode` 键解析与校验；面板描述（12 模式的显示名/次序）；XMP 写口（用 `blend_mode_codes()` 对照）。
- **B14-2c**：22 MP 整链门与演示；`DEVELOP_BLEND_REVERSE`（交换 a/b）另案。
- 已知不红项：overlay 阈值 `>`/`>=` 无差异（数学上分支在阈值连续），不设门。
