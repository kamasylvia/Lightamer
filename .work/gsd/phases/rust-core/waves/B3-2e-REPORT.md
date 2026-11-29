# B3-2e 报告：highlights 基于分割（segmentation based）

lane B3-2e（omp）。HEAD 起点 `e02578a2`（已亲核；任内塔台另落
`03cdc2d7`“C/C++ 只许以外库与对照架存在、新 C/C++ 须用户首肯”，本段
9 个 C 片段即任务书点名要的对照架增量，属用户已首肯之列；NOTICE 两处
改动分区合并零冲突）。工作树里 `VERIFY.md` 与任务书有塔台未提交的改动，
未碰。上游基线一律 `release-5.7.0`（`Lightamer-rust-spike/refs/dt-master`，
只读）。行号无前缀指 `src/iop/hlreconstruct/segbased.c`；`segmentation.c`、
`highlights.c` 等另注。

## 一、三条先查清的事

### 1. 随机数：确定的，逐位复现

- 噪声只加在重建段（`_add_poisson_noise`，`:386-412`），每段独立状态：
  `state = [splitmix32(ymin), splitmix32(xmin), splitmix32(1337),
  splitmix32(666)]`（`:395`，种子取段包围盒原点），4 次丢弃式
  `xoshiro128plus` 热身（`:396-399`），再按行主序逐像素
  `poisson_noise(lum*noise, noise, col&1, state)`（`:400-411`）。
  无时间、无线程号、无全局状态。
- 标量腿（`noise_generator.h:95-108`）与 B3-2c 的 SIMD 腿同分布
  （Box-Muller + Anscombe），种子/取整逐行转写；指数/对数/三角两边调
  同一系统 libm。2034 道合成门 + 24 道真瓦片门 + 24 道链门 `max_abs`
  全 0（见 §5），序列逐位一致自证。

### 2. 并行归约顺序：逐处分类

两文件 + 距离变换 + 高斯核共 19 处 OpenMP 构造（`DT_OMP_FOR` /
`DT_OMP_PRAGMA(parallel)`；`DT_OMP_DECLARE_SIMD`/`DT_OMP_SIMD` 是空提示，
无语义），对照架（无 OpenMP 构建）一律串行，转写按表处理：

| 位置 | 内容 | 类别 | 转写 |
|---|---|---|---|
| `segbased.c:127` | `_calc_plane_candidates` 段循环 | 各写各段 val（`schedule(dynamic)` 只影响分工） | 串行（段数少，值与任何顺序一致） |
| `segbased.c:230` | `_initial_gradients` | 各写各格 | rayon 行并行 |
| `segbased.c:254` | `_segment_maxdistance` max 归约 | max 可结合（含 NaN：NaN 作底元仍结合） | 串行（值与任何顺序一致） |
| `segbased.c:299` | `_calc_distance_ring` | 写本环、读上一环（环带不交叠，无环内读写） | **串行**：读写同一平面，安全 Rust 切不出互斥借用；值与串行上游一致 |
| `segbased.c:354,363` | blur 区暂存/写回 | 各写各格 | 串行（区小；值与任何顺序一致） |
| `segbased.c:374` | strength 缩放 | 各写各格 | rayon 行并行 |
| `segbased.c:400` | 泊松噪声 | 状态链行主序 | 串行（必须） |
| `segbased.c:425,435` | 边带扩展两遍 | 各写各行/列 | 第一遍 rayon 行并行，第二遍串行（跨步共享，值一致） |
| `segbased.c:520` | populate（`+\|` 归约） | 整数加/或（精确，与序无关）+ 各写各格 | 串行（值与任何顺序一致） |
| `segbased.c:580` | 三平面 `segmentize` | 三个独立表 | 串行（值一致） |
| `segbased.c:594` | 候选回写 | **上游并行构建在此竞写**（见下） | **串行行主序**（唯一定义序） |
| `segbased.c:637,684,703` | 预填/回写/终写三遍 | 各写各格 | 预填 rayon 行并行，回写 rayon 行并行，终写串行拷贝 |
| `segmentation.c:218,289` | dilate/erode | 各写各格 | rayon 行并行 |
| `distance_transform.c:118` | max 归约 + 列/行两遍 | 列间/行间独立 + max 可结合 | 串行（值与任何顺序一致） |
| `gaussian.c` 三核 | 9x9 卷积 | 各写各格 | 1 宽核 rayon 行并行（2/4 宽只为链接取出，不转写） |
| `box_filters.cc` | boxmean 行/列两遍 | 行间独立；列内 lanes 独立 | 行 rayon 并行，列串行（跨步共享，值一致） |

候选回写竞写（`segbased.c:614`）：`tmpout[idx] = plane[color][o] =
fmaxf(inval, oval)`——同一 3x3 块的 9 个 raw 格共享一个平面格 `o`，
而 `oval` 逐 raw 格不同（经 `_calc_refavg`），上游 OpenMP 静态调度下
last-writer-wins 原则上不确定（跨 chunk 边界即换赢家）。对照架串行构建
钉住行主序（后写覆盖先写），转写照此串行。门全绿即互证。

### 3. 整张图：与对向法同三重门

上游 `modify_roi_in`（`highlights.c:356-389`）对分割与对向一视同仁
（`use_opposing` 含 `SEGMENTS`），`commit_params`（`:1039-1040`）对两者
同置 `process_tiling_ready = FALSE`。转写照对向法三重门原样扩展：
`roi_in` 对 `MODE_SEGMENTS` 同返整张（`mod.rs`）；流式靠整张增长在
admit 探针以 `GeometryChange` 拒（分配前，`segments_refuses_streaming…
` 钉死预算/轨迹原样）；整帧若被切块 `process_dims` 以 `RoiMismatch` 拒
（与对向共用一门，错误串参数化方法号）。`tiling_callback` 分割臂
（`:441-448`）只算内存用于检查（factor 3.0 + 段表 overhead），不切块；
其实测不足，见 §6。

## 二、对照架加分割一路

- 清单：`tools/extract.sh` 的 `highlights` 一节加 9 个片段（31 → 40），
  `--check` 40 个 `OK`（见 §9）。
- `highlights_tu.c`：删 `_process_segmentation` 的 abort 替身，按依赖序加
  9 个 include（segmath/poisson 在 noise 之后、fill/distance_h/
  segmentation/distance/gauss 在 refavg 之前、segcand/segbased 在
  laplacian 之后、`process` 重命名块之前）；`_provide_raster_mask` 与
  `process_visualize` 的替身保留（仍不可达）。
- `_calc_refavg` 去重：`highlights_refavg.inc`（B3-2b 取 `:186-222`）已在
  TU 内，`segbased.c` 取 `62-184` + `224-758` 两段跳过该区间（MANIFEST 注明）。
- `stubs/dt_shim.h`：`ABS`（glib 语义，调用点无副作用）、
  `DT_OMP_PRAGMA`（空，`darktable.h:125` 无 OpenMP 分支；连带吞掉
  `dt_omp_firstprivate`）、`DT_DEBUG_PERF`/`DT_DEBUG_PIPE`（值引
  `darktable.h:355-380`）、管 `iwidth/iheight/iscale`（类型引
  `pixelpipe_hb.h:168-170`）、`dt_dev_pixelpipe_type_to_str` 声明。
- `stubs/stubs.c`：管类型名替身（恒返 `"oracle"`，只喂静默日志）。
- `csrc/chain.c`：管填 facts 全尺寸 + `iscale = 1.0`（无降采样；tile
  即整图， slot 预算数自己的像素）。
- `src/lib.rs`：`HlParams` 文档改六法全跑；加 `segmentize_probe`（调
  TU 尾 glue `oracle_segmentize_probe`：verbatim combine + segmentize，
  回 data/nr/boxes/slots）+ `SegmentProbe`；加自测 3 个（§8）。
- README：行为替身表删分割 abort 行，加管名替身 + 管尺寸两行；TU 段补
  探针一句。MANIFEST 加 9 行 + 两段修订。
- 不抽：`distance_transform.c` 的三行上游相对 include（TU 内有对应体）；
  高斯核 2/4 宽的转写（对照架为链接取出，转写只做 ch=1 调用的 1 宽核）；
  距离变换 `MASK`/default 两臂的转写（驱动恒传 `NONE`，对照架为链接
  取整函数）；`box_filters.h` 等已有（复用 B3-2c 的 boxmean TU 链接）。

原样取了哪些行（manifest 即清单）：

- `segmentation.c`（`51fb5456`）：1-664 整文件。
- `segbased.c`（`62545f63`）：62-184（重建综述注释 + 平面 define +
  标准差/权重/候选三函数）+ 224-758（梯度/环/噪声/边带 + 驱动）。
- `distance_transform.h`（`bda4b16a`）：1-38 整头；`.c`（`76798b44`）：
  59-155（一维遍 + 变换，跳 include）。
- `gaussian.c`（`43fc05e6`）：90-125（9x9 系数）+ 513-585/588-667/
  669-748（三核）+ 750-774（分发）。
- `noise_generator.h`（`b3451f1a`）：95-108（标量 poisson）。
- `math.h`（`689dc106`）：80（`CLAMPF`）+ 127-132（`feqf`）+
  135-138（`sqrf`）+ 386-403（fast hypot 双腿）+ 405-412（scharr）。
- `imagebuf.c`（`f2621b7e`）：269-309（fill）。

## 三、转写做了哪些、没做哪些
- 新 `highlights/segmentation.rs`（表 + 闭合 + 漫水，~1000 行）与
  `highlights/segments.rs`（驱动 + 距离/高斯/泊松/boxmean，~1500 行）；
  `mod.rs` 注册 + 接线（commit 去拒绝、`roi_in` 整帧、`tiling` 分割臂、
  `process` 第六臂 + `run_segments_leg`、`process_dims` 整帧门扩展）。
- 预处理复用不对抄：`opposed::run` 原样不动，加 `opposed::run_keep`
  （自有 kept 缓冲调 `run`，零重复像素逻辑）；`opposed::calc_refavg`
  加 `linear` 参（`false` 即 cube-root 形，两处旧调用传 `true`，像素零影响，
  旧门全绿为证）。`_process_opposed` 的 `ovoid` 输出循环是死写（分割覆写
  整面），只在早退时以拷贝复现（`goto finish` 跳过终写，对应输出即预存面）。
- dilate/erode 八环写成 `(dy,dx)` 偏移表（`RING_1`..`RING_8`）：读集与
  上游 OR/AND 树逐项同，分级早退真值一致；ring-8 两处上游笔误逐字节保留
  （`:194` 的 `(-5,+6)` 不对称、` :206` 末项重读 `(-7,+6)` 而非 `(+7,+6)`），
  探针 66 组对照钉死。
- 未发布白平衡读零：驱动直读 `dsc.temperature.coeffs`（`:463` 无门），
  对照架 memset 管读出全零；转写 `enabled` 为假时读零（单模块 harness
  专有语义，链上 temperature 恒发布，两边读发布值）。`correction`
  照对向同式（late 门 + 双精度比收窄一次）。
- `tiling()` 分割臂：factor 5.5（量出 5.04x，上游 3.0x 不足，见 §6）、
  overhead 照上游段表式（`w*h/4000*100` 字节）；`roi_in` 整帧；
  maxima 不更新（`:1001-1008` 排除集本就有分割，零改动）。
- 不做：GUI 蒙版三臂（`do_masking` 恒假，vmode 无 GUI 恒 OFF；终写恒拷
  kept 面）；距离 `MASK`/default 两臂（无调用者）；OpenCL；缩略图快路
  （恒全质量，与整帧逐位一致，旧单测仍钉）。
- 分配失败一律 `try_reserve_exact` → `Backend` 分类型失败（含漫水栈——
  上游静默产空表，本管线大声拒绝，与对向/小波先例一致）；栈满则照上游
  静默丢弃继续漫水（结果相关语义，不可改成失败）。

## 四、门限与逐位表（全逐位相等）

门：平均绝对差 < 1/65535、容差内占比 > 0.9999（`compare_planes`）。
分割有幂/指数/对数/三角/hypot/cbrt，本可不逐位——但同 libm 同序，
全部 `max_abs` 全 0（`--nocapture` 实测；逐位比例全 1.0）。

| 门组 | 门数 | mean_abs | max_abs | in_tol | 逐位 |
|---|---|---|---|---|---|
| 合成扫（6 图案 ×6 相位 ×clip{0.5,1.0} ×recovery 0..6 ×cand{0.4,0.9} ×comb{2.0,7.0}；rebuild 档 strength 0.5 + noise 0.1） | 2016 | 0 | 0 | 1.0 | 全等 |
| 合成 strength/noise 网格（recovery{0,1,5} ×strength{0,0.5} ×noise{0,0.1}） | 12 | 0 | 0 | 1.0 | 全等 |
| 真瓦片单模块（4 区 ×clip{0.5,1.0} ×recovery{0,2,6}；brightest/darkest 带 2 倍白点 8×8 过曝块；recovery 档 oracle 双跑确定性守卫） | 24 | 0 | 0 | 1.0 | 全等 |
| 三模块链 rawprepare→temperature→highlights（4 区 ×6 重建集，wb 发布态；brightest/darkest 带过曝块） | 24 | 0 | 0 | 1.0 | 全等 |
| 分割表探针（11 掩膜 ×combine{0,1,2,4,6,8}，data 除末行/nr/boxes/slots 全等，末行见 §6 第 9 条） | 66 | —（整数表） | — | — | 全等 |

链上状态同测：发布系数、四路最大值、晚校正标志两边相等（24 门逐门断言；
单模块侧另断两侧皆未发布）。合成图案：单通道/双通道/三通道过曝 +
分散四小块 + 20px 大块 + 全平（base 在零系数下全员过线，判别力在块形；
真瓦片是全重建覆盖，与补绘先例同构）。流式：分割分配前拒绝
（`GeometryChange`，预算/轨迹原样）。

六个方法都选得到：`all_six_modes_commit` 钉死 0..5 全提交
（`untranscribed_modes` 旧测退役）；前五个方法的测试一个不改、照旧通过
（§9 全套终值）。

## 五、内存与时间（2048² 缺省参数 + A7R5 推算）

- `/usr/bin/time -l`（debug 单跑，1.64s test / 2.31s real）：
  峰值常驻 536,625,152 B（511.6 MB，含 harness 持有的 61MP 整帧 u16 解码
  约 122MB），峰值占用 88,769,232 B。探针 checksum
  `sampled sum=8.548564e6 pixels=4194304`。
- 模块自有增量（2048² 平面 16MB）：输入 16 + 输出 16（管线持有）+
  kept 16 + 掩码 2.7 + 8 平面 14.9 + 段表×4 15.0 + 漫水栈 0.1 ≈
  80.7MB = **5.04×16**。上游声明 3.0x（48MB）不足——以量出为准改声明
  factor **5.5**（88MB，余量 9%），overhead 留上游段表式。
- 推 A7R5 整帧（9504×6336 ≈ 60.2MP，平面 ≈ 240.8MB）：模块峰值 ≈
  输入输出 481.6 + kept 240.8 + 掩码 40.1 + 8 平面 216.8 + 段表 216.8 +
  杂项 3.4 ≈ **1.20GB**（4.98x）。Full/Export 预算 4GB：放得下；
  Preview 1GB / Thumbnail 512MB：`check_footprints` 照声明拒绝（整帧法
  应有语义）。`tiling` 单测钉死 factor 5.5 + overhead 式。
- 分配失败走 `try_reserve_exact` → `Backend`（见 §3）；测试只用瓦片
  （`pipe_input(region)` 经 `RawSample::region`），单测试二进制单解码，
  无并发加载。

## 六、与源码读法注记（共 9 处）

1. 未发布系数读零不读幺：驱动 `:463` 无门直读，对照架 memset 管是零；
   转写未发布读零（§3）。小波/对向的有门读幺设计不受扰（门不同）。
2. `combine` 浮点进整参是截断（C 隐式转换），`combine as i32` 同义；
   半径 0 仍做一遍 3x3 扩张（`radius < 2` 在第一环后返回）——"combine 0
   = 不动"是错觉，探针 `size == 36` 钉死。
3. erode 最高只到 ring 5（`:267-279` 后无 6..8 环）：combine 8 的回蚀
   只验 5 环；dilate 才有 8 环。
4. combine 的底边带从 `height-border-1` 开始（`:306`），差一行的上游
   形状——转写照抄（探针除末行外全等自证，见第 9 条）。
5. RGB 平面在 `h%6==5` 等尺寸下有单行既不填充又不扩展（populate 上界
   与边带起点错开）：暴力验 1..300 + 2048 + A7R5 尺寸，gap 行恒落在一切
   读界之外（候选/预填/距离/环/噪声诸循环上界恰将其排除），零初始化与
   上游未初始化读逐位一致——有证明，无侥幸。
6. `recout` 的 9 与 h-10 两行跳过梯度写入（循环从 10 起，边带盖到 8），
   留的是 populate 以 ref 别名写入的值（两边同写，确定性），而非零——
   仅从未写入的 gap 格才是 0/堆残留之别；200 轮交替毒化跑逐位稳定
   （临时实验，已删），真瓦片 recovery 门另带 oracle 双跑确定性守卫
   （§4，16 门全过）。结论（逐位一致）成立，机理以此条为准。
7. ring-8 两处上游笔误（`:194` 不对称项、`:206` 重读项）逐字节保留，
   见 §3。
8. 上游 tiling 声明 3.0x 不足（量出 5.04x）：声明改 5.5x（§5），
   overhead 留上游式。上游禁分块故其声明只用于检查，低估无后果；
   本管线 `check_footprints` 真读声明，必须诚实。
9. combine 拷贝路径（半径 ≤3）把未初始化暂存 memcpy 到 data 末行：
   首轮全套并行跑实测该行堆历史相关（fresh 零/churn 残留），探针
   对照遂屏蔽末行比对——一切消费循环止于 `height-border` 及以内，
   该行无读者（已逐循环核界），转写零值在定义域内逐位一致。

## 七、新增测试清单（12 个 + ignored 探针 1 个，净 +11）

oracle 自测 3（分割未裁剪直通、裁剪块重建确定性双跑、探针扩张块）；
转写单测 5（分割表探针对照 66 组、slot 钳制、退化尺寸拒绝、六法全提交、
分割子帧拒绝，其中六法全提交替换旧 `untranscribed_modes`，净 +4）；
display 对照集成 2（合成 2028 门、真瓦片 24 门）；testkit 链集成 1
（24 门）+ 流式 1（分配前拒绝）；display 内存探针 1（ignored，2048²）。
旧测试：`untranscribed_modes` 改为六法全提交（4 已转写，必须改）；
roi/tiling 两测追加分割断言（必须改）；其余一行未动。
演示/bench：`highlights` 在 `Scripts/rust-*.sh` 与 `apps/lightamer-cli`
零引用（grep 全仓零命中），无事可做。

## 八、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工 `GUARD PASS (heavy=0
  free=81% …)`；全套前 `GUARD PASS (heavy=0 free=82% …)`；探针前
  `GUARD PASS (heavy=0 free=82% …)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=895 failed=0 ignored=8`（884 + 净增 11，见 §7；首轮 895/1/8，
  唯一失败即 §6 第 9 条的末行堆残留，屏蔽末行后重跑全绿；修完复审 8 条
  再重跑，数字为末轮终值。中间一轮 896 含已删的临时毒化实验测，不计）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0（中途修掉六批：
  chunks_exact→手动 quintuple 映射、slot 切片改七路直分、
  单字符名三处 allow、环 8/单测 casts 四组、too_many_lines
  拆 rebuild/run/两测试、too_many_arguments 补 allow×2、collapsible_if
  三处 let 链、similar_names 改名、identity_op 活值化；像素逐位不变，
  重跑对照确认）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0。格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`Scripts/check-licenses.sh` → exit 0。
- 演示：五个 `Scripts/rust-*-demo.sh` → 全 exit 0。
- `tools/extract.sh highlights --check`（`LIGHTAMER_DT_REF` 指向参考克隆）
  → 40 个 `OK`；`rawprepare/hotpixels/temperature --check` → 15/12/19 个 `OK`。
- 全部瓦片过门；`max_abs` 全 0、逐位比例全 1.0（见 §4）。
- 六法全提交（单测 `all_six_modes_commit` 钉 0..5；旧 `untranscribed_modes`
  退役）；`--check` 前三模块照旧一致。
- 范围：`git show --name-only HEAD` 仅纪律路径；外部包零新增，
  `Cargo.lock` 零变化（新测试无新依赖）。

## 九、复审（`B3-2e-review.log`，`PASS / 1 error + 7 minor`）

只读自审（`omp -p`，钉提交 + `--check` 四跑 + 转写逐行对，未构建/
未测试；复审日志逐字落盘）。8 条全修：

- E1：整帧门不验 scale，`tile_scale` 取 `rin.scale`，直接调 scale≠1 时
  与对照架恒 1.0 的 `iscale` 分叉 → 门加 `rin.scale != 1.0` 拒绝
  （`float_cmp` allow + 注据），子帧单测加 scale-0.5 档。
- M1/M2：`mod.rs` 两处旧锚漂移（default_clip `:1235`→1252、非 RAW
  `:1031-1032`→1027-1028）→ 逐项实证修正（逻辑零动）。
- M3：`INV_2P24` 注 `:64`→65（segments + laplacian 同款注释双修）。
- M4：距离门 `<= 3.0` 改 `!(x > 3.0)` 保 NaN 语义（上游 `:655` 形）。
- M5：`segment_id` bound 改 C 式 `as usize` 回绕（expect 注据），
  与 `:97` 逐位同（含不可达的非正输入）。
- M6：注记 6 机理改 stale-ref 解释（本报告 §6 第 6 条已改）。
- M7：`run_keep` 文档补早退分支说明。

修后重验：全套测试、lint、文档、五个演示、`--check` 四跑全重跑（§8 数字为
重跑后终值；另自查补终写锚 `:703-717`→`:703-745` 一处，同批入修；M4 的取反
又触发 `neg_cmp_op_on_partial_ord`，加 allow 注据，重跑 lint 与对照门全绿）。
