# B6-2 报告：`overexposed` + `display.set` + `display_aux` + Full 独占注入 + C 对照架

- 日期：2026-12-03
- lane：B6-2（B6 尾段三件后半批；接续 B6-1 `b544f256`）
- 开工 HEAD：`b544f256`（B6-1 收口）
- 上游基线：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（只读 `git show`，未 checkout/修改 refs worktree）
- 全程：产品纯 Rust；C 只进 `crates/lightamer-oracle`；零新增外部 Cargo 依赖；未碰用户照片库与凭据；未开 GUI；未 `git push`。

## 1. 交付清单

### 1.1 `lightamer-iop-traits`（`crates/lightamer-iop-traits/src/{lib.rs,state.rs}`）

- `ModuleFlags` 追加 `DISPLAY_ASSIST = 1 << 7`（自有语义：显示辅助叠加模块，与上游无对应位；`NO_HISTORY_STACK` 仍是 `IOP_FLAGS_NO_HISTORY_STACK`）；单测钉死 8 位全集 `0b1111_1111` + `NO_HISTORY_STACK ⊉ DISPLAY_ASSIST`。
- `PipeState` 追加 `output_profile: WorkProfile`（`pipe->output_profile_info` 对应；`from_image` 初始化 `None`）；`stays_stack_sized` 上限 200 → 224（两 `WorkProfile` 槽各 24 字节，struct 实际 208）。

### 1.2 `lightamer-color` RGB↔RGB 与亮度（`crates/lightamer-color/src/transform.rs`）

- `RgbProfileKey::{Builtin(i32), File(String)}`（`_same_content` 对应：键相等即拷贝臂）。
- `RgbConverter::new(from_key, from, to_key, to, lutsize, intent)`：键等 → `Copy`；双端可化矩阵 → `Matrix`（`product = to.matrix_out * from.matrix_in` 转置一次，`_transform_matrix_rgb` 同式）；否则 lcms2（`NO_CACHE | COPY_ALPHA`，float 4-lane，HDR/CMYK 腿不转写 → `NotRgb`/建链失败 typed 拒绝）。`convert(&[f32], &mut [f32], width)` 三臂逐行 rayon。
- `rgb_luminance(rgb, info)`：`decode_rgb` + `matrix_in[1] · linear`（`iop_profile.h:416-424` 逐字）。
- 自测：等键逐字节拷贝、sRGB↔Rec2020 往返 + alpha 保持、亮度与矩阵行逐位相等、非 RGB typed 拒绝。

### 1.3 `colorout` 发布（`crates/lightamer-iop-color/src/modules/colorout/mod.rs`）

- `resolve_output` 返回六元组，新增 `published: WorkProfile`：`Lab`/`LeaveOut` → `None`；内置 → `Builtin(type)`；文件 ICC → `File(path)`；缺失/不支持 → sRGB 替代（`Builtin(1)`，与 notice 同源）。
- `commit` 写 `state.output_profile`；新单测 `commit_publishes_the_effective_output_profile` 钉死四腿（默认 sRGB / Lab / NONE / 缺文件→sRGB）。

### 1.4 `overexposed`（`crates/lightamer-iop-display/src/modules/overexposed/mod.rs`，stub → 实现）

- `DESC.order` 保持 `(73.0, 91)` 双份；`group = Base`（`BASIC|TECHNICAL` 首 tab）；`flags = TILING|HIDDEN|NO_HISTORY_STACK|DISPLAY_ASSIST`；`Rgb → Rgb`；params 六字段 `mode/colorscheme/lower/upper/scope_profile/enabled`（`mode` 默认 `gamut` = 缺键读 0；`colorscheme` 默认 `redblue`；`lower/upper` 默认 `-12.69/99.99`；`scope_profile` 默认 `srgb`；`enabled` 默认 `true`）。
- `commit`：`active = enabled && kind == Full`（`commit_params` 全式；非 active 零解析转换器）；阈值按 C 求值序（`min(lower,-4).exp2()`、`upper/100`）；解析 `current`（`state.output_profile`，`None`/不可建 → sRGB）与 `scope`（七内置名 → type），预构 RGB→RGB 转换器 + scope 矩阵半 + 指示色对（sRGB → output 转换；恒等 sRGB 时拷贝臂）。
- `tiling`：`factor 3/maxbuf 1/overhead 0/overlap 0/align 1`（`overexposed.c:382-393` 逐字）。
- `process`：四模式 × 三配色逐字转写（GAMUT 亮度门 + 饱和臂、ANYRGB、LUMINANCE、SATURATION 的 `luminance < upper && > lower` 窗），分块 gather/scatter + 行并行，无 FMA（不用 `mul_add`）；未标注像素拷输入非 scratch；inactive 原样拷贝。
- 单测 5 法：描述符/门控（Full 标红 vs Export/Preview/Thumbnail/禁启用透传）/anyrgb 三色/typed 拒绝/tiling。

### 1.5 引擎（`crates/lightamer-engine/src/{engine,event,command,develop,display,real,render}.rs`）

- `Engine::{flags_for,set_flag_lookup}`（registry 默认 + 可选覆盖，与 `params_for/set_param_lookup` 配套）。
- `develop.*` 拒收：`checked_instance` 首行拒 `NO_HISTORY_STACK`（`CommandError::BadParam{key: "module"}`），覆盖 `develop.set/begin/update` 草稿 + 真会话（`real::develop_set/update` 走 `set_args` 同路径）。
- `display.set`（新 `display.rs` + `command_specs` 注册）：`module: Text` + `patch: Patch` + `enabled: Flag?`；准入双旗 + `ModuleInstance::validate`；`EngineState.display_aux: BTreeMap<String, DisplayAuxEntry>`（`DisplayAuxEntry{enabled, params}`，merge 语义）；永不写历史；`Event::DisplayChanged{module}`（不发 `PhotoChanged`）。
- 真会话：`is_persisted` 15 条（+`display.set`）；`real::display_set` 走 §1.8 原子路径（内存算下一份 → 规范 JSON → `display_aux_write` → 换入 + 事件；写库失败内存不动无事件）。`install_real_session` 恢复（空/损坏/错形 → 空默认，不阻塞 open）；`clear_after_close` 清空。
- 渲染注入：`run_request` 快照 `display_aux` 进 `run_render_job`；`sort_chain_for` 仅 `Full` 合入 `enabled` + registry 可解析 + `DISPLAY_ASSIST` 条目（按链排序，73.0 自然落 colorout 之后）；其余 kind 绝不注入。`state_digest` 不变（display_aux 不进 digest，见 §5 偏差 13）。
- 单测：`display.rs` 4 法（registry 按旗查 id，零字面量：准入/历史零动 + 事件 + 拒收 + 编解码往返）+ `render.rs` 1 法（Full 合入 vs 非 Full/禁用/未知不进）+ 原子表补 `display.set` 三坏例；集成 `tests/display_aux_persist.rs` 2 法（持久化往返 + verify 零 findings；损坏行重开空默认 + verify 报 `display_aux_unparseable`）。

### 1.6 C 对照架（`crates/lightamer-oracle`，测试专用）

- `tools/extract.sh` 新增 `overexposed` 模块 14 行（`overexposed_*` 5 + `iopprofile` 六段 6 + `devtypes/encoding/alloc1` 3），清单 221 → **235**；`--check` 14/14 OK，`--pincheck` 全 `0217b5f1d5`。
- `csrc/overexposed_tu.c`（新）：verbatim 片段 + `oracle_overexposed_run`（设置 + scope/output + 管种直调，verbatim commit 门 + process；门只写 `piece->enabled` 而 process 不读，使能活在调度层，透传为产品侧断言）+ `oracle_overexposed_tiling`（七字段重放）；scope 查找 TU 胶水（per-call 钉 info）；窗口 device 钉 sRGB（与产品同口径）；per-call dev/module/scope `_Thread_local`（并行门）。
- `stubs/dt_shim.h` + `stubs/stubs.c`：`dt_color_encoding_t`、`pipe->output_profile_info/output/output_encoding`、`dev->overexposed/iop_order_list`、`module->iop_order`、`DT_DEVICE_NONE`、`IOP_GROUP_BASIC`、`IOP_FLAGS_NO_HISTORY_STACK`、order 查找桩（colorin/out < INT_MAX）、flush-zero no-op（no-SSE2 腿）、`alpha_copy` abort 桩（`mask_display` 恒 0 不可达；`copy_image_roi` 复用 highlights 逐字版）、RGB 转换三声明。
- `src/lib.rs`：`oracle_overexposed_run/tiling` FFI、`OverexposedParams`、`run_overexposed`、`overexposed_tiling`、`OVEREXPOSED` 表名。
- `iopprofile_inline.inc` 拓宽 327-405 → 327-424（+`rgb_to_xyz`/`rgb_luminance`）；`build.rs` 注册 TU + 14 个 `.inc`。

### 1.7 CLI 演示与集成测试（`apps/lightamer-cli` + `Scripts/rust-b6-display-demo.sh`）

- `display-demo` 子命令（新 `src/display_demo.rs`）：96×96 三带合成图，八步（安静基线 → 开标注 → 收紧 → 切图保持 → Export 逐位等基线 → 双拒收 → 重开恢复），任一步违例即 fail。
- `Scripts/rust-b6-display-demo.sh`（可执行）：machine-guard + debug 构建 + 演示 + 10 个 grep 断言 + 卫生检查。
- 集成测试 `tests/display_demo.rs`（常跑）：子进程跑 `--size 48`，断言 17 行关键输出（含精确像素数与 `Float(40.0)`）。
- `commands.rs` 的 `flush_job_events` 补 `DisplayChanged` 穷举臂。

## 2. 对照门实测数值（全逐位零差）

门配置：`overexposed_oracle`（4 test：48 组同空间 + 16 组跨空间，`_GATE = 1e-5`；tiling 逐字段；非 Full/禁用透传产品侧逐字节 + C 侧恒 active 固化）。

- **同空间**（sRGB→sRGB）：48/48 `max_abs = 0.0`（4 模式 × 3 配色 × 2 阈值 × 2 尺寸 48×36/97×53；每组均有真实标注像素与未标注像素，mark 计数双边一致，如 gamut-blackwhite-default 48×36 = 935/935）。
- **跨空间**：16/16 `max_abs = 0.0`（Rec2020→sRGB × 2 阈值 × 4 模式 + sRGB→ProPhoto + sRGB→linearRec2020 × 4 模式）。
- **tiling**：`[3.0, 1.0, 0.0, 0.0, 1.0]` 逐字段相等。
- **透传**：Export/Preview/Thumbnail + Full-禁用四腿输出逐字节 = 输入（产品侧 `active=false` 拷贝断言；C 侧直调恒 active，门内以 Export+禁用的 oracle 调用固化该认知——process 不读 `piece->enabled`）。
- 无 FMA 残留：矩阵臂 `mul` 显式三重循环、`apply_transposed` 显式求和、`mixf` 端点早退 + `mul_add`（= C `fmaf`），与 `-ffp-contract=off -fno-fast-math` 的 oracle 逐位一致。

## 3. 全套校验（真实命令与结果）

- `cargo build --workspace --all-targets`：通过（中途修 4 符号 C 链接重定义 + 1 测试穷举缺臂，见 §5 偏差 14/15）。
- `cargo test --workspace`：全绿（第二轮；首轮 1 失败是命令数 24→25 断言未同步，见 §5 偏差 16）。
- `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets -- -D warnings -D clippy::perf`：通过（修 `too_many_lines`/`too_many_arguments`/`chunks_exact`/`needless_pass_by_value`/`cast_possible_wrap`/`float_cmp`/`assert-is-empty`/`dead_code` 共 8 处）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`：通过。
- `cargo fmt --all --check`：通过；`rustfmt --edition 2024 --check` 对 `overexposed/mod.rs`、`colorout/mod.rs`：通过。
- `cargo xtask layers`：`OK: 30 crates, no layering violations`。
- `cargo xtask check-order-sync --upstream $REF`：`OK (97 modules, fixture …)`。
- `cargo xtask check-no-iop-names`：`OK (97 names, 4 roots clean)`。
- `cargo deny check`：`advisories ok, bans ok, licenses ok, sources ok`。
- 全部 12 模块 `extract.sh <mod> --check`：15/12/28/42/23/44/18/3/14/9/13/14 全 `OK`；`--pincheck`：`PINCHECK OK`。
- `Scripts/rust-b6-display-demo.sh`：`demo: ALL GREEN`（见 §6）。
- 现有 `Scripts/rust-*-demo.sh`：五脚本全绿（见 bg_24 输出）。
- `Scripts/rust-test.sh`：通过（fmt OK + 六 lint clippy OK + `tests total passed=1093`）。
- `Cargo.lock`：仅工作区内部边（display +color），包集合与版本零变化。

## 4. 文档同步

- `crates/lightamer-oracle/README.md`：补 `## B6-2 additions`（TU、inline 拓宽、stub 面）。
- `crates/lightamer-oracle/upstream/MANIFEST.md`：补 `## overexposed`（14 行表 + 未抽取清单 + inline 拓宽注记）。
- `docs/LICENSE-AUDIT.md`：纯追加 `§25`（转写范围、14 片段、依赖、验证）。
- `NOTICE`：纯追加 `B6-2 additions` 段。
- `docs/PIPELINE.md`：纯追加 `## overexposed（B6-2）`（模块 + 引擎面 + 门）。

## 5. 偏差（任务书预判 vs 实读源码）

1. **`overexposed.c` 行号**：`commit_params` 在 `:413-417`（任务书 `:406` 是 `cleanup_global` 尾，属引用漂移）；`process` `:115-307`、`tiling` `:382-393` 与任务书一致。
2. **`darktableconfig.xml.in` 无 `overexposed/mode` 键**（`grep` 仅命中 `rawoverexposed/mode`）：`dev->overexposed.mode` 缺键读 0 = `DT_CLIPPING_PREVIEW_GAMUT`，故 `mode` 默认 `gamut`。`colorscheme/lower/upper` 默认 `1/-12.69/99.99` 与任务书一致（`:2770-2786`）。
3. **`dt_ioppr_get_scope_profile_info` 有 proof-mode 腿**：`DT_PROFILE_NORMAL` 外走 proof profile。产品无 proof 态，恒走 histogram 腿；oracle TU 同口径（per-call 钉 info）。
4. **指示色 device 端**：上游是窗口 device 编码（`pipe->output.device`），本管线无窗口，device 钉 sRGB（sRGB 输出时恒等）。oracle TU 同钉，双边一致。
5. **`dt_mm_enable_flush_zero` 在 AArch64 是 no-op**：SSE2 专属，本机无对应；产品不碰进程级 flush 旗（文档化偏离），oracle 走 no-SSE2 腿。denormal 邻域或有差异，门 pattern 含 0.001 小值仍逐位零差。
6. **mask-display alpha 拷贝**：`mask_display & DISPLAY_MASK` 腿产品不转写（B14 掩膜面），oracle `mask_display` 恒 0，`alpha_copy` abort 桩不可达。
7. **`commit` 在非 active 时零解析**：任务书称"解析 current_profile 与 scope_profile"，实现为 inactive 直接返回（不建转换器、不失败），属任务书字面的性能收紧，行为一致（process 只读 `active`）。
8. **`overexposed_dev.inc` 退役**：首版抽取 `develop.h:370-381` dev 结构体段，因含 GTK 悬空成员且 shim 已手写对应结构，改抽 `51-56,92-98` 双枚举（`overexposed_devtypes.inc`）；`colorspaces_encoding.inc` 首版 `188-227` 越界含 CICP 枚举尾，收窄 `216-228`（仅 `same_content`）。
9. **`iopprofile_inline.inc` 拓宽**：327-405 → 327-424（+`rgb_to_xyz`/`rgb_luminance`），colorin/colorout/iop_profile 三 TU 同享拓宽版，重跑 `colorin --check` 44/44 OK。
10. **device 未初始化曾致跨空间门 0.37 差**：oracle 首版 `pipe.output.device` 零值（type 0 = FILE 空文件名），`device_to_output` 误转指示色；钉 sRGB 后 16 组归零。根因是胶水漏填非产品差。
11. **并行门 SIGSEGV**：首版 per-call `static dev/self/scope` 进程共享，四测试线程互踩 `allprofile_info` 链表；改 `_Thread_local` 后并行绿。dither/finalscale 无此问题（per-call 零分配）。
12. **counts 口径**：extract.sh `overexposed --check` 报 14 OK（14 清单行），新 `.inc` 14 个；`--pins` 模块计数 14，总清单 235（含 inline 拓宽复核行）。
13. **`state_digest` 不含 display_aux**：digest 只覆盖照片历史/clipboard/jobs；`display.set` 不动 digest。属有意口径（CLI `run` 的 digest 行只跟照片态），任务书未要求，报告单列。
14. **C 链接四重定义**：`overexposed_tu` 首版复含 `iopprofile_init/list.inc`（与 `iop_profile_tu` 重定义 `init/cleanup/add_to_list`）+ 自写 `copy_image_roi` abort 桩（与 highlights TU 逐字版重定义）；处置 = 退 abort 桩（复用逐字版）+ 本 TU 去复含（声明走 shim，定义单归 `iop_profile_tu`），`add_profile_info_for_content` 补声明。
15. **新事件穷举两漏**：`Event::DisplayChanged` 新增后 `session_jobs.rs` 测试 + `commands.rs` CLI 各一处 `match` 非穷举；处置 = 补 `DisplayChanged` 臂（测试归 None 类，CLI 归忽略类）。
16. **命令数断言 24→25**：`render_jobs.rs` + `session_commands.rs` 两处钉死 24；处置 = 同步 25（含测试更名 `twenty_five` + doc 行）。

## 6. 演示实测输出

`Scripts/rust-b6-display-demo.sh`（2026-12-03 实跑，`--size 96`）：

```text
step 1: plant a session with two synthetic photos (96x96 bands)
step 2: quiet Full render (assist off) — zero marks, the baseline
  red=0 blue=0 untouched=9216 steps=1
step 3: display.set switches the indicator on (upper=90, red/blue)
  history steps after display.set: 1
  red=3072 blue=3072 untouched=3072
step 4: tighten upper to 40 — mid gray joins, strictly more marks
  history steps after display.set: 1
  red=6144 blue=3072 untouched=0
step 5: second photo keeps the same thresholds (session-wide)
  photo2 red=6144 blue=3072
step 6: Export render is the quiet baseline, bitwise (no export marks)
  export == quiet baseline: ok
step 7: history commands still refuse the assist module
  develop.set: refused (develop.set: parameter 'module': module 'overexposed' never sits on a photo history stack)
  develop.updateInteraction: refused (develop.updateInteraction: parameter 'module': module 'overexposed' never sits on a photo history stack)
step 8: close and reopen — thresholds and switch survive
  reopened: enabled=true upper=Some(Float(40.0))
demo: ALL GREEN
```

关键断言（脚本 grep 10 行全中）：历史步数恒 1、Full 标注数 6144 → 9216 严格增、Export 逐位等基线、重开 `enabled=true upper=40.0`。

## 7. 风险

- **scope 面是自有词汇**：`scope_profile` 七名 + `enabled` 开关无上游对应（上游读 histogram 注册表 + dev 开关）；后续 histogram/proof 落地时需复审映射，当前口径已在模块文档与报告偏差 §5.3 钉死。
- **digest 不含 display_aux**：`display.set` 不动 `state_digest`（偏差 §5.13）；若下游出现"digest 不变但渲染变"的困惑，首查 display_aux。
- **denormal 偏离**：产品不设 flush-zero（偏差 §5.5）；AArch64 上游同 no-op，x86 上游 SSE2 腿或有 denormal 邻域差异，门未覆盖该偏离（上游行为差，非本波回归面）。
- **CLUT/HDR 转换腿未转写**：`RgbConverter` 对非矩阵 CLUT 走 lcms2（已转写），但 HDR PQ/HLG 与 CMYK proof 腿 typed 拒绝；当前门全走矩阵臂，lcms2 臂仅 round-trip 自测覆盖；指示色 lcms2 臂同挂账（E-3）。
- **leave-out 腿 current 解析**：leave-out 档产品走 sRGB 缺省而上游走 work info（M-5）；Full 交互管不可达，门零覆盖，后续 histogram/proof 落地时对齐 `work_profile`。

## 8. 自审处置

自审结论头：`FAIL / 3 error + 9 minor`（`.work/gsd/phases/rust-core/waves/B62-review.log`，复审日志原文不改）。

- **E-1（两 `.inc` 清单外孤儿）**：已修。extract.sh 补 `iopprofile_current.inc`（955-978）+ `iopprofile_pipeget.inc`（923-937）2 行，总数守卫 233→235；`--check` 14/14 OK + `--pincheck` OK 复核；LICENSE-AUDIT §25、oracle README、报告 §1.6/§3/§5.12/§9 行数口径同步 14/235。
- **E-2（C 侧恒 active，透传无 oracle 交叉）**：已修（文档诚实化）。TU 头注释 + `run_overexposed` doc + 门注释三处明确"使能活在调度层、透传为产品侧断言"；门内加 Export+禁用 oracle 调用固化 `oracle_off != input`（C 侧恒 active 认知）；报告 §1.6/§2/§6 口径同步。
- **E-3（指示色 alpha 语义未注）**：已修。commit 注释补"alpha 恒 1.0（COPY_ALPHA over 1.0 sources）"；lcms2/CLUT 指示色臂并入 §7 风险（CLUT 腿挂账）。
- **M-1（lcms2/CLUT 门）**：挂账（§7 风险已有 CLUT 腿条目，指示色臂并入）。
- **M-2（键判等收窄）**：已修。`RgbProfileKey` doc 补收窄说明（intent 固定 + 单例下等价）。
- **M-3（digest 文档）**：已修。`state_digest` doc 头补"display assists excluded"。
- **M-4（ONE_INSTANCE）**：已修。DESC 注释补"rides the map key"。
- **M-5（leave-out 腿 work 对齐）**：挂账。leave-out 档 Full 交互管不可达（仅 NONE 档），当前门零覆盖；后续 histogram/proof 落地时对齐 `work_profile`。
- **M-6（gui_attached 腿）**：无动作（自审建议保留）。
- **M-7（注入/准入查找不对称）**：无动作（自审建议挂账 house pattern）。
- **M-8（shim 引证错位）**：已修。`IOP_GROUP_BASIC` 注释改 `src/develop/imageop.h`。
- **M-9（grep 数 12→10）**：已修。报告 §1.7/§6 改 10。
- **M-10（PIPELINE 拒收措辞）**：已修。收窄为 set/updateInteraction。

复核：`cargo test -p lightamer-iop-display --test overexposed_oracle` 4/4（含新增 oracle 恒 active 断言）+ `cargo build -p lightamer-iop-display` 绿 + `cargo fmt --all --check` 绿 + rustfmt 双文件绿 + extract 14/14 + pincheck OK。error 清零，转 PASS 条件满足（复审项即 E-1/E-2/E-3 本节）。
## 9. 验收清单

- [x] `ModuleFlags::DISPLAY_ASSIST` + `PipeState::output_profile` + `colorout` 发布 + `RgbConverter`/`rgb_luminance`（单测全绿）
- [x] `overexposed` 四模式 × 三配色 × Full 门控 × tiling（单测 5 法 + oracle 门 64 组逐位零差）
- [x] 引擎 `NO_HISTORY_STACK` 拒收 + `display.set` + `display_aux` 草稿/真会话持久化 + 重开恢复 + Full 独占注入（单测 + 集成全绿）
- [x] oracle 架：14 清单行 + TU + FFI + 4 门（64 组逐位 + tiling + 透传产品侧断言 + C 恒 active 固化）
- [x] `display-demo` + `rust-b6-display-demo.sh` + CLI 集成测试（全绿）
- [x] 文档五处同步（oracle README + MANIFEST + LICENSE-AUDIT §25 + NOTICE + PIPELINE）
- [x] 全套校验：构建/全测/clippy/doc/fmt/layers/order-sync/no-names/deny/extract×12/演示×6/rust-test.sh 全绿
- [x] `Cargo.lock` 仅内部边；产品纯 Rust；C 只进 oracle；零未提交临时产物
- [x] 自审结论头 + error 清零（§8：FAIL/3+9 → E 全修 + M 修/挂账）
