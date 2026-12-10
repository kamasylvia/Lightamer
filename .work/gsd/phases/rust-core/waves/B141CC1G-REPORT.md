# B14-1c-c-1g 执行报告：Lab L parametric 补门小批

## 0 摘要

- 时间盒：起 `2026-12-10T21:11:16Z`（UTC），止 `2026-12-10T21:52:08Z` 后收口提交；全程约 43 分钟。
- 提交（基线 `b9b1e216`）：
  - `5220548d` test(rust-core): gate the parametric mask edges（2.1）
  - `5b504a46` refactor(rust-core): take fixed-width blocks in compute_factor（2.2）
  - `b5d7f5b1` fix(rust-core): drop "drawn" from the mask refusal wording（2.3；评审 minor 1 的文档修正以 amend 并入，原 `71cbeadf`）
  - 本报告与评审日志的收口提交。
- 全套：**未跑**——本机资源线关（跑前读数：1 分钟负载 3.79；可用内存 5.23 GiB < 6 GiB）。按任务书留给塔台收割时跑。
- 定向读数（末次全绿）：`lightamer-blend --lib` **56 / 0**；`lightamer-engine --lib` **117 / 0**；`lightamer-history --lib` **49 / 0**；`lightamer-pipeline --test mask_oracle` **35 / 0**。
- 静态门：`CI=1 cargo fmt --all --check` OK；`Scripts/rust-test.sh:17` 那条 clippy（workspace，`-D warnings`）OK；rustdoc（`-D warnings`）对 `lightamer-blend` / `lightamer-engine` / `lightamer-history` 均 OK。
- 新增 `#[test]`：**7** 条（`git diff b9b1e216..HEAD | grep -c '^+.*#\[test\]'`）：2.1 四条、2.3 三条。boost 负值与通道 2/5/6 金标是就地扩既有测试，不计入。

## 1 偏差

1. 任务书行号与实读一致：`develop.rs:349`、`:351`；`settings.rs:331`；`lib.rs:94-97`（改后 Display 在 `:108`，因变体文档多了一行）。`blendif.rs:166-169` 的 C/h 四行按原文匹配删除/旁路，签名变更后行号顺移，无实质偏差。
2. `compute_factor` 与三个行乘子（`lab_l` / `lab_a` / `lab_b`）的形参同时换成 `&[f32; 6]`；`compute_factor` 函数体逐字节未动（见 §2 的 md5 与 diff 机检）。
3. 2.1-5 的第一版门在掩膜预填 0.0 时是**盲的**：exclusive 组合 `mask * temp` 被 0 吞掉，改坏 `lab_a` / `lab_b` 仍绿。自查第 ⑥ 项首轮即抓到，改成预填 1.0 后才按预期变红；提交的是修正后的版本。
4. 一次性用 `python3` 内联脚本做机械文本替换（未走 uv），属工具口径偏差；产物未受影响，后续替换均用 perl/sed 或编辑工具。
5. 全套未跑（资源线关），不是跳过验证：定向四套与 fmt/clippy/rustdoc 全跑。
6. 评审后按 minor 1 改了 `lib.rs` 的变体文档两行，以 amend 并入 2.3，提交号由 `71cbeadf` 变成 `b5d7f5b1`；评审日志里引用的是 amend 前的号，代码差异仅为该两行文档。

## 2 门清单（每条钉什么 + 改坏自查实测）

### 2.1-1 固定数组错长度（`mask_oracle.rs::parametric_fixed_arrays_refuse_wrong_lengths`）

合法规格序列化后，把 parametric 成员的 `parameters` 删/添一个（63/65）、`boost` 删/添一个（15/17），`serde_json::from_value::<MaskSpec>` 必须报错且文案含 `invalid length`。恰好 64/16 的通过面由既有往返测试覆盖。
改坏：`array_serde::deserialize` 改成补零/截断（`std::array::from_fn` + `unwrap_or(0.0)`）→ **红**（panicked at `mask_oracle.rs:2814`）。还原后绿。

### 2.1-2 负 boost（`mask.rs::parametric_validate_admits_only_the_l_channel`，就地扩）

`boost[0] = -0.5` → `Err(BlendError::MaskInvalid)`；`boost[0] = -0.0` → `Ok(())`（上游 `exp2f(-0.0) == 1.0`）。
改坏：`validate` 的 `*boost != 0.0` 改成 `> 0.0` → **红**（`mask.rs:2649`）。还原后绿。

### 2.1-3 通道 2/5/6 的 0.5 偏移（单元就地扩 + 规格级新增）

单元：`process_parameters_ab_shift_by_half` 追加通道 2/5/6，输入 `[0.2, 0.4, 0.8, 1.0]`、boost 全零，六个数逐位 = `0xBE99999A 0xBDCCCCCC 0x3E99999A 0x3F000000 0x409FFFFF 0x40A00001`。
规格级：`blendif_process_parameters_shifts_the_a_and_b_blocks` 用 `1 << 5` 与 `(1 << 2) | (1 << 5) | (1 << 6)` 对 `probe_blendif_process_parameters` 逐位。
改坏：`matches!(channel, 1 | 2 | 5 | 6)` 分别去掉 2 / 5 / 6 → 单元三次都 **红**（`blendif.rs:318`）；去掉 5 时规格级那条也 **红**（`mask_oracle.rs:106`）。还原后绿。

### 2.1-4 C/h 拒绝直接打 `make_mask_lab`（`blendif.rs::make_mask_lab_refuses_c_and_h_channels`）

`mask_mode = 1 | (1 << 2)`、`mask_combine = 0`、2×1 引导图：`1 << 8`、`1 << 9`、`(1 << 0) | (1 << 8)` 在输入行被拒；`1 << 12`（`blendif >> 4` 落在 C 输入位）在输出行被拒；`1 << 0` 正对照 `Ok(())`。
改坏：删掉 `blendif.rs` 的 C/h 四行 → **四例全红**；只旁路输入行调用点 → **红**，失败例 `blendif 0x100`（前三例失去拒绝）；只旁路输出行调用点 → **红**，失败例 `blendif 0x1000`（第四例失去拒绝）。还原后绿。

### 2.1-5 A/B 行乘子规格门（`mask_oracle.rs::blendif_make_mask_covers_the_a_and_b_rows`）

`make_mask_lab` vs `probe_blendif_lab_make_mask`，16×4 像素、a/b 引导图跨 `[-128, 128]` 扫描、量程不退化的两组：`(1 << 1) | (1 << 2)`（输入 a/b）与 `(1 << 5) | (1 << 6)`（输出 a/b），逐位相等；掩膜预填 1.0 让乘子真正进入结果。不经 `MaskSpec` / `rasterize_with_guides`。
改坏：`lab_a` 的 `/ 256.0` 改 `/ 255.0` → **红**；还原后 `lab_b` 同改 → **红**（均 `mask_oracle.rs:106`）。还原后绿。

### 2.2 `compute_factor` 定长参数

`pub fn compute_factor(..., parameters: &[f32; 6])`；`channel_block` 用 `try_into` + `expect`（文案说明参数平面恒为 `process_parameters` 产出的十六个六宽块），新增的 panic 路径只有这一处、且是本批允许的形态。旧的 `#[expect(clippy::indexing_slicing)]` 已删（定长数组常量下标不触发该 lint，`cargo clippy -D warnings` 未报 `unfulfilled_lint_expectations`）。
机检：`git diff b9b1e216..HEAD -- '*.rs' | grep -E '^-[^-].*fn '` 恰一行——`-pub fn compute_factor(...) -> f32 {`；把同一 grep 放宽到 `^-fn ` 另见三条 2.2 签名行（`lab_l` / `lab_a` / `lab_b`，都以 `-fn` 开头所以不被上一条 `[^-]` 匹配）。函数体 diff 为零（评审以 md5 `f1daf272…` 基线与 HEAD 同核过），blend 单元与 oracle 门全绿。

### 2.3 文案与三类拒绝（三条单元测试）

- blend：`BlendError::MaskInvalid.to_string() == "mask is not renderable"`（`lib.rs::mask_invalid_reads_as_the_parametric_refusal_too`）；变体文档列全 parametric 拒绝面（非 Lab L 输入/输出对的通道 = A/B/C/h、非零 `channel`、非零 boost）。
- engine：`parse_mask` 收合法 parametric 规格得 `MaskPatch::Set`；同一规格置 `1 << 8` 得 `BadParam`，`reason == "mask is not renderable"`；`mask = 7.0` 的 reason 以 `not a mask spec` 开头（`develop.rs::parse_mask_takes_parametric_and_names_the_refusal`）。
- history：置 `1 << 8` 的 parametric 成员经 `validate_all` 得 `OutOfRange`，`reason == "mask is not renderable"`（`settings.rs::parametric_mask_reason_names_the_renderer`）。
改坏：三处文案分别改回带 `drawn` → 各自测试 **红**；还原后三条全绿。

## 3 评审

评审实例独立完成，日志 = `waves/B141CC1G-review.log`，首行与结论：

> `PASS 0 error + 2 minor`

- 必跑门复跑：blend 56 / engine 117 / history 49 / mask_oracle 35 全绿；fmt OK；按改动 crate 的定向 clippy 全绿；范围恰 6 文件、pipeline/src 与 apps 零改动；新增 `#[test]` = 7。
- 评审自做 4 个改坏法（丢通道 2/6 偏移、boost 比较放宽、输出行 `>> 4` 摘掉、输出行参数基址 `+24` 摘掉）全部被抓红、还原后逐项回绿。
- **minor 1（已修）**：`MaskInvalid` 变体文档原只写 C/h，实现同时拒 A/B——文档改成「非 Lab L 输入/输出对（A/B/C/h）」，随 2.3 amend 并入 `b5d7f5b1`。
- **minor 2（不改，记录）**：`develop.rs:534` 的 `reason: "a cleared blend cannot carry a drawn mask"` 仍是用户可见的 `drawn` 文案（同文件 `:322`/`:329`/`:479` 为注释）。任务 2.3 只点名 `:349`/`:351` 两条 reason，此条超出本批允许面，留给下一轮顺手清或保留。
- 评审未跑：全套（任务明令，资源线关）与 workspace 全量 clippy（用四个目标定向轮替代，flag 与 `Scripts/rust-test.sh:17` 相同）。

## 4 技能偏差

- ohmyrust `audit`（只读、经分发器）读数：`lightamer-blend` = 5 分 / 1 error（`PROD_UNWRAP`，`blendif.rs:141` 即 `channel_block` 的 `expect`）；`lightamer-engine` = 0 分 / 28 error；`lightamer-history` = 100 分 / 0；`lightamer-pipeline` = 0 分 / 10 error（按 error/warning 拆分计数）。评审实例的整表读数为 blend 17 / engine 51 / history 0 / pipeline 16，均为整 crate 既有形态；本批新增行在 engine / pipeline 零命中。
- blend 的那条 `PROD_UNWRAP` 是任务书 2.2 允许的 `try_into` + `expect`，带 `#[expect(clippy::expect_used)]` 与理由，不按 ohmyrust 的建议改成静默降级。`RAW_BOOL_PARAM`（`invert: bool`）是上游逐字参数形态，不改。
- `rust-best-practices` 的「一个测试一个断言」与类型状态建议本仓不跟（与全局裁决一致）；错误类型保持手写枚举、未引 `thiserror`。
- `ponytail`：改动只落在任务书允许的文件与段落，未新增抽象、依赖或配置。

## 5 遗留

1. 全套 `CI=1 Scripts/rust-test.sh` 留给塔台（本机资源线关：负载 3.79、可用 5.23 GiB）。
2. 评审 minor 2：`develop.rs:534` 的 `a cleared blend cannot carry a drawn mask` 未改（超出本批允许面）。
3. `2.1-3` 的规格级新门只覆盖通道 5 与 2/5/6 三通道组（按任务书）；通道 2 与 6 的规格级覆盖仍由既有 `blendif_process_parameters_matches_the_oracle` 的组合位与本次单元金标承担。
4. `channel_block` 的 `expect` 是本批唯一的落地产线 panic 形态；若后续把参数平面改成更强的类型（如 `[[f32; 6]; 16]`），可一并消掉。
