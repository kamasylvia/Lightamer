# UP3-3 报告：`flip` 按 `932be3daa` 重写（A-42，issue #51）

- 基线：`e9a4b555`（塔台核过）→ 代码两笔 `4ea23514`（对照架）+ `544d07d3`（产品/管线/测试），本报告一笔。
- 上游：`darktable 932be3daa:src/iop/flip.c`（704 行）；对照架原钉的五个 `flip` 片段全部清 `pending`。
- 墙钟：首个命令约 17:43，收工约 19:4x（含自审），在 150 分钟预算内。

## §0 摘要

1. 上游把 `flip` 改成「缩放一致的单轴镜像 + gather」：删 `get_corner`/`adjust_aabb`/`backtransform` 与
   `dt_imageio_flip_buffers`，新增 `_size`/`_mirror_axis`/`_axis`/`_mirror`/`_gather`；`_axis` 读
   `piece->buf_in`（不再是 `buf_out`），`_mirror` 读 `piece->processed_roi_out.scale`，`_gather` 对读越界
   复制边缘（`rin` 与 `rout` 不必同尺寸）。本批按此逐行重抽 + 转写。
2. 对照架：清单 479 → **478** 行；`flip_corners`/`flip_backtransform`/`flip_buffers` 删除，
   `flip_helpers`（168-290）与 `flip_distort_mask`（367-382）新增，distort/roi_in/process 换新范围；
   `--pincheck` 恢复**零 pending 严格闸**，输出 `PINCHECK OK: all dt fragments at 932be3daa`。
3. 接线：`PipeState` 加 `buf_in`（尺寸行的全帧输入锚），`render.rs`/`stream.rs` 在调用 `process` 前按节点写入；
   `RoiCtx` 加 `processed_scale`（默认 `1.0`，`with_scale` 链式覆盖）。`process` 签名零改动。
4. 产品：`flip/mod.rs` 按新上游重写（446 行），旧 helpers/`flip_buffers`/`rin == rout` 拒绝全部删除；
   `roi_in` 改读 `ctx.buf_in`；distort 在 `scale == 1.0` 时镜像轴为 `width - 1`（不再是 `width`）。
5. 验证：`flip_oracle` 8/8 逐位（含降采样/分块/`rin` 比 `rout` 窄一像素）；四道含 `flip` 的 22 MP 门全绿
   （max 1 LSB、`in_tol = 1.0`）；两道反向对照真红且还原后逐字节一致（`d107457e…`）；7 项静态门全 exit 0。
6. 锚点：塔台脚本 part 1 的 8 条去重锚点全部解释（见 §2.4）；part 2 的存量 stale 171 → 157，
   **本批新增 0 条**，修掉 14 条 `flip`（清单里不再有 `flip`）。`docs/LICENSE-AUDIT.md` 两条按历史行不改。

## §1 对照架 `flip` 更新与 `--pincheck` 零 pending 恢复

### 1.1 片段清单（`crates/lightamer-oracle/tools/extract.sh` 的 `flip` case）

| 片段 | 上游路径 | 范围 | 变化 |
|---|---|---|---|
| `flip_types.inc` | `src/iop/flip.c` | 44-49 | 字节不变，换钉 |
| `flip_helpers.inc` | `src/iop/flip.c` | 168-290 | **新增**（`_size`/`_mirror_axis`/`_flip_axis_t`/`_axis`/`_mirror`/`_gather`） |
| `flip_distort.inc` | `src/iop/flip.c` | 292-365 | 重抽（旧 214-281） |
| `flip_distort_mask.inc` | `src/iop/flip.c` | 367-382 | **新增**（仅对照架：trait 无 mask 槽） |
| `flip_roi_out.inc` | `src/iop/flip.c` | 384-398 | 字节不变，换钉 |
| `flip_roi_in.inc` | `src/iop/flip.c` | 400-416 | 重抽（旧 315-350） |
| `flip_process.inc` | `src/iop/flip.c` | 420-435 | 重抽（旧 354-370） |
| `flip_commit.inc` | `src/iop/flip.c` | 483-498 | 字节不变，换钉 |
| `flip_pipe.inc` | `src/iop/flip.c` | 500-513 | 字节不变，换钉 |
| `flip_orientation.inc` | `src/common/image.h` | 139-155,644-647 | 字节不变，换钉 |
| ~~`flip_corners.inc`~~ | `src/iop/flip.c` | 56-69 | **删除**（上游删函数） |
| ~~`flip_backtransform.inc`~~ | `src/iop/flip.c` | 183-212 | **删除**（上游删函数） |
| ~~`flip_buffers.inc`~~ | `src/imageio/imageio.c` | 881-929 | **删除**（上游不再调用） |

全仓除 `flip_tu.c`/`build.rs`/`MANIFEST.md`/本报告外无别处依赖这三个旧片段（`git grep` 已核；旧引用随重写一并删除）。

### 1.2 `--pincheck` 恢复严格闸

- 删掉 UP3-2 的放行分支（`pending=UP3-3`、计数恰 5、`non-waiting` 文本），恢复「任何 `pending` 行或非
  `NEW_PIN` 行一律 FAIL」，成功文本 `PINCHECK OK: all dt fragments at 932be3daa`。
- 总行守卫 479 → 478（删 2 行、1 行改名并新增 1 行：`-2 -1 +2 = -1`，flip 由 11 行变 10 行）。
- 读数：`--pins` = `dt|932be3daa: 477` + `rs|0247e2382…: 1`（flip 10；旧钉 0 行）；`--pincheck` rc=0；
  29 个模块逐个 `--check` = **478 `OK` / 0 `DIFFERS` / 0 `SKIP`**；`extract.sh flip --check` 10 行全 OK。

### 1.3 `flip_tu.c` / `chain.c` / `dt_shim.h`（关键闸）

- **`piece.iscale = 1.0f`**：两个直接探针原先 `memset` 后 `iscale = 0`，新 `_mirror` 会走
  `iscale <= 0` 的 v1 蒙版迁移臂（`flip.c:236-242`）而不是真正镜像——现已显式置 1.0（`oracle_flip_roi`
  与 `oracle_flip_distort` 两处，注释写明原因）。
- `piece->processed_roi_out`：`dt_shim.h` 的 `dt_dev_pixelpipe_iop_t` 补 `processed_roi_in/out`
  （`pixelpipe_hb.h:103-104`），`oracle_flip_distort` 新签名带 `float processed_scale` 写入
  `processed_roi_out.scale`，让 `scale = 1.0 / 0.5 / 0.33333334 / 0.25` 都能逐位对。
- **新探针 `oracle_flip_process`**：链路口 `run_flip` 用 `modify_roi_out` 从 `rin` 推 `rout`，表达不了
  「降采样后 `rin` 比 `rout` 窄一像素」或任意转置对；新探针直接把显式 `(rin, rout)` 交给 verbatim
  `process`，`buf_in` 固定为全帧。Rust 侧新 `oracle::flip_process(…)`。
- `dev->full.pipe` + `dt_dev_distort_get_iop_pipe`：`dt_shim.h` 补 `dt_develop_t.full`（`develop.h:416`，
  pipe 指针 `:154`）与返回 `NULL` 的内联桩（声明 `develop.h:681`），使预览臂可编译但不可达（无预览管线）。
- `copy_pixel_nontemporal`/`dt_omploop_sfence` 仍走 shim 现有内联与空宏（UP3-2F 已把锚点指到
  `darktable.h:1112`/`darktable.h` 新段），本批未再改。
- **`chain.c`**：process 段不再用 `st->rin` 覆盖 `piece.buf_in`（以及 `buf_out`），保留几何段的全帧锚
  （上游 `dt_dev_pixelpipe_get_dimensions` `pixelpipe_hb.c:4072/4094`），实际区域改走
  `processed_roi_in/out`（`pixelpipe_hb.c:2592-2593`）。整帧链路上与原行为逐值相同（单测/22 MP 门实证）。
- `dt_shim.h` 补 `<float.h>`（`FLT_EPSILON`）；`buf_out` 注释的旧锚 `flip.c:412-412` 改指
  `flip.c:258` + `ashift.c` 读点；`flip_tu.c` 的旧锚 `flip.c:231/234/273/274` 改为 `flip.c:258-260`。

## §2 `PipeState`/`RoiCtx` 接线与 `flip/mod.rs` 重写对照

### 2.1 接线（签名零改动）

| 位置 | 变化 |
|---|---|
| `crates/lightamer-iop-traits/src/state.rs` | `PipeState` 加 `pub buf_in: Roi`；`from_image` 初始化为 `Roi::new(0, 0, w, h, 1.0)`（直调单测零改动）。`stays_stack_sized` 240 字节（原 220 + `Roi` 20 + 对齐）。 |
| `crates/lightamer-iop-traits/src/roi.rs` | `RoiCtx` 加 `pub processed_scale: f32`；`new` 填 `1.0`；`with_scale(mut self, …)`。全仓无 `RoiCtx { … }` 字面量（已核），既有调用零改。 |
| `crates/lightamer-pipeline/src/render.rs:664` | 节点循环里、`process` 分派前 `state.buf_in = to_wire(&dim.buf_in)`（`run_untiled`/`run_tiled` 共用）。 |
| `crates/lightamer-pipeline/src/stream.rs` | `PieceJob` 加 `dims: &[BufGeometry]`（构造点传 `plan.dims`）；节点循环里 `state.buf_in = to_wire(&dim.buf_in)`（`:1105`），越界给 typed 错误。 |
| `crates/lightamer-pipeline/src/chain.rs` | 零改动：`ChainSpace` 仍 `WireCtx::new`（`processed_scale = 1.0`，全分辨率面）。 |

### 2.2 `flip/mod.rs` 逐段对照（`flip.c` @ `932be3daa`）

| 上游 | Rust | 说明 |
|---|---|---|
| params `:44-49` | `FIELDS`/`FlipCommit` | 单 `orientation` 格；提交产物同旧。 |
| `_size` `:174-186` | `axis_size` | `roundf` → `f32::round`（同为 ties-away-from-zero）；`FLT_EPSILON` → `f32::EPSILON`；`(int)` 截断 → `as i32`；`MAX(1, …)` → `1.max(…)`。 |
| `_mirror_axis` `:187-191` | `mirror_axis` | `CLAMP(roundf(full*scale - 1), w-1, w)` → `i32::clamp(w - 1, w)`。 |
| `_flip_axis_t` `:196-199` | `FlipAxis` | 六字段同名同序（`b,s,lo,hi,len,w`），全 `i32`。 |
| `_axis` `:201-220` | `compute_axis` | `full` 读 `buf_in`；`o = (is_x != swap) ? roi_out->x : y`（用 `along_x` 局部）；`len/w/s/b/e/lo/hi` 同式。 |
| `_mirror` 主臂 `:258-260` | `mirror_axes` | `scale = processed_scale > 0 ? processed_scale : 1`；`mirror_axis(buf_in.w, scale) / scale`（`f32` 除法）。预览两臂不可达，未转写（见 §7）。 |
| `_gather` `:264-290` | `gather` | `x = CLAMP(ax.b - roi_in.x + ax.s*(swap?j:i), 0, iw-1)`；stride 取 plane 的 `stride()`；`copy_from_slice` 等价于 C 的 4 lane 复制。 |
| `distort_transform`/`backtransform` `:292-365` | 同名两法 | 镜像轴用 `mirror_axes`（`scale == 1.0` 时 = `width - 1`）；奇数点仍返回 `false`。 |
| `distort_mask` `:367-382` | 不转写 | trait 无 mask 槽（蒙版走点变换）；仅对照架携带。 |
| `modify_roi_out` `:384-398` | `roi_out` | SWAP 时交换 W/H；foreign commit 退化回 `rin`（既有纪律）。 |
| `modify_roi_in` `:400-416` | `roi_in` | 读 **`ctx.buf_in`**；返回 `Roi::new(ax.lo, ay.lo, ax.hi-ax.lo+1, ay.hi-ay.lo+1, rout.scale)`。 |
| `process` `:420-435` | `process` | `state.buf_in` 算两轴；校验 4 通道、正尺寸、平面 == ROI；**取消**「SWAP 必须转置一致 / `rin == rout`」拒绝（clamp 复制边缘即合法）。 |
| `commit_params` `:483-498` | `commit` | NULL → 图像方向（`image.h:644-648`）；缺省格 = NULL。 |
| `reload_defaults` `:552-582` | `image_defaults` | NULL + 自动启用（`resolved != NONE`）；DB legacy 迁移不转写。 |

### 2.3 模块头注的偏离登记

- 上游 NONE 时置 piece 不启用（`flip.c:496-497`），本管线无 enabled 位、节点恒处理 → **NONE 渲染为恒等**
  （gather 原地读同像素），文档写明。
- `_mirror` 的 `iscale <= 0`（v1 蒙版迁移）与 `iscale > 1`（预览管线）两臂本仓不可达：无预览管线，蒙版走
  全分辨率点变换，只转写主臂并注明。
- `distort_mask` 仅对照架（见上表）。

### 2.4 锚点（14 处旧钉）处理

| 位置 | 旧锚 | 处理 |
|---|---|---|
| `flip/mod.rs` 头注与各方法 | `44-49`, `86-95`, `56-69`, `183-212`, `214-247`, `249-281`, `299-313`, `315-350`, `354-370`, `410-425`, `423-424`, `479-486` | 全部按新钉原文重指：`44-49`、`:71-81`（flags/tags）、删除 `get_corner`/`adjust_aabb`/`backtransform` 三处（随代码删）、distort `292-328/330-365`、roi_out `384-398`、roi_in `400-416`、process `420-435`、commit `483-498`、NONE `496-497`、reload `552-582`。 |
| `flip_tu.c` | `231/234/273/274`（distort 读 `buf_in`） | 改 `flip.c:259-260`（`_mirror` 读 `buf_in`）+ `:258`（`processed_roi_out.scale`）。 |
| `mask_transform.rs` | `249-281`（`distort_backtransform`） | 改 `330-365`；平面镜像说明改指 `_gather` `264-290`。 |
| `dt_shim.h` | `412-412`（process 读 `roi_out->scale`） | 改 `258`（`_mirror` 读 `processed_roi_out.scale`），并补 `ashift.c` 的 `buf_out` 读点。 |

塔台原文比对（§附录）：part 1 去重 8 条，`2 SAME / 3 ENDS-SAME / 1 FIRST-SAME / 2 DIFF`，非 SAME 逐条解释：
- 3 条 `ENDS-SAME`：`distort_transform`、`distort_backtransform`、`modify_roi_in` 函数首尾行未变、函数体被上游重写；
- 1 条 `FIRST-SAME`：`reload_defaults`（首行同、尾部扩张）；
- `DIFF flip.c:63-69->187-191`：旧 `adjust_aabb` 被上游删除，我们的锚点按原文改指新文件里同位置的 `_mirror_axis`；
- `DIFF imageio.c:881-929 -> flip.c:264-290`：`dt_imageio_flip_buffers` 的职责被 `_gather` 取代（`mask_transform.rs` 的引用按原文改指）。

## §3 单元测试与 22 MP 基线门读数

### 3.1 单元测试（`CI=1` + `--locked`，全 rc=0）

| 命令 | 读数 |
|---|---|
| `cargo test -p lightamer-oracle --locked` | ok（lens 16 passed / 1 ignored；新增 `flip_process`/`processed_scale` 无回归） |
| `cargo test -p lightamer-iop-traits --locked` | 50 passed / 0 failed |
| `cargo test -p lightamer-iop-geom --locked` | 全绿；`--test flip_oracle` = **8 passed**（commit 映射、roi_out、roi_in 三帧 × 四缩放 × 八方向 × 三种 sub-ROI、distort 三帧 × 四缩放 × 八方向正反、process 八方向奇偶 5 帧 + 分块/降采样对、负测） |
| `cargo test -p lightamer-pipeline --locked` | 全绿；`--test mask_transform` = 3 passed（镜像轴 `WIDTH - 1`、链算术 `47.0 - x`、翻转后蒙版重放逐位） |
| `cargo test -p lightamer-engine --locked` | 3 passed / 1 ignored |
| `cargo test -p lightamer-cli --test flip_crop_chain --test dims_oracle --test geom_stream --locked` | 2 + 1 + 6 passed |

关键新增用例：`process_matches_oracle_for_tiles_and_downscaled_pairs`——65×48@0.5（`_size` 落 `w=32`、
`_mirror_axis` 取 `w`，`roi_in` 31 宽，`_gather` 首列读边缘）、63×47@1/3、63×47@0.25、64×48@1
子窗（非零 `x/y`、`buf_in` 大于 `rin`）与 SWAP 转置对，全部与 `oracle_flip_process` 逐位相等。

### 3.2 22 MP 基线门（release、单线程、按全名、逐门先过守卫；`in_tol` 为 16 位单位）

| 门 | 墙钟（测试） | 峰值 RSS | 读数 |
|---|---|---|---|
| `flip_crop_gate::flip_crop_22mp_matches_baseline` | 60.6 s（46.6 s） | 1,388,363,776 B ≈ 1.29 GiB | 5 个变体（flip1/flip5/crop/flip5-crop/flip5-crop-lens；lens 变体再跑一次逐字节相同）：mean ≤ 0.0025 LSB，max **1.0 LSB**，in_tol **1.0** |
| `flip_crop_gate::flip_crop_roi_log_matches_forward` | 55.7 s（43.3 s） | 1,997,422,592 B ≈ 1.86 GiB | rc 0，ours 的 roi 行与基线 `-d pipe` 逐字段一致 |
| `mask_transform_gate::masked_exposure_behind_flip_matches_baseline` | 50.2 s（33.4 s） | 1,750,794,240 B ≈ 1.63 GiB | best=(0,0) mean=0.002182 max=1 p99=0 in_tol=1.0 coverage=1.0 |
| `mask_transform_gate::engine_exports_match_the_probe_with_a_mask` | 23.2 s（10.9 s） | 2,497,167,360 B ≈ 2.33 GiB | engine 与 probe 的 flip5+mask 输出逐字节相同 |

- 偏好保护：四门前后 `defaults export org.darktable` 两份 `cmp` 逐字节相同；未 `killall cfprefsd`；
  跑完 `pgrep darktable-cli` 无残留。
- 起跑守卫：四门前 `Scripts/machine-guard.sh` 均 PASS（可用内存 41–51%、swap 13.1–14.5 GB、Data 28–29 GB）；
  其中一次瞬时 G2 25% 时按纪律 `--wait 900` 等到达标再起。
- **来源判定清单**（为什么别的 22 MP 门不跑）：22 MP 门里只有上面四门给 `flip` 写了非默认参数
  （`flip_crop_gate` 的显式 1/5/7；`mask_transform_gate` 的 flip5）。其余 22 MP 门（ashift/blend/
  blend_mode/curves_chain/curves_engine/rgbcurve/rgblevels/tonecurve/mask）都是 `flip: None`，样张 DNG22
  的 EXIF 方向 = 1（NONE，各门 `assert_sample_meta` 自证），默认链上的 flip 是恒等且上游把它禁用——
  按任务书判据不入清单。61 MP / 100 MP 门与 EXIF-8 的 `flip_direction_renders_transposed`
  按任务书留给塔台全量轮。

## §4 反向对照（真红 → 还原 → 绿）

### 4.1 `mirror_axes` 退回旧式 `(buf_in.width, buf_in.height)`

- RED（geom）：`test distort_matches_oracle_forward_and_back ... FAILED`，
  `panicked at tests/flip_oracle.rs:111: assertion left == right failed: lane 1`。
- RED（pipeline）：`chain_space_arithmetic_through_flip_and_crop ... FAILED`（`mask_transform.rs:261`）、
  `drawn_mask_follows_a_flip ... FAILED`（`assertion left == right failed: flip pair differs at 3476`），
  `1 passed / 2 failed`。
- 还原：`cp` 备份 → `git hash-object` = `d107457ecc89e3b9cc51c8a86685de202cb725ef`（与改前一致）；
  重跑 `1 passed` / `3 passed`。

### 4.2 `roi_in` 退回读 `ctx.buf_out`

- RED：`roi_in_matches_oracle_whole_sub_and_scaled ... FAILED`，
  `frame 64x48 orientation 4 scale 1 rout Roi { x: 0, y: 0, width: 64, height: 48, scale: 1.0 }`
  （非方帧 SWAP 下 `buf_out` 是转置尺寸，立刻对不上）。
- 还原：同一备份 → hash 仍 `d107457e…`；`flip_oracle` 重跑 **8 passed**。
- `state.buf_in` 的渲染穿线由 §3.2 的 `flip_crop_22mp` / `flip_crop_roi_log` 覆盖：DNG22 解码 5920×3950、
  `rawprepare` 裁到 5760×3840 后进 `flip`，若仍用渲染区域当 `buf_in`，交换行的 ROI 与像素都会偏 160 像素。

## §5 静态门与 ohmyrust audit

### 5.1 静态门（全 exit 0）

| 门 | 读数 |
|---|---|
| `cargo fmt --all -- --check` | 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0（3m 08s） |
| `cargo xtask check-oracle-symbols` | `3 archives, 523 global symbols, no duplicates` |
| `cargo xtask check-no-iop-names` | `97 names, 4 roots clean` |
| `cargo xtask check-order-sync --upstream <spike>/refs/dt-master` | `97 modules, fixture dt-order-679d594f5d.json` |
| `cargo xtask layers` | `31 crates, no layering violations` |
| `bash Scripts/check-local-paths.sh` | `0 hit(s) in 0 file(s)` |

### 5.2 ohmyrust audit（参考，非门；经分发器 `node …/ohmyrust.mjs audit --cwd <crate>`）

| crate | 读数 | 本批文件的处置 |
|---|---|---|
| `crates/lightamer-iop-traits` | **PASS 100/100**，0 error / 0 warning | — |
| `crates/lightamer-oracle` | 4 files，138 error / 58 warning（存量：`build.rs` 的 `unwrap/expect`、FFI 声明的 `#[allow(clippy::too_many_arguments)]` 无 `reason =`） | 新代码沿用既有 FFI 声明风格（每处带行内理由注释）；不新增 `.ohmyrust/`，不豁免。 |
| `crates/lightamer-iop-geom` | 36 files，5 error / 29 warning（存量 `build.rs`） | `flip/mod.rs` 仅 2 条 `RAW_BOOL_PARAM`（`compute_axis(… is_x: bool)`、`gather(… swap: bool)`）：与上游 C 形参一一对应、模块内部私有，改枚举属无人要的抽象（ponytail），保留并在报告登记。 |
| `crates/lightamer-pipeline` | 18 files，10 error / 5 warning（存量 `fakes.rs`、undocumented unsafe 的既有段） | `render.rs`/`stream.rs` 的新增行未被 audit 点名；`mask_transform.rs` 无命中。 |

## §6 自审与处置

自审实例 = 只读 omp（不做任何写入、不跑 cargo；只读文件 / `git show` / `extract.sh --pincheck` /
`check-local-paths.sh`）。结论：**`PASS / 0 error + 0 minor`**，全文 14 行见 `waves/UP33-review.log`；
0 条需处置项。

自审核对项与结果（逐条 PASS，证据见 `UP33-review.log`）：

1. `extract.sh --pincheck` 恢复零 pending 严格闸：PASS（源码无 `pending` 放行分支；实跑文本见 §1.2）。
2. 旧 `flip_corners.inc`/`flip_buffers.inc`/`flip_backtransform.inc` 已删：PASS（`git show --name-status` + 工作树）。
3. `flip_tu.c` 确设 `piece.iscale = 1.0f`：PASS（两处探针，注释说明 v1 迁移臂）。
4. `render.rs`/`stream.rs` 在 `process` 前写 `state.buf_in`：PASS（`:664`/`:1105`）。
5. `_size`/`_mirror_axis`/`_axis`/`_mirror`/`_gather` 逐行对 `932be3daa:src/iop/flip.c`：PASS。
6. `mask_transform.rs` 修改有理有据（`WIDTH - 1`、`47.0 - x`、翻转重放逐位）：PASS。
7. 锚点原文比对满足 §2 第 8 条验收（part 2 无 `flip` 条目）：PASS（§附录 + §7 的基线对账）。
8. 反向对照真红过且已还原：PASS（§4）。
9. `Cargo.lock` 零变动：PASS（`git diff e9a4b555..HEAD -- Cargo.lock Cargo.toml` 为空）。
10. 跟踪文件零本机绝对路径：PASS（`check-local-paths.sh` 0 hit）。

补记两条自审给出的旁证：`plan_stream` 在 `stream.rs:428` 钉死 `chain.len() == dims.len()`，故
`dims[index]` 与节点一一对齐；`git rev-parse HEAD:…/flip/mod.rs` = `d107457ecc89…`（§4 还原读数），
改前 blob 为 `ee4c88ec`，两处 RED 行号（`flip_oracle.rs:111`、`mask_transform.rs:261`）与记录的断言位置相同。

## §7 偏差、未验项与风险

1. **锚点 part 2 的存量 157 条**：塔台脚本的判据是「旧钉首行文本 vs 新钉首行文本」的纯文本比较，UP3-2 换钉
   留下的存量会被逐条标出。对账办法：以 `BASE=HEAD=e9a4b555` 再跑同一脚本 → 171 条；本批 HEAD 157 条；
   `comm -13`（新增）= **0**，`comm -23`（修掉）= **14**，恰为任务书列的 14 处 `flip` 锚点（`flip/mod.rs` 11、
   `flip_tu.c` 1、`dt_shim.h` 1、`mask_transform.rs` 1）。两个 `docs/LICENSE-AUDIT.md` 条目在列，按日期历史行不改。
   因 **新增 0 条**，本批未把 UP3-2 的存量 stale 扩大；清单里不再有 `flip` 条目。
2. **旧钉字符串**：塔台 harvest 的 `git grep` 在 `.work/gsd/phases/rust-core/PLAN-AMENDMENTS.md` 与
   `waves/B101-REPORT.md` 命中旧钉（这两份是 UP2/UP3 前的历史记录，本批按「`.work/` 其他历史文件不许动」未改）；
   本批新增/修改的文件零命中。`Cargo.lock`/`Cargo.toml` 零 diff。
3. **未跑**（按任务书留给塔台）：全套 `Scripts/rust-test.sh`、61 MP / 100 MP 门、远程 `lightamer-ci` 链。
4. **文档偏离继续有效**：NONE 渲染恒等（上游禁用）；`_mirror` 的预览两臂不可达、只转写主臂；
   `distort_mask` 仅对照架。三者在模块头注与 `docs/ORACLE-BASELINE.md` §10 写明。
5. **风险**：新 `modify_roi_in` 在降采样 + 镜像时会比 `rout` 窄一像素（上游设计），`_gather` 的 clamp 负责
   边缘复制；本仓渲染面当前恒 `scale == 1.0`（`RoiCtx::new`），该路径只在 oracle/单测里被压到。
6. **守卫**：四次 22 MP 门均先过守卫；一次瞬时 G2 25% 按纪律 `--wait` 等到达标，无绕行。
7. **安全钩子**：本批无拦截（未触发 `scanner_enobufs` 之外的提示）。
8. **流程偏差（自报）**：收尾改报告「收工时间」两行时用了一次内联 `python3 - <<EOF` 做纯文本替换，
   违反「任何 Python 一律 `uv run`」的硬红线；动作本身只替换这两行文字，未触代码/产物，此后无其它 Python 调用。

## 附录 A：塔台锚点原文比对 `summary.txt`（整份，`e9a4b555..HEAD`）

命令：`LIGHTAMER_DT_REF=<spike>/refs/dt-master bash /tmp/tower-up3-20261214/anchoraudit.sh /tmp/up33-audit e9a4b555 HEAD`
（脚本只读、未改；运行时刻 = 代码两笔提交之后，故附录覆盖全部代码改动；之后的报告提交只动 `.work/`，
part 1 排除 `.work`、part 2 只扫 `crates apps docs NOTICE`，结论不变。）

=== part 1: moved anchors (range e9a4b555..HEAD) ===
unique (file, old, new): 8
      2 DIFF
      3 ENDS-SAME
      1 FIRST-SAME
      2 SAME
--- not SAME ---
ENDS-SAME src/iop/flip.c:214-247->292-328 ours=crates/lightamer-iop-geom/src/modules/flip/mod.rs
    old| gboolean distort_transform(dt_iop_module_t *self,
    new| gboolean distort_transform(dt_iop_module_t *self,
ENDS-SAME src/iop/flip.c:249-281->330-365 ours=crates/lightamer-iop-geom/src/modules/flip/mod.rs
    old| gboolean distort_backtransform(dt_iop_module_t *self,
    new| gboolean distort_backtransform(dt_iop_module_t *self,
ENDS-SAME src/iop/flip.c:315-350->400-416 ours=crates/lightamer-iop-geom/src/modules/flip/mod.rs
    old| void modify_roi_in(dt_iop_module_t *self,
    new| void modify_roi_in(dt_iop_module_t *self,
FIRST-SAME src/iop/flip.c:479-486->552-582 ours=crates/lightamer-iop-geom/src/modules/flip/mod.rs
    old| void reload_defaults(dt_iop_module_t *self)
    new| void reload_defaults(dt_iop_module_t *self)
DIFF src/iop/flip.c:63-69->187-191 ours=crates/lightamer-iop-geom/src/modules/flip/mod.rs
    old| static void adjust_aabb(const int32_t *p, int32_t *aabb)
    new| static inline int _mirror_axis(const float full, const float scale)
DIFF src/imageio/imageio.c:881-929 -> moved file -> src/iop/flip.c:264-290 ours=crates/lightamer-pipeline/tests/mask_transform.rs
    old| void dt_imageio_flip_buffers(char *out,
    new| static void _gather(float *const restrict out,
--- lines naming no single file (manual): 822 ---
=== part 2: untouched anchors in upstream files that changed ===
untouched triples: 975; naming a changed file: 345; stale (first line differs): 157
--- stale by our file ---
     42 crates/lightamer-oracle/stubs/dt_shim.h
     11 crates/lightamer-iop-geom/src/modules/ashift/mod.rs
     10 crates/lightamer-color/src/profile.rs
      9 crates/lightamer-blend/src/mask.rs
      5 crates/lightamer-pipeline/src/chain.rs
      5 crates/lightamer-oracle/csrc/chain.c
      5 crates/lightamer-oracle/README.md
      5 crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs
      4 docs/PIPELINE.md
      4 crates/lightamer-iop-color/src/modules/colorin/mod.rs
      3 crates/lightamer-oracle/stubs/stubs.c
      3 crates/lightamer-oracle/src/lib.rs
      3 crates/lightamer-oracle/csrc/blendif_lab_tu.c
      3 crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs
      3 crates/lightamer-iop-display/src/modules/highlights/segments.rs
      3 crates/lightamer-iop-display/src/modules/highlights/laplacian.rs
      3 crates/lightamer-decode/src/pipe.rs
      3 crates/lightamer-color/src/transform.rs
      2 docs/ORACLE-BASELINE.md
      2 docs/LICENSE-AUDIT.md
      2 crates/lightamer-oracle/csrc/lens_tu.cpp
      2 crates/lightamer-oracle/csrc/exposure_tu.c
      2 crates/lightamer-iop-geom/src/modules/crop/mod.rs
      2 crates/lightamer-iop-display/src/modules/dither/mod.rs
      2 crates/lightamer-iop-color/src/modules/temperature/mod.rs
      2 crates/lightamer-blend/src/path.rs
      1 crates/lightamer-raster/src/interpolation.rs
      1 crates/lightamer-raster/src/gaussian.rs
      1 crates/lightamer-pipeline/src/render.rs
      1 crates/lightamer-pipeline/src/cache.rs
      1 crates/lightamer-oracle/upstream/MANIFEST.md
      1 crates/lightamer-oracle/csrc/tiling_tu.c
      1 crates/lightamer-iop-traits/src/roi.rs
      1 crates/lightamer-iop-traits/src/module.rs
      1 crates/lightamer-iop-raw/src/modules/demosaic/mod.rs
      1 crates/lightamer-iop-geom/tests/ashift_oracle.rs
      1 crates/lightamer-iop-geom/src/modules/lens/mod.rs
      1 crates/lightamer-iop-color/src/modules/colorout/mod.rs
      1 crates/lightamer-decode/src/facts.rs
      1 crates/lightamer-decode/src/exif.rs
      1 crates/lightamer-color/src/lab.rs
      1 crates/lightamer-blend/src/blendif.rs
      1 apps/lightamer-cli/src/main.rs
--- stale list ---
apps/lightamer-cli/src/main.rs|src/develop/blend_gui.c|14681-14685
    old|     dt_iop_color_picker_forget(ed->colorpicker[i]);
    new| 
    text now at new-pin lines: 14721
crates/lightamer-blend/src/blendif.rs|src/common/darktable.h|1160-1181
    old| 
    new| static inline unsigned int dt_mm_enable_flush_zero()
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-blend/src/mask.rs|src/develop/blend_gui.c|14506-14509
    old|                                                   (k == 0 || k == 3) ? open : filled, k);
    new| // a range switched off (p->disabled), which the pipe skips. The row has no
    text now at new-pin lines: 14546
crates/lightamer-blend/src/mask.rs|src/common/math.h|86-87
    old| // functions to check for non-finite values
    new| // also does not force promotion of floats to doubles, but will use the type of its argument
    text now at new-pin lines: 97
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|4212-4224
    old|     {
    new| gboolean dt_dev_distort_transform_plus(dt_develop_t *dev,
    text now at new-pin lines: 74,108,128,186,200,212,218,223,228,233,238,244,251,264,296,302,305,317,324,327,338,348,360,363,376,379,402,405,415,418,429,471,490,505,508,540,542,552,565,570,572,578,597,604,611,623,635,64
crates/lightamer-blend/src/mask.rs|src/develop/masks.h|1846-1851
    old| {
    new| int dt_masks_roundup(const int num, const int mult)
    text now at new-pin lines: 37,61,142,156,172,178,184,191,201,207,215,224,233,241,254,256,259,268,278,290,301,311,326,349,362,367,515,533,540,552,560,570,715,862,923,974,986,1387,1503,1506,1514,1528,1533,1541,1551,155
crates/lightamer-blend/src/mask.rs|src/develop/pixelpipe_hb.c|4060
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|4227-4239
    old| }
    new| gboolean dt_dev_distort_backtransform_plus(dt_develop_t *dev,
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-blend/src/mask.rs|src/develop/masks/masks.c|2519-2533
    old|       if(!safe_border0)  ref->border[0] = 0.01f;
    new|   {
    text now at new-pin lines: 2530
crates/lightamer-blend/src/mask.rs|src/develop/masks/path.c|5466
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-blend/src/path.rs|src/common/math.h|443-449
    old|       and might not be exact.
    new| // a faster, vectorizable version of hypotf() when we know that there
    text now at new-pin lines: 454
crates/lightamer-blend/src/path.rs|src/develop/masks/path.c|5466-5826
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-color/src/lab.rs|src/common/colorspaces_inline_conversions.h|49
    old|   // last component ins shuffle taken from 1st component of Lab to make sure it is not nan, so it will become
    new| static const dt_aligned_pixel_t d50 = { 0.9642f, 1.0f, 0.8249f };
    text now at new-pin lines: none
crates/lightamer-color/src/profile.rs|src/iop/colorin.c|67
    old| // grid of the LittleCMS transform baked for the GPU, see _bake_clut()
    new| #define LUT_SAMPLES 0x10000
    text now at new-pin lines: 68
crates/lightamer-color/src/profile.rs|src/common/colorspaces_inline_conversions.h|713-716
    old|   {
    new| static inline float dt_camera_rgb_luminance(const dt_aligned_pixel_t rgb)
    text now at new-pin lines: 28,41,49,50,54,59,66,67,68,71,77,81,89,98,99,100,101,102,121,125,126,127,128,152,153,165,166,178,189,204,211,225,234,243,252,268,281,290,297,307,310,311,312,313,321,327,332,336,345,347,348,
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|335-346
    old|   const float f = ft - t;
    new| static inline float extrapolate_lut(const float *const lut,
    text now at new-pin lines: 342
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|368-381
    old| }
    new|   {
    text now at new-pin lines: 58,260,273,346,354,374,375,387,393,394,405,411,412,421,431,453,460,480,483,502,505,528,532,533,547,551,567,573,581,582,588,596,597,605
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|378-394
    old|     copy_pixel(out, in);
    new| static inline void dt_ioppr_decode_rgb(const float *const in,
    text now at new-pin lines: 385,403
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|396-412
    old|     copy_pixel(out, in);
    new| static inline void dt_ioppr_encode_rgb(const float *const in,
    text now at new-pin lines: 385,403
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|437-460
    old|   float luminance = 0.f;
    new| static inline float dt_ioppr_get_rgb_matrix_luminance(const dt_aligned_pixel_t rgb,
    text now at new-pin lines: 444
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|576-588
    old|   dt_aligned_pixel_t linear, xyz;
    new| static inline float dt_ioppr_compensate_middle_grey
    text now at new-pin lines: 583
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|591-605
    old| 
    new| static inline float dt_ioppr_uncompensate_middle_grey
    text now at new-pin lines: 599
crates/lightamer-color/src/profile.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-color/src/transform.rs|src/common/iop_profile.c|1232-1242
    old|    float *const image_out,
    new| static inline gboolean _same_content(const dt_iop_order_iccprofile_info_t *const a,
    text now at new-pin lines: 57,88,172,265,300,346,364,382,1150,1245
crates/lightamer-color/src/transform.rs|src/common/iop_profile.c|1243-1297
    old|   {
    new| void dt_ioppr_transform_image_colorspace_rgb
    text now at new-pin lines: 39,47,49,60,66,71,74,93,107,110,121,142,149,178,188,196,209,220,238,249,272,276,283,290,305,318,320,321,324,327,328,329,349,353,367,371,386,393,412,415,420,435,449,459,461,478,487,504,517,5
crates/lightamer-color/src/transform.rs|src/common/iop_profile.h|423-431
    old|        + profile->matrix_in[1][2] * linear[2];
    new| static inline float dt_ioppr_rgb_luminance(const float *const rgb,
    text now at new-pin lines: 430
crates/lightamer-decode/src/exif.rs|src/common/image.c|2572
    old|   img->print_timestamp = 0;
    new|   img->orientation = ORIENTATION_NULL;
    text now at new-pin lines: 2577
crates/lightamer-decode/src/facts.rs|src/common/math.h|446
    old|   const float c47  = 0x1.79797ap-3f;
    new| static inline float dt_fast_hypotf(const float x, const float y)
    text now at new-pin lines: 457
crates/lightamer-decode/src/pipe.rs|src/iop/demosaic.c|1954
    old|   gtk_widget_set_visible(g->median_thrs, bayer && isppg);
    new|       img->flags |= DT_IMAGE_MONOCHROME_BAYER;
    text now at new-pin lines: 1941
crates/lightamer-decode/src/pipe.rs|src/common/image.c|2614
    old|   img->geoloc.elevation = NAN;
    new|   img->exif_iso = 0;
    text now at new-pin lines: 2619
crates/lightamer-decode/src/pipe.rs|src/common/image.c|2633
    old|   img->wb_coeffs[2] = NAN;
    new|   img->linear_response_limit = 1.0f;
    text now at new-pin lines: 2638
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1064-1085
    old| {
    new| static inline void _apply_blue_mapping(const float *const in, float *const out)
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1745-1889
    old|     piece->enabled = TRUE;
    new|   if(!dt_pipe_is_image_final(piece->pipe))
    text now at new-pin lines: 1746
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1958-1976
    old|       d->xform_cam_nrgb = NULL;
    new|       cmsDeleteTransform(d->xform_cam_nrgb);
    text now at new-pin lines: 1719,1959,2056,2076
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|2162-2413
    old| {
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-iop-color/src/modules/colorout/mod.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-color/src/modules/temperature/mod.rs|src/develop/develop.c|4494-4500
    old| 
    new| gboolean dt_dev_equal_chroma(const float *f, const double *d)
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-color/src/modules/temperature/mod.rs|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-display/src/modules/dither/mod.rs|src/common/math.h|424-432
    old|   float f;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 234,235,435,493,509
crates/lightamer-iop-display/src/modules/dither/mod.rs|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|451-464
    old|                 + c162 * (p[-w] - p[w]);
    new| static inline float scharr_gradient(const float *p, const int w)
    text now at new-pin lines: 462
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1042-1056
    old|   return(feqf(data->rotation, 0.0f, eps) &&
    new| static inline gboolean _isneutral(const dt_iop_ashift_data_t *data)
    text now at new-pin lines: 1047
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1199-1267
    old|   const dt_iop_ashift_data_t *data = piece->data;
    new| void modify_roi_out(dt_iop_module_t *self,
    text now at new-pin lines: 1204,1275,3503
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1270-1342
    old|   const dt_iop_ashift_data_t *data = piece->data;
    new| void modify_roi_in(dt_iop_module_t *self,
    text now at new-pin lines: 1204,1275,3503
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|3496-3603
    old|              const dt_iop_roi_t *const roi_out)
    new| void process(dt_iop_module_t *self,
    text now at new-pin lines: 1139,3501,3611
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|5617-5655
    old| 
    new| void commit_params(dt_iop_module_t *self,
    text now at new-pin lines: 5319,5336,5386,5436,5489,5567,5890,5920
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|5686-5719
    old| 
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 5636
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|811-1037
    old|                         const float shift_h,
    new| #define MAT3SWAP(a, b) { float (*tmp)[3] = (a); (a) = (b); (b) = tmp; }
    text now at new-pin lines: 816
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|255-268
    old|   }
    new| static inline void mat3mulv(float *const __restrict__ dest,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|269-288
    old|     {
    new| // multiply two 3x3 matrices
    text now at new-pin lines: 35,40,114,119,124,129,144,150,157,168,188,196,221,227,233,234,235,248,258,260,276,278,280,297,299,301,315,323,342,352,356,362,397,405,416,426,434,447,452,470,486,488,492,504,508,519,527,535
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|834-837
    old|   for_four_channels(c)
    new| static inline float deg2radf(const float deg)
    text now at new-pin lines: 520,528,536,544,556,566,585,626,631,637,643,672,818,821,824,826
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|149-152
    old|   return fmaf(y - x, a, x);
    new| static inline float sqrf(const float a)
    text now at new-pin lines: 160
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|360-393
    old|   float p3 = MIN(p[3], p4);
    new| DT_OMP_DECLARE_SIMD(aligned(p:16))
    text now at new-pin lines: 371
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|360-393
    old|   float p3 = MIN(p[3], p4);
    new| DT_OMP_DECLARE_SIMD(aligned(p:16))
    text now at new-pin lines: 371
crates/lightamer-iop-geom/src/modules/crop/mod.rs|src/common/image.c|1510-1515
    old| }
    new| float dt_image_get_sensor_ratio(const dt_image_t *img)
    text now at new-pin lines: 68,75,82,89,119,123,140,155,160,171,177,181,186,192,200,220,227,241,242,243,247,252,259,265,270,277,285,305,307,309,316,331,334,351,355,358,380,381,386,388,399,413,414,434,439,446,447,460,4
crates/lightamer-iop-geom/src/modules/crop/mod.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/lens/mod.rs|src/iop/lens.cc|2026-2027
    old| 
    new|   const float orig_w = roi_in->scale * piece->buf_in.width;
    text now at new-pin lines: 1430,1867,1908,1953,2030
crates/lightamer-iop-geom/tests/ashift_oracle.rs|src/iop/ashift.c|1254
    old|       dt_control_log
    new|   {
    text now at new-pin lines: 1259,2864,3276,3284,3296,3327,3373,3470,3477,4997
crates/lightamer-iop-raw/src/modules/demosaic/mod.rs|src/iop/demosaic.c|1829-1860
    old| }
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 78,114,115,123,133,142,174,201,283,301,311,326,351,360,365,370,377,403,421,437,452,462,470,485,496,507,524,539,554,571,574,581,588,601,604,614,628,727,733,756,768,787,807,856,861,866,868,88
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/darktable.h|302
    old| #define DT_FDC_TS 122
    new| #define DT_RCD_TILESIZE 112
    text now at new-pin lines: 318
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/math.h|148-161
    old|   if(a == 1.0f) return y;
    new| // We don't want to use the SIMD version sqf() in cases we might access unaligned memory
    text now at new-pin lines: 159
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-traits/src/module.rs|src/develop/imageop.c|1558-1589
    old|     // report if reload_defaults was called unnecessarily => this
    new| void dt_iop_reload_defaults(dt_iop_module_t *module)
    text now at new-pin lines: 1565
crates/lightamer-iop-traits/src/roi.rs|src/develop/pixelpipe_hb.c|4060-4098
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-oracle/README.md|src/common/colorspaces_inline_conversions.h|689-702
    old|     RGB[1] = min;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 575,581
crates/lightamer-oracle/README.md|src/common/darktable.h|933-946
    old| static inline GList *g_list_next_bounded(GList *list)
    new| static inline gboolean g_list_shorter_than(const GList *list,
    text now at new-pin lines: 949
crates/lightamer-oracle/README.md|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-oracle/README.md|src/iop/lens.cc|3934
    old|   if(g)
    new|   }
    text now at new-pin lines: 3937
crates/lightamer-oracle/README.md|src/develop/pixelpipe_hb.c|4072
    old| 
    new|     piece->buf_in = roi_in;
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/csrc/blendif_lab_tu.c|src/common/colorspaces_inline_conversions.h|689-702
    old|     RGB[1] = min;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 575,581
crates/lightamer-oracle/csrc/blendif_lab_tu.c|src/common/darktable.h|1160-1181
    old| 
    new| static inline unsigned int dt_mm_enable_flush_zero()
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/csrc/blendif_lab_tu.c|src/common/math.h|69
    old| #endif
    new| #define M_SQRT2_F 1.41421356237309504880f
    text now at new-pin lines: 54,59,62,66,70,76,80,111,135,431,583,658,698
crates/lightamer-oracle/csrc/chain.c|src/iop/demosaic.c|576-581
    old|     return 0;
    new| dt_iop_colorspace_type_t input_colorspace(dt_iop_module_t *self,
    text now at new-pin lines: 484,506,523,538,553,570
crates/lightamer-oracle/csrc/chain.c|src/iop/demosaic.c|583-587
    old|                                           dt_dev_pixelpipe_t *pipe,
    new| dt_iop_colorspace_type_t output_colorspace(dt_iop_module_t *self,
    text now at new-pin lines: 373,577,584,1725,1818,1823
crates/lightamer-oracle/csrc/chain.c|src/common/image.c|2257
    old|     dt_image_cache_write_release(img, DT_IMAGE_CACHE_RELAXED);
    new|   {
    text now at new-pin lines: 2182,2262,2444,2849,3314,3445
crates/lightamer-oracle/csrc/chain.c|src/develop/pixelpipe_hb.c|4072
    old| 
    new|     piece->buf_in = roi_in;
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/csrc/chain.c|src/common/image.c|2237
    old|       supported = 1;
    new|   }
    text now at new-pin lines: 2242
crates/lightamer-oracle/csrc/exposure_tu.c|src/common/colorspaces_inline_conversions.h|690
    old|     RGB[2] = top;
    new| static inline void dt_Lab_2_LCH(const dt_aligned_pixel_t Lab, dt_aligned_pixel_t LCH)
    text now at new-pin lines: 570,576
crates/lightamer-oracle/csrc/exposure_tu.c|src/common/iop_profile.h|576
    old|   dt_aligned_pixel_t linear, xyz;
    new| static inline float dt_ioppr_compensate_middle_grey
    text now at new-pin lines: 583
crates/lightamer-oracle/csrc/lens_tu.cpp|src/iop/lens.cc|2882
    old|                               dt_dev_pixelpipe_iop_t *piece)
    new| static void _commit_params_md(dt_iop_module_t *self,
    text now at new-pin lines: 325,2126,2885,2936,3627,3677,3684
crates/lightamer-oracle/csrc/lens_tu.cpp|src/iop/lens.cc|3934
    old|   if(g)
    new|   }
    text now at new-pin lines: 3937
crates/lightamer-oracle/csrc/tiling_tu.c|src/develop/imageop.h|78-80
    old|   // might be some other filters togglable by user?
    new|   IOP_FLAGS_ALLOW_TILING = 1 << 4,       // Does allow tile-wise processing (valid for CPU and GPU processing)
    text now at new-pin lines: 64
crates/lightamer-oracle/src/lib.rs|src/iop/colorin.c|84-95
    old| {
    new| typedef struct dt_iop_colorin_params_t
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-oracle/src/lib.rs|src/iop/demosaic.c|1731
    old|   free(self->data);
    new|   const gboolean true_monochrome = dt_image_is_mono_sraw(img);
    text now at new-pin lines: 1718
crates/lightamer-oracle/src/lib.rs|src/develop/masks/path.c|5466-5826
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.h|180
    old|   dt_dev_operation_t op;
    new|   dt_dev_request_flags_t request_histogram;
    text now at new-pin lines: 138,167
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.h|204
    old|   /** pointer to pre-module histogram data; if available:
    new|   gboolean histogram_middle_grey;
    text now at new-pin lines: 191
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|516-538
    old| }
    new| static inline void dt_vector_min(dt_aligned_pixel_t min,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|1006
    old| 
    new| #define dt_unreachable_codepath() \
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|1112
    old| 
    new| static inline void copy_pixel_nontemporal(float *const __restrict__ out,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|1160-1171
    old| 
    new| static inline unsigned int dt_mm_enable_flush_zero()
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|171
    old| #endif
    new| #if __has_attribute(target_clones) \
    text now at new-pin lines: 27,34,39,52,69,75,80,102,103,104,115,116,128,143,154,163,164,187,260,271,282,287,303,307,311,315,319,374,538,556,686,825,834,843,1032,1123,1142,1143,1157,1191,1193
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|197
    old| #define DT_OPENCL_OPTION_FAST_TILE 2    // --opencl-tiling:   use OpenCL tiling mode (debugging session)
    new| #define dt_is_valid_imgid(n) ((n) > NO_IMGID)
    text now at new-pin lines: 213
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|200
    old| #define DT_OPENCL_OPTION_NOFAST_TILE 16 // --opencl-notiling: disable OpenCL fast tiling mode (debugging session)
    new|   A dt_mask_id_t can be
    text now at new-pin lines: 216
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|205
    old| #define BLEND_RASTER_ID (0)
    new| 
    text now at new-pin lines: 221
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|206
    old| // testing for a valid form
    new| #define DT_DEVICE_CPU -1
    text now at new-pin lines: 222
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|322
    old| #define DT_IN_GUI_UPDATE() (dt_atomic_get_int(&darktable.gui->reset)>0)
    new| #define CLAMPS(A, L, H) ((A) > (L) ? ((A) < (H) ? (A) : (H)) : (L))
    text now at new-pin lines: 338
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|402
    old| 
    new|   DT_DEBUG_IMAGEIO        = 1 << 18,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|407
    old| 
    new|   DT_DEBUG_TILING         = 1 << 23,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|408
    old| typedef struct dt_sys_resources_t
    new|   DT_DEBUG_VERBOSE        = 1 << 24,
    text now at new-pin lines: 424
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|424-432
    old| } dt_backthumb_t;
    new| typedef struct dt_sys_resources_t
    text now at new-pin lines: 440
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|465
    old|   const struct dt_database_t *db;
    new|   int32_t unmuted;
    text now at new-pin lines: 481
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|472
    old|   struct dt_imageio_t *imageio;
    new|   struct dt_develop_t *develop;
    text now at new-pin lines: 488
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|511
    old|   int gui_running;		// atomic, access with g_atomic_int_*()
    new|   char *dump_pfm_module;
    text now at new-pin lines: 527
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|538-542
    old| #ifdef _WIN32
    new| #endif
    text now at new-pin lines: 48,554,676
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|573-574
    old|                       const int width,
    new| #define dt_print_pipe(thread, title, pipe, module, device, roi_in, roi_out, ...) \
    text now at new-pin lines: 589,600,607,616
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|584
    old|                  const int width,
    new| size_t dt_get_available_mem();
    text now at new-pin lines: 589,600,607,616
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|598-603
    old|                           const float *a,
    new| void dt_dump_pfm(const char *filename,
    text now at new-pin lines: 614
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|621
    old| 
    new| void *dt_alloc_aligned(const size_t size);
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|683-684
    old| 
    new| #else
    text now at new-pin lines: 700
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|769-772
    old|   return ru.ru_utime.tv_sec + ru.ru_utime.tv_usec * (1.0 / 1000000.0);
    new| static inline double dt_get_debug_wtime(void)
    text now at new-pin lines: 785
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|795
    old| void dt_show_times_f(const dt_times_t *start,
    new| static inline void dt_get_times(dt_times_t *t)
    text now at new-pin lines: 811
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|811
    old| 
    new| void dt_show_times_f(const dt_times_t *start,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|848
    old| // a multiple of the cache line size.  Returns a pointer to the
    new| typedef uint64_t dt_hash_t;
    text now at new-pin lines: 864
crates/lightamer-oracle/stubs/dt_shim.h|src/common/iop_profile.c|1148
    old|   {
    new| void dt_ioppr_transform_image_colorspace(struct dt_iop_module_t *self,
    text now at new-pin lines: 39,47,49,60,66,71,74,93,107,110,121,142,149,178,188,196,209,220,238,249,272,276,283,290,305,318,320,321,324,327,328,329,349,353,367,371,386,393,412,415,420,435,449,459,461,478,487,504,517,5
crates/lightamer-oracle/stubs/dt_shim.h|src/common/iop_profile.c|968
    old|     color_profile = dt_ioppr_get_pipe_output_profile_info(pipe);
    new| dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_current_profile_info(const dt_iop_module_t *module,
    text now at new-pin lines: 981
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|61
    old| #define DT_2PI_F 6.28318530717958647693f
    new| #define M_PI_F 3.14159265358979323846f
    text now at new-pin lines: 72
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-oracle/stubs/dt_shim.h|src/common/opencl.h|582
    old|                              const cl_mem img,
    new|                                                  const int overlap);
    text now at new-pin lines: 569
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.c|4560
    old| {
    new| const char *dt_iop_get_instance_id(const dt_iop_module_t *module)
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.c|4655
    old| {
    new| gboolean dt_iop_have_required_input_format(const int req_ch,
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.h|335-341
    old|                          const int old_version,
    new| static inline void dt_iop_gui_enter_critical_section(dt_iop_module_t *const module)
    text now at new-pin lines: 322
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.h|572
    old| void dt_iop_add_remove_mask_indicator(dt_iop_module_t *module, gboolean add);
    new| void dt_iop_clear_module_trouble_message(dt_iop_module_t *const module);
    text now at new-pin lines: 559
crates/lightamer-oracle/stubs/dt_shim.h|src/iop/demosaic.c|329-334
    old|     return _get_thumb_quality(pipe->final_width, pipe->final_height);
    new| void amaze_demosaic(const float *const in,
    text now at new-pin lines: 323
crates/lightamer-oracle/stubs/dt_shim.h|src/iop/iop_api.h|241-244
    old|                                struct dt_dev_pixelpipe_iop_t *piece,
    new| OPTIONAL(void, modify_roi_out, struct dt_iop_module_t *self,
    text now at new-pin lines: 88,93,120,228,242,262,269,283,290,303,308,312
crates/lightamer-oracle/stubs/stubs.c|src/common/darktable.h|1160-1171
    old| 
    new| static inline unsigned int dt_mm_enable_flush_zero()
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/stubs.c|src/develop/imageop.c|2875-2882
    old| }
    new| gboolean dt_iop_has_focus(const dt_iop_module_t *module)
    text now at new-pin lines: 75,80,91,92,93,94,95,96,97,106,114,122,129,136,143,150,155,160,165,173,180,187,195,214,219,223,227,231,236,299,308,309,321,324,325,361,366,371,396,440,442,462,465,473,496,506,508,524,533,54
crates/lightamer-oracle/stubs/stubs.c|src/develop/imageop.c|4721
    old|   return _iop_modify_roi_in != module->modify_roi_in;
    new| gboolean dt_iop_module_modifies_roi_out(const dt_iop_module_t *module)
    text now at new-pin lines: 4728
crates/lightamer-oracle/upstream/MANIFEST.md|src/common/darktable.h|1160-1181
    old| 
    new| static inline unsigned int dt_mm_enable_flush_zero()
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-pipeline/src/cache.rs|src/develop/imageop.c|2569-2602
    old|     phash = dt_hash(phash, &module->instance, sizeof(int32_t));
    new|   module->commit_params(module, params, pipe, piece);
    text now at new-pin lines: 2576
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3277
    old|   }
    new|         transform(module, piece, points, points_count);
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3293
    old| // once the image fills the viewport, e.g. at fit):
    new|         transform(module, piece, points, points_count);
    text now at new-pin lines: 3371
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|4227-4239
    old| }
    new| gboolean dt_dev_distort_backtransform_plus(dt_develop_t *dev,
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-pipeline/src/chain.rs|src/develop/pixelpipe_hb.c|4060-4098
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-pipeline/src/render.rs|src/develop/imageop.c|2549-2551
    old|   {
    new|   // register if module allows tiling, commit_params can overwrite this.
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-raster/src/gaussian.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-raster/src/interpolation.rs|src/common/math.h|809-830
    old|  * </ul>
    new| static inline void dt_vector_sin(const dt_aligned_pixel_t arg,
    text now at new-pin lines: 805
docs/LICENSE-AUDIT.md|src/develop/imageop.c|1552-1575
    old| {
    new| 
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
docs/LICENSE-AUDIT.md|src/common/math.h|184-207
    old| static inline float hypotf_refined(const float x, const float y)
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 195
docs/ORACLE-BASELINE.md|src/common/math.h|86-87
    old| // functions to check for non-finite values
    new| // also does not force promotion of floats to doubles, but will use the type of its argument
    text now at new-pin lines: 97
docs/ORACLE-BASELINE.md|src/common/image.c|1510-1515
    old| }
    new| float dt_image_get_sensor_ratio(const dt_image_t *img)
    text now at new-pin lines: 68,75,82,89,119,123,140,155,160,171,177,181,186,192,200,220,227,241,242,243,247,252,259,265,270,277,285,305,307,309,316,331,334,351,355,358,380,381,386,388,399,413,414,434,439,446,447,460,4
docs/PIPELINE.md|src/develop/imageop.c|2569-2602
    old|     phash = dt_hash(phash, &module->instance, sizeof(int32_t));
    new|   module->commit_params(module, params, pipe, piece);
    text now at new-pin lines: 2576
docs/PIPELINE.md|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
docs/PIPELINE.md|src/develop/imageop.c|1559-1582
    old|     // should be considered a bug the whole point of reload_defaults
    new| {
    text now at new-pin lines: 1566
docs/PIPELINE.md|src/develop/imageop.c|2549-2551
    old|   {
    new|   // register if module allows tiling, commit_params can overwrite this.
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53

## 收工

- 收工时间：2026-12-14 20:00（本机时区）。
- 收工时状态：代码两笔 `4ea23514`/`544d07d3` 已提交，报告与本日志随本笔提交；跟踪树干净；无本批派出的 omp 实例残留；`/tmp/up33-*` 已清。
