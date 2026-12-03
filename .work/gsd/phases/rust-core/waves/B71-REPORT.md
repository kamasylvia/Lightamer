# B7-1 报告：`lightamer-raster::gaussian` + `interpolate_bilinear` + 管线 `TILING` 门 + C 对照架

- 日期：2026-12-03
- lane：B7-1（B7 两级色差校正的地基批；本批不实现 `cacorrect` / `cacorrectrgb`，两桩原样）
- 开工 HEAD：`68673139`（B6-2 收口后；`git rev-parse --short HEAD`）
- 上游基线：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（只读 `git show`/`rev-parse` refs worktree，未 checkout/修改；未碰 `darktable` 与 `darktamer`）
- 全程：产品纯 Rust；C 只进 `crates/lightamer-oracle`；零新增外部 Cargo 依赖；未碰用户照片库与凭据；未开 GUI；未 `git push`。未读任何图片。

## 1. 交付清单

### 1.1 `lightamer-raster::gaussian`（新 `crates/lightamer-raster/src/gaussian.rs`）

- `GaussianOrder::{Zero, One, Two}` ↔ `DT_IOP_GAUSSIAN_ZERO/ONE/TWO`（`gaussian.h:24-29`；`repr(i32)` 判别值直通 oracle）。
- `gauss_coeffs(sigma, order) -> [f32; 8]` ↔ `_compute_gauss_params`（`gaussian.c:29-88`）：`[a0,a1,a2,a3,b1,b2,coefp,coefn]`，每式结合序与 C 逐字（`expf` → `f32::exp`）。
- `GaussianBlur::new(width, height, channels, max, min, sigma, order)` ↔ `dt_gaussian_init`（`gaussian.c:157-196`）：存几何 + 每通道 `max/min` + `channels*width*height` 暂存。类型化拒绝：零尺寸、通道数 ∉ `1..=4`、`max/min` 长度 ≠ 通道数、`sigma` 非正/非有限（上游 `:40` 除以 sigma 会出 NaN/Inf，见 §5 偏差 1）、尺寸溢出、分配失败。
- `blur` ↔ `dt_gaussian_blur`（`:199-351`，通用 1-4 通道）、`blur_4c` ↔ `dt_gaussian_blur_4c`（`:353-502`；非 4 通道 `NeedsFourChannels`，对应 C `:355` 的 `assert`）。`blur_4c` 经通道检查后走通用两 pass：C 的 4c 体与通用体在 `channels == 4` 时是同一递推（仅循环形与整像素存不同），门逐位证实（`blur_4c` 3150 组对 `dt_gaussian_blur_4c` 零差）。
- `blur_in_place`：上游 `cacorrect.c:1178-1179` 有 `dt_gaussian_blur(red, redfactor, redfactor)` 就地调用（见 §5 偏差 2），故提供就地 API：竖向 pass 只读输入、只写暂存，天然支持；门 24 组对"拷贝再模糊"的 oracle 逐位。
- 暂存布局偏离（§5 偏差 3）：列主序（列 `i` 独占一块连续 chunk），以便竖向 pass 按列切 `par_chunks_mut`、横向 pass 按行切输出，零 `unsafe`（L0 crate 无 `unsafe` 先例）。像素结果与上游行主序暂存不可区分（门全逐位）。
- 并行只在互不相干的列/行上（上游 `DT_OMP_FOR()` 对应）；`1/2/8/默认` 四路逐位一致。

### 1.2 `interpolation::interpolate_bilinear`（`crates/lightamer-raster/src/interpolation.rs` 追加）

- 逐字转写 `fast_guided_filter.h:91-150`：相对坐标、floor + 钳位邻点、`Dy/Dx` 权重、逐通道双线性求值序。分离输入/输出切片（上游 `restrict` 不许别名）；零尺寸/零通道/长度不符 → `BilinearError` 类型化。`resample`/`resample_roi`/`resample_tile`/`compute_pixel4c` 零改动（既有 56 组门原样全绿）。

### 1.3 C 对照架（`crates/lightamer-oracle`，测试专用）

- `tools/extract.sh` 新增 `gaussian` 模块 7 行（`gaussian_types/params/init/blur/blur4c/free/clampf`；blob `04a6e8ab`/`5ab7828a`/`dea92cbe` 经 `rev-parse` 实核），清单 235 → **242**；`--check` 7/7 OK，`--pincheck` 全 `0217b5f1d5`。既有清单行一行未改。`interpolate_bilinear` 复用 `highlights_bilinear.inc`（无新行）。
- `csrc/gaussian_tu.c`（新，verbatim）：shim + `gaussian_types` + `highlights_simd`（`for_four_channels`/`DT_PIXEL_SIMD_CHANNELS`）+ `gaussian_clampf` + `copy_pixel` + `alloc_align_float` + 五片段按依赖序。`MIN`/`dt_free_align` 由 shim 提供；`dt_alloc_aligned` 从 highlights TU 链接（与 demosaic TU 同先例）；`for_four_channels` 无 OpenMP 时退化为纯 `for`（`dttypes.h:102-109`），与 `-ffp-contract=off -fno-fast-math` 的单线程上游同算。
- `csrc/gaussian_glue.c`（新，进 `GLUE_SOURCES` 开警告编译）：`oracle_gaussian_params`（八系数）、`oracle_gaussian_blur`（init+blur+free，init 失败 `rc` 1）、`oracle_gaussian_blur_4c`、`oracle_interpolate_bilinear`（含 `highlights_bilinear.inc`）。系数条目需 `static` 的 `_compute_gauss_params`，故 glue TU 自含 `gaussian_params.inc` 一份内部拷贝（内链接，不与 verbatim TU 冲突；`static inline` 的 bilinear 同理属设计）。
- `src/lib.rs`：`GAUSS_ZERO/ONE/TWO` 常量、`run_gaussian_params`、`run_gaussian_blur`、`run_gaussian_blur_4c`、`run_interpolate_bilinear`（既有 `OracleError::{BadInput, Chain}` 词汇）；`oracle_abi.h` 声明；`build.rs` 注册 glue + TU + 7 个 `.inc`（rerun 守卫同批）。
- `README.md` 与 `upstream/MANIFEST.md` 各增 B7-1 节（含"清单 235 → 242"与 bilinear 复用注明）。

### 1.4 管线 `TILING` 门（`crates/lightamer-pipeline`）

- `render.rs` 决策点（约 486-521 行）：`node.module.desc().flags` 不含 `ModuleFlags::TILING`（`None` 或无该位）→ 恒 `TilingDecision::NoTiling`，不进 `decide`；`convert` 的 `+1` 系数只留在带标志分支。注释载明上游链（`imageop.c:2542-2544` → `pixelpipe_hb.c:1496-1501` `_piece_may_tile`）与两处无对应物（细节蒙版项；`commit_params` 按模式关分块归模块内整幅门）。
- `fakes.rs`：`desc()` 经新 `desc_with_flags(id, flags)` 带上 `Some(ModuleFlags::TILING)`（既有分块测试照旧分块）；`FakeMem::without_tiling()` 去标志供新门。新测试两法：`module_without_tiling_flag_never_tiles`（64×64 + factor 8 + 预算 200_000 → 整幅 1 次 `process`，输出逐位 = 输入，trace `process_calls == 1` 未命中）与 `module_with_tiling_flag_tiles_as_before`（同条件带标志 → 3×3 网格 9 次调用，trace `process_calls == 9`，证明门是唯一变化）。
- `stream.rs`/`spill.rs` 零改动：pipeline lib 145/0/4 全绿，无测试靠"无标志假模块被分块"讲机制（`desc()` 统一带标志后既有分块行为逐位不变）。
- `docs/PIPELINE.md` 分块决策节补前提段（中文）。

### 1.5 许可证与文档

- `docs/LICENSE-AUDIT.md` §26、`NOTICE` B7-1 段：纯追加（0 deletions）。`Cargo.lock` 零变化（本批无 Cargo.toml 改动；包集合与版本零变化，由 `git diff --stat Cargo.lock` 空证实）。
- `crates/lightamer-raster/README.md`：`gaussian` 与 `interpolate_bilinear` 条目。

## 2. 对照门数值表（全逐位零差）

门配置：`gaussian_oracle`（9 test）+ `bilinear_oracle`（2 test），常跑非 ignore；`compare_planes` 计 `max_abs`，另逐值 `to_bits` 断言。

| 门 | 组数 | 逐位 | worst `max_abs` |
|---|---|---|---|
| 系数（8 sigma × 3 阶） | 24 | 是 | 0.0 |
| 通用 blur（4 通道 × 7 尺寸 × 5 sigma × 3 阶 × 4 钳位 × 6 输入） | 10080 | 是 | 0.0 |
| `blur_4c`（7 尺寸 × 5 sigma × 3 阶 × 5 钳位 × 6 输入） | 3150 | 是 | 0.0 |
| 就地（3 尺寸 × 2 通道 × 2 sigma × 2 阶） | 24 | 是 | 0.0 |
| 线程数 1/2/8/默认 | 4 路 | 彼此逐位 | — |
| 错误腿（gaussian 11 形 + bilinear 5 形） | 16 断言 | 类型化零 panic | — |
| 双线性（11 尺寸对 × 3 通道） | 33 | 是 | 0.0 |
| **合计像素/系数门** | **13311** | 全逐位 | **0.0** |

- 钳位覆盖：无钳（±`FLT_MAX`）、单位、`[0.5,1.5,2.5,10]/[-2,-0.25,0,0.1]` 不对称、B7-2 对 `(10, 0.1)`；4c 另加 B7-3 两对（manifold `{FLT_MAX×4}/{-FLT_MAX×3,0}`、artifact 全零 min）。输入覆盖：斜坡、中心/边/角冲激、全负、常数。尺寸含 `1×1/1×7/7×1/257×131/320×200`。
- `interpolation` 既有 56 组门原样全绿（`resample` 族零触）。

## 3. 标志位审计表（`TILING` vs `ALLOW_TILING`）

上游 `flags()` 实读（`0217b5f1d5:src/iop/<m>.c`）vs 我方 `DESC.flags`（`file:line`）：

| 模块 | 上游 `ALLOW_TILING`（行） | 我方 `TILING`（`file:line`） | 一致 |
|---|---|---|---|
| rawprepare | 有（`src/iop/rawprepare.c:109-113`） | 有（`iop-raw/.../rawprepare/mod.rs:95`） | ✓ |
| temperature | 有（`src/iop/temperature.c:290-293`） | 有（`iop-color/.../temperature/mod.rs:123`） | ✓ |
| colorin | 有（`src/iop/colorin.c:164-167`） | 有（`iop-color/.../colorin/mod.rs:145`） | ✓ |
| colorout | 有（`src/iop/colorout.c:124-127`） | 有（`iop-color/.../colorout/mod.rs:102`） | ✓ |
| highlights | 有（`src/iop/highlights.c:187-190`） | 有（`iop-display/.../highlights/mod.rs:141`） | ✓ |
| finalscale | 有（`src/iop/finalscale.c:40-45`） | 有（`iop-display/.../finalscale/mod.rs:85-90`） | ✓ |
| overexposed | 有（`src/iop/overexposed.c:86-89`） | 有（`iop-display/.../overexposed/mod.rs:107-112`） | ✓ |
| hotpixels | 无（`src/iop/hotpixels.c:91-94`） | 无（`iop-raw/.../hotpixels/mod.rs:66`，`BLEND`） | ✓ |
| demosaic | 无（`src/iop/demosaic.c:373-376`） | 无（`iop-raw/.../demosaic/mod.rs:121`，`NONE`） | ✓ |
| gamma | 无（`src/iop/gamma.c:50-53`） | 无（`iop-display/.../gamma/mod.rs:67`，`HIDDEN`） | ✓ |
| dither | 无（`src/iop/dither.c:132-135`） | 无（`iop-display/.../dither/mod.rs:83`，`BLEND`） | ✓ |
| cacorrect（桩，B7-2） | 无（`src/iop/cacorrect.c:102-105`） | 桩 `flags: None`（未动） | N/A |
| cacorrectrgb（桩，B7-3） | 无（`src/iop/cacorrectrgb.c:185-188`） | 桩 `flags: None`（未动） | N/A |

结论：11 个已实现模块两侧全一致，零需修；塔台预检（带=7/不带=4）复核属实。其余 `geom/color` 桩均为 `flags: None`（未实现模块不在审计口径，`None` 即不分块属安全默认）。

## 4. 管线门的行为影响

- 不带标志的已实现模块（`gamma`、`dither`、`hotpixels`、`demosaic`）从此预算吃紧也不分块，与上游一致；本批前规划器可能切它们（`decide` 纯按预算）。
## 5. 全套校验（真实命令与结果）

- `Scripts/machine-guard.sh`：`GUARD PASS (heavy=0 free=60% …)`（开工时）。
- `cargo build --workspace --all-targets`：通过（10m20s）。
- `Scripts/rust-test.sh`（= fmt + 严格 clippy + workspace 全测）：全绿。`rust-test: tests total passed=1106`（基线 1093；+13 = gaussian 9 + bilinear 2 + 管线门 2；demosaic 测试改名不增数）。首轮 1 失败是本批门生效的直接证据：`demosaic_tiling_stream::demosaic_tiled_matches_whole_frame_bitwise` 断言小预算切块（demosaic 无 `TILING`，门生效后恒整幅），已按新语义改写为 `demosaic_small_budget_stays_whole_frame_bitwise`（§4 行为变化），第二轮全绿。严格 clippy（`-D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented`）：通过（中途修 `similar_names` 7 处 + `manual_range_patterns`/`uninlined_format_args`/`cast_possible_wrap` 各 1-2 处，见下）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：通过。
- `cargo fmt --all --check`：通过（中途 3 处自动格式化：oracle 包装换行 + render 测试换行）。
- `cargo xtask layers`：`OK: 30 crates, no layering violations`。
- `cargo xtask check-order-sync --upstream $REF`：`OK (97 modules, fixture …)`。
- `cargo xtask check-no-iop-names`：`OK (97 names, 4 roots clean)`。
- `cargo deny check`：`advisories ok, bans ok, licenses ok, sources ok`。
- 逐模块 `extract.sh <mod> --check`：rawprepare 15 / hotpixels 12 / temperature 28 / highlights 42 / demosaic 23 / colorout 18 / gamma 3 / colorin 44 / interpolation 14 / finalscale 9 / dither 13 / overexposed 14 / gaussian 7，全部 OK；`--pincheck`：`PINCHECK OK: all dt fragments at 0217b5f1d5`（总数 242）。
- 演示 7/7 PASS：`rust-render-demo`、`rust-stream-demo`、`rust-budget`、`rust-session-demo`、`rust-history-demo`、`rust-b6-display-demo`、`rust-discovery-probe`（Full 预算下输出无变化，与 §4 预期一致）。
- `Scripts/check-licenses.sh`：不存在（`ls Scripts/` 无此文件）；`Scripts/rust-test.sh` 已跑（上）。
- `git diff --stat Cargo.lock`：空（零变化）；NOTICE +13/0、LICENSE-AUDIT +8/0（纯追加）。

## 6. 偏差（任务书预判 vs 实读源码）

1. **sigma ≤ 0 上游行为**：任务书问"若上游会算出 NaN/Inf"。实读：`alpha = 1.695/sigma`（`:40`），sigma=0 → `alpha=inf` → `ema=0` → ZERO 阶 `k = 1/(1-0)=1` 可算但 ONE/TWO 阶含 `1/(alpha·ema)` 形得 NaN；负 sigma 得有限但无意义系数。我方 `BadSigma` 类型化拒绝，注释载明行号。
2. **就地调用点**：`cacorrect.c:1178-1179` 确有 `dt_gaussian_blur(red, redfactor, redfactor)` / blue 就地；`cacorrectrgb.c` CPU 六处全分离（`:282,324-325,348,485-486,605`），OpenCL 三处同缓冲但非本批口径。故 `blur` 取分离签名 + 另立 `blur_in_place`（`&mut` 分相借用），而非指针式可选别名。
3. **暂存布局**：任务书未定。我方列主序（`vertical` 按列切块、`horizontal` 按行切输出，零 `unsafe`）；上游行主序。像素等价由门全逐位证实。
4. **`blur_4c` 实现**：任务书未定。C 两体同递推，我方 `blur_4c` = 通道检查 + 通用两 pass；3150 组对 `dt_gaussian_blur_4c` 逐位证实等价。
5. **抽取清单 7 行非 5 行**：任务书建议 5 片段；实读编译依赖需另加 `gaussian_types`（`dt_gaussian_t`/枚举/声明，`gaussian.h:24-29,32-40,42-43,52-56`）与 `gaussian_clampf`（`math.h:83`），共 7 行，242 总数。
6. **`cacorrectrgb` 钳位有两对**：任务书预告 manifold 对；实读另有 artifact 对（`cacorrectrgb.c:602-603`，`min={0,0,0,0}`），门已覆盖。
7. **`_piece_may_tile` 调用点**：任务书列 `:3231`；实读 `:3231` 是 OpenCL 腿的 `piece->process_tiling_ready` 直读，`_piece_may_tile` 真调用点在 `:1876`（CPU 拟合失败分块）与 `:2810`（`may_tile` 变量）。注释引用以实读为准（`1496-1501` 定义 + `1876/2810` 调用；自审 M2 纠正，原写 1496-1500 漏闭合 `}` 行）。
8. **行号漂移**：`fast_guided_filter.h:91-150`、`gaussian.c` 各段起止与任务书一致（`dt_gaussian_free` 实为 `:541-548`，任务书"约 541-549"差一行，清单按实读 `541-548`）。

## 7. 挂账

- B7-2 `cacorrect`（1 通道 `blur`：`max {10}`/`min {0.1}`/sigma 30/阶 0 + 就地）、B7-3 `cacorrectrgb`（4 通道 `blur_4c`：manifold/artifact 两钳位对）：API 已就绪，本批零改两桩。
- highlights 私有 9×9 快速模糊（`segments.rs::fast_blur_1ch` + `highlights_gauss.inc`）与 IIR 高斯的并入：后续挂账，本批原样未动（含 extract 清单行）。
- `ModuleFlags::TILING_FULL_ROI` 的 overlap-4 分支仍无对应（`tiling.rs` 既有注记，本批未动）。
- 自审 M3：双线性尺寸核 checked 化（`interpolation.rs` + oracle 包装）+ `SizeOverflow` 变体；gamma mod.rs 头注 `flags()` 行号笔误（写 52-57，实 50-53）：非本波引入，下批顺手。

## 8. 风险

- `is_some_and` 要求 `Option<ModuleFlags>` 为 `Copy`（已是 `#[derive(Clone, Copy)]`，编译证实）；`None`（桩/未填）即不分块，与"默认安全"一致。
- 列主序暂存与上游行主序的内存访问模式不同（缓存局部性），但 61 MP 下仍是线性扫描两遍，无性能门要求；真有 perf 回归时再测。
- 大 sigma（如 500.0 系数门）系数含 `ema≈1` 的相消，上游与我方同式同阶故逐位一致；更极端的 sigma 未测（B7 用 30 以内）。

## 9. 自审处置

自审结论头：`FAIL / 1 error + 3 minor`（`.work/gsd/phases/rust-core/waves/B71-review.log`，原文未改）。逐条处置：

- **E1（error，超长输出缓冲越界，已修）**：`horizontal`（`gaussian.rs`）与 `interpolate_bilinear` 的行循环漏 `.take(height)`，超长输出会 panic/写越界。自审属实——既有惯用法（`interpolation.rs:426-427/462-463`）就是 `.take()`，本批漏抄。修复：两处各加一词 `.take()`（`gaussian.rs:489`、interpolation 双线性 `:792`），并补回归门 `oversized_buffers_leave_the_tail_untouched`（gaussian：extra 1/整行两档，前 need 逐位 + 尾部 `0xDEAD_BEEF` 零触碰）与 `oversized_output_leaves_the_tail_untouched`（bilinear 同式）。重跑：`cargo test -p lightamer-raster` 全绿（20+3+10+6，新增 2 法在内）、严格 clippy 三包绿、fmt 绿。`blur_in_place` 同缝随 `horizontal` 修复覆盖。
- **M1（minor，NOTICE 措辞，已修）**：`gaussian_types.inc` 是 4 个函数声明（init + blur/blur4c/free），非 "five"。NOTICE 改 "five"→"four"（LICENSE-AUDIT §26 未写该数，不受影响）。
- **M2（minor，行号差一行，已修）**：`_piece_may_tile` 定义跨 `1496-1501`（1501 为闭合 `}`）。三处同步：`render.rs:487` 注释、PIPELINE.md 前提段、本报告 §1.4/§6.7。
- **M3（minor，挂账）**：双线性尺寸核用非检查 u64 乘法（`u32::MAX` 级 debug 下 panic）。自审建议挂账 checked + `SizeOverflow` 变体；采纳挂账（`interpolation.rs:772,779` + oracle 包装同式），见 §7 新增行。实际不可达（无此大缓冲；上游 C 同式亦溢出）。
- 自审附带（gamma mod.rs 头注 `flags() :52-57` 旧批笔误，实 50-53）：非本波引入，不碰（§7 挂账行注明）。

## 10. 验收清单

- [x] `gaussian` 系数/像素/就地/线程数/错误腿全绿且逐位（含 E1 超长缓冲回归门）
- [x] 双线性 33 组逐位 + 错误腿类型化 + 既有 56 组不动（含 E1 超长缓冲回归门）
- [x] oracle `gaussian --check` 7/7 + 全模块 `--check` + `--pincheck`
- [x] 管线两新门绿 + `stream`/`spill` 未动 + pipeline 全绿
- [x] 标志位 11 模块审计全一致
- [x] `cargo test --workspace` 全绿（1106 passed，基线 1093；E1 修复后 raster 定向重跑绿，全量数以修复前 rust-test.sh 轮为准 + 2 新增门）
- [x] clippy/doc/fmt/layers/order-sync/no-iop-names/deny 全绿（E1 修复后三包 clippy + fmt 重跑绿）
- [x] 演示脚本无回归（7/7 PASS）
- [x] 自审 error 清零 + 报告/日志双提交（无 push）
