# B14-1c-c-1 报告：Lab L parametric 成员

## 0 摘要

- 时间盒：从 2026-12-11 00:31 派出起算，至本报告收口约 95 分钟（≤ 150）。
- 提交（3 个代码提交 + 本报告批）：
  - `1742baf7` feat(oracle): extract the Lab parametric blendif chain
  - `1f4b090b` feat(blend): transcribe the Lab L parametric mask
  - `47699f87` test(pipeline): gate the Lab L parametric mask bit for bit
- 全套（`CI=1 Scripts/rust-test.sh`）：**1611 通过 / 0 失败 / 66 忽略**（基线 1585/0/66，+26 = 本批新测试）；fmt 与 clippy 门均绿。
- 对照架计数：`tools/extract.sh mask --check` = 63 / 63（manifest 守卫 441 → 452）；`--pincheck` OK；`check-oracle-symbols` = 3 archives、496 全局符号、无重复（基线 491 → +5：`dt_develop_blendif_process_parameters`、`dt_develop_blendif_lab_make_mask` 与三个 `oracle_blendif_*` 包装；`_blendif_lch` / `dt_Lab_2_LCH` 是 `static inline`，不入全局）。

交付面：

- 对照架：11 个新片段 + `csrc/blendif_lab_tu.c`（verbatim 链 + 三个纯入口包装）+ `probe_blendif_process_parameters` / `_lab_factor` / `_lab_make_mask`。
- 转写：`crates/lightamer-blend/src/blendif.rs`（`process_parameters`、`compute_factor`、L/A/B 行乘子、`combine_channels`、`make_mask_lab` + 四式 `compose`）。
- 蒙版：`ParametricShape` / `ParametricColorspace` / `Shape::Parametric(4)`；`validate`、`hash64`、`member_counts`（`dt_masks_parametric_is_noop`）、`counted == 0` 早退（整幅 1.0、`Ok(())`）、带引导图入口 `rasterize_with_guides` + `ParametricGuides`。
- 门：`crates/lightamer-pipeline/tests/mask_oracle.rs` 追加 7 个规格级/直接门；`lightamer-blend` 单元新增 19 个。

## 1 偏差（源码实读 vs 任务书读数）

行号与函数边界（实读 `0217b5f1d5`）：

- `dt_develop_blendif_process_parameters` 在 `blend.c:162-217`（任务书写 162-218；218 是空行，未进片段）。
- `blendif_lab.c` 各片段起点含 `DT_OMP_DECLARE_SIMD` 行：`_blendif_compute_factor` 60-92、`_lab_l` 94-105、`_lab_a` 107-118、`_lab_b` 120-131、`_blendif_lch` 133-150、`_blendif_combine_channels` 152-189、`make_mask` 191-324（与任务书一致）。
- `blend.h` 的 colorspace enum 实为 41-48（49 空行、50 起是 blend-mode enum），片段取 41-48 + 99-121 + 886；任务书只给了范围未给这三段的具体边界。
- `dt_Lab_2_LCH` 803-816（含 pragma 行 803），`clamp_simd` 83-87。

任务书读数与代码行为的三处订正（均按钉版实现）：

1. **输入+输出相乘样例**（§2.2 第 3 项）：任务书写第二像素 `0x3F000000`（0.5）、第三像素 `0x3EAAAAAA`。按 f32 逐步复算：输入因子第二像素 = `0x3E7FFFFC`（0.24999994）、第三 = `0x3EFFFFF6`（0.49999970），输出因子第二 = 1.0、第三 = `0x3F2AAAAA`（0.66666663），乘积为 `0x3E7FFFFC` 与 `0x3EAAAAA3`。测试按复算值写，报告留此差异。
2. **「两条早退路」编号**：`blendif_lab.c:222-235` 的第一条条件 `!(CONDITIONAL) || (!canceling && !any_active)` 已经吃掉「没有任何活动通道」的情形（走路径 1：`mask *= opacity`），路径 2 只由「极性位在、活动位不在」的抵消通道进入。任务书把「没有活动通道」放进早退路 2；实现与测试按上游（路径 1）。
3. **「两个量程都关掉 → 成员蒙版整幅 0」**：`disabled = 3` 只清活动位 0 / 4。若没有极性位，`blendif = 0` → 路径 1 → 传入蒙版（先填 1.0）× 全不透明度 = **1.0**；只有极性位（16 / 20）残留时才是抵消通道 → 路径 2 填 0。两条路径都有测试（`both_ranges_disabled_reach_the_upstream_early_paths`）。

接口增补（任务书签名缺项）：

- `make_mask_lab` 原签名没有 `parameters` / `boost`，但第三路必须调 `process_parameters`；实签为 `make_mask_lab(blendif, &[f32;64], &[f32;16], mask_mode, mask_combine, opacity, guide_in, guide_out, width, height, mask_io)`。
- `probe_blendif_process_parameters` 原签名没有 colorspace；探针把 `blend_cst = Lab` 固定（A/B 的 `offset = 0.5` 由它选择）。
- `compute_factor` / `process_parameters` / `make_mask_lab` 由 `pub(crate)` 改为 `pub`，并在 `mask.rs` 增加 `pub use`（管线测试是另一个 crate，`blendif` 模块保持私有）。

范围偏差（1 处，编译所迫）：

- `apps/lightamer-cli/src/main.rs` 的 3 个 kind-list `match` 对 `Shape` 穷举，加变体后 `cargo test --workspace` / clippy 必红。加了三行 `Shape::Parametric(_) => "parametric"`（仅测试代码），除这三行外 `apps/**` 无改动。

实现形态偏差：

- `Shape::Parametric(ParametricShape)` 未装箱，`clippy::large_enum_variant` 以 `#[expect]` 注明理由（340 字节点结构是成员级值，不是逐像素热枚举）。
- serde 的 `[f32; 64]` / `[f32; 16]` 超过内建 32 上限，`mask.rs` 内加 `array_serde` 模块（JSON 仍是长度 64 / 16 的普通数组，反序列化做精确长度校验）。
- `mask_combine` 在 parametric 平面装配处固定 0（模型没有 combine 位）；文档写明是模型值，1c-c-2 载入带 INV/INCL 的编辑必须携带或类型化拒绝，不得静默丢。设计评审 Q3/Q6 同结论。

浮点：

- 本批函数全部 `f32`，未发现 double 提升点。`fmaxf` / `fminf` 只出现在 `max(0.001, …)` 与 `clamp_simd`；`clamp_simd` 用严格比较重写（保住 `-0.0 → +0.0`、`NaN → 1.0` 的 libm 语义，`f32::clamp` 不保）。`exp2` 只在 boost 全零的域上使用（`validate` 拒绝非零 boost），未出现 libm 末位差：全部逐位门一次通过，无「红在最后一位」需要判别。
- **`blendif_lab.c:19-27` 的 `#pragma GCC optimize(... "fast-math" ...)` 未进片段**（任务书要求写明）。实际编译旗标（`cargo build` 的 cc 行、warning 输出）：
  `cc -O2 -ffunction-sections -fdata-sections -fPIC -g --target=arm64-apple-macosx -mmacosx-version-min=27.2 -std=c11 -I upstream -I stubs -I csrc -I /opt/homebrew/opt/lcms2/include -Wall -Wextra -ffp-contract=off -fno-fast-math -ftrivial-auto-var-init=zero -w -DNDEBUG …`
  两侧均严格 IEEE。
- `dt_mm_enable_flush_zero` / `_restore_flush_zero` 在 arm64 是空宏（`imageop.h:690-710`），TU 用 no-op stub 复现该臂，不转写。

## 2 设计

- `ParametricShape` 七字段 = `dt_masks_point_parametric_t`（340 字节）：`blendif: u32`、`parameters: [f32; 64]`、`boost: [f32; 16]`、`colorspace: ParametricColorspace`（单变体 `Lab`，`code() = 2`，与上游数值一致，哈希折码值）、`channel: u32`、`in_out: u32`（照存不读，与 `PathNode::state` 同例）、`disabled: u32`。
- `validate`：`channel == 0`；`blendif` 的活动位只许 `{1<<0, 1<<4}` 与极性位 `{1<<16, 1<<20}`；量程有限（走 `has_non_finite`）；boost 数值上全零（`-0.0` 放行，等价 `exp2f(-0.0) = 1.0`）；`disabled` 不拒绝（旧编辑仍带，上游照渲染）。
- `hash64`：浮点（64 量程 + 16 boost）之后按固定顺序折 `blendif` / `disabled` / `colorspace` / `channel` / `in_out`（u32 小端）；shape tag = 4。参数化之前的规格字节不变。
- `member_counts(shape, invert)`：parametric 成员反转即计数；否则按 `dt_masks_parametric_is_noop` 查两个 `param_channels`（Lab L：0 与 4）的极性位与量程 `{0,0,1,1}`。中性成员照样画、照样折叠，只是不计。
- `counted == 0`：整幅填 1.0 并立即 `Ok(())`（上游 `return 0` 在组反转与组不透明度之前），并有两处断言（单元 + 规格级）钉住「跳过组设置」。
- 入口：`rasterize_with_guides(spec, roi, space, Option<&ParametricGuides<'_>>, out)`；`rasterize` 原签名转调 `None`。`ParametricGuides { input, output, width, height }` 要求 4 通道 / 像素、`width × height == out.len()`、且 `width/height == roi.width/roi.height`，否则 `ShapeMismatch`。parametric 平面装配 = `_parametric_get_mask_roi` 的拷贝：先填 1.0、`disabled & 1` 清 bit0、`disabled & 2` 清 bit4、成员量程 / boost、`opacity = 100`、`mask_mode = ENABLED|CONDITIONAL (5)`、`mask_combine = 0`。
- **不放行 C/h**：`combine_channels` 见 `blendif & ((1<<8)|(1<<9))` 即返回 `BlendError::MaskInvalid`。理由：C/h 配对走 `_blendif_lch` + `dt_Lab_2_LCH`，本批只转写 L；静默跳过会渲染出与上游不同的蒙版。`BlendError` 不扩（lib.rs 本批只加模块行）。
- **不放行非零 boost**：`exp2f` 是 libm 调用，需先建自己的逐位门；放行前 `validate` 拒绝。
- `compose` 单独提函数：inclusive 臂在「只有 L 通道活动」时因 inclusive XOR 把其余 Lab 通道变成抵消通道而**不可达主路**（`make_mask` 走路径 2）；代码保留上游全式，并用直接门钉四式的位值。

## 3 门清单

### 单元（`lightamer-blend`）

`blendif.rs`（9）：
- `compute_factor_walks_the_five_segments`：五段 + 四个断点（`p0/p1/p2/p3` 取等号落哪一段）+ 反转。
- `process_parameters_l_limits_and_slopes`：L `[0.2,0.4,0.8,0.9]`（升 5.0、降 `0x41200004`）、低端敞开 `0x4479FFFF`/`0x40A00001`、高端敞开。
- `process_parameters_ab_shift_by_half`：A 两组，含 `0x409FFFFF` 的偏移后一位差。
- `process_parameters_inactive_channels_are_full_open`。
- `make_mask_lab_samples_both_slopes_and_the_ramp`：L 15/35/85/65 → `0`/`0x3E7FFFFC`/`0x3EFFFFF6`/`1`；极性反转支。
- `make_mask_lab_multiplies_input_and_output_rows`：输入×输出乘积（复算值，见 §1）。
- `make_mask_lab_early_paths`：非条件（乘不透明度 / 反转次序）、抵消通道（XOR 规则三档）、无活动通道（路径 1）。
- `compose_applies_the_four_mask_combine_formulas`：0.25 / 0.5 / 0.6 的四式位值。
- `make_mask_lab_refuses_misfit_planes`：短蒙版、短引导图 → 类型化错误。

`mask.rs`（10）：
- `parametric_member_applies_its_opacity_and_invert`；`neutral_parametric_member_is_drawn_but_not_counted`（含组反转 + 组不透明度 0.5 仍 1.0）；`parametric_member_counts_unless_neutral_and_not_inverted`（反转 / 极性 / 收窄量程 / disabled 不影响 noop）；`disabled_bits_clear_the_selected_range`；`both_ranges_disabled_reach_the_upstream_early_paths`（无极性 → 1.0；极性残留 → 0）；`no_guides_render_a_parametric_member_as_one`；`guide_region_mismatch_is_typed`；`parametric_validate_admits_only_the_l_channel`；`neutral_member_still_folds_with_drawn_shapes`（max → 全 1，min → 等于圆）；`parametric_hash_pins_the_member`（字面量 `7_747_209_611_076_075_471`，blendif / 量程 / disabled 改动均变）。

### 规格级（`lightamer-pipeline --test mask_oracle`，7 个新函数）

- `blendif_process_parameters_matches_the_oracle`：混合活动/未活动通道、A/B、两个敞开端，逐位。
- `blendif_factor_matches_the_oracle`：两通道块、8 个值 × 两反转臂。
- `blendif_make_mask_matches_the_oracle`：96×64 引导图（L 三段平台 + 斜坡 + 断点平台，输出 L = 输入平方），{输入, 输出, 输入+输出, 极性两式} × {宽斜边, 零宽斜边} × `mask_combine` 0/1/2/3 × opacity 0/60/100 × 预填 {全 0, 全 1, 斜坡}，≥100 格逐位。
- `parametric_group_fold_matches_the_oracle`：单成员；+ 带羽化圆 × maximum/minimum/product；成员反转；成员 opacity 0.5；驱动侧按 `group.c` 行号重放。
- `parametric_without_guides_is_the_drawn_member_plus_one`：`rasterize` 无引导图；maximum 与「只有圆」不同且全 1；minimum 与「只有圆」逐位相同。
- `all_neutral_parametric_members_fall_back_to_opaque`：全中性 → 1.0；`invert_output + group_opacity 0.5` 仍 1.0（早退跳过组设置）。
- `parametric_member_json_round_trips`：`"kind":"parametric"` / `"colorspace":"lab"` 与往返相等。

### 「改坏会红」自查（`git checkout --` 还原；B = blend 单元，O = mask_oracle）

| # | 改坏 | B | O |
|---|---|---|---|
| 01 | 上斜边丢 `1 −` | FAIL | FAIL |
| 02 | `p4` / `p5` 对调 | FAIL | FAIL |
| 03 | L 行 `/ 100.0` 丢掉 | FAIL | FAIL |
| 04 | 敞开端 `<=` 改 `<`（含高端 `>=` 改 `>`） | FAIL | FAIL |
| 05 | 早退路 2 的 XOR 改 OR | PASS | FAIL |
| 06 | 早退路 1 反转与乘不透明度次序对调 | PASS | PASS |
| 07 | 中性量程不计数恒返回假 | FAIL | FAIL |
| 08 | `disabled` 位不处理 | FAIL | PASS |
| 09 | `hash64` 不折 `blendif` | FAIL | PASS |
| 10 | 输出引导图行跨度用 `height`（96×64 下不等价） | PASS | FAIL |
| 11 | `counted == 0` 臂改回错误 | FAIL | FAIL |
| 12 | 中性成员被跳过、不画不折叠 | FAIL | PASS |

不红的三项如实记录：05 只在 `mask_combine = 3`（两位同置）才与 XOR 分叉，单元测试的早退表只有 0/1/2，规格级矩阵覆盖 3；06 是单次 f32 乘法的交换，逐位不变；10 在单元测试的 2×2（width == height）下等价，96×64 规格级门才敏感。

## 4 评审

- 设计评审（`waves/B141CC1-design-review.log`，omp）：首行 `NO-GO`，8 issue。逐条处置：
  1. cli 三处穷举 `match` → 已加三臂（唯一 `apps/**` 改动，见 §1）。
  2. 产线 `unreachable!` → 改为 `Err(BlendError::MaskInvalid)`。
  3. `counted == 0` 跳过组反转/不透明度无断言 → 单元与规格级各加一条同形断（1.0）。
  4. `mask_combine` 硬编码 0 → `parametric_plane` 文档写明模型值与 1c-c-2 义务。
  5. `clamp_simd` 的 `-0.0` / NaN → 严格比较重写。
  6. `hash64` 文档 tag 范围 0-3 → 0-4。
  7. 测试侧 noop 用位比较 → 改浮点比较（`-0.0` 视为中性，与上游一致）。
  8. boost `-0.0` 被位比较拒绝 → 改数值比较，`-0.0` 放行。
  处置后无遗留 issue；评审的 Q1-Q8 结论与实现一致（Q3 早退语义、Q6 单变体枚举、Q8 shim 追加安全）。
- 自审（`waves/B141CC1-review.log`，omp）：首行 `PASS`，`0 error + 4 minor`。四条全为文档/构建卫生：①`M_SQRT2_F` 出处改 `src/common/math.h:58`、`DT_ALIGNED_ARRAY` 改 `src/common/dttypes.h:56`；②`DT_OMP_PRAGMA` 的 darktable.h 行号 125 → 126（`:126` 才是非 OpenMP 定义）；③`build.rs` 的 rerun-if-changed 加 `csrc/mask_shim.h`（本批扩了该共享头）；④`clamp_simd` 注释的 NaN 结果改「0.0 for NaN」。四条已修，无行为变化；按「有 error 才再审」的纪律不重开新一轮。自审同时逐字核了 11 个片段（blob 与本报告 452 行 manifest）、manifest 总守卫、以及 `make_mask` 的三条路与四式、`_parametric_get_mask_roi` 的 disabled 位与 `opacity = 100`。

## 5 技能偏差

- `ponytail`：最小改动；未加抽象/依赖。差异：`compose` 与 `array_serde` 是为「逐式可测」与「serde 上限」而加的最小件，任务书要求四式可测。
- `rust-best-practices`：建议 `thiserror` / 库错误枚举 → 本仓手写 `BlendError`（且本批不扩枚举），按本仓。建议「一个测试一个断言」 → 本批按行为分组，不照办（本仓明确不跟）。
- `ohmyrust`：只取知识，未跑其子命令（本仓 `gate` 会超时且与在飞重活抢机器；`audit` 非门）。`array_serde` / 重排指数的写法照 `references/idiomatic-and-lints.md` 的「压 lint 写理由」。

## 6 遗留（交给 B14-1c-c-2 的接口清单）

- `lightamer_blend::mask::ParametricGuides { input: &[f32], output: &[f32], width: usize, height: usize }`：4 通道 / 像素、行主序、恒等 ROI（无 x/y/scale 字段——模型契约）。
- `lightamer_blend::mask::rasterize_with_guides(spec: &MaskSpec, roi: &RoiGeometry, space: &dyn MaskSpace, guides: Option<&ParametricGuides<'_>>, out: &mut [f32]) -> Result<(), BlendError>`。管线 `apply_blend` 在 `render.rs` 里手上有输入 / 输出面（Lab，4 通道），直接把两面按 ROI 传入即可；`rasterize` 保持无引导图行为。
- `lightamer_blend::mask::Shape::Parametric(ParametricShape)`；`ParametricColorspace::Lab`（`code() = 2`）。
- 340 字节点结构对应：`blendif`（活动位 0/4 + 极性 16/20）、`parameters[64]`、`boost[16]`、`colorspace`（Lab = 2）、`channel`（只 0）、`in_out`（照存不读）、`disabled`（bit0 = 输入量程关、bit1 = 输出量程关）。
- 待办（1c-c-2）：`apply_blend` 传入引导图；XMP 340 字节 parametric 点行；混合 blob 的 `blend_cst = Lab`；CLI 旗标；22 MP 整链门。若载入编辑带 `DEVELOP_COMBINE_INV/INCL`，必须进入 `MaskSpec` 或类型化拒绝（当前 parametric 平面固定 `mask_combine = 0`）。
- 已知不可达面：inclusive 组合式在「只有 L 通道活动」时走不到主路（上游 inclusive XOR 把未激活的 Lab 通道变成抵消通道）；C/h 活动位类型化拒绝。
