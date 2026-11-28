# B3-2b 报告：对照架加 highlights + 转写剪切/LCH/对向

lane B3-2b（omp）。HEAD 起点 `09b47fd0`（已亲核）。工作树里
`.work/gsd/phases/rust-core/waves/VERIFY.md` 与 `B3-2b-prompt.md` 有塔台未提交的改动，未碰。
上游基线一律 `release-5.7.0`（`Lightamer-rust-spike/refs/dt-master`，只读）。
行号无前缀指 `src/iop/highlights.c`。

## 一、对照架加第四个模块

- 清单：`tools/extract.sh` 加 `highlights` 一节，抽出 20 个片段，
  `--check` 20 个 `OK`（见 §8）。
- `csrc/chain.c`：`MODULES` 加 `highlights` 行（params-size/fill 走新 glue，
  roi 对走原样——highlights 自带 roi 函数；`reload_defaults` 走 glue 空实现，
  上游的要 GUI/dev/history，调用方恒传显式参数）；`output_dsc` 钩子为空操作
  （`process` 只写四路最大值，不碰通道/类型）；colorspace 门注释补一行
  （RAW 捕获上恒答 RAW，与 hotpixels 同）。
- 回调重命名：`highlights_tu.c` 把 `process`/`commit_params`/`init_pipe`/
  `cleanup_pipe`/`modify_roi_out`/`modify_roi_in` 宏重命名为 `highlights_*`
  （`.inc` 字节不动）；`dt_dev_prepare_piece_cfa` 不重取（hotpixels TU
  已定义一次）。
- 未转写方法的链接：`process` 调到的三段中，`inpaint.c` 整个文件原样编入
  （287 行，链接但永不跑）；`_process_segmentation` 与
  `process_laplacian_bayer` 在 TU 内以同签名 abort 替身顶上（254 行与 898 行
  的算法文件为链接而取不便宜，且对向段根本用不到它们）。
  图形界面两段（`process_visualize`、`_provide_raster_mask`）同样以 TU 内
  abort 替身顶上（`gui_data` 恒 NULL + 光栅门恒 FALSE，构造不可达）。
- 对向缓存：`img_opp*` 三静态量是跨 run 的 chrominance 缓存。Rust 侧以静态
  `Mutex` 包住「调 `oracle_highlights_reset_opp_cache` + 跑链」原子执行，
  每跑必复位（`Ullong_MAX` + 零 + `TRUE`，与进程初态一致），各 run
  与新进程的上游逐字节同；`dt_dev_pixelpipe_piece_hash` 替身恒返 0
  （复位后取值不可观察）。
- `stubs/dt_shim.h`：pipe 加 `mask_display`（恒 0）与
  `final_width/final_height`（缩略图分支读，永不到），chroma 加上游双精度
  `D65coeffs`/`as_shot`（`develop.h:160-161`，恒零；oracle 永不跑 late 腿），
  另加 `dt_hash_t`、`dt_mask_id_t`、`BLEND_RASTER_ID`、`DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU`
  （值各引出处）、`dt_mipmap_size_t`（oracle 本地 int）、`dt_print_pipe`
  静默宏与七枚新替身声明。
- `stubs/stubs.c`：piece-hash 恒 0、roi-zoom abort（马赛克专跑，三处调用全在
  `filters==0` 腿）、光栅三件（FALSE + 双 no-op）、mipmap/config 三件 abort
  （缩略图专属）。
- Rust 入口：`run_highlights`（facts/params/种类/瓦片，1 宽浮点马赛克专跑）
  与 `run_rawprepare_temperature_highlights`（三模块链入口，经
  `run_temp_chain`）；`HlParams` 十二标量；`HIGHLIGHTS` 表名。
  `Facts` 冻结如前（highlights 无需新事实）。
- 行为替身表（README 同步加 9 行）：见 README。
- 警告：glue 警告保留，verbatim TU `-w`（沿 B3-1c 三次编译；新 TU 一次编过）。

## 二、原样取了哪些行（`tools/extract.sh` 内 manifest 即清单）

`src/iop/highlights.c`（blob `01ab23ad`）：55（clip magics 表）+
57-102（三枚举）+ 104-122（参数结构）+ 124-139（GUI 结构纯类型，
`process` 点名 + data typedef）、315-317（对向缓存三静态）、342-389
（roi 对）、707-757（`process_clip`）、814-1009（`process`）、1011-1047
（`commit_params`）、1103-1112（`init/cleanup_pipe`）。
`src/iop/hlreconstruct/lch.c`（`c4853478`）：1-270 整文件。
`src/iop/hlreconstruct/opposed.c`（`be7566a1`）：1-588 整文件（OpenCL 段
无 `HAVE_OPENCL` 编译掉）。
`src/iop/hlreconstruct/inpaint.c`（`a3ec401b`）：1-287 整文件（链接用，
永不跑）。
`src/iop/hlreconstruct/segbased.c`（`62545f63`）：186-222
（`_calc_refavg`，对向唯一的分割文件依赖）。
`src/develop/imageop_math.h`（`8bc306cc`）：154-172（`FC` + 通道宏 +
processed max/min）+ 195-207（`FCNxtrans`）+ 210-217（`fcol`）。
`src/common/dttypes.h`（`f875f6a6`）：43-51（cacheline）+ 56-57（对齐宏）
+ 68-72（SIMD 通道）+ 94-114（通道循环）+ 266-274（`max3f`/`min3f`）。
`src/common/darktable.h`（`e5987b8b`）：579-644（对齐分配族）+
806-807,809-819（`dt_hash`；808 的 typedef 在 shim 供替身共享）。
`src/common/darktable.c`（`0d9d15a4`）：2353-2381
（`dt_alloc_aligned` + `dt_round_size`）。
`src/common/imagebuf.c`（`f2621b7e`）：143-238（两枚拷贝函数）。
`src/develop/pixelpipe_hb.h`（`0c0acea0`）：268-271
（`dt_pipe_is_fast`）。
`src/common/math.h`（`689dc106`）：290-298（`sqf`/`fcube`）。

不抽：GUI 全族、`reload_defaults`（见 §1）、`process_cl`/`init_global`/
`legacy_params`/`distort_mask`/`tiling_callback`（对照架不分块）、元数据函数、
`_provide_raster_mask`/`process_visualize`/`_process_segmentation`/
`process_laplacian_bayer`（见 §1 的替身）、`box_filters.h`/`bspline.h`/
`fast_guided_filter.h`（grep 实证：抽出片段零引用它们的符号，整取会拖入
C++ 与 SSE 头链）。

## 三、转写 `highlights` 做了哪些、没做哪些

- 参数（12 键 `ParamsDesc`，上游结构序）：`mode`（Int 0-5，缺省 5 对向）
  `blendL/blendC`（Float 有限即可，缺省 1.0/0.0，未用但留着对历史）
  `strength`（0-1 缺省 0）`clip`（0-2，缺省 `min(1.0, linear_response_limit)`
  取 glib-MIN 语义）`noise_level`（0-0.5 缺省 0）`iterations`（Int 1-256
  缺省 30）`scales`（Int 0-11 缺省 6）`candidating`（0-1 缺省 0.4）
  `combine`（0-8 缺省 2.0）`recovery`（Int 0-6 缺省 0）`solid_color`
  （0-1 缺省 0）。校验在 `commit`（手写错误即 `PipeError`；枚举按
  temperature 的 preset 先例走 Int）。
- `commit`：十二值原样进数据（`memcpy` 同构）；非 RAW 强制剪切段保留
  （马赛克拒绝先开火，恒死，仅保上游序）；非马赛克判
  `UnsupportedFormat`；模式 2/3/4 判 `Backend`（拒绝，绝不悄悄剪切）；
  D65-late 按腿拒（clip 看发布 + late，对向只看 late，LCH 不看——
  as-shot/D65 那对 chroma 系数在本管线无通道，读它的腿大声拒绝不断错；
  见 §6 第 3 条）。
  帧尺寸与是否 X-Trans 随数据走（供 `roi_in` / `tiling`）。
- `process` 三腿逐行转写：剪切（`fminf` 语义即 `f32::min`；四 lane 值全等，
  per-sensel 查色死代码已连注释摘除）、LCH 双腿（`SQRT3/SQRT12`
  全 digits 十进制 f64 常量，64 位中间值单次舍入；`MIN/MAX`
  全写 glib 三目式，NaN 走被选臂）、对向（掩码 6 平面并行建、
  扩张并行、`sums/cnts` 串行行主序归约与无 OpenMP 上游同序、
  输出逐行并行；`MAX` 三目式；`_calc_refavg` 窗口上界 `row+2`
  开区间、`for_each_channel` 走满 4 lane，逐字）。
- 有效裁切线：`clipper = clip * CLIP_MAGICS[mode]`（`highlights.c:55`
  表转写；对向 0.987！初版误读成 1.0，链上 brightest 门红 32 像素，
  见 §6 第 1 条）。
- `roi_out` 恒等 + 原点钳零（`:342-351`）；`roi_in` 非对向恒等，
  对向返整张 `(0,0,W,H,1.0)`（`:356-389`；线性分支死代码不转写）。
- `tiling`：基 2.0/1.0/0/0/1；对向 factor 2.5；LCH overlap 按
  X-Trans 取 2/1（`:390-461` 原样；光栅腿无 blending 对应体，
  小波/分割两臂 commit 已拒不可达）。
- 对向整帧三重门（上游 `process_tiling_ready = FALSE` 的本管线形态）：
  `stats()` 保持 `Local`（静态声明不知实例模式）→ 流式靠 `roi_in`
  整张增长在 admit 探针以 `GeometryChange` 拒（分配前，预算缓存原样）；
  整帧若被切块，`process` 验 rin 为原点整帧否则 `RoiMismatch`；
  输出循环的上游绝对坐标（`opposed.c:386-388`）在原点整帧下与平铺读等价。
- `processed_maximum`：剪切/LCH 两臂按 `:1001-1008` 置
  `max(1, max3)`（前三 lane，第四不动）；对向不动。
- DESC 全填：分组 Base（`default_group` 首项 BASIC）、flags
  TILING|BLEND、色彩 (Raw,Raw)（非马赛克已拒，静态声明诚实）、history
  单实例。
- 不做：图形界面；蒙版；OpenCL；可视化广播；小波/补绘/分割三方法；
  非马赛克两条腿（普通图 + 线性 RAW，RGB 输入波再做）；
  缩略图快路（读 GUI 配置无对应体，缩略图恒全质量，与整帧逐位一致，
  单测钉死）。

## 四、门限与最大绝对差（全逐位相等）

门：平均绝对差 < 1/65535、容差内占比 > 0.9999（`compare_planes`）。
`sqrtf` 走指令、`cbrt` 调同一系统 libm（抽样实证逐位一致），三方法
`max_abs` 全 0（`--nocapture` 实测；每门另打逐位比例）。

| 门组 | mean_abs | max_abs | in_tol | 逐位 |
|---|---|---|---|---|
| 单模块合成 clip 24 门（拜耳四相位 ×4 图案 + X-Trans 双原点 ×4 图案） | 0 | 0 | 1.0 | 全等 |
| 单模块合成 LCH 16 门（拜耳双相位 + X-Trans 双原点 ×4 图案） | 0 | 0 | 1.0 | 全等 |
| 单模块合成 opposed 48 门（拜耳四相位 + X-Trans 双相位 ×4 图案 ×solid 开关） | 0 | 0 | 1.0 | 全等 |
| 单模块真瓦片 clip/LCH 8 门（4 区 ×2 方法，缺省） | 0 | 0 | 1.0 | 全等 |
| 单模块真瓦片 opposed 4 门（4 区，缺省） | 0 | 0 | 1.0 | 全等 |
| 链 60 门（4 区 ×3 方法 ×5 参数集；brightest/darkest 带 2 倍白点 8×8 过曝块） | 0 | 0 | 1.0 | 全等 |

链上状态同测：发布系数、四路最大值、晚校正标志两边相等（60 门逐门断言；
单模块侧另断两侧皆未发布）。合成另附：三方法 unclipped 图案逐位不变断言、
opposed maxima 恒 1 断言、clip 改阈值行为由链 sweep 覆盖。

## 五、对向法内存（推算 + 实测）

- 代码数：峰值活缓冲 = 输入输出两平面（管线持有）+ 掩码 `6*msize` 字节
  （`msize = round4(w/3)*round4(h/3)`，`char`）。无 `tmpout`
  （`keep=FALSE`）。65³ 之类大表没有。
- 15 MP（5000×3000 当整张）`/usr/bin/time -l`：峰值常驻 504,283,136 B
  （481 MB，含测试 harness 持有的 61 MP 整帧解码），峰值占用 88,818,384 B。
  模块自有增量 = 输入 60MB + 输出 60MB + 掩码约 10MB ≈ 130MB，
  声明 factor 2.5（2.5×60=150MB）覆盖，无需改声明。
- 推 A7R5 整帧（61 MP，244MB/平面）：掩码 `round4(3168)*round4(2112)*6`
  ≈ 40MB；模块峰值 ≈ 244×2+40 = 528MB。factor 2.5 批 610MB，余量足。
- 分配失败走 `try_reserve_exact` → `Backend` 分类型失败；预算句柄模块拿不到，
  不造分配器（任务书定案）。

## 六、与任务书读法不一致处（以源码为准，共 6 处）

1. 对向裁切线不是 1.0 倍：`highlights_clip_magics[5] = 0.987`
   （`highlights.c:55` 表第 6 项）。初版误读致链 brightest 门 32 像素差
   1.935e-3（恒定 = chrominance 整体偏移；单模块全绿因合成/真值域
   躲开 (0.987, 1.0) 缝隙）。已修：`clipper = clip * CLIP_MAGICS[mode]`。
2. 三方法读的不是四路最大值：剪切/LCH/对向三腿的裁切线分别是
   常数 `clip`、`clip`、`clip*temperature.coeffs`（`:731-736`、
   `lch.c`、`opposed.c:232-235`）；读 `processed_maximum` 的是补绘/
   小波两条不转写的腿 + 蒙版广播。转写照源码。
3. D65-late 按腿拒（复审 M1 修后口径；初版 blanket 拒 late）：clip 腿看
   `enabled && late`（`:731-736`），对向腿只看 `late`（`opposed.c:239-242`），
   LCH 不读该系数对。读它的腿在无通道时判 `Backend`（temperature 不发布，
   跨层禁算，复刻 bogus 需数千行）。上游该组合可用，本波属已知缺口
   （temperature 侧发数即解）。
4. 对向输出循环是绝对坐标（`opposed.c:386-388`，`row+roi_out->y` 索引
   输入）：`rin==rout≠(0,0)` 时与平铺读不一致（初版 (1,1) 门红即此）。
   管线内对向恒 `(0,0)` 整帧，转写把原点一并收入整帧门；相位覆盖改走
   预移位图案（合成 opposed 四相位/双相位）。
5. LCH 的 `SQRT3/SQRT12` 项是 64 位中间值：ARM64 `long double` 即 f64，
   `C/SQRT12` 等先升维算完再单次舍入存 f32。转写 f64 算 + `as f32`
   一次舍入，对照逐位自证。
6. `box_filters.h`/`bspline.h`/`fast_guided_filter.h` 不取：grep 实证抽出
   片段零引用（只被未抽出的可视化/蒙版/分割/小波腿引用），整取拖入
   C++/SSE 头链。

## 七、新增测试清单（26 个 + ignored 探针 1 个）

oracle 自测 3（clip 钳制手算、LCH 未裁剪直通、opposed 确定性 + 非剪切）；
转写单测 13（缺省/显式/校验、 ceiling 钳制、未转写三法拒绝、非马赛克双形
拒绝、D65-late 八格拒收矩阵、clip 手算 + 最大值上报、roi 对、tiling 三法、
对向子帧 + 偏置拒绝、缩略图==整帧、描述元数据）；display 对照集成 6
（发现表 + clip 合成 + LCH 合成 + opposed 合成 + 真瓦片 clip/LCH +
真瓦片 opposed；15 MP 探针另计 ignored 1）；testkit 链集成 1（60 门循环）
+ 流式 3（对向分配前拒绝、clip 条带逐位、LCH 分块逐位）。
旧测试一个不改。前三波对照测试断言一行未动。
演示/bench：`highlights` 零引用（grep 全仓 `Scripts/rust-*.sh` 与
`apps/lightamer-cli` 零命中），第 5 条无事可做。

## 八、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工 `GUARD PASS (heavy=0
  free=69% …)`；全套前 `GUARD PASS (heavy=0 free=78% …)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=865 failed=0 ignored=6`（839 + 新增 26，见 §7；复审修后重跑）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0（中途修掉三批：
  码侧 unreadable_literal、many_single_char_names、float_cmp、similar_names、
  items_after_statements、manual_midpoint、div_ceil 手写、too_many_lines
  拆 parse_params；测侧 unused-imports、redundant_closure、assert-false、
  死函数、链测 too_many_lines 拆 helper）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0。格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`Scripts/check-licenses.sh` → exit 0。
- 演示：五个 `Scripts/rust-*-demo.sh` → 全 exit 0（session/history/render/decode/stream，无测不准重试）。
- `tools/extract.sh highlights --check`（`LIGHTAMER_DT_REF` 指向参考克隆）
  → 20 个 `OK`；`rawprepare/hotpixels/temperature --check` → 15/12/19 个 `OK`。
- 全部瓦片过门；`max_abs` 全 0、逐位比例全 1.0（见 §4）。
- `lightamer-iop-display::lookup_implemented("highlights")` 查得到（对照集成
  首测），描述表和 registry 里都有（同测断言 MODULES + IMPLEMENTED）。
- 范围：`git show --name-only HEAD`（squash 后）仅纪律路径；外部包零新增，
  `Cargo.lock` 只有 display/testkit 的工作区内部边（已验）。

## 九、复审（`B3-2b-review.log`，`PASS / 0 error + 3 minor`）

只读自审（`omp -p`，钉提交逐字节 + `--check` 四跑 + 转写逐行对，未构建/
未测试；复审日志一个字未改）。3 条 minor 全修：

- M1：D65-late 门 blanket 判 `late`，与上游 clip 腿的 `enabled && late`
  不一致 → 改为按腿分 gate（clip 看发布 + late，对向只看 late，LCH 不看；
  复审原处方 blanket `enabled && late` 对对向是错的——`opposed.c:239-242`
  只看 late 标志——此处以源码为准纠正处方），单测改为八格矩阵。
- M2：文档行锚三处多含一行尾空行 → `mod.rs` 头注与两处行注改为
  `:814-1009`/`:390-461`/`:342-351`（报告同两处同改）。
- M3：报告 “README 同步加 10 行” 实为 9 个替身表行 → 改 9。

修后重验：全套测试、lint、文档、五个演示、`--check` 四跑全重跑（见 §8，
  数字为重跑后终值）。
