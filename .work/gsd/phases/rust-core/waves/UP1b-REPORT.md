# UP1b 报告：temperature 追到 `679d594f5d`

lane UP1-b（omp）。HEAD 起点 `da9ed581`（UP1-a，已亲核，无塔台后记账提交）。
工作树里塔台未提交的改动（`PLAN-AMENDMENTS.md` 等）一律未碰。
上游基线 `679d594f5d`（`Lightamer-rust-spike/refs/dt-master` 的 `HEAD`，
只读；`github/master` 未读；`darktable`/`darktamer` 工作树未读）。
行号无前缀指新钉下的文件。全程取样只用
`~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`；
用户照片库未读未列，`Cloud Drive` 下未写一个字。

结论：`temperature` 跟了 5 条提交（fd7 的参数 v5 + `pipe->wb` 重构、
3b8 的机内系数、291 的 legacy 匹配、484 的提交数据瘦身、36ab 的关断修正），
11 条界面/无关不跟。对照门断言零放宽；11 处测试期望值随上游行为变，
逐条有归因。`--pincheck` 绿：除登记等待的 41 个片段，其余 dt 片段全在
`679d594f5d`。`PipeState` 字节数不变（152）。

## 〇、收尾盘点（resume lane，2026-11-29）

上一条 lane 在全套测试（bg_6）未结束时收工，工作树即半成品现状
（HEAD `d6793151`；25 跟踪改动 + 4 新片段未跟踪；零提交；复审日志缺席）。
对照原任务书「要做的」四条逐条核（`git diff` + 本报告 §§一~六）：

| 原任务书条目 | 结论 | 依据 |
|---|---|---|
| 1. 归类表 | 做了 | 本报告 §一：16 非合并 + 1 合并逐条有归类与 diff 依据 |
| 2. 对照架换钉 | 做了 | 19→23 片段；resume lane 亲跑四模块 `--check` 全绿（见 §七） |
| 3. 转写追基线 | 做了 | `late_correction` 参数 + `resolve_commit`/`params_mode`/`own_coeffs` + 预设表分类型拒绝；历史模型零改动；`PipeState` 152 字节不动 |
| 4. highlights 不动 | 做了 | `git diff` 无 highlights 路径；§4 未触发待全套亲证 |
| 全套测试/lint/文档/演示 | 没做完 | bg_6 结果丢失；resume lane 重跑（见 §七） |
| 报告后半 + 自审 + 提交 | 没做 | resume lane 补（见 §七~§九） |

前任做对的部分原样保留，resume lane 只补验证、报告、自审与提交。

## 一、归类表（`release-5.7.0..679d594f5d`，`src/iop/temperature.c` 共 16 条非合并 + 1 合并）

逐条读 `git show` 的 diff 归类。拿不准按「跟」处理：本次无拿不准。

| 提交 | 标题 | 归类 | 依据（读 diff 说的） |
|---|---|---|---|
| `fd7ddaf7cc` | colorcalibration also for manual wb (#20304) | 跟（管线部分）+ 界面（不跟） | 管线：参数结构升 v5（`late_correction` 布尔，`DT_IOP_TEMP_D65_LATE` 删除，`NUM_OF_STD` 5→4）；`_publish_chroma` 改 `_update_pipe_dsc`（只写 `dsc.temperature` + 最大值）；新 `_wb_from_params`（`pipe->wb` per-pipe 发布）；`commit_params` 重写（经 `_wb_from_params` 取 `d->coeffs`，写共享副本，恒发布模块句柄）；`reload_defaults` 填充改写 `chr->wb.D65coeffs` + 场景分支改 preset/flag 形态。界面：200+ 行 GUI（复选框/preset 下拉/gui_update/gui_changed/代理/告警），无对应物不跟。同提交对 highlights.c/opposed.c/segbased.c/colorin.c 的读侧改动属 UP1-c 文件集/未转写模块，本波只读了判定 §4 形状（见 §五），不动 |
| `3b875937e5` | as shot and camera reference use the image's multipliers | 跟（管线部分）+ 界面（不跟） | 管线：新 `_own_coeffs`（机内/D65 用图像自己的数，忽略存储值）；`_wb_from_params` 经它取值；`commit_params` 的 `d->coeffs` 改从 `pipe->wb` 回读。界面：gui_update/`_preset_tune_callback` 的显示与滑杆起点，不跟 |
| `291009ffd5` | give legacy params the same mode in the pipe and the GUI | 跟（管线部分）+ 界面（不跟） | 管线：新 `_params_mode`（UNKNOWN 经 `dt_dev_equal_chroma` 匹配机内/D65 对）；`_wb_from_params` 用 mode 代替 `p->preset` 判 own 与 camera_reference。界面：gui_update 改调同函数贴标签，不跟 |
| `48474aff4b` | simplify gui_update()'s mode labels, drop an unused field | 跟（无行为变化）+ 界面（不跟） | 管线：`dt_iop_temperature_data_t` 删 `preset` 死字段（process 不读它）；`_wb_from_params` 取值换序，同值。转写侧同删 commit 的 tag（改存 late 布尔）。其余 gui_update 贴标签逻辑不跟 |
| `36abf2dd8b` | Fix chroma late_correction if temperature is disabled | 跟 | temperature.c 三处 late 赋值加 `&& enabled`（后被 fd7 重写，但语义留入 `applied`）；同提交 highlights.c 两处读侧改动属 UP1-c 文件集，只读了判定 §4，不动 |
| `a9c3f56eac` | Fix module warning messages | 界面（不跟） | temperature.c 一处：commit 尾 `set_module_trouble_message(self,NULL,NULL,NULL)` 改调 `clear_module_trouble_message`（后者定义即前者传 NULL，语义同；且该行后被 fd7 删除）。像素零改动 |
| `5d27542cc3` | try a saved camera preset first when matching presets | 界面（不跟，兼预设表） | 只动 `_update_preset` + gui_update 的 combobox 匹配顺序。GUI 代码，无对应物；且依赖预设表 |
| `3608e404b4` | skip the section header in the camera preset search | 界面（不跟，兼预设表） | 只动 gui_update 的两处预设搜索起点（跳过段头，防 A630 崩溃）。同上 |
| `234d3f8c8d` | store the camera preset that legacy params match | 界面（不跟，兼预设表） | 只动 gui_update 的 legacy 重贴标签（`p->preset` 回写）。同上 |
| `5afcb85848` | remove synthetic event paths from shortcuts and menus | 界面（不跟） | temperature.c 一处 `_preset_tune_callback`（发射器改名）。纯 GUI |
| `e657e96e29` | fix crash selecting the "from image area" preset | 界面（不跟） | temperature.c 一处 `_preset_tune_callback`（SPOT 分支取色器调用）。纯 GUI |
| `6e8673271a` | register the remaining standalone color pickers | 界面（不跟） | temperature.c 一处 gui_init（取色器注册）。纯 GUI |
| `cef1230a39` | add dt_gui_get_widget() macro and apply across all files | 界面（不跟） | temperature.c 一处 `_btn_toggled`（取控件宏）。纯 GUI |
| `890fc18ac8` | migrate dt_iop_togglebutton_new to gesture controller | 界面（不跟） | temperature.c 两处 gui_changed/`_btn_toggled`（手势回调）。纯 GUI |
| `39df8424e6` | Remove unused <assert.h> from source files | 无关 | temperature.c 只删 `#include <assert.h>` 一行。零行为 |
| `efb2f3ae3d` | replace scroll-event and togglebutton callback in tonequal | 无关（日志 artefact） | `efb2f3ae3d~1` 非法（与 UP1-a 的 `bf9320a523` 同类 graft/shallow 假阳性），`-- <文件>` 路径过滤误列，本体未动 temperature.c |
| `ff8f273ab7` | Merge pull request #21806（合并提交，不计入 16 条） | 界面 | 与第一父的差只动 `_preset_tune_callback` 取色器调用（即 e657e96e29 的 GUI 修）。纯 GUI |

塔台预期（16 非合并、多数 gtk4 界面准备、参数 v5 + `late_correction`）
与读 diff 结果一致。

## 二、对照架换钉（19 → 23 片段）

- 清单：temperature 节 19 行全换 `679d594f5d`（pending 标记清零）+ 新增 4 行：
  `temperature_feqf.inc`（math.h:127-132，供 `_params_mode` 经
  `dt_dev_equal_chroma` 用）、`temperature_equal_chroma.inc`
  （develop.c:4382-4388）、`temperature_wb_neutral.inc`
  （develop.c:4431-4440，管线/共享两侧 neutral 初始化）、
  `temperature_wb_struct.inc`（format.h:32-39，`dt_dev_wb_t`）。
  总数门 86 → 90（脚本内硬编码同步改）。
- 字节结论：13 个片段两钉逐字节相同（纯搬家：spectrum/convert/coeffs/
  ignore/pipe/matrices/matrix_pred/preview_pred/colormatrix/isnormal/d65/
  fcn/cie），6 个内容变了（defs/types/array/process/commit/simd），4 个新增。
  `git diff upstream/` 只动 6 文件 + 4 新文件，与预判逐项相符。
- 共享规则应用：19 个 temperature 片段只被 temperature TU 消费
  （`grep include` 亲核），新旧文本无论异同都跟温度一起换；
  `pipe_type_enum.inc` 仍在 5.7.0 等 UP1-c（UP1-a 登记，值未变）。
  `feqf` 与 highlights 的 `highlights_segmath.inc` 内拷贝同字节，
  按 FCNxtrans 先例各自 manifest 自足（分属两 TU 的 static，无冲突）。
- `temperature_wb_struct.inc` 是唯一由 shim 直接 `#include` 的片段
  （pipe/chroma 两结构按值嵌入它，全体消费者必须布局一致；
  hand-copy 会漂，verbatim-include 零漂；MANIFEST 与 README 有注记）。
  `dt_dev_wb_set_neutral` 在 shim 声明、temperature TU 定义，
  chain.c 调用（`dt_dev_prepare_piece_cfa` 同款跨 TU 形态）。
- chain.c 三改：①两侧 `wb` 以 verbatim neutral 初始化（memset 的 0.0
  不是 neutral 的 1.0，必须显式调）；②chroma 发布移到 build phase 之前
  （新 commit 读该对；旧 highlights 在 process 期读，前移无影响）；
  ③build 后把 `pipe.wb.late_correction` 桥回 `chroma.late_correction`
  （旧 highlights 与 StateOut 的读点；UP1-c 随旧 highlights 退役）。
  桥接行记入 README 行为替身表。
- glue：`oracle_temperature_fill` 加 `late_correction` 参数；
  `TempParams` 加同名字段；params blob 尺寸经 `sizeof` 自适应。
- 预览谓词 `temperature_preview_pred.inc` 新 commit 已无调用者，
  留作钉位记录（MANIFEST 注明），零风险。

## 三、转写追到基线

`crates/lightamer-iop-color/src/modules/temperature/mod.rs`（文件头 pin 与
Modified 行同步；全部行号锚改到新钉，逐个 `grep -n` 实证）：

- 参数：FIELDS 加 `late_correction`（Bool，`$DEFAULT: FALSE`）。preset 校验：
  -1 以下拒（InvalidParams）；-1..3 照上游走；≥4（`CAMERA_PRESET_FIRST`，
  即 `DT_IOP_NUM_OF_STD_TEMP_PRESETS`）是相机预设位：multiplier 四键齐全
  则用存储值（上游 commit 在该处不读表，逐字节同语义），缺任一键则
  Backend 分类型拒绝（缺表算不出正确结果，不许悄悄填机内值代替）。
  关断件跳过该拒绝（`applied=FALSE` 时上游不读存储值）。
- commit（`resolve_commit` 对 `_wb_from_params`）：先算两对数（机内 =
  `_find_coeffs` 绿归一，D65 = bogus daylight；与旧版同式），再
  `params_mode`（UNKNOWN 经 `equal_chroma` 匹配，feqf 三道 1e-5 严格小于，
  逐道窄化一次），再 `own_coeffs`（机内/D65 忽略存储值，逐道 `as f32`
  一次舍入，D65 第四道 +inf 原样过），`d->coeffs` 取 applied 结果，
  关断取全 1；late = `applies && !camera_reference && late_param`。
  存储值先校验后忽略（上游 GUI 的滑杆值恒在域内，无实质分歧）。
  `TemperatureCommit` 删 `preset`（对上游删 `d->preset`），改存 late 布尔。
- process 三腿零改动（新旧 process 函数体除发布调用改名外逐字节相同）；
  发布改从 commit 读 late 布尔；直通同改（关断恒清 flag）。
- 历史模型：零改动。`late_correction` 走既有 `SettingValue::Bool` +
  `(Bool, ParamType::Bool)` 校验臂；旧条目缺键按历史模型既有规矩
  （"missing fields take defaults" + `validation_ignores_undeclared_and_unset`）
  照旧过，模块侧缺键读 FALSE。`legacy_params` v4→v5 不转写（A-12）：
  旧 preset=4（D65-late）条目在新语义下读作"相机预设 #0 + 存储值 +
  late=FALSE"，属已知迁移缺口，报告记此一笔，不做特殊处理。
- `PipeState`：零新字段（`camera_reference` 在已转写管线内无消费者：
  旧 highlights 只读 late/两对数，新 highlights（fd7 差）同样只读
  `wb.late_correction` + `wb.coeffs/D65coeffs`——UP1-c 可亲核）。
  大小测试不动：**152 字节**（`size_of::<PipeState>() <= 152` 照旧过）。
  `state.rs` 只改温度子状态文档（锚点 + late 语义）。

## 四、highlights 不动与 §4 结论

- highlights 转写与片段零触碰（`git diff` 无该路径）。
- 形状分析（读 fd7 差，不跑旧 highlights 新读侧）：旧 highlights 的晚校正腿读
  `dsc.temperature.enabled && chr->late_correction` + `as_shot/D65coeffs`；
  新 temperature 经对照架桥接向这三处发布的值，与旧 temperature 同输入下
  发布的值一致（late = 应用&&非相机参考&&flag；机内/D65 对同式）。
  新旧 temperature 之间经链上传的东西没有形状变化，只有 late 的取值规则变
  （D65-late 预设位 → 复选框），而测试改用新形态表达同一 late 意图后，
  两边像素与状态一致。**§4 未触发**：对照门全绿，无需停下。
- 给 UP1-c 的交接（只读结论，不动手）：新 highlights 读侧 = `pipe->wb`
  （`wb.coeffs/D65coeffs/late_correction`）+ `dt_dev_wb_get_rgb_correction`
  （format.h:43-57，未抽）+ `dt_dev_wb_late_correction`（format.h:105-109，
  未抽）；opposed 的 `_opposed_hash` 不再折 late（"已是 temperature 参数的
  一部分"）；clip 腿重加 `dsc.temperature.enabled` 门。

## 五、期望值变化归因（断言零放宽）

门限一行未动；以下测试的期望值/参数因上游行为变而变：

- `3b875937e5`（机内/D65 忽略存储值）：单测 `planar_multiplies_per_lane`
  加 preset=USER（否则机内值覆盖手算）；对照 `synth_xtrans_two_origins`、
  `synth_planar`、`intensity_one` preset 0→2（保"显式值"本意）；
  链测 `ones` 集 preset 0→2（保 stage-identity 断言）；oracle 自测
  `temperature_smoke` preset 0→2。链测 `d65` 集状态断言新增：两边
  coeffs[3] 均为 +inf（旧 1.0）。
- `fd7ddaf7cc`（late 改复选框 + 关断清 flag）：单测 `late_preset_sets` →
  `late_flag_follows_checkbox_on_manual_wb`（USER+flag 开/关/缺键三态）；
  `commit_writes_late_flag_even_when_disabled` →
  `disabled_clears_late_flag`（关断恒清，commit/process 双断言）；
  对照 `non_raw_passes_through` 同改；链测 `late_case` preset 4 →
  preset 0 + flag TRUE（旧 D65-late 形态的新表达；像素与状态门照旧全过）。
- `48474aff4b`（删 `d->preset`）：`TemperatureCommit` 同删，无门值变化。

## 六、没跟的（除 §一界面/OpenCL 表外）

- `legacy_params` v4→v5（旧 preset 4 → 机内+flag TRUE，旧 >4 下移一位）：
  不转写（A-12；darktable 历史兼容非强制）。缺口见 §三。
- 相机预设表（`wb_presets.json` + 查找/匹配/微调）：`_find_coeffs` 预设腿
  照旧跳过（对照架零 count 桩同构）；`reload_defaults` 的 Daylight 预设
  搜索照旧空转；三条 11-12 预设匹配提交属 GUI，不跟。
- `process_cl` 全族、`init_global`、`DT_ILLUMINANT_FROM_WB` /
  channelmixerrgb 联动面、colorin 读侧： OpenCL/未转写模块，不跟。
- `chr->wb.coeffs` 共享副本与 `chr->temperature` 恒发布：对照架 commit
  照原文写（verbatim），Rust 侧无消费者（旧 highlights 不读），不建模。

## 七、验收清单（resume lane 亲跑，第一轮）

- 机器守卫：起工前 `Scripts/machine-guard.sh` →
  `GUARD PASS (heavy=0 free=32% swap=?M disk=?GB)`。五演示各带守卫
  `GUARD PASS`（free 35/38/45/73/74%）。并行度 `-j6`，一次一重活。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=907 failed=0 ignored=8`（896 + 新增 11；107 个 `ok` 行；
  `/tmp/up1b-fulltest.log` 采集，331s）。11 个新增逐个在日志里 `ok`：
  单测 7（`as_shot_ignores_stored_multipliers`、
  `camera_reference_ignores_stored_and_clears_late`、
  `unknown_matching_d65_clears_late`、
  `unknown_matching_neither_applies_stored`、
  `camera_preset_with_absent_keys_refuses_typed`、
  `camera_preset_with_explicit_keys_applies_stored`、
  `manual_wb_publishes_both_pairs`）+ 对照 3
  （`as_shot_mode_ignores_stored_on_both_sides`、
  `d65_mode_applies_daylight_pair_on_both_sides`、
  `unknown_matching_d65_clears_late_on_both_sides`）+ 链测 1
  （`manual_late_chain_matches_oracle_on_one_clipped_tile`）；
  另 2 改名（`late_preset_sets_late_correction` →
  `late_flag_follows_checkbox_on_manual_wb`、
  `commit_writes_late_flag_even_when_disabled` →
  `disabled_clears_late_flag`）。§4 未触发：新 temperature/旧 highlights
  链门全绿。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets
  --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → 首轮 1 error
  （`chain_matches_oracle_on_four_tiles_times_four_param_sets` 102/100 行，
  本波断言所致）→ 按仓内先例加
  `#[expect(clippy::too_many_lines)]` + 一行业由 → 重跑 exit 0，
  warning/error 行 0（`/tmp/up1b-clippy2.log`，412s）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
  --locked` → exit 0，warning/error 行 0（112s）。
- 格式：`cargo fmt --all --check` → exit 0（含 lint 修补后重跑）。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`
  （97 名，4 roots clean）。
- `cargo deny check` → exit 0
  （`advisories ok, bans ok, licenses ok, sources ok`；deny.toml 两条
  未命中许可注记是既有配置面，非失败）。
- 五演示：`Scripts/rust-{session,history,render,decode,stream}-demo.sh`
  → exit 0 ×5，全 `demo: ALL GREEN`，无「测不准」。
- `--check`（`LIGHTAMER_DT_REF` 指向参考克隆）：temperature 23、
  rawprepare 15、hotpixels 12、highlights 40，全 OK。`--pins`：
  ```
  fragments by version:
    dt|679d594f5d: 48
    dt|release-5.7.0: 41
    rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
  fragments by module and version:
    highlights|dt|release-5.7.0: 40
    hotpixels|dt|679d594f5d: 11
    hotpixels|dt|release-5.7.0: 1
    rawprepare|dt|679d594f5d: 14
    rawprepare|rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
    temperature|dt|679d594f5d: 23
  ```
  `--pincheck` → `PINCHECK OK`。总数门 90。
- 归类表完整：§一 16 非合并 + 1 合并逐条有依据。
- `NOTICE` 对照架条、`crates/README.md` 对照架行、`docs/PIPELINE.md`
  温度段，均已跟进（diff 在案）。
- `PipeState` = **152 字节**（临时打印亲测，探针已删；门
  `stays_stack_sized` 绿；`state.rs` 纯文档改动零字段变动）。
- 无新增外部依赖；`Cargo.lock` 零改动（`git status` 无该路径）。

## 八、复审（只读 `omp -p`，结论头 `PASS / 0 error + 4 minor`）

自审实例读 `git diff HEAD` + 4 新片段 + 本报告 §§〇~七，
对参考克隆逐行重抽比对（23/23 SAME、blob 23/23 等、锚点实抽 14 处），
详见 `waves/UP1b-review.log`（原文落盘，一个字未改）。
归类表、对照架、转写逐分支等价、测试覆盖与归因、文档/跨波均为绿。
4 minor 及处置：

- M1：`UP1c-prompt.md` 是塔台 14:45 为下波写的后记（1 行纪律措辞），
  非 UP1b 产物——提交时排除，留工作树。无码改。
- M2：`state.rs:4` 文件头 dsc 锚 `35-64` 仍是旧钉——亲核新钉
  `63:typedef/96:} ` 后改为 `63-96`（纯注释）。
- M3：`state.rs:45` chroma 锚 `172-179` 两端各偏 1——亲核新钉
  `171:typedef/178:} ` 后改为 `171-178`（纯注释）。
- M4：`build.rs` 的 `UPSTREAM_SOURCES` 缺 `temperature_simd.inc`
 （预存缺口：HEAD 与工作树皆无，但 `temperature_tu.c:15` 在位
  `#include`，且本波该片段内容变了）——按字母序在
  `temperature_process.inc` 后加一行。本波同批另有在册文件变动，
  实际重建不受影响，风险低。

另：自审指 REPORT §〇「25 跟踪改动」——指其审阅时的 26 含
`UP1c-prompt.md`；UP1b 自身仍是 25（M1 排除项非我产物）。

## 九、第二轮（复审修完后整套重跑）与终稿清单

- 全套：exit 0，`passed=907 failed=0 ignored=8`，107 ok 行
  （`/tmp/up1b-fulltest2.log`，377s）。
- 六 lint：exit 0，warning/error 行 0（464s）。
- 文档：exit 0，warning/error 行 0（116s）。
- `cargo fmt --all --check`：exit 0。
- 分层/同步/命名：30 crates 无违反 / 97 模块 OK / 97 名 4 roots clean。
- `cargo deny check`：exit 0（四 ok）。
- 五演示：exit 0 ×5，无「测不准」。
- 四模块 `--check`：exit 0 ×4，零 FAIL；`--pincheck` OK。
- 终稿 `git show --name-only HEAD` 全文（31 文件；
  工作树另有塔台 `UP1c-prompt.md` 1 行后记，未收）：
  ```
  .work/gsd/phases/rust-core/waves/UP1b-REPORT.md
  .work/gsd/phases/rust-core/waves/UP1b-review.log
  NOTICE
  crates/README.md
  crates/lightamer-iop-color/src/modules/temperature/mod.rs
  crates/lightamer-iop-color/tests/temperature_oracle.rs
  crates/lightamer-iop-traits/src/state.rs
  crates/lightamer-oracle/README.md
  crates/lightamer-oracle/build.rs
  crates/lightamer-oracle/csrc/chain.c
  crates/lightamer-oracle/csrc/temperature_glue.c
  crates/lightamer-oracle/csrc/temperature_tu.c
  crates/lightamer-oracle/src/lib.rs
  crates/lightamer-oracle/stubs/dt_shim.h
  crates/lightamer-oracle/tools/extract.sh
  crates/lightamer-oracle/upstream/MANIFEST.md
  crates/lightamer-oracle/upstream/temperature_array.inc
  crates/lightamer-oracle/upstream/temperature_commit.inc
  crates/lightamer-oracle/upstream/temperature_defs.inc
  crates/lightamer-oracle/upstream/temperature_equal_chroma.inc
  crates/lightamer-oracle/upstream/temperature_feqf.inc
  crates/lightamer-oracle/upstream/temperature_process.inc
  crates/lightamer-oracle/upstream/temperature_simd.inc
  crates/lightamer-oracle/upstream/temperature_types.inc
  crates/lightamer-oracle/upstream/temperature_wb_neutral.inc
  crates/lightamer-oracle/upstream/temperature_wb_struct.inc
  crates/lightamer-testkit/tests/highlights_chain_laplacian.rs
  crates/lightamer-testkit/tests/highlights_chain_late.rs
  crates/lightamer-testkit/tests/highlights_chain_oracle.rs
  crates/lightamer-testkit/tests/temperature_chain_oracle.rs
  docs/PIPELINE.md
  ```
