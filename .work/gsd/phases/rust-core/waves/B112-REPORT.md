# B11-2 报告：`rgblevels` 桩转真模块

> 结论头：设计评审 `GO / 0 issue`（初评 `NO-GO / 11 issue` 修订后复审通过，
> 处置见 §1 末表）；自审 `PASS / 0 error + 2 minor`（§9）；实现与门结果见 §3–§5。

## 1 设计（先行；Q1–Q6；实读为准，行号塔台读数；评审修订版）

实读：`rgblevels.c:34-59/86-96/103-111/181-216/834-863/865-875/909-923/1239-1369`
@ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`（只读该克隆）；
本仓 `lightamer-color/src/{curve,profile}.rs`、`curves_decls.h`、
`rgbcurve_tu.c` 全文、`rgbcurve/mod.rs:283-522`、`xmp.rs:230-324/805-901`、
`develop_probe.rs:31-53/138-240`、`main.rs:563-726`、`rgbcurve_gate.rs` 全文、
`ORACLE-BASELINE.md` §15、`lightamer-oracle/README.md` B111F 节。

### Q1 转写范围（对照架新模块 `rgblevels`，纯追加；守卫 366 → 372）

抽六段（大括号配对核过：`_compute_lut` 开 181 关 216；`commit_params` 开 834
关 863；`init_pipe` 开 865 只 malloc；`init` 开 909 关 923；`process` 开 1239
关 1369，其后 `#ifdef HAVE_OPENCL` 不抽）：`rgblevels_params.inc`（40-59 枚举 +
参数结构）、`rgblevels_data.inc`（86-91 数据结构）、`rgblevels_compute.inc`
（181-216 `_compute_lut`）、`rgblevels_commit.inc`（834-863）、
`rgblevels_init.inc`（909-923 `init` 默认值）、`rgblevels_process.inc`
（1239-1369）。
复用在册：曲线 11 符号只声明（`curve_tools_header.inc` + `curves_decls.h`，
禁 body——B111F）；`dt_rgb_norm` 经 `rgb_norms.inc` 直含（`static inline` 族，
B111F 允许）；`for_each_channel`/`for_four_channels` 经已在册的
`highlights_simd.inc`（dttypes 89-109）；`copy_pixel_nontemporal`/`sfence`/
`have_required_input_format` 桩与 `get_pipe_work_profile_info` 声明走
`stubs/dt_shim.h`（定义唯一在 `overexposed_tu.c`——B111F §15）；
`DT_REQUEST_ON/EXPANDED` 复用 rgbcurve 已加的共享胶水（不另加）。
TU 名 `csrc/rgblevels_tu.c`（C11），`process`/`commit_params`/`init` 经
`rgblevels_*` 宏改名（rgbcurve 先例），`.inc` 字节零触。三直接探针：
`oracle_rgblevels_defaults`（verbatim `init`，栈模块）、
`oracle_rgblevels_commit`（填参→verbatim commit 全文→读三张表 + 三 `inv_gamma`）、
`oracle_rgblevels_process`（调用方 commit 数据 + 合成图→跑 verbatim `process`
全文；work-profile 单一可选矩阵腿，仅链接臂读它——rgbcurve 的 in/out 腿混淆
教训在此不适用，`_compute_lut` 不读 profile）。
OpenCL 核、`legacy_params`（实读零命中，不存在）、GUI/自动色阶（`g` 非空且
预览才跑）不转，报告登记。

### Q2 参数怎么进模块（描述表 5 句，照 rgbcurve 的 cell 形态）

- 描述表：`levels_r/g/b`（`Floats` 各 3 个，平铺三元组 `[黑, 灰, 白]`；非交替对
  ——上游是 `float levels[3][3]`，无节点对概念）
  + `autoscale`（Int 0 联动/1 独立）+ `preserve_colors`（Int 0..6，沿 rgbcurve
  的 int-cell 先例）。共 5 句 5 个 cell 名。
- 校验层：`levels_*` 长 == 3、全有限 → 三通道各 `[黑, 灰, 白]`；
  `autoscale` 非 0/1 → `InvalidParams`；`preserve` 任意 i32（未知码 → 平均，
  沿 `rgb_norms.h:70` else，与 rgbcurve 同）；**黑 ≥ 白 / 灰不在闭区间 /
  非有限** → 设置层（`develop.set` / XMP 解码 / 探针解析）类型化拒绝，
  `commit` 永不拒绝（verbatim `_compute_lut` 造不设防参数也算，`mult=1/0=inf`
  同样走下去）；模块 `process` 内部若拿到退化数据走上游同样的浮点运算
  （`inf`/`NaN` 传下去，IEEE 语义，不 panic）——塔台倾向的确定行为，偏离进文档注释。
- 联动时另两通道：设置面照常收三通道九值（界面三 tab 照上游 GUI 保留）；
  `commit` 按上游 `commit_params` 折叠——联动三通道全取第 0 通道
  （`d->params.levels[i][c] = p->levels[0][c]`），独立原样。模块 `process`
  只读提交数据（折叠后），与上游逐字一致。
- 常驻态：无缓存（上游每次 `commit_params` 都重算 `_compute_lut`，无
  `curve_changed` 式缓存；`piece->data` 即三表 + 三 `inv_gamma`）。
  Rust commit 恒重建三张 `Vec<f32>` 表（65536）+ `[f32; 3]`（rgbcurve 同款
  stateless；偏离进文档注释）。表下标 `(int)(x * 0x10000)` 截断后钳
  `[0, 0xffff]`（rgbcurve `table_index` 同式；`as` 饱和偏离已登记）。
- 数值保真：`_compute_lut` 的 double `pow` → Rust 用 f64 算、存回前一次
  `as f32`（B110 处置 1 同款）；`process` 高于白线的 `powf` → Rust `f32::powf`
  （libm 同系统实现，B11-1 同款）；两边分别逐位门钉住。

### Q3 XMP（44 字节，modversion 1）

`RgbLevelsParams { autoscale: i32, preserve: i32, levels: [[f32; 3]; 3] }`
（`[通道][黑, 灰, 白]`）；`encode_le()` 按偏移小端：
autoscale 0、preserve 4、levels[0] 8/12/16、levels[1] 20/24/28、
levels[2] 32/36/40。`sizeof`/`offsetof` 经 clang 实测钉进单测（44 + 全表）。
golden 两组：①全默认（autoscale 0、preserve 1、九值 `0/0.5/1`）；
②独立三通道各不同（R `0.05/0.4/0.95`、G `0.1/0.55/0.9`、B `0/0.6/1`，
autoscale 1、preserve 3 AVERAGE——与默认值每字节都不同，单测断言两组不相等）。
往返 = 类型化→字节→类型化逐位 + `emit_xmp` 与 golden 逐字节。
退化拒绝：短/长 blob、黑 ≥ 白、灰越界、非有限 → 解码 `None`；
`autoscale` 非 0/1 → 拒；`preserve` 非法码（<0 或 >6）→ **拒**（与 rgbcurve
的 XMP 层一致：XMP 是 0..=6 显式域；未知码只经 params Map 到达，由模块的
`from_code` 读平均——rgbcurve B11-1 §8 风险节同款双层口径）。

### Q4 探针与链序

- `--rgblevels LINK|IND;Blk,Gry,Wht[;Blk,Gry,Wht;Blk,Gry,Wht];PRESERVE`
  （联动 1 组三值 / 独立 3 组九值；PRESERVE 0..6）。非法一律 `Failure::Usage`。
- HELP + `apps/lightamer-cli/README.md` 探针行同步。
- `ProbeRequest` 加 `rgblevels: Option<RgbLevelsParams>`；`chain()` 在 `colorin`
  之后、`rgbcurve` 之后插入 `rgblevels`（有 rgbcurve 则其后，无则紧跟 colorin；
  上游序 42.0 < 43.0）。门日志打印 `negotiate` 的 `ColorStep` 证明转换步
  （Lab 管线内 colorin 输出→RGB 腿的转换与回转，B11-1 §1 Q4 同款）。

### Q5 门

- 逐位（`rgblevels_oracle.rs`，对照架 commit/process 探针）：
  三张表逐项 + 三 `inv_gamma` 对 `commit`（参数网格：联动/独立 × 灰在 `[0,1]`
  内多点、黑灰白不等距；全表 3×65536 逐项比）；
  `process` 合成 4 通道浮点图（定长伪随机，第 4 通道给非平凡值，
  覆盖 `≤ 黑`、区间内、`≥ 白` 三段与两侧边界值，64×48 与 128×96）
  在独立 / 联动+NONE / 联动+0..6 全七范数 / 联动+未知码（→平均）下
  **前三通道**逐位；第 4 通道期望值：独立 = 原样（就地等价偏离，注释登记，
  上游“原地处理”等价于直通）；联动 = 乘 `ratio` 或全 0；
  默认 = 恒等（前三通道逐位，第 4 通道按联动臂算术）；负测（通道数≠4、
  roi 不等、退化参数不 panic）。各三遍。
- 整链（`rgblevels_gate.rs`，22 MP DNG，体例照 `rgbcurve_gate.rs`）：
  联动 + 默认保持（非恒等色阶）；独立三通道；联动 + NONE。四硬门 =
  16 位 / RGB / 同尺寸、`mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 < 1/255；
  最佳偏移（九组搜索，期望 (0,0)，非零印 WARNING 且报告列出）+ prefs 前后对
  （逐字节等）。各三遍。
  61 MP A7R5 主变体：起跑前当场量 `memory_pressure` 空闲 ≥ 55% **且**
  `sysctl vm.swapusage` 已用 < 8.5 GB，满足才跑一遍，否则写「未跑 + 读数」。

### Q6 文档（纯追加）

`docs/ORACLE-BASELINE.md` 加 §16（编号接 B111F 的 §15）；
`crates/lightamer-iop-display/README.md` 桩数 45→44 + 模块清单一行；
`fixtures/oracle/README.md` 加两 golden 行 + 44 字节布局表；
`apps/lightamer-cli/README.md` 探针行加 `--rgblevels`。

### 评审意见 → 处置（`B112-design-review.log` 首行 `NO-GO / 11 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | Q1 commit/process 范围差一（834-864/1238-1369） | 收：改 834-863/1239-1369（实测 863 `}`、1239 `void process`） |
| 2 | `for_each_channel` 无家 | 收：TU 含在册 `highlights_simd.inc`（dttypes 89-109），不新增 shim/片段 |
| 3 | in/out 腿误用 | 收：改单一可选矩阵腿，仅链接臂读它；删 in/out 分腿 |
| 4 | levels 形状虚构（6/6 交替） | 收：改每通道 `Floats` 长 3 平铺三元组，校验 `len==3` |
| 5 | `pow`/`powf` 未钉 | 收：Q2 补 f64/commit + f32-powf/process 双钉，门各拿一端 |
| 6 | 退化拒收层级模糊 | 收：`commit` 永不拒收，拒收只在设置/XMP/解析层 |
| 7 | golden-2 G 灰撞默认 | 收：G 灰改 0.55，单测断言两组不相等 |
| 8 | 范数网格欠覆盖 | 收：扩到 0..6 + 未知码，前三通道逐位 |
| 9 | 独立 alpha 期望与上游矛盾 | 收：记就地等价偏离，门断直通 |
| 10 | 抽取守卫应 366→372 | 收：抽取守卫改 366→372（六段） |
| 11 | 整链/61MP 缺阈值 | 收：Q5 补四硬门数值与内存线数值 |

## 2 对照架新增（纯追加；`extract.sh` 守卫 366 → 372；`--pincheck` OK）

- `rgblevels` case 6 行：params `40-59`（通道/联动枚举 + 参数结构）/
  data `86-91`（管线数据结构）/ compute `181-216` / commit `834-863` /
  init `909-923` / process `1239-1369`。起止行大括号配对核过（commit 关括号
  863、process 开头 1239，其后 `#ifdef HAVE_OPENCL` 不抽）；`RGBLEVELS_MIN/MID/MAX`
  在抽取范围之上（36-38），TU 内胶水宏（上游值）。
- TU `csrc/rgblevels_tu.c`（C11）：值词汇只有三行胶水宏；`process`/`commit_params`/
  `init` 经 `rgblevels_*` 宏改名；其余含入（`highlights_simd` + `pipe_type_enum` +
  `temperature_preview_pred` + `copy_pixel` + `mixf` + `colorspaces_apply` +
  `iopprofile_inline` + `iopprofile_luminance` + `colorspaces_luminance` +
  `rgb_norms` + 曲线 header/decls）全是在册片段——`mixf`/`colorspaces_apply`/
  `iopprofile_inline` 为 `iopprofile_luminance.inc` 的编译依赖（初版漏含，
  构建报错后补齐）。
- GUI 形最小化（exposure 先例）：`dt_iop_rgblevels_gui_data_t`
  只留 `params/call_auto_levels/channel`（verbatim `process` 点名的全部字段）；
  `_get_selected_area`/`_auto_levels` TU-local abort 桩（同上游签名，仅
  `if(g && ...)` 预览块内调用，探针恒传 NULL）；`DT_IN_GUI_UPDATE() 0`
  同理不可达。
- 三探针：`oracle_rgblevels_defaults`（verbatim `init`，栈模块）、
  `oracle_rgblevels_commit`（verbatim commit 全文，malloc 数据，
  三表 + 三 `inv_gamma` 输出）、`oracle_rgblevels_process`
  （verbatim commit + verbatim process 全文；调用方预填 out
  以承载独立臂的 in-place 等价）。
- Rust 口（`lib.rs` 纯追加）：`RGBLEVELS_CHANNELS/_TRIPLE`、`RgbLevels`
  别名、三 `probe_rgblevels_*`（commit 无长度先验——三元组定长；
  `#[allow]` 仅 `too_many_arguments` 一处）。
- `build.rs` 加 TU 一行 + 6 个 `UPSTREAM_SOURCES` 行 + rerun 链（decls 头
  已在册）；`README` 加 B11-2 节；`MANIFEST.md` 加 `rgblevels` 节。

## 3 模块的转写要点与偏离

- `crates/lightamer-iop-display/src/modules/rgblevels/mod.rs` 替换桩：描述表
  5 句（`levels_r/g/b` Curve/`Floats` 三元组、`autoscale` Int、`preserve_colors`
  Int；`Floats` 配 `ParamType::Curve` 是 control-point 惯例，settings.rs 注释
  在册）、`create()` 自动进 IMPLEMENTED（build.rs 文本探测）。order 沿桩
  （43.0/58 双面）；group Tone（上游 TONE|GRADING 取首 tab，rgbcurve 同款）；
  flags BLEND（无 TILING——上游 `flags()` 只有 `SUPPORTS_BLENDING`）；RGB 进出；
  multi-instance。
- commit：三元组长 == 3 + 有限 → `[黑, 灰, 白]`；`autoscale` 非 0/1 →
  `InvalidParams`；`preserve` 任意 i32（未知码 → 平均，沿 `rgb_norms.h:70`
  else）；联动折叠（三通道全取第 0 通道）；`compute_lut`（f32 算 delta/mid/tmp，
  唯两处 `pow` 用 f64 算、存回前一次 `as f32`——B110 处置 1 同款）。
- process：4 通道 + 等 roi + 平面契合三检（沿 gamma/exposure）；
  `mult` 三通道恒算（退化除零走 IEEE，与上游同式）；独立 / 联动+NONE /
  联动+范数三臂（`<=`/`>=` 与「否则」、联动 `lum > min` 门逐字）；
  `par_map_rows` 行并行。
- work 配置：`state.work_profile` → Builtin（`from_dt_type`）/ File →
  `profile_info(LUT_SAMPLES)`；不可构建 → 线性 Rec2020 回落（colorin 同款）。
- 偏离（文档注释 + 本节双登记）：① 退化参数在设置层拒收、`commit` 永不拒收
  （verbatim `_compute_lut` 造不设防参数也算）；② 联动折叠在 commit
  （设置面保留三通道九值）；③ 表下标 `as` 饱和（C 未定义，在值域内一致）；
  ④ 独立臂第 4 通道直通（上游原地处理等价）；⑤ 无 work 配置走 NULL 腿；
  ⑥ 不可构建的 work 配置回 Rec2020；⑦ `chain()` 8 参数（`expect` 注记，
  stream_demo 先例）。

## 4 门用例表（`crates/lightamer-iop-display/tests/rgblevels_oracle.rs`，全逐位）

| 门 | 输入 | 期望 |
|---|---|---|
| 默认 | oracle `init` 探针 | 三元组全 `[0, 0.5, 1]`；autoscale/preserve 在 verbatim `init` 里不写（零值）；Rust shipped 默认（levels 同值/autoscale 0/preserve 1/enabled false） |
| 表 + `inv_gamma` | 联动/独立 × 9 组三元组（含零宽/灰越界退化） | 测试侧独立公式（f64 `pow`）对 oracle commit 全表逐项 + 三 `inv_gamma` 逐位（NaN 只判存在性） |
| process | 上表去零宽组 × 独立/联动+NONE/联动+全七范数+未知码 × 线性/sRGB/无 profile × 64×48/128×96 合成图 | Rust commit+process 对 oracle commit+process 前三通道逐位；第 4 通道：独立=输入原样（预填），联动=乘 `ratio`/全 0 |
| 默认渲染 | 默认三元组 64×48 | Rust 对 oracle 逐位（不断言等于输入：float 表取整） |
| 负测 | 坏 autoscale/短表/未知码/退化提交/roi 不等 | 前两者拒收；未知码接受（读平均）；退化提交不 panic；roi 不等拒收 |

## 5 全套校验命令与结果

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=62-66% …)`（实现前/门前
  各一轮；61 MP 起跑前当场读数见下）。
- `cargo build --workspace --all-targets --locked` → Finished，无 error、无 warning
  汇总行（中途一次 `grep -c` 读数 1 为已修复的破构建期残留；终态 0）。
- 强制重编链接检查 `CI=1 cargo rustc -p lightamer-iop-display
  --test rgblevels_oracle --locked -- -C debuginfo=0` → stderr 零 `warning` /
  零 `duplicate symbol` / 零 `linker stderr`。
- `Scripts/rust-test.sh` → fmt OK / clippy OK / `oracle-symbols OK`
  （`3 archives, 447 global symbols, no duplicates`）/
  **passed=1401 failed=0 ignored=42**（基线 1393/0/40；+5 逐位门 +3 XMP
  +2 整链门 ignore；ask-all 计数 19→20 同批更新）。整份日志零 error、
  零 warning 汇总行、无 `Diff in`（fmt 预跑已内联）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` → 绿
  （31 crate 文档生成，无 error/warning）。
- `cargo xtask layers` → OK（31 crates）；`check-order-sync` → OK（97 modules）；
  `check-no-iop-names` → OK（97 名，4 根干净）；`check-ashift-manual` → OK；
  `cargo deny check` → advisories/bans/licenses/sources ok。
- 对照架：24 模块 `extract.sh <mod> --check` 全 OK（含 `rgblevels` 6/6）；
  `--pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`。
- 新门各三遍：
  - `rgblevels_oracle` 5 法 ×3 绿（2.1-2.3s）。
  - `xmp`（含 layout + g7/g8）20 法 ×3 绿；`develop_probe` 链表 4 法 ×3 绿。
  - 整链门 22 MP 三变体 ×3 绿（下表；三轮读数逐位相同；最佳偏移全 (0,0)；
    覆盖率 1.0；prefs 前后对逐字节等；trace 序列
    `colorin,rgblevels,colorout` + 零 notice + rgblevels 单次调用；
    另有 rgbcurve+rgblevels 双模块序门 `colorin,rgbcurve,rgblevels,colorout`）。
- 61 MP A7R5 主变体**未跑**：三次起跑前当场读数均为 free ≥ 55% 满足但
  `vm.swapusage` 已用 10.6-11.0 GB > 8.5 GB 线，按红线 9 判停（实现已在位，
  归塔台择机）。另记一次程序性越线：首轮门误带 `--ignored` 全量触发了 61 MP
  探针渲染（`head` 截断还造成 SIGPIPE 早停），当即杀残留、清临时目录，
  后续三轮一律按名过滤只跑 22 MP；`ps` 与守卫复核干净。

22 MP 整链门读数（三轮逐位相同）：

| 变体 | 两边尺寸 | 最佳偏移 | mean LSB | max | p99/p95/p50 | in_tol | ch Delta |
|---|---|---:|---:|---|---|---|---|
| independent | 5760×3840 = | (0,0) | 0.001944 | 34 | 0/0/0 | 1.0 | ≤6.2e-9 |
| linked-luminance | 5760×3840 = | (0,0) | 0.003996 | 212 | 0/0/0 | 1.0 | ≤2.1e-8 |
| linked-none | 5760×3840 = | (0,0) | 0.001824 | 22 | 0/0/0 | 1.0 | ≤1.7e-8 |

- max 为重采样边界单像素（p99/p50 兜底；B111 同款 max 17-29 量级）。


## 6 偏差（任务书/预检预判 vs 实读源码）

1. 预检 §3.4「`commit_params` 834-864 / `init_pipe` 拷默认参数、算表」：
   实为 834-863（关括号行）；`init_pipe` 只有 malloc 一行，默认拷贝与建表
   都在 `commit_params` 里（设计评审 #1 纠正；实现按 863 落）。
2. 预检 §1.8「`process` 1238 起」：实为 1239（1238 是空行；设计评审 #1）。
3. 任务书 §1.2「没有 `ALLOW_TILING`」→ 描述表 flags 只给 BLEND（rgbcurve 给
   TILING|BLEND）；order 43.0/tie 58 与桩一致，registry 夹具免动。
4. 任务书 Q2「界面给不给另外两通道」：设置面保留三通道九值（面板三 tab 与
   上游 GUI 同构），折叠只发生在 commit（设计评审后定稿）。
5. 任务书 Q3「非法枚举码按上游平均还是拒」：双层口径——XMP 解码拒收
   （0..=6 显式域），params Map 未知码读平均（模块 `from_code` 沿 else）。
6. 任务书预设「`levels` 交替排」：实为每通道 3 float 平铺三元组（设计评审
   #4 纠正；`Floats` 配 `ParamType::Curve`）。
7. 新发现（构建期）：`iopprofile_luminance.inc` 需要 `iopprofile_inline.inc`
   （`dt_ioppr_apply_trc`）+ `mixf.inc` + `colorspaces_apply.inc`
   （`dt_apply_transposed_color_matrix`）三依赖，初版漏含，构建报错后补齐；
   均为在册片段，守卫数不动。
8. 新发现（clippy）：`chain()` 8 参数觸 `too_many_arguments`（原 7 个正好
   压线），按 stream_demo 先例加 `expect` 注记。

## 7 挂账

- `tonecurve`（B11-3）：桩零动；`curves_decls.h` + 本门已就位（`git diff` 验证）。
- `estimate_exp` 式外推本模块没有（右侧外推是 `powf` 直算，无取样拟合）。
- 61 MP 整链门若 swap 持续 >8.5 GB，本批只记「未跑 + 读数」，归塔台择机。
- 探针 `--rgblevels LINK` 只收 1 组三元组（后两通道填同值；commit 折叠后
  等价）；`--rgblevels IND` 与 XMP/设置面收全九值。不逐项扫非法串（解析分支
  由实现覆盖，挂账；B111 同款挂账）。
- `json!` 不能表非有限 float（折成 null）：`opt_levels` 的有限检查是防御性
  的，wire 层已拒；门内以注释登记，未立专项用例。

## 8 风险

- 中性档逐位相等依赖双方同量化：float 表直存（无 u16 量化），任一侧改公式即红。
- `preserve` 未知码读平均是上游 else 的逐字行为；CLI/XMP 侧 0..=6 拒绝，未知码
  只经 params Map 到达（门 unknown=99 覆盖）。
- 独立臂 alpha：门按「就地等价」断直通；若未来产品链改非原地，门先红（预期守卫）。
- 零宽三元组排除在像素门外（C 的 `(int)` 上溢未定义）：表格门仍钉其 `pow` 腿；
  若上游改退化语义，两门分别报警。

## 9 自审处置

`B112-review.log` 首行 `PASS / 0 error + 2 minor`（编号与计数 1:1，报告照抄）：

| # | 意见 | 处置 |
|---|---|---|
| M1 | `table_index` 行注引错行（1316/:1342，实为 1322/:1350） | 收：改注 `1322/:1350`（上游 `grep 0x10000ul` 实测 1322/1350；实现零动） |
| M2 | `mult` 行注引错段（1300-1302，实为 1285-1288） | 收：改注 `1285-1288`（`sed 1285,1288p` 实测；实现零动） |

注记（日志原文，非 findings）：N1（§5/§9「待填」为 lane 待跑项，现已填；
61MP 内存线为程序性门）；N2（门未逐字打印 `negotiate`/`ColorStep`，
与 B11-1 同式「成功渲染蕴含转换」，不单列问题）。
自审后重验：`cargo fmt --check` 净 + `rgblevels_oracle` 5/5 +
`lightamer-cli --lib` 77/77（注释改动，实现零动）。

## 10 验收清单

- [x] 设计节 + 设计评审 GO（初评 `NO-GO / 11 issue` → 修订 → 复审 `GO / 0 issue`）
- [x] 对照架纯追加（24 模块 `--check` 全绿；`--pincheck` OK；既有入口零改）
- [x] 模块的 `commit` / `process` + 表与 `inv_gamma` 的逐位门 + `process` 的逐位门 + XMP 往返与 golden
- [x] 22 MP 整链门三变体 ×3 绿（最佳偏移全 (0,0)，读数三轮逐位相同）
- [x] 全套校验（1401/0/42；failed 必须 0）
- [x] 自审 PASS（0 error + 2 minor，已处置）+ 退出四步（本节）
