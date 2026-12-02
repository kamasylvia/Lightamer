# B5-2 报告：colorout / gamma / 自动 RGB↔Lab / 16 位 PNG 探针与整链门

日期 2026-12-02。lane B5-2（omp）。基线钉 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`；
rawspeed `b94b92bf65996b7364b1f62950578fefea1fd299`。起点 HEAD `9acaf49f`。

## 0. 结论

- `colorin → [RGB→Lab] → colorout` 整链对自建 `dt-0217b5f1d5`：CC0 A7R5
  9568×6376 全帧三道硬门全过——16 位 RGB、`mean_lsb = 0.0033`（门 < 1.0）、
  `in_tol = 1.000000`（门 > 0.9999）、三通道均值差 4.6e-8 / 5.0e-8 / 2.5e-8
  （门 < 1/255，且 < 1e-3）。183,016,704 个样本中 99.998708% 逐位相同，
  只有 2365 个（0.001292%）差 1 LSB16，最大差恰 1 LSB16。
- `--with-gamma` 与默认导出字节相同（gamma 正常臂只改 alpha，PNG 写 RGB）；
  两次探针输出逐字节相同（确定性）。`org.darktable` 偏好跑前/跑后 `cmp`
  退出 0。
- 模块级：`colorout` 对对照架覆盖 8 个输出档案（7 个 SDR 内建 + XYZ；intent 0..3）+
  Lab/NONE + CLUT ICC + 缺文件回退，`gamma` 覆盖普通/负/超 1/alpha 变体，
  全部 `max_abs = 0`。整帧/强制分块/流式三路逐字节相等。
- 旁证（A-27，不作门）：Nikon Z8 NEF 8280×5520 同样过同三道门
  （`mean_lsb = 0.0021`，`max = 1 LSB16`，`in_tol = 1.0`）。

## 1. 对齐上游的两处 UP2-a 遗留

- `crates/lightamer-oracle/csrc/chain.c`：中间缓冲 `malloc` → `calloc`（附根因注释：
  demosaic PPG 外圈 3px 不写通道 3、colorin 复制通道 3，脏读曾让 brightest 偶发抖动）。
- `crates/lightamer-color/src/profile.rs`：D65/D50 注释行号改为
  `colorspaces.h:46` / `:43`（实读 `0217b5f1d5` 对齐）。

## 2. `ParamType::Text`

- `lightamer-iop-traits::ParamType` 增 `Text`（additive，其余不变）。
- `lightamer-history::settings`：`(SettingValue::Text(_), ParamType::Text)` 合法
  （含空串）；新增 2 个单测（空串/非空、双向错配）；既有测试全绿。
- `colorin` 的 `FIELDS` 登记 `filename` / `filename_work`（`ParamType::Text`）；
  `colorin_oracle` 的字段数断言 6 → 8。

## 3. 工作空间发布与管线自动 RGB↔Lab

- L0：`PipeState::work_profile: WorkProfile`（`None`/`Builtin(i32)`/`File(Arc<str>)`）；
  `PipeState` 去 `Copy`、保持 `Clone + Debug + PartialEq`，缓存/渲染/流式调用点同步
  `clone()`（尺寸测试上限 152 → 200，新增 24 字节共享槽）。
- L1 `lightamer-color`：
  - `BuiltinProfile` 增 `Rec709`(20)、`ProPhotoRgb`(21)、`DisplayP3`(26)，
    原色/TRC 逐字对齐 `colorspaces.c`；`BuiltinProfile::from_dt_type` 集中类型映射。
  - 新 `transform`：`LabConverter`（矩阵快路径 `decode_rgb → 转置矩阵 → xyz_to_lab` /
    `lab_to_xyz → 转置 matrix_out → encode_rgb`，保留 alpha；非矩阵退回 lcms2
    `cmsFLAGS_COPY_ALPHA`，4 通道 float，双向），`rayon` 按行，提供分离 src→dst 与
    原地（含 stride）接口。
- `colorin`：工作空间放行 20/21/26（HDR 22..=25 仍按类型拒绝），
  `resolve_work_profile` 返回实际生效的 `WorkProfile`（含 Rec2020 回退）并写入
  `state.work_profile`；输入档案 20/21/26 也走 `from_dt_type`。
- L2 `lightamer-pipeline`：`plan_conversions` 只放行 `Rgb↔Lab` 且有工作空间；
  其它空间对/无工作空间仍 `ColorGap`。转换器整轮一次。整帧：受预算临时平面
  （绝不改上游缓存平面）；分块：`treq.factor += 1.0` 让 61 MP 帧走瓦片，
  转换在 `scratch_in` 原地；流式：本片输入原地。新增 4 个管线测试
  （整帧 vs 手算转换器、缓存上游未被污染、分块 vs 整帧逐字节、Hsl→Lab 仍 gap、
  流式 vs 整帧逐字节）。

## 4. `colorout` / `gamma`

- `colorout`：v5 参数（type/filename/intent）、flags TILING、静态 Lab→RGB +
  `colorspaces_for`（LAB→Lab/Lab、NONE→Rgb/Rgb）；矩阵快路径 + 无界 TRC 外推、
  lcms2 回退（XYZ 输出 `TYPE_XYZA_FLT`）；缺失/不支持 ICC 回退 sRGB 并经
  `RenderNotice::OutputProfileFallback` 上报；HDR/显示/软打样/矩阵输入按类型
  `PipeError::Backend`。第四通道与上游一致置 0（矩阵第 4 列为零；lcms 不写
  extra channel、oracle 缓冲零初值，测试钉死）。
- `gamma`：v1 参数（有限校验后忽略）、flags HIDDEN、RGB→RGB、正常 `_copy_output`
  （0..3 复制、lane 3=1.0）、等形/4 通道校验；掩膜/通道显示归 B14。
- 模块级对照（`colorout_oracle.rs` / `gamma_oracle.rs`）全 `max_abs = 0`：
  sRGB/AdobeRGB/LinearRec709/LinearRec2020/Rec709/ProPhoto/DisplayP3/XYZ
  （intent 0..3）/Lab/NONE/CLUT ICC（临时目录手构合法 mft2 档案）/缺文件回退；
  gamma 普通、alpha 0/0.3/1/负/超 1 像素。

## 5. 对照架

- 新增 21 行逐字片段（manifest 片段行 164 → 185，`extract.sh --pins` 实测 185；`--pincheck` OK）：
  colorout 9、gamma 3、iop_profile 转换 6、imageop 2（colorspace 名/实例 id）、
  colorspaces_inline `dt_Lab_to_linearRGB` 1。
- `csrc/colorout_tu.c` / `gamma_tu.c`；`iop_profile_tu.c` 扩到 CPU 转换；
  `chain.c` 增 `input_cst`/`output_cst` 与阶段间
  `dt_ioppr_transform_image_colorspace`（工作空间由 colorin 提交发布），
  新增 colorout/gamma 行；注册表补 REC709/PROPHOTO/DISPLAY_P3 三个内建档案。
- 行为替身（README 已登记）：colorout 提交钉正常导出臂（软打样/色域/HDR 不跑）；
  gamma 掩膜显示不抽；perf 计时器/`dt_cacheline_chunks` 空实现（只喂静默日志）；
  色域检查的 HLG 辅助 stub（不可达）。

## 6. `lightamer-cli develop-probe` 与整链门

### 6.1 命令

```bash
# 我方（release；rawspeed 解码 + 强制 6 模块链，无 gamma）
/usr/bin/time -l target/release/lightamer-cli develop-probe \
  --input "$HOME/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW" \
  --out /tmp/b52-gate/ours.png
# 双跑 + --with-gamma
target/release/lightamer-cli develop-probe ... --out ours-again.png
target/release/lightamer-cli develop-probe ... --out ours-gamma.png --with-gamma

# dt（自建 0217b5f1d5；--configdir/--cachedir/--tmpdir 全独立，跑前/跑后
# `defaults export org.darktable` + cmp 退出 0）
/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-0217b5f1d5/bin/darktable-cli \
  "$SAMPLE" dt.png --out-ext png --core --threads 1 \
  --configdir "$TMP/cfg" --cachedir "$TMP/cache" --tmpdir "$TMP/tmp" \
  --conf plugins/imageio/format/png/bpp=16 \
  --conf plugins/darkroom/workflow=none \
  --conf plugins/darkroom/chromatic-adaptation=legacy

# 判门
target/release/lightamer-cli cmp ours.png dt.png --max-mean 1.0 --min-in-tol 0.9999
```

### 6.2 dt 实际激活的模块表（`-d pipe`，全分辨率同跑）

`-d pipe` 实测导出链为 **7 个模块 + 1 次自动转换**：

```
process  rawprepare   IOP_CS_RAW        465MB
process  temperature  IOP_CS_RAW        581MB
process  highlights   IOP_CS_RAW        581MB
process  demosaic     IOP_CS_RAW -> IOP_CS_RGB  1861MB
process  colorin      IOP_CS_RGB       1861MB
process  finalscale   IOP_CS_RGB       1861MB   (scale 1.0，恒等)
process  colorout     IOP_CS_LAB -> IOP_CS_RGB 1861MB
transform colorspace  CPU [export] colorout 9568x6376: IOP_CS_RGB -> IOP_CS_LAB 'linear Rec2020 RGB'
```

与任务书「精确 6 个强制模块」的差异：`finalscale` 也在链上（全尺寸导出
时 scale=1.0，纯拷贝，不改像素）；我方 6 模块链不含它，门仍过到 ≤1 LSB16。
`-d pipe` 里唯一的 colorspace 转换正是我们实现的「colorout 前 RGB→Lab，
工作空间 = linear Rec2020」——与 `dt_ioppr_transform_image_colorspace` 的
观测完全一致。`--width/--height` 在该 dt-cli 上不存在（usage 报错），
模块表改由全分辨率 `-d pipe` 运行采集（任务书允许「同跑 stderr」的变体）。

### 6.3 我方探针（release，A7R5 9568×6376）

| 项 | 第一次 | 第二次 | `--with-gamma` |
|---|---|---|---|
| 总耗时 | 8936.5 ms | 8795.1 ms（测试轮） | 8624.7 ms（测试轮） |
| 峰值 RSS（`ru_maxrss`） | 2,993,127,424 B = 2.79 GiB | 2,713,632,768 B = 2.53 GiB | 2,926,346,240 B = 2.73 GiB |
| 峰值 memory footprint | 4,314,238,456 B = 4.02 GiB | — | — |

分段（第一次）：rawprepare 1×33.5ms、temperature 1×35.5ms、highlights
1×191.7ms、demosaic **9×** 630.4ms、colorin 1×329.3ms、colorout **4×**
692.6ms。demosaic/colorout 走分块，`colorout` 的 factor+1 策略生效；
61 MP 没有出现三张全帧平面并存。dt 同帧 19.66 s、峰值 RSS 1.92 GiB。

### 6.4 判门数字（`lightamer-cli cmp`，tol = 1/255）

```
A=ours shape=6376x9568x3 dtype=uint16
B=dt   shape=6376x9568x3 dtype=uint16
tol=0.003922 (= 257.000 LSB)
mean_abs_diff=0.00000005 (= 0.0033 LSB8)
max_abs_diff=0.00001526 (= 1.0000 LSB16)
in_tol_fraction=1.00000000
beyond_tol_samples=0
mean_ch_A=[0.3491027981391383, 0.4013283389485547, 0.20541770421356634]
mean_ch_B=[0.3491027523592472, 0.40132838914715524, 0.2054176793531355]
cmp: gates PASS
```

- 硬门 1：16 位、9568×6376、3 通道 ✅
- 硬门 2：`mean_lsb 0.0033 < 1.0`、`in_tol 1.000000 > 0.9999` ✅
- 硬门 3（B5 卡片）：三通道均值差 `4.58e-8 / 5.02e-8 / 2.49e-8`
  （< 1/255 = 0.00392，且 < 1e-3）✅
- 细桶（183,016,704 个样本，numpy 复核）：

  | 桶 | 样本数 | 占比 |
  |---|---|---|
  | 0 | 183,014,339 | 99.998708% |
  | ±1 LSB16 | 2,365 | 0.001292% |
  | ±2 | 0 | 0 |
  | 3–8 | 0 | 0 |
  | 9–16 | 0 | 0 |
  | >16 | 0 | 0 |

  最大差坐标 `(row 12, col 2418, channel 2)`，我方 40、dt 39（1 LSB16）。
- 双跑 `cmp` 文件级逐字节相同；`--with-gamma` 与默认 PNG 逐字节相同。
- 跑前/跑后 `defaults export org.darktable` 两次 `cmp` 均退出 0
  （主跑、`-d pipe` 主跑、旁证 NEF 跑后各复核一次）。
- `#[ignore]` 集成测试 `apps/lightamer-cli/tests/develop_gate.rs` 在
  `--release -- --ignored` 下实跑通过（48.16 s），内含同样的三道硬门 +
  偏好不变 + 双跑/`--with-gamma` 字节相等。

### 6.5 旁证（A-27，只观察）

`Nikon_Z8_raw_14_bit_lossless_compression.NEF`（8280×5520，Bayer）：
`mean_lsb = 0.0021`、`max = 1 LSB16`、`in_tol = 1.0`、三通道均值差
3.2e-8 / 2.6e-8 / 8e-9；偏好不变。不作硬门。

`5G4A9394-compressed-lossless.DNG` 未能跑探针：解码的 pipe 事实给出裁切后
帧（5760×3840），而 rawprepare 的 ROI 按未裁切 raw 尺寸（5900×3936）反推，
`render` 以 `InputMismatch` 类型化拒绝。这是解码/管线的既有裁切口径边界
（A7R5/NEF 的 loader crop 为 0 未暴露），非本波引入；记入偏差/风险。

## 7. 全套校验

逐条实跑（命令与真实结果）：

| 检查 | 结果 |
|---|---|
| `cargo build --workspace --all-targets --locked` | OK（3m05s；末轮编辑后由 `Scripts/rust-test.sh` 的 all-targets clippy 与全测覆盖） |
| `cargo test --workspace --locked -j6` | 全绿；共 55 个测试二进制，0 failed（含 oracle/链/门测试） |
| `cargo test -p lightamer-testkit --test colorin_chain_oracle` ×3 | 3 次全绿（`calloc` 修后 0 抖动；各 2 passed） |
| `cargo test --release -p lightamer-cli --test develop_gate -- --ignored` | 1 passed，48.16 s（A7R5 整链门，含偏好不变） |
| `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -- -D warnings -D clippy::perf` | OK（1m58s） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | OK（2m03s） |
| `cargo fmt --all --check` | OK |
| `cargo xtask layers` | `OK: 30 crates, no layering violations.` |
| `cargo xtask check-order-sync --upstream <dt ref>` | `OK (97 modules, fixture dt-order-679d594f5d.json)` |
| `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `tools/extract.sh colorout --check` / `gamma --check` / `--pincheck` | 全 `OK` / `PINCHECK OK: all dt fragments at 0217b5f1d5` |
| `Scripts/rust-{render,stream,history,session,decode}-demo.sh` | 5 个全 `demo: ALL GREEN`，exit 0 |
| `Scripts/rust-test.sh` | `rust-test: fmt OK` / `rust-test: clippy OK` / `rust-test: tests total passed=1029`（501.58 s，含 doctests） |

## 8. 偏差

1. **`cargo xtask order` / `names` 不存在**：实际子命令是
   `check-order-sync` / `check-no-iop-names`；两者均实跑通过。
2. **`Cargo.lock` 非字面零 diff**：无任何外部包新增/删除/升版（包集合与版本
   零变化），只更新工作区成员 `dependencies` 内部边：`lightamer-cli`
   （+geom/pipeline/iop-raw/iop-color/iop-display）、`lightamer-color`
   （+rayon）、`lightamer-pipeline`（+lightamer-color）。这是任务书要求的
   内部依赖增边的必然结果，已核对无新外部 crate。
3. **dt 实际导出链是 7 个模块，不是 6**：`-d pipe` 显示 `finalscale`
   位于 colorin 与 colorout 之间（全尺寸 scale=1.0，纯拷贝），外加唯一一次
   `IOP_CS_RGB -> IOP_CS_LAB 'linear Rec2020 RGB'` 自动转换。我方 6 模块链
   不含 finalscale，门仍过到 ≤1 LSB16。任务书「精确只跑这 6 个强制模块」
   的实测修正即此。
4. **`--width/--height` 在该 dt-cli 上不存在**（usage 报错）：模块表改由
   全分辨率 `-d pipe` 同跑采集（任务书允许的变体）。
5. **colorout lcms 臂的第 4 通道**：上游 `cmsCreateTransform` 未带
   `cmsFLAGS_COPY_ALPHA`，extra channel 未定义；oracle 输出缓冲零初值，
   lcms 不写它，故可观测值恒 0。Rust 移植显式置 0（矩阵臂同为零），模块级
   逐位门钉死；代码注释与 README 已写明。
6. **`colorout`/`gamma` 标志词汇**：上游 colorout 另有 `ONE_INSTANCE`（与
   `TILING` 同用），gamma 另有 `ONE_INSTANCE`/`FENCE`/`UNSAFE_COPY`/
   `WRITE_PIPECACHE`；本仓库 `ModuleFlags` 未收这些位，colorout 只落 `TILING`、
   gamma 只落 `HIDDEN`。DESC 文档与报告均在此登记，避免误读为全量对位。
7. **`develop-probe` 的 DNG 裁切边界**：`5G4A9394-...DNG` 在 rawprepare
   处被 `InputMismatch` 类型化拒绝（解码 pipe 事实是裁切后 5760×3840，
   rawprepare ROI 按未裁切 5900×3936 反推）。A7R5/NEF 的 loader crop 为 0，
   未暴露此既有边界；非本波引入，见风险。
8. **`ParamType::Text` 的 probe 兼容性**：`iop-color`/`colorin` 的 `FIELDS`
   长度断言同步 6 → 8（唯一受影响的既有断言）。

## 9. 风险与挂账

- **A7R5 整链 2365 个样本（0.0013%）差 1 LSB16**：门通过且余量很大（mean
  `0.0033` vs `1.0`），根因未逐位定位。`[INFERENCE]` 最可能是我方分块
  demosaic（9 tiles）与 dt 整帧 demosaic 的浮点累加顺序差；模块级 256 瓦片
  链与 colorout/gamma 模块级均为 `max_abs = 0`。若后续要求「零差异」，
  先查 demosaic 分块路径。
- **61 MP 探针峰值 RSS 2.79 GiB**（peak footprint 4.02 GiB）：预算
  2.56 GiB 是平面收费口径，RSS 含解码马赛克、分配器高水位与分块 scratch；
  16 GB 机器通过 machine-guard，未触发 9 GB watchdog 线。若后续链更长，
  仍需 `machine-guard --monitor` 伴跑。
- **DNG 裁切口径**（见偏差 7）：非本波范围；建议在 decode/pipe 接口层统一
  `ImageInfo` 的宽高与 rawprepare 的未裁切期望（新 issue 挂账）。
- **`finalscale` 未移植**：当前全尺寸导出是恒等；若后续做缩略/预览尺寸，
  该模块需要另行转写（本波链不依赖它）。
- **lcms 第 4 通道语义**：上游未定义，我们钉 0；若未来上游改带
  `COPY_ALPHA`，模块级门会立刻抓到并需同步。

## 10. 自审处置

独立只读 omp 自审（最终实例；`B52-review.log` 首行即结论，stderr 已分离）：
**`PASS / 0 error + 2 minor`**。隔离白名单生效（审阅者未读本 lane 日志/prompt/tmp，
只读代码/文档/报告并抽查 HEAD~1 改动）。此前两次同类调用在不同 thinking 档位下
遭遇 provider 侧长时间无响应而被终止；另一次 medium 抽查返回 1 minor（其日志已被
最终实例覆盖）；最终实例以 `--thinking medium` 完成，其日志末尾
如实声明未复跑 §7 全套与 §6.4 整链数字。

逐条处置：

- **minor 1（已修，口径核实）**：§5 原写「新增 20 行逐字片段（manifest 164 → 185）」。
  审阅者按 markdown 表行数得 156 → 177（+21），与「164 → 185」（+21）是不同口径；
  实测 `extract.sh --pins` = 185 片段、pincheck guard 也要求 185，故 164 → 185 正确，
  真正的笔误是「20」应为「21」。已改 21 并保留 164 → 185，清单同步。
- **minor 2（已修）**：colorout 的 DESC 注释提到上游 `flags = ALLOW_TILING |
  ONE_INSTANCE`，实现只落 `ModuleFlags::TILING`（gamma 同理只落 `HIDDEN`）。
  在偏差 6 登记 `colorout`/`gamma` 两者的标志词汇缺口，避免误读为全量对位。
- 无 error；审阅者对红线（C 仅在 oracle、禁改清单未动、Cargo.lock 仅工作区内部边）、
  colorout 行点积/TRC/lcms 第 4 通道、gamma `_copy_output`、pipeline `factor+1` 与
  `scratch_in` 原位、`WorkProfile` 发布、`ParamType::Text` 校验与文档一致性
  均给出对位证据。

## 11. 验收清单

- [x] UP2-a 两小修（chain.c `calloc`；profile.rs 注释行号）
- [x] `ParamType::Text` + settings 校验/单测 + colorin `FIELDS`
- [x] `WorkProfile` / `PipeState`（去 `Copy`，调用点同步）
- [x] `lightamer-color` 三款 SDR 内建档案 + RGB↔Lab 矩阵/lcms 转换
- [x] `colorin` 放行 20/21/26、发布 `state.work_profile`（含 Rec2020 回退）
- [x] 管线 `ColorStep` 执行：整帧临时平面 / 分块原位 / 流式原位，
      factor+1，缓存上游不污染，三种路径逐字节相等
- [x] `colorout` CPU 路径（矩阵 + 无界外推 + lcms + sRGB 回退 + notice +
      类型化拒绝）
- [x] `gamma` CPU 正常臂 + 等形/4 通道校验
- [x] 对照架 21 个新片段（185 行 manifest，pincheck 全 OK）
- [x] 模块级对照 `max_abs = 0`（colorout 11 组、gamma 全变体）
- [x] 7/8 模块真瓦片链逐位 0（sRGB + DisplayP3；含/不含 gamma）
- [x] 16 位 PNG `develop-probe` + 单测（量化边界、NaN、双跑确定）
- [x] A7R5 整链三道硬门 + 细桶 + RSS/耗时 + 偏好不变
- [x] `#[ignore]` 集成门测试（release 实跑通过）
- [x] 文档：PIPELINE / oracle README / MANIFEST / NOTICE / LICENSE-AUDIT
- [x] 全套校验（见 §7）
- [x] 独立自审 + 修复（见 §10）
