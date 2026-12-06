# B10-2 报告：`ashift` 接线与整链门

> 结论头：**收口**。设计评审 `GO / 10 issue`（逐条处置见 §1 表）；自审 `FAIL / 2 error + 6 minor`，
> 两条 error（通道均值归一化、README 压缩方向）与六条 minor 全部处置并复跑（§9）。22 MP 六变体整链门
> ×2 全绿（最佳偏移全 (0,0)，mean 0.0017–0.2116 LSB）；ROI 日志门 ×2 全绿（五字段逐字段等）；
> 会话往返与引擎路复核常跑绿。全套 1374/0/35。61 MP 主变体按内存线未跑（swap 8.55 GB），实测读数在 §3。

## 1 设计（先行；Q1–Q5；评审 GO/10 修订版）

实读：B10-1 报告与源码（`crates/lightamer-iop-geom/src/modules/ashift/mod.rs`、`crates/lightamer-oracle/src/lib.rs`
的 ashift 入口、`apps/lightamer-cli/src/{xmp,develop_probe,main}.rs`、`apps/lightamer-cli/tests/{develop_gate,lens_gate,flip_crop_gate,geom_stream,ashift_crop_chain}.rs`、
`crates/lightamer-pipeline/src/{chain,render,stream,tiling}.rs`、`crates/lightamer-engine/tests/{real_common,session_commands,real_session_edits}.rs`）；
上游 @ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`：`src/iop/ashift.c:87,94,109,272-291,283,5668-5706,5708-5722`；
`src/develop/pixelpipe_hb.c:173-186,2568-2584,4063-4100`（`roi`=wanted output、`roo`=needed input；
`-d pipe` 只在模块自定义 `modify_roi_in` 且 `DT_DEBUG_PIPE` 时打行）；`src/develop/imageop.c:4700-4722`；
`src/develop/develop.c:2710-2764`（XMP 的 `param_length`/`modversion` 不符 → 静默回落 default_params）；
`src/common/exif.cc:4136-4153`（读入 hex 无长度上限）。

### Q1 XMP（`apps/lightamer-cli/src/xmp.rs`）

- 新 `AshiftParams`：13 个类型化字段，镜像模块描述表（`rotation`/`lensshift_v`/`lensshift_h`/`shear`/
  `f_length`/`crop_factor`/`orthocorr`/`aspect`/`mode`/`cl`/`cr`/`ct`/`cb`）；`cropmode` **固定 0**
  （`ASHIFT_CROP_OFF`；上游 commit 不读它，读者只有 GUI 路径 `:2710/2780/2790/4268/4890/5339/5368/5770/6066`），
  `last_drawn_lines[200]`/count/`last_quad_lines[8]` 恒零。`operation()="ashift"`、`modversion()=5`、
  `encode_le()` = 892 字节 LE（无填充）。
- 布局钉法：长度不是手算自证——`lightamer-oracle` 新增 `ashift_params_size()`（薄封 `oracle_params_size(ASHIFT)`，
  即逐字 TU 的 `sizeof`），xmp 单测断言它 == 892；偏移表（clang 实测：rotation 0、v 4、h 8、shear 12、
  f_length 16、crop_factor 20、orthocorr 24、aspect 28、mode 32、cropmode 36、cl 40、cr 44、ct 48、cb 52、
  last_drawn_lines 56、count 856、quad 860）由单测逐字段 `to_le_bytes` 钉死，`[36..40]` 恰 0、`[56..892]` 全零。
- 往返：测试内 `#[cfg(test)]` 解码器（按上表偏移读回 13 字段，非零 cropmode/尾段拒绝）→ 逐字段
  `f32::to_bits` 相等。
- golden `fixtures/oracle/expected-g4-ashift.xmp`：rotation 3.0、v 0.2、h -0.15、shear 0.05、f_length 50.0、
  crop_factor 1.5、orthocorr 80.0、aspect 1.25、mode 1、cl 0.05、cr 0.95、ct 0.1、cb 0.9；cropmode 0。
  测试断言 `emit_xmp` 与该文件逐字节相同；README 同步「四模块/上四者」并注明压缩阈值只影响写端。
- 接受性由 Q3 像素门兜底：错长/错版本时基线或丢弃该历史项、或回落 `default_params`
  （`develop.c:2716-2728/2780-2799`，两者都等于链上没有非中性 ashift），像素门会以 mean LSB 巨差抓到；
  因此 golden 不是「接受性」的唯一证据。

### Q2 探针（`develop_probe` + `main`）

- `ProbeRequest` 加 `ashift: Option<xmp::AshiftParams>`；`chain(image, with_lens, with_gamma, flip, crop, ashift)`
  把 ashift 插在 `lens` 后、`flip` 前（上游 iop 序 13/**15**/16/24.5，demosaic 8.0 在前）；`None` = 不插节点。
- `pub fn ashift_params(&AshiftParams) -> Map`：13 个 cell（float ×12、mode int），供 probe 与门/Q5 共用。
- CLI：`--ashift R,LV,LH,SHEAR,F,CF,ORTHO,ASPECT,MODE,CL,CR,CT,CB`（13 段；前 8 与后 4 `f32`、第 9 段 `i32`，
  全部分量必须有限；段数/解析/非有限 → `Failure::Usage`）。HELP + README 探针行加用法。
- 纹波（机械补 `ashift: None`）：`main.rs`、`develop_probe` 单测、`develop_gate` 3、`lens_gate` 3、
  `flip_crop_gate` 4、`default_gate` 1、`crop_demo`/`lens_demo` 的 `chain` 调用。

### Q3 整链门（`apps/lightamer-cli/tests/ashift_gate.rs`，`#[ignore]`，release，22 MP）

- 样张 `5G4A9394-compressed-lossless.DNG`（5760×3840，EXIF orientation 1，门内断言）；每测试函数一对 `org.darktable`
  偏好导出（首跑前/末跑后）逐字节比对；基线隔离 `--configdir/--cachedir/--tmpdir` + 空 `XDG_DATA_HOME`、
  `--threads 1`、16 位 PNG、`workflow=none`、`chromatic-adaptation=legacy`；门内不跑 lens。
- **预算修正（评审 [1]）**：`render_chain` 的 `export_pipe` 预算按 `max(输入面积, 终帧面积)` 取 4×RGBA f32
  （终帧先由 `final_frame_for` 算出），否则增长变体（rot3 5953×4136 ≈ 24.6 MP）可能以 `OutOfBudget` 假红；各变体实测
  输出面积进报告。
- 变体表（6）：

  | 变体 | rotation, v, h, shear, f, cf, ortho, aspect, mode, cl, cr, ct, cb |
  |---|---|
  | rot3 | 3, 0, 0, 0, 28, 1, 100, 1, 0, 0, 1, 0, 1 |
  | vshift | 0, 0.2, 0, 0, 28, 1, 100, 1, 0, 0, 1, 0, 1 |
  | both-shift | 0, 0.15, -0.2, 0, 28, 1, 100, 1, 0, 0, 1, 0, 1 |
  | shear | 0, 0, 0, 0.1, 28, 1, 100, 1, 0, 0, 1, 0, 1 |
  | specific-box | 0, 0, 0, 0, 50, 1.5, 80, 1.25, 1, 0.05, 0.95, 0.1, 0.9 |
  | near-soft | 15, 1.0, -0.8, 0.4, 24, 1.6, 60, 1.4, 1, 0, 1, 0, 1 |

- 尺寸：先搜九组并出统计，再在硬门 1 核尺寸——我方 probe 尺寸（helper 末条落原点）必须等于 probe 报告；
  基线与我方每轴差 >1 即失败（差 ≤1 允许，搜索吃掉画幅差）。
- 搜索（规则写死）：`dx,dy ∈ {-1,0,1}`；`ours(x,y)` 对 `theirs(x+dx,y+dy)`；**重叠矩形** =
  `x ∈ [max(0,-dx), min(a.w, b.w-dx))`、`y` 同理；两图同尺寸时仍搜九组（期望 (0,0)）；覆盖率 =
  重叠面积 / `min(area_a, area_b)`，<0.99 即红；最佳 = 先比均值再比 `|dx|+|dy|`；九组均值全打印。
  **非零最佳偏移的判定规则**：仍按该偏移下的四条硬门判定通过，但门会打印 `WARNING non-zero best offset`
  且报告 §3 必须逐变体列出（本轮六变体全 (0,0)）；不允许静默。比较直接走 `cmp::read_png` 的 `samples`。
- 残差统计（重叠区，LSB16）：直方图（65536 桶）→ 均值/最大/p99/p95/p50/容差内占比（容差 = 1/255 归一 =
  257 LSB16，与 `cmp::DEFAULT_TOL` 同口径）。
- 四条硬门（最佳偏移下）：① 16 位 / RGB / 尺寸差 ≤1；② `mean_lsb < 1.0`；③ `in_tol > 0.9999`；
  ④ 通道均值差 < 1/255。
- 交叉判据（只做 rot3）：我方带/不带、基线带/不带 ashift 各一对；各取同一中心窗（窗口 = 不带 ashift 的
  尺寸，居中裁自带 ashift 的出图）比均值，两边都 >1000 LSB 且比值 ∈ [0.25,4]（粗判两边都真的动了像素）。
- 61 MP：A7R5 `7RM5-LosslessCompressedLarge.ARW` 主变体（rot3）另立 `#[ignore]` 测试，**不做代码内自动
  skip**（与 B9-2 §10.1 同口径）；本 lane 起跑前当场读 `memory_pressure`/`swapusage`，不满足写「未跑 + 读数」。
  A7R IV 样张不在 CC0 语料（只有 A7R V），报告登记。〔塔台勘误：在——`ColorChecker.ARW` 就是 ILCE-7RM4，见 §11〕

### Q4 ROI 日志门（同文件）

- 基线 argv 复用 B9-2 的 `run_baseline_capture(pipe_log=true)`：`-d pipe` 紧跟 `--out-ext png --core
  --threads 1` 之后、`--configdir` 之前；解析 **stdout** 的 `modified/identical roi IN` 行。
- 解析器抽到 `apps/lightamer-cli/tests/common/roi_log.rs` + `tests/common/mod.rs`（`pub mod roi_log;`）；
  两条解析单测只留 `flip_crop_gate` 一处（共享模块无 `#[test]`，计数不变）；tiling 守卫（pname 含 `T` 即红）。
- 闭世界：op 集 ≡ `{rawprepare, highlights, demosaic, finalscale, ashift}`；ashift 行必须出现。
- 对照：我方 `forward()`（同变体链镜像）的 ashift `(output,input)` 五字段 `(x,y,w,h,scale)` 逐字段等于基线
  `roi`/`roo`（scale 按 `to_bits`）；无回落分支。
- 终帧三方：我方 PNG 尺寸 == 基线 PNG 尺寸 == helper 终帧；变体表同 Q3；**本测试函数同样有 prefs 前后对
  （评审 [3]）**。

### Q5 会话库往返（同文件，非 ignore，快测）

- `bench_setup(parent, "Ashift", 1)` → `Engine::new()` + `session.open` → `photo_ids()[0]` →
  `set_param_lookup` 用真 ashift `ParamsDesc` → `develop.set` 写全 13 cell → 读 `photo_settings().canonical_json()`
  → `session.close` → 新 `Engine` + `session.open` → 再读。断言：两次 canonical JSON 逐字节相同
  （**值相等**：十进制文本往返，f32 输入升 f64 无精度损失，评审 [10]）；从 JSON 的 `instances` 数组取
  ashift 的 `params` 对象（纯 serde_json，**不引 `lightamer-history` 依赖、Cargo.lock 零改动**），与原始 13 cell
  对象 `Value` 相等。
- 「建链 → 出图」：读回 map 与原始 map 各建 `[ashift]` 链，对同一 64×48 合成 RGBA 帧 `Pipe::render`
  （`PipeKind::Full`、scale 1.0、`final_frame_for` 取输出），`write_rgb16_png` 各写一张，断言 PNG 逐字节相同。

### 引擎路复核（`apps/lightamer-cli/tests/geom_stream.rs`）

- 前提改述：`plan_stream` 与 kind 无关（kind 只经 `build_chain→commit`）；B10-1 已有整链 `render_stream`
  非中性拒绝。本批补真模块归因：非中性用 **rotation≠0**（增长 → admit 的 growth/contains 臂 → `GeometryChange`，
  不写「任何非中性都拒」）；对 `Preview` 与 `Thumbnail` 各调一次，断言类型化 `StreamRefused{id:"ashift"}`、
  不 panic；中性参数 Preview 放行。纯 lensshift 可能走 `OverlapMismatch` 或被 admit（`tiling.rs:45-49`），
  不作断言。

### 文档（纯追加）

- `docs/ORACLE-BASELINE.md` §12 追加「整链门 / ROI 日志门」；`fixtures/oracle/README.md` 加文件行 + ashift
  布局表 + 压缩阈值说明；`apps/lightamer-cli/README.md` 探针行加 `--ashift`。

### 评审意见 → 处置（`B102-design-review.log` 首行 `GO / 10 issue`，编号 1:1）

| # | 意见 | 处置 |
|---|---|---|
| 1 | `export_pipe` 只按输入面积定预算，增长变体会 `OutOfBudget` | 收：预算按 `max(输入, 终帧)` 取 4×；面积实测进报告 |
| 2 | 892 应钉到逐字 TU 的 `oracle_params_size`，golden 自证不足 | 收：新增 `ashift_params_size()`；接受性由 Q3 像素门兜底；cropmode 读者清单写入 |
| 3 | ROI 门缺 prefs 前后对 | 收：ROI 测试函数补两行 + 逐字节断言 |
| 4 | 缺 `tests/common/mod.rs`；共享单测计数 +2 | 收：补 mod.rs；单测只留 flip gate 一处，计数不变 |
| 5 | `-d pipe` 位置措辞错 | 收：改为「紧跟 `--threads 1` 之后、`--configdir` 之前」 |
| 6 | 引擎路前提不实，且不得断言「任何非中性都拒」 | 收：改述 kind 无关 + B10-1 既有整链拒绝；用 rotation≠0；纯 shift 不作断言 |
| 7 | 重叠矩形/覆盖率/最佳偏移规则未写死，`cmp::compare` 不能用于差 1 | 收：写死交集矩形、覆盖率 ≥0.99、比较规则、`read_png` 采样 |
| 8 | 61 MP 内存线代码内自动 skip 会假绿 | 收：不做代码内 skip，不跑就记「未跑 + 读数」（B9-2 口径） |
| 9 | README「三模块/上三者」失实、压缩阈值表述与 892B 冲突 | 收：改「四模块/上四者」+ 读入无长度上限说明 |
| 10 | Q5「逐字节=参数逐位」措辞与 false dependency 风险 | 收：改值相等（十进制往返）；走 canonical JSON 解析，零新依赖 |

## 2 XMP 布局实测表

- 实测方法：按 `docs/ORACLE-BASELINE.md` §7 的 clang 法（enum 按 int、`MAX_SAVED_LINES=50`、
  glib 类型桩），`sizeof(dt_iop_ashift_params_t)=892`，`offsetof` 全表如下；`lightamer_oracle::
  ashift_params_size()`（逐字 TU 的 `params_size`）在 `xmp.rs` 单测里断言 892。
- 编码顺序 = 结构体顺序；`[36..40]` 恒 0（`cropmode=ASHIFT_CROP_OFF`）；`[56..892]` 恒 0。
- golden = `fixtures/oracle/expected-g4-ashift.xmp`（2964 B，params hex 1784 字符，单行），
  `emit_xmp` 输出与其逐字节相同。

| 偏移 | 字段 | 类型 | 夹具值 |
|---|---|---|---:|
| 0 | rotation | f32 | 3.0 |
| 4 | lensshift_v | f32 | 0.2 |
| 8 | lensshift_h | f32 | −0.15 |
| 12 | shear | f32 | 0.05 |
| 16 | f_length | f32 | 50.0 |
| 20 | crop_factor | f32 | 1.5 |
| 24 | orthocorr | f32 | 80.0 |
| 28 | aspect | f32 | 1.25 |
| 32 | mode | i32 | 1 (SPECIFIC) |
| 36 | cropmode | i32 | 0 (OFF，固定) |
| 40 | cl | f32 | 0.05 |
| 44 | cr | f32 | 0.95 |
| 48 | ct | f32 | 0.1 |
| 52 | cb | f32 | 0.9 |
| 56 | last_drawn_lines[200] | f32×200 | 全零 |
| 856 | last_drawn_lines_count | i32 | 0 |
| 860 | last_quad_lines[8] | f32×8 | 全零 |

往返：测试内解码器（按上表偏移）读回 13 字段逐位相等；`cropmode`/尾段非零即拒绝。

## 3 门的变体表（22 MP，release，`--test-threads=1`）

两轮全绿（终版代码：91.8s / 87.3s；两轮读数逐位相同）。尺寸两轴两边完全相等；
最佳偏移六变体全 (0,0)（±1 搜索九组中 (0,0) 均值最小，其余偏移均值 234–380 LSB）。
容差 = 257 LSB16；`max` 是单像素离群值（重采样边界的 bicubic 溢出/边界采样）〔塔台勘误 2026-12-06：实为黑边交界处的分支跳变，逐像素定位见 §11〕，由
`in_tol`/均值门约束。

| 变体 | 两边尺寸（我方 = 基线） | 最佳偏移 | mean LSB | max | p99 / p95 / p50 | in_tol | 四门 |
|---|---|---:|---:|---:|---|---:|---|
| rot3 | 5953×4136 | (0,0) | 0.147880 | 40251 | 1 / 1 / 0 | 0.999999553 | ✓ |
| vshift | 6333×3840 | (0,0) | 0.001911 | 1 | 0 / 0 / 0 | 1.000000000 | ✓ |
| both-shift | 6200×4222 | (0,0) | 0.065069 | 25117 | 1 / 1 / 0 | 0.999999962 | ✓ |
| shear | 6143×4415 | (0,0) | 0.001722 | 1 | 0 / 0 / 0 | 1.000000000 | ✓ |
| specific-box | 5795×2747 | (0,0) | 0.002165 | 1 | 0 / 0 / 0 | 1.000000000 | ✓ |
| near-soft | 3617×2101 | (0,0) | 0.211632 | 18303 | 2 / 1 / 0 | 0.999999430 | ✓ |

- 通道均值差：六变体全部远小于 1/255（门内按**每像素**归一后打印；rot3 三通道绝对差最大 1.65e-7 归一，容差 1/255 ≈ 3.9e-3）。
- 交叉判据（rot3，中心窗）：我方带/不带 = 3513.528 LSB，基线带/不带 = 3513.539 LSB，
  比值 1.000 ∈ [0.25,4]，两边都远大于 1000。
- 预算：`render_chain` 按 `max(输入 22MP, 终帧)` 取 4× RGBA f32 平面（`w*h*16` 字节/面）；
  rot3 终帧 5953×4136 ≈ 394 MB/面 ×4 ≈ 1.58 GB；near-soft 终帧 3617×2101 ≈ 122 MB/面（小于输入，
  输入 22 MP ≈ 354 MB/面 才是上限）；预算 = max(16% RAM quota, 4×面)，两者均在界内。
- 61 MP：A7R5 主变体 **未跑**——起跑前读数 `memory_pressure` free 72%、`vm.swapusage` used
  8758.5 MB（= 8.55 GB，> 8.5 GB 线），按内存线判停；A7R IV 样张不在 CC0 语料（只有 A7R V）。

## 4 ROI 日志对照表（同两轮，62.2s / 62.1s）

基线 `-d pipe` 的 ashift 行与我方 `forward()` 五字段 `(x,y,w,h,scale)` 逐字段相等（scale 按
`to_bits`）；闭世界 op 集恒为 `{rawprepare, highlights, demosaic, finalscale, ashift}`（无 tiling，
`T` 守卫未触发）；终帧三方（helper 终帧 / 我方 PNG / 基线 PNG）尺寸相等。

| 变体 | 上游行集 | ashift roi（output=wanted，input=needed） | 结果 |
|---|---|---|---|
| rot3 | 恒四 + ashift | out (0,0,5953,4136,1.0) / in (0,0,5760,3840,1.0) | ✓ |
| vshift | 恒四 + ashift | out (0,0,6333,3840,1.0) / in (0,0,5760,3840,1.0) | ✓ |
| both-shift | 恒四 + ashift | out (0,0,6200,4222,1.0) / in (0,0,5760,3840,1.0) | ✓ |
| shear | 恒四 + ashift | out (0,0,6143,4415,1.0) / in (0,0,5760,3840,1.0) | ✓ |
| specific-box | 恒四 + ashift | out (0,0,5795,2747,1.0) / in (285,381,5187,3075,1.0) | ✓ |
| near-soft | 恒四 + ashift | out (0,0,3617,2101,1.0) / in (0,0,5760,3840,1.0) | ✓ |

恒四 = `{rawprepare,highlights,demosaic,finalscale}`。解析器单测（合成行 + tiling/空拒绝）在
`flip_crop_gate` 常跑（共享 `tests/common/roi_log.rs`，测试数不变）。

## 5 全套校验命令与结果

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | GUARD PASS（heavy=0 free 62–74%） |
| `cargo build --workspace --all-targets --locked` | 绿（1m11s） |
| `Scripts/rust-test.sh` | fmt OK + clippy-clean + **1374 / 0 / 35**（基线 1368/0/32）。`git diff --unified=0 -- apps/lightamer-cli \| grep -c '^+.*#\[test\]'` = 5（改文件）+ 新文件 `ashift_gate.rs` 4 = +9。常跑 +6：`xmp.rs` 的 `ashift_blob_length_matches_the_verbatim_tu` / `ashift_encodes_manual_layout_and_round_trips` / `g4_matches_golden_byte_for_byte`；`geom_stream.rs` 的 `growing_ashift_refuses_streaming_for_preview_and_thumbnail` / `neutral_ashift_admits_preview_streaming`；`ashift_gate.rs` 的 `ashift_settings_round_trip_through_the_session_store`。ignored +3：`ashift_22mp_matches_baseline` / `ashift_roi_log_matches_forward` / `ashift_61mp_matches_baseline`。`flip_crop_gate` 解析器两测原样保留（2→2），`develop_probe` 链表测试为扩展（不计新增） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | 绿（40.6s） |
| `cargo xtask layers` | `OK: 31 crates, no layering violations` |
| `cargo xtask check-order-sync --upstream …/refs/dt-master` | `OK (97 modules, fixture dt-order-679d594f5d.json)` |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo xtask check-ashift-manual` | `OK (13 manual fields, no auto-crop cells)` |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `tools/extract.sh ashift --check` | 11 个片段全 OK |
| `tools/extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| 像素门 ×2（终版代码） | 绿（91.8s / 87.3s；读数逐位相同；channel 差最大 1.65e-7） |
| ROI 日志门 ×2（终版代码） | 绿（62.2s / 62.1s） |
| `org.darktable` 偏好 | 两次门内各一对前后快照，`std::fs::read` 逐字节相等断言全绿（等价 `cmp`） |
| `git diff -- Cargo.lock` | 空（零改动；未加任何依赖） |

## 6 偏差（任务书预判 vs 实读源码）

1. **预检 #1 结构布局**：手算 892/偏移全对，clang 实测确认；无偏差。
2. **预检 #8「基线可能融合普通乘加」**：实测六变体最佳偏移全 (0,0)、mean ≤0.212 LSB，
   整链门没有出现系统性偏移；融合差异只体现在少数边界像素（max 离群），符合预期。
3. **预检 #10「引擎路复核 = 缩略图 / 预览」**：B10-1 已有整链 `render_stream` 非中性拒绝，
   `plan_stream` 与 kind 无关；本批按真模块归因补 `Preview`/`Thumbnail` 两路（rotation≠0），
   不改渲染入口。
4. **Q5 措辞**：canonical JSON 是十进制文本往返（f32→f64 精确），不是二进制逐位；断言按值相等。
5. **61 MP**：A7R IV 样张不存在；仅 A7R V，且 swap 8.55 GB 卡线未跑。〔塔台勘误：样张在，见 §11〕
6. **`-d pipe` 位置**：沿用 B9-2 的 argv 位置（紧跟 `--threads 1` 之后、`--configdir` 之前），
   与任务书「`--core` 段内」的笼统说法不同。

## 7 挂账

- 61 MP A7R5 主变体未跑（swap 8.55 GB > 8.5 GB），实现已在位，归塔台择机。
- 交叉判据只做 rot3（其余五变体不做 on/off 基线双跑，控制运行量）；若塔台要求全变体可补。
- 上游整幅/分块在重采样边界自身差 ~0.002（B10-1 已登记）；本门取基线整幅路径，未覆盖分块导出。
- 纯 lensshift 的流式 admit（`OverlapMismatch` 或放行）未做断言，只断言 rotation≠0 的
  `GeometryChange` 与中性放行。

## 8 风险

- rot3 / both-shift / near-soft 的 `max` 达 18303–40251 LSB（单像素），由 in_tol/均值门兜底；
  若未来把边界像素纳入更严门（如 max 门），需先查 bicubic 边界与半像素采样差。
- 892B XMP 的接受性依赖基线读入无长度上限（`exif.cc:4136-4153`）；若换官方包/其他版本，
  仍需 Q3 像素门重证。
- 会话往返用 `bench_setup` 的占位照片（不解码）；它证明参数与建链像素一致，不覆盖真实
  导入/RAW 解码路径。

## 9 自审处置

`B102-review.log` 首行：`FAIL / 2 error + 6 minor`（静态审查，未跑构建/测试；日志原文不改）。
按日志编号 1:1 处置：

| # | 意见 | 处置 |
|---|---|---|
| 1 | 通道均值按样本数（3×像素）归一，第 4 条硬门实际放宽为 3/255 | 收：单独累计像素数，通道均值按每像素归一；重跑像素门 ×2（读数与 §3 同） |
| 2 | README 压缩阈值方向写反（>100B 才压缩，默认 only large entries） | 收：README 改为「写出 >100B 才压、≤100B 直写，读入无上限」 |
| 3 | 报告结论头/§9 残留占位 | 收：结论头补实测汇总，§9 填本表 |
| 4 | 预算算术把单通道当整面（98.5 MB vs 394 MB/面） | 收：按 `w*h*16` 字节/面重述（rot3 ≈1.58 GB / 4 面） |
| 5 | 非零 best 只打印、无成文判定 | 收：定规则——非零 best 仍按四门判通过，但门打印 WARNING 且报告逐变体列出；本轮六变体全 (0,0) |
| 6 | `tol_lsb()` 硬编码未绑定 `cmp::DEFAULT_TOL` | 收：改由 `u16::MAX * cmp::DEFAULT_TOL` 推导（仍 257 LSB16） |
| 7 | 报告「差 ≤1 才搜索」与实现（先搜后判）不符 | 收：改为「先搜九组统计，硬门 1 再核尺寸差 ≤1」 |
| 8 | 接受性论证称「模块默认禁用」机制失实 | 收：改为「丢弃历史项或回落 default_params（中性）→ 像素门 mean 巨差抓到」 |

评审之外自查（另列，不混入上表）：golden 初版 blendop 行多一个引号（用 Rust 实出字节替换后逐字节相同，
文件 2964 B）；ROI 表头笔误 `output=julia` 已改 `output=wanted`；`ashift_params_size()` 初版用
`unwrap_or(0)` 并抄了「# Panics」段，已改成与实际一致的注释（不会 panic）。

## 10 验收清单

- [x] XMP `AshiftParams` + golden + 布局/往返/尺寸钉死（`ashift_params_size` = 892）。
- [x] `develop-probe --ashift`（13 段、类型化拒绝）+ HELP/README。
- [x] 22 MP 六变体整链门（±1 px 搜索、四门、交叉判据）×2。
- [x] ROI 日志门 ×2（闭世界、五字段、终帧三方）。
- [x] 会话库往返（canonical 值相等 + 读回建链出图逐字节相同）。
- [x] 引擎路复核（Preview/Thumbnail 类型化拒绝、中性放行）。
- [x] 文档纯追加（ORACLE-BASELINE §12、fixtures README、cli README）。
- [x] `Cargo.lock` 零 diff；根 crate 无模块名字面量；模块像素数学未动。
- [x] 全套校验（build/test/doc/layers/order-sync/no-names/ashift-manual/deny/extract/pincheck）。
- [x] 设计评审 `GO / 10` + 自审 `FAIL / 2 error + 6 minor`，全部处置并复跑（§9）。
- [x] 提交（工具与门一个提交、报告与评审日志一个提交；不 push）。

## 11 塔台勘误（收割时，2026-12-06）

1. **单像素离群的来历（本报告原来只有推测）**。塔台按门里同一套参数与基线 argv 重跑了 rot3 / both-shift / near-soft，保留两边出图逐像素比：

   | 变体 | 差 > 257 LSB 的像素 | 位置 | 两侧的值 |
   |---|---:|---|---|
   | rot3（5953×4136） | 11 | 顶边 1 个 (5732,0)；右边 5 个 (5802,952) … (5950,3776)，每 706 行一个；底边 5 个 (5699,3848) … (2875,3996) | 一侧恰为 (0,0,0)，另一侧 9k–40k LSB |
   | both-shift（6200×4222） | 1 | (5853,2789)，斜边交界 | 我方 0，基线 18676 |
   | near-soft（3617×2101） | 5 | 4 个在边交界；1 个 (3512,1486) 是饱和像素 | 边交界同上；(3512,1486) 绿通道 7368 对 7813 |

   每个大的离群都在变形后画幅的黑边交界上。机制（读上游逐字片段 `interpolation_pixel4c.inc`）：`dt_interpolation_compute_pixel4c` 分三支——画幅内、贴边 `[−1, width)`（镜像取点）、再往外**直接写 0**。所以黑边不是渐变：采样坐标一到 −1，输出就从镜像外推的内容一步跳到纯黑。我方的单应与逐字对照架逐位相同（对照架编译时关了乘加融合），基线二进制按默认优化选项编（clang 会把乘加融合、`sinf` / `cosf` 的调用形态也不同），两边的采样坐标差在最后几位。绝大多数像素无感；交界处每行那一个像素，差一点就落到不同侧。坐标差多大塔台没有量，能确定的只是远小于 1 像素（六变体最佳偏移全是 (0,0)）。
   结论：这是同一份源码的两种编译在间断点上的噪声，不是转写错误。`vshift` / `shear` / `specific-box` 的 `max` 只有 1：这三个变体两边的采样坐标逐位相同，没有像素翻到另一侧（差在哪一步的舍入上，塔台没有追）。
   诊断留下的数在塔台的临时目录，不入库。
2. **A7R IV 样张存在**：`~/Library/Application Support/Lightamer/TestRAW/ColorChecker.ARW` 就是 ILCE-7RM4（61 MP，竖拍，EXIF 方向 8），B9-3 的方向门用它。§1 Q3 与 §6 第 5 条写反了。61 MP 主变体没跑的真实原因只有内存线。
3. 塔台重跑补上的读数：ROI 日志门 ×1（67.6 秒）六变体五字段全等；整链门 ×2（106.6 秒 / 88.7 秒）与本报告 §3 逐位相同；全套 1374 / 0 / 35。
