# B6-1 报告：`ModuleFlags` 补位 + 公共缩放引擎 + `finalscale` + `dither` + C 对照架

- 日期：2026-12-03
- lane：B6-1（B6 尾段三件前半批；`overexposed` 与 engine 命令面归 B6-2，本批未动）
- 开工 HEAD：`15b1d8fe`（B5 收口）
- 上游基线：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（只读 `git show`，未 checkout/修改 refs worktree）
- 全程：产品纯 Rust；C 只进 `crates/lightamer-oracle`；零新增外部 Cargo 依赖；未碰用户照片库与凭据；未开 GUI；未 `git push`。

## 1. 交付清单

### 1.1 `lightamer-iop-traits`（`crates/lightamer-iop-traits/src/{lib.rs,state.rs}`）

- `ModuleFlags` 追加 `NO_HISTORY_STACK = 1 << 5`（`IOP_FLAGS_NO_HISTORY_STACK`，`src/develop/imageop.h:97`）、`TILING_FULL_ROI = 1 << 6`（`IOP_FLAGS_TILING_FULL_ROI`，`:94`）；既有 5 位不动；单测钉死位值与 `union` 全集 `0b111_1111`。
- `PipeState` 追加 `output_levels: OutputLevels`（`channels: OutputChannels::{Rgb,Gray}` + `precision: OutputPrecision::{Int8,Int10,Int12,Int16,Bw,Int32,Float}`，对 `dt_imageio_levels_t`，`src/imageio/imageio_common.h:43-58`）；默认 `Rgb + Int8`，与 `pixelpipe_hb.c:306` 的 `pipe->levels = IMAGEIO_RGB | IMAGEIO_INT8` 一致（注释标行号）；`from_image` 初始化，保持 `Clone + Debug + PartialEq`，`size_of <= 200` 仍过。

### 1.2 公共缩放引擎（`crates/lightamer-raster/src/interpolation.rs`，新，~810 行）

- `InterpolatorKind::{Bilinear,Bicubic,Lanczos2,Lanczos3}`，默认 `Lanczos3`（与 `darktableconfig.xml.in` 的 `pixel_interpolator` 默认一致），`name`/`from_name` 对四内部名。
- 忠实转写 `0217b5f1d5:src/common/interpolation.c` CPU 标量路径：`_maketaps_bilinear`、Catmull-Rom `-0.5` 的 `_maketaps_bicubic`、含 `dt_vector_sin` 近似正弦的 `_maketaps_lanczos`、`_clip`（`BORDER_REPLICATE`）、`_compute_upsampling_kernel`、`_compute_downsampling_kernel`、`_prepare_resampling_plan`、`_resample`（水平/垂直分离核、逐行 `rayon` 并行、2 的幂垂直归约树、1:1 拷贝快路径）。无 FMA（不用 `mul_add`，与 oracle 的 `-ffp-contract=off` 对齐）。
- 公开 API：`resample`（`xshift = max(0, roi_out.x)`）、`resample_roi`（零化偏移，export）、`resample_tile`（`roi_out.x - roi_in.x * scale`，与 `dt_interpolation_resample_tile` 同式）、`compute_pixel4c`（`BORDER_MIRROR` 单步镜像 + 越界读零，供 B7/B8）。
- 手写 `InterpolationError::{EmptyRoi,InputTooSmall,OutputTooSmall}`（u64 算长度，永不 panic）；crate 保持 `#![deny(indexing_slicing, unwrap_used, ...)]`，文件头局部 `allow` 并注因。
- 自测：名往返、1:1 拷贝逐字节、空 ROI/短缓冲 typed 拒绝、1 线程 vs 8 线程逐位相等、pixel4c 越界读零。

### 1.3 `finalscale`（`crates/lightamer-iop-display/src/modules/finalscale/mod.rs`，stub → 实现）

- `DESC.order` 保持 `(69.4, 88)/(69.5, 88)`；`group = Base`（`BASIC|TECHNICAL` 首 tab）；`flags = TILING|HIDDEN|NO_HISTORY_STACK|TILING_FULL_ROI`；`Rgb → Rgb`；params `interpolator: Enum`（默认 `lanczos3`）+ `dummy: Int`。
- `commit`：存 `buf_in`（image 尺寸）、`interpolator`、`exporting = (kind == Export)`、`active = exporting`（`commit_params` 的 export 谓词；image-final/gui-fullpipe 无对应，注释说明）。
- `roi_in`：转写 `finalscale.c:103-145`（`x /= scale` 截断、`width = max(16, min(ceil(out/scale), buf_in))`、`scale = 1.0`）+ tiling 远边扩展（无条件应用，全图 ROI 时 no-op）；`< 16px` 输入帧钳制到帧（偏离见 §5）。
- `tiling`：`factor = 1 + ioratio + (ratio != 1 ? 0.5 : 0)`（`f32` 除法与 C 逐位一致）、`maxbuf = 1`、`overhead = 0`、`overlap = 4`、`align = 1`；空输入因子 2.0（沿 `TilingReq::default_for` 前例，不取 C 的 `inf`）。
- `process`：export 调 `resample_roi`，其余调 `resample`；inactive + 恒等几何 + `scale == 1.0` 走直通拷贝；松 stride gather/scatter（行拷贝无逐像素热循环）。

### 1.4 管线 `backward_check` 尺度分支（`crates/lightamer-pipeline/src/chain.rs`）

- 尺度变化节点（`geo.input.scale != geo.output.scale` 按位比）走窄分支：`roi_out(have_in)` 须几何直通（`x/y/w/h` 不失真）+ `roi_in(geo.output)` 须还原 `geo.input`，然后推进到 `geo.output`；同尺度节点保持原严格 `output == geo.output` 断言。
- `chain.rs` 单测：`FakeFinal`（耗 scale + 恒等 `roi_out`）在 0.5/1.5 下通过；带偏移 `roi_out` 的同构 fake 仍 `Roundtrip` 拒绝。
- 真实 `Pipe::render` 集成测试（`crates/lightamer-pipeline/tests/finalscale_render.rs`，新）：`[gamma?, finalscale?]`——模块 id 从 `MODULES` 描述符按 order 查出（`check-no-iop-names` 禁 core 源码出现模块名字面量），0.5 缩小产 32×24、1.5 放大产 96×72、1.0 恒等 RGB 逐位（alpha 恒 1 为 gamma 行为）。

### 1.5 `dither`（`crates/lightamer-iop-display/src/modules/dither/mod.rs`，stub → 实现）

- `DESC.order` 保持 `(75.0, 93)` 双份；`group = Correction`；`flags = BLEND`（绝无 `TILING`）；`Rgb → Rgb`；params `dither_type: Enum`（18 变体全覆盖，默认 `fsauto`）+ `damping: Float`（`-200.0..=0.0`，默认 `-100.0`）。
- Random：逐像素种子 TEA（8 轮 wrapping 算术）+ `tpdf` + `2^(damping/10)` + `CLIP`，`rayon` 逐行，线程数无关逐位相等。
- Floyd-Steinberg：`_get_dither_parameters` 全十模式 + `bds`（export 恒 1，否则 `l1²`；`iscale` 读 1.0）+ 灰度权重 + 7/3/5/1 扩散权重；`FSAUTO` 读 `state.output_levels` 与 kind（`Float`/`Int32`/`Preview`/`Thumbnail` → `graymode = -1` 透传 + `clipnan`）；恒跑慢臂（`fast_mode` 无 kind 对应，注释说明）；全帧串行 tight scratch。
- Posterize：`poster2..8` 逐像素 `_quantize`，并行。
- 单测：描述符/damping 校验、random 跨线程逐位 + damping 可闻性、posterize 格点、`FSAUTO` 参数表全行、小图免扩散臂、透传 `clipnan`（NaN→0.5）。

### 1.6 C 对照架（`crates/lightamer-oracle`，测试专用）

- `tools/extract.sh` 新增 `interpolation`（14 段）、`finalscale`（9 段）、`dither`（13 段）三模块，清单 185 → **221** 行；`--check` 三模块 14/9/13 全 `OK`，`--pincheck` 全 `0217b5f1d5` 通过；`upstream/MANIFEST.md` 补三节。
- `csrc/finalscale_tu.c`（新）：编入 interpolation 全 CPU 路径 + `clip_zoom` + finalscale（types/gui/factor/roi/process/commit/pipe）；tiling 回调从逐字 `_tiling_factor` 按原文七赋值重放；`dt_interpolator[]` 直接索引（`dt_interpolation_new` 选不出 L2/L3——`USERPREF=2`/`USERPREF_WARP=3` 与之同值，见 §5）；pixel4c 步长按 floats 传（`overlay.c:699`）。
- `csrc/dither_tu.c`（新）：编入 tea + dither 全 CPU 路径 + `oracle_dither_run` 直调（commit + process，显式 levels/kind/scale/FAST）。
- `csrc/chain.c`：新增 `dither` 表行 + `oracle_run_display`（levels + FAST；旧 `run_impl` 委托零值）；每轮置 `darktable.develop` 指向本 dev（收尾复 NULL）。
- `stubs/dt_shim.h` + `stubs/stubs.c`：新增 `M_PI_F`、`G_BEGIN/END_DECLS`、`dt_get_times`/`dt_show_times_f`（静默）、`dt_round_size` 声明（定义复用 highlights TU 的逐字版——初版重复定义已退役）、`pipe->tiling`、`pipe->levels`、`dev->late_scaling`、`darktable.develop`、per-call 插值偏好；退役旧 abort 的 `dt_iop_clip_and_zoom_roi` stub（逐字版上位）。
- `src/lib.rs`：`oracle_run_display` + resample/pixel4c/dither/finalscale 直调 FFI、`run_resample`/`run_pixel4c`/`run_dither`/`finalscale_roi_in`/`finalscale_process`/`finalscale_tiling`/`run_display_stage`/`finalscale_blob`/`dither_blob` 安全封装、`INTERP_*`/`IMAGEIO_*`/`DITHER_*`/`RESAMPLE_*` 常量、`DITHER`/`FINALSCALE` 表名。

## 2. 对照门实测数值（全逐位零差）

门配置：`interpolation_oracle`（6 test，56 组 `_GATE = 1e-5`）、`finalscale_oracle`（4 test，几何/tiling 逐字段 + 像素 13 组逐位）、`dither_oracle`（5 test，77 组逐位/1e-5）。

- **interpolation**：56/56 `max_abs = 0.0`（bilinear/bicubic/lanczos2/lanczos3 × 128×96→64×48 缩小 × plain/roi/tile × 131×97→53×39 非整数比 × 48×36→110×83 放大 × plain-shift × tile 偏移 × pixel4c 7 点 interior/apron/far）。
- **finalscale**：roi 8 组逐字段相等（含 tiling on/off、边界 tile）；tiling 4 组逐字段相等；像素 13 组 `max_abs = 0.0`（export/roi 缩小 ×4 滤波器、upscale ×4 滤波器、full-shift ×4 滤波器、tile-dispatch 一致性）。
- **dither**：random 8 组 0 ulps（damping −200/−100/−40/0 × 64×48/131×97）；FS 九模式 ×（export 1.0/export 0.5/Full 0.7）× 两尺寸 54 组 `max_abs = 0.0`；FSAUTO 7 组 `max_abs = 0.0`（8/16-bit RGB、8-bit gray、float 透传、preview/thumb/full）；posterize 7 组 0 ulps；chain-vs-direct 0 ulps。
- NaN 口径：`check_bitwise` 视双边 NaN 为相等（C 与 Rust 经不同路径写出不同 quiet-NaN payload，值语义同为 NaN）；除此外零 1-ulp 差——无 FMA 残留。

## 3. 全套校验（真实命令与结果）

- `cargo build --workspace --all-targets`：通过（初版 2 条测试未用 import 警告已清）。
- `cargo test --workspace`：全绿，两次运行零 `FAILED`（含新增 6 + 4 + 5 oracle 门、3 集成、`chain` 26、`raster` 19、`display` 48、`oracle` 29）。
- `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets -- -D warnings -D clippy::perf`：通过（修 `similar_names` C 镜像名、`needless_range_loop` 移植循环、`cast_*` 测试收窄、`let-else` 分号、`too_many_lines` FS 串行臂、`if_not_else` tiling 因子）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：通过。
- `cargo fmt --all --check`：通过；`rustfmt --edition 2024 --check` 对 `finalscale/mod.rs`、`dither/mod.rs`：通过。
- `cargo xtask layers`：`OK: 30 crates, no layering violations`（raster +geom/rayon、display +geom/raster、pipeline +display-dev 均为向下/dev 边）。
- `cargo xtask check-order-sync --upstream $REF`：`OK (97 modules, fixture …)`。
- `cargo xtask check-no-iop-names`：初版 8 命中（pipeline 集成测试字面量）→ 改按 order 查表后 `OK (97 names, 4 roots clean)`。
- `cargo deny check`：`advisories ok, bans ok, licenses ok, sources ok`。
- `extract.sh {interpolation,finalscale,dither} --check`：全 `OK`；`--pincheck`：`PINCHECK OK`。
- `Scripts/rust-test.sh`：通过（初轮 1070；自审处置后终轮 1071，+1 为 M8 零填单测）。
- `Cargo.lock`：仅工作区内部边（raster +geom/rayon/oracle-dev/testkit-dev、display +geom/raster、pipeline +iop-display-dev），包集合与版本零变化。

## 4. 文档同步

- `crates/lightamer-oracle/README.md`：补 `## B6-1 additions`（两 TU、display runner、新 stub 面、退役 stub）。
- `crates/lightamer-oracle/upstream/MANIFEST.md`：补 `interpolation`/`finalscale`/`dither` 三节（含未抽取清单）。
- `docs/LICENSE-AUDIT.md`：纯追加 `§24`（转写范围、34 片段、依赖、验证）。
- `NOTICE`：纯追加 `B6-1 additions` 段。

## 5. 偏差（任务书预判 vs 实读源码）

1. **finalscale 全文 270 行 → 实际 270 行但行号漂移**：`commit_params` 在 `:231-239`（非任务书 `:236-243`）；`modify_roi_in` 含 tiling 远边扩展（`:131-143`）与任务书引用一致，另有 gui-fullpipe 分支（canvas/image 管不管）按偏差 3 处理。
2. **任务书称 `dt_iop_clip_and_zoom_tile` 偏移公式待核实**：实读为 `roi_out->x - roi_in->x * scale`（`interpolation.c:1216-1217`），已按原文实现并经 tile 门逐位验证。
3. **gui-fullpipe 分支**：本管线无 canvas/image 管，`modify_roi_in` 不转该分支（Rust 注释 + oracle 以零值 dev 跑通原文谓词，门覆盖非 gui 路径）。
4. **tiling 远边扩展**：Rust 无条件应用（全图 ROI 时数学 no-op）；oracle 门同时覆盖 `tiling = false/true`，逐字段相等。
5. **sub-16px 帧**：上游 `MAX(16, …)` 在小帧上会越界；Rust 钳制到帧（注释标偏离）。门未覆盖该偏离（上游无此输入），属有意行为差。
6. **`fast_mode` 恒 FALSE**：`FAST` 管位无 `PipeKind` 对应；Rust 恒跑慢臂。oracle 保留 `fast` 参数但门全跑 `false`，与产品一致。
7. **`dt_interpolation_new` 选不出 LANCZOS2/3**：上游 enum 里 `USERPREF=2`、`USERPREF_WARP=3` 与之同值，`new(2/3)` 走偏好查找回落 bilinear。初版门 lanczos3 系统性偏即此因；C 直调入口改直接索引 `dt_interpolator[]` 后 56 组逐位归零。`finalscale_process` 的 USERPREF 路径仍经 `new()`（偏好 per-call 钉死，门传入匹配名，一致）。
8. **pixel4c 步长按 floats**：头文件注释称 bytes，`overlay.c:699` 明示 floats；TU 按 floats 传后 28 组逐位归零。
9. **`dt_round_size`/`nontemporal_copy` 重复定义退役**：初版两片段分别与 highlights TU 逐字定义（IDENTICAL diff）、shim 字节等价版链接冲突；退役复用既有。
10. **`clip_zoom.inc`/`tea.inc` manifest 遗漏（自审 M1）**：两 `.inc` 在盘但初版 `extract.sh` 无 manifest 行，`--check` 未覆盖；已补回（清单 219 → 221），三模块 14/9/13 全 OK。
11. **`check-no-iop-names`**：pipeline 集成测试初版含 8 模块名字面量命中；改从 `MODULES` 按 order 查 id 后通过（测试注释说明）。
12. **clippy `unnecessary_semicolon` 对 let-else 误报**：按其建议删分号即编译错（`expected ;`）；恢复分号后该 lint 不再触发（clippy 版本行为），属工具侧抖动，无代码影响。

## 6. 风险与遗留

- `finalscale` 在非 export 管的 `active=false` + 显式缩放请求会重采样（上游此几何不可达，属死臂选择；B6-2 渲染接入若改 `active` 语义需重审此臂）。
- `compute_pixel4c` 对窄于核宽的图做 trailing clamp（C 为越界读；正常尺寸逐位一致，见门）。
- `output_levels` 目前仅 dither commit 读取；B6-2 `overexposed` 与 export 装配若需写该字段，走 `PipeState` 同字段。
- `run_display_stage`/`finalscale_blob` 暂仅 chain 一致性测试使用；`oracle_finalscale_*` 直调门覆盖产品几何/像素全路径。

## 7. 验收清单

- [x] `ModuleFlags` 两位 + 单测；`OutputLevels` + `PipeState` 字段 + 默认 RGB/8-bit（`pixelpipe_hb.c:306`）
- [x] `lightamer-raster::interpolation` 四滤波器 + `resample`/`resample_roi`/`resample_tile`/`compute_pixel4c` + typed 错误 + 线程无关确定性单测
- [x] `finalscale` DESC/commit/roi_in/tiling/process + `backward_check` 尺度分支 + 真实 `Pipe::render` 缩放集成测试（0.5/1.5/1.0）
- [x] `dither` DESC/commit + random/FS/posterize 三路径 + `FSAUTO` levels/kind + 单测全覆盖
- [x] oracle：extract 三模块 + 两 TU + chain 行 + ABI + Rust 封装 + 三对照门（146 组全逐位零差：56 + 13 + 77）
- [x] 文档四件（README/MANIFEST/LICENSE-AUDIT/NOTICE）同步
- [x] 全套校验 10 项全绿（build/test/clippy/doc/fmt/layers/order-sync/no-names/deny/extract/rust-test.sh）
- [x] 自审（`B61-review.log`：`PASS / 0 error + 9 minor`）与处置（见 §8）

## 8. 自审处置（`B61-review.log` 原文不改，逐条处置如下）

- **M1（manifest 遗漏 `clip_zoom.inc`/`tea.inc`）**：属实，已修——补 2 行 manifest + guard 219 → 221；三模块 `--check` 14/9/13 全 OK、`--pincheck` 通过。报告 §1.6/§5.10 与 LICENSE §24 计数同步订正。
- **M2（报告计数误）**：属实，已修——interpolation 54 → 56、LICENSE 片段 34 → 36（括号实列）、dither 段 13 行（M1 补回后）；§5.10 误诊订正为 M1 遗漏。
- **M3（行号锚点漂移）**：属实，已修——`interpolation.rs` 14 处、`dither/mod.rs` 21 处、`finalscale/mod.rs` 9 处、`finalscale_tu.c` 2 处全部按 `0217b5f1d5` 实测行号订正（含 `CLIP` 引文改 `math.h:76`）；extract/MANIFEST 行号本就正确未动。
- **M4（shim `dt_round_size` 注释 stale）**：属实，已修——改指 highlights TU 的 `highlights_aligned.inc`。
- **M5（FS 门未真练 `bds`）**：属实，已修——门加 `Full × scale 0.7` 腿（36 → 54 组，全 `max_abs = 0.0`），`dither_parameters` 的 log2 注释收窄为"两拼写舍入一致 + 门覆盖精确/非精确 scale"。
- **M6（死臂未钉 + 非 export 非零原点无门）**：属实，已修——`finalscale_oracle` 加 `full-shift × 4` 滤波器组（产品 Full kind 非零原点对 oracle 非 export 臂，全逐位），死臂选择钉死。
- **M7（tile 组为 C-vs-C 未注）**：属实，已修——测试注释明示 C-vs-C + Rust tile 路径由 raster `tile-*` 门覆盖 + 管线不分块缩放。
- **M8（1:1 快路径 OOB panic）**：属实，已修——越帧原点改零填（与 C 的 0 字节 memcpy 等价），加单测 `unit_scale_past_the_frame_zero_fills_without_panic`；raster 自测 19 → 20，全 oracle 门重跑仍逐位。
- **M9（taps `.max(1)` 无注记）**：属实，已修——补两行偏离注记（上游恒 ≥1，钳制仅防 float 边）。
- 处置后重跑：`cargo test -p lightamer-raster`（lib 20 + oracle 6）、`cargo test -p lightamer-iop-display --test {dither,finalscale}_oracle`（5 + 4）、`extract.sh --check/--pincheck` 全绿；终轮 `cargo test --workspace`、`clippy -D warnings -D clippy::perf`、`cargo fmt --check`、`Scripts/rust-test.sh` 全绿（见 §3）。
