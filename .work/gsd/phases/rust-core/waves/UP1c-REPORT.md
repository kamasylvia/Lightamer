# UP1c 报告：highlights 追到 `679d594f5d`（换钉收尾）

lane UP1-c（omp）。HEAD 起点 `8d77814f`（UP1-b，已亲核，无塔台后记账提交）。
工作树里塔台未提交的改动（`UP1c-prompt.md` 等）一律未碰。
上游基线 `679d594f5d`（`Lightamer-rust-spike/refs/dt-master` 的 `HEAD`，
只读；`github/master` 未读；`darktable`/`darktamer` 工作树未读）。
行号无前缀指新钉下的文件。全程取样只用
`~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`；
用户照片库未读未列，`Cloud Drive` 下未写一个字。

结论：`highlights` 六个方法全追到基线。对照架 41 个片段换钉（删
`oppstate`、加 2 个 wb 辅助），`--pins` 只剩 `679d594f5d`（+ rawspeed），
`--pincheck` 断言收紧为零等待。转写跟了 11 条可见提交 + 缺口段 2 处
（ring-8 膨胀笔误、`init` 空检查；见 §一末）。对照门断言零放宽；
期望值变化 3 处，逐条有归因（§五）。内存重测两数与旧声明相符，
声明不动。

## 一、归类表（`release-5.7.0..679d594f5d`，33 条可见 + 缺口段）

逐条读 `git show` 的 diff 归类。拿不准按「跟」处理：`efd77b42de`
按跟登记（零改动，见依据）。

| 提交 | 标题 | 归类 | 依据（读 diff 说的） |
|---|---|---|---|
| `8dc85d38b1` | Various fixes for highlights opposed and segmentation | 跟（CPU）+ OpenCL（不跟） | CPU：对向法求和改 double/int（逐位行为变）、`_raw_to_cmap` 加高钳制、掩码拆 `mask`/`omask`、精确 `msize`；分割 `cube_coeffs` 折入校正（此前漏乘，错随 WB 变）、populate 改步进网格 + bayer 对齐、计数改 int。OpenCL：`basic.cl` + `process_opposed_cl` 改 CPU 回读求和，不跟 |
| `8482e4cff2` | Code update for opposed highlights | 跟（CPU 结构）+ OpenCL（不跟）+ 界面（不跟） | CPU：`_process_opposed` 丢 `quality` 形参（缩略图低质路删除，恒全算）、文件静态 `img_opp*` 缓存搬进 GUI 结构（无头恒重算，与对照架每跑复位同语义）；`basic.cl` + `process_opposed_cl` 不跟；GUI 结构字段随抽取走（无 GUI 行为） |
| `5254c02ef4` | Fix opposed initial masks | 跟（CPU mosaic）+ OpenCL（不跟）+ 不做（linear 腿） | CPU mosaic：初始掩码循环补全（末行末列此前跳过）+ 越界 3x3 守卫 + 膨胀安全门 `mwidth-4`→`-3`；`basic.cl` + CL 侧 `iwidth` 不跟；linear 路同提交改动不做（A-27） |
| `997a26cc3b` | Fix highlights segmentation best candidate selection | 跟（像素腿）+ 界面（可视化腿不跟） | `_calc_weight` 改归一化中值式（过 clip 权重归零，此前恒 ≥1）+ 候选格置 `DT_SEG_ID_CANDIDATE` 位；CANDIDATING 可视化腿改读该位（无蒙版，不跟） |
| `fd7ddaf7cc` | colorcalibration also for manual wb (#20304) | 跟（管线）+ 界面（不跟） | highlights 读侧改 `pipe->wb` + `dt_dev_wb_get_rgb_correction` 辅助（含 1e-6 门）；`_opposed_hash` 不再折 late；clip 重加 `temperature.enabled` 门。temperature.c 的 200+ 行 GUI（UP1-b 已归类）不跟 |
| `41db6dfd1a` | apply the late WB correction only where white balance ran | 跟 | 三处读侧（clip CPU/CL、对向、分割）改 `dt_dev_wb_late_correction`（enabled && flag）；此前 commit 后关 WB 会误校正。CL 侧同式，不跟 CL |
| `36abf2dd8b` | Fix chroma late_correction if temperature is disabled | 跟 | clip 两处读侧去 `enabled` 门（改由 temperature 发布侧清 flag，UP1-b 已跟）；基线净语义 = 辅助函数门，转写照基线 |
| `93c8f6efaf` | Let's cleanup the highlights parameters | 跟（params v5）+ 不做（legacy 转换） | 参数结构删 `blendL`/`blendC`（v4→v5，`memcpy` 提交数据变小）；v4→v5  legacy 转换不做（A-12） |
| `efd77b42de` | Security patch from Claude Code. (#22297) | 跟（已覆盖，零改动） | commit 加未知 mode → clip 钳制（防 `clip_magics` 越界）。本管线 `parse_mode` 对非法 mode 分类型拒绝（不断错、不静默转 clip，UP1-b 同款纪律），钳制不可达；对照门恒传合法 mode |
| `2e1ea7c6d7` | Fallback to highlights clipping for bayer4 images | 跟（commit）+ 界面（不跟） | commit 加 `is_4bayer → CLIP`（`RawFacts.four_bayer` 可表达，两侧同跟）；`gui_changed`/`reload_defaults` 三处不跟 |
| `1a4c3687a2` | Move loop-invariant calls out of the loop in laplacian HL reconstruction | 跟（重构，零行为变化） | `splitmix32(1337/666)` 提为循环外常量（纯函数同值）。转写保留逐像素调用（同值），重构后对照门逐位相等即证明 |
| `a42d70c8bc` | Auto-disable opposed highlights for unclipped raw images | 界面（不跟） | 经 GUI 信号关模块（`gui_data` 双字段 + `_ui_pipe_done` 置 `enabled=FALSE`）；opposed.c 三处 hunks 全在 `gui_attached` 临界区内。提交数据零改动 |
| `5aeb8d4f14` | Fixes (1) use of dt_iop_gui_enter/leave_critical_section | 界面（不跟） | mask-mode 读加 GUI 临界区；`commit_params` 的 `process_cl_ready` 改动在 GUI 门内 |
| `8c2056d3c4` | Improve obsolete pipecache handling | 界面（不跟） | 两处 GUI 回调 `reprocess_center` 加参。像素零改动 |
| `2732e39c5f` | highlights: OpenCL for inpaint opposed on linear raws | OpenCL（不跟） | highlights.c 全是 `process_cl`/kernel/`process_cl_ready`；opposed.c +156 行全在 `#ifdef HAVE_OPENCL` 内 |
| `8e2295a6c2` | Merge branch 'opencl-highlights-opposed-linear'（合并提交） | OpenCL（不跟） | 与第一父的差 = `2732e39c5f` 内容。同上 |
| `7e05eefb95` | Fix OpenCL opposed unclipped branch | OpenCL（不跟） | 全在 `process_opposed_cl` 内 |
| `ac9c9ac199` | Fix two OpenCL laplacian hightlight bugs | OpenCL（不跟） | 四 hunk 全在 `process_laplacian_bayer_cl` 内 |
| `4a3219b1af` | Fix OpenCL laplacian highlights | OpenCL（不跟） | laplacian 侧全是 CL ping-pong 累加器；highlights.c 一处系 `tiling_callback` 的 `factor_cl`（对照架不分块，不抽） |
| `4c5cf106dc` | OpenCL highlights laplacian fixes | OpenCL（不跟） | 全是 CLARG/缓冲尺寸（CL 侧） |
| `abf7dcd095` | opencl: move the image2d_t bilinear resampler into bilinear.cl | OpenCL（不跟） | kernel 搬移 + `process_laplacian_bayer_cl` 调用点；highlights.c 三处系 global 结构/`init_global`（CL） |
| `d3e1441978` | OpenCL fast tiling fix plus maintenance | OpenCL（不跟） | `process_cl` 内 dispatch 尺寸加 `const` |
| `74538a6c33` | highlights: test each channel against its clip in the linear opposed mask | 不做 | 只改 `_process_linear_opposed` 的掩码循环（linear RAW，A-27，无此输入路） |
| `74c9ea769b` | Avoid highlights rastermask exporting if not consumed | 不做 | 光栅谓词换名（piece → module 变体），只喂 `_provide_raster_mask`（无蒙版，不做；对照架桩随改名跟进，见 §二） |
| `a3755d0d3e` | highlights: fix out-of-bounds read converting v1/v2 params | 不做 | 只改 `legacy_params` 的 v1/v2 结构（A-12，不转写） |
| `4769e85ed2` | common: give every OpenMP parallel region an explicit thread count | 无关 | segbased 一处 pragma 加 `num_threads`。串行语义不变，转写无 OpenMP |
| `d63f1023a3` | Fix possible compilation error for opposed | 无关 | 掩码循环去 `collapse(2)`（编译修复）。串行语义不变 |
| `cf76d9ea14` | Post demosaicer downscaling | 无关 | highlights 文件内仅注释 typo + `omask`/`mask` 释放位置 + alloc-fail 日志分支（`free(NULL)` 等价）。功能主体是新模块 `demosaicscale.c` + 管线序，不碰 highlights 像素 |
| `b75a5caa53` | Let's remove some superfluous log messages | 无关 | 三处 `dt_print_pipe` 加 `VERBOSE`。像素零改动 |
| `39df8424e6` | Remove unused <assert.h> from source files | 无关 | highlights.c 删 include + 重排。零行为 |
| `fdc1e0ed40` | Security patch from Claude Code. | 无关 | 加 mode 钳制，随即被 `3066f48caf`  revert，净零（最终钳制经 `efd77b42de` 落定，见上） |
| `3066f48caf` | Revert "Security patch from Claude Code." | 无关 |  revert 上条，净零 |
| `bf9320a523` | desktop file: fix StartupWMClass to match actual app_id | 无关（日志 artefact + 浅克隆边界） | `bf9320a523~1` 非法（与 UP1-a/UP1-b 同类 graft 假阳性）；且该提交无父提交，是本克隆的浅边界（见下） |

塔台预期（对向法大头约 590 行、晚校正/wb 读侧/分割候选/初始掩码/自动停用/
缩放/小波重构各条）与读 diff 结果一致，惟三处需正：`lch.c`/`inpaint.c`
两钉逐字节相同（非「空白差异」）；`cf76d9ea14` 未改动缩放语义（仅注释与
日志）；`a42d70c8bc` 纯界面（未动提交数据，不跟）。

缺口段（浅克隆边界之下，无可见提交）：`bf9320a523` 无父提交，
`release-5.7.0..bf9320a523` 约一个月历史在本克隆不可见（`git log` 止于
该提交；`blame` 落边界）。`git diff release-5.7.0..bf9320a523` 显示该段
净效果（highlights 文件集）：`opposed.c` 掩码 round-4→8 + `dt_calloc_align_type`
→`dt_calloc_aligned` + 日志 roi 置空（后三者中前两者被 `8dc85d38b1` 的精确
`msize`/独立缓冲覆盖、日志属化妆，零残留行为）；`segmentation.c` ring-8
膨胀笔误修复（`img[i-w7+6]`→`img[i+w7+6]`，真行为变化，已跟，见 §三）+
`init` 空检查补 `tmp`/`val1`（已覆盖，转写逐分配判错）+ 版权年 2023→2026
（文件头同步）。共享头另有 `darktable.c`/`darktable.h`/`dwt.h`/`pixelpipe.h`
改动（超出归类表文件集；抽取直接取基线字节，不受影响）。

## 二、对照架换钉（40 → 41 片段，零等待）

- 清单：highlights 节 40 行全换 `679d594f5d`（pending 清零）− `oppstate`
  （上游 `8482e4cff2` 删除文件静态缓存）+ 2 新行：`highlights_wb_correction.inc`
  （format.h:41-55）、`highlights_wb_late.inc`（format.h:98-108，
  UP1-b 交接的两函数，行号亲核）。`pipe_type_enum.inc` 同波换钉
  （pixelpipe.h:41-60）。总数门 90 → 91。
- `--pins` 输出（终态）：
  ```
  fragments by version:
    dt|679d594f5d: 90
    rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
  fragments by module and version:
    highlights|dt|679d594f5d: 41
    hotpixels|dt|679d594f5d: 12
    rawprepare|dt|679d594f5d: 14
    rawprepare|rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
    temperature|dt|679d594f5d: 23
  ```
- `--pincheck` 收紧为零等待断言：任一 `pending=` 或非 `NEW_PIN` 的 dt 行
  即逐行报错 exit 1（UP1-a 的允许集退役）。输出：`PINCHECK OK: all dt
  fragments at 679d594f5d`。
- 字节结论：`git diff upstream/` 动 19 文件 + 2 新文件 + 1 删除。
  纯搬家（两钉逐字节相同，只换钉）：`lch`、`inpaint` 整文件，
  `magics`、`fcn`、`alloc`、`hash`、`aligned`、`fast_pred`、`ds`、
  `bspline`、`dwt`（文件 blob 变，抽取范围字节同）、`bilinear`、
  `noise`、`boxfilters`、`boxmean`、`imgbuf`（1 行提示调用换名除外，
  见下）、`thread`、`math`、`distance_h`、`gauss`（范围移位）、`poisson`。
  内容变了：`types`（v5）、`roi`（注释 typo）、`clip`、`process`、
  `commit`、`pipe`（行号）、`opposed`、`refavg`（int 计数，同值）、
  `copy`（OMP 宏换名 + `copy_image_roi` 快路径加非负门）、`laplacian`
  （1a4c）、`boxmean_tpl`（去 `assert.h`）、`imgbuf`（提示调用换名）、
  `simd`（SIMD 通道宏 + 循环宏）、`segmentation`（注释 + 候选位 +
  缺口段两修复）、`segcand`（权重式 + 候选位）、`segbased`（校正/cube/
  网格）、`distance`（OMP 区加显式线程数，无 OpenMP 下空）、`segmath`
  （hypot 守卫换名 + scharr 十六进制常量 + 尾调改直接 `hypotf`
  （精确腿下空操作），同值，已用 Python 验 `47/255`、`162/255`
  正确舍入相等）、`fill`（OMP 宏换名）、`pipe_type_enum`（重排）。
- TU/`chain.c`/`glue`/桩（与 UP1-b 交接逐项对应）：
  ① TU 删 `oppstate` include + `oracle_highlights_reset_opp_cache`
  （Rust 侧锁与 `with_fresh_opp_cache` 同删；README 两行替身表同步）；
  ② TU 加两 wb include（`simd` 之后，`for_three_channels` 已就绪）；
  ③ `chain.c` 删 late 桥接行，`StateOut.temp_late` 改读 `pipe->wb`
  （pair 仍报 `dev->chroma`，temperature 门不动）；
  ④ glue `oracle_highlights_fill` 删两 blend 形参（`HlParams` 同删，
  全部构造点同步）；
  ⑤ shim 加 `DT_OMP_FOR_CAP_THREADS`（空）、`dt_image_altered`（abort，
  GUI 块内不可达）、`dt_iop_is_raster_mask_used`（FALSE，改名跟进）；
  删 mipmap/config 三桩 + `dt_mipmap_size_t`（`high_quality` 块删除后
  无引用者）+ 旧 piece 变体；README 替身表同步（删 3 行、改 3 行、加 1 行）。
- `build.rs`：删 `oppstate` 行；补 UP1-b 发现的缺 9 条（distance、
  distance_h、fill、gauss、poisson、segbased、segcand、segmentation、
  segmath，按局部字母序就位）；加 2 条 wb。UPSTREAM_SOURCES 与清单一致。
- UP1-b 交接核验结论：wb 读侧 + 两辅助函数位置 + hash 去 late +
  clip 重加门 + temperature 发布五件 + PipeState 152 字节 + 缺 9 条，
  逐项亲核属实（`PipeState` 本波零字段变动，见 §三）。

## 三、转写追到基线

`PipeState`/`TemperatureState` 零字段变动（`state.rs` 纯文档：读侧路径
改 `pipe->wb` + 辅助函数锚点；UP1-b 发布五件恰是基线所需）。
`HighlightsCommit`/`ParsedParams`/`FIELDS`/`HlParams`/glue 同删两 blend
权重（params v5）；旧 history 的 blend 键按既有「未知键忽略」照旧过，
有单测钉死。

- clip：晚校正腿改读已应用系数/D65（`temp.coeffs`/`temp.d65_coeffs`），
  门为 enabled && flag（`dt_dev_wb_late_correction` 语义）；单次舍入
  形状不变（`narrow(clip * (c/d))`）。commit 加 `four_bayer → CLIP`
 （`2e1ea7c6d7`）；未知 mode 钳制不跟（`parse_mode` 分类型拒绝已覆盖）。
- 对向法（`opposed.rs` 整文件按新结构重排）：钳制 cmap、整图初始掩码
  （越界跳过）、独立 `omask` 膨胀（`-3` 门）、f64 求和/u32 计数
  （`f64::from(inval - refr)`：差值 float 内算再拓宽，与 C 一致）、
  校正走辅助函数（含 1e-6 门）。`calc_refavg` 计数改 u32（同值）。
  并行：掩码/膨胀/输出 rayon 行并行（行互斥），求和串行行主序。
- 分割（`segments.rs`）：`cube_coeffs` 折入校正；populate 改步进网格
  （bayer 首列绿对齐、越界盒裁剪、u32 计数）；候选权重改归一化式
  （过 clip 归零）；候选格置 `CANDIDATE` 位（`segmentation.rs` 加常量；
  仅 GUI 可视化腿读回，像素面经 `_get_segment_id` 掩码不变）。
  `setup_lines` 顺序改校正在先、cube 在后（与上游一致）。
- `segmentation.rs`：ring-8 膨胀跟缺口段修复（`(7,6)`；旧 quirk 注记
  收窄为一处存量）；`init` 空检查已覆盖（逐分配判错，强于上游新旧两版）；
  其余纯行号移位（+1）。
- 小波：零代码改动（1a4c 纯提常量；门过即证）。
- 补绘/LCH：零代码改动（两钉逐字节相同；只换 pin label 与分发锚点）。
- 行号锚点全改到基线（含 `mod.rs` 的分发/roi/tiling/commit 锚、
  `laplacian.rs` 的 laplacian.c 内锚（+6）与 box/tiling 锚、
  `inpaint.rs` 的分发臂锚（+40））。
- 内存重测（与 B3-2b/B3-2e 同探针）：对向 15MP 峰值常驻 505,102,336 B
  （B3-2b 504,283,136，+0.16% 噪声；掩码改精确尺寸差 2KB），声明 2.5
  不动；分割 2048² 峰值常驻 534,331,392 B（B3-2e 536,625,152，−0.4%），
  checksum `sampled sum=8.548564e6 pixels=4194304` 与 B3-2e 逐位同，
  模块增量 ≈5.03x，声明 5.5 不动。A7R5 推算沿用旧数（掩码差可忽略）。

## 四、期望值变化归因（断言零放宽）

门限一行未动；以下测试的期望值/参数因上游行为变而变：

- `fd7ddaf7cc`（晚校正读已应用系数）：单测
  `clip_leg_scales_per_lane_under_late_correction` 的发布对改
  `coeffs=[1,1,1,1]`（原 `as_shot`；数值同，语义换源）；chain_late
  的 manual 注释改写（旧「新温度/旧 highlights 组合」已结束）。
- `93c8f6efaf`（params v5）：`absent_keys`/`explicit_params`/
  `out_of_domain` 去 blend 断言与用例；`descriptor` 字段数 12→10；
  全部 `HlParams`/`CaseParams` 构造点去两键。
- 缺口段 ring-8 修复：`tables_match_the_verbatim_probe` 在修表前红
  （r8 行移位，证据见本节），修后绿——该门即此修复的判别门。

## 五、没跟的（除 §一界面/OpenCL/无关表外）

- `legacy_params` v4→v5 + v1/v2 结构修：不转写（A-12）。
- 相机预设表、CAT 联动、`channelmixerrgb` 读侧：未转写模块，不跟。
- linear-RAW 两条路（`_process_linear_opposed` + CL 版 + 蒙版导出）：
  无此输入（A-27）；对照架整文件编译但恒不可达（mosaic 门）。
- 未过曝自动停用（`a42d70c8bc`）：纯界面（§一），无提交数据改动。
- `process_cl` 全族、`init/cleanup_global`、OpenCL tiling 系数：不跟。
- `copy_image_roi` 非负门（imagebuf 缺口外改动）：该函数仅存于
  PASSTHRU/未裁剪直通腿（GUI 专属、恒不可达）；对照架取新字节，
  转写无对应调用点。
- 缩略图低质路删除（`8482e4cff2` 附带）：对照链无 thumbnail 运行，
  转写恒全算（与旧行为一致）。

## 六、对照门结论

- highlights 单模块门：14/14（12 既有 + ragged + 4bayer），max_abs 全 0。
- 链门：`chain_oracle` 2、`chain_late` 3（含新分割晚校正链）、
  `chain_laplacian` 1、`tiling_laplacian` 2，全绿。`tiling_laplacian`
  即小波分块缝重证（块间余量上游未变：tiling 臂除 `factor_cl` 外逐字节同）。
- oracle 自测、`temperature`/`rawprepare`/`hotpixels` 门：未动，全绿
  （随全套）。
- 对照门断言零放宽；`IN_TOLERANCE_GATE`/`MEAN_ABS_GATE` 未动。

## 七、新增测试清单

全套总数 = 907 + 6 = 913（§八亲核）：

1. `four_bayer_captures_fall_back_to_clip`（mod 单测）：五 method 全落 clip。
2. `retired_blend_keys_are_ignored`（mod 单测）：v4 残留键（含错型）照旧过。
3. `late_flag_without_enabled_leaves_all_late_legs_unit`（mod 单测）：
   clip/对向/分割三腿，(false,true)≡(false,false)，(true,true)≠(true,false)。
4. `opposed_ragged_edge_matches_oracle`（对照）：32² ragged 边裁切对门。
5. `four_bayer_falls_back_to_clip_on_both_sides`（对照）：opposed 请求
   ≡ clip 请求，两侧逐位。
6. `manual_late_segments_chain_matches_oracle`（chain_late）：手动 WB
   + 晚校正过分割驱动。

判别门（无新增测试，修前红修后绿）：`tables_match_the_verbatim_probe`
钉缺口段 ring-8 修复；`descriptor_matches_upstream_metadata` 改值 12→10。

## 八、验收清单（命令与输出）

- 机器守卫：起工/全套/lint/探针/演示前 `Scripts/machine-guard.sh` →
  全 `GUARD PASS (heavy=0 …)`。并行度 `-j6`，一次一重活。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=913 failed=0 ignored=8`（907 + 新增 6；107 个 `ok` 行；
  `/tmp/up1c-suite1.log`，596s）。
- 门数值：`highlights_oracle` 14 门全过（max_abs 全 0，
  含新 ragged/4bayer 两门）；`chain_late` 3 门全过（含新分割晚校正链）。
- `--check`（`LIGHTAMER_DT_REF` 指向参考克隆）：rawprepare 15、hotpixels 12、
  temperature 23、highlights 41，全 OK。`--pins` 见 §二；`--pincheck` OK。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0，warning/error 行 0。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0，warning/error 行 0。
- 格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`cargo deny check` → exit 0，
  advisories/bans/licenses/sources 全 ok。
- 五演示：`Scripts/rust-{session,history,render,decode,stream}-demo.sh`
  → exit 0 ×5，全 `demo: ALL GREEN`，无「测不准」（free 65-66%）。
- 第二轮（复审修完后重跑）：全套 exit 0（913/0/8，107 ok 行，
  `/tmp/up1c-suite2.log`，299s）；六 lint exit 0 零警告；文档 exit 0
  零警告；`fmt --check` 过；五演示 exit 0 ×5 无测不准（free 58-60%）；
  四模块 `--check` 15/12/23/41 全 OK；`--pincheck` OK；`cargo deny` 四 ok。
- 终稿 `git show --name-only HEAD` 全文（50 文件，纪律内；`Cargo.lock` 未动）：
  ```
  .work/gsd/phases/rust-core/waves/UP1c-REPORT.md
  .work/gsd/phases/rust-core/waves/UP1c-review.log
  NOTICE
  crates/README.md
  crates/lightamer-iop-display/src/modules/highlights/inpaint.rs
  crates/lightamer-iop-display/src/modules/highlights/laplacian.rs
  crates/lightamer-iop-display/src/modules/highlights/lch.rs
  crates/lightamer-iop-display/src/modules/highlights/mod.rs
  crates/lightamer-iop-display/src/modules/highlights/opposed.rs
  crates/lightamer-iop-display/src/modules/highlights/segmentation.rs
  crates/lightamer-iop-display/src/modules/highlights/segments.rs
  crates/lightamer-iop-display/tests/highlights_oracle.rs
  crates/lightamer-iop-traits/src/state.rs
  crates/lightamer-oracle/README.md
  crates/lightamer-oracle/build.rs
  crates/lightamer-oracle/csrc/chain.c
  crates/lightamer-oracle/csrc/highlights_glue.c
  crates/lightamer-oracle/csrc/highlights_tu.c
  crates/lightamer-oracle/src/lib.rs
  crates/lightamer-oracle/stubs/dt_shim.h
  crates/lightamer-oracle/stubs/stubs.c
  crates/lightamer-oracle/tools/extract.sh
  crates/lightamer-oracle/upstream/MANIFEST.md
  crates/lightamer-oracle/upstream/highlights_boxmean_tpl.inc
  crates/lightamer-oracle/upstream/highlights_clip.inc
  crates/lightamer-oracle/upstream/highlights_commit.inc
  crates/lightamer-oracle/upstream/highlights_copy.inc
  crates/lightamer-oracle/upstream/highlights_distance.inc
  crates/lightamer-oracle/upstream/highlights_fill.inc
  crates/lightamer-oracle/upstream/highlights_imgbuf.inc
  crates/lightamer-oracle/upstream/highlights_laplacian.inc
  crates/lightamer-oracle/upstream/highlights_opposed.inc
  crates/lightamer-oracle/upstream/highlights_oppstate.inc
  crates/lightamer-oracle/upstream/highlights_process.inc
  crates/lightamer-oracle/upstream/highlights_refavg.inc
  crates/lightamer-oracle/upstream/highlights_roi.inc
  crates/lightamer-oracle/upstream/highlights_segbased.inc
  crates/lightamer-oracle/upstream/highlights_segcand.inc
  crates/lightamer-oracle/upstream/highlights_segmath.inc
  crates/lightamer-oracle/upstream/highlights_segmentation.inc
  crates/lightamer-oracle/upstream/highlights_simd.inc
  crates/lightamer-oracle/upstream/highlights_types.inc
  crates/lightamer-oracle/upstream/highlights_wb_correction.inc
  crates/lightamer-oracle/upstream/highlights_wb_late.inc
  crates/lightamer-oracle/upstream/pipe_type_enum.inc
  crates/lightamer-testkit/tests/highlights_chain_laplacian.rs
  crates/lightamer-testkit/tests/highlights_chain_late.rs
  crates/lightamer-testkit/tests/highlights_chain_oracle.rs
  crates/lightamer-testkit/tests/highlights_tiling_laplacian.rs
  docs/PIPELINE.md
  ```

## 九、复审

- 结论头：`PASS / 1 error + 8 minor`（`waves/UP1c-review.log`，只读自审：
  6 条归类抽核 + 完备性双向比对 + 缺口段三处核对 + 14 片段重抽 + 5 blob +
  转写逐段对 + 6 新增真实性 + 20 余锚点抽验；日志一个字未改）。
- E1（`populate` 残段多缩进一级）：接受前半（缩进确实错，已手工 dedent
  48 行）、驳回后半——`cargo fmt` 因 `include!` 门根本不进 `src/modules/`
  （亲验：`cargo fmt -p … --verbose` 只 visit 4 文件；UP1-a 教训同源），
  故 §八「`cargo fmt --all --check` → 过」为真，§八数字无需作废；
  但仍按要求把 §八全清单重跑一遍（见 §八第二轮）。
- M1（§二 segmath 漏尾调改 `hypotf`）：接受，已补句（精确腿下空操作）。
- M2（distance「换名」应为「加显式线程数」）：接受，已改述。
- M3（tiling 锚 `:419-491` 应为 `:419-490`）：接受，两处已改（491 为空行）。
- M4（终环锚 `:716-764` 应为 `:716-765`）：驳回——亲验 764 关行循环、
  765 为空行，原锚点正确。
- M5（`mod.rs` 两处 `imageop_math.h` 旧锚）：接受，已改
  `:162-165`/`:218-225`（grep 行号亲验）。
- M6（NOTICE 缺 UP1-c 枚举 + `oppstate` 条过期）：接受，已补
  「plus wave UP1-c」句 + 退役注记。
- M7（`PIPELINE.md` 改动 §十 未披露）：接受——该路径在纪律允许内
  （「只许补一两句」），补登记于此；内容（wb 读侧描述）与转写一致。
- M8（`opposed.rs` 空 map 注释夸大）：接受，已改述（上游靠
  `anyclipped` 门跳过；守卫防 `chunks(0)` panic）。
- 自查补漏（复审等待期间亲验）：对向掩码锚 `:307-333`→`:307-334`、
  `populate` 锚 `:527-578`→`:527-579`、bail 锚 `:580-581`→`:581-582`、
  绿对齐行锚 `:539`→`:537`、prefill 锚 `:649-656`→`:649-659`。

## 十、纪律外与遗留说明

- 本波改动路径登记：`crates/lightamer-oracle/`（套件 + 19 换钉 + 1 删 +
  2 新增）、`crates/lightamer-iop-display/`（7 模块源 + 1 对照测试）、
  `crates/lightamer-iop-traits/src/state.rs`（纯文档）、
  `crates/lightamer-testkit/`（4 链测试）、`docs/PIPELINE.md`（wb 读侧
  一两句）、`NOTICE`（对照架条）、`crates/README.md`（对照架行）、报告 +
  复审日志。`Cargo.toml/lock` 零触碰，无新增依赖。
- `crates/README.md` 对照架行与 C/C++ 边界表行：本次纪律允许只动对照架行；
  边界表行（第 57 行，`release-5.7.0`）UP1-a 留待单钉后刷——现已单钉，
  但纪律仍只许动对照架行，未动（塔台下波处理）。
- `docs/LICENSE-AUDIT.md`、`docs/ORACLE-BASELINE.md` 不在纪律路径内，未动。
- `lightamer-decode/src/pipe.rs` 的解码锚未动（非 iop 范围）。
- 越界：无（终稿 `git show --name-only` 见提交；塔台文件未碰）。
- 遗留：`TemperatureState.as_shot` 已无处理期消费者（只留对照门比对与
  temperature 自身发布）；是否瘦身由塔台定（跨 UP1-b 的形状，不擅动）。
