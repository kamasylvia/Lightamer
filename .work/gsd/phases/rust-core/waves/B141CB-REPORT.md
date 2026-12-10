# B14-1c-b：蒙版组的算子与组设置进 XMP + 22 MP 整链门

## 续做（B141CB-R，接手断点）

前一个实例 21:55 开工、22:19 因模型连接中断退出（`OpenCode Go: connection lost mid-reply`），不是任务本身的问题。本实例 22:21:57 接手，时间盒重新起算 150 分钟。

接手时的树（22:22 实读）：

- `HEAD = 76cfd85d test(cli): pin the default mask group marker bytes`（§2.1 的钉子已提交，未重做、未改断言）。
- `git status --porcelain --untracked-files=no` 只有 `M apps/lightamer-cli/src/xmp.rs`（+48 / −3）= §2.2 的半成品。
- `CI=1 cargo check -p lightamer-cli --all-targets --locked` 红在 5 处 `MaskGroup` 字面量缺字段（预期）。

对半成品做了什么：

1. 逐条对着设计评审的 I1–I10 复核：`I1`（手写 `Default`，`group_opacity = 1.0`）成立；`I2`（`lightamer_blend::mask::MaskOperator` 模块路径）成立；`I5`（三个公开字段的文档注释：`operator` = marker 的 `DT_MASKS_STATE_FLEXI_*` 位、`invert_output` = `1 << 16` 且注明不是成员的 `INVERSE`、`group_opacity` = 偏移 172 的增益且在反转之后）成立；marker 布局（`state` 8..12、`group_opacity` 172..176）与上游逐位复核一致。没有发现需要推翻的半成品内容。
2. 补齐 §2.2 的其余部分：11 处结构体字面量（不是任务书的 10 处、也不是评审的 10 处，见 §1）、七个算子 / 输出反转 / 不透明度 / 显式缺省的手写十六进制单测。
3. 依次做完 §2.3（整链门）、§2.4（CLI 旗标），各自独立提交，每块过 fmt / clippy / rustdoc。
4. 设计评审已由上一实例完成（`waves/B141CB-design-review.log`，首行 `NO-GO`），本实例不再派第二轮（评审自己写明 I1/I2 改完不需再审）。

I1–I10 逐条处置（细节表见 §4.1）：

| 编号 | 处置 |
|---|---|
| I1 | 手写 `Default`（1.0）已在半成品，核实；显式缺省 = `DEFAULT_MARKER_HEX` 有单测钉死 |
| I2 | 模块路径 `lightamer_blend::mask::MaskOperator` |
| I3 | 「两者之间」自校准：spread > 40 + 严格介于 + 不等于任一 + 增益 0.5..=0.7（实测 0.646） |
| I4 | 字面量实为 11 处（非 10），全补 |
| I5 | 三字段文档注释要点齐全（位名、`1<<16` 非成员 `INVERSE`、172 处且在反转之后） |
| I6 | README / HELP / `check_only` 三处同批 |
| I7 | 6 个 CLI 单测（含显式 maximum 的 spec 与 marker 逐字节） |
| I8 | 报告不把 invert 当 maximum 的正对照（§3.2 写「FIRST + 反转」，maximum 由间接点 + 硬门覆盖） |
| I9 | `LIGHTAMER_MASK_OP_ONLY` 过滤器；最终跑全八；自审 m3 后又加未知名 panic + `ran > 0` |
| I10 | 两个引擎门各一个测试函数（本批新增 `#[ignore]` 门因此是 3 个） |

## 0. 摘要

- 时间盒：22:21:57 起，约 60 分钟收口（收尾提交 `0463ee40`/`e1edd128` 之后），未超 150 分钟。
- 提交（基线 `d23aae34`，全部在本地，**未 push**）：

  | SHA | 主题 |
  |---|---|
  | `76cfd85d` | test(cli): pin the default mask group marker bytes（前实例，未改断言） |
  | `4ee9ebc0` | feat(cli): write the mask group operator, invert and opacity into XMP |
  | `28fb02ab` | test(cli): gate the flexi mask operators on the 22 MP chain |
  | `36cdd207` | feat(cli): expose the mask group settings on develop-probe |
  | `498952e3` | test(cli): correct the operator fixture notes and harden the variant filter（自审 minor 处置） |

- 全套 `CI=1 Scripts/rust-test.sh`：1585 通过 / 0 失败 / 66 忽略（§0.1）。
- 重门 `operators_match_baseline`：两次跑满（§0.9 的上限），第二次绿。
  - 起止：第一次 22:47:53–22:49:50（失败，我的区域期望表算错，见 §3.1）；第二次 22:51:43–22:54:15（测试体 110.26 s，含 release 构建墙钟 152 s）。
  - 峰值 RSS（`/usr/bin/time -l`）：`3308470272` 字节 = 3.08 GiB（整个测试进程，含 16 次 22 MP 探针 + 18 次基线渲染中的最大值）。
  - 偏好比对：测试体自带，`defaults export org.darktable` 前后逐字节相同（断言通过）。
  - 八个变体、八列区域期望全部落位；四道硬门在全部八个变体上 `max=1 / p99=0 / in_tol=1.000000000`，`mean_lsb` 0.002147–0.002704（见 §3.2）。
- 引擎门：`mask_engine_difference_export_matches_probe` 23:15:31–23:16:18（测试体 7.25 s，峰值 RSS 3422126080 B = 3.19 GiB）；`mask_engine_group_invert_export_matches_probe` 23:16:22–23:16:42（测试体 7.51 s，峰值 RSS 3710926848 B = 3.46 GiB）。两者都 `engine == probe` 逐字节、5760×3840、偏好前后相同。
- 单测：lib 109（原 104 + 5 个 xmp 新增）、bins 14（原 8 + 6 个 CLI 新增）、`mask_gate` 非忽略 2 过 / 11 忽略（原 8 + 本批 3）。

### 0.1 全套读数

- `CI=1 Scripts/rust-test.sh`（22:58:02–23:15:19）：**1585 通过 / 0 失败 / 66 忽略**（183 个结果组）；fmt、clippy（`-D warnings` + 六条 lint）、oracle-symbols 491 全过。
  - 与派发基线（1574 / 0 / 63）的精确差：通过 +11 = 5 个 `xmp` 单测 + 6 个 CLI 单测；忽略 +3 = 本批三个新 `#[ignore]` 门；本批没有删测试（`git diff d23aae34..HEAD -- '*.rs' | grep -E '^-[^-].*\bfn '` 零行）。

## 1. 偏差（源码/实读与任务书不符处）

1. **结构体字面量是 11 处，不是 10 处**：`xmp.rs` 5 处（含 `76cfd85d` 新增的钉子测试体，评审看的是 4 处）、`tests/mask_gate.rs` 6 处（其中一处是 `xmp::MaskGroup`）。编译器逐个挡住，无静默风险；全部用 `..Default::default()` 补，字节与断言不动。
2. **`76cfd85d` 的钉子测试体被补了 `..MaskGroup::default()`**：新增三个字段后它无法编译，这是 §2.2 的机械后果；断言的 `DEFAULT_MARKER_HEX`、`marker.len() == 240` 一字未改，且该测试与 g12/g13 golden 侧车全程绿。
3. **新增 `#[ignore]` 门是 3 个不是 2 个**：`operators_match_baseline` + 两个引擎门（`mask_engine_difference_export_matches_probe`、`mask_engine_group_invert_export_matches_probe`）。这是设计评审 I10 的要求（两个变体各一个测试函数，避免同进程两次 22 MP 渲染叠加）。因此 `mask_gate` 的忽略数 = 8 + 3 = 11。
4. **区域期望表重推结果**：与任务书表逐格一致。推导（成员按列序折叠，A = 圆，B = 椭圆）：
   - maximum = max(A,B)、screen = A+B−AB、sum = min(1,A+B)：任一成员为 1 即 1 → 「只在 A」「A∩B」混合。
   - minimum = min(A,B)、product = A·B：需两者同时为 1 → 只在「A∩B」混合；**「只在 A 里」= 不混合**（这是我第一版算错的地方，见 §3.1）。
   - difference = A 减去 B、exclusion：A∩B 被消掉 → 只在「只在 A」混合。
   - 输出反转：把并集的「两者之外」变成混合区。
   - 组不透明度 0.6：覆盖区（只在 A 与 A∩B）变成「两者之间」，外部仍不混合。
5. **「两者之间」的点位取了 (288,192) 而不是 (100,100)**：(100,100) 的曝光差从未测过；(288,192) 是既有 `mask_probe_baseline_reads_the_group` 已钉死「空链 vs 不混合 > 100 LSB」的清点，且离两个形状都极远（距圆心 2753 px，圆的硬半径 474 + 羽化 158）。实测该点 `spread = 6206`。
6. **0.6 不透明度的测量增益是 0.646 而不是 0.600**：两个「两者之间」点位一致地 0.6461（(37505−30194)/(41511−30194) 与 (9860−7465)/(11172−7465)）。解释：混合发生在显示域线性值上，16 位 PNG 存的是编码后的值，编码曲线的局部斜率把 0.6 抬到 0.646。因此增益band 取 `0.5..=0.7`：足够紧以抓 0/1 与反相（0.0/1.0），又不会因为曲线吃掉真 0.6。
7. **`#[ignore]` 门跑了两次上限用尽之后，又做了一次纯改名的收尾**：clippy `many_single_char_names` 要求 `assert_region` 里 `x/y/n/e/m/d` 改名（`px/py/full/bare/partial/diff`）并把一条文档注释里的 `>100` 改成 `more than 100`（`doc_lazy_continuation`）。这是纯重命名，表达式与断言逻辑逐字未动（`git diff 28fb02ab..HEAD -- tests/mask_gate.rs` 可核），因此**没有第三次重跑**（§0.9 每门最多两次）。记录在案的绿读数仍是 22:51:43–22:54:15 那一轮。
8. **`ohmyrust audit` 的路径参数不生效**：`node …/ohmyrust.mjs audit apps/lightamer-cli` 输出的是全工作区扫描结果。本批相关的 `xmp.rs` / `mask_gate.rs` / `main.rs` 零命中（命中全在既有文件：`render.rs` / `selftest.rs` / `util.rs` 与既有 gate 的 `#[allow]`），故无需处置。

## 2. 设计

### 2.1 marker 字节

组记录（marker）= 240 字节、masks version 7：

| 偏移 | 内容 | 本批写法 |
|---|---|---|
| 0..4 | `formid` | 组的 form id |
| 4..8 | `parentid` | 0 |
| 8..12 | `state`（i32 LE） | `1 << 18`（`GROUP_MARKER`）\| 算子位 \| 反转 `1 << 16` |
| 12..16 | `opacity` | 恒 1.0（marker 自己的字段渲染不读） |
| 16..44 | 28 字节精修 | 全 0 |
| 44..172 | 128 字节名字 | 全 0 |
| 172..176 | `group_opacity` | 组不透明度（缺省 1.0） |
| 176..240 | 64 字节 preset note | 全 0 |

算子位（`masks.h:60-126`，钉版 `0217b5f1d5`）：screen `1<<9`、minimum `1<<12`、product `1<<15`、sum `1<<19`、difference `1<<20`、exclusion `1<<21`；都不置 = maximum。输出反转 `DT_MASKS_STATE_OP_INVERT = 1<<16`，与成员的 `DT_MASKS_STATE_INVERSE = 1<<2` 是两件事。

收尾次序（`group.c:1187-1196`）：折叠 → （组精修）→ 输出反转 → 组不透明度。

### 2.2 算子类型的取舍

复用 `lightamer_blend::mask::MaskOperator`（模块路径；`crates/**` 冻结，`lib.rs` 不加重导出）。理由：

- 形状模型保持独立是对的——它自持字节布局（点结构、类型位、路径节点），与 blend 的渲染模型无关。
- 但算子**不是**布局，它只是一个状态位映射加一个名字；两份枚举会把「位映射」「序列化名」变成两处事实源，而 CLI 的 `--mask-op` 名字按任务书必须与枚举的序列化名同源。一份枚举，`operator_state_bit` 只负责「枚举 → 位」，CLI 只负责「字符串 → 枚举（serde）」。
- 代价：`xmp.rs` 依赖 `lightamer-blend`。这在测试文件里早已成立（`MaskSpec`），且不影响 `crates/**`。

### 2.3 门夹具

- 圆：center (0.44, 0.5)，硬半径 0.12、羽化 0.04（短边 3950 px → 474 / 158 px）。
- 椭圆：center (0.56, 0.5)，硬半径 0.12 × 0.08（474 × 316 px），旋转 20°，羽化 0.04（equidistant）。
- 两个心互不包含：心距 0.12 个画面宽 = 710.4 px，超过圆的外缘（硬 474 + 羽化 158 = 632 px）；圆心离椭圆也极远。两者仍相交——在夹具那一行上，圆的硬右缘 x=3078.8、椭圆的硬左缘 x=2872.5，交叠带约 206 px（超过栅格步与羽化宽）。**这条是自审 m1 抓出的**：初稿写成「椭圆的心落在圆内」，实为落在圆羽化外 78 px；区域期望不受影响（见 §4.2）。
- 三个点位（输出坐标，5760×3840；未裁剪 5920×3950，加载器裁 (140,96)）：`(2265,1879)` = (A=1,B=0)、`(2820,1879)` = (1,1)、`(288,192)` = (0,0)。重叠点离两条硬边分别 118.8 px / 87.5 px（不足一个羽化宽 158），取值为 1 的原因是**羽化在硬半径之外**（`ratio` 在 l < radius 时被钳到 1），不是余量宽（自审 m2，注释已改）。

## 3. 门清单

### 3.1 第一次跑（红，22:47:53–22:49:50）

`op-minimum` 在「只在 A」报 `clear`（masked 与空链逐字节相同、与不混合差 11317）。核对 `group.c` 后确认是**我的期望表错**：minimum 种子 1 后对第二个成员做 `min(1, 0) = 0`，`product` 同理 `1 · 0 = 0`——「只在 A」对这两个算子是不混合。半成品实现与基线一致（四道硬门 mean 0.002147），不是代码问题。改表（`op-minimum` / `op-product` 的「只在 A」→ Clear），并把第三点换成已验证的 (288,192)。

### 3.2 第二次跑（绿，22:51:43–22:54:15）

每变体都过 `run_masked_variant`：`-d pipe` 有 `blend with form`、`IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`、四条限制门（bit depth / 尺寸 / mean < 1.0 / in_tol > 0.9999 / 三通道均值差 < 1/255）与 ±1 px 最佳对齐。

| 变体 | 折叠通道 | mean_lsb | max | p99 | in_tol | 只在 A | A∩B | 两者之外 |
|---|---|---|---|---|---|---|---|---|
| op-minimum | extent（MINIMUM） | 0.002147 | 1 | 0 | 1.000000000 | 不混合（0 / 11317） | 混合（0 / 3707） | 不混合（0 / 6206） |
| op-screen | 整幅（SCREEN） | 0.002186 | 1 | 0 | 1.000000000 | 混合（0 / 11317） | 混合（0 / 3707） | 不混合（0 / 6206） |
| op-product | extent（PRODUCT） | 0.002146 | 1 | 0 | 1.000000000 | 不混合（0 / 11317） | 混合（0 / 3707） | 不混合（0 / 6206） |
| op-sum | 整幅（SUM） | 0.002187 | 1 | 0 | 1.000000000 | 混合（0 / 11317） | 混合（0 / 3707） | 不混合（0 / 6206） |
| op-difference | extent（DIFFERENCE） | 0.002168 | 1 | 0 | 1.000000000 | 混合（0 / 11317） | 不混合（0 / 3707） | 不混合（0 / 6206） |
| op-exclusion | 整幅（EXCLUSION） | 0.002184 | 1 | 0 | 1.000000000 | 混合（0 / 11317） | 不混合（0 / 3707） | 不混合（0 / 6206） |
| group-invert | extent（FIRST）+ 反转 | 0.002704 | 1 | 0 | 1.000000000 | 不混合（0 / 11317） | 不混合（0 / 3707） | 混合（0 / 6206） |
| group-opacity | extent（FIRST）+ 0.6 | 0.002181 | 1 | 0 | 1.000000000 | 两者之间（30194 → 37505 → 41511） | 两者之间（7465 → 9860 → 11172） | 不混合（0 / 6206） |

单元解释：`不混合（a / b）` = 与空链差 `a`、与不混合参照差 `b`；`混合（a / b）` 反过来。全部证据读的是**基线的** `dt-<name>.png`，不是我方 probe。

**extent 路径结论**：maximum / minimum / product / difference 四个变体走基线的 `_fold_extent`（只画矩形内），screen / sum / exclusion 走整幅 buffer，两组都与我方整幅折叠落在同一四道硬门内（max = 1 LSB，p99 = 0）——「extent 通道与整幅折叠逐位相同」在这批夹具上成立。

**引擎门**：`mask_engine_difference_export_matches_probe`（23:15:31–23:16:18，7.25 s，峰值 RSS 3.19 GiB）与 `mask_engine_group_invert_export_matches_probe`（23:16:22–23:16:42，7.51 s，峰值 RSS 3.46 GiB）都是 22 MP 引擎导出 × 探针逐字节相同；mask JSON 由 `MaskSpec` 自身序列化，门里不出现第二份数字。两道都一次通过。

## 4. 评审

### 4.1 设计评审（前实例，`waves/B141CB-design-review.log`）

首行 `NO-GO`，10 条 issue。逐条处置：

| 编号 | 处置 |
|---|---|
| I1 `#[derive(Default)]` 会让 `group_opacity = 0.0` | 半成品已是手写 `Default`（1.0），核实；`explicit_default_settings_write_the_pinned_marker` 钉死显式缺省 = `DEFAULT_MARKER_HEX` |
| I2 `lightamer_blend::MaskOperator` 路径不存在 | 已改模块路径 `lightamer_blend::mask::MaskOperator` |
| I3「两者之间」固定阈值会假红 | 实现为自校准：先 `spread > 40`，再严格介于两参照 + 不等于任一个 + 增益 0.5..=0.7；实测 spread 11317 / 3707 |
| I4 字面量 10 处 | 实为 11 处（含钉子测试体的第 5 处），全部补齐 |
| I5 三个新公开字段文档注释 | 已在半成品里，逐个核对要点齐全 |
| I6 README 的 develop-probe 行 | 与 HELP、`check_only` 同批改 |
| I7 CLI 单测清单（含显式 maximum 逐字节） | 6 个新测试覆盖：顺序/字段、七个名字、重复 op、无形状、opacity 域、显式 maximum（spec 序列化 + marker 字节）；实现里重复检查走 `values()`（`value()` 只取第一个） |
| I8 别把 invert 变体写成 maximum 的正对照 | §3.2 写明 invert = 「FIRST + 反转」，maximum 的折叠值只在间接点与硬门里覆盖 |
| I9 迭代期过滤器 | `LIGHTAMER_MASK_OP_ONLY=<变体名>`；最后一次不带它跑全八 |
| I10 引擎门两个变体各一个测试 | 已拆两个测试函数 |

### 4.2 自审（`waves/B141CB-review.log`，评审实例自己写）

首行 **`PASS / 0 error + 3 minor`**。三条 minor 全部处置（提交 `498952e3`，只改注释 + 一条空跑防护，不动八变体路径）：

| 编号 | 内容 | 处置 |
|---|---|---|
| m1 | 「椭圆的心落在圆内」不成立（心距 710.4 px > 圆外缘 632 px） | 注释改成「心距 0.12 个画面宽、超过圆羽化外缘；两者在黑边区间相交约 206 px」。区域期望不受影响（§2.3 已复算） |
| m2 | 「每个点离硬边数个羽化宽」不成立（重叠点只有 0.75 / 0.55 个羽化宽） | 注释改成「离最近硬边 ≥87 px；羽化在硬半径之外，故取值为 1」 |
| m3 | `LIGHTAMER_MASK_OP_ONLY` 拼错时八变体全 skip，门零渲染通过 | 名字先对 `operator_cases()` 校验（未知名 panic），并累计实际执行数 `assert!(ran > 0)` |

自审明列的实读核验：check / lib 109 / bins 14 / `mask_gate` 2+11 / fmt 全绿；ohmyrust audit 本批零命中；`crates/**`、`Cargo.toml`、`Cargo.lock` 零改动；`- fn` 零行。它按任务书没跑任何 22 MP 门（那部分是本实例跑的）。

## 5. 技能偏差

- `ohmyrust`：只取了只读 `audit`（经分发器）。它对本批三个文件零命中；命中全在既有文件与既有 gate 的 `#[allow]`，属既有形态，不处置（技能明列「只作参考不作门」）。`init` / `clean --apply` / `gate` 按本仓口径未跑。
- `rust-best-practices`：公开项文档注释（`MaskGroup` 三个新字段）、错误手写不引 `thiserror`（CLI 沿用 `Failure` 枚举）、不跟「一个测试一个断言」（表驱动循环 + 每形态一条断言组）。
- `ponytail`：复用既有 `MaskVariant` / `run_masked_variant` / 参考渲染夹具，没有新抽象；`MaskGroup` 用 `..Default::default()` 补字段而不是给每个既有字面量手抄三个值；CLI 侧新增一个 `MaskGroupOpts` 值类型承载四读点，没有引入新依赖。
- 唯一可记的「技能 vs 本仓」：ohmyrust 的 `PROD_UNWRAP` / `ALLOW_WITHOUT_REASON` / `SILENT_ERROR_DROP` 在既有代码里大面积命中，本仓口径是 `#[expect(...)] // 理由` 且工具不认——按本仓，不改。

## 6. 遗留

1. 组设置的会话态：`--mask-op` 等只作用于单次 `develop-probe` 调用，没有跨调用记忆（任务书未要求）。
2. `--mask-opacity` 给两次目前不报错（`Args::value` 取第一个）——任务书只要求 `--mask-op` 两次报错，未扩。
3. 61 MP 与既有八道 22 MP 门未重跑（塔台收割时跑）。
4. `waves/` 下只新增本报告、`B141CB-design-review.log`、`B141CB-review.log` 三件；`B141CB-REPORT` 与两份日志在收尾提交里（不带 issue 关联，`.work/gsd/**` 属内部账本）。
5. `28fb02ab` 的提交正文沿用了 m1 那句错误描述（「Its centre sits inside the circle」），历史不改写；以本报告与 `498952e3` 的注释为准。
6. 自审 minor 的修正提交落在记录在案的重门绿读数之后：改的是注释与未启用路径的空跑防护，八变体路径（不带 `LIGHTAMER_MASK_OP_ONLY`）逐字未动；按 §0.9「每道门最多跑两次」未做第三次重跑，重门代码用 fmt / clippy / rustdoc / 非忽略套件覆盖。
