# B3-2c 报告：转写 highlights 小波重建（引导拉普拉斯）

lane B3-2c（omp）。HEAD 起点 `8376f796`（已亲核）。工作树里
`.work/gsd/phases/rust-core/waves/VERIFY.md` 与 `B3-2b-prompt.md` 有塔台未提交的改动，未碰。
上游基线一律 `release-5.7.0`（`Lightamer-rust-spike/refs/dt-master`，只读）。
行号无前缀指 `src/iop/hlreconstruct/laplacian.c`；`highlights.c` 另注。

## 一、对照架加小波一路

- 清单：`tools/extract.sh` 的 `highlights` 一节加 11 个片段（20 → 31），
  `--check` 31 个 `OK`（见 §8）。
- `highlights_tu.c`：删 `process_laplacian_bayer` 的 abort 替身（签名已与
  真函数一致，删后无残留），按依赖序加 8 个 include（ds/thread/dwt/
  bspline/bilinear/noise/boxfilters 声明/imgbuf 在 refavg 之前，
  laplacian 在 lch 之后）；`_process_segmentation` 的替身保留（模式 4
  仍不转写）。
- C++ 编译单元（新增 `csrc/boxmean_tu.cpp`）：`box_filters.cc` 的均值路是
  C++ 模板（`_load_add/_sub/_store_scaled/_blur_horizontal/_blur_vertical/
  _blur_vertical_1ch/_box_mean` + `dt_box_mean` 分发），照上游在 ARM64
  上的办法编成 C++17（`build.rs` 的 cpp 构建加第二个 `.file`，同 flags
  `-w -ffp-contract=off -fno-fast-math`）。shim 包在 TU 胶水的
  `extern "C"` 里（shim 只有声明/宏/typedef，包法安全）；
  `dt_box_mean` 的定义沿 verbatim 头文件的 `extern "C"` 声明继承 C
  链接，与上游自己的机制一字同；`dt_free_align` 取胶水宏 `free`
  （与 C TU 走中的分支同：非 Windows 非 debug）。
- `stubs/dt_shim.h`：`gint`、`<stdarg.h>`、`DT_OMP_SIMD`（空，与无 OpenMP
  上游一致）、`DT_IS_ALIGNED`（`darktable.h:189` 原样）、
  `__DT_CLONE_TARGETS__`（空，`darktable.h:155` 非 x86 分支即 ARM64
  macOS 走中的）、`CLIP`（`math.h:73` 原样）、`DT_2PI_F`（`math.h:60`
  全 digits）、`DT_IMGSZ_*` 11 个（`imagebuf.h` 值拷贝）、
  `BOXFILTER_KAHAN_SUM`（本路永不置位）、`dt_unreachable_codepath`、
  `dt_darktable_t` + `darktable`（仅 `dump_pfm_module` 一成员）、
  `dt_dump_pfm`、`dt_alloc_aligned`（C TU 已有同签名声明，C 允许重复声明）、
  `dt_iop_alloc_image_buffers`（变参声明，定义在 verbatim 片段）。
- `stubs/stubs.c`：`darktable = { NULL }`（dump 腿构造不可达）、
  `dt_unreachable_codepath`/`dt_dump_pfm` 双 abort 替身。
- `src/lib.rs`：`HlParams` 文档改 2/4 中止（3 可跑）、四个小波参数去
  "stored, unread"；加自测 2 个（8×8 未裁剪直通逐位、带噪确定性双跑逐位）。
- README：行为替身表改 1 行（分割单列）加 3 行（unreachable/dump 开关/
  C++ TU 说明）。

## 二、原样取了哪些行

- `src/iop/highlights.c`（`01ab23ad`）：45-47（`DS_FACTOR`/
  `MAX_NUM_SCALES`，是对照架分块外唯一要的 highlights.c 增量）。
- `src/iop/hlreconstruct/laplacian.c`（`c1e17dbd`）：1-686（CPU 全路；
  687 起是 `#ifdef HAVE_OPENCL` 尾，不要）。
- `src/common/bspline.h`（`6f70b239`）：28-52（开关/`BSPLINE_FSIZE`/
  双常量/`equivalent_sigma_at_step`）、69-139（点积 + 纵/横两 pass）、
  178-220（`decompose_2D_Bspline`）。`num_steps_to_reach_equivalent_sigma`
  与 `blur_2D_Bspline` 不取（本路零调用）。
- `src/common/dwt.h`（`c8c88b45`）：78-98（`dwt_interleave_rows` 及注释）。
- `src/common/fast_guided_filter.h`（`fd4efb17`）：93-152
  （`interpolate_bilinear` 整函数；`interpolate_bilinear` 住在这个头文件里，
  不在 `interpolation.h`）。
- `src/develop/noise_generator.h`（`b3451f1a`）：22-27（分布枚举）、
  30-66（`splitmix32`/`rol32`/`xoshiro128plus`）、135-267（三个 SIMD
  噪声腿 + `dt_noise_generator_simd` 分发）。标量四函数不取（分发只调 SIMD 腿）。
- `src/common/box_filters.h`（`8df4d116`）：1-57（整头文件：纯声明）。
- `src/common/box_filters.cc`（`34f4cc9e`）：19-25（fast-math pragma +
  系统头）、33-43（`MAX_VECT` 注释块）、48-132（moving-sum 五模板
  `_load_add/_sub/_set/_store/_store_scaled`，blur 只用前二后一）、
  184-387（横/纵 blur + `_box_mean`）；603-632（`dt_box_mean` 分发，另件）。
  max/min 全族与单遍横/纵函数不取。
- `src/common/imagebuf.c`（`f2621b7e`）：28-140
  （`dt_iop_alloc_image_buffers`）。
- `src/common/darktable.h`（`e5987b8b`）：779-786（线程数）、797-804
  （线程号）、828-837/847-851（per-thread 分配）、867-868
  （`dt_get_perthread`）。

拖进来与没拖进来的（上一段的担心落地为）：`bspline.h` 的三段
`#include`（`darktable.h`/`dwt.h`/`openmp_maths.h`）一行没取——本路只用
到 shim 已有的宏与新取的 `dwt_interleave_rows`；`box_filters.cc` 的五个
上游头同样一行没取（模板体只用 `MIN/MAX`、`DT_OMP_FOR/SIMD`、
`DT_ALIGNED_ARRAY`、`dt_get_perthread`、per-thread 分配，均有出处）；
C++ 侧除标准库外零新头——所谓 C++/SSE 头链没有物化。
`interpolation.h`、`distance_transform.h`、`openmp_maths.h`、`develop.h`
的 guided 滤波腿：grep 实证小波 CPU 路零调用，不取。
`box_filters.cc` 的 `#pragma GCC optimize (... fast-math)` 原样保留在
片段内（macOS clang 编上游自己时也是这个 pragma，同编译器同行为；
均值路只有加减除，无 FMA 可缩）。

## 三、随机源结论：确定的，不停

- 噪声只加在最后一次迭代的 RGB（引导）遍（`salt = (i == iterations-1)`，
  `:660`；chroma 遍的 `salt` 参数传了但 heat 函数签名无噪声腿，
  死参）。
- 种子逐像素确定：`splitmix32(j+1)`、`splitmix32((j+1)*(i+3))`、
  `splitmix32(1337)`、`splitmix32(666)`（`:343`；`i` 是交错后行号，
  `j` 是列号），再 4 次丢弃式 `xoshiro128plus` 热身（`:344-347`）。
  无时间、无线程号、无全局状态——双跑逐位同（对照架自测定死）。
- 分布恒 poissonian（`:356` 死参 `DT_NOISE_POISSONIAN`），经
  Box-Muller + Anscombe。转写连 lane 3 的 NaN 一并复现：
  `u1[3]/u2[3]` 保持零初值（只填 0..3），`noise[3]` 算出 NaN，
  经 `fabsf` 混入与 `fmaxf(·,0)` 落到 0，再被 ratio/norm 段归一洗掉——
  全链同 libm 同序，实测逐位一致（见 §5），门照常过。

## 四、转写做了哪些、没做哪些

- 参数：本路读 6 个（`mode`/`clip` 经 `process` 的 `clipper`/
  `clips` 四元；`noise_level`/`iterations`/`scales`/`solid_color`
  （heat 一阶因子）经 `process_laplacian_bayer`；另读链上四路最大值
  与发布白平衡）。其余 6 键（blend 双键/strength/candidating/
  combine/recovery）校验照旧、渲染不读。X-Trans + 小波分类型拒绝
  （`Backend`）：上游 `gui_changed`（`highlights.c:1149-1157`）判
  "not available for this type of image" 回退对向，且 tiling 小波臂
  要求 `is_bayer`（`:418`）；本管线无 GUI 日志通道，大声拒绝代替
  静默换方法。D65-late 不设门（本路不读 as-shot/D65 对，只读
  `dsc.temperature` 发布值；`coeffs[0] != 0` 门原样，
  未发布/红 lane 零读幺）。
- `process`（新 `laplacian.rs`，~1400 行）：插值掩膜（边缘复中心 +
  三通道内部分支 verbatim，含 chained 赋值的三旗同值）、remosaic
  （`CLIP` 宏显式三目，NaN 读 0）、guide（9 邻域均值/方差/协方差/
  引导 lane 首个严格最大/线性拟合；**lane 就地顺序更新**——后 lane
  读已更新的 guide lane，与无 OpenMP 串行上游同；`omp simd` 构建是
  另一语义，对照架钉住串行这边）、heat（各向异性核 + 扩散 + norm
  备份恢复 + 重归一 + RGB 重建）、wavelets 驱动（ping-pong 低频/
  FIRST/LAST 累加/末 scale 残差；`gint` 常量返回值不转）、B-spline
  分解（5-tap 纵横两遍 + 输入减模糊；`MAX(0,·)` 显式三目保 NaN 语义）、
  `dt_box_mean`（ch=4/radius=2/1 遍：横纵 moving-sum + 16/4/1 列分组）、
  双线性上下采样、poisson SIMD（含 lane 3 NaN 路）、等效 sigma 循环版。
- 并行照上游行划分（rayon disjoint 行）：分解/guide/heat/插值/remosaic/
  双线性/横向 blur 全行并行；纵向列分组串行（列交错跨行，安全 Rust
  切不出互斥可变借用——float 序与 disjoint 列的上游并行一致）。
  行内临时缓冲走线程本地单行 scratch（无 rayon 稳定线程号）。
  行调度取物理序：交错只是缓存优化（`dwt.h` 注释），行间独立、
  种子读物理行号，结果与交错序逐位同——故 `dwt_interleave_rows`
  只进对照架不进转写（注释留据）。
- `tiling()` 小波臂（`:418-439` 原样）：factor
  `2+2*4+6*4/(4*4)=11.5`；maxbuf `1/h·n·4/4`（线程数取 rayon 池大小，
  与转写 per-thread 行缓冲同源；`h≤0` 钳 1 保全函数）；
  overlap `(1<<n)*1.5/4` 截断（`n` 为工作 scale 数）；`is_xtrans` 守门
  （commit 已拒，守门只防直调）。`roi_in/roi_out` 恒等（小波不在
  `modify_roi_in` 的 opposed/segments 之列）。
- 分块输入即整块算（含余量），好区域由管线裁回（与上游 tiling.c 同构）；
  边缘读一律钳制（bspline/guide/heat/双线性各处 `MAX/MIN` 原样）。
- 不做：OpenCL（含 `wavelets_process_cl` 全尾）；图形界面；蒙版；
  补绘/分割两方法（仍 `Backend` 拒绝，单测钉死）；缩略图快路（恒全质量）。
- 越界：块任一边 <4px 时 `/4` 下采样塌成空平面——上游该处读越界
  （`width_in-1` 下溢），转写分类型拒绝（`RoiMismatch`，单测钉死）；
  规划器/流式切不出这种块（实测最小块 336px）。

## 五、门限与逐位表（全逐位相等）

门：平均绝对差 < 1/65535、容差内占比 > 0.9999（`compare_planes`）。
小波有幂/指数/对数/三角，本可不逐位——但同 libm 同序，320 门
`max_abs` 全 0（`--nocapture` 实测；逐位比例全 1.0）。

| 门组 | 门数 | mean_abs | max_abs | in_tol | 逐位 |
|---|---|---|---|---|---|
| 合成 Bayer（2 原点 × {全曝，直通} × scales{0,4,5,6} × iters{1,5,30} × noise{0,0.1} × clip{0.5,1.0} × solid{0 + 子集 0.5}） | 240 | 0 | 0 | 1.0 | 全等 |
| 真瓦片单模块（4 区 × iters{1,5,30} × noise{0,0.1} × clip{0.5,1.0} @scales=6 + 2 直径点；brightest/darkest 带 2 倍白点 8×8 过曝块） | 56 | 0 | 0 | 1.0 | 全等 |
| 三模块链 rawprepare→temperature→highlights（4 区 × 6 参数集，wb 发布态；brightest/darkest 带过曝块） | 24 | 0 | 0 | 1.0 | 全等 |

链上状态同测：发布系数、四路最大值、晚校正标志两边相等（24 门逐门断言；
单模块侧另断两侧皆未发布）。合成另附：clip=1.0 未裁剪图案逐位直通断言、
maxima 恒 1 断言。

分块与流式（1024² 合成帧，iters=5/scales=6/noise=0/clip=1.0，24MB 预算）：

| 对比 | 结论 | 数字 |
|---|---|---|
| 整帧 vs 分块（3 纵条 356/356/336） | **不等——上游块缝** | 68457/1048576 差 6.5%，max_abs=2.8e-1，差区恰为过曝 quarter 外扩 3px（行 253..514，列 253..514），其余逐位等 |
| 分块 vs 上游分块仿真（同网格逐块 oracle 跑 + 好区域拼接） | **逐位相等** | mean/max=0，1048576/1048576 |
| 上游分块仿真 vs 整帧 | 同上游块缝 | 同格数字逐项一致（68457，2.8e-1，同包围盒） |
| 整帧 vs 流式（2×2 块 518px，margin 6） | **不等——上游块缝** | 68642 差，max_abs=2.77（缝强随边界落位变），同包围盒 |
| 流式 vs 上游流式仿真 | **逐位相等** | mean/max=0，全等 |
| 上游流式仿真 vs 整帧 | 同上游块缝 | 68642，2.77，同包围盒 |

读法：小波迭代传播半径远超声明余量（scales=6 → 工作 4 scale，
单遍有效半径约 2^5 下采样像素 ≈ 128 全像素/迭代，余量仅 6px；
上游注释自己也承认迭代块内需要更宽 padding）——分块/流式差是上游
分块同样会出的缝。证据链是转写正确（整帧对 oracle 逐位）+ 仿真复现
（上游按同网格分块得同缝）+ 我方分块与仿真逐位一致：三段闭环，
余量维持上游原样，未加一像素。

## 六、内存与时间（2048² 缺省参数 + A7R5 推算）

- `/usr/bin/time -l`（debug，单跑，39.65s wall / 305.07s user）：
  峰值常驻 510,754,816 B（487 MB，含 harness 持有的 61MP 整帧 u16 解码
  约 122MB），峰值占用 88,982,224 B。探针 checksum
  `sampled sum=7.393853e6 pixels=4194304`（两次跑一致）。
- 模块自有增量（2048² 平面 16MB）：输入 16 + 输出 16（管线持有）+
  interpolated 64 + mask 64 + 下采样六件套 6×4=24 ≈ 184MB =
  **11.5×16 plea 逐字节对上**，声明不改。
- 推 A7R5 整帧（9504×6336 ≈ 60.2MP，平面 ≈ 241MB）：模块峰值 ≈
  11.5×241 ≈ 2.77GB（按下采样六件套 1.5 份 + 全分辨率八份 + 输入输出
  两份计）；factor 11.5 恰覆盖。耗时按像素线性推：debug 约 10 分钟/
  帧，release 约 1–2 分钟（实测 debug 4MP 40s；B-spline/引导拟合是
  纯行并行，release 提速空间大，未实测）。
- 分配失败走 `try_reserve_exact` → `Backend` 分类型失败（上游 OOM 静默
  拷贝，本管线大声拒绝，与对向先例一致）；行 scratch KB 级常驻线程本地。

## 七、与任务书读法不一致处（以源码为准，共 5 处）

1. 小波法在 X-Trans 上游不支持但 CPU `process` 无门：`process` 的
   LAPLACIAN 臂对 `filters==9` 照跑（`FC` 读出确定性垃圾）；真正的门在
   GUI（`gui_changed` 回退对向 + 提示）与 tiling（小波臂要求
   `is_bayer`）。转写取 GUI 语义：X-Trans 分类型拒绝（单测钉死），
   不静默换方法、不跑垃圾。
2. 分块/流式与整帧不等是预期内：任务书要先怀疑余量——回到
   `tiling_callback` 重读后确认余量即上游原样（6px），差是上游自己的
   迭代块缝（§5 仿真闭环），余量一字未动。
3. `solid_color` 是 heat 一阶因子（`wavelets_process` 末参直通
   `heat_PDE_diffusion`），不是"纯色内补"字面义在本路的行为——本路无
   内补分支，参数照传。
4. `noise_level` 进小波前除以工作 scale（`:646`），`salt` 只在最后一次
   迭代置位——噪声门（0/0.1）实际比较的是 0/0.025 档。
5. `tiling_maxbuf` 的线程数取 rayon 池大小（对照架/上游取 OpenMP 配置数）：
   本管线单 tile 内行并行，per-thread 行缓冲与该数同源；规划器侧
   `maxbuf.max(1.0)`， tile 高 ≥ 线程数时恒钳成 1.0，数值诚实但几乎
   不影响切块。

## 八、新增测试清单（11 个 + ignored 探针 1 个）

oracle 自测 2（小波未裁剪直通、带噪确定性双跑）；
转写单测 4（Bayer 收/X-Trans 拒 + D65-late 放行、小波 tiling 三段、小
于 4px 拒绝、32px 未裁剪直通保 maxima）；
display 对照集成 2（合成 240 门扫描、真瓦片 56 门）；
testkit 链集成 1（24 门）+ 分块/流式等价 2（各带 oracle 仿真对照）。
旧测试：除"未转写模式"单测的拒绝表从 [2,3,4] 缩到 [2,4]（3 已转写，
必须改）外，前三波对照测试与三方法测试一行未动。
演示/bench：`highlights` 在 `Scripts/rust-*.sh` 与 `apps/lightamer-cli`
零引用（grep 全仓零命中），无事可做。

## 九、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工 `GUARD PASS (heavy=0
  free=80% …)`；全套前 `GUARD PASS (heavy=0 free=81% …)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=876 failed=0 ignored=7`（865 + 新增 11，见 §8；复审修后重跑）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0（中途修掉五批：
  码侧 unreadable/excessive/approx 常量三件、similar_names 权重改名、
  cast 双 expect、float_cmp 掏空 expect、manual_midpoint 逐字除法、
  get_first、needless_range_loop 改 zip、too_many_lines 拆 process 与
  链测；测侧 items_after/toml 参数/single-char/`panic!`→`unreachable!`）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0。格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`Scripts/check-licenses.sh` → exit 0。
- 演示：五个 `Scripts/rust-*-demo.sh` → 全 exit 0。
- `tools/extract.sh highlights --check`（`LIGHTAMER_DT_REF` 指向参考克隆）
  → 31 个 `OK`；`rawprepare/hotpixels/temperature --check` → 15/12/19 个 `OK`。
- 全部瓦片过门；`max_abs` 全 0、逐位比例全 1.0（见 §5）。
- 补绘/分割仍分类型拒绝（单测 `untranscribed_modes` 钉 [2,4]；X-Trans
  小波另案拒绝）；`--check` 前三模块照旧一致。
- 范围：`git show --name-only HEAD` 仅纪律路径；外部包零新增，
  `Cargo.lock` 零变化（新测试无新依赖，连工作区内部边都不用加）。

## 十、复审（`B3-2c-review.log`，`PASS / 1 error + 9 minor`）

只读自审（`omp -p`，钉提交 + `--check` 四跑 + 转写逐行对，未构建/
未测试；复审日志去首行 harness 噪音后逐字落盘）。
1 error 全修：E1 白平衡门删 `temp.enabled && ` 合取（上游
`laplacian.c:597-603` 纯 `coeffs[0] != 0` 门；管线内未发布态读幺系数、
发布态恒成对写，可达像素零影响，注释改称 verbatim 并留据）。
9 minor 全修：M1 模块锚 5 处 + 插值 doc（35-41/43-177/179-200/
202-376/379-511）、M2 标志位 `:27-32`、M3 三采样器
（97-107/109-135/137-164）、M4 clipper `:883`→887、M5 Kahan 位
`:31`→29、M6 salt `:640`→660、M7 噪声除法 `:641`→646、M8 五模板
（`_set/_store` 随段取出、blur 未用）、M9 tiling 臂 `:418-439`。
其中 M1/M3/M9 与自查锚重合（复审读的是修锚前提交，已在树上先修好，
逐项核对值一致）。修后重验：全套测试、lint、文档、五个演示、
`--check` 四跑全重跑（§9 数字为重跑后终值）。
