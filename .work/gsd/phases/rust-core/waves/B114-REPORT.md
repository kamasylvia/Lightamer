# B11-4 报告：收口（直接表门 + 同链门 + 引擎路 + 重门三遍 + 性能读数 + 全波账）

> 结论头：设计评审 `GO / 9 issue`（全 MINOR 全收）；自审 `PASS / 0 error + 2 minor`（报告文字两条，已改）；全套 **1412 / 0 / 47**；22 MP 四整链门各三遍绿（12 变体；新 Lab/XYZ 两臂 + 同链两变体 best 全 (0,0)）；引擎导出 ×3 逐字节等；逐位门 ×3 全绿；61 MP 四门皆「未跑」（swap 10.18G > 8.5G 线）；性能 22 MP 四配置 ×5（节点中位 19.6/19.5/96.7/137.4ms）；取舍零舍项；报告无「待填」。

 lane 起点：2026-12-08 00:16:59（`B114-omp.log` 首行），HEAD `a75becd3`。
基线（塔台派发前核过）：`Scripts/rust-test.sh` = 1410 / 0 / 44（171 个测试目标）；
模块 26 个；对照架 381 段。
基线复核（本 lane，源码为准）：`upstream/MANIFEST.md` 的 `## ` 小节 28 个，
其中 Shared 小节 **2** 个（`Shared pipe infrastructure…`、`Shared: the CPU RGB…`），
28 − 2 = **26** 模块 ✓。任务书 Q6 写的「现有 3 个 Shared 小节」与源码不符，
以源码为准（26 个模块总数不变）。

## 1 设计（先行；Q0–Q6）

实读：`waves/B110/B111/B111F/B112/B113-REPORT.md`；
`apps/lightamer-cli/tests/{rgbcurve,rgblevels,tonecurve,ashift}_gate.rs` 全文；
`apps/lightamer-cli/src/{develop_probe.rs,main.rs:49-80/641-870,xmp.rs:230-500/654-700}`；
`crates/lightamer-iop-display/src/modules/{rgbcurve,rgblevels,tonecurve}/mod.rs`
的建表段与 `crates/lightamer-iop-display/tests/{rgbcurve,rgblevels,tonecurve}_oracle.rs`；
`crates/lightamer-pipeline/src/render.rs:57-89/423/585-590/633-672`（计时语义）；
`.work/gsd/phases/rust-core/waves/VERIFY.md` 的 B11-0..B11-3 节。
行号以实读为准。

改动清单（只这些）：改 `modules/rgblevels/mod.rs` 一行可见性 + 文档注释一行；
`tests/rgblevels_oracle.rs` 纯追加一个用例；新建
`apps/lightamer-cli/tests/curves_chain_gate.rs` 与 `curves_engine_gate.rs`；
`apps/lightamer-cli/tests/tonecurve_gate.rs` 纯追加两个变体函数 +
`variants_22mp()` 数组由 2 长到 4（已有两函数一行不动）；
文档按 Q5 结论动（只改文档，单独提交）。
测试数预测：+5（逐位 +1、整链 +2 ignored、引擎 +1 ignored + 会话往返 +1 常跑），
ignored +3 → 全套预期 1412 / 0 / 47（passed +2，ignored +3；其余零动）。
红线 3 对账（任务书原文逐字引用）：“**不动的文件**：三个模块的数学
（`crates/lightamer-iop-display/src/modules/{rgbcurve,rgblevels,tonecurve}/`
下的实现）、`crates/lightamer-color`、对照架 `crates/lightamer-oracle`
（这一批不加片段）、管线 / 引擎 / 注册表 / 历史 crate、`Cargo.lock`
（**零新增依赖**）、已有的门文件与 golden、`Scripts/` 下的一切、
`.work/gsd/phases/rust-core/waves/VERIFY.md`、`PLAN-*.md`。**只有两个例外**：
①`rgblevels` 的建表函数 `compute_lut` 改成 `pub`（见 Q0）——只改可见性、
补文档注释，函数体一个字符不改；②`apps/lightamer-cli/tests/tonecurve_gate.rs`
**纯追加** Lab 联动与 XYZ 联动两个变体（见 Q1b），已有的两个变体一行不动。
逐位门里已有的用例不动，只追加。”对账：`rgblevels/mod.rs` = 例外①
（一行可见性 + 一行文档，函数体零改）；`tonecurve_gate.rs` = 例外②
（两函数纯追加 + `variants_22mp()` 数组加两项，既有两函数零动）；
`rgblevels_oracle.rs` = “逐位门只追加” ✓；两 gate 新文件 = 新建非改动 ✓；
`rgbcurve` 不补 = 例外①只覆盖 `compute_lut`，`sample_channel` 改 `pub`
超出例外故不动（缺口进 §待裁决）。

### Q0 `rgblevels` 直接表门

- `compute_lut`（`modules/rgblevels/mod.rs:191`）`fn` → `pub fn`，函数体零改；
  在既有三行 `///` 下加一行 `Public so the oracle gate compares the
  module's own tables directly.`，另加 `#[must_use]` 一行
  （勘误：初版设计写「不加」，clippy lib 门硬性要求，已加；见 §2/§7）。
- `tests/rgblevels_oracle.rs` 纯追加 `module_tables_match_oracle_directly`：
  `use lightamer_iop_display::modules::rgblevels::compute_lut;`（`modules::tonecurve`
  的 `build_commit_tables` 同款公开路径，`tonecurve_oracle.rs:13` 先例），
  循环 `autoscale in [0, 1]` × 既有 `triplet_groups()`（9 组：默认/窄/宽/
  不对称 `[0.1, 0.9, 0.95]`/灰偏心 `[0.0, 0.25, 1.0]`/独立三通道/
  窄三元/退化三组——任务书要的「两端不对称、中点不在 0.5」在册），
  联动折叠取第 0 通道（抄 `tables_match_oracle` 第 221–225 行的折叠），
  对 `oracle::probe_rgblevels_commit(autoscale, 1, &levels)` 的三张表逐项
  `to_bits` 相等 + 三 `inv_gamma` 逐位；退化组的 NaN 沿既有门只判存在性
  （NaN payload 逐位是脆弱断言，既有体例）。
  不碰 `rust_lut` 与已有 5 个用例（它们钉 oracle == 公式，保留）。
- 判别力自验：把 `compute_lut` 内 `10f64.powf` 的底数临时改成 `11f64`
  → 新用例必须红（`process_matches_oracle` 连带红属预期，一并记录）
  → 还原 → `git status` 干净。过程与读数进报告。
- `rgbcurve` 核过（**不是直接比，本批不补，记缺口**）：
  `tables_and_coeffs_match_oracle`（`rgbcurve_oracle.rs:291-335`）比的是
  oracle commit 与测试文件里另抄的 `rust_channel`（`curve.rs` 公开 API 的
  复刻，`:110-151`），不是模块私有的 `sample_channel`（`rgbcurve/mod.rs:223`）。
  与 `rgblevels` 同类间接。补要把 `sample_channel` 改 `pub`（签名含
  compensate/work-profile，比 `compute_lut` 的公开面大），超出红线 3 的
  两个例外 → 不动模块，缺口进 §待裁决（建议：塔台另立小批公开并直比；
  现有 process 门仍端到端钉住模块 == oracle）。
- `tonecurve` 核过（**是直接比**）：`tables_and_fits_match_oracle`
  （`tonecurve_oracle.rs:304-336`）直接调模块公开的 `build_commit_tables`
  （`tonecurve/mod.rs:325`）对探针表与 15 系数 ✓，无动作。

### Q1 三件同链门（`apps/lightamer-cli/tests/curves_chain_gate.rs`，新建）

- `Variant { name, rgbcurve: RgbCurveParams, rgblevels: RgbLevelsParams,
  tonecurve: ToneCurveParams }`（`Clone, Copy`；三类型已有 `Copy`）。
- V1 典型：`rgbcurve` 独立臂（照抄 `rgbcurve_gate.rs` 的
  `variant_independent`：types `[0,1,2]`、autoscale 1、preserve 2、三组
  3 节点）+ `rgblevels` 联动 + 保持颜色（照抄 `variant_linked_luminance`：
  autoscale 0、preserve 1、`[0.05, 0.45, 0.95]`×3）+ `tonecurve` 默认
  RGB 联动（照抄 `variant_rgb_linked`：autoscale 3、preserve 3、
  L 四点 S/type2、a/b 恒等）。
- V2 另一种搭配（各换一种模式，都不落恒等）：`rgbcurve` 联动 + 亮度
  （照抄 `variant_linked_luminance`：autoscale 0、preserve 1）+
  `rgblevels` 独立三通道（照抄 `variant_independent`：autoscale 1、
  preserve 2）+ `tonecurve` 独立三通道（照抄 `variant_independent`：
  autoscale 0、unbound 1、preserve 0）。
- `run_pixel_variant` 照 `rgbcurve_gate.rs:447-532` 体例：探针三模块全
  `Some` + notices 空 + 链序断言
  `[rawprepare, temperature, highlights, demosaic, colorin, rgbcurve,
  rgblevels, tonecurve, colorout]` + 三模块各 `calls == 1`；XMP 经
  `emit_xmp` 一次带三个 entry（按管线序 rgbcurve → rgblevels → tonecurve 罗列，
  与探针 `chain()` 同序；不断言基线侧的执行序语义）；
  `run_baseline` 隔离体例逐字（`--configdir/--cachedir/--tmpdir`、
  空 `XDG_DATA_HOME`、`--threads 1`、16 位 PNG、`workflow=none`、
  `chromatic-adaptation=legacy`）；四硬门 + 九组最佳偏移 +
  `coverage >= 0.99` + prefs 前后逐字节（`tol_lsb` 沿 `cmp::DEFAULT_TOL`
  派生式，不抄数值）。
- 判别力（基线侧，V1；体例仿 `ashift_gate.rs` 的
  `assert_cross_discriminant`，但几何三件尺寸恒等故直接全幅比）：
  全量三 entry 基线输出 F 对三个「去掉一 entry」的基线输出
  （drop-rgbcurve / drop-rgblevels / drop-tonecurve），同一套 residual
   machinery 全幅（偏移恒 (0,0)，尺寸断言相等后）求
  mean_lsb/in_tol/ch_max，断言**四条硬门不全过**
  （即 `mean_lsb >= 1.0 || in_tol <= 0.9999 || ch_max >= 1/255` 至少一成立；
  尺寸位恒过不判）。只跑基线侧（任务书只要求证基线三模块生效），
  只做 V1（4 次基线渲染：全量 1 + drop-one 3，≈2 分钟；V2 同理可加但属第二变体，不得已舍）。
  若某 drop 仍全过 → 变体太弱，先调强该模块变体一次（新门文件调参是
  合法门设计，不是迁就）；仍不过则停下报告，不硬写。
- 61 MP：`curves_chain_61mp_matches_baseline` 跑 V1（`#[ignore]`；
  体例同三道单 61 MP 门，内存线由跑者起跑前量，不在测试内判）。
- 测试名：`curves_chain_22mp_matches_baseline` /
  `curves_chain_61mp_matches_baseline`（命名避开三模块名单词，
  `check-no-iop-names` 以门自判为准；`tests/` 不在检查根）。

### Q1b `tonecurve` Lab / XYZ 两臂（`tonecurve_gate.rs` 纯追加）

- 追加 `variant_lab_linked()`（autoscale 1）与 `variant_xyz_linked()`
  （autoscale 2）：L 曲线与 `variant_rgb_linked` 同一条
  `[(0.0,0.0), (0.35,0.28), (0.7,0.72), (1.0,1.0)]`、types `[2,2,2]`、
  unbound 1、preserve 3、a/b 恒等三节点；`variants_22mp()` 由
  `[Variant; 2]` 长到 `[Variant; 4]`（已有两函数一行不动，只有此数组
  加两项——这是「纳入同一个 22 MP 测试」必需的最小改动）。
- 先跑旧两臂核读数：independent best (0,0)/mean 0.035105/max 5、
  rgb-linked best (0,0)/mean 0.005510/max 24（`B113-REPORT.md` §3），
  逐位不同 → 停下报告（环境或基线变了），不动门。

### Q2 引擎路门（新建 `curves_engine_gate.rs`；不同链门同文件）

理由：Q2 两测试都不碰基线二进制/prefs/`run_baseline` machinery，
与链门要的 import 集（`Engine`、`bench`、`RawFileSource`、
`lightamer_raster::{Frame,…}`）完全不同；失败隔离与关注分离：
链门文件已载两变体 + 判别 + 61 MP，引擎路（逐字节比 + 会话往返）
独立成文件，按名跑与归因更干净（`ashift_gate.rs` 同文件是单模块门先例，
此处不沿）。

- `curves_engine_export_matches_probe`（`#[ignore]`，22 MP）：
  链 V1 的三组 typed params → `develop_probe::{rgbcurve,rgblevels,tonecurve}_params`
  三个 patch → 三次 `develop.set`（module 各为 rgbcurve/rgblevels/tonecurve）
  → `run_engine_export`（照抄 `ashift_gate.rs:1027-1067`，含 30 分钟
  超时圈）→ 与同参数探针输出比尺寸 + PNG 文件逐字节相等。
- `curves_settings_round_trip_through_the_session_store`（常跑，无样张）：
  照 `ashift_settings_round_trip_through_the_session_store`
  （`ashift_gate.rs:1184-1240`）：`bench_setup` 建会话 → 三次 `develop.set`
  → `canonical_json` 关会话前后相等 → 读回三模块 params 与写入 `Value`
  相等 → 各模块 64×48 确定性合成帧渲染比 PNG 字节
  （`lookup_implemented` 走 `lightamer-iop-display`；
  rgbcurve/rgblevels 用 RGB 帧、`tonecurve` 用 Lab 帧——各渲各的，
  不拼混色链，避免 negotiate 在裸 `Pipe` 下的行为分叉；
  帧公式抄 `render_ashift_png` 的 `(index % 251)` 确定性式）。
  `set_param_lookup` 描述回调：三模块走 display 真描述，其余 `unset`
  （`ashift_desc` 同形）。

### Q3 重门与三遍

- 22 MP 整链门各跑三遍（完整测试名过滤，release；输出不接 `| head`）：
  `rgbcurve_22mp_matches_baseline`（3 变体）、
  `rgblevels_22mp_matches_baseline`（3 变体）、
  `tonecurve_22mp_matches_baseline`（4 变体，含 Q1b 两臂）、
  `curves_chain_22mp_matches_baseline`（2 变体 + V1 判别）。
  记录每遍每变体的打印读数（三遍逐位相同即确定性证据）。
- 收尾最终轮：`Scripts/rust-test.sh` 全套 + 任务书 §3 静态门
  （验证 1412 / 0 / 47 预测；整份日志无警告汇总行）。
- sha256：新建链门在删 workdir 前打印全部 PNG 的 sha256
  （`shasum -a 256` 子进程，测试内允许，零依赖；删目录先例
  `rgbcurve_gate.rs:565`）；引擎门逐字节断言已强于 sha；
  既有三门文件不许改，以三遍打印读数逐位相同为确定性证据；
  Q4 性能跑 5×/配置且文件保留，sha 落在四个代表臂上
  （rgbcurve 独立、rgblevels 独立、tonecurve 独立、chain-V1）。
- 逐位门各三遍（快测，无渲染）：
  `curves_oracle`、`rgbcurve_oracle`、`rgblevels_oracle`（含新用例）、
  `tonecurve_oracle`。
- 61 MP 四门（`rgbcurve/rgblevels/tonecurve/curves_chain` 的 61 MP 变体）：
  每次起跑前当场量 `memory_pressure` 空闲与 `sysctl vm.swapusage` 已用并
  记录；两项同时满足（≥55% 且 <8.5 GB）才跑，否则记「未跑 + 读数」；
  跑时外套 `/usr/bin/time -l` 记峰值常驻（只记录，不设门）。
  当前（00:20）空闲 29%、swap 已用 13.8 GB，两项全红，
  预期四门皆「未跑」，由塔台择窗（「未跑」不算失败，写虚报才算）。

### Q4 性能读数（只记，不设门）

- release 单线程（`--threads 1` 是基线侧的；探针侧 `develop-probe` 经
  CLI 单进程跑，`RUST_TEST_THREADS` 不相干——CLI 直调），22 MP 四配置
  × 5 次取中位：rgbcurve-only（独立臂 CLI 串）、rgblevels-only
  （`IND;0,0.35,0.9;0.1,0.55,1;0.05,0.45,0.85;2`）、tonecurve-only
  （独立臂 CLI 串）、chain-V1（三串并用：rgbcurve 独立串 +
  rgblevels 联动串 `LINK;0.05,0.45,0.95;1` + tonecurve RGB 联动串）。
  CLI 串由门内 typed params 逐字翻译（`main.rs:668-870` 解析形；
  rgbcurve 独立：
  `0:0,0.35:0.28,1:1;0.05:0.02,0.5:0.6,0.95:0.9;0:0,0.6:0.45,1:1;0,1,2;1;2`；
  tonecurve 独立：`0:0,0.4:0.3,0.6:0.7,1:1;0:0.05,0.5:0.55,1:0.95;
  0:0.1,0.5:0.5,1:0.9;0,1,2;0;1;0`；
  tonecurve RGB 联动：`0:0,0.35:0.28,0.7:0.72,1:1;0:0,0.5:0.5,1:1;
  0:0,0.5:0.5,1:1;2,2,2;3;1;3`）。
- 记探针每节点毫秒（中位）+ `total_ms`（中位）+ 5 遍 PNG sha256。
- 计时语义（实读 `render.rs:57-89/423/585-590/633-672`）：节点毫秒 =
  该节点 `run_untiled`/`run_tiled` 的墙钟（含平面分配、颜色转换执行与
  process 调用），**不含 commit**（`build_chain` 在 `:423`，计时圈外）；
  `commit` 经探针量不到，不估。`total_ms` = 解码 + 建链 + 渲染 + 写 PNG 全程。
- 61 MP 同四配置只在线允许时跑；跑前记机器负载与重活进程，
  不安静就标注「仅供参考」。

### Q5 文档一致性

逐个核对：`crates/lightamer-iop-display/README.md`（「43 个桩」计数与
B11-1..3 转真注记；「已填像素」行是否漏三模块）、
`apps/lightamer-cli/README.md` 探针行（三串形与 `main.rs` HELP 一致）、
`docs/ORACLE-BASELINE.md` §13–§17（节号连续、门名与文件对得上）、
`fixtures/oracle/README.md`（g5–g10 六 golden 行 + 三布局表）、
`upstream/MANIFEST.md`、`crates/lightamer-oracle/README.md`、
`crates/lightamer-color/README.md`（三处 B11 动过的文档）、
三模块 `mod.rs` 头部偏离注记与 B111/B112 报告 §3、B113 报告 §2 一致。
有过时 → 只改文档，单独提交；无 → 写「核过无出入」并列文件。

### Q6 全波账与待裁决清单（报告节，塔台写账本用）

- 全波账：五 lane 起止（`B11*-omp.log` 首行起点 + 最后一条提交时刻为终点；
  B111F 单独列）；测试数以 `VERIFY.md` 塔台重跑数为准
  （1374/0/38 → 1379 → 1389 → 1393 → 1401 → 1410，逐文件点清，
  与 lane 自报不一致处单独列）；模块数与对照架段数自己数
  （`## ` 小节 − Shared 小节；任务书「3 个 Shared」已证伪为 2，以源码为准）。
- 待裁决清单：B111/B111F/B112/B113/本报告的挂账、偏离、观察项逐条列
  （事实 + 是否影响 A7R5 常用路径 + 建议），任务书点的六条必列
  （`compensate_middle_grey` 无调用点、`sample()` 堆分配、`ParamType`
  无数值组格、`chain()` 9 参数、tonecurve 旧 XMP/`num=0`/无迁移链、
  61 MP 离群像素逐点核含 rgblevels 联动亮度 212 LSB 点）。

### 评审意见 → 处置

`B114-design-review.log` 首行 `GO / 9 issue`，9 条全 MINOR，全收，编号 1:1：
| # | 意见 | 处置 |
|---|---|---|
| 1 | Q3 未列最终全套与静态门 | 收：Q3 补收尾最终轮一行（验证 1412/0/47） |
| 2 | Q5 漏三文档 + 引文行号误 | 收：清单补 MANIFEST/oracle README/color README；引文改 B111/B112§3 + B113§2 |
| 3 | Q3 未重申输出不接 `\| head` | 收：Q3 首行补禁 head |
| 4 | 红线 3 符合性缺原文证据 | 收：改动清单下逐字引用红线 3 并逐项对账 |
| 5 | “基线按 iop order 执行”无上游依据 | 收：删断言，只保留按管线序罗列 |
| 6 | 计时表述漏转换 + 引用漏 423 | 收：引用补 423/585-590，计时圈补颜色转换执行 |
| 7 | Q2 独立文件两条理由不成立 | 收：删编译句与千行句，改以失败隔离与关注分离为由，决定保留 |
| 8 | 新链门可零成本打印 sha | 收：链门删目录前打印全部 PNG sha256（`shasum` 子进程） |
| 9 | chain-V1 缺两串逐字值 | 收：Q4 补 LINK 串与 tonecurve RGB 联动串逐字值 |

## 2 改动

提交（`eval commit` 在共享树内按主题取，`git push` 禁止）：

| 提交 | 主题 | 文件 |
|---|---|---|
| `fcf9a4d7` | Q0 直接表门 | `modules/rgblevels/mod.rs`（`compute_lut` → `pub` + 文档一行；后补 `#[must_use]` 见下）、`tests/rgblevels_oracle.rs`（+35 行：新用例）、另附带本报告草稿 + 设计评审日志（draft 自动卷入，终版在收尾提交更新） |
| `e6763b6c` | 文档同步 + Q1b/Q2 门（主题混了，见注） | `tonecurve_gate.rs`（+50/−2：两臂 + 数组 2→4）、`curves_engine_gate.rs`（新建）、`#[must_use]` 一行、三个 README/文档各一行 |
| `be90598a` | Q1 同链门 | `curves_chain_gate.rs`（新建 763 行） |
| `73f57a79` | 报告终版 + 自审日志 + import 排序（message 文不对题，见注） | `B114-REPORT.md`（终版）、`B114-review.log`（新建）、`rgblevels_oracle.rs`（import 换序 1 行） |
| `1ef06458` | 报告盖戳：§2 提交表 + §5 止 + §9 时间盒 | `B114-REPORT.md` |
| （本提交） | 止时刻定稿（自指写法，见 §5） | `B114-REPORT.md` |

注：`commit.draft()` 默认卷入全部本人改动：`e6763b6c` message 写文档实含门文件、
`73f57a79` message 写 style 实含报告终版——主题混了但内容完整，
塔台重切时按上表拆（B11-0 有重切先例）。
`#[must_use]` 是 clippy lib 门硬性要的（`missing…must_use` 类 lint），
设计里写「不加」是错的，已改并重验 6/6。

Q0 判别力（`rgblevels_oracle`）：`10f64.powf` → `11f64.powf` 后
4 passed / 2 failed（红的是新用例 + `process_matches_oracle`，
旧 `tables_match_oracle` 绿——正中 B11-2 的缺口形状）；还原后 6/6 绿。
`rgbcurve`「不是直接比」已核（`rust_channel` 另抄公式 vs 私有
`sample_channel`），按红线 3 不补，缺口进 §6 第 7 条；`tonecurve`
「是直接比」已核（`build_commit_tables` 公开直比），无动作。

## 3 门命令与读数

全套 `CI=1 Scripts/rust-test.sh`（EXIT=0，约 18 分钟）：fmt OK / clippy OK /
oracle-symbols OK（3 archives, 455 symbols, no duplicates）/
**passed=1412 failed=0 ignored=47**；整份日志 0 warning/FAILED/`linker stderr`。
设计预测「1415/0/47」笔误：1415 是总数（1410+5），passed/failed/ignored 口径下
正确预测是 **1412/0/47**（passed +2：新逐位 1 + 会话往返 1；ignored +3：
链门 2 + 引擎 1）——实测正合。§1/§5 的预测数已同步改。

22 MP 整链门（release，完整测试名过滤，`--test-threads=1`，输出不接 `head`；
起跑前空闲 61–72% 均 ≥55%）：四门各三遍全绿，每变体三遍读数逐位相同，
最佳偏移全 (0,0)，覆盖率全 1.0，prefs 前后逐字节等，链序/`calls==1`/notices
空断言全过。

| 门 | 变体 | mean LSB | max | in_tol | ch Δmax | 与 lane 自报 |
|---|---|---:|---:|---|---|---|
| rgbcurve | independent | 0.002884 | 22 | 1.0 | ≤1.2e-8 | = B111 |
| rgbcurve | linked-luminance | 0.003349 | 17 | 1.0 | ≤6.7e-9 | = B111 |
| rgbcurve | linked-none | 0.002551 | 29 | 1.0 | ≤1.3e-8 | = B111 |
| rgblevels | independent | 0.001944 | 34 | 1.0 | ≤6.2e-9 | = B112 |
| rgblevels | linked-luminance | 0.003996 | 212 | 1.0 | ≤2.1e-8 | = B112 |
| rgblevels | linked-none | 0.001824 | 22 | 1.0 | ≤1.7e-8 | = B112 |
| tonecurve | independent | 0.035105 | 5 | 1.0 | ≤1.9e-7 | = B113 ✓（环境未变） |
| tonecurve | rgb-linked | 0.005510 | 24 | 1.0 | ≤3.4e-8 | = B113 ✓ |
| tonecurve | lab-linked（新） | 0.004080 | 3 | 1.0 | ≤1.8e-8 | — |
| tonecurve | xyz-linked（新） | 0.008697 | 36 | 1.0 | ≤2.8e-8 | — |
| chain | typical（新） | 0.005957 | 284 | 0.999999985 | ≤3.3e-8 | — |
| chain | mixed（新） | 0.010832 | 41 | 1.0 | ≤2.1e-8 | — |

首遍耗时：rgbcurve 47.35s / rgblevels 38.95s / tonecurve 51.29s / chain 48.15s。
typical 的 max 284（in_tol 仍 >0.9999，p99=0）：三模块叠加的离群大于单模块
（单模块最大 212），门全过，记一笔（§6 第 6 条同窗核）。

判别（V1，基线侧，三遍数值逐遍一致）：drop-rgbcurve mean 3915.33 /
in_tol 0.3175 / max 51652；drop-rgblevels 5553.71 / 0.0447 / 31950；
drop-tonecurve 1443.59 / 0.5079 / 7118；三组 gates2/3/4 = 0/0/0——
三模块在基线侧全部生效，余量巨大。

sha256（三遍）：我方 `ours-typical.png`（`b83f51dc…`）、`ours-mixed.png`
（`7befa56f…`）三遍逐字节相同 ✓；基线 `dt-*.png`/`disc-*.png` 三遍
sha 各不相同，但像素读数逐位相同——基线 PNG 编码器写非确定性元数据，
我方探针写确定性文件（`develop_probe.rs` 头注）。结论：sha 确定性只对
我方输出成立，基线侧以像素读数为准。

引擎路：`curves_engine_export_matches_probe` ×3 全绿
（`engine == probe at 5760x3840`，PNG 逐字节等，首遍 5.37s）；
`curves_settings_round_trip_through_the_session_store` 常跑绿
（全套内，0.25s：canonical 三遍等 + params 逐值等 + RGB×2/Lab×1
合成帧渲染字节等）。

逐位门 ×3（debug，快测）：`curves_oracle` 5、`rgbcurve_oracle` 7、
`rgblevels_oracle` 6（含新用例）、`tonecurve_oracle` 5——12 轮全绿。

61 MP（四门皆「未跑」）：01:45:30 连量四次，空闲 59%（线 ≥55% 过）、
swap 已用 10.18 GB（线 <8.5 GB 不过）→ 按红线 6 判停，不重试。
塔台择窗重跑；峰值常驻无读数。

静态门：`machine-guard.sh` GUARD PASS（heavy=0 free=59%）；
`cargo build --workspace --all-targets --locked` EXIT=0 且 0 warning 行；
强制重链 `cargo rustc -p lightamer-iop-display --test rgblevels_oracle …
-C debuginfo=1` EXIT=0，stderr 仅 Compiling/Finished 两行；
`RUSTDOCFLAGS="-D warnings" cargo doc` EXIT=0；
`layers` OK（31 crates）；`check-order-sync` OK（97 modules）；
`check-no-iop-names` OK（97 names, 4 roots clean）；
`check-ashift-manual` OK（13 manual fields）；
`check-oracle-symbols` OK（3 archives, 455 symbols, no duplicates）；
`cargo deny check` EXIT=0（advisories/bans/licenses/sources ok）；
对照架 26 模块 `--check` 26/26 + `--pincheck` OK；
`CI=1 Scripts/rust-budget.sh` EXIT=0 overall PASS（`target/` 16.1 GB ≤ 20 GB 门）。

## 4 性能读数表
（release，CLI 直调，22 MP 四配置 × 5 次；只记读数，不设门）

| 配置 | 节点中位 ms（5 遍） | total 中位 ms | PNG sha（5 遍） |
|---|---|---|---|
| rgbcurve-only（独立） | rgbcurve 19.6（19.2/19.5/19.6/20.0/20.1） | 3230.4 | `82f67f6fb802…` 稳 |
| rgblevels-only（IND 独立） | rgblevels 19.5（19.3/19.5/19.5/20.0/20.2） | 6388.2 ⚠ | `165c086bb10b…` 稳 |
| tonecurve-only（独立） | tonecurve 96.7（93.4/94.8/96.7/97.4/100.6） | 3338.0 | `e492ce5ad072…` 稳 |
| chain-V1（三串） | rgbcurve 19.6 / rgblevels 20.1 / tonecurve 137.4（134.0/136.7/137.4/142.5/146.7） | 2668.4 | `b83f51dc2d81…` 稳 = 门内 ours-typical ✓ |

计时语义：节点毫秒 = `run_untiled`/`run_tiled` 墙钟（含平面分配、
颜色转换执行与 process 调用），不含 commit（`build_chain` 在计时圈外，
`render.rs:423`）；commit 经探针量不到，不估。`total_ms` = 解码 + 建链 +
渲染 + 写 PNG 全程，解码占大头。
读法：tonecurve 独立 96.7 vs 链内 RGB 联动 137.4（联动臂多 prophoto
往返 + 范数，合理）；rgbcurve/rgblevels 恒 ~20（纯查表 + 小算）。
B11-0 的 `sample()` 128 KB 观察项：提交期一次，节点毫秒不含它，
total 含——total 的秒级里解码占主导，128 KB 分配不可见，无需改。
异常：rgblevels 批 total ~6.4s ≈ 余批 2×，五遍系统性偏高、节点时间正常、
sha 稳——疑该分钟机器噪声（swap 10G 级换页），原因未定位，
total 列仅供参考（节点列稳定可用）。
机器状态：跑时无 cargo/rustc/darktable 在跑（`ps`），自审 omp API 实例在飞
（API-bound，非本地重活）；61 MP 性能未跑（同 61 MP 内存线）。


## 5 全波账

### lane 起止（起点 = `B11*-omp.log` 首行，终点 = 最后一条提交时刻）

| lane | 起 | 止 | 说明 |
|---|---|---|---|
| B11-0 | 12-07 07:38:42 | 12-07 09:57（`0a248d4e`） | 塔台重切过，lane 退出是 09:25（VERIFY） |
| B11-1 | 12-07 10:01:52 | 12-07 12:34（`e552e6ef`） | |
| B111F | 12-07 13:03:39 | 12-07 14:13（`8067f110`） | |
| B11-2 | 12-07 14:43:16 | 12-07 16:47（`9f261ab8`） | |
| B11-3 | 12-07 17:23:25 | 12-07 22:28（`e6b7fd11`） | 超时 67 分钟；另 `0bf2682f` serde 升级 22:34 |
| B11-4 | 12-08 00:16:59 | 本提交（收尾提交），时刻以 `git log -1` 为准 | 本报告 |

### 测试数（以 VERIFY 塔台重跑数为准；lane 自报全一致）

| 点 | 全套 | 增量（塔台清点） |
|---|---|---|
| B10 收口 | 1374 / 0 / 38 | 基线 |
| B11-0 | 1379 / 0 / 38 | +5（`curves_oracle` 5） |
| B11-1 | 1389 / 0 / 40 | +10（`rgbcurve_oracle` 7 + `xmp` 3，14→17；+2 `rgbcurve_gate` ignored） |
| B111F | 1393 / 0 / 40 | +4（xtask 单测） |
| B11-2 | 1401 / 0 / 42 | +10（`rgblevels_oracle` 5 + `xmp` 3，17→20；+2 `rgblevels_gate` ignored） |
| B11-3 | 1410 / 0 / 44 | +11（`tonecurve_oracle` 5 + `xmp` 3，20→23 + `develop_probe` 1，4→5；+2 `tonecurve_gate` ignored） |
| B11-4 | 1412 / 0 / 47（§3 实测；§1 预测笔误已改） | +5（`rgblevels_oracle` 1 + `curves_chain_gate` 2 ignored + `curves_engine_gate` 1 ignored + 会话往返 1 常跑） |

与 lane 自报不一致处（测试数：无；下为非数的报告勘误）：

- B11-0 §4 表没跟上 m1 处置（7 组/三配置 → 实 8 组/四配置；VERIFY §11 已勘误）。
- B11-2 报告写「24 模块」，实 25（`## ` 27 − Shared 2；VERIFY 已纠正）。
- B11-3 自审首行 4 minor vs 逐条 5 处（#9 + M1–M4；VERIFY 已指出）；结论头写两遍；
  Q1/§17 写 `legacy_params` 191-305，实 191-303（上游关括号在 303，
  `extract.sh` 与模块头注正确；B11-4 Q5 修了 §17，B113 报告原文不动）。

### 模块数与对照架段数（自己数）

- `upstream/MANIFEST.md` 的 `## ` 小节 28 个 − Shared 2 个 = **26** 模块 ✓
  （任务书「3 个 Shared」已证伪，以源码为准）。
- 对照架 **381** 段（`extract.sh` 守卫；`--pincheck` 见 §3）。

## 6 待用户裁决清单

| # | 事实 | 影响 A7R5 常用路径？ | 建议 |
|---|---|---|---|
| 1 | `lightamer_color::profile::compensate_middle_grey`（B11-1 加的正向补偿）只有对照架门在用，产品无调用点 | 否 | 留（小且有门；塔台倾向同） |
| 2 | B11-0 `Curve::sample()` 每次堆分配 128 KB 表（提交期调用） | 否（提交期一次，非逐像素；Q4 读数见 §4） | 留（读数若显慢再改复用缓冲） |
| 3 | `ParamType` 无数值组单元格（`rgblevels` 三色阶值借 `Curve` 格） | 否（XMP/params 面正常） | 拖到界面波 #33 |
| 4 | 探针 `chain()` 9 参数，要不要收成结构体 | 否 | 拖（下次动探针链时顺手；B11-3 已补理由注释） |
| 5 | `tonecurve` 旧版本 XMP（v1/v3/v4）按长度拒收、`num = 0` 拒收、`legacy_params` 迁移链不实现 | 新拍否；有旧档的用户是 | 维持（与 temperature/highlights 先例一致），过目即可 |
| 6 | 61 MP 整链门离群像素逐点核（含 `rgblevels` 联动亮度 22 MP 的 212 LSB 点） | 未知（归因重采样边界，未逐点核） | 做（与 61 MP 重门同窗） |
| 7 | `rgbcurve` 表门不是直接比（`rust_channel` 另抄公式 vs 私有 `sample_channel`；B11-4 Q0 新发现） | 否（process 门端到端钉住） | 另立小批公开并直比（超本批红线 3 例外） |

已闭环（记一笔，非待裁）：`serde_json` 升 1.0.157（用户 12-07 裁，deny 四项转绿）；
B11-2 流程问题（评审日志覆盖/模块数错位/缺扫描记录/`--ignored` 误触）已在
B11-3/B11-4 任务书里补规矩；61 MP 四门「未跑」由塔台择窗（§3 记读数）。

## 7 技能与扫描

三份技能（读的范围）：`ohmyrust/SKILL.md` + `references/agent-pitfalls.md` +
`references/idiomatic-and-lints.md`（避坑：借用优先、不 `clone` 硬过、
`unsafe` 收敛、压 lint 写理由——本批无 `unsafe` 新增）；
`rust-best-practices/SKILL.md` + `references/chapter_04/05/08.md`
（错误/测试/文档三章：测试命名、单行为单测、`///` 公开面、`//` 只写为什么）；
`ponytail/SKILL.md`（最小完整改动：门文件抄既有体例不抽象、
`compute_lut` 只加可见性一行、判别门复用 residual machinery）。
评审实例任务书同样写明先读三份（评审 prompt 存 `/tmp`，退出前清）。

`ohmyrust audit`（经分发器 `ohmyrust.mjs audit --cwd …`，只读）：

- `apps/lightamer-cli`：FAIL（0/100，45 文件，13 error + 13 warn）——
  `grep curves_ + tonecurve_gate` 0 命中，新门文件零条目；
  13 error 全系存量 `SILENT_ERROR_DROP`（main/render/selftest/util），
  与 B11-3 读数（43 文件，13/13）同类（文件 +2 = 两新建门）。
- `crates/lightamer-iop-display`：FAIL（0/100，67 文件，4 error + 80 warn）——
  `grep rgblevels` 0 命中；4 error 全在 `build.rs`（存量），
  与 B11-3 读数逐位相同。
- 处置：不改。**技能建议 X，本仓 Y，按 Y**：审计要零 `let _ =`
  与 `reason = "…"`，本仓存量体例是 `#[expect] // 理由` 与测试内
  `allow`（审计正则不认行尾 `//` 理由，报的全是误报类），
  改存量超出本批范围。
- `doctor`/`clean` 未跑（只读扫描已覆盖需求）；`init/gate`/工具链一概未碰；
  未建 `.ohmyrust/`。

与本仓规矩的冲突另记一笔（非技能冲突）：设计原写 `compute_lut` 不加
`#[must_use]`，clippy lib 门硬性要求（`rgbcurve` 的 `sample_channel`
是私有故无此要求）→ 加了，一字行为不差。

## 8 挂账

- 61 MP 四整链门 + 61 MP 性能：本批皆「未跑」（§3 读数），塔台择窗（「未跑」不算失败）。
- `rgbcurve` 直接表门缺口（§6 第 7 条）：建议另立小批。
- chain-typical max 284 离群（§3）并入 §6 第 6 条逐点核。
- rgblevels 性能批 total ~6.4s 异常（§4）：原因未定位，total 列仅供参考。
- 取舍：零舍项（Q0–Q6 全交；第二同链变体、文档一致性都在列）。

## 9 风险

- 基线 PNG 非确定性元数据：基线侧 sha 逐遍不同，只能以像素读数为准（§3 已立规矩；后人莫拿基线 sha 断确定性）。
- swap 持续 >8.5G（本批窗口 8.5–13.8G）：61 MP 门不知何时能跑，塔台排窗看线。
- 引擎门与探针链双边耦合：任一侧改默认链即红——属预期守卫行为，非脆弱。
- 时间盒：本批约 1 小时 45 分（00:17 → 收尾提交），未超 4 小时。

## 10 自审处置

`B114-review.log` 首行 `PASS / 0 error + 2 minor`，编号 1:1：
| # | 意见 | 处置 |
|---|---|---|
| 1 | 判别门基线渲染 4 次与设计「3 次额外」对不上 | 收：设计改「4 次基线渲染：全量 1 + drop-one 3」（代码自包含是对的） |
| 2 | §1 的 must_use 处方与实现矛盾 | 收：Q0 加勘误句，与 §2/§7 对齐 |
无 error，无需修复轮。评审另注：禁令所限未跑门，门读数见 §3。

## 11 验收清单

- [x] 设计节 + 设计评审 GO（`B114-design-review.log` 首行 `GO / 9 issue`，9 条全 MINOR 全收）
- [x] Q0：`compute_lut` 改 `pub`（函数体零改）+ 直接表门 + 判别力红/绿 + `rgbcurve`/`tonecurve` 直接性核过
- [x] Q1：同链 22 MP 两变体四门绿 + V1 判别三 drop 全红 + 61 MP 变体在位 + sha 打印
- [x] Q1b：Lab/XYZ 两臂纯追加，旧两臂读数与 B113 逐位相同
- [x] Q2：引擎导出 ×3 逐字节等 + 会话往返常跑绿
- [x] Q3：22 MP 四门 ×3 + 逐位四门 ×3 + 61 MP「未跑 + 读数」×4
- [x] Q4：22 MP 四配置 ×5 读数表 + 计时语义 + commit 量不到声明 + 机器状态
- [x] Q5：三处文档修正（display/README 已填像素、color/README 正向补偿、§17 191-303），余核过无出入
- [x] Q6：全波账 + 待裁决 7 条
- [x] 全套 1412/0/47 + §3 静态门全绿 + 预算 PASS
- [x] 自审 PASS（0 error + 2 minor，已处置）+ 报告填满（无「待填」）
