# B7-3 报告：`cacorrectrgb`（RGB 域色差校正）转写 + C 对照架 + 61 MP 探针 + ca-demo 出图

- 日期：2026-12-04
- lane：B7-3（B7 两级色差校正的收口批；`cacorrectrgb` 桩→实现）
- 开工 HEAD：`c79e38aa`（B7-2 收口；`git rev-parse --short HEAD`）
- 上游基线：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（只读 `git show`/`rev-parse` refs worktree，未 checkout/修改；未碰 `darktable` 与 `darktamer`）
- 全程：产品纯 Rust；C 只进 `crates/lightamer-oracle`；零新增外部 Cargo 依赖；未碰用户照片库与凭据；未开 GUI；未 `git push`。未读任何图片。
- 结论头：**对照门全逐位零差（合成 230 组 + 七模块真瓦片链 8 组 + 6 通道双线性 11 组 + tiling）；61 MP 探针计划门 300 ms 未达——默认参数半幅 222 ms（中位）/ 线性外推 61 MP 约 890 ms，61 MP 实测 refine 1949 ms（中位）/ 单线程 5507 ms（中位），如实报数停手，不改算法（§4）。61 MP 计时轮 swap 高，按规标 `UNRELIABLE`。ca-demo 证据图（NEF 45 MP 自动选区）四联已出，`score(都开) < score(基线)`。**

## 1. 交付清单

### 1.1 `cacorrectrgb` 模块（`crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs`，桩→实现）

- `DESC`：`order` 沿用桩 `(13.5, 15)` / `(28.0, 16)`；`group = Correction`（上游 `CORRECT | TECHNICAL` 首 tab 胜，照 cacorrect/dither）；`flags = BLEND`（上游 `INCLUDE_IN_STYLES | SUPPORTS_BLENDING`，styles 位我方词汇表无对应——已核 `ModuleFlags` 八位无 styles 位，注释载明——绝不带 `TILING`）；`colorspaces` Rgb→Rgb；`params` 五字段（`guide_channel`: Enum `red/green/blue` 默认 green；`radius`: Float 1..=500 默认 5；`strength`: Float 0..=4 默认 0.5；`mode`: Enum `standard/darken only/brighten only` 默认 standard——值名照上游 `$DESCRIPTION` 逐字，见 §6 偏差 1；`refine_manifolds`: Bool 默认 false）；`history` 多实例（上游无 `ONE_INSTANCE`）、非文档级。
- `commit`：解析五参数（缺席回落上游默认，cacorrect opt 形）；`radius`/`strength` 有限 + 域校验；帧尺寸入提交供整幅门。四种管种行为相同（本模块不看管种）。
- `roi_out`/`roi_in`：trait 默认（恒等；上游无 roi 回调）。`tiling`：照 `tiling_callback`（`factor = 5.5 + 6·ds`、`maxbuf 1`、`overhead 0`、`overlap 0`、`align 1`；`factor_cl` 无字段位）+ 文档注记不可达（无 `ALLOW_TILING`，B7-1 管线门永不咨询）；`stats` 默认 `Local`。
- `process` 整幅门：`roi_in` 非整幅（原点/尺寸任一不合）→ `RoiMismatch`；`rin.scale` 非有限正数 → `RoiMismatch`；通道非 4 → `UnsupportedFormat`（3 通道连 `Plane` 都建不出——lanes 只许 1/4，门里断言构造期拒绝）；边 < 3 → `RoiMismatch`（`ds = trunc(w/downsize)`，`downsize ≤ 3`，见 §6 偏差 3）。
- 转写：CPU `process` 全转写——缩放项（`iscale` 读 1.0，B6 dither 同处置）、`sigma/sigma2/safety`、`reduce_chromatic_aberrations`（降采样 4 通道 → `get_manifolds`（首遍 σ/σ² + 可选细化遍）→ 6 通道上采样 → `apply_correction` → `reduce_artifacts`）；三处高斯初始化 + 七处模糊全走 B7-1 `GaussianBlur`（`blur_4c`，manifold/artifact 两钳位对），两处重采样全走 `interpolate_bilinear`（4/6 通道）；`log2/exp2/exp/pow/fmax/fmin/fabs` 逐式对应，结合序与 C 一致；`DT_OMP_FOR` 处只在像素互不相干处用 rayon（逐像素 chunk zip，结果与线程数无关，门钉死）。
- 步幅：整幅面通常 tight——输入/输出 tight 时零拷贝直借/直写；带步幅调用方付一次 gather/scatter（精确拷贝）。
- 内存不足走 `try_reserve_exact` 类型化 `Backend`（B7-2 同处置），高斯/双线性错误透传为 `Backend`，不静默降质。

### 1.2 C 对照架（`crates/lightamer-oracle`，测试专用）

- `tools/extract.sh` 新增 `cacorrectrgb` 模块 5 行（`types/fcn/process/tiling/defaults`；blob `c79e9525` 经 `rev-parse` 实核），清单 252 → **257**；`--check` 5/5 OK，`--pincheck` 全 `0217b5f1d5`（总数 guard 252 → 257 同批 bump）。复用不断行：`highlights_simd`（通道宏）、`demosaic_alloc`（对齐分配）、`gaussian_types`（高斯声明，体链 gaussian TU）、`highlights_bilinear.inc`（`static inline` 双线性）；输入格式门链 `stubs.c`（4 通道恒 TRUE，精确）。
- `commit_params` 未抽取（见 §6 偏差 2）：逐字体是 `memcpy(piece->data, p1, self->params_size)`，而 `params_size` 恒为内省结构体大小（`imageop.c:237-241` 实证）且无 TU 携带该字段——TU 内胶水 `sizeof` 等价拷贝，不为三行 memcpy 动 shim + chain。
- `csrc/cacorrectrgb_tu.c`（新，verbatim + 直接入口）：shim + `float.h` + 依赖序片段，`process/reload_defaults/tiling_callback` 宏改名；胶水 `init_pipe/cleanup_pipe`（上游无，分配 `piece->data`）、恒等 roi 对 + RGB 颜色回调（上游无 roi 回调，dither 先例）；直达入口 `oracle_cacorrectrgb_run`（五参数 + `iscale` + roi scale 进，像素出）与 `oracle_cacorrectrgb_tiling`（五参数 + `iscale` + 双 roi 进，`[f32; 5]` 出）。
- `csrc/cacorrectrgb_glue.c`（新，警告编译）：`oracle_cacorrectrgb_fill` + `oracle_cacorrectrgb_params_size`。
- `chain.c` 加 `cacorrectrgb` 行（恒等 roi 对 + RGB 双钩 + 描述符恒等 `output_dsc`）；`oracle_abi.h` 声明；`build.rs` 注册 glue + TU + 5 个 `.inc`（rerun 守卫同批）；`src/lib.rs` 加 `CACORRECTRGB`、`CaRgbParams`（+ `defaults()`）、`fill_cargbparams`、`run_cacorrectrgb`、`run_rawprepare_temperature_highlights_cacorrect_hotpixels_demosaic_cacorrectrgb`（七模块链）、`cacorrectrgb_tiling`。
- 新桩面：无（门与宏全部既有；README 已记）。

### 1.3 B7-1 两条小账（已清）

- `interpolate_bilinear` 尺寸核算改 checked（复用 `gaussian::plane_floats` 提为 `pub(crate)`）+ `BilinearError::SizeOverflow` 变体（Display + 文档 + 错误腿回归一断言）；对照架 `run_interpolate_bilinear` 包装同式 checked。数值零变化（raster 定向门全绿）。
- `gamma/mod.rs` 头注 `flags()` 行号笔误 `:52-57` → `:50-53`（注释-only）。

### 1.4 许可证与文档

- `docs/LICENSE-AUDIT.md` §28、`NOTICE` B7-3 段：纯追加（0 deletions）。`Cargo.lock` +2/-0（`lightamer-cli` +2 内部边；iop-geom/testkit 无新增边；外部包集合与版本零变化，`git diff` 逐行核实）。
- `crates/lightamer-iop-geom/README.md`（19 桩 + 2 实现）、`crates/README.md`（geom 行）、`crates/lightamer-oracle/README.md` + `upstream/MANIFEST.md`（B7-3 节）、`docs/PIPELINE.md`（`cacorrectrgb` 节）、`apps/lightamer-cli/README.md`（`ca-demo` 入口）。

## 2. 对照门数值表（全逐位零差）

门配置：`cacorrectrgb_oracle`（8 test，常跑非 ignore）+ `cacorrectrgb_chain_oracle` + `bilinear_oracle` 6ch 追加；`compare_planes` 计 `max_abs`，另逐值 `to_bits` 断言。

| 门 | 组数 | 逐位 | worst `max_abs` |
|---|---|---|---|
| 一维扫（13 参数集 × 4 尺寸 × 2 场景，Full，scale 1.0） | 104 | 是 | 0.0 |
| scale 0.5（13 集 × 2 尺寸） | 26 | 是 | 0.0 |
| 其余三管种（13 集 × 2 尺寸 × 3 管种） | 78 | 是 | 0.0 |
| 两两组合（8 集 × 2 尺寸） | 16 | 是 | 0.0 |
| 位移网格（0.5/1/2px × x/y，默认参数） | 6 | 是 | 0.0 |
| 步幅整幅（64×48 毒化填充行，逐位对 tight） | 1 | 是 | — |
| 七模块真瓦片链（448² × 4 区 × 2 参数集） | 8 | 是 | 0.0 |
| 6 通道双线性（11 尺寸对） | 11 | 是 | 0.0 |
| tiling（4 参数 × 2 scale，逐字段） | 8 | 是 | — |
| 线程数 1/2/8/默认（257×131，细化遍在活） | 4 路 | 彼此逐位 | — |
| 拒绝腿（块调用 3 + 非法 scale 4 + 单通道/3 通道面 2 + 亚 3 边 2 + 坏参数 9 + null 值 2 + 外来 commit 1） | 23 断言 | 类型化零 panic | — |
| **合计像素门** | **250** | 全逐位 | **0.0** |

- 参数维：guide{R,G,B} × radius{1,5,50,500} × strength{0,0.5,1,2,4} × mode{standard,darken only,brighten only} × refine{关,开}——默认全维度逐一扫 + 8 组两两组合；尺寸 {16×16, 64×48, 257×131, 640×360}（`ds` 截断在列）；roi scale {1.0, 0.5}；PipeKind 四种全跑。
- 合成场景：彩色阶跃边（纵横）+ 细线 + 环 + 网格纹理 + 过曝斑 + 负值条带；R/B 反向亚像素位移；蓝/红单通道 3×3 更模糊；alpha 0/0.5/1 轮转。
- engage 率：合成门 changed 224/230（钉死，漂移先查因）；链门 engaged 8/8（钉死，漂移先查因）。
- 链用 highlights clip 而非 opposed（见 §6 偏差 4）：opposed 经 `sqrt/cbrt` 漂移，clip 逐位——端到端逐位门以此成立。

## 3. 两模块相对序

`apps/lightamer-cli/tests/ca_order.rs`（2 test）：RAW 链与 JPEG 链里 `cacorrect`（5.0/5.0）都排在 `cacorrectrgb`（13.5/28.0）之前；两模块优先级断言逐值。绿。

## 4. 61 MP 计时探针（计划门：单模块 ≤ 300 ms —— 未达）

探针：`crates/lightamer-iop-geom/tests/cacorrectrgb_mem.rs`（`#[ignore]`；整帧经真实链——verbatim 五模块链 rawprepare→temperature→highlights(clip)→hotpixels→demosaic(RCD)——到 4 通道输入；1 次预热后取 5 次；`--release` + `/usr/bin/time -l`）。

| 配置 | 最小墙钟 | 中位墙钟 | 峰值常驻 | 线程 |
|---|---|---|---|---|
| 61 MP 默认 | 未量（swap，见下） | （外推约 890 ms，估算） | — | 10 |
| 61 MP radius50 | 未量（swap） | （外推约 860 ms，估算） | — | 10 |
| 61 MP refine 开 | 1700.1 ms | 1948.9 ms | 7784 MB（整轮） | 10 |
| 61 MP 默认单线程 | 4681.0 ms | 5507.4 ms | 同上 | 1 |
| 半幅 15 MP 默认 | 219.0 ms | 222.2 ms | 2601 MB（整轮） | 10 |
| 半幅 radius50 | 213.1 ms | 214.9 ms | 同上 | 10 |
| 半幅 refine 开 | 246.1 ms | 248.8 ms | 同上 | 10 |
| 半幅默认单线程 | 983.2 ms | 988.3 ms | 同上 | 1 |

- 61 MP 帧：9568×6376 = 61.01 MP（`RawSample::size()` 实测，与 develop-gate 同值；任务书预填 9504×6420 系 B7-2 报告值，两处解码口径差 64×44——本批探针改解码取值，硬编码曾致整轮 skip，注释记教训）。半幅：4752×3210 = 15.25 MP。
- 机器状态：61 MP 轮前 free 59-61% ✓ 但 swap 7.3G（> 2G 线）→ **标 `UNRELIABLE`**（塔台安静时复量）；复跑取默认/radius50 时 swap 升至 10.4G（> 8.5G 硬线）→ 按规未跑 61 MP，改半幅 + 外推标估算。他重活：无（guard heavy=0 全程）。
- 分段（半幅默认 222 ms 中位，组件直量 best-of-3）：降采样双线性 2.4 + 降采样高斯 ×3 共 17.3 + 上采样双线性 19.2 + 全幅伪影高斯 64.0 = 102.9 ms；余 ~119 ms（54%）为逐像素遍（流形构造/归一化/校正/伪影混合/打包，含超越函数）。61 MP 下同比例放大 + 内存压力，refine 实测 1949 ms 与外推方向一致。
- 并行确认：`--release` + 10 线程；单线程慢 4.5-4.9×（加速比正常）。数值无关优化评估：零填充分配（约 7 GB memset/轮）可省但需 `unsafe`（`set_len`），与 L0 零 `unsafe` 纪律冲突且只占约三成——未做；其余皆算法固有量（7 次全幅高斯 + 2 次重采样 + 超越函数遍），再压需改算法——禁止。**如实报数停在此处，计划门是否放宽由用户裁决。**
- B7-2 数汇总：cacorrect 61 MP 默认 487.5/498.0 ms，峰值 1389 MB（同标 UNRELIABLE）。

## 5. 出图实测（ca-demo）

- 命令：`lightamer-cli ca-demo --input <NEF> --out <dir> --size 256`（release；`--size 256` 见下条）。链 = develop-probe 链 + 两 CA 模块按上游序插入（cacorrect 在 demosaic 前，cacorrectrgb 在 demosaic 后；见 §6.5）。
- 证据样张 = NEF（8280×5520 = 45.7 MP，零裁剪）：DNG（5760×3840，最小拜耳）与 GFX100S RAF 因左裁剪非零走不通全链（§6.7 预存缺口）；CR3 rawspeed 无解码器；DSCF0021 经 `decode --dump` 确认为 X-Trans（`is_xtrans: true`，非拜耳不适用）。
- 自动选区（16 候选，256 窗）：胜者 `2760,256,256,256`，三轮运行逐值一致（选择确定）。
- 分数表（胜者窗；`m = |R−G|+|B−G|`，`g` = Rec.709 前向差分梯度幅值，`score = Σ(m·g)/Σ(g)`）：

| 变体 | 分数 | 相对基线 |
|---|---|---|
| (0) 都关（基线） | 0.159126 | +0.0% |
| (1) 只开 cacorrect | 0.126353 | −20.6% |
| (2) 只开 cacorrectrgb | 0.140000 | −12.0% |
| (3) 都开 | 0.123858 | −22.2% |

  `score(都开) < score(基线)` ✓ 严格成立（脚本门）。
- 前五候选（坐标 + 基线/都开分数）：1) 2760,256 0.159126/0.123858；2) 2760,3424 0.222738/0.190063；3) 7768,3424 0.273941/0.242175；4) 5264,1840 0.182224/0.157942；5) 2760,5008 0.145250/0.121410。前五全部下降且胜者降幅最大（样张色差显著，无「没找到」情形；第 6-16 名未打印，不断言）。
- 证据图 `.work/gsd/phases/rust-core/waves/b7-evidence/`（脚本拷贝）：`ca0_baseline.png` 62103 B（256×256）、`ca1_cacorrect.png` 61057 B、`ca2_cacorrectrgb.png` 52524 B、`ca3_both.png` 51641 B、`ca_strip.png` 216053 B（1024×256 四联，0/1/2/3 左→右无标注）；总量 443 KB（≤ 3 MB ✓，单张 ≤ 0.5 MB ✓）。`--size 256` 即预算所迫：默认 400 的四联（1600×400）实测 1.13 MB，超单张线（脚本注释记因）。
- 确定性：固定裁剪二次运行五张图逐字节相同（集成测试逐字节断言）；自动选区三轮分数逐值相同。
- 集成测试 `apps/lightamer-cli/tests/ca_demo.rs`：固定胜者裁剪 → 五图存在 + IHDR 尺寸 + `both < base` + 二次逐字节。绿（186 s，debug 全链 ×8 renders）。
- 演示脚本 `Scripts/rust-b7-ca-demo.sh`：ALL GREEN（含 `both < base` awk 门 + 卫生检查）。release 构建（opposed 全幅 debug 太慢，develop-gate 先例，脚本注释记因）。

## 6. 偏差（任务书预判 vs 实读源码）

1. **mode 枚举值名用 `$DESCRIPTION` 逐字**：任务书列 `"standard" | "darken" | "brighten"`；上游 `$DESCRIPTION` 是 `"standard"/"darken only"/"brighten only"`（`:142-144`），cacorrect iterations 先例（`"three times"` 等）亦逐字——取逐字，`"darken"` 短名在拒绝腿里钉死为非法。
2. **`commit_params` 未抽取**：任务书列入抽取清单；实读是三行 `memcpy(params_size)`，而 `params_size` 恒为内省结构体大小（`imageop.c:237-241` 实证）且 shim/chain 无该字段——胶水 `sizeof` 等价拷贝，清单 5 行（非 6 行），总数 252 → 257。
3. **最小安全边是 3**：任务书未定；`ds = trunc(w/downsize)`（`downsize ≤ 3`）→ 1-2px 帧下采样出 0 宽面（上游越界/除零语义已错）——3 以下类型化拒绝。
4. **链门 highlights 用 clip**：任务书未定 highlights 模式；opposed 经 `sqrt/cbrt` 与 Rust 逐位不可比（既有门容差即此因）——clip 逐位，七模块链端到端逐位成立。
5. **ca-demo 链序**：任务书写作 demosaic → cacorrect → cacorrectrgb；实读注册表 RAW 序是 rawprepare(1.0)→temperature(3.0)→highlights(4.0)→cacorrect(5.0)→hotpixels(6.0)→demosaic(8.0)→cacorrectrgb(13.5)→colorin(28.0)——cacorrect 是 RAW 域（马赛克进出），放 demosaic 后会吃 4 通道而拒收。演示链按上游序插（cacorrect 在 demosaic 前）。
6. **61 MP 帧尺寸**：任务书/探针预填 9504×6420；解码实测裁剪帧 9568×6376（develop-gate 同值）。探针改解码取值（硬编码曾致整轮 skip，注释记教训）。
7. **DNG/GFX 全链不可渲染（预存管线缺口，非本批引入）**：`pipe_input` 给裁剪马赛克，`rawprepare` 按 left/top 边距要原点锚定的全尺寸——left/top 非零的文件（DNG 140/96、GFX 8/7）全链渲染即 `RoiMismatch`。证据图因此用 NEF（零裁剪，45.7 MP）；CR3 则 rawspeed 无解码器；DSCF0021 经解码确认为 X-Trans（非拜耳不适用）。
8. **行号**：`process` 实为 `:672-694`（任务书"`:672`"起一致）、`reduce_chromatic_aberrations :637-670`、`tiling :696-718`、`reload_defaults :889-909` 皆与任务书一致；`fast_guided_filter.h` 双线性复用行无新增。

## 7. 全套校验（真实命令与结果）

- `Scripts/machine-guard.sh`：全程 `GUARD PASS (heavy=0 …)`（开工/探针前/出图前/收尾）。
- `cargo build --workspace --all-targets`：通过。
- `cargo test --workspace --locked --no-fail-fast -j6`：**1136 过 / 0 败 / 19 忽略**（基线 1120/0/17；+16 = 模块门 8 + 双线性 6ch 1 + 链 1 + 序 2 + ca-demo 单测 3 + ca-demo 集成 1，+2 = 本批探针 2；exit=0；双计数口径一致；自审 M4 新门后终轮重测）。
- `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets -- -D warnings -D clippy::perf`：通过（中途修本批 20 余条：`unnecessary_semicolon`、casts、`manual_memcpy`、测试文件的 `too_many_lines/arguments`、`needless_range_loop`、ca-demo 无下标重构等）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：通过（中途修 ca-demo 模块文档两处 intra-doc 误链接）。
- `cargo fmt --all --check`：通过。
- `cargo xtask layers`：`OK: 30 crates, no layering violations`。
- `cargo xtask check-order-sync --upstream $REF`：`OK (97 modules, fixture …)`。
- `cargo xtask check-no-iop-names`：`OK (97 names, 4 roots clean)`。
- `cargo deny check`：`advisories ok, bans ok, licenses ok, sources ok`。
- 逐模块 `extract.sh <mod> --check`：rawprepare 15 / hotpixels 12 / temperature 28 / highlights 42 / demosaic 23 / colorout 18 / gamma 3 / colorin 44 / interpolation 14 / finalscale 9 / dither 13 / overexposed 14 / gaussian 7 / cacorrect 10 / cacorrectrgb 5，全部 OK；`--pincheck`：`PINCHECK OK: all dt fragments at 0217b5f1d5`（总数 guard 252 → 257 同批 bump）。
- 演示 8/8 PASS：7 个既有（render/stream/decode/session/history/b6-display/discovery）+ 新 `rust-b7-ca-demo.sh`（ALL GREEN）。
- `Scripts/rust-budget.sh`：PASS（target/ 13 GB ≤ 20 GB 体积门；iop-color check 2s ≤ 40s；swap 高但门过，无需标 UNRELIABLE）。
- `Scripts/check-licenses.sh`：不存在（沿用 B7-1/B7-2 口径；LICENSE-AUDIT/NOTICE 已同步）。
- `Scripts/rust-test.sh`：PASS（fmt + 严格 clippy + 全套；`tests total passed=1135`（M4 前终值；M4 新门后全量 1136 见上）；中途抓本批 ca_order 一处 `panic!` 已改 `assert!+expect` 写法，见本行；自审后 strict clippy 又重跑绿）。

## 8. 挂账

- 计划门 300 ms 未达：是否放宽/改测由用户裁决（§4 数据齐）。
- DNG/GFX 左裁剪全链渲染缺口（§6.7）：归管线/decode 波修，本批只记录。
- `legacy_params` v1 迁移（归 B12；注释与本报告双记）。
- 自审 0 error + 4 minor 全处置，见 §10（复审日志原文未改）。

## 9. 风险

- 61 MP 计时 UNRELIABLE（swap 高）+ 默认/radius50 两档未量：塔台安静时复量。
- 峰值常驻 7.8 GB（61 MP 整轮，含输入帧与链 setup 残留）：16G 机可跑但不可并发第二重活（单重活纪律）。
- `powf/exp2f/log2f` 经系统 libm：与上游同库同序，门逐位覆盖 250 组；换 libm 即红（回归即知）。
- ca-demo 分数是自定 metric（前向差分梯度幅值），只用于选区与前后对比，不与上游比。

## 10. 自审处置

自审结论头：`PASS / 0 error + 4 minor`（`.work/gsd/phases/rust-core/waves/B73-review.log`，原文未改）。0 error，无必修项；4 minor 全采纳处置（皆廉价，直接修不挂账）：

- **M1（changed 钉死，已修）**：合成门 `changed > groups/2` 改 `assert_eq!(changed, 224)` + investigate-first 注释（链门同款）。重跑模块门 8/8 绿。
- **M2（探针注释口径，已修）**：ds 面单面 0.11 GB（非 0.54），「5×0.11（计 0.54）」+ scratch 0.11 + 峰值活集 ~6.4 GB 注释重写（十进制 GB 口径）。注释-only；另顺手修 strict clippy 抓的 `doc_lazy_continuation`（行首 `1.46` 被读作有序列表）。
- **M3（峰值形状，已修）**：首代高斯在归一化前 `drop(blur)`（上游 `:333-335` 即此序）；另补三处同族 drop（`ds_in`/`ds_manifolds`/`manifolds`，上游 `:659/:664/:667` free 点）。数值零影响（230 组 + 8 组链重跑全逐位）。
- **M4（步幅门，已修）**：新 `strided_planes_match_tight_planes_bitwise`（64×48 毒化填充行，逐位对 tight + 填充零触碰）。模块门 7 → 8 test。
- 采信：评审「已核实为真」24 项（转写 10 热段 + 并行 + 门 + 对照架 + 红线 + 出图文件事实），本 lane 不重复验证。评审未复跑项（61 MP 计时数字、分数表、全套 1135/0/19、clippy/doc/deny、`rust-test.sh`）由本 lane 自有实跑覆盖（§4/§5/§7）。

## 11. 验收清单

- [x] `cacorrectrgb` 描述符/commit/roi/tiling/整幅门/四通道门全落
- [x] oracle `cacorrectrgb --check` 5/5 + 全模块 `--check` + `--pincheck`
- [x] 合成门 230 组逐位 + 真瓦片链 8 组逐位 + 6ch 双线性 11 组逐位 + 步幅门 + 线程四路逐位 + 拒绝腿类型化
- [x] 相对序断言 + 两模块优先级断言
- [x] 61 MP 探针四配置实测报数（超门如实停手；两档欠复量已标）
- [x] ca-demo 出图 + 分数表 + 集成测试 + 演示脚本绿
- [x] clippy/doc/fmt/layers/order-sync/no-iop-names/deny 全绿（含自审后 strict clippy 重跑）
- [x] 演示全绿 + budget 口径
- [x] `Scripts/rust-test.sh` 全绿
- [x] 自审结论 + 处置 + 报告/日志双提交（无 push）
