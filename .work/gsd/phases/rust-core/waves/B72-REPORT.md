# B7-2 报告：`cacorrect`（RAW 域色差校正）转写 + C 对照架 + 61 MP 探针

- 日期：2026-12-03
- lane：B7-2（B7 两级色差校正的第二批；`cacorrectrgb` 桩原样留给 B7-3）
- 开工 HEAD：`9e5873ec`（B7-1 收口；`git rev-parse --short HEAD`）
- 上游基线：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（只读 `git show`/`rev-parse` refs worktree，未 checkout/修改；未碰 `darktable` 与 `darktamer`）
- 全程：产品纯 Rust；C 只进 `crates/lightamer-oracle`；零新增外部 Cargo 依赖；未碰用户照片库与凭据；未开 GUI；未 `git push`。未读任何图片。
- 结论头：**对照门全逐位零差；61 MP 默认参数 487.5 ms（min）/ 498.0 ms（median），计划门 300 ms 未达——如实报数停手，不改算法（§4）。计时轮机器状态 swap 高/load 高，按规标 `UNRELIABLE`（塔台安静时复量）。**

## 1. 交付清单

### 1.1 `cacorrect` 模块（`crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs`，桩→实现）

- `DESC`：`order` 沿用桩 `(5.0, 5)` 双键；`group = Correction`（上游 `CORRECT | TECHNICAL` 首 tab 胜，照 hotpixels/dither）；`flags = NONE`（上游仅 `ONE_INSTANCE`，由 `history.multi_instance: false` 表达，绝不带 `TILING`）；`colorspaces` Raw→Raw；`params` 两字段（`avoidshift: Bool` 默认 false，`iterations: Enum` 五名照 `$DESCRIPTION`，默认 `"twice"`）；`history` 非多实例、非文档级。
- `commit`：解析两参数；`Preview → run_fast` 且 `avoidshift` 关闭（demosaic 先例：我方无独立快管线）；`Thumbnail` 保留 `avoidshift`（见 §5 偏差 1：`dt_pipe_is_preview` 只测 `PREVIEW` 位）；非拜耳（X-Trans/无 CFA/彩色非 RAW/单色旗/4Bayer）→ `applies = false` 透传；CFA 快照为原点 dcraw 字（整幅调用恒原点零位移）；帧尺寸入提交供 `roi_in` 与整幅门。
- `roi_out` 照上游（恒等 + 原点 `max(0, ·)`）；`roi_in` 整幅（原点 0 + 帧尺寸 + scale 1.0）；`tiling` trait 默认（无 `TILING` 标志，B7-1 后管线恒不分块）；`stats` 默认 `Local`。
- `process` 整幅门：`roi_in` 非整幅（原点/尺寸/scale 任一不合）→ `RoiMismatch` 类型化拒绝；`w < 17 || h < 17` → `RoiMismatch`（四角填充读行列 `9..=16`，上游小尺寸越界读，见 §5 偏差 3）。
- 转写：CPU `process` 全转写——`_LinEqSolve`（f64，含主元跟踪的符号赋值怪癖 bug-compatible）、诊断遍（CFA 散射、8 向边界填充、绿色方向插值、高低通滤波、逐块二次拟合）、归约（块序顺序折叠，对单线程上游逐位）、`median9f`（glib MIN/MAX 三目形，NaN 语义一致）、4/2 阶多项式拟合、校正遍（拟合求值——`float += double` 逐轮经 f64 舍入、`bslim` 钳位、`mixf` 双线性、`mul_add` 对应 `fmaf`、梯度权重分支、去饱和）、avoidshift（半分辨率因子 + B7-1 `GaussianBlur::new(…, 1, [10], [0.1], 30, Zero)` + `blur_in_place`，`redfactor`/`bluefactor` 独立实例）、writeout（`out * scaler`）。内存不足走 `try_reserve_exact` 类型化 `Backend`，不静默降质。
- 并行（rayon，结果与线程数无关，门钉死）：诊断块、校正块、拷贝/回写行、因子行（按因子行分组——同组两图行恒落异平面，病态字也在组内保序）。两个保序结构：①绿色补丁按块序合并（重叠块边区值不同，上游 OpenMP 下竞态、单线程后写胜——补丁合并即单线程语义）；②校正补丁全收齐再落盘（块读校正前缓冲，早合一 chunk 会污染后 chunk 的散射——大网格首轮 14 ULP 根因，见 §8）。
- `Cargo.toml`：`rayon`/`lightamer-raster`/`serde_json` + dev（`lightamer-oracle`/`lightamer-raster`/`lightamer-testkit`，照 iop-raw）。

### 1.2 C 对照架（`crates/lightamer-oracle`，测试专用）

- `tools/extract.sh` 新增 `cacorrect` 模块 10 行（`types/lineq/process/roi/defaults/commit/pipe` 七段 + `median9/scaled_copy/bayer_pred`；blob `c46c8918`/`dea92cbe`/`0791c030`/`f6f2e34e` 经 `rev-parse` 实核），清单 242 → **252**；`--check` 10/10 OK，`--pincheck` 全 `0217b5f1d5`。复用不断行：`pipe_type_enum`/`highlights_fast_pred`/`temperature_preview_pred`/`highlights_simd`/`demosaic_alloc`/`gaussian_types`/`gaussian_clampf`/`demosaic_math`/`processed_max`（`FC`/`mixf`/`sqrf` 零新行）；roi 拷贝与高斯体分别链 highlights/gaussian TU。
- `csrc/cacorrect_tu.c`（新，verbatim + 直接入口）：shim + `sys/types.h`（`_LinEqSolve` 的 `ssize_t`）+ 依赖序片段，`process/commit_params/reload_defaults/init_pipe/cleanup_pipe/modify_roi_out/modify_roi_in/distort_mask` 宏改名；直达入口 `oracle_cacorrect_run`（参数 + 管种 + FAST 位 + 处理最大值 + CFA + bayer 门进，像素出；失能片拷贝透传如调度器跳过）与 `oracle_cacorrect_roi_out/roi_in`（后者显式 `buf_in`——`oracle_roi_map` 留零会答 0×0 帧）。
- `csrc/cacorrect_glue.c`（新，警告编译）：`oracle_cacorrect_fill` + `oracle_cacorrect_params_size`。
- `chain.c` 加 `cacorrect` 行（逐字 roi 对 + `reload_defaults` + 描述符恒等 `output_dsc`）；`oracle_abi.h` 声明；`build.rs` 注册 glue + TU + 10 个 `.inc`（rerun 守卫同批）；`src/lib.rs` 加 `CACORRECT`、`CaParams`、`fill_caprams`、`run_cacorrect`、`run_rawprepare_cacorrect`、`cacorrect_roi_out/in`。
- 新桩面（README 已列）：`dt_image_is_bayerRGB`（本批新片段，cacorrect TU 定义）与 `dt_image_is_monochrome`（既有片段，demosaic TU 定义）在 `dt_shim.h` 加声明——皆逐字逻辑，非行为桩。

### 1.3 许可证与文档

- `docs/LICENSE-AUDIT.md` §27、`NOTICE` B7-2 段：纯追加（0 deletions）。`Cargo.lock` +6/-0（`lightamer-iop-geom` +5 内部边、`lightamer-testkit` +1 内部边；外部包集合与版本零变化，`git diff` 逐行核实）。
- `crates/lightamer-iop-geom/README.md`（20 桩 + 1 实现）、`crates/README.md`（geom 行）、`crates/lightamer-oracle/README.md` + `upstream/MANIFEST.md`（B7-2 节）、`docs/PIPELINE.md`（整幅门段一句）。

## 2. 对照门数值表（全逐位零差）

门配置：`cacorrect_oracle`（10 test，常跑非 ignore）+ `cacorrect_chain_oracle` + `cacorrect_stream`；`compare_planes` 计 `max_abs`，另逐值 `to_bits` 断言。

| 门 | 组数 | 逐位 | worst `max_abs` |
|---|---|---|---|
| 小网格 256²（9 内部块：恒跳过，断言 == 缩放往返） | 640（4 相位×2 场景×5 迭代×2 avoid×4 管种×2 最大值） | 是 | 0.0 |
| 中网格 448²（25 块：`polyord = 2`） | 640（同上） | 是 | 0.0 |
| 大网格 1200×900（99 块：`polyord = 4`，简参） | 96（2 相位×2 场景×3 迭代×2 avoid×{Full,Preview}×2 最大值） | 是 | 0.0 |
| 真瓦片链 rawprepare→cacorrect（512²×4 区×{twice,five}×avoid 两档） | 16 | 是 | 0.0 |
| 线程数 1/2/8/默认（1024×768，70 块跨 64 块 chunk，barrier 纪律在活） | 4 路 | 彼此逐位 | — |
| roi 对（out 4 + in 3）/ 快管线往返恒等式 / 步幅面 | 9 断言组 | 是 | 0.0 |
| 拒绝腿（块调用 3 + <17 边 2 + 非拜耳透传 5 + 流式拒绝 1） | 11 断言 | 类型化零 panic | — |
| **合计像素门** | **1392** | 全逐位 | **0.0** |

- 分支落点（块数公式 + 实测 `numblox` 分布，临时插桩已删）：256² 内部 3×3 = 9 → `numblox ≤ 9 < 10` 恒跳过（全 640 格输出 == 往返已断言）；448² 内部 5×5 = 25 → `numblox ∈ {15,17,19,21}` 全 `polyord = 2`；1200×900 内部 9×11 = 99 → `numblox = 99` 全 `polyord = 4`。三档分支全覆盖。
- engage 率：中网格非 Preview 480/480 校正；大网格非 Preview 48/48 校正；真瓦片链 12/16 engage（4 格跳过——平滑暗区）。17px 边渲染逐位（最小合法尺寸）。
- 合成场景：梯度 + 锐环/网格/对角阶跃 + 通道内确定性纹理 + 过曝斑；R/B 径向亚像素反向位移（0 / 1.5px 两档）后按相位马赛克采样；值域覆 0..~1 与 >1。
- 全帧实测据（61 MP 真 ARW，我方输出 vs 上游单线程同帧）：抽样校验和同值 `1.191992e7`（见 §4）。

## 3. 61 MP 计时探针（计划门：单模块 ≤ 300 ms —— 未达）

探针：`crates/lightamer-iop-geom/tests/cacorrect_mem.rs`（`#[ignore]`，照 `demosaic_mem.rs`；`7RM5-LosslessCompressedLarge.ARW` 整帧 9504×6420 = 61.01 MP；1 次预热后取 5 次）。

| 配置 | 最小墙钟 | 中位墙钟 | 峰值常驻 | 线程 |
|---|---|---|---|---|
| 默认（twice，avoid 关） | 487.5 ms | 498.0 ms | 1389 MB | 10（默认） |
| avoidshift 开 | 552.9 ms | 566.5 ms | 1755 MB | 10 |
| iterations = 5 | 1184.5 ms | 1216.5 ms | 1569 MB | 10 |
| 默认，单线程 | 1989.8 ms | 1998.0 ms | 1411 MB | 1 |

- 机器状态（每次探针前实测）：`machine-guard.sh` 全 `GUARD PASS (heavy=0 …)`；但 `vm.swapusage` 已用 9.8G→9.7G（> 2G 线）且 1 分钟负载 2.4~2.6（> 2 线）→ **本轮计时标 `UNRELIABLE`**（数字照报，塔台安静时复量）。他重活：无（guard heavy=0 全程）。
- 上游天花板（同帧同参，上游单线程 oracle 实测）：1549.9 ms。我方单线程 1998 ms（+29% 结构开销）；10 线程 498 ms（加速比 4.0×）。
- 优化动作（§6.3(b)，皆数值无关、每步重跑逐位门全绿）：①校正补丁拍平（`Vec<Vec>` → 单 flat + spans，消 27.6 万次/遍小分配）；②线程 scratch 复用（TLS `DiagScratch`/`CorrScratch`，块缓冲每线程分配一次、每块清零——与上游 per-thread `data` 同形）；③补丁 `with_capacity` 精确预分配。合计 550.5 → 487.5 ms（−11%）。
- 停手判定（§6.3(c)）：剩余差距为算法固有量（两遍诊断/校正数学 + 补丁合并搬运 + 安全下标检查，无 unsafe），再压需改算法（提前退出/降迭代/降采样）——禁止。**如实报数停在此处，计划门是否放宽由用户裁决。**

## 4. 全套校验（真实命令与结果）

- `Scripts/machine-guard.sh`：全程 `GUARD PASS (heavy=0 …)`（开工/探针前/收尾）。
- `cargo build --workspace --all-targets`：通过（3m14s）。
- `cargo test --workspace --locked --no-fail-fast -j6`：**1120 过 / 0 败 / 17 忽略**（基线 1108/0/13；+12 = 本批 10 门 + 链 1 + 流 1，+4 = 本批探针；exit=0）。
- `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets -- -D warnings -D clippy::perf`：通过（中途修本批 40 余条：求解器 swap/assign-op、冗余 cast、测试文件头 allow、match 穷举等；`half_sum` 一处 `expect(manual_midpoint)` 留痕）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：通过。
- `cargo fmt --all --check`：通过（中途本批 2 处自动换行，已合入）。
- `cargo xtask layers`：`OK: 30 crates, no layering violations`。
- `cargo xtask check-order-sync --upstream $REF`：`OK (97 modules, fixture …)`。
- `cargo xtask check-no-iop-names`：`OK (97 names, 4 roots clean)`。
- `cargo deny check`：`advisories ok, bans ok, licenses ok, sources ok`。
- `Scripts/rust-test.sh`：PASS（fmt + 严格 clippy + 全套；`tests total passed=1120`；中途抓本批链测一处 `panic!` 已改 `expect` 写法，见本行）。
- `Scripts/check-licenses.sh`：不存在（沿用 B7-1 口径；LICENSE-AUDIT/NOTICE 已同步）。
- `Scripts/rust-budget.sh`：PASS（ui rebuild 157s ≤ 180s；iop-color check 26s ≤ 40s；swap 高但门过，无需标 UNRELIABLE）。

## 5. 偏差（任务书预判 vs 实读源码）

1. **Thumbnail 的 `dt_pipe_is_preview` 为假（任务书 §3.9 预判错）**：`dt_pipe_is_preview` 只测 `PREVIEW` 位（`pixelpipe_hb.h:389-392`），缩略图管 `type = THUMBNAIL` 纯位（`pixelpipe_hb.c:238/248`）→ 上游缩略图管 `avoidshift` 照开。我方：仅 `Preview` 关 `avoidshift`（对照架直达入口 `pipe_type` 按位直通，Thumbnail 格逐位证实）。
2. **`mixf` 是显式 `fmaf`**（`math.h:143-150`）：Rust 用 `mul_add`（rcd 先例），不是"不收缩"——任务书"Rust 不收缩"指不引入 C 没有的收缩，显式 FMA 必须逐位跟。
3. **最小安全尺寸是 17 不是"块数或边长小于边界宽"**：四角填充读行列 `9..=16`（`:500-545` 与校正遍同构段）→ `w,h ≥ 17` 为充要整幅门；`vert/horiz_tiles ≥ 3` 同门自动满足（17px → 3×3 网格，块移位边界回填下标恰好合法）。上游 17 以下堆越界读（allocation padding 偶然兜住部分尺寸，语义已错）。
4. **`_LinEqSolve` 主元跟踪赋值的是有符号原值**（`:193-200` 初值 `fabs`、更新 `fMaxElem = pfMatr[…]` 未取 abs）：bug-compatible 转写（门逐位证实）。
5. **归约跨迭代累积**：`blockave/sqave/denom` 在迭代循环外不清零（`:370-380`），`polyord/numpar` 降低后不恢复（OpenCL 注释亦注记）——逐字跟随。
6. **`blockwt` 每块写四次、末写胜**（c×dir 循环内赋值，`:649-677`）——转写保留四赋值顺序。
7. **`dt_image_is_bayerRGB` 不在既有清单**：`image_predicates.inc` 只含 raw/mono_sraw/rawprepare_supported 三段；本批新抽 `image.c:194-200`。`dt_image_is_monochrome` 在 `demosaic_monopred.inc` 已有，TU 链接 + shim 加声明。
8. **`dt_iop_image_scaled_copy` 不在既有清单**：`highlights_copy.inc` 止于 242 行（`scaled_copy` 起于 244 行）；本批新抽 `imagebuf.c:244-271`。`dt_iop_copy_image_roi` 复用 highlights TU 链接。
9. **行号**：`process` 实为 `:257-1222`（任务书"`:257-1225`"差三行，1224 起为 `#ifdef HAVE_OPENCL`）；`_LinEqSolve :170-253`、`median9f 349-382`、`modify_roi_in 1701-1712`、`commit 1735-1745` 与任务书一致。
10. **无 CFA 的 RAW 透传（自审 M1 追记）**：上游 `dt_image_is_bayerRGB` 不查 `filters == 0`，无图案 RAW 会以全 R 退化字跑完全算法；我方 `CfaPattern::None → applies = false` 直接透传（任务书 §3.3 明示；代码 `resolve_commit` 注释已载明，报告原 §5 漏列）。

## 6. 挂账

- B7-3 `cacorrectrgb`（桩未动；本批 API/对照架形态照搬：`blur_4c` + manifold/artifact 钳位对已在 B7-1 门覆盖）。
- `legacy_params` v1 迁移（归 B12；注释与本报告双记）。
- 计划门 300 ms 未达：是否放宽/改测由用户裁决（§3 数据齐）。
- 自审若有 error/minor：见 §8（复审日志原文不改，处置记此）。

## 7. 风险

- TLS scratch（`RefCell` per 线程）：借用零重入（诊断/校正内层永不触 TLS），清零每块必做——线程数无关性由 1/2/8/默认四路逐位门钉死；若未来嵌套调用诊断函数，`borrow_mut` 会 panic（fail-loud，非静默错）。
- 61 MP 峰值常驻 1.4~1.8G（out + Gtmp + oldraw/因子 + 全量校正补丁 ~123MB 瞬态）：16G 机安全；补丁全收齐再合是 barrier 语义所必需（§8），内存换正确。
- `f32::midpoint` 禁用点已用 `half_sum` 隔离（`expect` 自维护：上游改式才需动）。
- 大尺寸数值放大：16×16 拟合对末位敏感——门以逐位相等覆盖 99 块/5 迭代/双场景，回归即红。

## 8. 自审处置

自审结论头：`PASS / 0 error + 4 minor`（`.work/gsd/phases/rust-core/waves/B72-review.log`，原文未改）。0 error，无必修项；4 minor 全采纳处置（皆廉价，直接修不挂账）：

- **M1（报告漏报，已修）**：§5 追记第 10 条（无 CFA 的 RAW 透传 vs 上游放行；代码注释原已载明）。
- **M2（测试注释夸大，已修）**：`small_grid` 文档改述为"逐格 oracle 交叉 + 一格往返抽查"（原"全断言"措辞；注释-only）。
- **M3（MANIFEST 笔误，已修）**：`cacorrect_roi.inc` 改记 `1692-1722`（连续抽取含空白行 1713；`extract.sh` 为准，`--check` 本就绿）。
- **M4（门硬化，已修）**：engage 计数钉死——medium `corrected == 480`、large `corrected == 48`、chain `engaged == 12`，附漂移政策注释（数变先查因，不直改数）。
- 重跑：medium + large + chain 三门在 pin 落位后重跑全绿（计数与钉死值一致）；M1-M3 为文档/注释-only，无需重跑门（fmt 已过）。
- 采信：评审"已核实为真"段 8 热段逐行结论 + 管种位/blob/红线复核结论，本 lane 不重复验证。评审未复跑项（大网格 96 组、全套 workspace、61 MP 计时数字）由本 lane 自有实跑覆盖（§2/§3/§4），计时 UNRELIABLE 标注评审认可。

## 9. 验收清单

- [x] `cacorrect` 描述符/commit/roi/tiling/整幅门/快管线口径全落
- [x] oracle `cacorrect --check` 10/10 + 全模块 `--check` + `--pincheck`
- [x] 合成门 1376 组逐位 + 真瓦片链 16 组逐位 + 线程四路逐位 + 拒绝腿类型化
- [x] 流式 GeometryChange 拒绝（零分配零 trace）
- [x] 61 MP 探针四配置实测报数（超门如实停手）
- [x] clippy/doc/fmt/layers/order-sync/no-iop-names/deny 全绿
- [x] 演示 7/7 + budget PASS
- [x] `Scripts/rust-test.sh` 全绿（fmt + 严格 clippy + 1120 过，exit=0）
- [x] 自审 PASS（0 error + 4 minor 全处置）+ 报告/日志双提交（无 push）
