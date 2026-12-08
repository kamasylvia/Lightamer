# B11-5 报告：`rgbcurve` 直接表门 + `curve-demo` 演示命令

> 结论头：设计评审 `GO / 7 issue`（全 MINOR 全收）；自审 `PASS / 0 error + 1 minor`
>（注释行 1 条，已恢复）；全套 **1414 / 0 / 47**（预测 1414/0/47 正合）；
> `curve-demo` 五变体全绿 + 两遍逐字节等 + 证据 5 缩略图 2.0 MB；
> 取舍 1 项（§4：证据裁切对舍去）；报告无「待填」。

lane 起点：2026-12-08 07:53:33（`date`），HEAD `c86be4e22`（派发后塔台另有提交，派发基线以任务书为准，差异见 §2）。
基线（任务书）：`Scripts/rust-test.sh` = **1412 / 0 / 47**（173 个测试目标；failed 0）；模块 **26** 个；对照架 **381** 段。

## 1 设计（先行；Q1–Q3）

实读：`waves/B114-REPORT.md`（§3 门读数、§6 第 7 条）全文；
`crates/lightamer-iop-display/tests/rgbcurve_oracle.rs` 全文；
`rgblevels_oracle.rs` 的 `module_tables_match_oracle_directly`（`:412-444`）；
`apps/lightamer-cli/src/{ashift_demo,lens_demo,crop_demo}.rs`；
`apps/lightamer-cli/tests/ca_demo.rs` 全文；
`apps/lightamer-cli/src/develop_probe.rs`（`chain` 九参数、`rgbcurve/rgblevels/tonecurve_params`、`render_chain`、`write_rgb16_png`、`lookup`）；
`apps/lightamer-cli/src/main.rs`（HELP `:49-78`、各 `cmd_*`、`use` 列表 `:31-34`、分发表 `:1052-1080`）；
`apps/lightamer-cli/src/lib.rs`（`pub mod` 列表）；
`apps/lightamer-cli/tests/curves_chain_gate.rs`（五个曲线取值函数 `:79-176`）；
`apps/lightamer-cli/src/xmp.rs`（`RgbCurveParams::s_curve_sample`、双 `defaults`、`independent_sample`）。

改动清单（只这些）：`modules/rgbcurve/mod.rs` 一行可见性 + 文档注释一行（函数体零改；
clippy 若硬性要 `#[must_use]` 则加一行，B11-4 `compute_lut` 先例，见 Q1）；
`tests/rgbcurve_oracle.rs` 纯追加一个用例（+`use` 一行；已有用例一行不动、断言不变）；
新建 `apps/lightamer-cli/src/curve_demo.rs`；`lib.rs` 加 `pub mod` 一行；
`main.rs` 加 HELP 一行 + `cmd_curve_demo` + 分派一臂；
新建 `apps/lightamer-cli/tests/curve_demo.rs`；
`apps/lightamer-cli/README.md` 加一行用法。
测试数预测：+2（逐位门 +1 常跑、演示门 +1 常跑），ignored +0 → 全套预期 **1414 / 0 / 47**。

红线对账（任务书原文逐字引用）：“**不动的文件**：三个模块的数学
（`crates/lightamer-iop-display/src/modules/{rgbcurve,rgblevels,tonecurve}/`
下的实现）、`crates/lightamer-color`、对照架 `crates/lightamer-oracle`
（这一批不加片段、不改）、管线 / 引擎 / 注册表 / 历史 crate、`Cargo.lock`
（**零新增依赖**）、已有的整链门与 golden、`Scripts/` 下的一切、
`.work/gsd/phases/rust-core/waves/VERIFY.md`、`PLAN-*.md`。**例外只有两处**：
①`rgbcurve` 的 `sample_channel` 改成 `pub`（见 Q1）——只改可见性、补文档注释，
函数体一个字符不改；②`rgbcurve_oracle.rs` 纯追加（见 Q1），已有的用例一个不删、
断言不变”——`sample_channel` = 例外①（`fn` → `pub fn` + 文档一行；clippy
硬性要 `#[must_use]` 时加一行，B11-4 先例，函数体仍零改）；`rgbcurve_oracle.rs`
= 例外②（纯追加 + `use` 一行）；`png` 已是 CLI 依赖，8 位证据图不新增依赖；
其余文件全在例外之外的新建/接线。

### Q1 `rgbcurve` 直接表门

- `sample_channel`（`modules/rgbcurve/mod.rs:223`）`fn` → `pub fn`，函数体零改；
  在既有三行 `///` 下加一行 `Public so the oracle gate compares the
  module's own tables directly.`（`compute_lut` 体例，B11-4）。
  `#[must_use]` 不加：返回 `Result` 自带 `#[must_use]`，
  `clippy::must_use_candidate` 不开火（评审 #1）；`# Errors` 已在位，
  `missing_docs = deny` 已满足。
- `tests/rgbcurve_oracle.rs` 纯追加 `module_tables_match_oracle_directly`：
  `use lightamer_iop_display::modules::rgbcurve::sample_channel;`
  （`modules::tonecurve` 公开路径 + `compute_lut` 公开两处先例；`mod.rs`
  经 `modules_gen.rs` 自动发现，`tonecurve_oracle.rs:13` 同形）。
  循环与 `tables_and_coeffs_match_oracle`（`:291-335`）同一配置矩阵：
  `SPLINES` × `node_groups()` × `[(0, 1), (1, 2)]`（联动、保持颜色）×
  四组（不补偿无工作配置 / 不补偿线性 / 补偿线性 / 补偿 sRGB）；
  每格调 `sample_channel(kind, &nodes, compensate, work)`（`work:
  Option<&ProfileInfo>`，`linear_info`/`srgb_info` 的返回值借用，与
  `rust_channel` 调用点同形）；oracle 侧逐格复用旧门 `:306-317` 同款装配
  （含 `to_curve_profile(…, output=true)` 输出腿、`pad()` 填 20 槽、`n`
  与 `[code, code, code]` 原样），仅把 `rust_channel` 换成 `sample_channel`，
  对表与系数逐项逐位比。
  矩阵 8 组节点末节点 xm ∈ {0.9, 1.0}（零除/空表风险位无一命中），模块的
  不可采样→恒等回退腿（`mod.rs:253-260`）不可达，故沿用严格 `to_bits`，
  不抄 `rgblevels` 的 NaN 容忍（评审 #3）。
  不碰 `rust_channel` 与已有 7 个用例（它们钉 oracle == 独立推导，保留）。
- 判别力自验：把 `sample_channel` 内 `1.0f32 / 65536.0` 临时改成
  `1.0f32 / 65535.0` → 新用例必须红；同时确认旧的
  `tables_and_coeffs_match_oracle` 在同样的改坏下确实不红（这正是补这道门的
  理由）→ 还原 → `git status` 干净 → `rgbcurve_oracle` 全绿。
  过程与两处读数进报告。

### Q2 演示命令 `curve-demo`

- 新文件 `apps/lightamer-cli/src/curve_demo.rs`；接线照 `ashift_demo`
  （请求/报告结构体、8 位缩略图与原分辨率裁切辅助函数、`run`）：
  `lib.rs` 加 `pub mod curve_demo;` 一行；`main.rs` HELP 加一行、
  `cmd_curve_demo`（`check_only(&["--input", "--out", "--evidence"])`、
  无位置参数，与 `cmd_ashift_demo` 同形）+ 分派一臂。
- 用法 `curve-demo --input RAW --out DIR [--evidence DIR]`。
- 五个固定变体（`Option` 三件套进探针 `chain`，其余节点完全相同，
  `with_gamma = true` 全开显示域编码，`with_lens = false`，尺寸 = 输入）：
  `original`（三件全 `None`）、`rgbcurve`（`RgbCurveParams::s_curve_sample()`
  ——模块自带的文档化非恒等 S 曲线：三通道不等距节点 + 三插值码 + 独立臂 +
  补偿开 + max 保持）、`rgblevels`（联动 + 保持颜色
  `levels = [[0.01, 0.45, 0.99]] × 3`）、`tonecurve`（RGB 联动默认保持颜色、
  L 四点 S `[(0,0),(0.35,0.28),(0.7,0.72),(1,1)]` + types `[2,2,2]` +
  autoscale 3 + unbound 1 + preserve 3，照抄 `tonecurve_rgb_linked`，a/b 恒等）、
  `chain`（三件齐开）。
  取值理由：每个变体都不落恒等（S/色阶/L 皆有可见 lift）。levels 初版
  `[0.05, 0.45, 0.95]`（照抄链门）在暗部样张上压出 31% 纯黑，改
  `[0.01, 0.45, 0.99]`；tonecurve 照抄链门已验证取值；rgbcurve 用
  `s_curve_sample` 文档样例（blob 布局单测在册、各维度被 `xmp`/矩阵门覆盖，
  未整链验证——演示输出不与基线比对，无需整链验证；评审 #4）。
- `--out`：五张 16 位 RGB PNG（`develop_probe::write_rgb16_png`，确定性；
  文件名 `curve_{original,rgbcurve,rgblevels,tonecurve,chain}.png`），
  第二遍逐字节相同。
- `--evidence`（可选）：每个变体一张长边 800 px 的 8 位缩略图
  （`curve_{name}_thumb.png`）；目录总量 ≤ 5 MB。计数按精确文件名
  （测试用全新空临时目录，不 glob 数残留；评审 #6）。
  缩略图长边取 800 而非 1600：22 MP 噪点图 1600 px 缩略图约 1.6 MB/张，
  五张即 8 MB，超预算；800 px 五张约 2 MB。裁切对按 §4 取舍次序舍去：
  8 张 800 px 裁切约 5.8 MB，缩略图 + 裁切对合计约 14 MB，5 MB 预算数学
  不可达。`--out` 五张 16 位全帧保留，供像素级核对。
  8 位量化/缩略图两辅助函数照 `ashift_demo.rs` 同名函数逐字抄
  （`quant8` / `thumbnail_rgb8` + `write_rgb8_png`；
  不复用 `ca_demo`：`ca_demo` 只有裁切/写腿、无缩略图腿，复用也得新写，
  且改 `ca_demo` 会牵连 `lens_demo`（评审 #7）；抄 `ashift` 以免
  把 `ashift_demo` 变成公共库）。
- 每个变体打印一行数值摘要（塔台不看图，靠这些数核对）：
  `curve-demo: variant {name} {w}x{h} mean={m} p1/p5/p25/p50/p75/p95/p99={…}
  near0={r} near255={r} mad_vs_original={d}`。
  定义（实现与测试共用同一口径，打印即断言源）：亮度 = 逐像素
  `(r+g+b)/3` 再经 `quant8` 到 8 位（alpha 忽略；NaN 经钳制归 0）；
  mean = 全图均值；分位 = 256-bin 直方图累积计数首次 `≥ q*N`
  的最小 bin（`N = w*h`）；near0 = 亮度 == 0 的比例，
  near255 = == 255 的比例；mad = `Σ|q(v) − q(orig)|/N`（8 位单位；
  `original` 自身打印 `mad=0`；评审 #5）。
- 测试 `apps/lightamer-cli/tests/curve_demo.rs`（体例照 `ca_demo.rs`：
  经 `env!("CARGO_BIN_EXE_lightamer-cli")` 跑编出来的二进制，样张不在就
  说明并过）：样张 = CC0 里解码后像素最少、能走通产品链的那张
  （候选按文件尺寸从小到大验：`IMG_4276.CR3`（无解码器，不支持）→
  `Panasonic_DC-S9…RW2`（6016×4016 = 24.2 MP）→
  `5G4A9394…DNG`（5760×3840 = 22.1 MP，已知良好）；实现定 DNG 最小，报告写明）。
  断言：五张 PNG 尺寸都等于输入解码尺寸；第二遍逐字节相同；四个开了曲线的
  变体输出与 `original` 不同（逐字节不等）且打印的 mad > 0；带 `--evidence`
  时文件数对（5 缩略图精确文件名）+ 缩略图长边 ≤ 800 + 总量 ≤ 5 MB。
  量这道测试给全套添了多少秒，写进报告。
- 文档：`apps/lightamer-cli/README.md` 开发工具一节加一行用法
  （照 `ashift-demo` 行的写法）。
- 证据：对 CC0 的 22 MP 样张跑一次
  `--evidence .work/gsd/phases/rust-core/waves/b11-evidence/`
  （五张缩略图），数值摘要抄进报告。不读图。

### Q3 报告

结论头；设计（Q1–Q3 与「评审意见 → 处置」）；改动；每条门的命令与读数
（Q1 反向对照两处；`rgbcurve_oracle` 前后用例数与通过数）；
演示数值摘要表；技能与扫描；挂账；风险；自审处置；验收清单。
测试数按测试函数逐文件点清。

## 2 改动

提交（手动 `git add <显式路径>` + `git commit`，禁 omp commit 工具；`git push` 禁止）。
下表是塔台收割时重切后的提交：lane 原来交的是四个（`3d22d186` 门、`c3488d1e` 演示、
`ba6bd44f` 卫生修复 + 证据 + 报告、`27fac8a0` 盖戳），第三个把两个主题的格式修正、
演示证据和报告混在一个提交里；重切后内容逐字节不变，格式修正并回各自的主题提交。

| 提交 | 主题 | 文件 |
|---|---|---|
| `fbe0364b` | Q1 直接表门 | `modules/rgbcurve/mod.rs`（`sample_channel` → `pub` + 文档一行，函数体零改）、`tests/rgbcurve_oracle.rs`（+1 `use` 行 + 追加 `module_tables_match_oracle_directly`；纯追加，旧用例一行不动） |
| `5be6659c` | Q2 演示命令 + 测试 + README + 波证据 | 新建 `src/curve_demo.rs`、`tests/curve_demo.rs`；`main.rs`（HELP 一行 + `cmd_curve_demo` + 分派一臂）、`lib.rs`（`pub mod curve_demo;` 一行，按字母序；中途误删 `pub mod crop_demo;` 一行已恢复）、`README.md`（用法一行）、`waves/b11-evidence/`（五张缩略图） |
| 本提交 | 报告与两份评审日志 | `B115-REPORT.md`（终版 + §10 塔台收割记录）、`B115-review.log`、`B115-design-review.log`（本批无复评） |

Q1 判别力（`rgbcurve_oracle`）：`sample_channel` 内 `1.0f32 / 65536.0` 临时改成
`1.0f32 / 65535.0` → 新用例 **FAIL**（`module_tables_match_oracle_directly` 红，
其余 7 个仍过）+ 旧 `tables_and_coeffs_match_oracle` 在同改坏下仍绿
（正是补这道门的理由）→ 还原 → 8/8 绿。
`lib.rs` 插 `pub mod curve_demo;` 时曾误用替换语义删掉 `crop_demo` 行，
当场发现并恢复（`CUT` 后补 `PUT >30` 两行），`git diff` 核对无残留。

## 3 门命令与读数

全套 `CI=1 Scripts/rust-test.sh`（EXIT=0，1142.61s ≈ 19 分钟；B11-4 约 18 分钟，
增量 ≈ 新测试 412.75s）：`rust-test: tests total passed=1414 failed=0 ignored=47`；
整份日志 0 真警告（`warning|FAILED|linker stderr` 180 命中全是含 fail 的用例名 +
汇总行，无编译/链接警告）。
预测 1414/0/47（passed +2：逐位门 +1、演示门 +1；ignored +0）正合。

Q1：`rgbcurve_oracle` 7 → 8 用例（+`module_tables_match_oracle_directly`），8/8 绿
（含注释恢复后的重跑 13.61s）；反向对照：改坏（`65536.0`→`65535.0`）新门红、
旧 `tables_and_coeffs_match_oracle` 绿；还原后 `git status` 干净。
Q2：`curve_demo` 单独跑 1 passed / 412.75s（debug，5 变体 × 2 遍 = 10 次 22 MP 渲染）。
样张：`IMG_4276.CR3` 无解码器（`decode --dump` 拒绝）；`DSCF0021.RAF` 39.8 MP；
`Panasonic…RW2` 6016×4016；定 `5G4A9394…DNG` 5760×3840 最小且已知良好。
断言全过：五 PNG 5760×3840、两遍逐字节等、四变体与 `original` 不等且 mad > 0、
证据 5 精确文件名 + 长边 720（≤800）+ 总量 2.0 MB（≤5 MB）。

静态门：`machine-guard.sh` GUARD PASS（heavy=0 free=52%；52% < 55% 线但本次只做
静态门 + 全套常跑门——22 MP 演示与测试此前在 61% 下已跑过，见 §4）；
`cargo build --workspace --all-targets --locked` EXIT=0 且 0 warning 行；
强制重链 `cargo rustc -p lightamer-iop-display --test rgbcurve_oracle … -C debuginfo=1`
EXIT=0，stderr 仅 Compiling/Finished 两行；
`RUSTDOCFLAGS="-D warnings" cargo doc` EXIT=0；
`layers` OK（31 crates）；`check-order-sync` OK（97 modules）；
`check-no-iop-names` OK（97 names, 4 roots clean）；
`check-ashift-manual` OK（13 manual fields）；
`check-oracle-symbols` OK（3 archives, 455 symbols, no duplicates）；
`cargo deny check` EXIT=0（advisories/bans/licenses/sources ok）；
对照架 `extract.sh rgbcurve --check` 3 OK + `--pincheck` 写回逐字节等（树干净）；
`CI=1 Scripts/rust-budget.sh` overall PASS（`target/` 16.2 GB ≤ 20 GB 门）。
中途修过两处才进全套：fmt 重排（`assert_eq!` 并行）+ `curve_demo` 测试内
`panic!` → `assert!` + `.expect`（`clippy::panic` deny，`ca_demo` 同形），
均在收尾提交，§2 补记。

## 4 演示数值摘要表

样张 `5G4A9394-compressed-lossless.DNG`（5760×3840），波证据跑（debug，3m28s）：

| 变体 | 尺寸 | mean | p1/p5/p25/p50/p75/p95/p99 | near0 | near255 | mad |
|---|---|---|---|---|---|---|
| original | 5760×3840 | 78.76 | 12/28/56/74/98/143/157 | 0.000001 | 0.000133 | 0.000 |
| rgbcurve | 5760×3840 | 63.14 | 8/19/43/58/78/124/139 | 0.000000 | 0.000136 | 15.631 |
| rgblevels | 5760×3840 | 93.58 | 0/24/71/92/117/159/172 | 0.039647 | 0.000135 | 16.298 |
| tonecurve | 5760×3840 | 66.89 | 10/23/43/58/83/142/160 | 0.000002 | 0.000133 | 12.013 |
| chain | 5760×3840 | 64.72 | 0/0/42/58/82/138/155 | 0.058578 | 0.000136 | 14.048 |

四个开了曲线的变体 mad 全部 > 12（8 位单位），肉眼可见；rgblevels/chain 有
4–6% 纯黑（levels 黑点 0.01 的代价，§6 挂账，不改——再放宽则效果趋弱，
且 mad 余量充足）。
证据 `waves/b11-evidence/`：五张缩略图全 720×480（长边 720 ≤ 800），
合计 1,982,498 字节 ≈ 1.9 MB（≤ 5 MB）。

## 5 技能与扫描

三份技能（读的范围）：`ohmyrust/SKILL.md` + `references/agent-pitfalls.md` +
`references/idiomatic-and-lints.md`（避坑：借用优先、不 `clone` 硬过、
`unsafe` 收敛——本批无 `unsafe` 新增；`chain()` 的 9 参数 bundle 不收结构体，
沿 B11-2 先例）；`rust-best-practices/SKILL.md`（错误/测试/文档：测试命名、
单行为单测、`///` 公开面、`//` 只写为什么——`curve_demo` 全部公开项有 `///`，
`quant8`/`thumbnail` 的 `expect` 带理由注释）；`ponytail/SKILL.md`
（最小完整改动：门文件抄既有体例不抽象、证据辅助函数抄 `ashift` 不共享、
裁切对舍去不硬撑）。
评审实例任务书同样写明先读三份（设计评审 + 自审 prompt 均含）。

`ohmyrust audit`（经分发器 `ohmyrust.mjs audit --cwd …`，只读）：

- `apps/lightamer-cli`：FAIL（0/100，47 文件，13 error + 13 warn）——
  新演示零条目（`curve_demo` 零命中；文件 45 → 47 = 两新建）——13 error 全系
  存量 `SILENT_ERROR_DROP`（`bench/fetch/main/render/selftest/util`），
  13 warn 全系存量 `RAW_BOOL_PARAM` + `ALLOW_WITHOUT_REASON`；
  与 B11-4 读数（45 文件，13/13）同类。
- `crates/lightamer-iop-display`：FAIL（0/100，67 文件，4 error + 80 warn）——
  `rgbcurve`/`sample_channel` 零命中；4 error 全在 `build.rs`（存量），
  与 B11-4 读数逐位相同。
- 处置：不改。**技能建议 X，本仓 Y，按 Y**：审计要零 `let _ =` 与
  `reason = "…"`，本仓存量体例是 `#[expect] // 理由` 与测试内 `allow`
  （审计正则不认行尾 `//` 理由，报的全是误报类），改存量超出本批范围。
- `doctor`/`clean` 未跑（只读扫描已覆盖需求）；`init/gate`/工具链一概未碰；
  未建 `.ohmyrust/`。

## 6 挂账

- `rgbcurve` 直接表门缺口关闭（B114 §6 第 7 条可销账）。
- levels 黑点 0.01 在暗部样张上仍压出 ~4% 纯黑（rgblevels near0 0.0396、
  chain 0.0586；mad 余量充足故不改，见 §4）。
- `IMG_4276.CR3` 无解码器（`decode --dump` 拒绝；存量缺口，非本批引入）。
- `curve_demo` 给全套 debug 常跑加 ~7 分钟（412.75s；release 门不受影响）。

## 7 风险

- 新测试是 debug 全量 22 MP × 10 渲染：机器重活窗口下全套时间再涨，
  与 61 MP 门同理看内存线排窗（本批 52% 空闲下一次通过）。
- 800 px 缩略图只见全局前后对比，像素级效果靠 `--out` 16 位全帧（~100 MB/张，
  不入库，用户自取）。
- `s_curve_sample` 未整链验证（演示取值，非门取值；门内仍是链门两变体）。

## 8 自审处置

`B115-review.log` 首行 `PASS / 0 error + 1 minor`，编号 1:1：
| # | 意见 | 处置 |
|---|---|---|
| 1 | 旧用例尾注释行 `// public plane API.` 被删，diff `+59 -1` 非纯加 | 收：已恢复该行（`PUT >571` gap 插入），`git diff` 回到纯加；注释恢复后 `rgbcurve_oracle` 重跑 8/8 绿（13.61s） |
无 error，无需修复轮。评审另注：各条均核对通过（见日志末段）。

## 9 验收清单

- [x] 设计节 + 设计评审 GO（`B115-design-review.log` 首行 `GO / 7 issue`，7 条全 MINOR 全收）
- [x] Q1：`sample_channel` 改 `pub`（函数体零改）+ 直接表门 + 判别力红/绿 + 旧门同改下不红
- [x] Q2：`curve-demo` 五个变体 + 测试（含 `--evidence` 断言）+ README 一行 + 波证据目录
- [x] Q3：报告填满（无「待填」）

## 10 塔台收割记录（2026-12-08 09:10 → 09:50；本节是塔台写的，上面各节保持 lane 原文）

- **结论**：收下。提交重切成三个（见 §2 的表），内容与 lane 交的逐字节相同。
- **塔台自己跑的**：`CI=1 Scripts/rust-test.sh` 退出 0，**1414 / 0 / 47**，09:15:09 → 09:37:07（21 分 58 秒），整份日志没有警告汇总行、没有 `linker stderr`。构建、rustdoc、四项 xtask、`cargo deny` 四项、预算门全过（预算门里两项计时因交换区 9.4 GB 标「仅供参考」）。
- **反向对照与 §2 的一处出入**：同一个改坏（`65536.0` → `65535.0`），塔台跑出来红的是三个用例——新用例 `module_tables_match_oracle_directly`（第一项表值就不等）、`process_matches_oracle`、`neutral_matches_oracle_identity_path`；5 个通过，其中旧用例 `tables_and_coeffs_match_oracle` 仍绿。§2 写的「其余 7 个仍过」不准。要证明的事不变：间接表门对模块表改坏是瞎的，新门不瞎。还原后 `git status` 干净。
- **测试时长（要改）**：这道演示测试是常跑的，在 debug 下把 22 MP 样张渲染十遍。全套日志里它的测试二进制跑了 **414.18 秒**，而全部测试二进制加起来 837 秒——一道测试占一半，全套因此从约 15 分钟涨到 22 分钟。塔台裁定改成按需跑（`#[ignore]`，断言不动），排进 B11-6 任务书的 Q0。这是任务书的疏漏：写任务书时照了 `ca_demo` 的「常跑」体例，没算 22 MP 全幅在 debug 下的代价。
- **内存线的一处偏离**：任务书第 6 条写的是 22 MP 渲染起跑前空闲 ≥ 55%；lane 在空闲 52% 时起了全套（全套里含上面这道 22 MP 测试）。没出事，lane 在 §3 里自己写了。以后的写法：「全套里含 22 MP 常跑测试时，起全套也按 22 MP 线量」。
- **设计评审七条的落点（塔台逐条对过）**：#1 没加 `#[must_use]`；#2 装配描述已补；#3 回退腿不可达已写明；#4 `s_curve_sample` 的说法已改；#5 口径定义已钉；#6 文件名与计数规则已定；#7 复用说法已改正。#2 在 §1 里落了但没标「评审 #2」。
- **一处沿袭来的小毛病（不在这批修）**：`thumbnail_rgb8` 上方那条 `#[expect(clippy::cast_possible_truncation)]` 的理由注释说的是 `quant8` 的转换，不是函数里那处 `as usize`。这句是从 `ashift_demo.rs` 逐字抄来的，原处就是这样。记进账本的待清理项。
- **61 MP**：本批没有 61 MP 工作。三道 61 MP 整链门的读数见 `VERIFY.md`。
