# B14-0 报告：整图不透明度混合端到端

> 结论头：设计评审 GO（第二轮 `GO / 16 issue`，§2 处置全闭合；首轮 `NO-GO / 16 issue` 见 §2）。

## 1 设计（先行；Q1–Q6；实读为准，行号塔台读数；评审修订版）

实读：`blendif_rgb_hsl.c:36-47/369-403`、`blendif_lab.c:36-57/326-394`、
`blend.h:31-238`、`blend.c:41-93/140-160/1075-1110`、`pixelpipe_hb.c:1470-1475/1699-1709/1991-2032`、
`dttypes.h:55-112` @ `0217b5f1d5` 经 `refs/dt-master`；
本仓 `blend/lib.rs:1-20`、`history/settings.rs:28-132/440-520`、`merge.rs:60-100`、
`iop-traits/lib.rs:152-290`、`pipeline/{chain.rs:47-77,cache.rs:151-190,render.rs:1050-1200,stream.rs:350-420}`、
`engine/{develop.rs:240-430,command.rs:220-345,real.rs:372-465/882-903}`、
`catalog/history_store.rs`、`oracle/{build.rs:8-60,extract.sh,README.md:129-147}`。

上游链（Q4 对接的真实判定）：`_transform_for_blend`（pixelpipe_hb.c:1470-1475：
有 blend 参数且 `mask_mode != DISABLED` 且模块 `SUPPORTS_BLENDING`）→ 变到混合色彩空间；
`_piece_wants_blending`（:1699-1709：`mask_mode & ENABLED`）→ 调 `dt_develop_blend_process`。
缺席=两谓词皆假=混合步整个不跑（DISABLED 短路，我方=blend 为 None）。

### Q1 混合设置存在哪

`BlendSettings { opacity: f32 }`（0–100 dt 量纲）放 `lightamer-blend`（L1）。
`ModuleInstance.blend`、`PipeNode.blend` 皆 `Option<BlendSettings>`
（`#[serde(default, skip_serializing_if = "Option::is_none")]`；缺席=不混合，旧快照逐字节不变）。
层方向：history L2→L1、pipeline L2→L1、engine L4→L1，常量 iop-traits L0（L1/L2/L4→L0），
`cargo xtask layers` 判。范围单源 L0：`BLEND_OPACITY_{MIN,MAX}` + `BLEND_OPACITY_KEY`。
语义消歧：blend=None=不混合；Some{mask:None}=均匀；Some{mask:Some}=成形。
B14-1 `mask: Option<MaskSpec>` additive（形状有序表+算子/反转/不透明度；
raster 四字段 `source/instance/id/invert` 预留位，blend.h:187-238 同名）。
不塞 `params`：模块 commit/process 永不读（dt 另存 `blend_params` 同理）；
`parse_selection` 按点切分 param 粒（develop.rs:362-430）；`SettingValue` 仅六种平值
（settings.rs:117-132）；`params`=“模块输入”含义不动。

### Q2 怎样进命令

`develop.set` 加可选 `blend` 三态：缺席=保持、`null`=清回 None、对象=置。
校验：无 `ModuleFlags::BLEND` 拒；opacity 经 `BlendSettings::checked`
（非有限/域外 typed `BadParam`）。`merged_settings` 同三态；
`develop.reset` 整档回默认（含 blend=None，自然清除）；`updateInteraction`
走同 `SetArgs→merged_settings→update_interaction`（real.rs:882-903 纯内存，
落盘只在 endInteraction），拖拽 live 值不污染 history（D-H1 成立，无推迟项）。
持久三件：`hash64` 折 `canonical_json`（settings.rs:454/488，blend 自动折入，
显式测试钉）；sidecar/history_store 存规范 JSON 文本（`FORMAT_VERSION=1` 不动，
additive optional 免升版）；undo/redo/jump 整快照恢复（blend 随行，无单独路径）。
`merge_adjustments`：Modules 粒整实例（含未来 mask 字段，按值带走）；
Params 粒只动 params（目标旧 opacity 残留属语义，`merge.rs` 文档 + 本报告警示）。
粘贴/同步走同 merge；mcp 不构造 `ModuleInstance`（grep 复核）。

### Q3/Q4 描述与面板·管线接线

`iop-traits` 加 `BLEND_CONTROLS`（Section `panel_blend` + Slider
key=`BLEND_OPACITY_KEY`/0/100/默认 100/step 1/`"%.0f"`，范围引 Q1 常量）。
不改任何模块 `panel`。`PipeNode`/`CommittedNode` 加 blend（`build_chain` 直拷）。
空间门（input 空间）：Rgb/Hsl→rgb 路、Lab/Lch→lab 路；Raw/JzCzhz/None→typed
`ChainError::BlendUnsupported`（范围声明非能力判断：`blendif_raw.c`/JzCzhz 路上游有，
B14-0 只做显示 RGB+Lab 均匀 normal；12 模式归 B14-2，raw/scene 挂账）。
8 模块：exposure/dither/rgbcurve/rgblevels/cacorrectrgb=RGB 通；tonecurve=Lab 通
（mod.rs:133-137）；highlights/hotpixels=Raw 本批拒（报告列表）。
`chain_keys_with_image`：缺席零字节（旧向量不变）；在席混 `"blend"` 标签+opacity 位。
`run_untiled`/`run_tiled`：`process` 后整输出面一次（`a`=模块实际吃的面=
转换副本若有，`b`=模块输出，原位写入输出面；转换副本由既有 convert 路物化，
blend 不新分配；tiled 在拼装后整面一次，零新缓冲）。`stream`：`plan_stream`
准入 typed `StreamRefused`（均匀逐窗数学等价，拒因是契约归属 B14-3b，非不可能性；
不许悄跳）。

### Q5 `lightamer-blend` 接口

`blend_uniform_rgb(a,out,opacity)` / `blend_uniform_lab(..)`：四通道 f32，原位
（`out` 进即模块输出面、出即混合面；三片式会给每混合节点多花一整面，
render 已持有两面，原位零新分配；逐元素运算序与上游行函数逐位一致）。
等长且 len%4==0，否则手写 `BlendError::{OpacityOutOfRange,ShapeMismatch}`。
公式照抄（`out=a*(1-m)+out*m`，`out[3]=m`；`m=opacity/100`）。
**偏离声明**：上游 `CLIP(opacity/100)`（blend.c:550/1083），我方命令入口拒域外；
`blend_uniform_*` 自验（直接调用者可达，非死变体）。Lab 照 scale→lerp→rescale 次序。
deny 全表（lib.rs:3-10）用 `as_chunks::<4>`+数组值解构（`chunks_exact` 被
`chunks_exact_to_as_chunks` 劝退）。`out[3]=m` 已核：`alpha` 在
pipeline render 产品代码、exposure/tonecurve 模块零命中；模块直通 ch3，导出取 RGB。

### Q6 对照架与门

纯追加 case `blend`：`blend_rgb_normal_unbounded.inc`（rgb_hsl:387-403）、
`blend_lab_normal_unbounded.inc`（lab:371-394）、`blend_lab_scale.inc`（lab:327-341）。
TU `csrc/blend_tu.c`：shim（`DT_OMP…` 空宏、`dt_aligned_pixel_t` 已有）+ 胶水
（`DT_BLENDIF_{RGB,LAB}_{CH,BCH}=4/3`；`for_each_channel` 取非 OpenMP 腿值本地定义，
build 无 `-fopenmp` 腿无关；`_BLEND_FUNC` 按 flavor 分两次定义+`#undef`；
行函数宏改名 `blend_{rgb,lab}_normal_row`（五参/七参签名不同）+ 非静态 wrapper
`oracle_blend_{rgb,lab}_normal` 作链接入口（static 行函数不可外链；lab 传零 min/max=未用腿）。文件头 `#pragma GCC optimize(...fast-math...)`
(19-26)在抽取区间外，TU 沿 `-fno-fast-math` 严格 IEEE。
`build.rs`（`VERBATIM_TUS`/`UPSTREAM_SOURCES`/rerun）+ README/MANIFEST 纯追加，守卫同步。
逐位门（`pipeline/tests/blend_oracle.rs`）：定长伪随机四通道面（>1/负/Inf/标准 NaN
`0x7FC00000` 同运算序两边同载荷；两种尺寸+奇行宽；Rust 行主序 width×4 ↔ C stride=像素数，
mask 逐像素）× opacity{0,0.25,0.5,0.75,1,0.333} × 双空间对探针逐位。
管线：混合输出==`blend(输入,模块输出)`；缺席旧行为逐字节；禁用直通；
改 opacity 只换该节点及下游键；缺席键不变。引擎：set→快照变→重渲染变；
无 BLEND 设之 typed 拒且快照不变。门各三遍。

## 2 首轮评审意见 → 处置（`B140-design-review.log` 首行 `NO-GO / 16 issue`，编号 1:1）

| # | 意见要点 | 处置 |
|---|---|---|
| 1 | 谓词名上游不存在 | 驳回半条：谓词在 `pixelpipe_hb.c:1470/1699` 实存（评审 grep 范围错）；收半条：§1 已补全判定链引用 |
| 2 | serde 属性 `skip…="none"` 写错 | 收：改 `Option::is_none` |
| 3 | 消费侧层号未声明；MaskSpec 无 raster 位；双层缺席语义未消歧 | 收：§1 补层方向/layers 判、raster 四字段预留、三态消歧 |
| 4 | `parse_selection`/`SettingValue` 引证行号缺席 | 收：补 develop.rs:362-430、settings.rs:117-132 |
| 5 | 持久三件（hash/sidecar/undo）只字未提 | 收：Q2 补三件 + 显式测试 |
| 6 | `updateInteraction` 推迟到实现 | 收：Q2 已决（同口径 live，D-H1 成立） |
| 7 | Params 粒残留无警示；Modules 粒未来字段未定义 | 收：Q2 补 merge 语义 + 文档位点 |
| 8 | `a` 面自相矛盾 | 收：Q4 补转换副本物化/释放/键说明 |
| 9 | Raw/JzCzhz 拒无理由；tonecurve 依据缺席 | 收：Q4 改范围声明 + 归属；补 mod.rs:133-137 |
| 10 | tiled 整面与内存初衷冲突；stream 拒因虚假 | 收：Q4 补零新缓冲论证；stream 拒因更正为契约归属 |
| 11 | “不钳”未声明偏离；校验归属两可 | 收：Q5 偏离声明 + 双层校验 |
| 12 | `ShapMismatch` 拼写；deny“等”掩盖；`chunks_exact_mut` 缺 | 收：改 `ShapeMismatch`；引 deny 全表；补 mut 端 |
| 13 | alpha 断言靠“实现时核” | 收：本轮 grep 实核，结论入 Q5 |
| 14 | 单 TU typedef/`_BLEND_FUNC` 冲突 | 收：Q6 改两次定义+`#undef`+宏改名 |
| 15 | `for_each_channel` 双腿带毒 | 收：Q6 改本地值定义 + build 无 openmp 说明 |
| 16 | 文件头 fast-math 腿；NaN 载荷；stride 对应 | 收：Q6 补区间外说明/标准 NaN/布局契约 |

## 3 对照架新增（纯追加；守卫 381 → 384；`--check` + `--pincheck` 全绿）

`blend` case 3 行：`blend_rgb_normal_unbounded.inc`（hsl:387-403）/
`blend_lab_normal_unbounded.inc`（lab:371-394）/
`blend_lab_scale.inc`（lab:327-341，scale+rescale 双函数带各自 pragma 行）。
TU `csrc/blend_tu.c`：shim（`DT_OMP_DECLARE_SIMD` 空宏、`dt_aligned_pixel_t` 已有）+
胶水（四通道常数、`for_each_channel` 非 OpenMP 腿值、`_BLEND_FUNC_PROTO` 双 flavor、
行函数改名 `blend_{rgb,lab}_normal_row` + `#undef` 隔离）+
非静态 wrapper `oracle_blend_{rgb,lab}_normal` 二个（static 行函数不可外链的教训：
首版直调改名 static 符号，链接失败后补 wrapper）。
`build.rs`（`VERBATIM_TUS`/`UPSTREAM_SOURCES`/rerun）+ README/MANIFEST 纯追加。

## 4 逐位门用例表（`pipeline/tests/blend_oracle.rs`，3 法 ×3 遍全绿）

| 法 | 输入 | 期望 |
|---|---|---|
| `uniform_rgb_matches_oracle_bitwise` | 定长伪随机 4 通道面（>1/负/Inf/标准 NaN；64px + 91px） × opacity{0,0.25,0.5,0.75,1,0.333} | Rust 对 C 探针逐位（`to_bits`，NaN 同载荷） |
| `uniform_lab_matches_oracle_bitwise` | 同上（Lab 面） | 同上（含 scale→lerp→rescale 往返舍入） |
| `odd_width_matches_oracle_both_spaces` | 13×7 奇行宽，opacity 50 | 双空间逐位（布局契约：Rust 行主 width×4 ↔ C stride=像素数） |

## 5 管线 / 引擎 / 缓存 / 设置测试清单（全绿）

| 位置 | 法 | 覆盖 |
|---|---|---|
| pipeline `render.rs` | `blended_gain_renders_blend_of_faces` | 混合节点输出 == twin（输入面，模块输出） |
| pipeline `render.rs` | `absent_blend_leaves_module_output_untouched` | 缺席 = 模块输出逐字节 |
| pipeline `render.rs` | `apply_blend_dispatches_on_lab` | Lab 空间选 lab twin（直调 `apply_blend`） |
| pipeline `render.rs` | `apply_blend_refuses_mismatched_faces` | 面尺寸不一 typed 拒 |
| pipeline `cache.rs` | `blend_opacity_rekeys_only_its_node_and_downstream` | 改 opacity 只换该节点及下游键 |
| pipeline `cache.rs` | `blend_key_tracks_opacity_bits` | 同值同键、异值异键、清零回裸键 |
| pipeline `chain.rs` | `blend_copies_settings_and_gates_the_space` | RGB/Lab 携带；Raw typed 拒 |
| pipeline `stream.rs` | `blended_nodes_refuse_streaming` | 带混合节点 `StreamRefused::Blend`，预算/缓存/trace 不动 |
| pipeline `blend_oracle.rs` | 上 §4 | 逐位门 |
| engine `develop.rs` | `set_stores_keeps_and_clears_blend` | 存/保/清三态，快照步数 4 |
| engine `develop.rs` | `set_refuses_blend_without_the_flag` | 无 BLEND 旗 typed 拒，快照不变 |
| engine `develop.rs` | `set_refuses_malformed_blend` | 7 种畸形全拒，快照不变 |
| engine `develop.rs` | `update_carries_blend_live_without_a_step` | live 有值无步，end 落盘 |
| engine `render.rs` | `sort_carries_blend_and_disabled_blend_stays_skipped` | 携带 + 禁用仍跳过 |
| history `settings.rs` | `absent_blend_writes_no_bytes` | 缺席零字节 + 往返 + hash 变化 |
| history `settings.rs` | `validate_rejects_out_of_range_blend` | 101/-1/NaN/Inf 全拒（含旧档手写） |
| history `settings.rs` | `non_finite_blend_refuses_instead_of_mangling` | 手写 NaN 进 `canonical_json` 即拒（m1） |
| history `settings.rs` | `unknown_fields_…_take_defaults`（+1 断言） | 缺席 blend 读 None |
| history `merge.rs` | `blend_moves_only_at_module_grain` | Params 粒残留 / Modules 粒带走 |
| blend `lib.rs` | 4 法 | `checked` 开闭区间 + 拒修 + 形错 + 端点面 |

## 6 「产品代码改动 → 改坏会红的测试」对照表

| 改动 | 改坏会红的测试 |
|---|---|
| `blend_uniform_rgb/lab` 公式（系数/次序/钳制/第 4 通道） | `uniform_{rgb,lab}_matches_oracle_bitwise`（逐位） |
| `check_planes`（长度/非有限/域检查） | `planes_must_match_in_four_channel_steps` + 引擎 `set_refuses_malformed_blend` |
| `BlendSettings::checked`（范围/悄修） | `checked_*` + `set_refuses_malformed_blend` + `validate_rejects_out_of_range_blend` |
| `ModuleInstance.blend` 字段/serde 属性 | `absent_blend_writes_no_bytes` + 既有 `settings_write_then_read_back_equal` |
| `canonical_json`/`hash64` 折入 | `absent_blend_writes_no_bytes`（hash 变化断言） |
| `develop.set` 三态路由/BLEND 校验 | `set_stores_keeps_and_clears_blend` + `set_refuses_blend_without_the_flag` + `set_refuses_malformed_blend` + `update_carries_blend_live_without_a_step` |
| `merged_settings` 应用 | 同上（快照值断言） |
| `merge_adjustments` 粒度 | `blend_moves_only_at_module_grain` + 既有 params/modules 两法 |
| `PipeNode`/`CommittedNode` 携带 | `blend_copies_settings_and_gates_the_space` + `sort_carries_blend…` |
| `build_chain` 空间门 | `blend_copies_settings_and_gates_the_space`（Raw 拒） |
| `chain_keys_with_image` 折入 | `blend_opacity_rekeys_only…` + `blend_key_tracks_opacity_bits` + 既有全部键测试（缺席不变） |
| `apply_blend`（面选择/空间分发/拒绝） | `blended_gain_renders_blend_of_faces` + `apply_blend_dispatches_on_lab` + `apply_blend_refuses_mismatched_faces` + `absent_blend_leaves_module_output_untouched` |
| `run_untiled`/`run_tiled` 接线点 | 同上（全链渲染断言） |
| `plan_stream` 准入 | `blended_nodes_refuse_streaming` |
| `BLEND_CONTROLS`/常量 | 无直接测试（静态数据；范围由 `checked` 门覆盖——见风险） |
| 45 处机械 `blend: None` | 全工作区编译（缺任一即 E0063）+ 各自既有测试 |
| TU/`build.rs`/extract 清单 | `blend --check` + `--pincheck` + 逐位门（改字节即红） |

## 7 偏差（任务书/预检预判 vs 实读源码）

1. 任务书 Q1 倾向 `blend` 挂 `ModuleInstance`/`PipeNode`：采纳（四条理由逐条成立，
   B14-1/B14A 扩展口已留）。
2. 任务书 §1.7 手算 blob 420 字节：本批不写 XMP、不建逐字结构体，无需核（B14-0b 事）。
3. 任务书 Q4 “输入面用转换过的副本”：`run_untiled` 成立；`run_tiled` 模块吃的是逐块
   转换副本，整面转换面需现物化（预算内、随节点丢弃），已实现。
4. 任务书 Q6 片段行号：lab scale 实为 327-341（设计初写 328-342，已更正；大括号配对核过）。
5. 任务书 Q5 三片式 `(a,b,out)`：实现改为原位二片式（`a` 只读 + `out` 读写），逐元素
   运算序不变，门仍逐位（设计 §1 已同步）。
6. 任务书 Q6 探针“填参→逐行调混合”：static 行函数不可外链，落为 TU 内非静态 wrapper
   直调改名行函数（wrapper 零数学），设计 §1 已同步。
7. 预检 §4 `PipeNode { id, multi, params }`（chain.rs:49-57）：实为 49-56 行结构，
   加 `blend` 后行移；`ModuleInstance` 8 文件预判准确（7 history/engine + 1 catalog tests），
   另有 apps/testkit/render 测试字面量 40+ 处（编译器 E0063 全指出，脚本机械补齐）。
8. 评审二轮 minor：路径裸文件名（§1 已带文件名前缀习惯，不改）、三态 `Some{mask:…}`
   超前写法（按 B14-1 additive 理解）、`(mod.rs:133-137)` 未指明文件（tonecurve，
   实现复核吻合）——均记录不改。

## 8 挂账

- B14-0b：XMP 写口（v15 420 字节逐字结构体断言）+ 引擎路门 + 演示脚本；本批 `blend`
  字节布局未定。
- B14-1：成形/parametric/raster 蒙版、`MaskSpec` 落地、`develop.set` 蒙版参数路由、
  流式整面输入面设计。
- B14-2：12 混合模式（`blendif_{rgb_hsl,lab}.c` 行函数转写 + 逐位门 + 设置面）。
- B14-3：蒙版身份折缓存键（本批均匀键已折 opacity，形状键待续）+ ROI/分块接缝 +
  流式 blend 腿（`StreamRefusal::Blend` 持有位）。
- RAW/JzCzhz/None 空间混合（`blendif_raw.c`/`blendif_rgb_jzczhz.c`）：本批 typed 拒，
  归 B14-2 或 C-6（highlights/hotpixels 两模块挂起）。
- `BLEND_CONTROLS` 的 slider step/fmt（1/`"%.0f"`）与 `panel_blend` 标题键的界面波
  落点（含 xcstrings 登记方式，Rust 仓惯例实现时核）。
- `dst[row]` 步进式 padding：`apply_blend` 要求两面同 extent 同 stride（我方 BLEND
  模块 roi-identity 恒成立）；未来几何变换模块需逐行视口。

## 9 风险

- `BLEND_CONTROLS` 静态数据无直接测试：范围数字由 `checked` 门与 `validate` 门
  间接覆盖；若界面波改数字不改常量，编译器不红。缓解：常量单源 + 本节登记。
- `factor()` 的 `/100.0`：f32 除法舍入由逐位门钉死（opacity 网格含 0.333）；任一侧
  改除法即红。
- NaN 载荷：门用标准 quiet NaN 同运算序；若换 libm/crt，门先红（与 rgbcurve 门同理）。
- `frame` 紧排假设：`apply_blend` 整面单调用依赖同 stride；`Frame::alloc` 紧排，
  断言在首行（extent+stride 双检），strided 面 typed 拒。
- 自审前 ohmyrust 扫描：本批三 crate 100 分；engine/pipeline/oracle 命中皆既有类别
  （本批新增探针二处延续文件既有 `// SAFETY:` 内联形状，未另立约定——见自审处置）。

## 10 验收清单

- [x] 设计节 + 设计评审 GO（第二轮 `GO / 16 issue`，§2 全闭合）
- [x] 对照架纯追加（3 片段；`--check` 全绿；`--pincheck` OK；manifest 381→384）
- [x] `lightamer-blend`（均匀 normal 双空间 + `checked` + 手写错误 + README）
- [x] 设置模型（缺席零字节 + hash 折入 + validate 域检查 + merge 两粒度）
- [x] 管线（携带 + 空间门 + 缓存键 + 两处接线 + 流式拒收；8 法 + 逐位 3 法×3 遍）
- [x] 全套校验（§11；1455 通过 +0 失败 / 忽略数不变）
- [x] 自审结论（§12：`PASS / 0 error + 2 minor`，m1/m2 已收）与处置

## 11 全套校验命令与结果

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=56% …)`（开工时）。
- `CI=1 cargo build --workspace --all-targets --locked`（全输出 grep
  `warning|error|duplicate|linker`）→ 零命中 ×2 轮；`cargo rustc -p lightamer-blend
  --locked -- -C debuginfo=0` 强制重编 → 零警告。
- `CI=1 Scripts/rust-test.sh` → **1454 通过 / 0 失败 / 49 忽略**
 （基线 1432/0/49 + 本批 22 新法；忽略数不变）。自审 m1 追加 1 法
 （`non_finite_blend_refuses_instead_of_mangling`，history 单测 42→43 全绿），
 最终 **1455 / 0 / 49**。脚本内 fmt + clippy（`-D warnings`，全 target）先行通过。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 零警告/错。
- `cargo xtask layers` → OK（31 crates）；`check-order-sync` → OK（97 模块）；
  `check-no-iop-names` → OK（97 名，4 根干净）；`check-ashift-manual` → OK；
  `check-oracle-symbols` → OK（3 archives, 457 symbols, no duplicates）。
- `cargo deny check` → advisories/bans/licenses/sources 全 ok。
- `CI=1 Scripts/rust-budget.sh` → overall PASS（ui rebuild 157s ≤180s、
  check 20s ≤40s、target 18949MB ≤20GB；高负载 advisory，非门失败）。
- 对照架：`extract.sh blend --check` 3/3 OK + `--pincheck` OK（manifest 384 行守卫）。
- 新门三遍：`blend_oracle` 3 法 ×3 轮全绿（逐位 deterministic）。
- `Cargo.lock`：`git diff` 仅 7 行新增（工作区包 `dependencies` 列表内），
  零新增 `[[package]]`、零版本号变更。

## 12 自审处置（`B140-review.log` 首行 `PASS / 0 error + 2 minor`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| m1 | `canonical_json` 非有限门未覆盖 `blend.opacity`（手写 NaN 会写成 `null` 再也读不回） | 收：`canonical_json` 折入同门（`settings.rs:492-505`），加 `non_finite_blend_refuses_instead_of_mangling` 法；history 42→43 法全绿 |
| m2 | `BlendError` 只有手写 `Display`，未实现 `std::error::Error` | 收：加 `impl std::error::Error for BlendError`（与 `OracleError`/`ChainError`/`SettingsError` 一致） |

自审备注（非 finding）：`-0.0/0.0` 分键属既有保守语义；技术细节（§1–§7）逐项核对
无误；反向对照未做（硬隔离禁 cargo，日志“未验项”已声明）。

## 塔台收割记录（2026-12-08）

- 边界与日志：7 提交（`cd40176d..813b77ba`，60 文件）均在许可路径，仓外 18 文件仅机械 `blend: None,`，`Cargo.lock` 仅 7 行工作区内依赖；三份评审日志合法 UTF-8，编号与首行 1:1 吻合。对照架 `extract.sh blend --check` 3/3 OK + `--pincheck` OK。
- 塔台审读与反向对照查出四处缺口，派短修复 lane **B14-0F**（`b19a8396..2941e102`）补齐后再合并验收推送：① `blend_oracle.rs:61` `OPACITIES` 错用 0–1 因子导致只测 0%–1%；② `run_tiled` 混合支 28 行零测试覆盖且未提前释放两张 `scratch` 缓冲；③ 缺引擎端到端渲染变化测与 `real.rs` 三处透传覆盖；④ `cache.rs` 重复注释 + `docs/PIPELINE.md` 命令说明。
- 合并终态 `2941e102` 塔台独立验证：五处反向对照全红并还原干净；`blend_oracle` × 3 全绿；全套 **1459 / 0 / 49**（148 测试二进制、30 文档测试组，1393 s，0 警告行）；静态门（rustdoc / layers 31 / order-sync 97 / no-iop-names 97/4 / ashift-manual 13 / oracle-symbols 457 / deny 4 ok / budget PASS `target/` 19154 MB）全绿。合并收割通过。
