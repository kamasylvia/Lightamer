# B11-6 报告：曲线联动臂两个单像素离群的定位与机制判定（补遗，不改数学）

> 结论头：两离群点皆属 **(a)**——联动臂在黑场阈上的上游亚 LSB 差放大（rgblevels-var 为 `lum<=min` 硬 clip＋LUT 下标截断复合格子的悬崖，1 工作 LSB 翻转 14.3↔0；chain 为同表陡峭区增益约 10×）。模块与对照架在真输入上逐位一致（**(b) 排除**，双配置六组全等）；(c) 不可单独证实（挂账候选）。212/284 LSB = 0.32%/0.43% 满量程，单像素，真实照片不可见。不改任何模块数学。
>
> lane 起点：2026-12-08 09:57:53（`B116-omp.log` 首行），HEAD `66e20e7d`（Q0 已提交）。

## 1 设计（先行；Q0–Q5；评审 GO 后实现）

实读：`waves/B114-REPORT.md` §3（读数表）；`apps/lightamer-cli/tests/{rgblevels_gate,curves_chain_gate}.rs` 全文（变体取值、探针 `ProbeRequest` 形态、`run_baseline` argv、`write_drop_xmp`）；
`apps/lightamer-cli/src/{cmp.rs,main.rs:50-55/84-139/215-261/644-666}`（`Options`/`compare_images`/`format_stats`/`Args`/`cmd_cmp`）；
`crates/lightamer-oracle/src/lib.rs:7770-8204`（三 `probe_*_process` 签名）；
`crates/lightamer-iop-display/tests/{rgblevels,rgbcurve,tonecurve}_oracle.rs`（`commit_of`/`render_of`/`process_matches_oracle` 体例）；
`waves/B102-REPORT.md` §11（B10-2 离群先例：保留两边出图逐像素比 + 读上游片段给机制）。

红线 3 对账（任务书原文）：“**不动的文件**：三个模块的数学（`crates/lightamer-iop-display/src/modules/{rgbcurve,rgblevels,tonecurve}/` 下的实现）、`crates/lightamer-color`、对照架 `crates/lightamer-oracle`、管线 / 引擎 / 注册表 / 历史 crate、`Cargo.lock`（**零新增依赖**）、已有的门与 golden、`Scripts/` 下的一切、`.work/gsd/phases/rust-core/waves/VERIFY.md`、`PLAN-*.md`。**例外只有两处**：①`apps/lightamer-cli/src/cmp.rs` 与 `main.rs` 里 `cmp` 的选项解析（见 Q1）；②`apps/lightamer-cli/tests/curve_demo.rs` 里那个 `#[test]` 上加 `#[ignore]`、`apps/lightamer-cli/README.md` 里 `curve-demo` 那一行（见 Q0）——只许动这两处，别的一个字符不改。”对账：Q0 = 例外②（已提交 `66e20e7d`，断言零动）；Q1 = 例外①（只加两个开关的解析 + 打印，不碰既有统计路径）；Q2–Q4 = 只读分析（临时产物全在 `/tmp/b116-*`，临时分析测试跑完即删，不进仓库）。

### Q0（已做，先行提交 `66e20e7d`）

`curve_demo.rs:79` 加 `#[ignore = "..."]`（理由含手动重跑命令），README `curve-demo` 行尾补同一命令。用例断言零动。不跑该用例验证（全套里已被忽略，塔台收割时手动跑）。

### Q1 `cmp --worst N` + `--radius R`（例外①的全部内容）

- `Options` 加两字段：`worst: Option<usize>`（`None` = 关），`radius: Option<u32>`（`None` = 关）。`Default` 下两者皆 `None`。
- 不碰既有路径：`compare_images` 与 `format_stats` 一字不动；无开关时 `cmd_cmp` 输出逐字节不变（门与脚本在用，靠 `format_stats` 单测 + 全套回归钉）。
- 新逻辑全在新增函数里（`cmp.rs` 内，借 `ponytail` 最小面）：
- `pub struct WorstSample { x: u32, y: u32, c: u8, a: u16, b: u16, diff: u16, serial: u64 }`（`Clone, Copy, Debug`，字段全 `pub`；`serial` = `(y*width+x)*channels+c` 行主序，只参序不打印）＋手写 `impl Ord/PartialOrd/Eq/PartialEq` 按 `(diff, serial)` 排。定稿（收复评 M-1）：堆元素即 `Reverse<WorstSample>`，满 N 弹最小，终排 `(diff 降序，serial 升序)`。
  - `pub fn worst_samples(a: &Image, b: &Image, mirror_x_b: bool, n: usize) -> Result<Vec<WorstSample>, Error>`：几何校验与 `compare_images` 同式（mismatch 同错）；`n == 0` 返回空；全样本一遍，上界堆 `BinaryHeap<Reverse<WorstSample>>` 只留 N 个，内存 O(N)（22 MP×3=6630 万采样不落全表）；输出按 `diff` 降序、`serial` 升序。`mirror_x_b` 为真时 B 侧取 `(w-1-x)`（与 `compare_images` 同式），报告的 `(x,y)` 为 A 侧坐标，打印行注明 B 侧镜像。
  - `pub fn neighborhood(a: &Image, b: &Image, mirror_x_b: bool, x: u32, y: u32, radius: u32) -> Vec<NeighRow>`？——不设新类型：直接 `pub fn format_neighborhood(a, b, mirror, x, y, radius) -> String`，`(2R+1)^2` 窗裁画幅边，每行 `"(x,y) A=[r,g,b] B=[r,g,b]"`（通道数按图像实际，灰度即 1/2 通道原样）；R 用 `u64` 算窗宽防溢出，窗恒裁边故大 R 只是多打边行。
- `main.rs`：HELP `cmp` 行尾加 `[--worst N] [--radius R]`；`check_only` 名单加两开关；解析走 `cmp::parse_worst_count`/`cmp::parse_radius`（`pub`，返 `Result<_, String>`，包 `Failure::Usage`；定稿收复评 M-2）。`cmd_cmp` 先解析两开关（注释钉死：先解析后读图）→ 既有 `compare`＋`format_stats`＋gates 原样 → 仅当开关在场才追加输出节（`worst N` 节＋`radius` 节只包名单首行；`--radius` 无 `--worst` 即 `Usage`，收复评 M-3）。
- 单测（既有 `cmp.rs` 的 `tests` 模内追加 7 例，不新建目标、不加依赖；清单见 rev2 M-4 定稿；M-5 字面量见下）。
  - 既有五用例一行不动（无开关输出不变的回归网）。

### Q2 定位（只读重跑，不进仓库）

- 按门内同一套参数与 argv 重出两变体两边图（release 探针经 `develop-probe` CLI 体例：`with_gamma=false`，`rgblevels` 串 `LINK;0.05,0.45,0.95;1`、chain 三串见 B114 §Q4 CLI 串；基线经门内 `run_baseline` 同 argv + 隔离目录 + prefs 前后导出比对；`--threads 1`；16 位 PNG）。
- 变体一：`rgblevels` linked-luminance（autoscale 0 / preserve 1 / 三通道 `[0.05,0.45,0.95]`）。
- 变体二：chain typical（`rgbcurve` 独立 + `rgblevels` 联动 + 亮度 + `tonecurve` RGB 联动，取值见 `curves_chain_gate.rs:79-166`）。
- 图留 `/tmp/b116-<变体>/` 直到分析完；`cmp --worst 20 --radius 3`。每变体给出：离群点坐标、两边 16 位值、邻域；超容差（257 LSB）采样总数、是否相邻成簇、画幅位置（贴边/纯黑/高光/饱和色）。

### Q3 机制（三种结论判一种；判 (b) 即停，按红线 4 报告）

- 输入取点（沿 B10-2 先例 + `write_drop_xmp` 思想）：
  - rgblevels 变体：我方探针去该模块（`--rgblevels` 缺席，其余与门同）出图取点 = 模块输入上游值；基线 XMP 去该 entry（`emit_xmp` 只带空集——`write_variant_xmp` 的 entries 向量子集，`emit_xmp(sample.file, &[])` 是否合法实现时先以单测体量验，不合法则手写最小 XMP，串以门内为准）出图取同点。
  - chain typical：去 `rgblevels` 一件（探针留 rgbcurve+tonecurve；基线留另两 entry = `write_drop_xmp(drop=1)` 的门内现成写法，临时分析测试里照抄）。
- 判定矩阵（同一份输入喂模块 `process` 与对照架 `probe_*_process`，`render_of`/`commit_of` 体例照抄 `rgblevels_oracle.rs:93-155`，commit 参数与变体逐字同）：
  - 先跑既有 `process_matches_oracle` 三模块常跑用例（模块 == 对照架在合成输入上已钉）；再把 Q2 取到的上游值（含基线侧上游值，两份都喂）分别喂两边，`to_bits` 逐位比。
  - (a) 两边逐位同 + 输出差 ≈ 实测 212/284 → 上游微小差被联动臂放大（preserve 臂亮度趋零比值奇异点嫌疑，数量级在 Q3 算：输入差 δ LSB → 输出差 Δ LSB，放大倍数 Δ/δ，进报告）。
  - (b) 同输入两边不同 → 转写出入：停，不改模块，记复现命令/坐标/两边值。
  - (c) 对照架 == 基线二进制在同输入不同 → 编译选项差（对照架关乘加融合 vs 基线默认优化，B10-2 同款）。
- 精度声明：取到的上游值来自 16 位量化图（1 LSB = 1/65535），输入差 < 0.5 LSB 不可见；若量化噪声与 δ 同量级，结论写「量化地板限制 + 方向性证据」，不硬判。浮点中间值直取（探针链上取某节点输出）若只改几行则做，否则记「成本大未做 + 理由」。

### rev2 修订（对照初评 `B116-design-review.log` NO-GO / 15，全收；原文节不动，歧义以本节为准）

#### [ERROR-1] Q3 profile 对：喂值用探针链真实 commit 的 work/profile

- 探针链真实 work profile 已核（只读）：`develop_probe` 传 `colorin` 空 `Map`（`develop_probe.rs:179`）→ 默认 `type_work = TYPE_LIN_REC2020 = 4`（`colorin/mod.rs:499`）→ `resolve_work_profile` 发布 `WorkProfile::Builtin(4)`（`:428-459`）。oracle 侧配对 = oracle 测试同款 `linear` helper（与 `Builtin(4)` 配对的 `to_curve_profile(&linear_info())`，`rgblevels_oracle.rs:250-273` 同形，拷入临时分析测试）。
- 可执行：临时分析测试对喂入的每个上游值跑**两组配置**——`(WorkProfile::None, None)` 与 `(Builtin(4), linear_profile)`，模块 `process`（`commit_of`/`render_of` 照抄 `rgblevels_oracle.rs:93-155`，commit 参数与变体逐字同）对 `probe_rgblevels_process` 同配置；两组皆 `to_bits` 逐位比。两组全等 → profile 不可能是该像素判据的分叉源；任一组不等 → 按红线 4 停（见 M-11）。
- 支撑论证（非判据）：profile 错配是系统性偏差（全幅 mean 抬升），不是单像素 212 LSB 形态；`process_matches_oracle` 已对本变体形（autoscale 0 / preserve 1 / 全 norm 0..6+99）逐位钉死。

#### [ERROR-2] (c) 降为排除性推断＋挂账，不进判定矩阵

- (c)（对照架 vs 基线二进制 = 编译选项差）**不可单独证实**：`darktable-cli` 只吃 RAW＋XMP（`run_baseline` 体例），喂不进合成小 tile，也喂不进“取到的上游值”；无重编基线的路径，FMA 开关无可执行对照。
- 判定矩阵只并列 (a)/(b)。若 (a) 成立，上游差的来源记「本 lane 未定」，(c)（乘加融合/数学库形态差，B10-2 同款）记挂账为候选解释，不做肯定断言。

> 复评修订（GO 后定稿）：堆元素 = `Reverse<WorstSample>`，`WorstSample` 手写 `impl Ord` 按 `(diff, serial)` 排（`a/b/x/y/c` 只回显不参序）；满 N 弹最小；终排 `(diff 降序，serial 升序)`；单遍取 `a/b`，无二遍回查（收复评 M-1）。

- `serial` = 行主序线性号（序号 = `(y*width+x)*channels+c`）；`mirror_x_b` 为真时 `serial` 仍按 A 侧坐标编（B 侧回查用镜像 `x`），打印行注 `B mirrored`；内存 O(N)。

> 复评修订（GO 后定稿，收复评 M-2）：不新建 `tests/cmp_flags.rs`（落在例外两处之外）。`parse_worst_count`/`parse_radius` 移入 `cmp.rs`（`pub`，返 `Result<_, String>`；`main.rs` 包成 `Failure::Usage`），cap 拒绝由 `cmp.rs` 模内单测直断；`--radius` 单独出现（无 `--worst`）亦 `Failure::Usage`（收复评 M-3，一行检查，无新单测）；`cmd_cmp` 先解析后读图的顺序用注释钉死（落点与 rev2 M-4 初稿差异见 §4/§6）。

- `cmp::parse_worst_count("--worst", v)`：非整数/超 1000 → `Err`（`main.rs` 包 `Failure::Usage`）；`cmp::parse_radius("--radius", v)`：非整数/超 64 → `Err`；`--worst 0` 合法；`--radius` 无 `--worst` → `Failure::Usage`。命名与拒 0 的 `parse_count` 拉开，注释写明语义不同。单测在 `cmp.rs` 模内直断 `Err`/值。

#### [MINOR-3] `--radius` 上限 64

> 定稿：上限与解析见上条 `cmp::parse_*` 一行；落点见复评 M-2 定稿（模内直断，无二进制级测试）。

#### [MINOR-4] 单测（定稿：全在 `cmp.rs` 模内，共 7 例；收复评 M-2/M-3/附带观察）

- `worst_returns_top_n_sorted`（手算差表，断 top1 坐标三通道值/diff＋并列序号升序）；`neighborhood_clips_at_edges`（角点 R=3 行列数＋中心 R=1 九行，两边值逐项）；`worst_section_empty_exact_literal`（`format_worst_section(&[], 0)` 与下述字面量逐字节等）；`mirror_worst_matches_unmirrored`（翻转语料＋`mirror=true` 对齐后趋零，按既有 `mirror_x_compares_flipped` 范式；收复评附带观察）；`worst_geometry_mismatch_is_error`（宽高/通道/bit_depth 任一不同 → `Err`）；`worst_count_rejects_over_cap`（`parse_worst_count("--worst","1001")` 为 `Err`，`"20"` 得 `20`，`"0"` 得 `0`）；`radius_rejects_over_cap`（`parse_radius("--radius","65")` 为 `Err`，`"3"` 得 `3`）。既有五用例一行不动。

#### [MINOR-5] 节字面量钉死（定稿；收复评 M-3）

- 无开关时输出逐字节不变（`format_stats`＋`cmp: gates PASS` 原样）。`--worst N` 追加节字面量（`format_worst_section` 整节返回，含尾换行）：
- ```text
  worst requested=20 reported=3
  x,y,ch,a,b,diff
  12,345,1,1000,1212,212
  ```
- `--worst 0` 打：
- ```text
  worst requested=0 reported=0
  x,y,ch,a,b,diff
  ```
- （零数据行）。`--radius R` 仅当 worst 名单非空才打邻域节（取名单首行），字面量：
- ```text
  neighborhood x=12 y=345 r=3
  (x,y) A=[r g b] B=[r g b]
  …
  ```
- 行内通道值按图像实际通道数空格分隔（alpha 同口径，见 M-13）；名单空（`--worst 0` 或 `--worst` 缺席但 `--radius` 在场不允许——后者直接 `Failure::Usage`，收复评 M-3）时打 `neighborhood: none (empty worst list)` 一行。单测断 `format_worst_section(&[], 0)` 逐字节等（M-4）。Q1 新增函数清单：`WorstSample`＋`Ord`、`worst_samples`、`format_worst_section`、`format_neighborhood`、`parse_worst_count`、`parse_radius`（收复评附带观察）。

#### [MINOR-6] Q2 首步：CLI 串↔typed 等价校验＋逐字串

- Q2 第 0 步（先于基线）：同一变体探针跑两遍——typed `ProbeRequest`（`develop_probe::run`，参数照抄门内 `run_pixel_variant`）与 CLI 二进制串跑——两 PNG 逐字节等，不等即停。逐字串：rgblevels 变体 `--rgblevels LINK;0.05,0.45,0.95;1`；chain typical 三串 `rgbcurve` = `0:0,0.35:0.28,1:1;0.05:0.02,0.5:0.6,0.95:0.9;0:0,0.6:0.45,1:1;0,1,2;1;2`、`rgblevels` = `LINK;0.05,0.45,0.95;1`、`tonecurve` = `0:0,0.35:0.28,0.7:0.72,1:1;0:0,0.5:0.5,1:1;0:0,0.5:0.5,1:1;2,2,2;3;1;3`（B114-Q4 串；`parse_rgblevels` 的 LINK→autoscale 0 语义（`main.rs:787`）与门 typed 一致）。
- 基线侧无新解析层（同一 `emit_xmp`＋同一 typed 结构；`write_variant_xmp`/`write_drop_xmp` 写法照抄门内），不单设校验，理由记报告。

#### [MINOR-7] worst 坐标系：best 偏移帧

- 临时分析测试内含 throwaway 九偏移 best 搜索（`dx,dy ∈ {-1,0,1}`，`best = mean 最低、并列位移最小`，门内 `best_alignment` 同规则；~30 行，跑完即删）：`worst` dump 在 best 偏移帧下做；记录 best offset、coverage（≥0.99 门沿门内）、落盘 PNG sha256（B114-Q3 先例）。

#### [MINOR-8] `--with-lens` 缺席

- Q2 探针 CLI 不带 `--with-lens`（off；`args.present` 缺席即 false，与门内 `with_lens:false` 同）。

#### [MINOR-9] 空集 XMP 的有效性门

- `emit_xmp(&[])` 即 `history_end="0"` 空 history（`xmp.rs:674`），结构合法；基线接受性以 `run_baseline` 现有两断言（`success`＋无 `can't open XMP`）为有效门。若拒收，fallback 手写 XMP 约束：除 entries/`history_end` 外与门内单 entry 输出同模板（`num` 从 0 连号），同过有效门；两种走法的 XMP 路径与断言结果进报告。

#### [MINOR-10] chain 阴性继续梯：k=0,1,2 上游取点

- `piece k` = 链含前 k 个模块（k=0：colorin→colorout 直通 = rgbcurve 上游；k=1：仅 rgbcurve = rgblevels 上游，即 `write_drop_xmp(drop=1)` 现成写法；k=2：rgbcurve+rgblevels = tonecurve 上游）。探针侧去后件模块，基线侧 XMP 留前 k 个 entry。
- “~0”定义（收复评 M-4）：门内 four gates 在 best 偏移下 PASS（或 max≤1 LSB）。梯序：k=1 先行；满足 ~0 则上爬 k=2，再下探 k=0；三件全 ~0 而终链差仍 284 → 停＋报告（配置分叉嫌疑，挂账）。

#### [MINOR-11] (b) 截断完成定义＋红线 4 原文

- 红线 4 原文（任务书 §0.4）：“**查出模块与对照架不一致时不许改模块、不许改门**：停在干净提交点，把复现命令、像素坐标、两边数值写进报告。修不修由塔台定。”
- (b) 路径的完成定义：Q3 放大倍数项豁免、Q4 不做；报告 §2/§3 必须含：复现命令（含 CLI 串与基线 argv）、离群坐标、两边 16 位值、临时测试已删＋工作树干净的核对；提交停在 Q1 提交之后（干净点），本报告与评审日志照常收尾。

#### [MINOR-12] 浮点中间值只读面

- 仅限探针面只读取值或临时测试面（跑完即删）；凡需改红线 3 不动文件（管线/引擎/注册表/history 等）即记「成本大未做＋理由」，不做。

#### [MINOR-13] alpha 与 `compare_images` 同口径

- worst 排名含全部通道采样（含 alpha，与 `compare_images` 行 254-278 同）；邻域打印行按实际通道数（灰 1/灰+alpha 2/RGB 3/RGBA 4），模板 `(x,y) A=[v0 v1 …] B=[v0 v1 …]`（值空格分隔）。
### Q4 61 MP（`7RM5-LosslessCompressedLarge.ARW`）

- 同两变体只做 Q2 定位；内存线（空闲 ≥55% 且 swap 已用 <8.5 GB）起跑前当场量，不满足记「未跑 + 读数」，不循环等、不杀进程。Q3 若已在 22 MP 成立，61 MP 不重做机制。61MP 读数注明“无门内同臂对照，仅定位用”（门内 61MP 只跑 independent 臂；收复评 M-5）。

### Q5 报告（本文件续写）

结论头；设计（本节 + 「评审意见 → 处置」表）；改动；Q2 两表；Q3 证据与放大倍数；Q4 读数/未跑；技能与扫描；挂账；风险；自审处置；验收清单。无「待填」。

## 2 改动

| 提交 | 主题 | 文件 |
|---|---|---|
| `66e20e7d` | Q0：curve-demo 按需跑 | `apps/lightamer-cli/tests/curve_demo.rs`（`#[ignore]` 一行）、`apps/lightamer-cli/README.md`（curve-demo 行尾补重跑命令） |
| `1600d0f1` | Q1：cmp worst/radius | `apps/lightamer-cli/src/cmp.rs`（consts 2、parse 2、WorstSample＋Ord、worst_samples、format 2、单测 7）、`apps/lightamer-cli/src/main.rs`（HELP 行、check_only 名单、解析＋输出节） |
| `922bf179` | Q1 自审 3 minor 修补 | `apps/lightamer-cli/src/cmp.rs`（saturating_add、前置契约 doc、channels 错配断言；行为零改） |
| （本提交） | 报告＋三份评审日志 | `B116-REPORT.md`、`B116-design-review.log`、`B116-design-review-2.log`、`B116-review.log` |
Q1 实现与 reviewed 设计的差异（均收复评意见，行为等价、面更小）：
- `Options` 未加字段（避免触碰红线外 `lens_demo.rs`/`selftest.rs` 的既有初始化）：`--worst`/`--radius` 为 `cmd_cmp` 局部变量；`compare_images`/`format_stats` 签名零动。
- `parse_worst_count`/`parse_radius` 落在 `cmp.rs`（`pub`，返 `Result<_, String>`），cap 拒绝由模内单测直断；不新建 `tests/cmp_flags.rs`（例外①内收敛）。
- 堆元素 `Reverse<WorstSample>`＋手写 `Ord` 按 `(diff, serial)`。
- `--radius` 无 `--worst` 即 `Failure::Usage`；`--worst 0` 打空节。

## 3 门命令与读数

### Q2 定位

重跑体例：release 探针 CLI 串（§1 M-6 逐字串）＋门内 `run_baseline` 同 argv（隔离目录/prefs 前后导出逐字节等＋无 `can't open XMP`）；Q2 第 0 步 typed/CLI 双遍探针逐字节等（throwaway `b116_tmp::b116_step0_and_xmp`，删前绿）；基线 XMP 经门内同 `emit_xmp`（空集 `history_end="0"` 一次过基线双断言，无需手写 fallback）。

`cmp --worst 20 --radius 3`（best 偏移帧；两门刚复跑确认 best 均为 `(0,0)`、coverage 均为 `1.0`）：

| 变体 | mean LSB | max | in_tol | beyond 采样/像素 | top-1 |
|---|---|---|---|---|---|
| rgblevels linked-luminance | 0.0040 | 212 | 1.0 | 0 / 0（212 < 257 容差） | (1237, 3807, ch0, A=212, B=0, 212)；同像素 ch1 (149, 0, 149) |
| chain typical | 0.0060 | 284 | 0.99999998 | 1 / 1（即 top-1 ch0 超 257） | (2252, 2202, ch0, A=1264, B=980, 284)；同像素 ch1 (386, 299, 87) |

- rgblevels top-20 坐标散布全幅（(1237,3807)×2 通道、(941,834)×2 通道，其余 16 个各一；次大 164 LSB）；无空间相邻簇（同像素多通道除外）。位置：(1237,3807) 处 y=3807/3840（底边上 33 行），邻域除 (1237,3806)=[4239,3173,1613] 两边相等外全黑；离群点 ours [212,149,70] vs dt [0,0,0]。
- chain top-20 同样散布（(2252,2202)×2、(5326,490)×2、(161,2385)×2，其余各一；次大 204 LSB）。位置：(2252,2202) 处黑底亮簇边缘（7×7 邻域逐点：该点 ours [1264,386,30] vs dt [980,299,24]，邻点两边逐像素等）。
- 落盘 PNG sha256：ours-rgblevels `a30faec4…438e8` / dt-rgblevels `22459878…32e5` / ours-chain `b83f51dc…6bc35` / dt-chain `484a1120…03c202`（全幅，删盘前记录）。
- 两道门复跑（release，`--test-threads=1`，输出不接 head）：rgblevels linked-luminance best=(0,0) mean=0.003996 max=212 p99=0 in_tol=1.0 coverage=1.0；chain typical best=(0,0) mean=0.005957 max=284 in_tol=0.999999985 coverage=1.0（mixed best=(0,0) max=41）。与 B114 读数逐位同。

### Q3 机制：两点皆 (a)，(b) 排除，(c) 不可单独证实（挂账候选）

- 上游（throwaway 探针链 tap，与 CLI 逐字节对齐验证过：B116_FULL 全链 tap 量化值 == CLI PNG 值 [212,149,70]）：
  - rgblevels 变体模块真输入（colorin 输出平面）：[0.058525175, 0.048172157, 0.025210481]；dt 侧真输入不可直接取（基线二进制内部），界：显示域上游 PNG 在该点两边相等 [18818,15747,10569]，故工作域输入差为 colorout 局部分辨率量级（亚显示-LSB）。
  - chain 变体模块真输入（rgbcurve 输出平面）：ours [0.082473755, 0.039611816, 0.0073394775]；dt 侧界：k1 上游 PNG 差 (2,6,1) 显示 LSB。
- 同输入喂模块 `process` 与对照架 `probe_rgblevels_process`（1×1，`commit_of`/`render_of` 照抄门内体例；双配置 `(None,None)`＋`(Builtin(4),linear)`；后者 = 探针链真实 commit，colorin 空 Map→默认 `TYPE_LIN_REC2020=4`）：
  - rgblevels-var 真输入：两配置下模块与对照架逐位相同（linear：[0.00021828717,…] bits `3964e404,…` 两边全等；none：[0,…] 两边全等）。**(b) 排除：同一份输入两边逐位一致。**
  - chain-ours 真输入：linear 下 [0.0013854195,…] bits `3ab596f7,…` 两边全等；none 下 [0,…] 两边全等（profile 换向的系统性位移，单像素门不受扰）。**(b) 排除。**
- 增益扫（linear 配置，真输入 ±k 工作 LSB，k∈{-4,-2,-1,0,1,2,4}；模块与对照架全程逐位同，只列模块）：
  - rgblevels-var（ch0 输出 LSB）：k=-4/-2/-1 → 0.0；k=0 → 14.31；k=+1 → 24.47；k=+2 → 33.49；k=+4 → 49.73。**1 个工作 LSB（1/65535）翻转输出 14.3↔0**：悬崖。
  - chain（ch0）：-4→34.44；-2→69.99；-1→80.59；0→90.79；+1→100.67；+2→110.27；+4→128.77。增益约 10 工作 LSB/工作 LSB，光滑陡区。
- 机制（上游逐字片段 `rgblevels.c:1300-1366` 联动臂）：`lum = dt_rgb_norm(in, preserve=1 luminance, work_profile)`；`lum <= min_level(0.05)` → 写零（逐字 `else copy zero`）；否则 `percentage=(lum-min)*mult`，`curve_lum = lut[CLAMP((int)(percentage*0x10000),0,0xffff)]`，`ratio = curve_lum/lum`，`out = ratio*in`。复合格子：①硬 clip（lum 阈）；②LUT 下标截断到 0 则 `lut[0]=0^γ=0` → ratio 0 → 全零。真输入的 lum 恰落在阈上（ours 侧 index≥1 → 14.3；dt 侧亚 LSB 之差落阈下 → 精确 0）。chain 点落在同表的陡峭（非 trapdoor）区，输入小差 ×10 倍增益 → 284。
- (c)：commit 表逐位钉（既有 `tables_match_oracle`）＋process 逐位同（本 lane 双配置六组全等）→ 表值 1-ULP 级差异至多挪输出约 1e-3 LSB，解释不了“精确 0 vs 14”；精确 0 只能来自输入侧阈值（clip/index-0），故差源在输入侧亚 LSB 浮点噪声。噪声的终极来源（上游 FMA/数学库形态差，B10-2 同款）本 lane 不可单独证实 → 挂账候选，不做肯定断言（收 E-2）。
- 放大倍数：rgblevels-var 约 14 工作 LSB/工作 LSB（阈上；显示域 212 LSB/亚 LSB）；chain 约 10 工作 LSB/工作 LSB（284 显示 LSB ↔ 上游显示 (2,6,1) LSB 量级一致）。可见性：212/65535=0.32%，284/65535=0.43% 满量程；8-bit 不足 1 个 code value；单像素 → 真实照片不可见。
- 精度声明：喂入值为探针链 tap 的真浮点（无 16-bit 量化损失）；dt 侧真输入以上游显示 PNG 相等/差 (2,6,1) 为界；浮点中间值直取走探针面只读＋临时测试（均已删），未动红线文件。M-10 阴性梯止于 k=1（两件皆阳性，无需上爬）。

### Q4 61MP：未跑

起跑前当场量（10:55）：`memory_pressure` 空闲 52%（线 ≥55%），`sysctl vm.swapusage` 已用 9175MB（线 <8.5GB）。两项皆红 → 未跑，不循环等。引用注记：门内 61MP 只跑 independent 臂，本两变体（linked/typical）无门内同臂对照，仅定位用（收复评 M-5）。

## 4 评审意见 → 处置

初评 `B116-design-review.log` 首行 `NO-GO / 15 issue`（2 ERROR + 13 MINOR），逐条 1:1（§1 rev2 全收）：

| # | 意见 | 处置（落点） |
|---|---|---|
| E-1 | Q3 profile 对未定，联动臂判据可被污染 | 收：rev2 双配置逐位比＋取数链引用（§1 rev2 E-1） |
| E-2 | (c) 无可执行步骤，进不了判定矩阵 | 收：(c) 降挂账，矩阵只判 (a)/(b)（§1 rev2 E-2） |
| M-1 | 堆元素只存 key，恢复路径未写 | 收（有修正，见复评 M-1）：堆元素改为 `Reverse<WorstSample>`＋显式 `Ord`，单遍取值（§1 rev2 M-1＋本节复评表） |
| M-2 | `--worst` 无上界 | 收：上限 1000，超限 `Usage`（§1 rev2 M-2；落点由复评 M-2 修订，见下） |
| M-3 | `--radius` 无上界 | 收：上限 64，超限 `Usage`（§1 rev2 M-3） |
| M-4 | 单测漏 mirror＋几何错 | 收：src 5 例＋新建 `tests/cmp_flags.rs` 二进制级 2 例（§1 rev2 M-4；落点由复评 M-2 修订） |
| M-5 | `--worst 0` 节头字面量未钉 | 收：三节字面量钉死＋`format_worst_section(&[], 0)` 逐字节断（§1 rev2 M-5） |
| M-6 | Q2 CLI 串↔typed 等价无校验 | 收：Q2 第 0 步双遍探针逐字节＋逐字串（§1 rev2 M-6） |
| M-7 | worst 坐标系未定 | 收：throwaway 九偏移 best 搜索＋best 帧 dump＋coverage＋sha256（§1 rev2 M-7） |
| M-8 | 漏 `--with-lens` 显式 | 收：一行（§1 rev2 M-8） |
| M-9 | 空集 XMP 有效性无约束 | 收：`emit_xmp(&[])`＋`run_baseline` 双断言有效门＋手写 fallback 约束（§1 rev2 M-9） |
| M-10 | chain 阴性无继续路径 | 收：k=0,1,2 上游梯（§1 rev2 M-10；“~0”定义由复评 M-4 修订） |
| M-11 | (b) 截断无完成定义＋红线 4 未引原文 | 收：截断定义＋红线 4 原文具文（§1 rev2 M-11） |
| M-12 | 中间值直取未限红线面 | 收：限探针面/临时测试面（§1 rev2 M-12） |
| M-13 | alpha 语义未定 | 收：与 `compare_images` 同口径＋按实际通道数打印（§1 rev2 M-13） |

复评 `B116-design-review-2.log` 首行 `GO / 5 issue`（全 MINOR），逐条 1:1：

| # | 意见 | 处置 |
|---|---|---|
| 1 | rev2 M-1 堆类型字面写错：含 `WorstSample` 的元组仍需 `Ord`，与“序只看首元”矛盾 | 收：实现改为堆元素 `Reverse<WorstSample>`＋`WorstSample` 手写 `impl Ord` 按 `(diff, serial)` 排；满 N 弹最小，终排 `(diff 降序，serial 升序)`；单遍取 `a/b` 值，无二遍回查 |
| 2 | 新建 `tests/cmp_flags.rs` 落在任务书引用例外两处之外，需塔台补豁免；否则 cap 断言并入 `cmp.rs` 模内 | 收后者（免豁免）：`parse_worst_count`/`parse_radius` 移入 `cmp.rs`（`pub`，返 `Result<_, String>`，`main.rs` 包 `Failure::Usage`），cap 拒绝改由 `cmp.rs` 模内单测直断；`cmd_cmp` 先解析后读图的顺序用注释钉死；不新建测试文件（与 rev2 M-4 的落点差异见 §6 挂账） |
| 3 | `--radius` 单独出现（无 `--worst`）行为未定义 | 收：`cmd_cmp` 加一行——`--radius` 在场而 `--worst` 缺席即 `Failure::Usage`；字面量节定义追加该句；无新单测（评审明示可免） |
| 4 | M-10 “~0”无数值定义 | 收：定义“~0 ＝门内 four gates 在 best 偏移下 PASS（或 max≤1 LSB）”，Q3 与 §9 同式 |
| 5 | Q4 漏“无门内同臂对照”注记 | 收：Q4 与 §9 验收清单加“61MP 读数注明‘无门内同臂对照，仅定位用’” |

复评附带观察（不计数）：M-4 镜面例措辞按既有 `mirror_x_compares_flipped` 范式走（翻转＋mirror 对齐后趋零）；`format_worst_section` 回列 Q1 函数清单；初评 4 条附带观察其余三条已闭（§5 冲突行双记、三组串等价、sha256 入 M-7）；M-11 红线 4 原文与任务书逐字一致请塔台自对（本 lane 禁读任务书）。

日志传输注记：两份评审日志经 omp 落盘时混入 NEL（0x85）字节，`B116-design-review.log` 曾因此非 UTF-8。本 lane 只做编码层修复：0x85→换行（换行意图位）与 CJK 内 0x85 还原（UTF-8 结构规则：换行符绝不紧跟前导字节）；`B116-design-review.log` 有一处传输掉字节（“。/即探针链…”的即掉前导 E5，残留 8D B3），按字节残留＋文义补“即”字；复评日志有一处单字节 0xBA 残留（前后文“[?]目标”；MINOR-2 正文可读、实质不受影响），以 U+FFFD 标出。评审文字内容一字未改。

## 5 技能与扫描

- 三份技能：`ohmyrust/SKILL.md` + `references/agent-pitfalls.md` + `references/idiomatic-and-lints.md`（本 lane 只取知识与只读扫描；`init/new/clean --apply/gate` 不跑；工具链与默认 crate 栈不装；`Cargo.lock` 不动）；`rust-best-practices/SKILL.md`（`&[T]` 参数、`?` 传播、`#[expect]` 带理由、单测命名）；`ponytail/SKILL.md`（full：最小完整面，`worst` 独立遍 + 输出追加节，不碰既有统计路径）。
- `node /Users/kamasylvia/.agents/skills/ohmyrust/scripts/ohmyrust.mjs audit --cwd apps/lightamer-cli`（分发器调用）：FAIL（score 0/100，48 文件，13 error＋13 warning）——逐条核对：`SILENT_ERROR_DROP`（bench/fetch/main-515系/render/selftest/util 的 `let _ = flush` 等）、`RAW_BOOL_PARAM`、`ALLOW_WITHOUT_REASON`（门文件）**全部落在本次未动的行**；`cmp.rs` 与本次 main.rs 改动行（243–295）零命中。不改的理由：非本主题、跨多 lane 的既有形态，动即扩面（B11-4 同口径：本仓按该口径接近 0 分，主因约定不匹配）。`doctor`/`clean` 不带 `--apply` 未跑（本 lane 无新增依赖、无 target 操作，无需读数）。
- 冲突：「技能建议 X，本仓 Y，按 Y」：ohmyrust `max-fn-params-bools=0` 与新函数 `mirror_x_b: bool` 形式冲突 → 按本仓（`compare_images` 既有 `mirror_x_b` 字段形态在先，不引 Mode 枚举）；`parse_count` 拒 0 与 `parse_worst_count` 容 0 并存 → 命名拉开＋注释写明语义不同。

## 6 挂账

- (c) 终极来源：两离群点的上游亚 LSB 输入差从何而来（上游 FMA 收缩/数学库形态差？demosaic 还是 colorin 腿？）。本 lane 证据止于“输入侧阈值放大”，来源不可单独证实（基线二进制不可喂合成输入、无重编路径）。建议：塔台定是否立项（或接受为已知噪声，如 B10-2 黑边案）。
- rev2 M-4 落点差异：初版设计写“新建 `tests/cmp_flags.rs` 做二进制级 cap 拒绝”，复评 M-2 判其落在例外两处之外 → 改为解析函数入 `cmp.rs`＋模内单测。无遗留动作（已实现），记一笔供塔台对账。
- M-11 红线 4 原文与任务书逐字一致性：本 lane 禁读任务书（隔离），复评亦禁读 → 请塔台自对（§4 已注）。
- 评审日志传输损伤：初评 `B116-design-review.log` 补“即”一字（字节残留＋文义双证据）、复评 `B116-design-review-2.log` 一字 U+FFFD（MINOR-2 引言，实质可读）。原文主张均完整，见 §4 注记。

## 7 风险

- 本 lane 未改任何模块数学，回归风险面 = `cmp.rs` 新增＋`cmd_cmp` 输出节。无开关输出逐字节不变由三重保证：`compare_images`/`format_stats` 零动＋既有五单测＋全套回归（待 §9 勾）。
- `worst_samples` 堆内存 O(N)：N 上限 1000（cap），22 MP 全幅一遍约 2–3 秒实测；`format_neighborhood` R 上限 64（16641 行封顶）。误用大数据只打 Usage，不炸内存。
- 结论外推边界：(a) 结论止于 22 MP 两变体 linked 臂；61 MP 未跑；mixed/independent 臂无离群（max ≤41）。不断言其他样张/参数无同类点——同类点需同方法复核（tap＋feed＋sweep 三件套，临时测试已删，方法在 §3）。
- 时间盒：起点 09:57:53，Q1 提交 10:36，Q2/Q3 取证 10:38–10:55，复评 GO 10:19。全套约 15 分钟＋收尾提交，盒内可收。

## 8 自审处置

自审 `B116-review.log` 首行 `PASS / 0 error + 3 minor`（首行传输混入 CJK（“0 er”后直接接中文），同句后半 backtick 内具文 `PASS / 0 error + 3 minor`，正文第 5 行“3 minor 皆…”佐证，数无歧义；见 §4 日志注记类）。逐条 1:1：

| # | 意见 | 处置 |
|---|---|---|
| 1 | `with_capacity(n + 1)` 在 `n == usize::MAX` 时溢出（CLI 经 cap 不可达，仅 pub 直调可达） | 已修 `922bf179`（`n.saturating_add(1)`）；cmp 单测 12/12＋仓库 clippy 0 警告已重跑 |
| 2 | `format_neighborhood` 对 `b` 无几何校验（仅 pub 直调可达） | 已修 `922bf179`（doc 前置契约；零行为改动）；doc 构建零错已重跑 |
| 3 | 通道错配臂无单测（设计 M-4 要求三臂，实现只断宽/深两臂） | 已修 `922bf179`（channels 3-vs-4 `is_err` 一行）；cmp 单测 12/12 已重跑 |

自己补的意见（另节）：无。实现与设计 1:1 全合已由自审逐项核过（§4 表略）；Q2/Q3 数值不在自审职责内（其任务书写明），由本报告 §3 证据链自证＋两道门复跑佐证。

## 9 验收清单

- [x] Q0：`curve_demo` 按需跑（`66e20e7d`，断言零动）+ 全套由 1414/0/47 变 1413/0/48（后 +7 单测 → 1420/0/48）
- [x] Q1（定稿＋自审 3 minor 已修 `922bf179`）：7 单测；节字面量；alpha 同口径；无开关输出逐字节不变；`Options` 零加字段
- [x] Q2：首步 CLI 串↔typed 等价（双遍逐字节）＋逐字串；best 偏移 (0,0)＋coverage 1.0＋sha256；两变体离群点表（坐标/数值/邻域/簇/位置）
- [x] Q3：双配置逐位比（六组全等，(b) 排除）；增益扫（悬崖 14.3↔0 / 陡区 ~10×）；(c) 挂账；(a) 判定＋可见性（0.32%/0.43%，亚 8-bit）＋精度声明；M-10 梯止于 k=1
- [x] Q4：未跑（空闲 52% / swap 9175MB，两项皆红；注“无门内同臂对照，仅定位用”）
- [x] 全套校验：machine-guard PASS / build 零 warning / rust-test.sh 1420/0/48（fmt+clippy 随套绿；整份日志 warning 汇总零行——clippy `-D warnings` 即门）/ doc 零错 / layers / order-sync / no-iop-names / ashift-manual / oracle-symbols / deny 四绿 / budget PASS + 两道 22 MP 整链门复跑读数逐位同（§3）
- [x] 设计评审 GO（复评 `GO / 5 issue` 全收）+ 自审 PASS（`PASS / 0 error + 3 minor` 全修）+ 报告无「待填」
- [x] 提交四分（Q0 / cmp 能力＋测试 / 自审修补 / 报告＋评审日志），`git push` 禁止

注：全套 `rust-test.sh` 跑在自审 3 minor 修补前（`1600d0f1` 态，1420/0/48）；修补后（`922bf179`，三处一行级）重跑：fmt ✓、仓库 clippy 整行 0 警告 ✓、cmp 单测 12/12 ✓、`cargo doc -p lightamer-cli` 零错 ✓。修补行只触 cmp 新代码（门默认路径零调用），门复跑结论不受扰（门跑在修补前亦成立，修补未碰门路径）。

## 10 塔台收割记录（2026-12-08 11:19 → 11:55；本节是塔台写的，上面各节保持 lane 原文）

- **结论**：收下。两个离群点的定位与机制，塔台各自独立复现了一遍，和 §3 逐位对上。提交不重切（四个各是一个主题）。
- **塔台自己跑的**：
  - 全套 `CI=1 Scripts/rust-test.sh`，内容是最终提交 `922bf179`：**1420 / 0 / 48**（测试二进制 145 个、文档测试 30 组），11:22:15 → 11:31:51 共 9 分 36 秒（B11-5 收割时是 21 分 58 秒；测试二进制耗时合计 837 → 418 秒）。整份日志没有警告汇总行、没有 `linker stderr`。构建、rustdoc、四项 xtask、`cargo deny` 四项、预算门全过。
  - 两道 22 MP 整链门（release）：`rgblevels` 三变体 0.001944 / 34、0.003996 / 212、0.001824 / 22；三件同链 typical 0.005957 / 284、mixed 0.010832 / 41；最佳偏移全 (0,0)。与 §3 逐位相同。
  - 改成按需跑的演示测试，手动跑一遍：通过，412.08 秒，不留临时目录。
- **定位的独立复现**：塔台写了一个未跟踪的临时测试，按门里的体例重出 `rgblevels` 联动 + 亮度变体的一对图（探针 + 基线二进制，隔离目录，前后导出的偏好逐字节相同），用 `cmp --worst 20 --radius 3` 看：第一名 (1237, 3807, ch0, 212, 0, 212)，次大 (941, 834) 164；7×7 邻域里除 (1237, 3806) 两边都是 [4239, 3173, 1613] 之外全黑。与 §3 的表一致。不带开关时输出与以前一样（`cmp: gates PASS`，均值 0.0040 LSB，最大 212）。
- **机制的独立复现**：§3 的取数测试已删。塔台照 §3 写的输入另写了一个临时测试重喂（加在 `rgblevels_oracle.rs` 末尾，跑完还原）：三个通道同加 k 个 LSB，线性工作配置下模块输出 ch0 为 k = 0 → 14.305、+1 → 24.466、+2 → 33.487、+4 → 49.729 LSB，k ≤ −1 → 0；无工作配置下两边都是 0。每种取值模块与对照架都逐位相同（28 组）。与 §3 的增益扫逐位对上。
  - 补一句口径（不改结论）：「1 个工作 LSB 翻转」说的是亮度方向的 1 个 LSB。只动红通道时，要 4 个 LSB 查表下标才走一格（k = 0 到 +2 都停在 14.30，+4 才到 24.48）。这个点的亮度离黑场阈值只有 1.37e-5（线性配置下亮度 0.0500137，阈值 0.05），正好是查表下标 0 与 1 的分界。
- **反向对照**：把 `WorstSample` 的排序改成按序号优先，`cmp` 模内 `worst_returns_top_n_sorted` 与 `worst_section_empty_exact_literal` 两道变红，其余 10 道不受影响；还原后 `git status` 干净。
- **三处要改或要记**：
  1. **`cmp --worst` 的并列规则和文档不符。** 文档写「差值降序、并列时序号升序」；实现按 `(diff, serial)` 排，名额边界上的并列样本被挤掉的是序号小的。塔台实测：三个同差样本取两个，返回的是第 2、3 个。只影响并列时挑哪几个，开发工具。排进 B12R 任务书的 Q0。
  2. `apps/lightamer-cli/README.md` 里 `curve-demo` 那一行多了行首空格。同上。
  3. **三份评审日志有损。** lane 把评审实例的 stdout 重定向到了评审实例自己写的文件上，开头的意见被盖掉：初评 15 条里 `[ERROR-1]` 只剩摘要（`[ERROR-2]`、`[MINOR-1]` 到 `[MINOR-13]` 在），复评 5 条里 `[MINOR-1]`、`[MINOR-2]` 只剩半截（`[MINOR-3]` 到 `[MINOR-5]` 在），自审 3 条完整；初评和复评两份不是合法 UTF-8，§4 记的「编码层修复」没修完整。结论头能从各文件引号里的原文认出（`NO-GO / 15 issue`、`GO / 5 issue`、`PASS / 0 error + 3 minor`），条数与 §4 的两张处置表对得上。从 B12R 起，任务书写死：评审实例自己写文件，执行 lane 收下时核首行、条数和 UTF-8。**勘误（2026-12-08，B12R 收割时）**：本条里「初评和复评两份不是合法 UTF-8，§4 记的『编码层修复』没修完整」是塔台误报。判据用了 macOS `/usr/bin/iconv` 的退出码，它输出重定向时会对合法的 UTF-8 也报 `Inappropriate ioctl for device` 并退 1；同一份字节严格解码合法，§4 的编码层修复是修完整了的。本条真实的损伤只有「开头被 stdout 覆盖」那一条。
- **没跑的**：Q4 的 61 MP 定位（lane 量的时候线关，塔台收割时也关：交换区 9.4 GB）。
- **§6 第一条挂账，塔台的意见**：「上游亚 LSB 差的来源」不立项，按已知噪声记（同 B10-2 黑边案）。基线二进制喂不进合成输入，查不了；两道 22 MP 门和已过的三道 61 MP 门，均值与容差内比例都不受影响。
