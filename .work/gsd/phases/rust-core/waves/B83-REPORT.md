# B8-3 lens 对照架批报告（Lensfun 路径 + 手动暗角 + 派发/生命周期）

> 状态：设计评审中。基线 HEAD `723381cc`；`rust-test.sh` 基线 passed **1201**。

## 0 结论头

对照架落地：`lens` 清单 24 行 + `interpolation` 追加 1 行（272→297，`--check`/`--pincheck` 全绿）、`csrc/lens_tu.cpp`（C++17，链自建 lensfun 与钉子数据）、桩最小扩展（真 pthread 锁）、Rust 边界（`NailDb` + 4 类入口）、16 测全绿（含隔离 marker 阳性对照）。设计评审三轮收敛（首轮 NO-GO/14 → ROUND2 NO-GO/2 → ROUND3 GO/0）。**已知的红（单测，非本批逻辑）**：`demosaic_oracle::patternless_rcd_runs_on_zero_filters` 在本批树上确定性红——根因已定位到上游原生的 `demosaic_ppg` 主循环栈变量 `color[2]` 未初始化（`ppg.c:85`，对照架逐字镜像；filters=0 时全像素 c==0，垃圾蓝经 second loop 污染边框），本批必需的 `dt_image_t` 扩展改变栈布局使其由 benign 转 malignant；属红线外文件，**未修**，证据链见 §9。中断恢复：工作区应仅见本批文件改动（§14 验收清单列出全部）。

## 1 设计（先行）

上游 `src/iop/lens.cc` @ `0217b5f1d5`（blob `74a50f10`，5209 行）实读；行号起止均大括号配对核过。

### Q1 抽哪些、不抽哪些

`lens` case 24 行（22 lens.cc + `math.h:184-207` hypotf_refined + `utility.c:359-363`
dt_strlcpy_to_fixed）+ `interpolation` case 追加 `interpolation.c:502-574` 一行 → 272→**297**。
lens.cc 范围：类型 `51-52,67-284`；辅助 `330-380,405-428`（跳 GUI 专用 `_shading_overcorrected`
382-403）；`_get_modifier 1012-1057`；`_get_autoscale_lf 1059-1102`；网格 `1104-1392`（注释+4
defines+eval/finite/build/row/free/release/grids）；`_process_lf 1394-1643`；tiling_lf
1833-1846；distort 正/反 1848-1887/1889-1927；mask 1930-2010；modroi 2012-2118；commit_lf
2120-2237；暗角三段 2240-2305；commit_vig 2930-2943；tiling_vg 2958-2969；modroi_vg
3345-3352；process 3355-3401；派发五段 3504-3598；method+commit 3602-3670；pipe 对
3672-3694；sanitize 3782-3811；defaults **3813-3931（函数中段，GUI 尾 3933-3949 不抽——除
TU 补一 `}` 外逐字；首个中段截断先例，`.inc` 非独立可编译；行为等同 `g==NULL`）**。不抽：
`legacy_params`（B12）、全部 OpenCL 段、内嵌元数据 11 段（A-36）、`init_global/cleanup_global`
（胶水代管 DB）、GUI（3971 起）。
`_interpolate_linear_spline` 仅 md 路径用（12 处调用全在 2337-3344 内），不抽。
TU 内 7 个只中止桩：`_commit_params_md/_tiling_callback_md/_distort_transform_md/
_distort_backtransform_md/_distort_mask_md/_process_md/_modify_roi_in_md`（签名照抄定义行；
注意 lf/md distort 签名差异，桩照 md 行抄）。版本锁：TU 胶水复刻上游 guard 表达式查
`LF_VERSION`（`#if LF_VERSION >= 0.3.95 #error`，锁 0.3.4 `Initialize` 旧臂；`LF_0395` 是
lens.cc 自定宏、lensfun 头零命中，不能查它）。`G_BEGIN_DECLS` 省略后逐字函数取 C++ 连接、
TU 内自洽，`oracle_lens_*` 入口 `extern "C"`（boxmean 包法）。
共享 `.inc`（cacorrect 式显式 `#include`，清单仍归属主模块）：`highlights_simd`（唯一供
`DT_ALIGNED_ARRAY` 者）+ `alloc_align_float`（5 行最小）+ `highlights_hash/thread` +
`mixf`（grid_row 用）+ `pipe_type_enum→pipe_predicates+temperature_preview_pred` +
`interpolation_{types→border→mirror→kernels}` + 新 compute_sample（此序）。
**compute_sample 编进 lens TU 而非 finalscale TU**：依赖全 static/宏、无全局冲突、旧 TU
零触碰（红线）；lens TU 单 owner，后 TU 再含即重定义。C++ 调 C 全局：TU 内 `extern "C"`
声明 `dt_interpolation_new`（签名按 `interpolation.h:108`，实现时抄行）。

### Q2 库的生命周期、线程与 locale

垫片 diff（只增）：`dt_image_t` += 8 exif 字段（`char maker[64]/model[64]/lens[128]` +
`float crop/aperture/focal/distance` + `int correction_type`，照 `image.h:277-293`）；
`dt_iop_module_t` += `void *global_data`；`dt_darktable_t` += `dt_pthread_mutex_t
plugin_threadsafe`（release 形单 `pthread_mutex_t`）+ lock/unlock 胶水（pthread 直调）+
`darktable` 初值补 `PTHREAD_MUTEX_INITIALIZER`；`typedef void GtkBox`；`typedef int
dt_dev_pixelpipe_display_mask_t`；`dt_get_debug_wtime` 胶水（恒 `0.0`，对应 `unmuted` 恒 0）。
Rust 侧 **`NailDb`** RAII（≠产品侧 `LensfunDb[Send+Sync]`，显名防混）：
`oracle_lens_db_load(dir)`（`new lfDatabase` + `LoadDirectory`，bool 验真）/`unload`；
每测一库，进程无共享库。**装载串行化**：解析期切全局 `LC_NUMERIC`，装载走 Rust `static
Mutex`（find/apply 不碰 locale；`MLSTR_LOCK` 在零 `lf_mlstr_get` 下不触发）。逐字 lock/unlock
对（10+ 处）由真锁原样串行 Find*/modifier 创建。`lf_free` 配对逐字（含 `lf_free(cam)`
空指针直调，`free(NULL)` 安全）。默认搜索审计模式（实现批实跑贴命中）：`grep -rn
"\.Load(\|LoadDirectory" crates/lightamer-oracle/csrc crates/lightamer-oracle/stubs` 期望仅
`db_load`（显式钉子目录）与 `default_db_stats`（隔离子进程）命中。locale：非 GUI 范围零
`lf_mlstr_get`；不跑双 locale（同代码路径必同值）。C++17 指派初始化（autoscale 1078-1090，
嵌套 `.custom_tca.Model` 首字段与头一致）：首编即验贴证；预案仅 (a) lens TU 升 c++20
（(b) 改顺序构造失逐字，否决）。

### Q3 重采样

compute_sample 见 Q1。`dt_conf_get_string_const("…pixel_interpolator_warp")` 桩**保持返回
`""`**（零改动）：逐字 `dt_interpolation_new` 走回落臂得 `DEFAULT_WARP=BICUBIC`，与直接命中
`"bicubic"` 同一指针（`dt_interpolator[1]`）；run/mask 入口回读 `itor->id` 作探针，门钉
`BICUBIC`。隔离配置目录的对照二进制同理得 bicubic（config 默认 + 缺失回落双保险）。

### Q4 网格缓存与线程局部缓冲

每入口 `init_pipe→commit→work→cleanup_pipe` 完整一轮；除 `data`/`grids`/行缓冲（堆）外全栈
上（壳 <1KB；`data_t` ≈2.7KB 在 `calloc` 堆）；grid_cache 跨调用恒空 = 上游"提交后首次跑"。
`dt_hash` 是逐字 DJB2（hash.inc），跨进程确定；入口 `memset` 参数消填充不定。
`DT_OMP_FOR` 桩恒串行 = 上游无 OpenMP 构建；**无串行/并行双测**（桩不支持两种，任务书允略）。

### Q5 Rust 边界（纯数据进出，`OracleError` 复用，`area_of` + 缓冲长 + ROI 界 + NUL 扫描）

`lens_defaults`（8 事实 + `correction` 整型→10 结果：lens/camera/crop/aperture/focal/scale/
modify_flags/distance/target_geom/method；字符串走逐字 `dt_strlcpy_to_fixed`（`g_strlcpy`
截断+NUL）；0 腿钉默认表，非 0 腿钉 method 翻 EMBEDDED）；`lens_commit`（全参数×2 套——
has_been_set=0 腿要 defaults→结果：method/去 TCA flags/params_hash/v 三件/机身镜头命中/
crop/focal/aperture/distance/target_geom/do_nan_checks/tca_override + `_get_modifier`
mods_done + `_get_autoscale_lf` 值；仅末字节 NUL 保底，无 strlcpy）；`run_lens`（params+
facts+ROI 对+4ch 平面→平面 + mods_done/autoscale/grid 双步长/filter id）；
`lens_roi_in/lens_tiling/lens_distort(+back)/lens_distort_mask`；`lens_sanitize`（覆盖空串/
单侧 ` or `/` (`，上游 NULL 相减 verbatim 不修）；`nail_db_stats`（计数 + R5 查询）供隔离
比对。`NailDb`：`Send` 非 `Sync`（C 锁只保片段内对，不保句柄跨线程共享）。

### Q6 隔离测试

自 spawn（测文件根函数，`--exact` 裸名即全路径）：父建空 tmp `T`，**只写一个 marker XML**
（`T/lensfun/oracle-marker.xml`：单机身 `ORACLE / ISOLATION PROBE`，零镜头），调当前测二进制
`--exact lens_isolation_nail_equivalent --nocapture`，子环境
`ORACLE_LENS_ISOLATION_CHILD=1` + `XDG_DATA_HOME=T`；子跑 `default_db_stats`（裸 `Load()`
+ 计数 + R5/7RM5/X2D/probe 四查询）打印 `ORACLE_LENS_STATS` 即退。断言：子机身数 ==
钉子显式装载 +1（marker 阳性对照：证子确读 `T/lensfun`；若 XDG 被忽略读真用户目录则无
marker → 恒 FAIL，不空转）且镜头/卡口数相等、R5 与 7RM5 双边命中、X2D 双边未命中、probe
仅子命中。原理：`Load() = timestamp 胜者 + LoadDirectory(HomeDataDir)`（database.cpp
93-126）；main（OUT_DIR `share/lensfun/version_1`，cmake 195-197 无条件安装，与钉子同源）
恒胜出供钉子字节，`T/lensfun` 恒叠加（复审 ROUND2 实证：双份去重后恒等，故 56 文件拷入
方案作废）；system（`/var/lib/lensfun-updates`，macOS 无）恒缺席。`NO_DATA` → **SKIP 传过
并标覆盖缺口**（防御口）。`user_snapshot_differs`（`#[ignore]`，不设 XDG，只报 X2D 命中）
**只写不跑**，注释写明塔台一次性核对用（与本测配对：本测钉"隔离==钉子"，塔台侧证"不隔离≠
钉子"）。

### 评审意见 → 处置（首轮 NO-GO/14 → 复审 ROUND2 NO-GO/2 → 本轮修订待 ROUND3）

| # | 严重度 | 处置 |
|---|---|---|
| E1 | error | 采 (a)：垫片加 `dt_get_debug_wtime` 胶水（恒 0.0），见 Q2 垫片 diff |
| E2 | error | lens TU 内 `extern "C"` 声明 `dt_interpolation_new`（签名抄 `interpolation.h:108`），见 Q1 末/Q3 |
| E3 | error | 垫片补 8 exif 字段 + `global_data`（Q2）；`correction` 作整型入参（0 腿 + 非 0 腿），见 Q5 |
| E4 | error | ROUND2 未关闭→再处置：Q6 重写为 marker 阳性对照（子==钉子+1，不空转）；56 拷入作废（main 恒供钉子字节，复审实证）|
| M1 | minor | 11→12 处，结论不变 |
| M2 | minor | 首编即验贴证；预案仅升 c++20（改构造否决），见 Q2 末 |
| M3 | minor | 共享 `.inc` 定文件 + 定序 + 改"cacorrect 式显式列"，见 Q1 |
| M4 | minor | 垫片 diff 全列（struct + 锁胶水 + 初值），见 Q2 |
| M5 | minor | 截断归属改 defaults；sanitize 覆盖单侧/空串、verbatim 不修，见 Q5 |
| M6 | minor | "除 TU 补一 `}` 外逐字" + 首个中段截断先例注记，见 Q1 |
| M7 | minor | ROUND2 未关闭→再处置：版本锁改查 `LF_VERSION`（`LF_0395` lens.cc 自定，头零命中），见 Q1 |
| M8 | minor | 堆/栈表述修正（壳 <1KB + `calloc` 堆），见 Q4 |
| M9 | minor | 审计 grep 模式落设计，实现批实跑贴命中，见 Q2 |
| M10 | minor | 显名 `NailDb` ≠ `LensfunDb` + `MLSTR_LOCK` 注，见 Q2/Q5 |

## 2 清单与翻译单元

- `tools/extract.sh`：增 `lens` case 24 行（22 lens.cc@`74a50f10` + `math.h:184-207` + `utility.c:359-363`）；
  `interpolation` case 在 mirror 行后追加 `502-574|interpolation_compute_sample.inc` 一行（旧行零动，
  `git diff upstream/` 证纯新增）；总行数守卫 272→297。17 模块 `--check` 全绿 + `--pincheck` OK。
- `csrc/lens_tu.cpp`（新建，~660 行）：boxmean 式 `extern "C"` 包 shim + `<lensfun/lensfun.h>` +
  `#if LF_VERSION >= 0.3.95 #error` 版本锁 + 共享 `.inc`（定序）+ TU 内 `extern "C"`
  `dt_interpolation_new` 声明 + TU-local tiling 结构 + 22 片段（含名改 `lens_*`）+
  默认值段后补 `}`（中段截断）+ 7 md 中止桩 + 12 `extern "C"` 入口（db load/unload/stats ×2、
  sanitize、defaults、commit、run、roi、tiling、distort、mask）。C++17 指派初始化首编即过
  （M2 实证：`cargo build -p lightamer-oracle` 绿，`nm` 见 12 `oracle_lens_*` + C++ 连接的
  compute_sample 单定义 + `dt_interpolation_new` 跨 TU 未定义待链接）。
- `build.rs`：cpp 构增 `lens_tu.cpp` + `.include(lf_include)` + 25 rerun 行；**seat 的
  `rustc-link-lib` 不向下游传播（仅 `-L` 到，首链全悬空为证），对照架自补 static lensfun
  + glib 两行**（lib 路径由 include 同级推导，注释写明耦合）。
- 旧 TU 零触碰（`finalscale_tu.c` 未加 compute_sample 的 include——lens TU 自包含其 static 依赖）。

## 3 桩的新增（只增）

- `dt_image_t` += 8 EXIF 字段（`maker[64]/model[64]/lens[128]` + 4 float + `int correction_type`）；
  `dt_iop_module_t` += `void *global_data`；`dt_darktable_t` += `dt_pthread_mutex_t plugin_threadsafe`
  （release 单 `pthread_mutex_t` 形）+ `stubs.c` 初值补 `PTHREAD_MUTEX_INITIALIZER`；
  `typedef void GtkBox`；`typedef int dt_dev_pixelpipe_display_mask_t`；
  `dt_get_debug_wtime` 恒 0.0 胶水；`dt_pthread_mutex_lock/unlock` **static inline 真锁**
  （垫片内联——out-of-line 版曾因二进制布局翻转一单测，见 §9；语义等价：同一互斥对象）。
- `dt_conf_get_string_const` 零改动：warp 键回 `""` → 逐字回落臂得 `dt_interpolator[1]`
  （门钉 `filter_id == INTERP_BICUBIC` 为证）。

## 4 Rust 边界

- `NailDb`（RAII，`Send` 非 `Sync` ≠ `LensfunDb`）+ `LOAD_LOCK` 装载串行；`LensDbStats`/
  `LensExifFacts`/`LensDefaults`/`LensParams`（24 标量 + `Default` 中性）/`LensFacts`/`LensRoi`/
  `LensCommit`/`LensRun`/`LensMaskRun` + 12 安全包装（`lens_db_stats`/`lens_default_db_stats`
  （`Ok(None)` = NO_DATA）/`lens_sanitize`/`lens_defaults`/`lens_commit`/`run_lens`/`lens_roi_in`/
  `lens_tiling`/`lens_distort`/`lens_distort_mask`）；形状检查 = `area_of` + 缓冲长 +
  ROI（正维 + 界内）+ NUL 扫描 + 全幅正维；`OracleError` 复用（`BadInput`/`Chain`）。
- 调用发射宏 `lens_call!`/`lens_call2!`（整调用发射——表达式位多参展开在 Rust 不成立，见实现注记）。
- 常量：`LENS_METHOD_*`/`LENS_MODIFY_*`/`LENS_MODFLAG_*`/`LENS_MODE_*`/`LENS_GEOM_{RECTILINEAR,
  FISHEYE}`/`LF_MODIFY_*`/`LENS_NAME_CAP`（`INTERP_BICUBIC` 复用既有）。

## 5 默认值表（先打印后钉；EXIF 值取 B81 §3，帧尺寸为各机身公开规格）

| 机身 | lens → | camera | crop | scale | flags | geom | 说明 |
|---|---|---|---|---|---|---|---|
| A7R5 | FE 50mm F1.2 GM | ILCE-7RM5 | 1.0 | 1.0116483 | 7 | 1 | 机身命中；scale≠1（模糊命中某支） |
| Z8 | Nikkor Z 14-24mm f/2.8 S | NIKON Z 8 | 1.0 | 1.0140821 | 7 | 1 | 同上（XML 无 `NIKON Z 8` 字面，模糊命中） |
| 5D3 | EF70-200mm f/2.8L IS II USM | Canon EOS 5D Mark III | 1.0 | 1.002001 | 7 | 1 | 同上 |
| GFX100S | GF45mmF2.8 R WR | GFX100S | **0.79** | 0.9999298 | 7 | 1 | crop 被库值覆盖（EXIF 0.8） |
| X-T5 | XF18mmF2 R | X-T5 | **1.534** | 1.002001 | 7 | 1 | crop 被库值覆盖（EXIF 1.5） |

- 五机 method 恒 1、distance 恒 1000.0（focus 0）、aperture/focal 原样回显（已钉）。
- 单色腿：5D3 + mono → flags=6（`DIST_VIGN`）；correction=3 腿：method=0（EMBEDDED 翻转钉住）。
- 一体机重查腿：Sony DSC-R1 + 空镜头 → lens 回写 `"DSC-R1 & compatibles (Standard)"`、
  crop=1.68、scale=1.001、geom=1（最短模型规则）。
- `_lens_sanitize` 9 串钉住：` or `/` (`/无/空串/位置 0 双例/双分隔符取早者双例。

## 6 用例表（合成 64×48 平面；哈希 = FNV-1a64@f32 bits；`--nocapture` 可重打）

| 用例 | 参数 | 输出哈希 | 探针 |
|---|---|---|---|
| all | R5 + RF50/1.8 全开 | `25d053c2e5ee74bd` | mods=0x0b autoscale=1.0027083 grid=8/1 filter=1 |
| dist-only | 同上 DIST | `cb959459fa0478bc` | 0x08 / 1.0017066 / 8/0 |
| tca-only | 同上 TCA | `0e8763e74a30c402` | 0x01 / 1.001 / 8/0 |
| vig-only | 同上 VIG | `f279c1b3a07371a3` | 0x02 / 1.0 / 0/1（无坐标格） |
| inverse | DISTORT | `daf8e0b0bd3fde32` | 0x0b / 0.99800295 / 8/1 |
| scale-1.2 | scale=1.2 | `5bee462beee8a9b8` | 0x2b（SCALE 臂）/ 1.0027083 / 8/1 |
| target-fisheye | geom=2 | `538424f273dc18e0` | 0x1b（GEOMETRY 臂）/ 1.0623456 / 2/1 |
| tca-override | 1.001/0.999 | `438bd6a65914e12d` | 0x0b / 1.0027083 / 8/1 |
| fish | E-P1 + Samyang 7.5 鱼眼 | `9929ff3ee03a1b15` | 0x1b / grid=1/1（步长收敛到 1） |
| r1 | DSC-R1 + 空镜头 | `0837dc18c605aaaf` | mods=0 grid=-1/-1（commit 跳过查找 → bypass，与输入逐字节等） |
| vig-only s∈{0, .25, .5, 1} | ONLYVIGNETTE | `0837dc18…/163286c5…/04ce5038…/35f2144f…` | mods=0 grid=-1/-1；s=0 恒等 |
| lf+vig | RF50 + v=0.5 | `fdb0b6f4269f9e4d` | mods=0x0b（先暗角后校正） |
| commit | RF50 | hash=`a33c35939b0286aa` | method=1 flags=7 v=[0,.5,.5] 双命中 crop/focal/aperture/dist=1/50/8/10 geom=1 nan=F tca=F mods=0x0b autoscale=1.0027083；hash 双跑稳定 |
| unset 腿 | method=2 + unset | — | method 保留、默认空名无命中、mods=0 |
| miss | 无名机身/镜头 | =输入（逐字节） | lens/cam=F autoscale=-1 mods=0 grid=-1/-1 |
| roi/tiling | RF50 全幅/子框 | — | 全幅 0,0,64,48；子框 16,12,32,24→14,10,34,26（外扩）；tiling lf=[4.5,1.5,0,4,1]、+vig 首项 5.5、vg=[2,1,0,4,1] |
| distort | 五点正/反 | — | ran=T；正 `[0.01724786, …]` 反 `[−5.16e−6, …]`（全值钉于测试）；vg 法 ran=F 点不动 |
| mask | 1ch 斜坡 | `cf4657ccd420d7d7` | filter=1 |

## 7 确定性

- 像素/探针双跑逐位等（`lens_determinism`）；commit hash 双跑等；`DT_OMP_FOR` 恒串行 =
  上游无 OpenMP 构建（无双测，任务书允略）；对照架测试连跑三遍（§9）。

## 8 隔离测试

- `lens_isolation_nail_equivalent`（常跑）：父拷 marker（单机身零镜头）入 `T/lensfun`，子
  `XDG_DATA_HOME=T` 裸 `Load()` → 子 949 机身 = 钉子 948 + 1、镜头/卡口 1304/49 相等、
  R5/7RM5 双边命中、X2D 双边未命中、probe 仅子命中。`NO_DATA` → SKIP 标缺口（本机未触发）。
- `user_snapshot_differs`（`#[ignore]`，**只写不跑**）：同构无 XDG 版，只报 X2D 命中；塔台一次性核对用。
- 钉子库形态钉住：948/1304/49（`lens_db_stats` + `nail_db_stats_shape`）。

## 9 全套校验命令与结果

- `Scripts/machine-guard.sh` → GUARD PASS（多次：设计前 free 72%、构建前 73%、校验前 73%）。
- `cargo build --workspace --all-targets --locked` → 0 警告 0 错误（2m47s）。
- `Scripts/rust-test.sh` → fmt OK + clippy OK + passed **1216**（`--no-fail-fast` 全量复核同数；
  基线 1201 −12 原 demosaic +11 现 demosaic +16 lens 新测；ignored 23 = 基线 22 + 本批 1；
  **1 失败** = `demosaic_oracle::patternless_rcd_runs_on_zero_filters`，见下专节；其余全绿）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 零警告；`cargo xtask layers`
  → 31 包 OK；`check-order-sync` → 97 模块 OK；`check-no-iop-names` → 4 根干净；
  `cargo deny check` → advisories/bans/licenses/sources 四项 ok。
- 17 模块 `extract.sh <mod> --check` → 全 OK；`--pincheck` → `PINCHECK OK`。
- `cargo test -p lightamer-lensfun` → 全绿（含 `homebrew_baked_database_matches_pin`）；
  `-- --ignored` → `homebrew_parity_probe_full` PASS。
- 七 `Scripts/rust-*-demo.sh` → 全 `ALL GREEN`。
- `develop_gate`（61MP release `--ignored`）→ **未跑**：`memory_pressure` 空闲 46%（< 55% 门），
  `swap` 已用 7.0GB（< 8.5GB 通过，但空闲项已判死）；按规则不跑、不重试、不杀他人进程。
- 对照架测试连跑三遍 → 16/16 ×3（零抖动；`static` 竞态类问题已消——旧入口 §3.7 已改
  `_Thread_local`，新入口本来就栈上）。
- 默认搜索审计：`grep -rn "\.Load(\|LoadDirectory" crates/lightamer-oracle/csrc
  crates/lightamer-oracle/stubs` → 仅 `lens_tu.cpp:284`（`db_load` 显式目录）与 `:324`
  （`default_db_stats` 隔离子进程）命中（M9 关闭）。

### 唯一红的证据链（`patternless_rcd_runs_on_zero_filters`）

- 现象：全二进制跑（串行亦然）确定性红；单测 3/3 绿；基线树（`git stash` 全量回退）3/3 绿；
  本批树 clean rebuild 后仍红。二分：§3.7 回退→红；shim+stubs+build 回退→绿；仅 build
  回退→红；仅 stubs.c 回退→绿 1/1（后证为抖动，见下）。
- 污染方向（临时插桩，事后还原）：产品侧整平面哈希单跑/全跑一致（`09418ae149b690bf`），
  oracle 侧变化（`09418ae149b690bf`→`5c71c8fe55f4aaf6`）；1526 失配 lane **全在蓝色通道、
  全在 PPG 边框带**（RCD 写回区 [9..55] 零失配），首失配像素 (2,4)。
- 根因：`demosaic_ppg` 主循环 `dt_aligned_pixel_t color;` 未初始化（`ppg.c:85`，上游原生，
  `git show 0217b5f1d5:src/iop/demosaicing/ppg.c:85` 取证为同款裸声明）；c==0 像素永不写
  `color[2]` 却全通道存回；second loop 从尚未处理的下行邻居读回这些垃圾蓝并传播；
  filters=0 时全像素 c==0，污染最大。本批必需的 `dt_image_t` 扩展（+280B 栈帧）改变栈垃圾
  字节，使其由 benign（基线恰绿）转 malignant。属红线外文件（demosaic 片段/入口），**未修**。
- round-4 的 1 次绿为抖动（同配置复跑 10/10 红；栈垃圾偶 benign）。
- 建议后续：独立 UB 修复 lane（`color` 置零初值；动逐字节片段，需塔台裁决 manifest 流程），
  或至少为该用例加 MSan/Valgrind 门。

## 10 偏差（任务书预判 vs 实读源码）

- D1 `_interpolate_linear_spline`：仅 md 路径 12 处调用（任务书说"核一下"、评审纠 11→12），不抽。
- D2 `dt_conf_get_string_const` warp 键：桩返回 `""` 即经逐字回落得 bicubic，**零改动**（任务书建议恒返
  `"bicubic"`，等价但多此一举）。
- D3 旧 TU 零触碰：compute_sample 编进 lens TU（自包含 static 依赖），未进 finalscale TU——比任务书
  "清单只许追加一行"更严（连 include 都没加）。
- D4 `NailDb` 不复用 `LensfunDb`：后者无裸指针出口且为产品 crate（零 diff 红线），对照架自管句柄。
- D5 Q6 隔离断言重写两轮：空 XDG 方案（E4：main 恒有数据，空转/恒 FAIL）→ 拷钉子方案（ROUND2：
  双份去重恒等，拷入失败亦 PASS，空转）→ marker 阳性对照（终案：失败恒 FAIL，无空转）。
- D6 版本锁查 `LF_VERSION` 不查 `LF_0395`（后者 lens.cc 自定，头零命中；M7）。
- D7 `dt_image_t`/`dt_iop_module_t`/`dt_darktable_t` 扩展 + `GtkBox`/display-mask/`dt_get_debug_wtime`
  桩：任务书 §1.10 只列"缺"，实现列全（E3/M4）。
- D8 seat `-l` 行不传播：任务书/B8-0 假设"自动传播"，实测仅 `-L` 到，对照架 build.rs 自补（见 §2）。
- D9 探针守卫：失配镜头上调 `_get_modifier` 会崩（上游永不调），探针加 bypass 守卫报 0（实现中发现）。
- D10 `params` 兼任 `default_params`（run 系入口）：文档化 aliasing，distinct-defaults 腿只钉于 commit。
- D11 五机身默认值全命中（含 XML 无字面的 Z8 与钉子缺镜头的 A7R5/5D3——模糊匹配所致；scale 非 1 恒成立）。
- D12 GFX/X-T5 crop 被库值覆盖（0.79/1.534 ≠ EXIF 0.8/1.5）；R1 空镜头 commit = bypass（commit 不查空名，
  与 defaults 的重查腿区分）。

## 11 挂账

- B8-4：`lens` 模块转写（本批边界即对照面）+ `TILING_FULL_ROI` 分支 + 产品门 + 广角演示。
- `legacy_params` 归 B12；内嵌元数据路径不做（A-36）；`user_snapshot_differs` 塔台一次性核对。
- demosaic PPG `color` 未初始化 UB：独立修复 lane（见 §9；本批未碰）。
- `RawFacts.p_width/p_height` 注释"Full width before crop"改裁剪后（B83-preflight 记 B8-4 顺手）。

## 12 风险

- demosaic 单测红随批交付（§9）：后续任何改堆栈布局的提交都可能翻转其红绿（好坏皆可能），直到 UB 根治。
- 钉子库演进：948/1304/49 与 R5/7RM5/X2D 探针钉死当前子模块钉点；lensfun 重 pin 须同步更新本批 pins。
- `NailDb` 故意 `!Sync` + 进程期装载串行：B8-4 若搞并行提交须自持串行（对照架只保证片段内锁）。
- 隔离测试依赖 main==钉子同源（OUT_DIR 安装）：构建布局变更（prefix/分卷）须重审 §8 论证。

## 13 自审处置

自审结论：`PASS / 0 error + 2 minor`（`B83-review.log`，复审日志原文不动）。2 条当批全处置：

- M1 `lens_defaults` 缺 `check_full` → 加 `check_full_dims`（`check_full` 改调它）+ defaults 首行检查
  + 边角测试两断言（0 维/负维拒收）。
- M2 C 五入口 out 指针防御缺失 → commit/run/roi/distort/mask 补全 out 指针 `|| !out_…`（与
  defaults/db_stats/tiling 同形；Rust 侧恒传有效指针，不可达）。
- 处置后重跑：fmt OK + 全仓严格 clippy 零警告 + lens_oracle 16/16 绿（§9 终轮数）。

## 14 验收清单

- [x] 设计先行 + 三轮评审收敛（首轮 NO-GO/14 → ROUND2 NO-GO/2 → ROUND3 GO/0，见 §1）
- [x] 清单 25 行 + 翻译单元 + 桩 + Rust 边界（§2–§4）
- [x] 默认值表五机身 + sanitize + 单色/内嵌/一体机腿（§5）
- [x] 三校正/暗角/几何/失配/确定性/边角/隔离 16 测全绿 + 三遍（§6–§8）
- [x] 全套校验（§9；1 已知红单列，余全绿）
- [x] 文档五处纯追加（README/MANIFEST/LICENSE-AUDIT §32/NOTICE/ORACLE-BASELINE §8）
- [x] §3.7 static→_Thread_local（独立自洽提交，19 行 qualifier）
- [x] 自审 PASS + findings 清零（§13，2/2 当批处置 + 重跑）
- [x] 双提交（`refs #32`，不 push）+ 临时产物清理
