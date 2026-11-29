# B4-1 报告：转写 demosaic（RCD、passthrough、单色）

lane B4-1（omp）。HEAD 起点 `4af169df`（B4-0，已亲核）。工作树里塔台未提交的改动
（`.work/gsd/phases/rust-core/waves/B41-prompt.md` 与 `VERIFY.md`）未碰。
上游基线一律 `679d594f5d`（`Lightamer-rust-spike/refs/dt-master`，只读；
参考克隆 HEAD 即该基线已亲核；`darktable`/`darktamer` 工作树未读，
`github/master` 未读）。行号无前缀指 `src/iop/demosaic.c`；`rcd.c`/`ppg.c`/
`basics.c`/`passthrough.c` 指 `src/iop/demosaicing/` 下同名文件。
取样只用 `~/Library/Application Support/Lightamer/TestRAW/` 下的 CC0 样张
（拜耳 `7RM5-LosslessCompressedLarge.ARW`，X-Trans `DSCF0021.RAF`）；
用户照片库未读未列，`Cloud Drive` 下未写一个字。

结论：RCD 缺省参数在 6 块真瓦片 + 9 幅合成图上对上游过门（数字见 §5）；
绿色均衡三档、色彩平滑五档、passthrough 双腿（逐位）、单色传感器腿（逐位）、
X-Trans 回退 + 提示、五模块链、分块/流式逐字节等价、边界 10 例全部过门；
耗时 422.6ms（10 线程，61MP，超 120ms 门，照实报）。

## 一、对照架加 demosaic

- 清单：`crates/lightamer-oracle/tools/extract.sh` 加 `demosaic` 一节 23 个片段，
  `--check` 23 个 `OK`，`--pincheck` 绿（全部 `dt` 片段在 `679d594f5d`，
  总数守卫 91 → 114）。
- `demosaic_tu.c`：按依赖序 include（predicates → simd → rcddefs → math →
  fcn → alloc → imagealloc → types → methodstr → gainmap struct → monopred →
  variance → basics → passthrough → ppg → rcd → fullscale → gainmap →
  回调改名后的 process/commit/pipe/defaults/roi；tiling 在改名区前已含
  （静态函数，无需改名））；`_method_str`
  独立成段（glue 构建开警告，静态未用函数会炸）。
- 中止顶掉（TU 内静态桩，同签名）：`vng_interpolate`、
  `xtrans_fdc_interpolate`、`xtrans_markesteijn_interpolate`、
  `lmmse_demosaic`、`_capture_radius`、`_capture_noise`、`_capture_sharpen`、
  `dual_demosaic`；`stubs.c` 全局桩：`amaze_demosaic`、
  三个 zoom 近似腿、4-Bayer CYGM 腿。`conversion_matrices_rgb` 与
  `dt_iop_image_copy` 复用 temperature/highlights TU 已有的逐字定义
  （初版在 stubs.c 重定义了一份，链接报重复符号，已删，见 §7-8）。
- `stubs/dt_shim.h`：`DT_DEBUG_TILING`/`VERBOSE`、`DISPLAY_NONE`/`MASK`、
  `DT_MEGA`、`DT_DEVICE_CPU`、`dt_free_align`（= `free`，非 Win 非调试分支）、
  `dt_mipmap_size_t`（值全抄）、`pipe.devid`、`image.exif_iso`、
  `darktable.unmuted` + 上面各桩的声明。
- `stubs/stubs.c`：`dt_get_available_mem` 定值 8GiB（从不分块；测试块都是
  KB 级，上游在该预算下同样不分块）、缩略图质量定死全质量（`FULL` 压过
  `0`，恒全质量，与转写侧一致）、`dt_dev_clear_scharr_mask` 空转、
  OpenCL 内存查询 abort。
- `csrc/chain.c`：demosaic 表行（`output_dsc` 置 4 通道 float）；
  vtab 加 `out_planes`（-1 表透传，demosaic 定 4），链缓冲逐段按位宽分配
  （此前全链同一位宽）；`fill_image` 吃 ISO；新入口 `oracle_run_demo` /
  `oracle_run_demo_temp`（`DemoFacts`/`DemoTempFacts`，基 facts 冻结不碰）。
  禁用的加宽件大声拒（`rc=2`，上游跳件直通在变格式下不可表达）。
- `src/lib.rs`：`CDemoFacts`/`CDemoTempFacts` 镜像（104/160 字节，两侧断言）、
  `DemoParams` 十五字段 + `defaults()`、方法码常量、`fill_demoparams`、
  `run_demosaic`、`run_rawprepare_temperature_highlights_hotpixels_demosaic`
  （五链）、`demosaic_roi_out/in`；旧 `run_chain`/`run_temp_chain` 改传输入
  位宽（旧调用方输入输出同宽，行为不变）；自测 3 个（passthrough 平场逐位、
  RCD 确定双跑、roi 原点归零）。
- README 行为替身表加 13 行；MANIFEST 加 demosaic 一节。

## 二、原样取了哪些行（31 段，23 文件）

- `demosaic.c`（`34ab7258`）：53-54（方法掩码）、56-78（方法枚举）、
  80-115（`_method_str`）、117-174（三枚举 + 参数表）、176-201（gui-data
  结构体，纯类型：`process` 取名）、291-307（提交数据结构）、309-332
  （缩略图质量 + `_demosaic_full`）、612-634（roi 对）、636-757
  （`_tiling_requirements`）、763-788（增益图两腿，查找恒 NULL）、
  811-1133（`process` CPU 全路）、1736-1829（`commit_params`）、
  1831-1840（init/cleanup_pipe）、1842-1873（`reload_defaults`）。
- `basics.c`（`7154e8a9`）：19-24（`SWAP`）、26-147（pre-median 双腿 +
  色彩平滑）、149-234（绿色均衡双平均）。
- `passthrough.c`（`b2ac3e83`）：20-59（单色 + 彩色双腿）。
- `ppg.c`（`466be376`）：20-225（`demosaic_ppg`，RCD 预遍）。
- `rcd.c`（`6ab796c4`）：63-422（pragma 对 + 定义 + `_safe_in` +
  `demosaic_box3` + `_cardinal_eps` + `rcd_demosaic`；OpenCL 尾不要）。
- `capture.c`（`1a104d85`）：49-77（`_get_variance_threshold`，纯默认值帮手，
  锐化腿本身不取）。
- `image.c`（`f6f2e34e`）：183-186（`dt_image_is_monochrome`）。
- `imageop_math.h`（`5a44a62e`）：162-180（`FC` + 颜色标 + 处理极值）、
  203-226（`FCNxtrans` + `fcol`）。
- `math.h`（`ff243dc6`）：127-145（`feqf` + `sqrf` + `mixf`）。
- `darktable.h`（`03c428c2`）：285-287（`DT_RCD_TILESIZE` = 112）、
  318-322（`DT_FMA`，ARM 走 `fmaf`）、644-648/654-659（float 对齐分配对）。
- `imagebuf.h`（`85c95405`）：26-32（`dt_iop_image_alloc`）。
- `dttypes.h`（`c1d907c4`）：43-51（缓存行宽）、57（对齐属性）、
  65-67（SIMD 通道数）、89-109（`for_each_channel`）、261-270
  （`max3f`/`min3f`）。
- `pixelpipe_hb.h`（`925780b0`）：409-412（`dt_pipe_no_mask_display`）。

没取的：界面全族、OpenCL 全族（含 `process_cl` 与 global 结构）、
`legacy_params`、`distort_mask`、元数据（`name`/`description`/`flags`/
`default_group`/色彩空间回调）、`vng.c`/`xtrans.c`/`lmmse.c`/`amaze.cc`/
`dual.c`/捕获锐化腿（中止桩顶）、近似缩放腿（恒全质量）。

## 三、转写做了哪些、没做哪些

- 参数：十五键全读（`ParamsDesc` 照上游表序），缺键回上游 `$DEFAULT`；
  `$MIN`/`$MAX` 域校验（median/dual 四档 cs 半径阈值增益/迭代/中心/双 moire），
  出界 `InvalidParams`；`green_eq` 越界钳回关（上游 `:1788-1793` 原样，
  不拒）；`color_smoothing` 方法/lmmse 读原文（上游不校验，镜像之；
  超出 int 的方法号/平滑数 `InvalidParams`，上游表里装不下这种值）。
- `commit`：传感器分类 + 方法替换逐字照 `:1761-1782`（拜耳/X-Trans
  互换、四拜耳、真单色、X-Trans passthrough 别名归一）；`median_thrs`
  非 PPG 置零（存而不读）；绿色钳制 + passing/非拜耳关；平滑的
  passing/四拜耳/真单色/dual 四杀；`run_fast` = Preview 管
  （本管线无独立 fast 管）。
- 落臂：RCD（拜耳，含无 CFA 的单色拜耳，过滤字 0）、单色 passthrough、
  彩色 passthrough（含 X-Trans 别名码）、MONO（真单色 sRAW）。
  默认 RCD 落 X-Trans → 上游本该换 Markesteijn，我们没有它，按计划卡
  走单色 passthrough + 类型化提示（`requested: 5, applied: 3`）。
  其余一切（PPG/AMaZE/VNG4/LMMSE/双 dual/X-Trans VNG/双 Markesteijn/FDC/
  垃圾方法号、非单色硬选 MONO、四拜耳传感器、捕获锐化开着且真会跑）
  全部 `Backend` 分类型拒绝，见下。
- 色彩声明进 Raw 出 RGB（`default_colorspace` 回 RAW，
  `output_colorspace` 显式 RGB，见 §7-1）；`output_format` 单通道浮点
  与四通道浮点都出四通道浮点，其余透传（平面恒 f32 使 U8/U16 不可达，
  `process` 只按通道数拒）。
- `roi_out` 恒等——相对上游的**显式偏离**（见 §7-2）：上游归零输出原点，
  本管线链式几何（`forward`/`backward_check`/流式探针/规划器逐位相等门）
  全要原点连续，归零会让分块与流式直接拒收；像素零影响（`process`
  不读输出原点，CFA 相位走输入原点）。`roi_in` 逐字（缩放截断、8 像素保底、
  scale 归 1）。
- `tiling()`：RCD 余量 10（`RCD_BORDER`），余臂 0；X-Trans 对齐 6 余 2
  （`vsnapper`）；因子按输入相对倍数（laplacian plea 同口径）：5 + 绿色
  1 + both 再 1，passthrough 5，单色 2；`maxbuf` 1；RCD 固定开销按线程数
  计（六缓冲 326144 字节 × 线程）。外来提交回默认声明（highlights 同款）。
- `process`：RCD 逐行转写（见 §4）；绿色双平均 + BOTH 组合；色彩平滑各档；
  单色 4 宽拷贝；`run_fast` 门照 `:898`（绿色）/`:1125`（平滑），预览跳过两者；
  `scale != 1` 拒（`RoiMismatch`）；小于 16 像素 RCD/单色拒（`Backend`，
  上游会悄悄换 VNG），passthrough 照上游豁免照跑；空块直接 Ok。
- 状态：四臂都不写 `dsc`（四拜耳那笔随拒绝同去），`PipeState` 原样过；
  通道数由管线按 `output_format` 线程化。
- 不做：OpenCL（含 RCD 的 CL 全尾）；图形界面；蒙版；PPG/AMaZE/VNG/
  Markesteijn/LMMSE/dual/X-Trans 算法（选中即拒）；捕获锐化（开着即拒）；
  DNG 增益图（查找恒 NULL，参数照存）；缩略图近似路（恒全质量）。

## 四、RCD 转写注记（以源码为准的五处险点）

1. `mixf` 即 `fmaf`（`DT_FMA` 在 `FP_FAST_FMAF` 下）：转写用 `mul_add`，
   单舍入逐位对。`procmax` 取 `fmaxf(1, max3f)` 同序同函数。
2. `lpf` 与 `PQ_Dir` 是同一块缓冲（上游复用）：step 4.1 只写部分格，
   step 4.2 读到的未写格是 step 2 的低通残留——确定性的，转写必须同享
   该缓冲（分开清零会在有效列差出像素）。其余五缓冲每块清零与上游等价
   （`VH` 环读、`rgb` 未写格的影响经逐项核对只落丢弃区，唯 partial 块
   上游显式清零，转写同之）。
3. PPG 第三遍必须串行：逐行读写同一 `out`（读上一行已改写、下一行未改写），
   上游 `DT_OMP_FOR` 在此是数据竞争，对照架（无 OpenMP）钉住串行语义，
   转写跟对照架。PPG 前两遍行独立，并行。
4. PPG 两处 interior skip 在窄缓冲（绿遍 17..26 宽、高 >26，红蓝遍
   11..20 宽、高 >20）上游会跳回触发点死循环：转写加前向守卫（只在
   `width > 2*border && height > 2*border` 才跳），有上游行为处逐字，
   上游挂死处取定义的终止语义（对照架同样会挂，不测该形状）。
5. RCD 并行按 tile-band（行带）：带内串行 tile、带间 rayon 并行，输出行
   域不交（`v*92+102` 两侧对齐），切片预先切好，`out_top` 换算绝对行号。
   中值腿（`pre_median`）RCD 传 `thrs = 0` 永不到，转写不定该腿并留据。

另：PPG 绿遍 `color` 数组确有未初始化通道读（上游逐字即如此），
对照门过了即实证两边行为一致（见 §5 逐位列），不展开。

## 五、门限与逐位表（全逐位相等）

门：平均绝对差 < 1/65535、容差内占比 > 0.9999（`compare_planes`）。
RCD 有开方除法，本可不逐位——但同 libm 同序，63 门 `max_abs` 全 0、
逐位比例全 1.0（`--nocapture` 实测；PPG 的未初始化通道读在该工具链下读零，
两边一致，遂逐位成立——换工具链若失配，先查该处）。

| 门组 | 门数 | mean_abs | max_abs | in_tol | 逐位 |
|---|---|---|---|---|---|
| 真瓦片 RCD 缺省（居中/四角/最亮，256+10 余量喂全比） | 6 | 0 | 0 | 1.0 | 全等 |
| 真瓦片绿色均衡三档（同中心块） | 3 | 0 | 0 | 1.0 | 全等 |
| 真瓦片色彩平滑 1..5 遍（同中心块） | 5 | 0 | 0 | 1.0 | 全等 |
| 合成 RCD（竖/横/双斜纹、棋盘、纯色、渐变、亮点、锐边） | 9 | 0 | 0 | 1.0 | 全等 |
| 合成 passthrough 单色/彩色（逐位断言） | 18 | 0 | 0 | 1.0 | 全等 |
| 合成绿色三档（缓坡，点火已证：输出异于关） | 3 | 0 | 0 | 1.0 | 全等 |
| Preview kind（= Full 关参，逐位断言） | 2 | 0 | 0 | 1.0 | 全等 |
| 单色 sRAW 4 宽拷贝（逐位）/ 无 CFA 之 RCD | 2 | 0 | 0 | 1.0 | 全等 |
| X-Trans 回退（RAF，提示在，逐位） | 1 | 0 | 0 | 1.0 | 全等 |
| 边界（四边贴边/四角/奇数宽/奇数高） | 10 | 0 | 0 | 1.0 | 全等 |
| 五模块链（4 真瓦片，rawprepare→demosaic） | 4 | 0 | 0 | 1.0 | 全等 |

分块与流式（1024² 真中心区，缺省 RCD）：

| 对比 | 结论 | 数字 |
|---|---|---|
| 整帧 vs 分块（25 块，小预算逼出） | **逐字节相等** | 全等，无需仿真 |
| 整帧 vs 流式（4 块） | **逐字节相等** | 全等 |

读法：RCD 有效半径即声明余量 10，余量够了分块/流式与整帧逐字节一致；
上游自己的块缝在本波形状下未出现（`_tiling_requirements` 的 10 即 RCD_BORDER）。
链上状态同测：发布系数、四路最大值、晚校正标志两边相等（4 门逐门断言）。

## 六、内存与时间

- 方法：`cargo test --release -p lightamer-iop-raw --test demosaic_mem`，
  整帧 A7R5（9568×6376 = 61.01MP，探针实测 extent）缺省 RCD，负载见 §9 守卫行（起跑 3.2）。
- 时间（正式构建）：10 线程 wall=422.6ms（门 120ms，**超了，照实报，未放宽**），
  单线程 wall=947.9ms；每百万像素 6.93ms（10 线程）/ 15.54ms（单线程）。
  两次 checksum 逐位同（`3.096289e7`，线程数无关，确定性实证）。
- 内存（`/usr/bin/time -l`，多线程轮）：峰值常驻 1471MB（含 harness 持有的
  解码帧 244MB + 输入拷贝 244MB + 输出 976MB），模块自有增量 ≈ 输出 976MB +
  RCD 暂存 ~3.3MB（10 线程 × 326144B），峰值占用（footprint）88.8MB。
  声明覆盖：5×976MB ≈ 4.9GB ≫ 实际峰值。
- 超门分析：单线程 948ms → 10 线程 423ms，加速比仅 2.2x：PPG 红蓝遍为保
  串行语义（§4-3，上游 OpenMP 在此数据竞争，对照架钉串行）无法并行，
  按 Amdahl 占主导；另起跑时负载 3.2 有争用。算法未动（提速属优化波范畴）。

## 七、与任务书读法不一致处（以源码为准）

1. 出色彩空间是 RGB 不是 Raw：任务书称「进 Raw 出 Raw」，源码
   `output_colorspace`（`:589-594`）显式回 `IOP_CS_RGB`（`default_colorspace`
   的 RAW 只管默认）。转写照源码：声明（Raw → RGB）；`negotiate` 只管
   链内边界，末节点 trailing RGB 合法（`negotiate.rs:35-47` 亲核）。
   上游文件在基线是 2244 行（任务书称 2262，钉点行数差）。
2. `roi_out` 取恒等不归零（见 §3）：归零会让规划器逐位相等门、
   流式 `probe_growth` 的 `contains` 门、`backward_check` 回程门三处拒收
   demosaic（亲核源码，非推断），分块/流式验收即不可做。像素零影响。
3. X-Trans 回退的触发条件收窄为「参数法 = RCD 且解出 Markesteijn」：
   显式选 Markesteijn/VNG/FDC/拜耳 passthrough 码的一律拒绝（任务书
   「选到了就拒绝」），只有默认 RCD 被上游替换才回退 + 提示。
   拜耳上传 X-Trans 码被上游换成 RCD 的，照跑 RCD 不提示（上游提交语义如此）。
4. 绿色 lavg 阈值要 ISO，管线此前无 ISO 通道：`RawFacts` 加 `iso: f32`
  （0 表未知，同上游 `image.c:2609` 初始化），解码 `fill_facts` 填充，
   15 处 `iso: 0.0` 字面量同步（见 §8 路径清单）。属范围必需的最小扩展，已如实记录。
5. 4-Bayer + passthrough 上游本可跑，转写一律拒绝（任务书拒绝清单有
   「四拜耳传感器」，从任务书）。
6. `MONO` 法 + 非单色：上游 CPU 路在小于 16 像素时改走 VNG4（`:842-844`，
   豁免只列 passthrough 双码，`process_cl` 才豁免 MONO），≥16 则照跑 4 宽拷贝
   （1 宽输入按 4 宽读，上游越界）；转写一律拒绝（不悄悄换，不复刻越界）。
7. 小于 16 像素 passthrough 照跑不拒（上游豁免，逐字跟）；RCD 16..19
   跑 PPG-only（`rcd_demosaic` 早退，逐字跟）。
8. `dt_colorspaces_conversion_matrices_rgb` 与 `dt_iop_image_copy` 初版在
   stubs.c 各放了一份 abort/拷贝桩，链接与 temperature/highlights TU 的
   逐字定义撞车（`duplicate symbol`，macOS 链过去了但不可靠），已删桩，
   改调逐字定义；`piece_cfa.inc` 同理只留 hotpixels TU 一份。

## 八、新增测试清单（33 个 + ignored 探针 2 个）

oracle 自测 3（passthrough 平场逐位、RCD 确定双跑、roi 原点归零）；
traits 单测 1（提示体携带请求/应用码）；
转写单测 14（描述元数据、拜耳 RCD 落臂、X-Trans 回退 + 提示、拒绝表、
passthrough 别名映射、捕获三态、四拜耳/非 RAW、单色双态、绿色钳制门、
roi 对、分块小块拒/跑、scale/通道拒、RCD 烟雾有限零 alpha、参数非法三例）；
demosaic 对照集成 12（注册表覆盖、RCD 缺省六真瓦片、绿色三档、平滑五档、
合成九幅、合成绿色点火、passthrough 双腿 × 九幅、边界十例、X-Trans 回退、
单色 4 宽、无 CFA 之 RCD、Preview 快路）；
testkit 五链集成 1（4 真瓦片）+ 分块/流式等价 2。
旧测试：除 15 处 `RawFacts` 字面量各加一行 `iso: 0.0`（行为零影响，
仅 ISO 缺省）外，一行未动；前三波对照测试与三方法测试断言零改。

## 九、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工与全套前均为
  `GUARD PASS (heavy=0 free=46~52% …)`；并行度 ≤6；无 `caffeinate`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  394 passed / 0 failed（40 个 `test result` 行全 ok；新增 33 计入 + 2 ignored
  探针；旧测试零删改行为，仅 15 处 `iso: 0.0` 一行）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0（中途修掉十批：
  similar_names（转写名原样保留，加 allow 留据；测试侧改名）、
  unreadable 位字面量 hex 化、`manual_clamp`（`cardinal_eps` 改 `clamp`，
  NaN 语义同；`CLIP` 保持显式分支）、`too_many_lines`（转写单函数留据）、
  循环计数器改 `enumerate`、usize→i32 改饱和减法、`is_multiple_of`、
  `array_chunks_mut`（后因工具链无该方法改回索引循环）、
  `format!`→`to_owned`、`contains`、`float_cmp`（位比）、
  `large_stack_arrays`（堆分配）、`assert_is_empty`、`map_unwrap_or`、
  `wildcard_in_or_patterns`（枚举全列）、测试 `panic!`→`expect`/
  `unreachable!`）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0（中途修断链 1：`rcd` 私有模块改纯代码引）。格式：
  `cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`cargo deny check` → exit 0（advisories/bans/licenses/sources 全 ok）。
- 演示：五个 `Scripts/rust-*-demo.sh` → 全 exit 0。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh <m> --check` →
  rawprepare 15 / hotpixels 12 / temperature 23 / highlights 41 /
  demosaic 23 个 `OK`；`--pincheck` → `PINCHECK OK: all dt fragments at
  679d594f5d`（总数守卫 114）。
- 63 门全逐位（见 §5；59 单模块 + 4 五链）；分块 25 块逐字节、流式 4 块逐字节；
  `lookup_implemented("demosaic")` + 两表覆盖（单测钉死，15 字段）。
- 范围：`git show --name-only HEAD` 65 路径——允许清单内全部（含复审日志）+
  范围必需的 7 处单行：解码 ISO 填充（`decode/pipe.rs`）与 6 处
  `iso: 0.0`（engine/iop-color/iop-display/pipeline 的测试 helper，
  VERIFY.md:184 先例：越路径但合理、如实记录）；零新增外部依赖，
  `Cargo.lock` 零变化。

## 十、复审（`B41-review.log`，`PASS / 6 error + 3 minor`）

只读自审（`omp -p`，钉提交 b6cf0d5，未构建/未测试；日志去首行 harness
噪音后逐字落盘）。9 条全修，全是报告/注释口径，无像素改动：
E1 §7-4「27 处」→ 15（与 §8 一致）；E2 §7-6 补「<16」条件 + ≥16 照跑拷贝
（上游越界，转写一律拒绝）；E3 §6 尺寸 9504×6336 → 9568×6376
（=61.01MP，与探针实测 extent 一致，原 9504 系误记名义值）；
E4 「59 门」→ 63（59 单模块 + 4 五链）；E5 §1 改名组去 tiling
（静态含在前，不在改名区）；E6 §3 U8/U16 改口径（平面恒 f32，
`process` 只按通道数拒）；M1 平滑门 `:898` → `:1125`；M2 `scale_down`
改 f32 除法（与上游逐字同，scale=1 零影响）；M3 FCNxtrans 锚 `:204-217`
→ `:203-215`。另自查顺手两处：`unmuted` 引用 `:466`→`:457` + 类型改
`int32_t`（与上游同），`dump_pfm_module` 引用 `:477`→`:503`
（UP1 换钉后旧行号，未同步）。修后重验：全套测试、lint、文档、五个演示、
`--check` 五跑全重跑（§9 数字为重跑后终值）。
