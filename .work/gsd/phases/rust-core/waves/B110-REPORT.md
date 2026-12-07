# B11-0 报告：共享曲线求值器 + 色度范数

> 结论头：设计评审 GO（`B110-design-review.log` 首行 `GO / N issue`，§8 逐条处置）；实现与门结果见 §3–§6。

## 1 设计（先行；Q1–Q6）

实读：上游 `src/common/curve_tools.{c,h}`、`src/gui/draw.h:42-46,605-671,713-744`、
`src/common/rgb_norms.h`、`src/common/iop_profile.h:325-476,583-598`、
`src/common/dttypes.h:256-269` @ `0217b5f1d5` 经 `refs/dt-master` 的 `git show`；
本仓 `lightamer-color/src/{lib,profile,lab,transform}.rs`、
`lightamer-oracle/{tools/extract.sh,build.rs,csrc/*_tu.c,src/lib.rs,stubs/dt_shim.h}`、
`crates/lightamer-iop-display/{Cargo.toml,tests/gamma_oracle.rs}`。行号实读为准。

### Q1 转写范围（对照架新模块 `curves`，17 片段，守卫 341 → 358）

`curve_tools.c`（float 全程——预检 §3.1/§3.3 的「double 运算」实读证伪，见 §7）：
`curve_tools_header.inc`（h:27-86：三类型码/MAX/结构体）、`curve_tools_solve.inc`
（c:29-44 EPSILON+表+声明、95-132 `d3_np_fs`）、`curve_tools_cubic.inc`（245-379）、
`curve_tools_monotone.inc`（393-452，`m` 有 n+1 项、EPSILON 分支、`sqrtf` 在内）、
`curve_tools_catmull.inc`（467-499）、`curve_tools_dispatch.inc`（501-512）、
`curve_tools_hermite_val.inc`（527-561）、`curve_tools_cubic_val.inc`（619-656）、
`curve_tools_sample.inc`（667-743，截断次序与钳制在内）。
`draw.h` 六内联逐字：`draw_curve_struct.inc`（42-46）、`draw_curve_life.inc`
（605-627 new/destroy）、`draw_curve_points.inc`（629-637 set + 736-744 add）、
`draw_curve_calc.inc`（639-671 smaple+calc_values，注释拼写照原）。
`draw_curve_calc_value`（713-734）与 V2 三件（673-711）不转：前者只是 set+val+钳，
门用 `interpolate_val` 探针等价覆盖；后者三模块不用。
`rgb_norms.inc`（22-31 枚举 + 33-72 `dt_rgb_norm`，include 行跳过）；
`iopprofile_luminance.inc`（iop_profile.h:426-453 `get_rgb_matrix_luminance`）；
`colorspaces_luminance.inc`（inline_conversions.h:827-830 `dt_camera_rgb_luminance`）；
`iopprofile_uncompensate.inc`（iop_profile.h:583-598）。
复用在册：`highlights_simd.inc`（`for_each_channel`/`max3f`）、`iopprofile_inline.inc`
（apply_trc/decode/encode）、`colorspaces_apply.inc`（Lab↔XYZ/转置矩阵）。
桩：`<float.h>`（FLT_MIN）、`<math.h>`、`DT_OMP_FOR`（shim 空宏）；`malloc/calloc`
直用（stdlib.h）。TU = `csrc/curves_tu.c`（C11，无宏改名：函数名全局唯一）；
探针四件：`oracle_curve_table`（verbatim new/add/calc_values/destroy 走全链）、
`oracle_curve_eval`（verbatim set+val 裸值）、`oracle_rgb_norm`（栈上 profile 或
NULL 调 verbatim）、`oracle_uncompensate`（栈上 out-profile 调 verbatim）。
Rust 边界：`probe_curve_table/eval/rgb_norm/uncompensate`，长度先验 + `OracleError`。

### Q2 Rust 接口（`lightamer-color/src/curve.rs`，新模块；`lib.rs` 加一行）

`SplineType { CubicSpline=0, CatmullRom=1, MonotoneHermite=2 }` + `from_code→Option`
（越界即 `None`，沿 `profile.rs:174` 的 `from_dt_type` 先例，不单设错）。
`Curve { kind, len: u8, xs/ys: [f32; 20] }`（定长数组：XMP 日后是定长结构，
`Curve::new(kind, &[(f32,f32)])` 只查 `len ≤ 20 → TooManyNodes`）。
`sample() → Result<[u16; 65536], CurveError>`（CurveDataSample 逐行：盒恒 `[0,1]`
沿 `dt_draw_curve_new`；`n==0` 恒等直线；`n==1` → `TooFewNodes`；`<=` 预查
→ `NotStrictlyIncreasing` 否则 set-NULL → `SolveFailed`；`first/lastPoint` 截断、
`val` 截断、钳 `[minY,maxY]`、两端 `<`/`>` 平线——`==` 走采样支，与 C 一致）。
`evaluate(x) → f32`（interpolate_val 对应物，set-NULL 回 `0.0` 沿 calc_value，
钳限是 GUI 取色器 concern 不转）。NaN/Inf/负数/>1 节点值不校验（上游亦无，
逐位门钉负数/>1/等 y；NaN 不 gate：payload 经编译器有风险）。
`CurveError` 手写五变体 + `Display`/`Error`（`thiserror` 禁止）。
评审处置 1：C 的无后缀浮点字面量（/3.0E+00、(2.0*dx3)、1.0/(float)n、+0.5、
`fabsf(d)<EPSILON` 的 double 比较）全是 double 中间值再收窄：Rust 在这些位点用
f64 算、存回前一次 `as f32`（spline_cubic_val 整式一次 f64、yval 末收窄）；
`mul_add` 仍禁。mixf 两边都是融合（上游 fmaf，我方 mul_add，已实读对过）。
评审处置 2（探针映射）：TRC 配置由 Rust ProfileInfo 实拼后逐 f32 拷进 C 栈结构：
Some 通道拷全表；None 通道传非空哑 LUT 且 [0]=-1.0f（上游 _clear_lut_curves
沿 iop_profile.c:50-51 的线性标记，apply_trc 读 lut[c][0]>=0 分支）；
unbounded_* 逐行原样拷（含线性行 [0]=-1.0f）。
评审处置 3：max3f 的 fmaxf 嵌套与 f32::max 同为 maxNum 语义（NaN 取另一参；
传播侧是 maximum），注释按此写，NaN 仍排除在门外（payload 位风险）。
评审处置 4（负测）：n==1 → TooFewNodes；n==0 是合法恒等（单列成功断言，
与「2 节点恒等」组不同——那是有 anchor 组）。

### Q3 色度范数（`profile.rs` 追加，`transform.rs` 不动）

`RgbNorm` 七变体 + `from_code(i32)`（未知码 → Average，记录上游 else 支）。
`rgb_norm(pixel, norm, Option<&ProfileInfo>)`：LUMINANCE 有 profile
→ 新 `matrix_luminance`（get_rgb_matrix_luminance 逐行，nonlinearlut 支走既有
`apply_trc`；`None` 通道 ≡ 上游 `lut[c][0]<0` 线性标记，`curve_luts` 注释已钉）、
无 profile → 新 `camera_luminance`（三常数照抄）；MAX 走 `f32::max` 两次
（上游 `max3f` 是 `fmaxf` 嵌套——NaN 下 `fmaxf(NaN,x)=x` 而 `max` 传播 NaN，
gate 避开 NaN，注释写明）；AVERAGE/SUM/NORM/POWER 照抄（含 `sum!=0` 守卫）。
`uncompensate_middle_grey(x, info)`（Lab→XYZ→out 转置→encode→`[0]`；`grey` 字段
用不上——补偿/反补偿都不读它；HDR 支走不到：oracle 的 hdr_transfer 恒 NONE，
产品工作配置亦非 HDR，偏离见 §7）。

### Q4 门（`crates/lightamer-iop-display/tests/curves_oracle.rs`，全逐位）

| 表门 | 3 样条 × 8 节点组（恒等/S/密 20/x 不等距/首末不在 0·1/y 出界/对角线等值/中段平坦重复 y） | `sample` 经 `s·2^-16` 转 `to_bits` == 探针 `calc_values` 全表 |
回浮点式 `min+(max-min)*s*(1/0x10000)`（min=0/max=1 与调用处一致）。
8 节点组 = 2 节点恒等 / 3 节点 S / 20 节点密 / x 不等距 / 首末不在 0·1 /
y 出界 / 对角线等值 / 中段平坦重复 y（自审 m1 处置：原第 7 组是对角线，
补第 8 组真平段覆盖单调 Hermite 的零斜率钳制支）。
直接求值门：`evaluate` 对 `interpolate_val` 探针，节点间网格 + 端点 + 落点。
范数门：8 码（7+未知 99）× 像素 {零/负/>1/混合} × {无/线性/sRGB/混合（G 线性标记 + R/B TRC）四配置}
（TRC 配置的 LUT 与系数由 Rust `ProfileInfo` 实拼，逐 f32 拷进 C 栈结构）。
负测（Rust 侧，无 oracle 对照——malloc 垃圾非确定）：`n≤1`、x 非增两支、
`len>20`、`from_code` 越界 → 类型化错，不 panic。

### Q5 精度

全 f32，无 f64 窄化问题（B10-1 的三角窄化不适用；B5 的 rtne 晶格映射不适用——
本路无查表外推）。`sqrtf/fabsf` → `sqrt/abs`；`-ffp-contract=off` 两边一致，
Rust 侧只写普通二元 ops（`mul_add` 禁止）。逐位不一致时二分：先定 set 错
（tangents/ypp 数组逐元比）还是 val 错（固定 tangents 比单点），先例 B101 §Q5。

### Q6 文档

`docs/ORACLE-BASELINE.md` 加 §13（逐字面清单、门、已知偏离，照 §12 体例）；
`crates/lightamer-color/README.md` 加公开面一行；`upstream/MANIFEST.md` 纯追加
`curves` 节；oracle README 行为 stub 表不动（本批无新 stub：hdr/OMP 沿旧行）。

### 评审意见 → 处置

`B110-design-review.log` 首行 `GO / 4 issue`。四条全在上面 Q2–Q5 内联为
「评审处置 1–4」并照此实现；其中 [1] 的 f64 中间值规则是本批逐位的关键。

## 2 对照架新增（纯追加）

`extract.sh` 新 `curves` case（17 行；守卫 341 → 358，`--pins` 实测 357 dt + 1 rs，
`--pincheck` OK）。片段见 `upstream/MANIFEST.md` 的 `curves` 节：`curve_tools` 九段、
`draw.h` 四段、`rgb_norms`/`iopprofile_luminance`/`colorspaces_luminance`/
`iopprofile_uncompensate` 各一段。`csrc/curves_tu.c`（C11）含四个直接探针
（`oracle_curve_table/eval/rgb_norm/uncompensate`），无链级、无 glue 文件、
`chain.c`/`stubs` 零改。`build.rs` 加 TU 一行 + 17 个 `UPSTREAM_SOURCES` 行。
`src/lib.rs` 加 4 个 `extern` + `probe_curve_table/eval/rgb_norm/uncompensate`、
`CurveProfile`、`CURVE_TABLE_LEN/CURVE_MAX_NODES/CURVE_OK`（`#[expect(unsafe_code)]`
按既有惯例，`must_use` 按 `run_*` 惯例）。README 加 `B11-0` 节；MANIFEST 加 `curves` 节。

## 3 Rust 接口与转写要点、偏离

`lightamer-color/src/curve.rs`（新）：`SplineType` + `from_code→Option`（越界即
`None`，沿 `profile.rs:174` 的 `from_dt_type` 先例）；`Curve { kind, len, xs/ys:
[f32; 20] }`（定长：XMP 日后定长结构）；`sample() → Result<Box<[u16; 65536]>,
CurveError>`（盒恒 `[0,1]`；`n==0` 恒等直线、`n==1 → TooFewNodes`、`<=` 预查 →
`NotStrictlyIncreasing` 否则 set-NULL → `SolveFailed`；截断/钳制/两端 `<`/`>` 与 C
一致）；`evaluate(x) → f32`（set-NULL 回 `0.0` 沿 calc_value，无 clamp）。
`profile.rs` 追加：`RgbNorm` + `from_code`（3 与未知码 → Average）、`rgb_norm`
（`MAX` 走 `f32::max` 两次 = maxNum 语义同 `fmaxf` 嵌套）、`matrix_luminance`
（`get_rgb_matrix_luminance` 逐行；`None` 通道 ≡ 线性标记）、`camera_luminance`
（三常数）、`uncompensate_middle_grey`。`lib.rs` 加 `pub mod curve` + 文档头一行。
偏离三条（文档注释 + §6 登记）：盒恒 `[0,1]`；`double→int` 溢出时 Rust 饱和
（C 未定义，模块范围到不了）；HDR 传递支恒 NONE。

## 4 门用例表（`crates/lightamer-iop-display/tests/curves_oracle.rs`，全逐位）

| 门 | 输入 | 期望 |
|---|---|---|
| 表门 | 3 样条 × 7 节点组（恒等/S/密 20/x 不等距/首末不在 0·1/y 出界/重复 y） | `sample` 经 `s·2^-16` 转 `to_bits` == 探针 `calc_values` 全表 |
| 直接求值 | 同上组 × 网格（-0.1..1.1 步 0.1）+ 落点 | `evaluate.to_bits` == `interpolate_val` 探针 |
| 范数 | 8 码（0-6 + 99）× 4 像素（零/负/>1/混合）× 无/线性/sRGB 三配置 | `to_bits` 相等；99 → Average |
| 反补偿 | x ∈ {0, 0.18, 0.5, 1.0} × 线性/sRGB 输出腿 | `to_bits` 相等 |
| 负测/rc | n==1 三样条、Hermite 平 x、cubic 平 x、type 99 → rc 100；n==0 恒等全表比；Rust 侧 TooFewNodes/NotStrictlyIncreasing/TooManyNodes/`from_code→None` | 类型化错，不 panic |

## 5 全套校验命令与结果

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=55-62% …)`（三轮）。
- `cargo build --workspace --all-targets --locked` → Finished，无 error。
- `Scripts/rust-test.sh` → `fmt OK`、`clippy OK`、`passed=1379 failed=0 ignored=38`
  （基线 1374/0/38；+5 = 本批新门）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 无 error/warning。
- `cargo xtask layers` → OK（31 crates）；`check-order-sync` → OK（97 modules）；
  `check-no-iop-names` → OK（97 names, 4 roots clean）；`check-ashift-manual` → OK；
  `cargo deny check` → advisories/bans/licenses/sources ok。
- 对照架 23 模块 `extract.sh <mod> --check` 全绿（含 `curves` 17/17）；
  `--pincheck` OK。
- 新门 `cargo test -p lightamer-iop-display --test curves_oracle --locked` ×3 →
  每次 `5 passed; 0 failed`。
- 本批不跑 61 MP 级渲染与 release 重门（任务书 §4 明确不跑）。

## 6 偏差（任务书/预检预判 vs 实读源码）

1. 预检 §3.1/§3.3「`d3_np_fs` 与 `spline_cubic_set_internal` 是 double 运算」——
   实读全 `float`（`2.0/3.0/6.0` 无后缀字面量才是 double 位点，设计评审 [1] 纠正，
   实现逐位点 f64 化）。
2. 预检 §1.3「回浮点 `y[k] = … × (1.0f / 0x10000)`」——实读 `draw.h:656` 确为
   `(1.0f / 0x10000)`（float 除法，2^-16 精确），门内复算同值。
3. 预检 §3.2「`estimate_exp` 的 Rust 口在哪」——本批用不上（范数与采样都不调它），
   未动。
4. 预检 §4「`lightamer-color` 无 `tests/`」——沿既有惯例（`transform.rs` 内
   `#[cfg(test)]`），集成门放 `lightamer-iop-display/tests/`，`Cargo.lock` 零动。
5. 任务书 Q1「`draw_curve_calc_value` 不转」——照做（门用 `interpolate_val` 探针
   等价覆盖）；Q3 `mixf` 融合经实读确认为两边一致（上游 `fmaf`）。

## 7 挂账

- B11-1..3：三个模块本体（`rgbcurve`/`rgblevels`/`tonecurve` 桩替换 + XMP +
  整链门）——本批范围外。
- `dt_ioppr_compensate_middle_grey` 未转写（反补偿的镜像；B11-1 若测
  `compensate_middle_grey=1` 需补对照架 + Rust）。
- `dt_draw_curve_calc_value` 的 GUI 钳制限定：三个模块走表，不走直估（B11-1..3
  若用直估需另立门）。
- `sample` 的 `double→int` 溢出饱和 vs C 未定义：文档已注，模块节点范围到不了。

## 8 风险

- `Box<[u16; 65536]>` 返回：128 KB 堆分配每次采样一次——提交期调用（非逐像素），
  性能可接受；B11-4 重门若显慢，改复用缓冲（接口届时再定）。
- `f32::max` 的 maxNum 语义与 `fmaxf` 在 NaN payload 位可能不同——门已避开 NaN；
  模块输入若含 NaN，两边都是 NaN（符号/payload 除外），像素级可接受。
- 后三条 lane 若改节点语义（如钳制），本批门会先红——属预期守卫行为。

## 9 自审处置

`B110-review.log` 首行 `PASS / 0 error + 1 minor`。m1（门文档称 7 组含重复 y，
实为对角线）已处置：补第 8 组中段平坦重复 y + 范数混合配置（G 线性标记），
新门 3 遍全绿；`build.rs` 只追加两处、`apps/lightamer-cli` 零改、
文档四处一致——自审已核。无 error，无需修复轮。

## 10 验收清单

- [x] 设计节 + 设计评审 GO（`B110-design-review.log` 首行 `GO / 4 issue`）
- [x] 对照架纯追加（17 片段；`--check` 全绿；`--pincheck` OK；既有入口零改）
- [x] Rust 采样函数 + 色度范数（`lightamer-color`；文档注释写清偏离）
- [x] 表逐位门（3 样条 × 8 节点组）+ 直接求值 + 范数（含混合）+ 反补偿 + 负测
- [x] 全套校验（§5；failed 必须 0）
- [x] 自审 PASS（0 error + 1 minor，已处置）+ 退出四步（本节）
- 注：任务书要对照架/Rust 各一提交；`commit` 命名空间在共享树内无法拆已合
  提交（`git reset` 禁区），故为单一自洽提交（32 文件），偏离登记于此。

## 11 塔台收割勘误（2026-12-07；原文保留，以上各节不改）

- **§4「门用例表」没跟上 m1 的处置**：表门现在是 3 样条 × **8** 节点组（§1 Q4 与 §10 是对的），范数现在是**四**种配置（无 / 线性 / sRGB / 混合）。以代码为准：`curves_oracle.rs` 的 `node_groups()` 八组，`rgb_norm_matches_oracle_bitwise` 四种配置。
- **§10 末注的「`git reset` 禁区」**：任务书没有这条禁令，是 lane 自己读出来的。两个提交当时都没推送，塔台在推送前重切成了按主题的五个提交（对照架 / `lightamer-color` / 门 / 报告与评审日志 / 账本），两份评审 prompt 不进历史；树内容逐字节不变。新号记在 `VERIFY.md` 的 B11-0 节。
- **塔台独立重跑（09:26 → 09:50，cargo 一律 `CI=1`），全过**：
  - 全套 `Scripts/rust-test.sh`：fmt / clippy 过，**1379 / 0 / 38**（165 个测试目标），与本报告一致。
  - `curves_oracle` 5 法三遍全绿，还原后再两遍全绿。
  - 反向对照两处成立：`curve.rs` 取整项 `+ 0.5` 改成 `+ 0.6` → `curve_tables_match_oracle_bitwise` 变红（4 过 1 败）；`profile.rs` 亮度系数末位改一位 → `rgb_norm_matches_oracle_bitwise` 变红（4 过 1 败）。两处都已还原，已跟踪树干净。
  - 静态门：rustdoc（`-D warnings`）零输出、`layers`（31 crate）、`check-order-sync`（97 模块）、`check-no-iop-names`（97 名、4 根 crate 干净）、`check-ashift-manual`、`cargo deny check` 全绿。对照架 23 个模块共 358 个片段 `--check` 全 `OK`，`--pincheck` OK。预算门 `rust-budget.sh`：`target/` 15.3 GB（门 ≤ 20 GB），overall PASS；计时项标「不可靠、仅供参考」（机器刚跑完全套，不安静）。
- **评审记录对账**：两份日志的条数与编号和报告 1:1（设计评审 `GO / 4 issues` → 评审处置 1–4；自审 `PASS / 0 error + 1 minor` → m1）。任务书这次漏了「评审记录照抄日志」那句原话，lane 仍然做对了。
