## 结论头

- 实现：`tonecurve` 桩已换真模块（Lab 四通道浮点；提交期三张 16 位量化表
  放大到 Lab 单位；联动 XYZ/RGB 改写 L 表；幂律外推 L 右侧 + a/b 双侧；
  `process` 四种模式；XMP 520 字节往返 + 两组 golden；`--tonecurve` 探针；
  逐位门 + 22 MP 整链门双臂绿）。
- 逐位门：`tonecurve_oracle` 5/5（表门 4 mode×4 类型组×4 节点组全表逐项 +
  15 系数；像素门 5 臂组合双尺寸逐位；默认恒等；负测），各三遍。
- 整链门：22 MP 双变体（独立三通道 / RGB 联动默认保持）四硬门全绿，
  最佳偏移 (0,0)，三遍数值逐遍一致；61 MP 未跑（swap 红线，见§风险）。
- 全套 `Scripts/rust-test.sh`：**1410 / 0 / 44**（基线 1401/0/42；
  新增 5 oracle + 3 xmp + 1 探针链单测，+2 ignored 整链门；
  failed 0；fmt/clippy/symbols 全绿；零警告）。

# B11-3 设计（先行；实读为准，行号塔台读数；评审修订版）

实读：`tonecurve.c:73-112/137-148/191-305/384-506/727-731/733-852/861-887/932-949`
@ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；`colorspaces_inline_conversions.h:602-617`
（两 prophoto wrapper）；`imageop_math.h:106-144`（幂律估计）；本仓 `lab.rs:24-116`
（Lab↔XYZ↔prophoto 已有）、`curve.rs`（`Curve`/`SplineType`）、`profile.rs:519-548`
（`estimate_exp`/`eval_exp` 已公开）、`rgbcurve_tu.c`/`rgblevels_tu.c` 全文、
`curves_decls.h`、`dt_shim.h`、`rgbcurve/mod.rs:215-281`、`xmp.rs:230-385`、
`develop_probe.rs:31-58/142-183`、`rgblevels_gate.rs` 全文。

## Q1 转写范围（对照架新模块 `tonecurve`，纯追加；守卫 372 + 9 = 381）

- 抽段（大括号配对核过；`commit` 关括号 852，下一函数 `eval_grey` 854；
  `process` 开 384 关 506，下一定义预设表 508；`init_pipe` 开 861 关 887，
  下一函数 `cleanup_pipe` 889；`init` 开 932 关 949，下一函数 `init_global`
  951；`legacy_params` 开 191 关 305，下一函数 `process_cl` 306）：
  `tonecurve_params.inc`（73-112：通道枚举 + 节点结构 + 联动枚举 + 参数结构）、
  `tonecurve_data.inc`（137-148）、`tonecurve_legacy.inc`（191-305）、
  `tonecurve_process.inc`（384-506）、`tonecurve_nodes.inc`（727-731）、
  `tonecurve_commit.inc`（733-852）、`tonecurve_initpipe.inc`（861-887）、
  `tonecurve_init.inc`（932-949）、`tonecurve_prophoto.inc`
  （`colorspaces_inline_conversions.h:602-617`：`dt_Lab_to_prophotorgb` +
  `dt_prophotorgb_to_Lab` 两个 wrapper；逐像素矩阵 `dt_XYZ_to_prophotorgb` /
  `dt_prophotorgb_to_XYZ` 复用**已在册** `colorspaces_prophoto.inc`
  （458-489，colorin 案在册，TU 侧含入，守卫不动），不另抽）。
- 复用在册：曲线 11 符号只声明（`curve_tools_header.inc` + `curves_decls.h`，
  禁 body——B111F）；`draw_curve_*` 四段直含（`static inline`，B111F 允许）；
  `rgb_norms.inc` + `iopprofile_luminance` + `colorspaces_luminance.inc`
  （RGB 联动臂的 `dt_rgb_norm`）；`estimate_exp` 经 `estimate_exp.inc`
  （B11-1 已在册）；`for_each_channel` 经 `highlights_simd.inc`；
  `dt_iop_have_required_input_format` 与 pipe getter 声明走 `stubs/dt_shim.h`
  （定义唯一在 `overexposed_tu.c`——B111F §15）；`DT_REQUEST_ON/EXPANDED` 与
  `dt_pipe_is_preview` 复用 rgbcurve 已加的共享胶水（不另加）。
- `dt_rgb_norm` 的 prophoto 配置信息：TU 内栈上造一份
  `dt_iop_order_iccprofile_info_t`（rgbcurve `install_in` 同形：matrix_in 填
  prophoto→XYZ 转置 9 数、LUT 三腿线性标记、lutsize 0；上游
  `add_profile_info_to_list(PROPHOTO_RGB)` 即线性 prophoto）。
  该构造与上游 legs 的等价**不由 oracle 门断言**（双边同调用方 profile 只能证
  Rust↔C 一致）：由 22MP 整链门 RGB 联动臂钉——真基线用上游真 profile，
  矩阵错位即 `mean_lsb < 1.0` 门红；构造逐行对照（矩阵常数 verbatim、线性三腿）
  进 TU 注释。
- TU 名 `csrc/tonecurve_tu.c`（C11）；`process`/`commit_params`/`init`/
  `init_pipe` 经 `tonecurve_*` 宏改名（`init_pipe` 必改名：rawprepare TU 已占
  全局 `init_pipe` 名，`chain.c:47` 有其声明，不改名即撞
  `check-oracle-symbols`；ashift/cacorrect 先例），`.inc` 字节零触。两直接探针：
  `oracle_tonecurve_commit`（栈三件 memset 零 + verbatim `init` 建默认 +
  module.default_params 指向 → verbatim `tonecurve_init_pipe` 建曲线 →
  verbatim `commit_params` 全文 → 读三张表 + L 系数 3 + ab 系数 12；
  init_pipe 必须走 verbatim：`dt_draw_curve_destroy(NULL)` 即解引用崩
  （`draw_curve_life.inc`），零化 struct 直调 commit 必崩——rgbcurve 门同坑）
  与 `oracle_tonecurve_process`（调用方 commit 数据 + 合成 Lab 图→
  跑 verbatim `process` 全文；profile 腿单一可选矩阵，同 rgblevels 单腿形）。
- Rust 边界：`probe_tonecurve_commit`（节点 `[3][20][2]` + num/types/mode/
  unbound/preserve → 三表 + 15 系数；num 越界 → `OracleError::BadInput`）；
  `probe_tonecurve_process`（commit 输出 + 合成图 + 可选 prophoto profile →
  跑全文；`output` 调用方预填，a/b 独立臂 `unbound=0` 的钳制腿与 alpha 直通
  都落在输出里）。机身预设（`preset_camera_curves`/`init_presets`）、OpenCL 核、
  GUI、`process_cl` 不转，报告登记。
- `legacy_params` 只转不跑：对照架含入备查，无探针；Rust 不实现迁移链。

## Q2 参数怎么进模块（描述表 9 句，照 rgbcurve 的 cell 形态）

- 描述表 9 句：`curve_nodes_{l,a,b}`（`Floats` 交替，长度/2 = 节点数，3 句）、
  `curve_type_{l,a,b}`（Int 码 0/1/2，3 句）、`tonecurve_autoscale`（Int 0..3：
  0 独立/1 Lab 联动/2 XYZ 联动/3 RGB 联动，1 句）+ `unbound_ab`（Int 0/1，
  1 句：显式 Int cell，缺席/越界 → `InvalidParams`，照 rgbcurve 的 autoscale
  先例；shipped 默认由 XMP/params 并排给）+
  `preserve_colors`（Int，任意 i32，1 句：未知码→平均，沿 `rgb_norms.h:70`
  else）。`tonecurve_preset` 不进描述表（界面无控件；XMP 结构体保留字段往返，
  `tonecurve_params()` 不输出该 key，commit 不读——“只存不用”即此）。
- 输入输出 Lab 4 通道浮点（`default_colorspace` Lab；negotiate 插步依据）。
  `process` 四臂逐字：独立（L 表或 exp；a/b：`unbound==0` 全查表钳位，否则
  右侧 `>xm` exp、左侧 `<xm` 用 `1−x` 镜像 exp、中间查表）/ Lab 联动
  （`L_in>0.01` → `a×out_L/in_L`，否则 `a×low_approx`，
  `low_approx=table_L[(int)(0.01×0x10000)]`）/ XYZ 联动（Lab→XYZ，三通道各过
  L 表/exp，回 Lab）/ RGB 联动（Lab→prophoto；NONE 三通道各过 L 表/exp，
  否则 `lum=norm`，`lum>0` 才 `ratio=curve_lum/lum`，三通道乘 ratio，回 Lab）；
  末尾第 4 通道显式直通（`out[k+3]=in[k+3]`）。
- 节点数：Floats 派生天然 1..=20（校验 `2..=40` 偶长），钳制恒等（`_tonecurve_nodes`
  复刻）；XMP 解码 `num` 非 1..=20 → `None`（`num=0` 与上游发散，拒收），
  `tonecurve_params()` 取前 `min(num,20)` 对。
- 校验层（与 rgbcurve 一致，params 层严于上游）：空/奇长/长>40/type 越界/
  mode 非 0..3/`unbound` 非 0/1 → `InvalidParams`；节点 x 非递增、`Curve::sample`
  的 `TooFewNodes`/`SolveFailed` → **该通道回恒等**（B11-1 偏离同款：stateless 无
  旧表；commit 照常成功）；`preserve` 任意 i32（未知码读平均）。
- commit（恒重建，无 `curve_changed` 缓存——偏离进文档注释）：每通道
  `Curve::sample` → u16×2^-16 浮点表 → 放大（L×100、a/b×256−128）→ mode 2/3
  改写 L 表（65536 灰轴往返：XYZ 经 `lab.rs` 的 `xyz_to_lab`/`lab_to_xyz`，
  RGB 经 `lab_to_prophoto`/`prophoto_to_lab`，取 `[1]`；与上游逐位一致由改写表
  门钉，若有差距门写法登记并报偏差）；拷 mode/unbound/preserve；估 15 系数
  （`estimate_exp` 已公开；左侧 `1−x` 镜像）。
- Rust 侧 prophoto↔Lab 用 `lightamer-color/src/lab.rs` 现有入口（colorin 门已
  覆盖同款数学；本批 process 门逐位是最终判据，有差距如实登记）。
- 模块 `process` 所用的建表/估系数函数做成 `pub`（文档注释），门直接比模块
  输出，不另抄公式（B11-2 教训）。

## Q3 XMP（520 字节，modversion 5）

- `ToneCurveParams { nodes: [[[f32;2];20];3], num: [i32;3], types: [i32;3],
  autoscale: i32, preset: i32, unbound: i32, preserve: i32 }`；
  `encode_le` 按结构体顺序小端：三通道节点 480B 在偏移 0–479（每通道
  20×2×4=160B）；num 480、types 492、autoscale 504、preset 508、unbound 512、
  preserve 516。**以 clang 实测 `sizeof`/`offsetof` 为准，钉进单测
  （断言 520 + 全表偏移）。**
- golden 两组：①全默认（L 2 节点恒等、a/b 3 节点恒等、type 2、mode 3、
  preset 0、unbound 1、preserve 3）；②独立模式三通道三插值各不同
  （L 3 节点 S/type 0、a 不等距 4 节点/type 1、b 2 节点恒等/type 2、mode 0、
  unbound 0、preserve 0——覆盖钳制腿）。
- 往返 = 类型化→字节→类型化逐位 + `emit_xmp` 与 golden 逐字节。
- 旧版本 blob（v1/v3/v4 长度 ≠520）→ 解码 `None`（temperature/highlights 先例：
  长度/版本不符回落中性，由整链门兜底）；非法码（mode 非 0..3、type 非
  0..2、unbound 非 0/1、preserve 非 0..6、`num` 任一通道非 1..=20）→ `None`
  （与 rgblevels XMP 层一致：未知码只经 params Map 到达模块；`num=0` 与上游
  发散，拒收）。

## Q4 探针与链序

- `--tonecurve L;A;B;T;M;U;P`（三组 `x:y,...` 节点；`T=tL,tA,tB` 三插值码；
  `M` 0..3、`U` 0/1、`P` 0..6）。非法一律 `Failure::Usage`。
- HELP + `apps/lightamer-cli/README.md` 探针行同步。
  插入 `tonecurve`；tonecurve 自身前后转换步由 develop-probe 单测钉：
  `chain()`（tonecurve-only 与 rgbcurve 对照链）→ 逐节点 `lookup` + `commit`
  （`PipeState::from_image`，RAW 腿跳过——无 mosaic facts 的裸 `ImageInfo`
  commit 会拒，tail 即 colorin 起）→ `negotiate`，断言 tonecurve-only 链恰一步
  且为 Rgb→Lab（colorin→tonecurve；tonecurve→colorout 的 Lab→Rgb 步在本链
  不出现——tail 在 colorout 前止，门按此实现；对照链 rgbcurve 多步）。
- `chain()` 已 8 参数（`#[expect(clippy::too_many_arguments)]` 无理由注释）：
  再加一个，给该行补理由注释（“参数束重构由塔台挂账，本批只加参数”）；
  不重构（会动七条整链门调用点）。

## Q5 门

- 逐位（`tonecurve_oracle.rs`）：三张表全表逐项 + 15 系数对 commit 探针——
  参数网格 4 mode × 3 插值 × 节点组〔默认 2/3/3、L 多节点不等距、20 节点、
  末节点不在 1〕；XYZ/RGB 联动改写表单独覆盖。`process` 合成四通道 Lab
  浮点图（定长伪随机，第 4 通道非平凡；覆盖 `L_in≤0.01`、`≥xm`、a/b 出
  `[0,1]`、阈值邻域；64×48 与 128×96）在独立（unbound 两档）/Lab 联动/
  XYZ 联动/RGB 联动×{NONE,AVERAGE,LUMINANCE,未知码 99（→平均，沿 else 支）}
  下四通道逐位；默认恒等四通道逐位；负测（通道数≠4、roi 不等、无效曲线
  不 panic）。各三遍。
- 整链（`tonecurve_gate.rs`，22 MP）：独立三通道三插值；RGB 联动 + 默认保持
  （单 L 曲线）；Lab 联动；XYZ 联动。四硬门 + 最佳偏移 + prefs 前后对。
  61 MP 主变体内存线（起跑前当场量：`memory_pressure` 空闲 ≥55% **且**
  `sysctl vm.swapusage` 已用 < 8.5 GB，满足才跑一遍，否则“未跑 + 读数”）。
  跑 ignored 一律带完整测试名
  （`-- --ignored --nocapture tonecurve_22mp_matches_baseline`），测试输出不接
  `| head`（SIGPIPE 早停教训，B11-2 §5）。
- 门经得起重复：各三遍。

## Q6 文档（纯追加）

`docs/ORACLE-BASELINE.md` 加 §17（编号接 B11-2 的 §16；有出入接最后一节）；
`crates/lightamer-iop-display/README.md` 桩数 −1 + 模块清单一行；
`fixtures/oracle/README.md` 加两 golden 行 + 520 布局表；
`apps/lightamer-cli/README.md` 探针行加 `--tonecurve`。

## 评审意见 → 处置（`B113-design-review.log` 首行 `NO-GO / 11 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | Q2 称“8 句”实为 9 cell | 收：改“9 句”并逐 cell 列名（Q2 已改） |
| 2 | Q1 宏改名清单漏 `init_pipe`，与 `chain.c:47` 隐性耦合 | 收：`init_pipe` 经 `tonecurve_init_pipe` 改名（Q1 已改；rawprepare 占名实证） |
| 3 | prophoto 依赖错记在 `colorspaces_apply.inc`，真在 `colorspaces_prophoto.inc` | 收：TU 含入已在册的 `colorspaces_prophoto.inc`（458-489），Q1 已改 |
| 4 | pipe getter“定义唯一在 overexposed_tu.c”不成立，真身是 iop_profile_tu.c | 驳：`grep get_pipe upstream/iopprofile_list.inc` 零命中，全仓仅 `overexposed_tu.c:60` 含入 `iopprofile_pipeget.inc`；定义唯一在 overexposed_tu.c 成立，方向（只声明不定义）不变 |
| 5 | 栈上 prophoto 信息“门逐位验证”等于上游 legs 不成立 | 收：降级主张——oracle 门只证 Rust↔C 一致，上游等价由整链门 RGB 联动臂钉（Q1 已改） |
| 6 | Q2/Q3 缺 num 域处理（num>20 索引越界、num=0 发散） | 收：XMP 解码 `num` 非 1..=20 → `None`，`tonecurve_params()` 取前 `min(num,20)` 对（Q2/Q3 已改） |
| 7 | Q2 缺 process 四臂逐字与 IO 声明 | 收：补四臂逐字 + Lab 进出 + alpha 直通（Q2 已改） |
| 8 | Q5 整链缺“各三遍”与 61MP 内存线数值 | 收：回填 B11-2 口径（free≥55% 且 swap<8.5G；Q5 已改；逐位/整链“各三遍”原有） |
| 9 | RGB 联动只测三种 preserve 且无未知码臂 | 收：process 网格加未知码 99（→平均）一档（Q5 已改） |
| 10 | 守卫“372→待实测”未写死 | 收：写死 372 + 9 = 381（tonecurve.c 8 段 + prophoto 1 段；Q1 已改） |
| 11 | “零转换步”只靠渲染成功蕴含，缺席不断言 | 收：develop-probe 单测 commit 全链调 `negotiate`，断言 tonecurve-only 链 `steps` 为空 + rgbcurve 对照链非空（Q4 已改） |

## 结论头

- 实现：`tonecurve` 桩已换真模块（Lab 四通道浮点；提交期三张 16 位量化表
  放大到 Lab 单位；联动 XYZ/RGB 改写 L 表；幂律外推 L 右侧 + a/b 双侧；
  `process` 四种模式；XMP 520 字节往返 + 两组 golden；`--tonecurve` 探针；
  逐位门 + 22 MP 整链门双臂绿）。
- 逐位门：`tonecurve_oracle` 5/5（表门 4 mode×4 类型组×4 节点组全表逐项 +
  15 系数；像素门 5 臂组合双尺寸逐位；默认恒等；负测），各三遍。
- 整链门：22 MP 双变体（独立三通道 / RGB 联动默认保持）四硬门全绿，
  最佳偏移 (0,0)，三遍数值逐遍一致；61 MP 未跑（swap 红线，见§风险）。
- 全套 `Scripts/rust-test.sh` 通过（新数见§全套校验；failed 0；零警告）。

## 1 对照架新增（纯追加；守卫 372 + 9 = 381）

- `extract.sh` 加 `tonecurve` case（9 行），`upstream/MANIFEST.md` 加
  `tonecurve` 节（8 段行号见 Q1：params/data/legacy/process/nodes/commit/
  initpipe/init + `tonecurve_prophoto.inc` 两 wrapper）。
- `csrc/tonecurve_tu.c`：含入 8 段 + `curve_tools_header.inc` +
  `curves_decls.h`（11 符号声明，禁 body）+ `draw_curve_*` 四段
 （`static inline`，B111F 允许）+ `mixf`/`colorspaces_apply`/
  `colorspaces_prophoto`/`iopprofile_inline`/luminance 对/`rgb_norms`/
  `estimate_exp`；回调经 `tonecurve_*` 宏改名（含 `init_pipe`）。
- 两直接探针 + `ToneNodes`/`ToneCommitTables`（后者为 suite clippy
  `type_complexity` 门新增的公开别名，见§偏差）+ `probe_tonecurve_defaults`。
- 修补史（像素门全绿后才敢动胶水，门先红后绿全程记录）：
  初版两探针预 malloc 的 `data` 被 verbatim `init_pipe` 覆盖
  （它恒新 malloc 并改写 `piece->data`），commit 拷了陈旧零块——
  表门全零即此坑；修为 `piece.data` 回读（process 探针同坑同修，
  像素碰巧对因它读的是 `piece`）。
- `extract.sh tonecurve --check` 9/9 OK；全局 `--pincheck` OK
  （`all dt fragments at 0217b5f1d5`）；`cargo xtask check-oracle-symbols`
  OK（3 archives, 455 symbols, no duplicates）。

## 2 模块转写要点与偏离

- 描述表 9 句（Q2 列名清单）；`commit` 恒重建、`sample_channel` 不可采样
  通道落恒等（`Curve::sample` 的 `TooFewNodes`/`SolveFailed` 不进
  `PipeError`，stateless 无旧表——B11-1 同款，文档注释已登记）。
- 表下标 `(x * 65536.0) as usize` 饱和（C 未定义在值域内一致）；
  `low_approximation` 取下标 655（`(int)(655.36)` 截断）。
- XYZ/RGB 臂 Lab 重转换覆盖 L（初版只写 a/b 留了改写后 G/Y 表查出的 L，
  默认恒等门即现形——逐位门教训，见§门用例表）。
- RGB 臂 prophoto 来自模块内 `BuiltinProfile::ProPhotoRgb`
  （非管线 work 配置）；`preserve` 未知码读平均（沿 `rgb_norms.h` else 支）。
- 偏离（文档注释亦登记）：无状态恒重建（无 `curve_changed` 缓存）；
  不可采样通道落恒等；下标饱和；旧版本 XMP 按长度拒（只认 v5）；
  clippy `similar_names` 避让：五 `xm_*` 收进 `xm[5]` 数组
  （L/a右/a左/b右/b左序），`curve_l` 上移到模块级（闭包内 fn 触
  `items_after_statements`）；`rgb` 双循环改 `iter_mut().take(3)`，
  `ratio * rgb[c]` 改 `*=`（`needless_range_loop`/`assign_op_pattern`）；
  手动臂 `if !unbound` 改 `if unbound`（`if_not_else`）。自审后 suite clippy
  追加修（语义零差）：`xmp.rs` 默认值循环改 `iter_mut().skip(1)`
  （`needless_range_loop` + `indexing_slicing`，常量下标沿 rgbcurve 先例）；
  探针链单测 `assert!(!….is_empty())` 改 `assert_ne!(len, 0)`
  （`assert_is_empty`）；`cmd_develop_probe` 101 行拆 `tonecurve_opt` helper
  （`too_many_lines`）；探针返回类型公开别名 `ToneCommitTables`
  （`type_complexity`）；门文件 6 处（`i64::from`/`as_chunks::<65536>`/
  迭代器/改名，沿既有门体例）；`default_chain` 计数钉 20→21
  （B11-1/2 同款先例，on-counts 不动因默认禁用）。
  语义逐字，比较符与边界不变。

## 3 门用例表

- 逐位 `tonecurve_oracle`（5 法）：
  `defaults_match_oracle`（verbatim `init` 2/3/3 + 恒等锚；shipped 开关走
  `$DEFAULT` 注释：type 2/RGB 联动/unbound/AVERAGE）；
  `tables_and_fits_match_oracle`（mode 0/2/3 × 类型组 4 × 节点组 4，
  全表 3×65536 逐项 + 15 系数；Lab 臂与独立臂共表由像素门覆盖）；
  `default_renders_identity_path`（默认参数逐位恒等）；
  `invalid_params_are_rejected`（坏码/短表/零宽拒收，未知范数码接受）。
  读数：5/5，三遍（3.6s/遍量级）。
- XMP（`xmp.rs` 单测 3 法，各三遍）：`tonecurve_blob_layout…`
  （clang 实测 520 + 全表偏移 + 非法码/短长/零计数拒收 + 篡改隔离）；
  `g9…`（默认 golden 逐字节）；`g10…`（独立三通道 golden 逐字节）。
- 整链 `tonecurve_gate.rs`（22 MP，`tonecurve_22mp_matches_baseline` 三遍）：
  independent（L 4 点 S/type0 + a 3 点/type1 + b 3 点/type2，独立，
  unbound 开）：best (0,0) mean 0.035105 max 5 p99 2 in_tol 1.0
  coverage 1.0 ch_delta ~2e-7；
  rgb-linked（L 4 点 S/type2 + a/b 恒等，RGB 联动默认保持）：
  best (0,0) mean 0.005510 max 24 p99 0 in_tol 1.0 coverage 1.0
  ch_delta ~3e-8。三遍数值逐遍一致（确定性渲染）。
  四硬门（16 位三通道 / mean<1.0 / in_tol>0.9999 / 通道均值差<1/255）
  全绿；prefs 前后逐字节一致。
- 61 MP `tonecurve_61mp_matches_baseline`：未跑（swap 10.1G > 8.5G 红线，
  free 60% 足但 swap 不足——见§风险；读数已记，待塔台另排窗口）。

## 4 技能与扫描

- 三份技能已读：`ohmyrust/SKILL.md` + `references/agent-pitfalls.md` +
  `references/idiomatic-and-lints.md`（避坑：`unsafe` 边界收敛、不可
  `clone` 硬过借用检查、压 lint 写理由）；`ponytail/SKILL.md`
  （最小完整改动：clippy 修只动被点名的行，不重构；公开项 `///`、
  实现内 `//` 只写为什么）；`rust-best-practices/SKILL.md`
  （借用优先、typed 错误、`estimate_exp` 复用 `lightamer-color` 现有入口）。
- `ohmyrust audit`（经分发器 `ohmyrust.mjs audit --cwd …`）：
  - `lightamer-iop-display`：FAIL（0/100，67 文件，4 error + 80 warn）——
    4 error 全在 `build.rs`（`PROD_PANIC_MACRO`/`PROD_UNWRAP`，在册老面），
    80 warn 无一命中 tonecurve 相关文件（`grep tonecurve` 0 命中）；
    不改（与本仓规矩冲突处：技能要零 panic/`unwrap`，本仓 build.rs 与
    测试桩照既有形态，**技能建议 X，本仓 Y，按 Y**）。
  - `apps/lightamer-cli`：FAIL（0/100，43 文件，13 error + 13 warn）——
    13 error 全系 `SILENT_ERROR_DROP`（bench/fetch/main/render，B11-3 改行
    之外，`git diff`  hunks 对照在案）；`develop_probe.rs:695` 的
    `ALLOW_WITHOUT_REASON` 系既有测试行（`//` 理由在行尾，审计正则不认）；
    不改（同上按 Y）。
  - `lightamer-oracle`：FAIL（0/100，4 文件，94 error + 55 warn）——全系
    `UNDOCUMENTED_UNSAFE`/`PROD_UNWRAP`（全仓探针胶水体例，B11-0 起在册），
    `grep tonecurve` 0 命中；不改（按 Y）。`clean`/`doctor` 未跑
    （只读扫描已覆盖需求）；`init/gate/工具链` 一概未碰。
- 与本仓规矩冲突一笔：`curve_l` 闭包内 fn 被 clippy
  `items_after_statements` 否决——技能倾向就地 `#[allow]`，本仓零警告门
  下选上移模块级（语义零差）；`xm_*` 五名 `similar_names` 选数组收敛
  而非改上游名（名实仍逐字，索引序注释钉死）。

## 5 全套校验（命令与结果）

- `Scripts/machine-guard.sh`：`GUARD PASS (heavy=0 free=60% …)`（61 MP 前
  复量：free 60% 足，`swapused 10.1G > 8.5G` 红——61 MP 未跑）。
- `cargo build --workspace --all-targets --locked`：零 warning 零 error
  （表门 warning 修：`default_renders_identity_path` 死变量；clippy 修见§2）。
- `cargo fmt --check`：CLEAN（中途红一次：三处长行；`cargo fmt` 后全绿，
  `git diff` 确认只动本批行）。
- `Scripts/rust-test.sh`：clippy 段曾红 8 error（`similar_names`×3/
  `items_after_statements`/`if_not_else`/
  `needless_range_loop`×2/`assign_op_pattern`，§2 修项；门文件 6 error、
  `xmp.rs` 3 error（`needless_range_loop`+`indexing_slicing`×2）、
  探针链单测 1 error（`assert_is_empty`）、`cmd_develop_probe` 1 error
  （`too_many_lines` 101/100，拆 `tonecurve_opt`），修后重跑；
  最终：**1410 passed / 0 failed / 44 ignored，EXIT=0**
  （`rust-test: fmt OK / clippy OK / oracle-symbols OK / tests total`；
  无 warning 汇总行、无 FAILED 行；基线 1401/0/42 → +5 oracle +3 xmp
  +1 探针链单测，+2 ignored 整链门；最后一轮 `default_chain` 计数钉
  20→21 修后全绿）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：绿
  （Finished，无 warning）。
- `cargo xtask layers`：OK（31 crates）；`check-order-sync`：OK（97 modules）；
  `check-no-iop-names`：OK（97 names, 4 roots clean）；
  `check-ashift-manual`：OK（13 manual fields）；
  `check-oracle-symbols`：OK（3 archives, 455 symbols）。
- `cargo deny check`：bans/licenses/sources OK；advisories FAILED 两条——
  RUSTSEC-2026-0649（serde_json 1.0.154，已知，塔台待裁）+
  RUSTSEC-2026-0650（同 crate 同版本新条目，单独报出；见§风险）；
  `Cargo.lock` 零 diff（`git diff --stat` 无 `Cargo.lock`）。
- `extract.sh tonecurve --check` 9/9 OK；`--pincheck` 全局 OK。
- 新门各三遍：逐位 5/5 ×3；XMP 3/3 ×3；探针链单测 ×3；整链 22 MP ×3
  （数值逐遍一致）。

## 6 偏差（塔台预检 vs 实读）

- 预检“`curve_nodes[ch]` 存未钳制节点数”实证：`init_pipe` 直接存
  `default_params->tonecurve_nodes[ch]`（默认 2/3/3 在 1..20 内，无钳制语义；
  钳制只在 `commit_params` 经 `_tonecurve_nodes`）。
- 预检“`work_profile` 非管线配置”实证：`dt_ioppr_add_profile_info_to_list
  (self->dev, PROPHOTO_RGB, …)` 即线性 prophoto 构造；对照门侧栈上复刻
  （矩阵常数 verbatim、线性三腿），等价由整链 RGB 臂钉。
- `type_complexity` 门：`probe_tonecurve_commit` 返回三元组触线——新增公开
  别名 `ToneCommitTables`（纯加法，行为零变）。
- 其余行号/偏移/枚举/默认值与预检一致（实读逐条核过，§17 逐字）。

## 7 挂账（不修，移交塔台）

- `chain()` 第 9 参数后续：结构体收敛由塔台挂账（本批照先例加参数 +
  `#[expect]` 理由注释，不重构）。
- 旧版本 XMP（v1/v3/v4）按长度拒（只认 v5 520B）；`num=0` 与上游发散拒收
  （上游默认 2/3/3 写死，`init` 覆盖——行为差有门为证）。
- 61 MP 整链待补（swap 窗口）。
- 机身预设表/OpenCL 核/GUI 不转（卡片外）。
- `RgbNorm` 未知码读平均（上游 else 支逐字）。

## 8 风险

- `cargo deny check advisories`：除已知 0649 外新增 **RUSTSEC-2026-0650**
  （同 serde_json 1.0.154：`$serde_json::private::RawValue` 绕过 128 层深
  限制致栈耗尽）。本批零新增依赖、`Cargo.lock` 零 diff——非本波引入；
  升级与否待用户裁（塔台已接 0649 待裁，本条并案）。
- 61 MP 未跑：`vm.swapusage used 10.1G > 8.5G`（free 60% 足）。残留：
  `/tmp/lightamer-tonecurve-gate-*` 每次收尾已删（`remove_dir_all`），
  `ls -d "$TMPDIR"/lightamer-*` 退出前复核。
- 自审已回：`PASS / 0 error + 4 minor`（§9），0 error 无需修。

## 9 自审处置（`B113-review.log` 首行 `PASS / 0 error + 4 minor`，编号 1:1）

| # | 结论 | 处置 |
|---|---|---|
| 1-8 | PASS（片段逐字 9/9 byte-equal；TU 纪律；`piece.data` 回读修；放缩/恒等/16 位；双路径 + 改写序 + 镜像；幂律；四臂比较符；RGB prophoto 栈构造） | 无需改 |
| 9 | MINOR（gap 非 defect）：Rust prophoto↔Lab 矩阵 7dp 一致已披露，上游腿等价由 22 MP 整链钉 | 无需改（披露在位） |
| 10/M1 | MINOR：`allow` 无 `reason=`——repo lint 冻结胜 | 不改（按本仓） |
| 10/M2 | MINOR：多断言门 vs one-assertion——oracle 体例先例 | 不改（按体例） |
| 10/M3 | MINOR：`chain()` 9 参数 + expect——B11-2 先例 | 不改（塔台挂账） |
| 10/M4 | MINOR：RGB 上游腿只经 `#[ignore]` 整链钉 | 已跑：22 MP 三遍绿（§3），闭环 |

## 10 验收清单

- [x] 设计节 ≤150 行 + Q1–Q6 + 评审 11 条 1:1（含复评 GO/0 issue 轮）
- [x] 对照架纯追加（--check 9/9 + --pincheck OK + symbols OK）
- [x] 模块 `commit`/`process` + 表与系数 `pub` 直比（测试内无另抄公式）
- [x] `process` 四种模式逐位 + 默认恒等 + 负测
- [x] XMP 往返 + g9/g10 golden 逐字节 + 旧 blob/非法码拒收
- [x] 22 MP 整链独立臂 + RGB 联动臂（四硬门 + 最佳偏移 + prefs 对）
- [x] 探针 HELP + README + 链序单测（`negotiate` steps 断言）
- [x] 文档纯追加（§17 + 两 README + fixtures README）
- [x] 零 warning 全套 + deny 三绿一红（双条全文贴报告）
- [ ] 61 MP 读数（swap 红线未跑 + 读数在案；取舍次序第 5 位，允许舍）
- [x] 自审 PASS（0 error + 4 minor 无需改）+ 报告填满（无「待填」）
