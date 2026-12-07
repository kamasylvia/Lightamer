# B11-1 报告：`rgbcurve` 桩转真模块

> 结论头：设计评审 GO（`B111-design-review.log` 首行 `GO / 10 issue`，处置见 §1 末表）。

## 1 设计（先行；Q1–Q6；实读为准，行号塔台读数；评审修订版）

实读：`rgbcurve.c:41-72/98-137/340-362/1600-1780/1872-1953`、`iop_profile.h:565-598`、
`imageop_math.h:106-144` @ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；
本仓 `lightamer-color/{curve,profile}.rs`、`curves_tu.c`、oracle `lib.rs:7327-7517`、
`gamma/mod.rs`（样板）、`develop_probe.rs:135-194/368-375`、`main.rs:648-690`、
`xmp.rs:159-228`、`negotiate.rs:32-54`。

### Q1 转写范围（对照架新模块 `rgbcurve`，纯追加）

- 抽段（大括号配对核过；`commit_params` 关括号 1774、`process` 关括号 1946，
  其后是 `#ifdef HAVE_OPENCL`/`#undef`/modeline，不抽）：`rgbcurve_params.inc`
  （63-72 参数结构）；`rgbcurve_commit.inc`（1746-1774 `commit_params`）；
  `rgbcurve_lut.inc`（1673-1744 `_generate_curve_lut`）；
  `rgbcurve_process.inc`（1872-1946 `process`）；
  `rgbcurve_nodes.inc`（358-362 `_rgbcurve_nodes` 钳制）；
  `rgbcurve_init.inc`（1640-1653 `init` 默认值）；
  `iopprofile_compensate.inc`（iop_profile.h:569-581 正向补偿）。
- 复用在册：`dt_draw_curve_*`（B11-0 TU 内直调）、`dt_rgb_norm`
  （`probe_rgb_norm`）、`dt_iop_estimate_exp/eval_exp`（`estimate_exp.inc` +
  Rust `eval_exp` 已公开 vs 私有 `estimate_exp` 本批改公开）、`_rgbcurve_nodes`
  用 Rust 一行钳制复刻（门对拍）。
- 桩（shim 追加，与 B11-0 同形）：`DT_OMP_FOR`（已有空宏）、
  `dt_pipe_is_preview`、`dt_ioppr_get_pipe_work_profile_info`、
  `dt_iop_have_required_input_format`（4 通道拷贝直通语义）、
  `DT_REQUEST_ON/EXPANDED` 常量。TU 名 `csrc/rgbcurve_tu.c`（C11），含两直接
  探针：`oracle_rgbcurve_commit`（填参→commit→读三张表+三组系数）与
  `oracle_rgbcurve_process`（给定 data + 合成图→跑 `process` 全文）。
- `init_presets`（机身曲线预设）与 OpenCL 核不转，报告登记。

### Q2 参数怎么进模块（`SettingValue::Floats` 交替排）

- 描述表 9 字段：`curve_nodes_r/g/b`（Curve/`Floats` 交替，长度/2 = 节点数）、
  `curve_type_r/g/b`（Int 码 0/1/2）、`curve_autoscale`（Int 码 0 联动/1 独立）、
  `compensate_middle_grey`（Bool）、`preserve_colors`（Int 码 0..6）。
- 校验层：空/奇数长度/长度>40（20 节点×2）/类型码越界/`preserve` 越界 →
  `InvalidParams`；节点数钳到 [1,20]（`_rgbcurve_nodes` 复刻，拷贝之后）；
  x 非递增、`Curve::sample` 的 `TooFewNodes/SolveFailed` → **保持上一张表**
  （B11-0 约定：首次无效=恒等），commit 照常成功——与 dt 同（dt 不看返回值
  留旧表）。`compensate_middle_grey=1` 时节点坐标先过**反补偿**
  `uncompensate_middle_grey`（B11-0 已落地；`_generate_curve_lut` 用的就是它）。
  正向 `compensate_middle_grey` 只活在对照架+color+逐位门（GUI 直方图路径用，
  process 链不用），不进模块。
- 常驻态：Rust 无常驻 curve 对象——commit 恒重建三条 `Curve::sample`
  （`curve_changed`/`type_work` 缓存是 C 常驻 piece 态，我方 commit 无 work 配置
  输入亦无分块，恒重算；偏离进文档注释）。float 表 = u16 × (1.0/65536)
  （`_smaple_values` 除数）；查表下标 = `(int)(x·0x10000)` 向零截断后钳
  [0,0xffff]（xm_L 四点与 process 三臂同式；Rust `as` 饱和+clamp，偏离已登记）。

### Q3 XMP（516 字节，modversion 1）

- `RgbCurveParams { nodes: [[[f32;2];20];3], num: [i32;3], types: [i32;3],
  autoscale: i32, compensate: i32, preserve: i32 }`；
  `encode_le` 按下表逐字段小端（节点对 x,y 交替 float，num/types/autoscale/
  compensate/preserve int）。
- 布局（clang 实测后钉进单测，断言 516 + 逐字段偏移）：
  ch0 节点 0–159、ch1 160–319、ch2 320–479（每通道 20×2×4）；
  num 480、types 492、autoscale 504、compensate 508、preserve 512。
- golden 两组：①全默认（2 节点恒等×3，type 2，autoscale 0，compensate 0，
  preserve 1）；② S 曲线三通道三插值各不同（R=0/G=1/B=2，不等距 3 节点，
  autoscale 1，preserve 2，compensate 1——覆盖补偿开的 XMP 路径）。

### Q4 探针与链序

- `--rgbcurve NODES_R;NODES_G;NODES_B;TYPES;AUTOSCALE;PRESERVE[;COMP]`
  （节点 `x:y,...` 每通道；类型 `r,g,b`；COMP 缺席=0）。非法→`Failure::Usage`。
  HELP + `apps/lightamer-cli/README.md` 探针行同步。
- `ProbeRequest` 加 `rgbcurve: Option<RgbCurveParams>`；`chain()` 在 `colorin`
  之后插入 `rgbcurve` 节点（`colorin→rgbcurve→colorout`）；门日志打印
  `negotiate` 的 `ColorStep` 证明转换步（Lab 管线内 colorin 输出→rgbcurve
  输入的 RGB 转换与回转）走过。

### Q5 门

- 逐位（`rgbcurve_oracle.rs`，对照架 `commit/process` 探针）：3 插值×节点组
  （2/3/20 节点、不等距、首末不在 0/1）×联动/独立×补偿开/关→三张表+三组
  系数逐位；`estimate_exp` 四点对直接门（新 TU 内纯追加 `oracle_estimate_exp`
  探针）；正向补偿逐位（线性/sRGB×{0,0.18,0.5,1}）；`process`
  合成 4 通道浮点图（定长伪随机，含>1 与负值，64×48 与 128×96）在独立/
  联动+NONE/联动+全七范数（0..6）/联动+未知码（→平均）下逐位；
  alpha 直通逐位（out[3]==in[3]）；中性恒等；
  负测（通道数≠4、无效曲线保旧表；rgbcurve 无 roi 门，不设 roi 项）。各三遍。
- 整链（`rgbcurve_gate.rs`，22 MP DNG，体例照 `ashift_gate.rs`）：独立三通道
  三插值；联动+LUMINANCE；联动+NONE。四硬门 + 最佳偏移 + prefs 前后对。
  61 MP A7R5 主变体内存线允许跑一遍，否则「未跑+读数」。

### Q6 文档（纯追加）

`docs/ORACLE-BASELINE.md` 加 §14；`crates/lightamer-iop-display/README.md`
桩数 46→45 + 模块清单一行；`fixtures/oracle/README.md` 加两 golden 行 +
516 布局表；`apps/lightamer-cli/README.md` 探针行加 `--rgbcurve`。

### 评审意见 → 处置（`B111-design-review.log` 首行 `GO / 10 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | Q2 补偿方向反：管线用反补偿，设计写正向 | 收：Q2 改反补偿；正向函数只做对照架+color+门，不进模块 |
| 2 | Q1 常驻态无对照（curve_changed/type_work 缓存） | 收：Q2 补恒重建偏离登记 |
| 3 | float 表除数未钉（/65536） | 收：Q2 补除数 |
| 4 | 取下标截断+钳制未点名 | 收：Q2 补截断钳制式 |
| 5 | golden 缺补偿=1 | 收：golden② 改 COMP=1 |
| 6 | 偏移表缺数值 | 收：Q3 补逐字段偏移 |
| 7 | 范数只到 AVERAGE/MAX | 收：Q5 扩到 0..6+未知码 |
| 8 | roi 负测无上游对照 | 收：删 roi 项 |
| 9 | alpha 直通未点名 | 收：Q5 补 alpha 逐位 |
| 10 | Q6 漏 CLI README、display 路径错 | 收：Q6 补 `apps/lightamer-cli/README.md`，`crates/` 路径 |

## 2 对照架新增（纯追加；`extract.sh` 守卫 358 → 366；`--pincheck` OK）

- `rgbcurve` case 8 行：params `43-72`（通道/联动枚举 + 节点结构 + 参数结构；
  `63-72` 起步后发现节点结构体在 `57-61`，扩到 `43-72`）/ data `98-110`
  （含表/系数指针类型；`98-107` 起步后发现 `process` 用的两 typedef 在
  `109-110`，扩到 `98-110`）/ nodes `358-362` / init `1640-1653` / lut
  `1673-1744` / commit `1746-1774` / process `1872-1946` /
  `iopprofile_compensate` `569-581`。起止行大括号配对核过（commit 关括号
  1774、process 关括号 1946，其后 `#ifdef HAVE_OPENCL`/`#undef`/modeline 不抽）。
- TU `csrc/rgbcurve_tu.c`（C11）：值词汇只剩 `MAXNODES=MAX_ANCHORS` 一行胶水
  （其余经 verbatim params 片）；`process`/`commit_params`/`init` 经
  `rgbcurve_*` 宏改名（exposure 先例）；include 复用在册片段 + 三谓词 verbatim
  （`temperature_preview_pred`、`iopprofile_pipeget`——初版误在 shim 重声明
  `dt_pipe_is_preview`，与既有 verbatim static 冲突，回退为复用）。
- 五探针：`oracle_rgbcurve_defaults`（verbatim `init`，栈模块）、
  `oracle_rgbcurve_commit`（verbatim commit + LUT，表 + 系数输出；fresh-piece
  曲线按 `init_pipe` 预建——初版零化 struct 致 `curve_changed` 全 FALSE，
  `set_point(NULL)` 崩，门崩复现后修复）、`oracle_rgbcurve_process`
  （verbatim process，调用方表 + 系数；in/out 腿分离——初版共用一套 LUT，
  sRGB 下正向补偿喂错腿，现形后拆分）、`oracle_estimate_exp`、
  `oracle_compensate`（input 腿；门初版误传 output 腿，线性两腿一致故首轮
  没抓到，sRGB 现形；另 wrapper 曾传未转置矩阵，`matrix_in_transposed` 是
  `transpose_3xSSE` 产物，wrapper 侧转置）。
- 共享胶水（加法）：piece/module `request_histogram`、`histogram_middle_grey`
  字段、`DT_REQUEST_ON/EXPANDED` 位、无操作 `dt_iop_default_init`。
- Rust 口（`lib.rs` 纯追加）：`RGBCURVE_CHANNELS/_MAX_NODES`、`RgbCurveNodes`
  别名、五 `probe_*`（commit 带长度先验 + `OracleError`；process 双 profile
  `Option`；`#[allow]` 仅 `too_many_arguments`/`indexing_slicing` 两处，余量
  化改写）。
- `build.rs` 加 TU 一行 + 8 个 `UPSTREAM_SOURCES` 行；`README` 加 B11-1 节；
  `MANIFEST.md` 加 `rgbcurve` 节。

## 3 模块的转写要点与偏离

- `crates/lightamer-iop-display/src/modules/rgbcurve/mod.rs` 替换桩：描述表
  9 字段（`curve_nodes_{r,g,b}` Curve/`Floats` 交替、`curve_type_*` Int、
  `curve_autoscale` Int、`compensate_middle_grey` Bool、`preserve_colors`
  Int；Enum 形态沿 ashift 的 int-cell 先例）、`create()` 自动进 IMPLEMENTED
  （build.rs 文本探测）。order 沿桩（42.0/57 双面）；group Tone（上游
  TONE|GRADING 取首 tab）；flags TILING|BLEND；RGB 进出；multi-instance。
- commit：Floats 偶长 2..=40 + 有限 → 节点数 = 长/2（`_rgbcurve_nodes` 钳制恒
  等，注释登记）；类型码 `from_code` 越界/联动码非 0/1 → `InvalidParams`
  （params 层严于上游——上游 commit 不拒，门以拒收断言）；preserve 任意 i32
  （未知码 → 平均，沿 `rgb_norms.h:70` else）；补偿开 + 有 work 配置 →
  逐坐标反补偿（B11-0 函数），无配置 → 素节点（上游 NULL 腿）。
- 采样经 `sample_channel`：Curve::sample → u16×2^-16 float 表 → xm 末节点 →
  截断钳制下标取四点 → `estimate_exp`（新公开）。失败通道回恒等（见偏离 2）。
- process：4 通道 + 等 roi + 平面契合三检（沿 gamma/exposure）；xm 三通道；
  独立 / 联动+NONE / 联动+范数三臂（`<` 与 `>=`、`lum>0`、alpha 直通逐字）；
  `par_map_rows` 行并行。
- work 配置：`state.work_profile` → Builtin（`from_dt_type`）/ File →
  `profile_info(LUT_SAMPLES)`；不可构建 → 线性 Rec2020 回落（colorin 同款；
  HDR 类无对应，注释登记）。门内 65536 采样与模块内部逐字节一致（线性腿
  与 LUT 无关；sRGB 腿同尺寸必同值）。
- 偏离（文档注释 + 本节双登记）：① commit 恒重建（`curve_changed`/`type_work`
  缓存无对应；无 work 配置输入、无分块）；② 不可采样通道回恒等（stateless
  无旧表；首次提交与上游 `init_pipe` 恒等一致）；③ 下标 `as` 饱和（C 未定
  义）；④ 补偿开 + 无配置 = 素节点；⑤ 不可构建的 work 配置回 Rec2020。

## 4 门用例表

| 门 | 输入 | 期望 |
|---|---|---|
| 默认 | oracle `init` 探针 | 节点[1]=(1,1) 确立、余零；Rust shipped 默认对 `$DEFAULT` 注释（num 2/type 2/autoscale 0/comp 0/preserve 1） |
| 表 + 系数 | 3 样条 × 8 节点组 × 联动/独立 × 补偿{关,开+线性,开+sRGB} | Rust 独立重算（公开 color API）对 oracle commit 逐位；系数 `==` |
| 外推直接 | 五组四点对（含退化/负/全零） | `estimate_exp` 对探针逐位 |
| 正补偿直接 | 线性/sRGB × {0,0.18,0.5,1} | `compensate_middle_grey` 对 input 腿探针逐位 |
| process | 同表网格 × 独立/联动+NONE/联动+全七范数+未知码 × 64×48/128×96 合成图 | Rust commit+process 对 oracle commit+process 逐位；alpha 随像素等 |
| 中性 | 默认参数 64×48 | Rust 对 oracle 逐位（不断言等于输入：u16 量化） |
| 负测 | 奇长/空/type 越界/3 通道平面/无序曲线 | 前三 commit 拒；3 通道平面不可达（`Plane` 只载 1/4）；无序恒等回落且等于显式恒等渲染 |
| 探针链 | `--rgbcurve` 插 `colorin` 后 | trace 序列 `colorin,rgbcurve,colorout` + 单次调用 + 零 notice |
| 整链 22MP | 独立三插值 / 联动 LUMINANCE / 联动 NONE（DNG22） | 四硬门 + 最佳偏移 + prefs 前后对；各三遍 |
| 整链 61MP | 独立臂（A7R5） | 同上；内存线允许跑一遍，否则「未跑 + 读数」 |

## 5 全套校验命令与结果

- `Scripts/machine-guard.sh` → GUARD PASS（heavy=0；整链门前 free 69%，swap 已用
  10.5G；61MP 按线判停，见 §7）。
- `cargo build --workspace --all-targets --locked` → 绿。
- `Scripts/rust-test.sh` → **1389 / 0 / 40**（基线 1379/0/38；+7 逐位 +3 XMP；+2 整链 ignore）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 绿（4m38s）。
- `cargo xtask layers` → OK（31 crates）；`check-order-sync` → OK（97 模块）；
  `check-no-iop-names` → OK（97 名，4 根干净）；`check-ashift-manual` → OK。
- `cargo deny check` → advisories/bans/licenses/sources ok。
- 对照架：`rgbcurve --check` 8/8 OK；`curves --check` OK；`--pincheck` OK。
- 新门：逐位门 7 法 ×3 绿；XMP 3 法常跑绿；整链门 22MP 三变体 ×3 绿（下表）；
  探针链测试 1 法常跑绿。

22MP 整链门读数（三轮逐位相同；最佳偏移全 (0,0)；覆盖率 1.0）：

| 变体 | 两边尺寸 | mean LSB | max | p99/p95/p50 | in_tol | ch Delta |
|---|---|---:|---:|---|---|---|
| independent | 5760×3840 = | 0.002884 | 22 | 0/0/0 | 1.0 | ≤1.2e-8 |
| linked-luminance | 5760×3840 = | 0.003349 | 17 | 0/0/0 | 1.0 | ≤6.7e-9 |
| linked-none | 5760×3840 = | 0.002551 | 29 | 0/0/0 | 1.0 | ≤1.3e-8 |

- prefs 前后对三轮全等；trace 序列 `colorin,rgbcurve,colorout` + 零 notice +
  rgbcurve 单次调用三轮全过；max 为重采样边界单像素（in_tol/均值兜底）。

## 6 偏差（任务书/预检预判 vs 实读源码）

1. 任务书 §1.3 `commit_params 1746-1775`/`process 1872-1953`：实为 1746-1774 /
   1872-1946（关括号行；其后 `#ifdef HAVE_OPENCL`/`#undef`/modeline 不抽）。
2. 任务书 §1.5 正向补偿「本批补」：补了（对照架 + color + 逐位门），但模块
   管线用的是反补偿（评审 #1 纠正；设计 Q2 已改）。
3. 任务书 Q3 golden②：COMP=0 → 1（评审 #5）。
4. 预检 §3.2「我方树里没有 rgb_norm 族」：B11-0 已落地，本批复用。
5. `init` 不写 num/types/autoscale（`$DEFAULT` 注释是框架行为）：门按
   「init 确立节点值 + 注释给余值」拆断言。
6. `dt_dev_pixelpipe_t`/`dt_iop_module_t` 缺直方图字段：shim 加法补齐；
   `dt_pipe_is_preview` 与 work-profile getter 初版误在 shim 重声明，与
   verbatim static 冲突，回退为复用既有片段。
7. shipped 默认的 enabled：初版置 true，`default_chain` 七法全红——上游
   `imageop.c:404` 全模块默认 FALSE，rgbcurve 无 opt-in（colorin/colorout
   显式 TRUE），故改 false；ask-all 计数 18→19，on 计数不动。
8. `estimate_exp` 签名固化 4 点（上游 `num` 形参；唯一调用点恒传 4，无行为差；
   自审 m4）。

## 7 挂账

- `rgblevels` / `tonecurve`（B11-2/3）：桩零动（`git diff` 验证）。
- `estimate_exp` 的 `logf`/`powf` 与系统实现一致性：逐位门已钉（退化组在内）；
  若换 libm 版本，门先红。
- `xyz_to_lab` 本批首次被逐位门覆盖（经 `compensate` 门）；`lab_to_xyz` 沿
  B11-0 门。
- 整链门 61MP 未跑（起跑前当场读数：free 66% ≥ 55% 满足，但 swap 已用 10.5G > 8.5G 线，按红线 9 判停；实现已在位，归塔台择机）。
- 探针 HELP/`--rgbcurve` 串形 `R;G;B;T;A;P[;C]`（`;` 分段、`:` 分对）：用法错
  一律 `Failure::Usage`，门未逐项扫非法串（解析分支由实现覆盖，挂账）。

## 8 风险

- 中性档逐位相等依赖双方同量化：u16 表 + 2^-16 回浮点；任一侧改除数即红。
- `preserve` 未知码读平均是上游 else 的逐字行为；CLI 侧 0..=6 拒绝，未知码
  只经 params Map 到达（门 99 覆盖）。
- 61MP 整链门若 swap 持续 >8.5G，本批只能记「未跑 + 读数」，归塔台择机。

## 9 自审处置

`B111-review.log` 首行 `PASS / 0 error + 7 minor`（编号与计数 1:1，报告照抄）：

| # | 意见 | 处置 |
|---|---|---|
| m1 | REPORT Q2 称描述表「8 字段」，实 9 项 | 收：Q2 改 9 字段（实现本就 9 FIELDS 无误） |
| m2 | 类型码称 Enum 实为 Int cell | 收：Q2 改 Int 码（全链 Int 一致，行为对） |
| m3 | 超限节点拒收替代上游钳制 | 已登记（§3：可达域等价，分叉仅手工超长 Map） |
| m4 | `estimate_exp` 签名固化 4 点 | 收：§6 补第 8 条（唯一调用点恒传 4） |
| m5 | process 三臂穷举依赖 commit 拒收 | 收：process 加注释行（commit 拒非 0/1） |
| m6 | XMP 未覆盖单字段错位篡改 | 收：布局测试内加 types[0] 翻转断言（隔离变化） |
| m7 | §5/§10 数待回填 | 本节 + §5 现填；自审红线禁运行，执行归本批 |

评审之外自查（另列）：`defaults_match_oracle` 初版断言 num=[2,2,2]，实测
verbatim `init` 不写 num（`$DEFAULT` 注释是框架行为）→ 门按「init 确立节点值
+ 注释给余值」拆断言；TU 探针初版零化 struct 致 `curve_changed` 全 FALSE 而
`set_point(NULL)` 崩，复刻 `init_pipe` 预建曲线修复；`oracle_compensate` 初版
与 wrapper 传参混淆 input/output 腿 + 未转置矩阵，线性两腿一致故首轮门没抓
到、sRGB 现形后拆腿 + wrapper 侧转置；`image_defaults` 初版 `enabled: true`
致 `default_chain` 七法全红，上游 `imageop.c:404` 全模块默认 FALSE 且
rgbcurve 无 opt-in，故改 false（ask-all 18→19，on 计数不动）。

## 10 验收清单

- [x] 设计节 + 设计评审 GO（`B111-design-review.log` 首行 `GO / 10 issue`，已 1:1 处置）
- [x] 对照架纯追加（8 片段；`--check` 全绿；`--pincheck` OK；既有入口零改）
- [x] `lightamer-color` 两处（`estimate_exp` 改公开 + `compensate_middle_grey` 纯新增）
- [x] 模块的 `commit` / `process` + 表与系数的逐位门 + `process` 的逐位门 + XMP 往返与 golden
- [x] 22 MP 整链门三变体 ×3 绿（最佳偏移全 (0,0)，读数三轮逐位相同）
- [x] 全套校验（§5；failed 必须 0；1389/0/40）
- [x] 自审 PASS（0 error + 7 minor，本节逐条处置）
