# UP3-2 报告：对照架、锚点、rawspeed 与三处 Rust 数值/网格追平 `932be3daa`

- 日期：2026-12-14
- lane：UP3-2（omp 执行；修正案 A-42）
- 开工 HEAD：`9f2c22cb`（跟踪面干净，已核）
- 开工时刻：15:08 左右；收工时刻见文末
- 跟踪 issue：#51（提交尾注 `refs #51`）
- 参考克隆：`LIGHTAMER_DT_REF=<spike>/refs/dt-master`（只读，未写；`932be3daa` 与 `0217b5f1d5` 两钉对象都在）
- 全程未装软件；未读图；未列/读用户照片库目录（样张只按文件名点读）；未碰 `../darktable`、`../darktamer`、`external/lensfun`；未 `git push`。

## §0 摘要

- 对照架整批换钉到 **darktable `932be3daa`**（479 行清单：473 行 dt 新钉 + 5 行 `flip` 停旧钉（`pending=UP3-3`）+ 1 行 rawspeed 新钉），新增 verbatim 片段 `sum3f.inc`（`src/common/math.h:31-42`）；13 个已抽片段字节更新、其余逐字节不变。
- `external/rawspeed` 子模块切到 **`0247e2382cabbb3bb3f74b482e208e027a6c41b8`**；强制重编后 `OUT_DIR/cameras.xml` 与新子模块文件 sha256 相同（`eb83b66d…`）；8 个 CC0 样张升级前后解码平面 sha256 **逐字节一致**（7 个可解；`IMG_4276.CR3` 两钉都不走 rawspeed，`NotRaw`，如实记未量）。
- 三处 Rust 改动落地：`xyz_to_lab` 暗部改乘 `1/116` 的舍入倒数；`rgb_norm` 的 `None`/`Average` 改乘 `DT_ONE_THIRD`（`0x3eaa_aaab`）；`lens` 网格求值改逐像素（16 字节对齐栈缓冲）。三项反向对照各自实跑 RED，还原后 `git hash-object` 与原值一致并复跑 GREEN。
- 锚点同步 169 处（40 个文件；三个 `flip` 待办文件的 14 处留给 UP3-3）；现行基线字符串（模块头注、README/DECODE/PIPELINE/fixtures、NOTICE 现行段、13 个测试文件里 28 处旧二进制名）全部换新钉。
- 验证：`extract.sh --check` 479/479 `OK`、0 `SKIP`；`--pincheck` 退出 0（5 行等待）；相关 8 个 crate 一次联跑全绿（73 段，766 passed / 0 failed / 18 ignored，rc=0）；静态门 7 项全 exit 0；两道 22 MP 基线门（`curves_chain`、`blend`）对着新钉 `dt-932be3daa` 通过；偏好域 before/after 逐字节相同。
- 一处按上游行为更新 golden：oracle 自己 `lens_fisheye` 的像素哈希（逐像素求值改变了 step-1 行结果），旧值 `0x9929ff3ee03a1b15` → `0x704ad18476f38227`；黄金值只随上游行为走，不是为过门放宽。

## §1 对照架重抽与 TU 修复清单

### 1.1 `tools/extract.sh`

- `NEW_PIN=932be3daa`；清单总行守卫 `478 → 479`。
- 换钉规则：每个 dt 行按 `git diff -U0 0217b5f1d5 932be3daa` 的 hunk 映射行号（与塔台 `moves.txt` 逐行对照，96 条可直接比对的行 0 分歧；其余为合并区间），blob 用 `git rev-parse 932be3daa:<path>` 现取。
- 5 行变了内容的 `flip` 片段保留 `0217b5f1d5` 与原 blob/行号，末尾 `|pending=UP3-3`：`flip_corners.inc` 56-69、`flip_backtransform.inc` 183-212、`flip_distort.inc` 214-281、`flip_roi_in.inc` 315-350、`flip_process.inc` 354-370。
- 6 行内容未变的 `flip` 行升新钉并随文件重定位：`flip_types.inc` 44-49、`flip_roi_out.inc` 299-313→384-398、`flip_commit.inc` 410-425→483-498、`flip_pipe.inc` 427-440→500-513、`flip_buffers.inc` 881-929、`flip_orientation.inc` 139-155,644-647。
- 1 行 rs：`shift_dcraw.inc` → `0247e2382…`（blob `f349c81a…`、143-170 不变）。
- 新增 `dt|932be3daa|src/common/math.h|93c0356d…|31-42|sum3f.inc`，归 `colorin` 模块清单。
- `--pincheck` 放行 `pending=UP3-3` 并计数，其它 pending 值/非 `NEW_PIN` 仍 FAIL；总数不是 5 也 FAIL；成功输出 `PINCHECK OK: all non-waiting dt fragments at 932be3daa (5 waiting on UP3-3)`。

### 1.2 重抽结果

- 重抽全部 29 个模块后，`upstream/*.inc` 共 471 个文件；工作区里字节变化的只有 13 个（与塔台 `overlap.txt` 的 18 行去掉 5 行 `flip` 一致）+ 新增 `sum3f.inc`：
  `highlights_bspline`、`demosaic_tiling`、`colorin_process`、`colorspaces_apply`、`colorspaces_xy`、`vector_ops`、`vector_sin`、`iopprofile_outpipe`、`lens_grid`、`rgb_norms`、`mask_path_pts_border`、`mask_path_falloff_roi`、`blendif_lab_to_lch`。
- `--check`：479 行全 `OK`，`DIFFERS=0`，`SKIP=0`。
- 边界亲核：每个变动区间都用 `git show 932be3daa:<path> | sed -n` 看首尾行（如 `lens_grid` 1104-1394 起于 `// lensfun is asked only at every step-th pixel`、止于 `_lens_grids` 的收尾 `return c;`；`colorspaces_apply` 26-111 覆盖 `dt_apply_transposed_color_matrix` 到 `dt_Lab_to_XYZ` 收尾）。MANIFEST 的细分区间按 top-level 逗号解析后重映射；4 个“清单比抽取值更细（跳过空行/非 C++ 段）”的条目（`demosaic_types`、`iopprofile_inline`、`mat3inverse`、`lens_grid`）在旧钉上同样存在，属既有约定。

### 1.3 TU 编译依赖

- `build.rs`：`UPSTREAM_SOURCES` 增 `"upstream/sum3f.inc"`。
- 6 个 TU 在首个使用点之前加 `#include "sum3f.inc"`：
  `colorin_tu.c`（`colorin_process.inc` 前）、`colorspaces_tu.c`（`colorspaces_xy.inc` 前）、`curves_tu.c` / `rgbcurve_tu.c` / `rgblevels_tu.c` / `tonecurve_tu.c`（`rgb_norms.inc` 前）。
- `highlights_tu.c`：`#include "highlights_segmath.inc"` 从 `:76` 移到 `:72`（`highlights_bspline.inc` 之前）——`highlights_bspline` 现在调 `dt_fast_hypotf`，其定义在 segmath；改后行号：segmath 72、bspline 73、bilinear 74、noise 75、poisson 76。
- `blendif_lab_tu.c`：在 `blendif_lab_to_lch.inc`（:74）前加 `mask_fast_hypot.inc`（:73）——`static inline`，不新增全局符号；`DT_OMP_DECLARE_SIMD` 已由 shim 提供（`stubs/dt_shim.h:73`）。
- `stubs/dt_shim.h`：`vector_ops.inc` 已删 SSE 分支，全仓 `.inc` 再无 `_mm_`/`__m128` 使用者（只剩 `demosaic_ppg.inc:204` 的注释 `// _mm_sfence();`），删掉 `#ifdef __SSE__ #include <xmmintrin.h> #endif` 并改写注释（原 `math.h:506-536` 锚点随之消失）。
- `CI=1 cargo test -p lightamer-oracle --no-run --locked`：编译 + 链接零 `warning`、零 `duplicate symbol`；`cargo xtask check-oracle-symbols` = `3 archives, 522 global symbols, no duplicates`。

### 1.4 `upstream/MANIFEST.md`

- 头注：dt 全清单 `932be3daa`，5 个 `flip` 等 UP3-3；rawspeed `0247e2382…`。
- 195 行 blob/行号按新钉重算（`git diff` +205/−205 行级）；5 行 `flip` 保留旧 blob/行号并标 `, *pending UP3-3*`；新增 `sum3f.inc` 行。
- ashift 节的散文行号（`ashift.c` 是唯一带散文引用的变动路径）随 hunk 映射更新：1342-2997→1347-3002、1129-1191→1134-1196、3504-3567→3509-3547、3499→3504、5771→5720（首尾各按新文件实读核对）。

## §2 rawspeed 升级与 8 样张解码 sha256 对照

- 切换：`git -C external/rawspeed checkout --detach 0247e2382cabbb3bb3f74b482e208e027a6c41b8`，`rev-parse HEAD` 同值。superproject gitlink 在两个钉上分别是 `b94b92bf…`（旧）与 `0247e2382…`（新，`git ls-tree 932be3daa src/external/rawspeed` 亲核）。
- 强制重编：`touch crates/lightamer-decode/build.rs` 后重跑构建；`OUT_DIR`（`target/debug/build/lightamer-decode/109b0f40519b1142/out`）内 `librawspeed.a` mtime 15:29、`rs-oracle` 15:33，确认 cmake 重编；`cameras.xml` 742,688 B（旧 741,763 B），sha256 **`eb83b66d086b864c16d2f0d643f99dd721f9958d624abf47e677569457438be7`**，与 `external/rawspeed/data/cameras.xml` 相同。`ILX-LR1` 在新旧两份里都存在（旧钉也有，故该条只能证明文件是新的、不能当差异判据；以 sha256 相同为准）。
- 解码探针（临时 `#[test]`，升级前后各跑一次，提交前已删）：整幅马赛克平面按 `u16`/`f32` 小端逐字节 `shasum -a 256`。

| 样张 | 平面 | 样本数 | 升级前 sha256 | 升级后 |
|---|---|---|---|---|
| `7RM5-LosslessCompressedLarge.ARW` | u16 | 61,005,568 | `e4cc49cc…37ad7c4` | 同 |
| `5G4A9394-compressed-lossless.DNG` | u16 | 22,118,400 | `5c453dc0…5ffed1b` | 同 |
| `DSCF0021.RAF` | u16 | 39,814,656 | `7de8a4de…a5933f` | 同 |
| `Fujifilm-GFX100S-14bits-uncompress-4_3.RAF` | u16 | 101,756,928 | `2cee0b7b…d41a3e09` | 同 |
| `Panasonic_DC-S9_ISO200_3_2.RW2` | u16 | 24,160,256 | `59a8a70c…d4754d` | 同 |
| `ColorChecker.ARW` | u16 | 61,005,568 | `fe54008c…f18eb7` | 同 |
| `Nikon_Z8_raw_14_bit_lossless_compression.NEF` | u16 | 45,705,600 | `84d2e9d2…1776720` | 同 |
| `IMG_4276.CR3` | — | — | `NotRaw`（rawspeed 无 CR3 解码器） | 同（未量） |

- `CI=1 cargo test -p lightamer-decode --locked`：11 个测试段全绿（合计 97 passed / 0 failed）。

## §3 三处 Rust 改动与三项反向对照

### 3.1 改动

1. `crates/lightamer-color/src/lab.rs:35`：`(KAPPA * x + 16.0) / 116.0` → `(KAPPA * x + 16.0) * (1.0 / 116.0)`（上游 `dt_XYZ_to_Lab` @ `colorspaces_inline_conversions.h:49`，旧锚 `:163`）。附一行 why 注释。
2. `crates/lightamer-color/src/profile.rs:746-757`：新增 `const DT_ONE_THIRD: f32 = f32::from_bits(0x3eaa_aaab); // 0x1.555556p-2f`；`RgbNorm::None | RgbNorm::Average` 改 `(p0+p1+p2) * DT_ONE_THIRD`（上游 `mean3f`，`math.h:31-42` + `rgb_norms.h:53,72`）。仓内无其它由 `rgb_norms.h` 转写来的 `/ 3.0`（`highlights/lch.rs` 的 `/ 3.0` 是 `lch.c` 自己的 `(R+G+B)/3.0f`，不动）。
3. `crates/lightamer-iop-geom/src/modules/lens/grid.rs:113-144`：`eval` 的非暗角臂改为逐像素 `apply_subpixel_geometry((x + k) as f32, y as f32, 1, 1, &mut scratch.0)`，循环外一个 `#[repr(C, align(16))] struct Aligned6([f32; 6])`（`k=1` 时 `&mut out[6..]` 偏移 24 B 不对齐，`Modifier::check_aligned` 会拒）；入口 `assert!(out.len() >= n*6)`；暗角臂未动（上游未改）。
- 测试覆盖：现有 `camera_matrix_path`/`synthetic_*` 走 `output_rgb=true` 的 `_process_rgb_matrix`，**不经过 `dt_XYZ_to_Lab`**；新增 `lab_output_matrix_path_is_bitwise_in_the_dark_leg`（`output_rgb=false` 的 Lab 臂 + 0…0.02 暗部渐变，64×64）补上这一腿。`rgb_norm_matches_oracle_bitwise` 的既有样本 `[-0.2, 0.1, 0.3]` 足以区分除/乘（见 3.2）。`lens_oracle` 的 `pixels_fisheye_and_compact` 走 step-1 网格的整行求值（n=64），足以区分整行/逐像素。

### 3.2 反向对照（每项：改回旧式 → RED → 还原 → hash 一致 → GREEN）

| # | 临时改回 | 变红的门与原始读数 | 还原后 |
|---|---|---|---|
| 1 | `lab.rs` `/ 116.0` | `colorin_oracle::lab_output_matrix_path_is_bitwise_in_the_dark_leg`：`max_abs=7.6293945e-6`（`mean_abs=7.237e-8`），`left 7.6293945e-6 vs right 0.0`，FAIL | `git hash-object` = `04ebece9…add43`（同改动后原值）；`colorin_oracle` 7/7 绿 |
| 2 | `profile.rs` `/ 3.0` | `curves_oracle::rgb_norm_matches_oracle_bitwise`：`code 0 pixel [-0.2,0.1,0.3,0.5]` 位型 `1032358025` vs `1032358026`（`0x3d888889` vs `0x3d88888a`，1 ulp） | hash = `8f1154d4…55ec6`；`curves_oracle` 5/5 绿 |
| 3 | `grid.rs` 整行 `apply_subpixel_geometry(x, y, n, 1, out)` | `lens_oracle::pixels_fisheye_and_compact`：`fish: lane 16 differs (ours 9929ff3ee03a1b15 vs theirs 704ad18476f38227)`，FAIL | hash = `94d75864…766e3`；`lens_oracle` 22/22 绿 |

- 反向对照 3 同时解释了 golden 更新：oracle 自己的 `lens_fisheye` 断言也随上游逐像素改动从 `0x9929ff3ee03a1b15` 变为 `0x704ad18476f38227`（`crates/lightamer-oracle/tests/lens_oracle.rs`，附一行 why 注释）。只改这一条 fish 黄金值；`scale-1.2`/`tca-override`/`target-fisheye`/暗角四档等哈希经实跑仍逐值不变（step-8 网格每次只取单像素，不受影响）。

## §4 锚点与现行字符串同步

- 上游行号锚点：按 `moves.txt` 的 183 条，应用 **169 条 / 40 个文件**；跳过 14 条待 UP3-3 的三处（`flip/mod.rs`、`flip_tu.c`、`pipeline/tests/mask_transform.rs`）。脚本对单行锚点用 `(?![\d-])` 边界、对区间用 `(?![\d])`，逐文件计数，唯一未命中的是随 `xmmintrin` 注释一起删掉的 `math.h:506-536`（有意）。
- 另补两处塔台清单外的续行/合并引用：`transform.rs` 的 `iop_profile.c:345-436, 1135-1210` → `1148-1223`（`1135-1210` 无路径前缀，anchors.py 抓不到）；`lens/grid.rs` 头注 `:1104-1392` → `:1104-1394`。
- 现行基线字符串：
  - `crates/**` 的 `@ 0217b5f1d5` 与 `Modified ... re-pinned to 0217b5f1d5`：60 个文件、128 处 → `932be3daa`（`flip/mod.rs` 除外）。
  - `crates/README.md`（:28/:55/:59/:65，含 L1 行与 C/C++ 表里的 rawspeed 钉）、`docs/DECODE.md:4-5`、`docs/PIPELINE.md:10`、`fixtures/oracle/README.md`（6 处）、`crates/lightamer-oracle/README.md` 的 re-pin 段、`NOTICE:407/415-417`。
  - `apps/lightamer-cli/tests/*.rs` 的旧二进制名：13 个文件 **28 处** → 新名；`git grep 'dt-0217b5f1d5' apps/` 清零。
- 历史面零改动：`NOTICE` 带日期块（B4-1/UP2-a 等）、`docs/LICENSE-AUDIT.md` 全文（含其 §21/§22 钉点段）、`.work` 历史文件、`docs/ORACLE-BASELINE.md` 的日期段正文（只按 moves 改了两处源码行号引用）。

## §5 测试、22 MP 门与静态门读数

### 5.1 测试（`CI=1` + `--locked`）

收尾统一联跑（日志 `/tmp/up32/tests-final.txt`，rc=0）：

```
$ CI=1 cargo test -p lightamer-oracle -p lightamer-color -p lightamer-decode \
    -p lightamer-iop-color -p lightamer-iop-display -p lightamer-iop-geom \
    -p lightamer-pipeline -p lightamer-testkit --locked
73 个测试段（lib + 集成 + doc-tests），766 passed / 0 failed / 18 ignored
```

分项曾单独跑过且全绿：`oracle` 16+29+1（+1 ignored）、`decode` 97（11 段）、`colorin_oracle` 7/7（含新增暗部例）、`curves_oracle` 5/5、`lens_oracle` 22/22。中间日志 `tests-main.txt` 里有一次 golden 更新**之前**的 `lens_fisheye` FAILED（后被 15:42 的 `oracle-tests.txt` 绿跑取代；最终以 `tests-final.txt` 为准）。

### 5.2 22 MP 基线门（对着新钉 `dt-932be3daa`，release、单线程、按全名；起跑可用内存 5.95 / 6.94 GiB，守卫 PASS）

| 门 | 墙钟 | 峰值 RSS | 最佳偏移读数（16 位单位） |
|---|---|---|---|
| `curves_chain_22mp_matches_baseline` | 152.5 s（测试 49.7 s） | 2,790,490,112 B ≈ 2.66 GiB | typical：mean 0.005875 / max 284 / in_tol 0.999999985；mixed：mean 0.010833 / max 41 / in_tol 1.0 |
| `blend_22mp_matches_baseline` | 171.9 s（测试 126.0 s） | 3,233,398,784 B ≈ 3.01 GiB | 6 个曝光/曲线例 mean ≤ 0.0056、max ≤ 24、in_tol 1.0；4 个判别例 mean ≤ 0.00116、max ≤ 1 |

- 偏好保护：`defaults export org.darktable` before/after `cmp` 逐字节相同；未 `killall cfprefsd`；跑完无 `darktable-cli` 残留。
- 带 `flip` 的门按任务书不跑（这段时间预期红）。

### 5.3 静态门

- `cargo fmt --all -- --check` → 0。
- `cargo clippy --workspace --all-targets --locked -- -D warnings` → 0（2m 38s）。
- `cargo xtask check-oracle-symbols` → `3 archives, 522 global symbols, no duplicates`。
- `cargo xtask check-no-iop-names` → `97 names, 4 roots clean`。
- `cargo xtask check-order-sync --upstream <spike>/refs/dt-master` → `97 modules, fixture dt-order-679d594f5d.json`。
- `cargo xtask layers` → `31 crates, no layering violations`。
- `bash Scripts/check-local-paths.sh` → `0 hit(s) in 0 file(s)`。

## §6 ohmyrust audit 读数（参考，不作门）

`node ~/.agents/skills/ohmyrust/scripts/ohmyrust.mjs audit --cwd crates/<crate>`：

| crate | 读数 | 与本批改动的关系 |
|---|---|---|
| lightamer-color | WARN 95/100，0 err / 1 warn | warning = `profile.rs:354` 既有 bool 参数（非本批） |
| lightamer-iop-geom | FAIL 0/100，5 err / 28 warn | 4 err 在 `build.rs`（cargo 构建脚本的 expect），1 err = `tests/lens_oracle.rs:1058` 既有 unsafe；2 warn = `grid.rs:100/160` 既有 `#[allow]`（`dead_code` 镜像 C 字段、`too_many_lines` 单段转写），本批未新增豁免 |
| lightamer-iop-color / -display / -decode / -oracle / -pipeline / -blend / -raster / -iop-raw / -iop-traits | 计数见 `/tmp` 采集（0–138 err） | 均为既有：`build.rs` 的 expect/panic、测试内 unwrap、C 转写文件的允许项；本批改动行无新命中 |

处置：不跑 `gate`/`clean`，不建 `.ohmyrust/`，不加豁免文件；上述既有项按 AGENTS 记录的“约定不匹配”口径原样保留。

## §7 自审与处置

- 只读自审实例（`omp -p --auto-approve --thinking max`，任务书 `/tmp/up32/review-prompt.md`，不改文件、不跑 cargo）：逐条 14 项，日志 `waves/UP32-review.log`，首行 **`PASS / 0 error + 1 minor`**。
- 核过的 P0 项（全 PASS）：5 行 `flip` 仍钉 `0217b5f1d5`/旧 blob/旧范围且标 `pending=UP3-3`（`flip/mod.rs` 未动、钉仍是旧值）；`sum3f.inc` 与 `math.h:31-42` 逐字一致（另抽核 `highlights_bspline`/`lens_grid`/`colorspaces_apply`/`rgb_norms` 首尾行）；6 个 TU 的 include 位置与 `dt_shim.h` 清理；三处 Rust 改动与上游逐式一致（含 `Aligned6` 对齐处理与 `n*6` 断言）；`external/rawspeed` 指针与 `cameras.xml` sha256；`NOTICE` 仅 407/415-417 两段；`Cargo.lock`、`docs/LICENSE-AUDIT.md`、flip 三处文件零 diff；三项反向对照的 RED 原文与还原后 `git hash-object`（`04ebece9…`/`8f1154d4…`/`94d75864…`）；跟踪面 112 文件全在范围内且无本机绝对路径。
- MINOR 处置（1 条）：报告 §5.1 原先“三次日志求和 455/0/14”混入了 golden 更新前的中间态 `lens_fisheye` FAILED，且 `lightamer-color`/`pipeline`/`testkit` 没留日志。**处置**：收尾改用八包一次联跑（`/tmp/up32/tests-final.txt`，73 段，766 passed / 0 failed / 18 ignored，rc=0），§5.1 已改写并注明中间日志被取代。
- 备注处置：自审指出的“28 个模块”与实况不符（`extract.sh` 的 case 标签 29 个，HEAD 同样 29），§1.2 已改为 29；该差异与 479 行总守卫无关。
- 自审未复跑 cargo（任务书要求只读），其“未核项”由收尾联跑补齐；§6 的 ohmyrust 读数为参考项，按自审注记未复核。

## §8 偏差、未验项与风险

- 偏差 1：任务书写“`apps/lightamer-cli/tests/*.rs` 30 处旧二进制名”，实际 `git grep -o` 计数为 **28 处 / 13 个文件**（已全换，旧名清零）。
- 偏差 2：`NOTICE:418` 的 `(B2-a, 2026-11-27; data/cameras.xml copied into the build output)` 在 415-417 之外，按冻结尾注未改——子模块机制来源仍是 B2-a，事实成立。
- 偏差 3：`docs/LICENSE-AUDIT.md` 的 moves 锚点位于其 §30/§31 带日期历史段内，按任务书“历史行零改动”**回退了这两处**；该文件本批零 diff。
- 未验项：61 MP / 100 MP 门与全套 `rust-test.sh` 按任务书留给塔台全量轮；`flip` 门按计划未跑（UP3-3 前预期红）；`IMG_4276.CR3` 两钉均 `NotRaw`，解码对照未量。
- 风险 1：5 行 `flip` 片段停旧钉，`--pincheck` 的放行靠“恰好 5 行 + 只认 `pending=UP3-3`”两重守卫；UP3-3 必须撤回放行并恢复零 pending 严格闸（extract.sh 注释与 README re-pin 段已写明）。
- 风险 2：`vector_sin.inc` 的常数从表达式换成十六进制字面量，数值上与本批 Rust 端 `interpolation.rs` 转写逐位同值（f32 舍入后），但这是“同值”而非“同式”；若以后上游再改常数表达式，仍需单独核。
- 风险 3：`dt_fast_hypotf` 与旧的内联 `sqrtf(x*x+y*y)` 同式同值（`math.h:443-449` 实读确认），故 `highlights`/`mask` 两处改动不牵动 Rust 代码；这条依赖上游实现保持“就是 sqrt”这一事实。

## §9 收工

- 收工时刻：2026-12-14 16:26（墙钟约 78 分钟，限 180 分钟内）。
- 提交：`d8c59b33`（对照架换钉 + rawspeed 指针 + 三处 Rust 与测试）、`deb1dc58`（锚点与现行钉串）、本报告与 `UP32-review.log` 同批提交。三笔尾注均为 `refs #51`；未 push。
- 退出面：`git status --porcelain --untracked-files=no` 与 `git diff --cached` 清空（`.mimosa` 钩子状态文件不入提交）；`/tmp/up32*` 已清；无本 lane 派的 omp 实例残留；`external/lensfun` 与 `refs/dt-master` 未改。
