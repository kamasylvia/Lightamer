# RV-2 报告：差分覆盖缺口 + 惯用法与分配审阅（只读 lane）

派发 2026-12-10 07:24 CST，HEAD `0784cd91`（干净，已核）。三技能已读（ohmyrust + agent-pitfalls + idiomatic-and-lints，rust-best-practices SKILL + ch1/3/4/6，ponytail）；本仓口径优先，不一致记 §7。未跑 cargo，未运行 rust-anything，未改产品代码，未读禁区（ltopgo 两目录 / 照片库 / darktamer / darktable 工作区；上游只读 `git show 0217b5f1d5` 未动）。

## 0. 结论头

- 23 个探针族：`protected` 19（曲线 9 全数 + blend 2 + mask 3 中 circle/gradient + tonecurve/rgblevels 全数含模块直门），`gap` 4，`vacuous` 0。
- 4 个 gap：path_roi 8 处已知（′-3g 已排） / path_pts 7 处已知（′-3g 已排） / ellipse 单轴极小 total 无门（挂账） / probe_colorin 零调用 + XTrans 无 colorin 用例。
- 补门优先级前五：path_roi 私有三函数直门 / path_pts 自交七臂 / colorin-XTrans / gradient 参数极值扫 / rgb_norm 全码向量扫。
- B1 候选 14 条（全 N0）：前三 = C01 LCMS 行拷贝 + 跨 par 持锁 / C02 colorin 行缓冲 / C03 interpolation 行内 vec。
- B2 11 条（含 compare_planes 空对 vacuous 真值、测试 LCG 四重复、ASH61 已知重复段）。

## 1. A1 缺口分类汇总（逐族行见 RV2-coverage.tsv，列名 §8）

### 1.1 分类计数

| 类 | 例数 | 族 |
|---|---|---|
| 退化夹具（恒等/单点/零面积/照抄缺省/宽容带吞1LSB/门比公式） | 8 处分布在 6 族 | colorin（probe 零调用）/rgb_norm（4像素）/blend（非有限mask）/gradient（极值未扫）/rgblevels+tonecurve（NaN容忍，文档化偏离）/ellipse（单轴退化） |
| 分支无夹具走到 | 15 处分布在 2 族 | path_pts 7 + path_roi 8（全部已知，′-3g 任务书已排，见 VERIFY `:2292`） |
| 前提没证 | 1 | colorin-XTrans（facts 可构造，样张未喂） |
| 结构不可达（不需钉） | 4 | FLT_MIN 种子 / `\|\|!crop_success` / 包围盒 -1/+2（构造全零） / tonecurve 空节点 map_or |
| vacuous 整族空断言 | 0 | probe_colorin 定义零调用，但家族经 run_colorin 全覆盖（max_abs==0.0），不算整族空 |

### 1.2 种子实例的 закрытия 状态（VERIFY 对照）

B14-0b（blend_cst=0 空过）已修（b140bF2 + 强断言）；B14-1a（恒等前提）已修（CropSpace）；B14-1b（轮廓/标签三处）已修（edge_bands + hash）；B11-5（rgbcurve 公式门）已修且推广到 rgblevels（`:413`）与 tonecurve（`:304`，本 lane 亲核：`build_commit_tables` 直接对 probe 逐位）；B14-1b′-2 附带（sincos 融合）已修（path.rs:494-520）；B14-1b′-3 八处 + lane 七处 → ′-3g 待派（含 Cargo.lock 加边需用户放行）。

### 1.3 补门优先级表（前 15）

| # | 补什么夹具 | 预期红在哪条断言 |
|---|---|---|
| 1 | path_crop_to_roi / bounding_box / falloff 三私有直门（crate 内单测 + oracle 开发依赖） | l/r 改回每遍重置 → 新单测红；`<=xxmax` 改 `<` → falloff 单测红 |
| 2 | path 自交七臂触发样张（跨 wrap 回退 / cutable 比例 / 竖向补点 / MAX 第二臂 / (a) 回填） | 对应分支翻转 → path_oracle 新增用例红 |
| 3 | colorin XTrans 样张（facts_for_oracle 换 XTrans 36 字节表 + 样张） | 码表错位变异 → camera_matrix_path 红 |
| 4 | gradient 参数极值扫（rotation/curvature/compression 两端 + floor 档；对称单 falloff，无 start/end 两端参数——自审 M-8 纠正） | compression 地板错配 → 地板断言红；极值翻转 → 新增用例红 |
| 5 | rgb_norm 全码 × PRNG 像素向量 | 某 norm 臂常数错配 → curves_oracle 新增红 |
| 6 | blend 非有限 mask（NaN/Inf 面） | m 传播改写 → blend_oracle 新增红（需先对齐 settings 拒绝语义） |
| 7 | ellipse 单轴极小 total（先裁期望行为） | validate 放行/拒绝 → 新用例红 |
| 8 | estimate_exp 全零 y 已在册，无需补 | —（protected 确认） |
| 9 | lens 未走 flag 组合（TCA/inverse/scale 等；已走臂 protected 在册） | flag 错配 → lens_oracle 新增用例红（需先扫 commit_lf :464-560 旗标维度） |
| 10 | demosaic 显式选 Markesteijn 拒绝腿（RCD/passthrough 在册 :410-785） | 方法错配 → demosaic_oracle 新增红（先确认无此用例，见 A3） |
| 11 | colorout HDR None/未构建 profile 回退腿 + mono 矩阵腿（exposure/temperature 自查后 protected，替补） | 回退错配 → colorout 新增红（先确认臂覆盖） |
| 12 | interpolation upscale/downscale 双核 | 核错配 → interpolation 新增红（该文件零 to_bits，见 §6） |
| 13 | tonecurve Lab 臂表直门（现由 process 间接覆） | mode1 表改写 → 现在不红（process 才红）；补直门 |
| 14 | tiling overlap 主导腿（巨大 overlap） | settle_tile_size 平方腿 → 现有几何喂不到，PRNG 几何对 |
| 15 | hotpixels pure-mono 臂 mono 样张 | applies 判据翻转 → 现有 Bayer 门不红 |

### 1.4 probe_* 覆盖不到的模块（run_* 面，范围注记）

23 probe 只覆曲线/blend/蒙版三大家族；其余模块经 `run_*` 整段面对门（exposure/temperature/highlights/demosaic/rawprepare/hotpixels/colorin/colorout/gamma/dither/finalscale/overexposed/lens/ashift/crop/flip/gaussian/interpolation/cacorrect/cacorrectrgb/tiling）。本 lane 只抽查门严格度：`max_abs==0.0`（≈逐位：colorin `:167`、cacorrect 系、lens、ashift、crop、flip、gaussian 部分）vs `compare_planes` 容差门（TOLERANCE=1/65535：hotpixels `:338`、temperature、gamma、dither、interpolation 全文件、demosaic/rawprepare/colorout 部分）。容差门是否"宽容带吞 1 LSB"：TOLERANCE 恰为 16 位 1 LSB，同 22/61 MP 整链门口径（p99=0/2），是项目立过的文件口径（testkit compare.rs），不算退化；但 interpolation（0 to_bits 全文件）与 demosaic/hotpixels 的 tolerance-only 腿值得 A2 生成器优先覆盖——翻转类变异在容差下最易存活。

## 2. A2 确定性 PRNG 差分 harness 落地设计（接 RV-1 §5.5）

### 2.1 PRNG 放哪、长什么样

- 位置：`lightamer-testkit/src/rng.rs` 新模块，`lib.rs:pub use rng::{TestRng, ...}`。生产路径零改（testkit 只被 tests 依赖）。
- 形态（抄近端先例，不发明）：种子 `u64` 的 splitmix64 步进 + xoshiro128+ 输出（与产品内两私有对同族但**独立实现、测试专用**，避免"测产品的 PRNG 用产品 PRNG"的同源偏差；blend_oracle 内的 XorShift32 与三 curve 文件的 LCG 是四个重复先例，落地后由各文件改用 testkit 统一（ponytail：复用既有）。
- 输出 API：`next_u32()` / `next_f32_bands()`（值域带：0、1、次正规（`from_bits(1)`/`0x7FFFFF`）、负数、>1、±Inf、quiet-NaN 按 RV-1 §5.4 精神**只喂允许 NaN 的入口**，RA1 实测 mask 路 NaN 属"入口已拒"——生成器默认关 NaN，显式 `next_nonfinite()` 开）；`next_range(lo,hi)`；`shuffle()`。
- 种子进测试名：`fn <族>_prng_seed_{NN}(...)`，NN=种子字面量；失败断言首行打 `seed + case index + 输入摘要（前 8 个 u32 的 hex）`，重跑 = 单测名直跑（`--exact`），可复现无需落盘。
- 行数：rng.rs 约 70 行（含 bands 注释）。

### 2.2 逐族生成器（各约 30–50 行，输入域裁剪）

- mask 系（circle/gradient/ellipse）：ROI 尺寸 {16×12 … 200×200} / scale {1,0.7,0.5,0.25} / grid 步长 {1..4} / 形状（中心含框外 [-0.2,1.2]、半径 (0,0.5]、border [0,0.2] 含 0、旋转 ±180、compression (0,1]、proportional 开关；gradient 对称单 falloff 无两端参数，极值扫代替——自审 M-8）/ path 系逐节点 feather 取值互不相等（varying_feather 的 PRNG 版）。
- 平面系（blend/曲线表/levels）：值域 bands（上）；blend mask 另 fed 有限/非有限两档（非有限档只进允许档）。
- CFA 系（colorin/hotpixels/rawprepare/demosaic 走 run_* 的生成器，探针族外但同 harness）：Bayer 四相位 + X-Trans 六相位（hotpixels 已有 `xtrans_cells` 可复用），black/white 含 white<=max_black 退化。
- 裁剪/翻转：非零偏移 + 非零方向位同时取（`path_in_roi` 恒等前提教训：IdentitySpace 下轮廓变换是空操作——生成器强制 CropSpace 非零裁剪档）。
- 形状系（path_pts）：节点数 {2,3,7,40,80}（F9 最小/F8b spike 上限）/ 塌缩全同点 / 反序 / with_border 开关 / 逐节点羽化。

### 2.3 前五族的 C 签名与 Rust 调法

所有 probe_* 均取 `&[f32]/&mut [f32]` + 长度/标量——**C 侧无需改签名**（本 lane 亲核 §5.5 前提成立）。Rust 侧：

1. path_roi 私有三函数（crop/bbox/falloff，path.rs:1890/1830/2020）：crate 私有 → crate 内 `#[cfg(test)]` 单测 + lightamer-blend 挂 oracle 开发依赖（Cargo.lock +1 边，**用户裁决事项**，与 ′-3g 同一边，可合并）。
2. path_pts 自交臂（path.rs:784 等私有）：同上，同依赖边。
3. blend masked 非有限 m（lib.rs:182/260，pub）：pipeline 集成测试直调，无新边。
4. colorin XTrans（run_colorin，pub）：iop-color 集成测试直调，无新边。
5. rgb_norm 向量扫（profile.rs:751，pub）：color  crate 单测直调，无新边。

### 2.4 代价

- 帧尺寸：小帧（≤128×96，ROI ≤1200×800 仅 gradient 一档）；凡渲染两遍以上的 22 MP 用例一律 `#[ignore]`（内存线 50%，VERIFY 已定）。
- 新增测试：约 25 个（含 5 族 × 种子 3–5）；单族用例 30–60 按 `seed × 形状档` 笛卡尔。
- 耗时上限：小帧逐位比毫秒级；整套增量 <60 秒（debug）；`#[ignore]` 档不进默认套件。

### 2.5 同进程计时挂法（抄现有三文件惯例）

exposure_perf / lens_perf / colorin_perf（`#[ignore]` + `LIGHTAMER_PERF_PROBE=1` 门控，未设早退）：同一测试内 `Instant::now()`，C probe vs Rust 函数，同一批输入（预分配双缓冲、不计分配），各跑 K=31 取中位数，读钟前 fence（L014 纪律；GPU 路先 drain）。输出行沿用 `perf: {name} WxH median ms = ms/MP` 格式。release 跑；22 MP 以上计时一律 `#[ignore]`。

## 3. A3 分支级"改坏会不会红"表（20 函数，只读；判不准的标 要实跑）

| 函数（文件:行） | 分支（文件:行） | 走到它的测试 | 翻掉后哪条断言红 | 判定 |
|---|---|---|---|---|
| rasterize_circle mask.rs:559 | border=0 零/零路 :~600 | border-zero mask_oracle.rs:194 | rim 断言 `:209` | protected |
| rasterize_ellipse :817 | 单轴 total 极小退化 :~830 | 没有 | — | gap（挂账，行为待裁） |
| rasterize_gradient :703 | compression 地板 :~740 | gradient :217（地板用例 :263） | 地板断言 | protected |
| path_border_get_xy path.rs:200 | dot>1/<-1 clamp :231-236；sin<1e-6 :239；零长 :249-251 | geometry :391（F8b 间接）；collapsed :~479（零长部分） | 切线改写 → F8a 长度变（B14-1b′-1 N4 先例） | gap（近平行切线无直接用例；自审 M-1 行号纠正） |
| path_get_mask_roi path.rs:1532 | 遍内 `for xx in xxmin..=xxmax :1749` 含末列；`v>0.5 :1752` 边缘判据 | roi_feather_only / roi_skip_zones（公有入口） | 翻掉后现有门全绿（塔台实测） | gap（′-3g） |
| blend_uniform_rgb lib.rs:158 | opacity 非有限/越界 :119；长度 :126 | checked_* :287 + oracle :77 | 对应拒绝/逐位 | protected |
| blend_masked_rgb lib.rs:182 | mask 长度 :~193；非有限 m 传播（无 clamp，verbatim） | 短 mask 拒绝 :365；非有限=没有 | 非有限 m 改写 → 现有门全绿 | gap（mask_oracle 只喂有限值；settings 拒绝语义对齐后补） |
| rgbcurve sample_channel :224 | 补偿 4 腿 :230-244；Curve::new Err :248；sample Err 回退 :250-260 | tables :292 + 模块直门 :576 | 逐位 | protected（BranchRisk NONE 误报，见 §7） |
| path_falloff_roi path.rs:2020 | 羽化斜坡 helper（p0/p1/bw/bh 几何） | roi_feather_only（公有 path_get_mask_roi :1532 间接） | 私有函数无直门；斜坡改写只经公有入口间接红 | gap（′-3g 私有三函数直门覆盖；自审 E-2 归属纠正：xx 循环与 v 判据在 :1532 的 :1749/:1752） |
| rgblevels commit :220 | linked 折叠 :252（三通道读 channel 0） | process :248（autoscale=0 全 norm 扫 preserve 0..6+99）+ commit 直门 :413 | 翻折叠 → process/autoscale0 臂红 | protected（自审 M-6 纠正：直钉在册） |
| exposure commit :301 | manual/deflicker 双模式；compensation :192；deflicker :217 | exposure_oracle（文件头 :2-6：manual 逐位 + deflicker 合成/DNG/61MP）+ unit compensation :~510/deflicker :~532 | 翻 deflicker → 合成/DNG 门红 | protected（自查升级） |
| hotpixels resolve_commit :146 | markfixed 门 :164；mono :170 | markfixed_preview_and_export :756；mono :685/:706；Bayer 四相位 :577 | 翻 markfixed/applies → 对应门红 | protected（自审 M-4 行号纠正） |
| rgblevels compute_lut :193 | 零宽 inf/NaN（设计偏离） | tables :217 + 直门 :413 | NaN 容忍比对 | protected（偏离立档） |
| tonecurve build_commit_tables :325 | mode Xyz/Rgb 改写 :340/350 | tables_and_fits :304（模块直调） | 逐位 | protected（同上误报纠正） |
| demosaic resolve_commit :247 | 方法臂映射 :381-401（RCD :382；Mono 拒绝 :387-392；Markesteijn 回退 PassMono :394-396；其余拒绝 :397-401）+ capture-sharpen 拒绝 | rcd :410,481,521,599；passthrough mono/color :690-694；PASSTHR_MONOX :785 | 显式选 Markesteijn → 拒绝腿，现有门疑似无此用例 | 要实跑（自审 E-3 行号纠正：原 :306/312 是 cs_iter/cs_center 参数解析） |
| rawprepare resolve_commit :213 | flat_field 拒绝 :264-266；mosaic 判别 :271；shift_xtrans :393 | XTrans 图案 :536；Bayer 各腿 | flat_field=true 无正向用例（恒 Err，by design） | gap（可补纯拒绝断言，无需 oracle；XTrans 判别已覆） |
| lens commit_lf :464 | 无库旁路 :483；空相机 :487-488；flag 组合 | no_database_bypass :1049；distort :1231 | 未走 flag 组合翻转 | protected（已走臂）；未走组合要实跑（自审 M-3 行号/凭据纠正） |
| temperature prepare_matrices | as-shot/矩阵/回退/四 Bayer/跌落/bogus | temperature_oracle 全腿逐位（as-shot/矩阵/回退/四 Bayer :~805-836/bogus） | 翻任一腿 → 对应逐位红 | protected（自查升级：零矩阵腿在册 :819） |
| tiling decide :116 | MAX_TILES 检查 :196（常量 :40 =10000）；overlap 平方腿 :252-256（settle :226） | :335,359,467；MAX_TILES 单元 :1204-1205/:1361 | MAX_TILES unreachable（非常规可达）；overlap 翻转 → 现有几何喂不到 | 分开记（自审 M-2 行号纠正） |
| gauss_coeffs gaussian.rs:172 | Zero/One/Two 三阶 match :182-205 | gaussian_oracle（9 to_bits；One/Two 阶覆盖未确认） | 非零阶系数错配 → 若无用例则全绿 | 要实跑：确认 One/Two 阶有无用例 |

## 4. B1 排序候选与前 10 条展开（全表 RV2-candidates.tsv，列名 §8）

排序按 热度 × 单次量级。C01–C10 展开：

- **C01 transform.rs:210,255,473**：`par_chunks_mut.for_each` 行闭包内 `split.to_vec()`（[f32;4] 行拷贝）+ `MutexGuard`（`:200-202`）跨整个 par 持有。调用链：管线 converted-copy（render.rs:1249）与 RgbConverter 经 `convert_rows_in_place :168` / `convert` / `RgbConverter::convert :473`，每 tile 每 render（自审 M-7 纠正：colorin process :730 走自有 RowContext :778-792，从不进 transform :168）。改法：锁收进闭包行级（抄 colorout/mod.rs:310 已有正确形），行缓冲线程局部复用。N0。量法：colorin_perf/lens_perf 现有探针加 LCMS 行用例（PERF 门，release）。
- **C02 colorin/mod.rs:925-935,971-981**：`lcms_row` 内 `vec![[f32;4];width]` + `scratch`，每行两次 kpx 分配。改法：RowContext 持行缓冲复用（全覆写）。N0。量法同 C01。
- **C03 interpolation.rs:476**：par 行闭包 `vec![0.0f32; vtaps*4]`。vtaps 小（2×taps，多为 ≤32），改栈定长 `[f32; 64]` + 长度裁（taps 上限断言先行）或线程局部。N0。量法：lens_perf 缩放用例。
- **C04 lens/mod.rs:776,673,699**：`src.to_vec()` 整帧（有 vig 正向臂）+ 两行内 `AlignedF32::new`。改法：tmp 复用缓冲；行缓冲线程局部。整帧拷消除之外的"vig 融进 resample"是 N1（乘法与采样重排，同数学异 codegen——过逐位门才留）。量法：lens_perf。
- **C05 render.rs:1181 + C06 mask.rs:504**：mask 平面 + 第二成员 scratch 双分配并一池。改法：管线级 scratch 池（render 侧持，rasterize 借）。N0（rasterize 全覆写；零化省掉需 `fill` 断言钉）。封存面注记：只动局部变量，不碰 PixelPipe 面。量法：mask 小帧计时（mask_oracle 既有帧复用 + Instant，不入仓门，只报数）。
- **C07 dither :744,753 / finalscale :254 / overexposed :349**：stride 相等仍 `to_vec`（dither/finalscale 可借），out 恒零化。改法：相等走借用分支；out 复用。N0。量法：各模块既有 oracle 帧加计时。
- **C08 interpolation :360-365**：prepare_plan 每 tile 4 vec。改法：调用内复用；跨 tile 缓存是 N1（先不做）。N0。低。
- **C09 segments.rs:581,638**：列 scratch（mask+1 ≤33）+ 行 vec。改法：外提复用。N0。中。
- **C10 laplacian.rs:1394-1401**：8 plane 池化（零化保留）。N0。中。

C11–C14（opposed/segmentation、cacorrect 帧 buf、decode pipe_input、engine 交付拷）见 TSV；皆 N0，低档或语义勿动（C14 #39 走方案 A，见 VERIFY）。

**不要做（N2，禁）**：并行归约替代串行 PRNG 链（segments :743、laplacian poisson：draw 序即 oracle 位）；SIMD 水平加/合并累加/`mul_add` 增删/fma 合并（逐位门下数学恒等不保）；`f32::min` ↔ `fminf` 互换（NaN 语义不同）；像素循环 `as` 转受检整形（零成本，改即 N1/N2）；`matrix_supported` 等守卫的"简化"（防线不是累赘）。

## 5. B2 惯用法偏差（11 条，上限 30 内）

1. `testkit/compare.rs:36-44` 空对 vacuous 真值：空==空得 `in_tolerance 1.0` 全过。掉缓冲的门会静默绿。改法：空对返回 `None`/专用 `Empty` 判据，调用点显式处理（查现有门有无空比对先行——要实跑 `grep` 空面）。
2. 测试 PRNG 四重复：blend XorShift32（blend_oracle.rs:25）+ 三 curve 文件 LCG（rgbcurve :237 / rgblevels :159 / tonecurve :224）。改法：A2 testkit rng 落地后四处改用（ponytail 复用既有）。
3. `render.rs` 内 `run_engine_export` vs `run_engine_export_retained` 重复（ASH61 勘误在案）：下次触达合并。
4. transform.rs:201 锁跨 par（同 C01）：正确性上 LCMS `!Sync` 被迫串行无错，但粒度误导（读似并行实串行）。改法同 C01（注释先行也可）。
5. jobs.rs:115,129,217,228,253,265 六处 `let _ = *.send`：关机竞态下丢弃是常规，但无注释。改法：一行注释"receiver 先走即关机，结果丢弃"（惯例要求，不是行为改）。
6. NaN 容忍比对（rgblevels :238 / tonecurve :320）：payload 差异不可见（RA1 实测 diff 亦盲 NaN）。已立档，改法：注释记"NaN 只判存在"，不收紧（收紧会把上游 UB 腿钉成我方语义）。
7. `MaskSpec::validate` 拒绝腿零单测（mask.rs:195,199,202,213,220）：改法：A3 门补时顺手加（纯拒绝断言，无 oracle 依赖）。
8. `unbounded_coeffs`（profile.rs:484）`&[Option<Vec<f32>>; 3]`：借用形已对，无需改（查过，是好的）。
9. 手写错误枚举全仓 12+（frame/Gaussian/Interpolation/Bilinear/Curve/MatrixProfile/LabConvert/RgbConvert/Roi/Blend/Budgeted/Chain/Render）：字段携带上下文，无 thiserror/anyhow——与本仓"手写错误类型"一致，无需改（记一笔）。
10. `rendered_image` 克隆 + `to_vec`（engine.rs:689）：公开 API 形状已是最简（借用会活过锁）；省拷=语义改（N1），不做（同 C14）。
11. ohmyrust 建议的 `RUSTC_WRAPPER`/nextest/mold 等一概不装（本仓 TGC-1/CI 口径已定，见 §7）。

## 6. 没做的与风险

- run_* 整段面：exposure（manual+deflicker 全模式）/temperature（全腿）/hotpixels（markfixed/mono/四相位）/rawprepare（XTrans :536 在册）/rgblevels 折叠自查后升级为 protected；剩余未闭：demosaic 显式 Markesteijn 拒绝腿、lens 未走 flag 组合、gauss One/Two 阶、interpolation 双核、colorout 回退腿——A3 共 4 个 要实跑需 lane 实跑变异确认。
- 没量任何毫秒数（任务禁令）；热度全是调用链静态证据。
- XTrans 样张是否存在仓内未查（只确认 facts 可构造；hotpixels/rawprepare 有 XTrans 单元构造，colorin 无样张用例）；colorin-XTrans 门需先查样张清单。
- 自审：`FAIL / 3 error + 8 minor`，本轮全部回修（E1 补 colorin 行；E2/E3 归属纠正；M1-M8 行号/凭据/措辞纠正；另自查升级 exposure/temperature/rawprepare-XTrans/rgblevels-折叠四处判定）。日志 RV2-review.log。

## 7. 偏差（技能建议 vs 本仓口径 + 侦察纠错）

- `thiserror`/`anyhow`（rust-best-practices ch4）：本仓手写错误类型，不引。B2-9 记现状合规。
- 一测一断言（ch5）：本仓不跟（逐位门天然多断言一测）。不列。
- 类型状态（ch7）：本仓不跟。`MaskSpace` trait（Identity/Crop）已是够用的静态分发，不升类型状态。
- `await_holding_lock`/`tokio`（agent-pitfalls §2）：本仓无 async 运行时（`std::sync::Mutex` + 显式 poison 处理），不适用。
- ohmyrust audit 五类读数（塔台已跑）：ALLOW_WITHOUT_REASON 等是约定不合（多行 SAFETY、expect+理由），非本 lane 复报范围。
- rust-anything：RA1 已证伪主通道，本报告 A2 走自家 harness（RV-1 §5.5）。
- 自审复核纠错：除行号/归属 11 处外，自审另确认 BranchRisk"linked 折叠未钉"为臆测（process autoscale=0 臂全 norm 扫 preserve，commit 直门在册）与 C01 调用链归属（colorin 不进 transform :168）——均已回修。
- 侦察纠错：BranchRisk 称 rgbcurve/rgblevels/tonecurve commit+process"无 oracle 门"——误报，三族皆有公式门 + 模块直门（本报告 §1.2 引文件行）；塔台 39 文件/277 测/1 ignore/422 inc/各 crate 行数本 lane 重数逐位一致，无偏差。

## 8. 验收清单

- [x] RV2-coverage.tsv：23 行，列=probe/位置/产品函数/测试文件/夹具/退化/结论
- [x] RV2-candidates.tsv：14 行，列=id/位置/行为/热证据/类型/数值风险/预期档/改法/封存面
- [x] 本报告 §0–§7；无"待填"
- [x] 自审 RV2-review.log（三核，见 §9）
- [x] `git status --porcelain --untracked-files=no` 为空；/tmp rv2- 残留清掉

## 9. 自审

自审任务书（派给独立只读 omp 实例，日志由它自写 RV2-review.log）：从 A3 表随机抽 8 行、B1 表随机抽 10 条（抽法与种子写进日志正文），对着源码逐条重核"现在的保护"与"热路径证据 / 数值风险类"；核 A1 标 vacuous 的每一族确实空（本报告判 vacuous=0 处，核对 TSV 无 vacuous 行）。只读：不跑 cargo、不运行 rust-anything 的任何子命令、上游只许 `git show 0217b5f1d5:对应路径`、严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable` 与 darktamer、不开图形界面、不启动基线二进制、不读图、不读凭据、不碰用户照片库（路径见任务书，不入库）、不改任何文件。首行只写 `PASS / N error + N minor` 或 `FAIL / N error + N minor`（有 error 即 FAIL）；正文条目带编号，条数与首行一致；合法 UTF-8。收下三核：首行结论头、编号条数==首行数、`perl -MEncode` UTF-8 判。
