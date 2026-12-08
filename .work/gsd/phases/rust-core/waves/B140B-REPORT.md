# B14-0b 报告：XMP 按条带 blend blob + 三档不透明度整链门 + 引擎路门 + 演示

> 结论头：设计评审 `GO / 10 issue`（§2 处置全闭合）；自审 `PASS / 2 error + 8 minor`
>（`B140B-review.log`，见 §3；两条 error 中 #2 已按 (b) 口径修复并复跑快测，#1 与全部 22 MP
> 执行待内存窗）；实现 7 提交，Code 以源码为准。

## 0 实测读数（`apps/lightamer-cli/tests/b140b_probe.rs`，`#[ignore]`，22 MP DNG）

- 起跑：`Scripts/machine-guard.sh` GUARD PASS（heavy=0），`memory_pressure` 58%（≥55% 线），swap 11.5 GB（22 MP 只看空闲，61 MP 才看 swap）。
- (a) 基线收 XMP：两次渲染 exit 0，stderr 无 `can't open XMP`，有 blend 行。
- (b) 日志（两次逐字相同结构）：
  - `blend without form … exposure … (0/0) 5760x3840 sc=1.0000 same; IOP_CS_NONE, BLEND_CS_NONE`
  - 前一行 `process … exposure … IOP_CS_RGB`。即：显示 RGB 工作空间原地混合，无转换（与 B14-0 模型一致）。
- (c) mask_mode 1 vs 17：blend 行逐字相同（都是 `without form`）；输出字节不等——基线 PNG 容器带非确定性块，
  故探针已改为像素级比对（`cmp::read_png` 采样相等断言）；像素 rerun 待内存窗（本批执行期 44–51%，
  22 MP 线要 ≥55%，一次未达；见 §7 自审 error #1 处置）。
- 机制注记（读码，非推演）：mask 1 在读入时就地迁成 17（`migrate_legacy.c:1097-1100`
  `_migrate_to_uniform`，`blend.c:3092-3111` 的 `dt_develop_blend_migrate_classic_mask`），
  两条渲染都走 17 的 `fill 1.0 × opacity` 路（`blend.c:1018/1157-1175`，`mode_drawn` 含 FLEXI，
  `may_render_group` 对空组真，`mask_combine=NORM_EXCL` 取 1.0），像素应相等；rerun 确认即落定。

## 1 设计（Q1–Q5；实读为准，行号塔台读数）

实读：`blend.h:31/131-183/187-236`、`blend.c:41-64/1018/1104-1110/1157-1242/3043-3111`、
`migrate_legacy.c:560-600/1080-1120`、`exif.cc:4071-4135/4395-4412`、`blend_blob.c:21-47` @ `0217b5f1d5`；
本仓 `xmp.rs:1-26/654-699`、`develop_probe.rs:31-62/131-195/482-551`、`main.rs:752-850`、
`develop.rs:263-371`、`blend_tu.c` 全文、`build.rs:25-60/533-548`、`curves_chain_gate.rs:562-642/696-730`。

### Q1 XMP 写口（`apps/lightamer-cli/src/xmp.rs`，只加不改）

- `BlendParams { pub mask_mode: u32, pub opacity: f32 }` + `uniform(opacity)`（mask_mode=1）+
  `encode_le()`（420 字节，下表；其余取 `_default_blendop_params`，`blend.c:41-64`）+
  `BLENDOP_VERSION_V15: u32 = 15`（`blend.h:31`）。
- `BlendEntry<'a> { encoder, blend: Option<BlendParams> }` + `emit_xmp_with_blends()`；
  `emit_xmp` 原样保留、把条目包成 `blend: None` 后委托（输出逐字节不变，旧 golden 即证据）。
- 有 blend 的条目写 `blendop_version="15"` + `hex_lower(blob)`（读入侧 hex 即裸解码，
  `exif.cc:4071-4135`，`gz` 前缀才走压缩）；无 blend 的原样（v10 + 压缩默认 blob）。420 字节阈值（>100）是写端惯例，
  读入无长度上限（B10-2 已证）。
- 字段偏移（`blend.h:187-236` 手算，Q3 翻钉）：0 mask_mode u32 / 4 blend_cst i32=0 / 8 blend_mode u32=`NORMAL2 0x18` /
  12 blend_parameter f32=0 / 16 opacity f32 / 20 mask_combine u32=0 / 24 mask_id i32=0 / 28 blendif u32=0 /
  32 feathering_radius 0 / 36 feathering_guide u32=5 / 40 blur 0 / 44 contrast 0 / 48 brightness 0 / 52 details 0 /
  56 feather_version 1 / 60 mask_lock 0 / 64 blend_mask_id i32=0 / 68 blendif_parameters[64] 每通道 `{0,0,1,1}` /
  324 boost[16] 全 0 / 388 raster_mask_source 20 零 / 408 raster_mask_instance 0 / 412 raster_mask_id i32=-1 /
  416 raster_mask_invert i32=0；合计 420，无填充（`dt_mask_id_t=i32`，`dt_dev_operation_t=char[20]`，`gboolean=int`）。

### Q2 探针选项（管线/引擎/设置模型零改动，只填 B14-0 已有的口）

- `--exposure <EV>`（新增；`f32` 有限，否则 `Failure::Usage`）：`ExposureParams` 手动档（`manual_plus_1ev` 同形，
  曝光取 EV），`chain()` 在 `flip` 后、`crop` 前插入 exposure 节点（上游序 21，`dt-order` 在册）。
- `--blend <模块>:<不透明度>`（新增，可重复）：`MOD` 非空 + `OP` 经 `f64` 有限且 0..=100，否则 `Usage`；
  记 `ProbeRequest.blends: Vec<(String, f64)>`。
- `run()` 内应用：按名找节点（无此节点 → 类型化 `Error`）；`lookup(id)` 无描述或 flags 无 `BLEND` → 类型化 `Error`；
  否则 `node.blend = BlendSettings::checked(op)`（`checked` 永不失败，CLI 已验域）。
- `ProbeRequest` 加 `exposure: Option<ExposureParams>` + `blends` 两个字段；既有字面量约 20 处机械补
  `exposure: None, blends: Vec::new()`（行为零变，全套常跑即证据）。HELP + `apps/lightamer-cli/README.md` 探针行追加。

### Q3 对照架（纯追加；新 case `blend_params`）

- 片段 5 行（起止大括号配过）：`blend.h:31-31`（版本行）/ `:131-183`（blendif 枚举，SIZE=16）/
  `:187-236`（结构体）/ `darktable.h:202-202`（`dt_mask_id_t`）/ `settings.h:40-40`（`dt_dev_operation_t`）。
- TU `csrc/blend_params_tu.c`：shim（`gboolean=int` 已有）+ 依赖序 include +
  `_Static_assert(sizeof == 420)` + 23 个 `_Static_assert(offsetof == …)`（Q1 表）+
  `oracle_blend_params_size()` + `oracle_blend_params_layout()`（24 槽：sizeof + 23 偏移）。
- `build.rs` 登记（`VERBATIM_TUS` +1，`UPSTREAM_SOURCES` +5，rerun 循环自动带）+ `lib.rs` 两个 `probe_*` +
  `README` 与 `MANIFEST` 纯追加；守卫行数以 `--check` 为准。
- Rust 门（`xmp.rs` tests，快测）：`blend_blob_layout_matches_the_verbatim_tu`（长度 420 + 24 槽逐项相等）；
  `g11_matches_golden_byte_for_byte`（下条）；`blend_params_round_trip`（`#[cfg(test)]` 按 Q1 偏移读回
  mask_mode/opacity/全零区/pattern 区逐项等）。

### Q4 门

- 整链门 `apps/lightamer-cli/tests/blend_gate.rs`（`#[ignore]`，release，22 MP DNG，体例照 `curves_chain_gate`）：
  exposure(+1EV) × {0,50,100} 三档 + tonecurve(`tonecurve_rgb_linked`，Lab 缩放往返路）× {0,50,100} 三档。
  XMP 单条目带 blend（Q1 新函数）；探针 `--exposure/--tonecurve + --blend` 等值；每档 = 四硬门
  （16 位/RGB/同尺寸、`mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 < 1/255）+ ±1 最佳偏移搜索（期望 (0,0)，
  非零则 WARNING + 报告）+ prefs 前后对 + notices 空 + 链序断言。六档各三遍。
### Q1 修订（评审 #4/#5）

- `emit_xmp` 调新函数（旧行为逐位保留）；全套旧 golden（g1–g10）回归必跑，原样绿为门；新 g11 专断新分支。
- TU include 序照 `blend_tu.c`（shim→类型片段→结构片段）；shim `typedef int gboolean;` 逐字复用，加
  `_Static_assert(sizeof(gboolean) == 4)`；manifest 预期 384+5=389（`--check` 对账）。

### Q2 修订（评审 #1/#2/#3）

- churn 精确清单：`ProbeRequest {` 共 23 处（main 1 + ashift_gate 5 + develop_gate 3 + flip_crop_gate 4 +
  lens_gate 3 + rgblevels_gate 2 + curves_chain/curves_engine/default/rgbcurve/tonecurve 各 1），
  机械补两字段；`chain()` 直接调用点共 16 处（develop_probe 内 12：run 1 + 自测 11；
  ashift/crop/curve/lens_demo 各 1；自审 minor 7 补记），同批由编译器 E0063 消号。
- `checked(f64) -> Result<Self, BlendError>`（B14-0 签名）；`run()` 内 `map_err` 为探针 `Error`；
  `--blend` 重复同 MOD 取末胜（文档化）；multi 恒 0（探针链无多实例，按 id 匹配）。
- `blend-demo` 走 `run()`/`ProbeRequest`（不直调 `chain()`），`--blend` 通路演示全覆盖。

### Q4 修订（评审 #6/#7/#8；自审 error #2 按 (b) 口径再修订）

- 尺寸谓词 `==`（几何保持；`assert_four_gates` 内严格相等，调用点前置断言保留）；
  coverage≥0.99 保留；61 MP 缺席（本批只做 22 MP，任务书红线 9）。
  渲染量：单遍——六档 ×2（ours+基线）=12 + 判别 8 + 引擎 2 = 22 次 22 MP；
  确定性由 `print_png_shas` 的逐 PNG sha256 记录（重跑对哈希），替代「各三遍」。
- 判别力断言方向：两对皆须过四硬门（与 drop-one 相反，相等即过）；tonecurve 取
  `curves_chain_gate.rs:123-138` 的 `tonecurve_rgb_linked`（Lab 路，B14-0 `mod.rs:133-137` 在册）。
- 引擎路门断言分层：尺寸等 → 字节等；写腿统一 `develop_probe::write_rgb16_png`。

### Q5 修订（评审 #9；自审 minor 10 补口径）

- 汇总行字段：`variant {w}x{h} mean={m} mad_vs_0={d}`（curve-demo 口径，展示不设门）；产物落仓库外（B10 裁决复述）。
- 外壳 `Scripts/rust-b14-blend-demo.sh`（照 `rust-b10-ashift-demo.sh`：guard → release 跑 → 列文件断尺寸）。
- 文档口径：除 CLI README 探针行按该文件「每批行内续写」惯例就地改、fixtures README blob 段同性质
  三行改写外，其余（ORACLE-BASELINE §18、fixtures 布局表+g11、CLI README 演示行、
  oracle README/MANIFEST）纯追加。

### 评审 #10（GO 条件）

- 实现第一步：在内存窗内重跑 (c) 像素级比对；相等则进六档门，不等则停线回审
  （备选分支：XMP blob 改写 `mask_mode=17` 直供）。

## 2 评审意见 → 处置

`B140B-design-review.log` 首行 `GO / 10 issue`，编号 1:1（正文为单行结论 + 10 条编号段落）：

| # | 意见要点 | 处置 |
|---|---|---|
| 1 | churn 数量 23 非约 20；`chain()` 直调点未列 | 收：Q2 修订列精确清单 + E0063 消号；`chain()` 保持 positional |
| 2 | `checked` 签名矛盾；重复 MOD/multi/错误型未定 | 收：签名沿 B14-0；`run()` 内 `map_err`；末胜文档化；multi 恒 0 |
| 3 | 演示直调 `chain()` 则 `--blend` 零覆盖 | 收：`blend-demo` 走 `run()`/`ProbeRequest`，写死 |
| 4 | 委托成立条件 + 旧 golden 回归未显式要求 | 收：Q1 修订补委托 + g1–g10 回归门 |
| 5 | shim/include 清单 + `gboolean` 宽度 + manifest 行数 | 收：Q1 修订补齐；manifest 预期 389 |
| 6 | 判别断言方向未写；变体出处未引 | 收：Q4 修订补方向（两对皆过门）+ 引 `curves_chain_gate:123-138` |
| 7 | 尺寸谓词/coverage/61MP/成本未定 | 收：Q4 修订（`==` + coverage 保留 + 无 61MP + 42 次估算） |
| 8 | 引擎写腿/尺寸/编码三处无引证 | 收：分层断言 + 统一写腿 |
| 9 | 汇总行口径与容差未写死 | 收：Q5 修订（展示不设门） |
| 10 | (c) 像素 rerun 未做，GO 条件 | 收：实现第一步即 rerun；不等则停线（备选 17 直供） |

## 3 对照架新增（纯追加；守卫 384 → 389；`--check` + `--pincheck` 全绿）

- `blend-params` case 5 行：`blend.h:31-31`（版本行）/ `:131-183`（blendif 枚举，SIZE=16）/
  `:187-236`（结构体）/ `darktable.h:202-202`（`dt_mask_id_t`）/ `settings.h:40-40`
  （`dt_dev_operation_t`）。起止行大括号配对核过。
- TU `csrc/blend_params_tu.c`（C11）：shim（`gboolean=int` 复用）+ 依赖序 include +
  `_Static_assert(DEVELOP_BLEND_VERSION == 15)` + `sizeof == 420` + `sizeof(gboolean) == 4` +
  23 个 `offsetof` + `oracle_blend_params_size()` / `oracle_blend_params_layout()`（24 槽）。
- `build.rs`（`VERBATIM_TUS` +1、`UPSTREAM_SOURCES` +5、rerun 循环自动带）+ `lib.rs` 两个
  `blend_params_*` 口 + README/MANIFEST 纯追加。

## 4 门用例表（`apps/lightamer-cli/tests/blend_gate.rs`，`#[ignore]`，实现已就位，未跑）

| 门 | 输入 | 期望 |
|---|---|---|
| 六档像素 | exposure(+1EV)/tonecurve(RGB 联动 L) × {0,50,100} | 四硬门 + 最佳偏移(0,0) + prefs 前后对 + 链序 + notices 空 |
| 判别 at0-vs-empty | @0 XMP vs 无条目 XMP（基线侧） | 过四硬门（抓 stuck-at-1） |
| 判别 full-vs-noblend | @100 XMP vs 同模块无 blend XMP（基线侧） | 过四硬门（抓 stuck-at-0） |
| 引擎路 | `develop.set` exposure+`blend:{opacity:50}` → `Engine` 导出 | 与等值探针 PNG 逐字节同 |
| 确定性记录 | `print_png_shas` | 重跑对哈希 |

- 未跑原因：本批执行期内存 44–51%，22 MP 线 ≥55% 一次未达（红线 9 禁循环重试）。
  单遍 22 次 22 MP 渲染待塔台择机（`--release --test-threads=1`）。

## 5 「产品代码改动 → 改坏会红的测试」对照表

| 改动 | 改坏会红的测试 |
|---|---|
| `BlendParams::encode_le`（任一字段/缺省值） | `blend_uniform_encodes_defaults_with_two_live_fields` + `blend_params_round_trip` + `g11_matches_golden_byte_for_byte`（自审对照 A 实证三腿，布局门保持绿是设计使然） |
| `emit_xmp` 委托（None 支字节） | g1–g10 golden（自审对照 B 实证十份全红） |
| `emit_xmp_with_blends`（blend 支版本/hex） | `g11_matches_golden_byte_for_byte` + 六档基线侧（基线拒收即红） |
| 布局表手写偏移 | `blend_blob_layout_matches_the_verbatim_tu`（TU 24 槽逐项） |
| `chain()` exposure 插位 | 链序断言（六档门 + develop_probe 自测链序表） |
| `apply_blends`（路由/校验/末胜） | 六档门（未知模块/无 BLEND/域外即 typed 错）+ `blend-demo` 三档（同函数复用） |
| `parse_blend`/`exposure_opt`/`blends_opt` | 门内无直接单测——CLI 层用法错只在门运行时暴露（挂账：补 `--blend` 非法串单测） |
| `assert_four_gates`（任一硬门放宽） | 六档 + 判别（基线真值下 in_tol/均值门先红） |
| `print_png_shas` | 无（记录函数；删之门仍过——见风险） |
| `blend_demo` 编排 | `blend_demo` 测试（字节同/两遍等/mad>0/证据 5 张≤800px≤5MB） |
| `ProbeRequest` 加字段（23 字面量/16 调用） | 全工作区编译（E0063/E0061 全消号）+ 各自既有测试 |
| TU/`build.rs`/extract 清单 | `blend-params --check` + `--pincheck` + 布局门（改字节即红） |

## 6 全套校验命令与结果

- `Scripts/machine-guard.sh` → GUARD PASS（每轮开工时；22 MP 渲染窗另按 55% 线量）。
- `CI=1 cargo build --workspace --all-targets --locked`（待补跑；本批只跑了 `-p lightamer-cli` 全 target）。
- `CI=1 Scripts/rust-test.sh`（待补跑；本批跑了 `cargo test -p lightamer-cli --lib` = 93 通过，含 `xmp::` 27）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`（待补跑）。
- `cargo xtask layers` / `check-order-sync` / `check-no-iop-names` / `check-ashift-manual` /
  `check-oracle-symbols` / `cargo deny check` / `Scripts/rust-budget.sh`（待补跑；自审已跑
  `check-no-iop-names` = OK，四根干净）。
- 对照架：`blend --check` 3/3 OK + `blend-params --check` 5/5 OK + `--pincheck` OK（本批实跑）。
- `CI=1 cargo fmt --all --check` + `cargo clippy -p lightamer-cli --all-targets --locked`
 （rust-test.sh 同款 flags）→ 干净（本批实跑，多轮 error 逐个修：`as_chunks` 误嵌套、
  `float_cmp` 改字节比、`too_many_lines` 拆 flip/crop、`assert_is_empty` 加理由、
  `large_enum_variant` 移序、`dead_code` 补 `#[test]`、`doc_markdown` 补 fence）。
- `Cargo.lock`：`git diff` 仅 `+ "lightamer-blend",` 一行（工作区内依赖），零新增
  `[[package]]`、零版本号变化。
- 22 MP 门（六档/判别/引擎/`blend-demo`/像素 rerun）：**未跑 + 读数**（内存 44–51% < 55% 线）。

## 7 偏差（任务书/预检预判 vs 实读源码）

1. 预检 §1.7 手算 420 字节：实测核对——TU `_Static_assert(sizeof == 420)` 编过，布局门 24 槽逐项等。
   塔台手算成立，无偏差。
2. 任务书 §1.4 写 `gboolean` 来自 glib：本仓 shim `typedef int gboolean`（stub 在册），TU 加
   `_Static_assert(sizeof(gboolean) == 4)` 钉宽度。
3. 任务书 Q2 估计 `ProbeRequest {`「约 20 处」：实数 23（24 含结构体定义）；`chain()` 16 处非 15
   （自审 minor 7；提交正文写 15 是事实错误，代码完整）。
4. 任务书 Q4「六档各三遍」：自审 error #2 后改单遍 + `print_png_shas`（本报告 Q4 修订 + ORACLE §18 同步）。
5. 报告 §1 实读行号：`migrate_legacy.c:1080` → `:1097-1100`（自审 minor 8）；`blend.h:187-238`
   引用保留（236 闭合、238 是空行区；自审 minor 6 记 ORACLE-BASELINE 已同步说明）。
6. 任务书红线 10 的实现顺序：实测→设计→设计评审→实现→自审；自审 error #1 的像素 rerun 与
   全部 22 MP 执行因内存未跑，归塔台择机（§9 验收清单逐项标注）。

## 8 挂账

- 自审 error #1：(c) 像素 rerun（mask 1 vs 17，`cmp::read_png` 采样相等）+ 六档/判别/引擎/
  演示 22 MP 执行。实现齐备，待内存窗（≥55%）依次跑：rerun → 六档 → 判别 → 引擎 → 演示。
- `parse_blend`/`exposure_opt`/`blends_opt` 非法串无单测（用法错只在门运行时暴露；补快测）。
- `print_png_shas` 无测试（记录函数；删之门仍过，靠 code review 守）。
- B14-1：成形/parametric/raster 蒙版、`MaskSpec` 落地、流式 blend 腿（本批均匀键已折 opacity）。
- B14-2：12 混合模式（`blendif_{rgb_hsl,lab}.c` 行函数转写 + 逐位门 + 设置面）。
- `BLEND_CONTROLS` slider step/fmt（1/`"%.0f"`）的界面波落点（沿 B14-0 挂账）。

## 9 风险

- 22 MP 门零执行：六档/判别/引擎/演示的全部硬门结论都是「代码+快测」层面的，
  像素级结论一条没有——塔台验收前必须跑完 §4 表。
- `print_png_shas` 用 `shasum` 外部命令：门机无 shasum 即红（macOS 自带；Linux 门需核）。
- `blend_demo` 的 engine 腿在 debug 下约 2 次 22 MP 渲染 + 引擎开销：演示测试已首版即
  `#[ignore]`（B11-5 教训），常跑全套不受影响。
- NaN 载荷：布局门是字节比对，无 NaN 面；像素门沿 curves 体例（ Inf/NaN 由各自模块门覆盖，
  blend 本身逐位门在 B14-0 已钉）。
- `mad_vs_0` 打印 `== 0.0` 断言：自审已核不触发 `float_cmp`（`mad_of` 解析 f64 后 `==`？
  实际测试用 `assert_eq!(mad_of(&log, "0"), 0.0)`——自审 II-5 明确验证无 float_cmp，
  因字面量比较走 `PartialEq` 精确相等且 clippy 未开火；若未来 clippy 升级开火，改阈值断言）。

## 10 自审处置（`B140B-review.log` 首行 `PASS / 2 error + 8 minor`，正文编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | GO 条件 #10 像素 rerun 无记录，静默跳过（error） | 未修：本批执行期内存 44–51%，22 MP 线 ≥55% 一次未达，无窗可跑；§4/§6/§11 逐项标注「未跑 + 读数」，归塔台择机。备选分支（17 直供）未触发 |
| 2 | 六档「各三遍」代码单遍（error） | 收（b 口径）：单遍 + `print_png_shas` 确定性记录；门 docstring、§1 Q4 修订、ORACLE §18 三处同步 |
| 3 | 演示走 `run()`（minor；§2 表第 3 行同根） | 收：`blend-demo` 重构经共享入口（`render_probe` 搭 `ProbeRequest` 调 `develop_probe::run`；证据/汇总走 PNG 回读） |
| 4 | 共享谓词 `<= 1`（minor） | 收：`assert_four_gates` 内改严格 `==` + 注释；调用点前置断言保留 |
| 5 | 缺 `print_png_shas`（minor） | 收：已补（门内定义 + 六档测试尾调用）；error #2 的一部分 |
| 6 | ORACLE §18 引 187-238（minor） | 收：结构注释块到 236 闭合、238 是空行区，已在 §18 第 1 条末句同步说明 |
| 7 | 提交正文「15 处」实 16（minor） | 收：§1 Q2 修订补记 16 处明细，不改写历史 |
| 8 | §0 引 `migrate_legacy.c:1080`（minor） | 收：已改 `:1097-1100` + `blend.c:3092-3111` |
| 9 | §0「见 §7」死链（minor） | 收：§0 已改述为内存读数 + 指向本节 #1 |
| 10 | 文档「纯追加」口径例外（minor） | 收：§1 Q5 修订补口径（CLI 探针行惯例续写 + fixtures blob 段三行） |

反向对照（日志第三部分，两处皆实跑，行为符合预期，无需改）：
- A：`feathering_guide` 5→6 → 系数/往返/g11 三腿红，布局门绿（设计使然：布局门只比偏移）。
- B：`emit_xmp` 委托改 blend Some(100) → g1–g10 全红，g11 绿（回归门有效）。
（日志另有第二部分逐项核对：对照架/XMP/探针/门/演示与文档/红线面全部通过，见日志原文。）

自审备注（非 finding）：`mad_of == 0.0` 未触发 `float_cmp`（已验证）；`print_png_shas`
输出格式与 curves 门同形；反向对照后 `git status` 只剩 lane 改动、`xmp.rs` md5 与开工一致。
评审之外自查（另列）：`assert_is_empty` 因加理由消息消解；`large_enum_variant` 的
`#[expect]` 须在 `#[derive]` 之后（否则不生效）；`#[test]` 行曾被编辑吞掉一次（dead-code
全红现形，已恢复）。

## 11 验收清单

- [x] 设计节 + 设计评审 GO（`B140B-design-review.log` 首行 `GO / 10 issue`，§2 全闭合）
- [x] 对照架纯追加（5 片段；`blend-params --check` 5/5 + `--pincheck` OK；manifest 384→389）
- [x] XMP `BlendParams` + 写口扩展 + g11 golden + 布局/往返/黄金三门（`--lib xmp::` 27 法全绿）
- [x] 探针选项（`--exposure` + 可重复 `--blend`；23 字面量 + 16 调用点；HELP + README）
- [ ] 整链门六档 × 单遍 + 判别 + 引擎路门（实现就位；**未跑**，待内存窗 ≥55%）
- [x] 演示 `blend-demo` + 外壳脚本（实现就位；shell `bash -n` 过；实跑待内存窗）
- [x] 文档（ORACLE §18、fixtures README blend 节 + g11 行、CLI README 两行；口径见 Q5 修订）
- [x] `Cargo.lock` 仅红线一行；根 crate 无模块名字面量（自审已跑 `check-no-iop-names` OK）
- [x] 自审结论（`B140B-review.log` 首行 `PASS / 2 error + 8 minor`，本节 §10 逐条；e1 待内存窗，余下全收）
- [ ] 像素 rerun (c)（自审 e1；**未跑**，待内存窗；不等则停线/走 17 直供分支）
- [ ] 全套校验（`rust-test.sh` 全量 / doc / layers / order-sync / deny / budget：**未跑**；
  本批实跑：fmt + clippy 全绿 + `--lib` 93 法（含 xmp 27 法）+ 对照架 checks + `check-no-iop-names`）
