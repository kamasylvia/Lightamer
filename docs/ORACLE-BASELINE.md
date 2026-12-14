# ORACLE-BASELINE — 官方对照包 5.6.2 与钉点 `679d594f5d` 的差异报告（A5）

> 占位符：`<spike>` 指 spike 工作区（Lightamer-rust-spike），`<repo>` 指本仓库根；真实位置记在未跟踪的 `.work/local-paths.toml`。

> **现状（2026-11-29，改法 A-29，收回 A-16）**：转写的钉子是 **`679d594f5d`**。四个头段模块（rawprepare、hotpixels、temperature、highlights）由 UP1-a/b/c 从 `release-5.7.0` 追到了这个提交，对照架的片段全部在它上面（`tools/extract.sh --pincheck`）；以后每个模块直接从它转写。用户定的规矩：上游的改动要跟，只跟影响像素和提交数据的，界面和 OpenCL 的不跟。
>
> **连带**：下面的结论（官方包 5.6.2 和 5.7.0 在 21 个模块上逐字节相同）只对夹具的写法成立。官方包 5.6.2 的行为和 `679d594f5d` 不一样了——temperature 和 highlights 的参数布局在 master 上变了（v5）。**整条管线对照用的 darktable 必须是用 `679d594f5d` 的源码自己构建的那一份**，B5 之前做；给那一份写夹具时按 `679d594f5d` 的参数布局写，不按下文 5.6.2 的布局写。
>
> **2026-12-02 追加（B5-0）**：已就位。基线源码（`679d594f5d93cde043703ba8ff26873d0e475905`，rawspeed `0c16fee777`）自建在本机内置盘，前缀 `<spike>/oracle/dt-679d594f5d`，二进制 `bin/darktable-cli`；CMake `Release`，`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`，OpenMP 走 `/opt/homebrew/opt/libomp`，系统 LibRaw 0.22.1（该提交关 `USE_LIBRAW` 编不过，见 `B50-REPORT.md`）。`darktable-cli --version` 输出 `darktable 679d594`。构建日期 2026-12-02；钉点写在 `Scripts/oracle-baseline.lock`。只当开发对照工具，不进产物、不分发。**浮点身份（A-32.1）**：这份二进制用的是上游 Release 的旗标——C 与 C++ 都是 `-O3 -ffast-math -fno-finite-math-only`，C 另带 `_DARKTABLE_RELEASE`（C++ 没有）；在这个提交上去马赛克没有按目标的例外。对照架则是严格编译加片段里的 pragma。**所以模块级门以对照架为准，整链门以这份二进制为准并走容差门；比的是像素，不是文件**（PNG 的 iCCP 块带当前时间，文件级比较永远不等）。跑它的写法：16 位 PNG 用 `--core --conf plugins/imageio/format/png/bpp=16`，线程数 `--threads N` 必须紧跟 `--core`。
>
> **2026-12-02 追加（UP2-b）**：整条管线对照的自建二进制已换钉到 **`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`**（rawspeed `b94b92bf65996b7364b1f62950578fefea1fd299`），前缀 `<spike>/oracle/dt-0217b5f1d5`，`bin/darktable-cli --version` 输出 `darktable 0217b5f`。同一 Release 配方（`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`、系统 LibRaw 0.22.1）；该提交把按目标严格浮点落了地：`colorin` / `demosaic` / `cacorrect` / `channelmixerrgb` 的编译行末尾带 `-fno-fast-math -ffp-contract=off`，`highlights` 带 `-fno-fast-math`，而 `colorout` / `gamma` 仍是全局 `-O3 -ffast-math -fno-finite-math-only`——B5-2 的整链门要按这个事实分模块定口径。`_DARKTABLE_RELEASE` 仍只进 C 编译行（C++ 0/105），`dt_fast_hypotf` 已收成单 `sqrtf` 腿。A7R5 主样张默认链、16 位 PNG、单线程对单线程：新钉 vs 旧钉 `679d594f5d` 共 61,005,568 像素，2,459,539 个像素有差（4.03%）；183,016,704 个样本里 2,499,883 个不同（1.37%），其中 99.97% 的差异样本恰为 ±1 LSB16（2,499,224 个），`mean_abs=0.0137 LSB16`，`max_abs=817 LSB16`（仅 133 个像素有任一通道 >16，散在边缘）——整链门必须走容差门，不能逐字节比。新钉自身多线程两跑与单线程一跑 IDAT 逐字节相同；旧钉输出与 B5-0 五跑逐字节可复现（IDAT 前缀 `1c1439daf64cff18`）。旧钉的构建/安装目录已在收尾删除。详见 `.work/gsd/phases/rust-core/waves/UP2b-REPORT.md`。
>
> **2026-12-14 追加（UP3-1）**：整条管线对照的自建二进制已换钉到 **`932be3daa01f0d1bb765bcf2bb868acfcb995fb7`**（`nightly-45-g932be3daa`，2026-12-13），rawspeed 子模块 `0247e2382cabbb3bb3f74b482e208e027a6c41b8`（develop）。前缀 `<spike>/oracle/dt-932be3daa`，`bin/darktable-cli --version` 输出 `darktable 932be3d`。同一 Release 配方（`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`、系统 LibRaw 0.22.1 的 `libraw_r`），唯一构建偏离仍是 C/C++ Release 旗标追加 `-Wno-unused-function`（`tiling.c` 的 OpenCL 专属静态函数撞上游 `-Werror`，只压诊断）。严格浮点同上一钉并扩展到 `lens`：`colorin` / `demosaic` / `cacorrect` / `channelmixerrgb` / `lens` 带 `-fno-fast-math -ffp-contract=off`，`highlights` 带 `-fno-fast-math`，`colorout` / `gamma` / `flip` 仍走全局 `-O3 -ffast-math -fno-finite-math-only`。结构变化：本钉把每个 iop 编成独立模块 `lib/darktable/plugins/lib<name>.so`（生成的 `introspection_<src>.c` 直接 `#include` 原 iop 源，模块目标的旗标即该模块的编译旗标），不再全部链进 `libdarktable.dylib`。**默认链像素差（vs `dt-0217b5f1d5`，单线程 16-bit RGB）**：61,005,568 像素中 1,905 像素（0.0031%）有差、全部恰为 ±1 LSB16（max_abs 1，mean_abs 1.04e-5 LSB16），没有任何 >1 的通道差。旧目录 `<spike>/oracle/dt-0217b5f1d5` 保留：#45 要在新旧两份二进制上各量一遍，之后由塔台删除。
>
> **2026-12-14 勘误（塔台，对上一条；读数与结论不变）**：上一条里「严格浮点同上一钉并**扩展到 `lens`**」与「**结构变化**：本钉把每个 iop 编成独立模块」两处写成了两钉之间的变化，**不对**。两钉之间 `src/iop/CMakeLists.txt` 零改动（`git diff 0217b5f1d5 932be3daa -- src/iop/CMakeLists.txt` 为空）：`target_compile_options(lens PRIVATE -fno-fast-math -ffp-contract=off)` 在 `0217b5f1d5` 就有（同文件 `:191-194`），iop 从来是 `add_library(... MODULE ...)` 的独立模块（`:39`）。`lens` 带严格旗标这件事**在上一钉同样成立**，只是 UP2-b 那一条（上面 2026-12-02）没列它；`dt-0217b5f1d5` 的构建目录已删，旗标只能对源码核，不能对它的 `build.ninja` 核。
>
> **2026-12-01 追加（A-31.1，效期标注，不改上面任何已发布结论）**：上游基线树已到 `bca8212f62`（+96 提交）。其中 `0b0c303c75` 删掉了 `src/iop/demosaicing/rcd.c` 与 `capture.c` 的 `#pragma GCC optimize ("fp-contract=fast","finite-math-only","no-math-errno")`，`5dda313b3c` 删掉了 `src/common/box_filters.cc` 的 `"fast-math"`；`src/common/math.h` 的 `mixf` 改成 `a==0→x / a==1→y / 否则 fmaf`，`scharr_gradient` 从 `hypotf(gx,gy)` 改成 `sqrt(gx*gx+gy*gy)`。**我们的对照架 `demosaic_rcd.inc` 与 `highlights_boxmean_tpl.inc` 是原样抽的、分数仍在开 fast-math，所以 B4-1 的「63 道门最大差 0」对 `679d594f5d` 成立、对上游当前 master 不成立。** 下次换钉子时：清零 `bca8212f62` 的 rawspeed 子模块（`b94b92bf6`），重抽这两条片段（行号下移 7/5 行，清单整批重算），并重跑 RCD 与 segbased 的门。rawspeed 换版只动 17 处相机数据（Hasselblad/Canon 老机型），A7R5 不受影响，但 `cameras.xml` 要重取。
>
> 以下是 A5 当时的报告原文，留作依据。

> 结论：给官方工具写的 XMP 夹具，**按 5.6.2 的模块版本号与参数布局写**。
> 21 个模块里 17 个三版本逐字节相同；4 个在 master 变了（§3），5.6.2 与 5.7.0 在全部
> 21 个的版本号与结构体上**完全相同**。我们不读 darktable 历史（A-12），master 布局只影响以后移植，
> 不影响夹具。

## §1 三版本

| 代号 | 含义 | 提交 | 日期 |
|---|---|---|---|
| 5.6.2 | 官方对照包（`Scripts/oracle.lock`） | `908607e556` | 2026-10-04 |
| 5.7.0 | 源码标签（无官方 macOS 包） | `e5330da743` | 2026-06-19 |
| master | 参数/顺序钉点（A-1） | `679d594f5d` | 2026-11-22 |

源码树：`<spike>/refs/dt-master`。

## §2 21 模块总表（第 0 期，`CORE-DESIGN-TABLES.md` T2 口径去 `clipping`）

`v` = `DT_MODULE_INTROSPECTION` 版本；`size` = params 结构体 `sizeof`（LP64，clang 实测）；
`defaults` = 默认值有无变化（5.6.2 → master）。

| order | 模块 | v 5.6.2 | v 5.7.0 | v master | size 5.6.2 | size 5.7.0 | size master | defaults | 备注 |
|---|---|---:|---:|---:|---:|---:|---:|---|---|
| 1.0 | rawprepare | 2 | 2 | 2 | 32 | 32 | 32 | 不变 | DNG gain-map 支持进 `commit/process` |
| 3.0 | temperature | 4 | 4 | **5** | 20 | 20 | **24** | 加 `late_correction`=FALSE | §3 |
| 4.0 | highlights | 4 | 4 | **5** | 48 | 48 | **40** | 删未用 `blendL/blendC`；Bayer 默认不变 | §3 |
| 5.0 | cacorrect | 2 | 2 | 2 | 8 | 8 | 8 | 不变 | `process` 重写 |
| 6.0 | hotpixels | 1 | 1 | 1 | 16 | 16 | 16 | 不变 | 多为 GUI；`process` 动过 |
| 8.0 | demosaic | 6 | 6 | **8** | 48 | 48 | **60** | **`cs_radius` 默认 0.0→0.5**；加 3 字段 | §3 |
| 13.0 | lens | 10 | 10 | 10 | 356 | 356 | 356 | 不变 | lensfun CL 路 + MD v2 重写 |
| 13.5 | cacorrectrgb | 1 | 1 | 1 | 20 | 20 | 20 | 不变 | 仅 GUI 默认 setter 改法 |
| 15.0 | ashift | 5 | 5 | 5 | 892 | 892 | 892 | 不变 | 求解器/GUI  churn |
| 16.0 | flip | 2 | 2 | 2 | 4 | 4 | 4 | 不变 | 仅版权年 + 头文件 |
| 21.0 | exposure | 7 | 7 | 7 | 28 | 28 | 28 | **DNG 默认曝光加 `dng_baseline_exposure`**（ARW 不变） | deflicker 重构 |
| 24.5 | crop | 3 | 3 | 3 | 24 | 24 | 24 | **相机画幅自动启用**（§4） | GUI 为主 |
| 28.0 | colorin | 7 | 7 | **8** | 1044 | 1044 | **1048** | 加 `output_rgb`=TRUE | §3 |
| 42.0 | rgbcurve | 1 | 1 | 1 | 516 | 516 | 516 | 不变 | 曲线编辑器 GUI 重写 |
| 43.0 | rgblevels | 1 | 1 | 1 | 44 | 44 | 44 | 不变 | 区间交互 GUI 重写 |
| 48.0 | tonecurve | 5 | 5 | 5 | 520 | 520 | 520 | 不变 | 节点编辑器 GUI 重写 + 预设 |
| 69.4 | finalscale | 1 | 1 | 1 | 4 | 4 | 4 | 不变 | ROI/tiling/+process/CL 微调 |
| 70.0 | colorout | 5 | 5 | 5 | 520 | 520 | 520 | 不变 | 新增 lcms2 fastpath + `commit` 重写 |
| 73.0 | overexposed | — | — | — | (4) | (4) | (4) | 不适用（`NO_HISTORY_STACK`，永不进 XMP；运行时 `{int dummy}` 4B） | 显示色/process 重写 |
| 75.0 | dither | 2 | 2 | 2 | 32 | 32 | 32 | 不变 | random/FS/posterize 过程 |
| 78.0 | gamma | 1 | 1 | 1 | 8 | 8 | 8 | 不变 | 输出拷贝/显示重构 + `process` |

读法：17 行三版本版本号与结构体逐字节相同；4 行（temperature/highlights/demosaic/colorin）
只在 master 变，5.6.2 ≡ 5.7.0。`overexposed` 无 introspection 版本（`init` 直设
`params_size`），不进历史。

## §3 四个变结构的模块（5.7.0 → master 全量 diff，结构体部分）

- **temperature v4→v5（20B→24B）**：尾部加 `gboolean late_correction; // $DEFAULT: FALSE`
  （"prepare data for color calibration"）。`legacy_params` 有 `old_version == 4` 分支。
- **highlights v4→v5（48B→40B）**：删 `float blendL; // unused` 与 `float blendC; // unused`，
  其余 10 字段（含 `$DEFAULT`）逐字不变。`legacy_params` 覆盖旧版。
- **demosaic v6→v8（48B→60B）**：版本跳两级——v7 = moire 检测预备（`7414ef40` "Prepare demosaic
  for moire detection"），v8 = DNG GainMap（`c7d98b58` "dng_opcode: apply the GainMap from
  DNG OpcodeList3"）。新字段 `float moire_thrs;`（0.0）、`float moire_mix;`（0.0）、
  `gboolean dng_gainmap;`（TRUE）；**`cs_radius` 的 `$DEFAULT` 由 0.0 改 0.5**（§4 唯一改既有
  默认值的字段）。`legacy_params` 有 v6、v7 两分支。
- **colorin v7→v8（1044B→1048B）**：尾部加 `gboolean output_rgb; // $DEFAULT: TRUE`。
  `legacy_params` 有 `old_version == 7` 分支。

## §4 默认值变化（5.6.2 → master，逐项到代码行）

1. **demosaic `cs_radius` 0.0 → 0.5**（`src/iop/demosaic.c` params 结构体 `$DEFAULT` 行）：
   唯一改既有字段默认值的模块。注释称 0.5 覆盖几乎所有 sensor/lens 组合。
2. **exposure DNG 默认曝光**（`reload_defaults`）：
   `d->exposure = (mono ? 0.0f : 0.7f) + image_storage.dng_baseline_exposure;`
   非 DNG（ARW）的 `dng_baseline_exposure` 为 0，默认不变。
3. **crop 相机画幅自动启用**（`reload_defaults` 新增约 60 行）：机内画幅（`camera_ratio_n/d`）
   或 usercrop 存在时按该画幅预置参数并 `default_enabled = TRUE`；此前恒 FALSE。
4. **temperature/colorin 新字段默认值**：`late_correction`=FALSE、`output_rgb`=TRUE、
   moire 双 0.0、`dng_gainmap`=TRUE（§3）。既有字段不动。
5. **highlights 4Bayer 来回**：5.6.2→5.7.0 删 `is_4bayer` 特判（§5），5.7.0→master 以
   `rawprep && !is_4bayer ? OPPOSED : CLIP` 形式加回；Bayer 默认恒 OPPOSED，不变。
6. 其余 15 个模块：`$DEFAULT` 行、`reload_defaults`、`init` 均无语义变化
   （`cacorrectrgb` 仅 GUI 的 `gtk_toggle_button_set_active` 换 `dt_bauhaus_toggle_set_default`；
   `rgbcurve/tonecurve` 仅变量改名）。

## §5 5.6.2 → 5.7.0（17 个零 diff，4 个如下）

- **highlights**（5+8 行）：删 `is_4bayer` 特判（仅 4Bayer 行为变）；
  `tiling->factor_cl` 系数 7→5（显存预算，非像素）。
- **demosaic**（3+9 行）：`green_eq` 清理逻辑重构（passing/bayer4/单色同结果；越界旧值不再钳制）。
- **lens**（0+4 行）：纯 GUI（`DT_ENTER/LEAVE_GUI_UPDATE` 包裹删除）。
- **colorin**（11+8 行）：`process`/`process_cl` 的系数修正由
  `coeffs[k] = D65coeffs[k]` 改 `coeffs[k] *= coeffs[k]`（**真渲染变化**，correction 画像素级不同；
  默认值不动）。附带两行静态零/壹向量。

## §6 结论：夹具按 5.6.2 写

1. 读夹具的是 5.6.2 的 `darktable-cli`，它按
   `modversion == version() && len == params_size` 判（HISTORY-COMPAT §3），
   所以 `operation/modversion/params` 三件必须取 5.6.2 的值（本表 5.6.2 列）。
2. 本波两模块三版本全同：exposure v7/28B、flip v2/4B（字段表见 `fixtures/oracle/README.md`），
   无版本选择风险。
3. 以后移植 temperature/highlights/demosaic/colorin 时：移植 master 代码（master 参数），
   但写给官方包的 XMP 仍按 5.6.2 布局（v4/20B、v4/48B、v6/48B、v7/1044B）编码——两形态并存，
   由各移植波的 `DtParamsEncoder` 承担，不做迁移链（A-12）。
4. 渲染行为差（§2 备注列、§5 colorin）只影响"官方包输出长什么样"，不影响夹具写法；
   oracle 门（`cmp` 容差）以自检实测为准。

## §7 方法与命令（可重跑）

```bash
DT=<spike>/refs/dt-master
# 版本号
git -C $DT show release-5.6.2:src/iop/exposure.c | grep DT_MODULE_INTROSPECTION
# 结构体对照（brace-matched 抽取 + 归一化哈希，脚本 /tmp/abl_parse.py）
git -C $DT show <rev>:src/iop/<mod>.c
# sizeof：抽出的结构体 + 存根（glib 类型 + 28 个 enum=int + 2 个 node 结构 + 6 个数组界宏）
#   拼成单 C 文件，Apple clang 编译打印（脚本 /tmp/abl_gen.py），LP64 = 官方包 ABI
cc -o /tmp/abl/sizeof /tmp/abl/sizeof.c && /tmp/abl/sizeof
# 默认值/行为：两段 diff + 函数级归纳
git -C $DT diff release-5.6.2 release-5.7.0 -- src/iop/
git -C $DT diff release-5.7.0 679d594f5d -- src/iop/ | grep -E '^[+-].*(DEFAULT|reload_defaults|legacy_params)'
```

结构体"相同"指注释归一化后字节相同；全部 28 个 `dt_*_t` 类型逐个核对为 `typedef enum`
（4B），两处 node 结构（`tonecurve/rgbcurve`）三版本同为 `{float x, y}` 8B；
数组界宏 `DT_IOP_COLOR_ICC_LEN`=512、`DT_IOP_RGBCURVE_MAXNODES`=20（=`MAX_ANCHORS`）、
两处 `MAX_CHANNELS`=3（枚举值）、`DT_IOP_TONECURVE_MAXNODES`=20、`MAX_SAVED_LINES`=50。
数字锚点：`release-5.6.2`=`908607e556`，`release-5.7.0`=`e5330da743`。

## §8 lensfun 数据口径（B8-0b）

1. 钉子不变：对照链用的 lensfun 代码与数据 = `101c745e` 及其自带 `data/db/`（`docs/LICENSE-AUDIT.md` §29 + 补遗）。
2. 基线对照二进制（`dt-0217b5f1d5`）默认读 glib 用户数据目录下的更新快照（`lfDatabase::Load()` 按 `timestamp.txt` 取最新），不是钉子那份。**凡启动含 `lens` 的基线对照，必须设 `XDG_DATA_HOME=<空临时目录>`**，把它隔离到 Homebrew 自带数据（与钉子 56 文件 sha256 全等，前置检查见下）。
3. 前置检查（常跑）：`cargo test -p lightamer-lensfun --test pins homebrew_baked_database_matches_pin`——Homebrew 自带 `/opt/homebrew/opt/lensfun/share/lensfun/version_1/` 的文件名集合与逐文件 sha256 等于钉子清单；红了说明 Homebrew 的 lensfun 变了，含镜头模块的对照门不可信，须重新评估钉点。
4. 官方包 5.6.2 用隔离 HOME 与包内数据，不受本节影响。

5. 隔离行为验证（B8-3，常跑 `lens_isolation_nail_equivalent`）：子进程置 `XDG_DATA_HOME=<空 tmp>` + 唯一 marker 机身（`T/lensfun/oracle-marker.xml`）后裸 `Load()`，机身数 = 钉子显式装载 +1（marker 阳性对照，证子进程用户目录确为 `T`）、镜头/卡口数相等、R5 与 7RM5 双边命中、X2D 双边未命中、marker 仅子命中。结论：隔离默认搜索 == 钉子字节（本机 main 系 OUT_DIR 同源安装恒供钉子数据，system 恒缺席）；`Load()` 无数据时测试 SKIP 标覆盖缺口。`user_snapshot_differs`（`#[ignore]`，不设 XDG，只报 X2D 命中）由塔台一次性核对“不隔离 ≠ 钉子”方向，本 lane 只写不跑。

6. 塔台 2026-12-04 一次性核对：不隔离的裸 `Load()` 读到 1059 机身 / 1580 镜头 / 52 卡口、X2D 100C 查得到；隔离（`XDG_DATA_HOME=<空临时目录>`）下等于钉子（948 / 1304 / 49，X2D 查不到）。差值来自 glib 用户数据目录下的更新快照。

## §9 lens 整链门与 XMP 给法（B8-4c）

1. 门：`apps/lightamer-cli/tests/lens_gate.rs`（`#[ignore]`，release 跑）：产品 `develop-probe --with-lens`
   对自建 `darktable-cli`（`Scripts/oracle-baseline.lock` 的 `binary=` 行），两边历史都带 `lens`（unset 腿自动识别）。
   样张 GFX100S（Bayer；X-T5 的 X-Trans 在产品侧无 demosaic 臂，只能单色 passthrough，不适用）。
   四条硬门沿 `develop_gate` 口径（16 位/RGB/同尺寸、`mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 < 1/255），
   另加无 lens 对照对与交叉判据（两边各自带/不带都动像素、量级比 ∈ [0.1, 10]）。
2. XMP 给法：**显式 `XMP_FILE` 参数**（`darktable-cli INPUT XMP OUTPUT`），不靠 `<输入>.xmp` 旁车——免拷样张、
   零写样张目录。XMP 由 `lightamer-cli` 的 `xmp::emit_xmp` + `LensParams::auto_lensfun` 生成
   （`operation="lens"`、`modversion=10`、356 字节 v10 小端 blob，`method=1` 其余零；golden 见
   `fixtures/oracle/expected-g3-lens.xmp`，布局表见 `fixtures/oracle/README.md`）。
3. 基线启动隔离（每次必做）：`--configdir/--cachedir/--tmpdir` 指临时目录 + **`XDG_DATA_HOME=<空临时目录>`**
   （§8 第 2 条：不隔离会读到用户更新快照，比的不是同一份数据）；前后 `defaults export org.darktable`
   逐字节比对（一对覆盖门内两次基线启动；`lens_gate.rs` 头注释）；`--threads 1`、
   `plugins/imageio/format/png/bpp=16`、`workflow=none`、`chromatic-adaptation=legacy`
   照 `develop_gate.rs` 原样带。

## §10 flip 对照面（UP3-3 重写后）

1. 逐字面：`src/iop/flip.c` @ `932be3daa` 九段（参数、`_size`/`_mirror_axis`/`_axis`/`_mirror`/`_gather`、
   distort 对、`distort_mask`（仅对照架）、roi 对、`process`、`commit`、pipe）+ 方向枚举与
   `dt_image_orientation`（`src/common/image.h:139-155/644-647`），清单见
   `crates/lightamer-oracle/tools/extract.sh` 的 `flip` case（10 行）与 `upstream/MANIFEST.md` 的 `flip` 节；
   内省行、legacy、OpenCL、预设、GUI 不抽。旧的角点帮手/`backtransform`/`dt_imageio_flip_buffers`
   随上游删除，不再抽取。
2. 门（全逐位）：`crates/lightamer-iop-geom/tests/flip_oracle.rs`——`process` 八方向 × 奇偶尺寸对
   `run_flip`（链路口）；分块子窗与降采样 `(rin, rout)`（`rin` 可比 `rout` 窄一像素、读越界复制边缘）
   对 `flip_process`（直调口）；`roi_out`/`roi_in` 全幅/子窗/缩放（`1.0/0.5/0.33333334/0.25`，含
   63×47、65×48 奇数帧）对 `flip_roi_map`；distort 对五点正反、四种缩放对 `flip_distort`（`processed_scale`
   入 `piece->processed_roi_out.scale`）；`commit` 的 NULL→image 全 8 值映射；负测（负尺寸、roi 与平面
   不符、单通道）。
3. 已知测隙：NULL + 非平凡 image 的 `process` 路对照架不可测（`Facts` 冻结、image 恒 0），由 Rust
   `commit` 单元测试钉映射代替；NONE 上游置 piece 不启用、我方恒等处理（偏离见模块文档）；上游
   `_mirror` 的 `iscale <= 0`（v1 蒙版迁移）与 `iscale > 1`（预览管线）两臂在本仓不可达，只转写主臂。

## §11 crop 对照面（B9-1）

1. 逐字面：`src/iop/crop.c` 十段（类型、`_reduce_aligners`、偏移帮手、distort 对、roi 对、`process`、
   `commit`、pipe）+ `dt_image_get_sensor_ratio`（`src/common/image.c:1510-1515`），清单见
   `extract.sh` 的 `cropgeom` case（10 行）与 `MANIFEST.md` 的 `cropgeom` 节；像素拷贝复用已在册的
   `highlights_copy.inc`（`imagebuf.c:143-242`），零新行。尺寸行另见 `dims` case
   （`dt_dev_pixelpipe_get_dimensions` + `_skip_piece_on_tags`，2 行）。
2. 门（全逐位）：`crates/lightamer-iop-geom/tests/crop_oracle.rs`——`commit` 三臂（sensor 比/自由/定比）+
   钳制；`roi_out` 非导出组 + 导出加对齐组（Export/Thumbnail 双认）；`roi_out`/`roi_in` 各 8 例；
   distort 对；`copy_image_roi` 三臂像素对 `run_crop`；负测（负尺寸、平面短缺）。尺寸行门在
   `crates/lightamer-pipeline/tests/dims_oracle.rs`（flip 交换行、crop 截断行、crop→finalscale
   scale 0.5 forward），合成链门在 `flip_crop_chain.rs`（`flip`→`crop` 经 `Pipe::render()` 全幅 +
   子窗对 `run_flip_crop`）。
3. 已知偏离：focus + basic 臂恒走主臂；`usercrop` 预载恒全幅；机内画幅自动启用不转写（归 C-0）；
   导出分支的长边比值 locals 上游只喂调试打印、roi 只被 aligner 余数修剪——照抄此行为。

## §12 ashift 对照面（B10-1，手动路径）

1. 逐字面：`src/iop/ashift.c` 十段（常量/枚举/参数/提交数据、`_mat3mulv_fma`、`_homography`、
   `_isneutral`、distort 对、roi 对、`process` 的 CPU 臂、`commit`、`reload_defaults` 默认值前半、
   pipe 对，共十段）+ `src/common/math.h` 一段（`mat3mulv`/`mat3mul`/`deg2radf`），合计十一段，清单见
   `crates/lightamer-oracle/tools/extract.sh` 的 `ashift` case（11 行）与 `upstream/MANIFEST.md`
   的 `ashift` 节。求解器（LSD/NMS）与自动裁剪、`distort_mask`、GUI 预览缓存块、OpenCL、
   legacy、GUI 不抽。`mat3inv`/插值两入口只经 `extern` 声明复用既有定义；`feqf`、`dt_isnan`、
   `DT_ALIGNED_*`、方向枚举、pipe 谓词复用已在册片段。
2. 门（全逐位）：`crates/lightamer-iop-geom/tests/ashift_oracle.rs`——`_homography` 显式角点
   （三种画幅，含 `shear=1` 奇异回单位阵）+ 240 组伪随机（每组随机取一种画幅）× 正反两向；`commit` 11 单元
   （GENERIC/SPECIFIC/越界码/四 NaN 盒经 `resolve_crop_box`）；`image_defaults` 焦距/裁切边界；
   roi 对全幅/子窗/三缩放 + insane 旁路（roi_out 整帧/子窗 echo、roi_in 恒等、distort 不动、
   process 拷贝四断言）；distort 对；
   `process` 八组参数 × 两尺寸 + 子窗封存锚点；负测（单通道、roi 失配、padding stride、
   外来提交、奇数点）。链门在 `apps/lightamer-cli/tests/ashift_crop_chain.rs`：identity-crop
   整链对 `run_ashift_crop` 逐位；0.25 裁剪盒对上游**分块**路径（`ashift_process` + crop 拷贝）
   整幅/子窗逐位；流式探针实测非中性被 `StreamRefusal::GeometryChange` 拒、中性放行。
3. 已知偏离：`width<4` 上游置 `piece->enabled = FALSE`，我方封 `bypass` 并让 roi/distort/process
   走跳过语义；`process` 无钩子上下文，提交期封存 `buf_in`（解码帧）与 `buf_out = roi_out(buf_in)`，
   前提是 `ashift` 之前无改画幅节点（产品链 `lens` 恒等）；`commit` 的焦点快捷键恒走主臂；
   流式探针的子窗 `roi_out` 用封存整帧锚点（上游尺寸行只喂整帧，本形态上游不存在，行为为
   类型化拒绝）。上游整幅与分块路径在重采样区边界处自身不等（本批实测），链门按分块路径比。
4. 整链门 / ROI 日志门（B10-2，`apps/lightamer-cli/tests/ashift_gate.rs`）：22 MP DNG 六变体
   （纯旋转 / 竖移 / 双向 / 错切 / SPECIFIC+裁剪盒 / 近软限组合）对自建基线出图——几何允许
   ±1 px 搜索（九组偏移只比重叠区，覆盖率 ≥0.99；容差 1/255=257 LSB16），四条硬门 = 16 位/RGB/
   尺寸差 ≤1、`mean_lsb < 1.0`、`in_tol > 0.9999`、通道均值差 < 1/255；交叉判据证明两边带/不带
   ashift 都动了像素且量级同阶。基线取整幅路径（22 MP 不 tiling）；本仓与逐位 TU 的差别只在
   上游 `-O3` 可能融合普通乘加，故整链门按像素差而非逐位。ROI 日志门用 `-d pipe` 的
   `modified roi IN` 行：闭世界 op 集 = `{rawprepare, highlights, demosaic, finalscale, ashift}`，
   与我方 `forward()` 的 ashift `{output,input}` 五字段逐字段相等，终帧三方（helper / 我方 PNG /
   基线 PNG）尺寸相等。XMP 布局（892B、`cropmode` 0、modversion 5）见 `fixtures/oracle/README.md`。

5. 重门与演示（B10-3）：`apps/lightamer-cli/tests/ashift_gate.rs` 追加 A7R5 61 MP 旋转+竖移整链门、
   A7R IV 61 MP 竖拍（EXIF 8）翻转+整链门、以及 22 MP 引擎实例对探针出图的逐字节门；61 MP 两门按
   runner 的 61 MP 线（`vm_stat` 可用内存 ≥4.5 GiB 且 `vm.swapusage` 已用 <8.5 GB）择机跑，未跑按读数登记。
   上报的残差里落在变形后黑边交界的单像素离群，按上游逐像素插值在画幅外直接写 0 的分支归因
   （两侧坐标差远小于 1 px，最佳偏移仍 (0,0)）。演示 `ashift-demo` 用 24 MP CC0 Panasonic DC-S9
   RW2（raw.pixls.us 7702，CC0，sha256 钉在 `Scripts/rust-b10-ashift-demo.sh` 头注）：四变体尺寸
   由 `_homography` + `modify_roi_out` + crop 盒手算并由脚本断言，整幅 16 位 PNG 只留在临时目录，
   入库的只有 8 位缩略图与局部裁切。分块口径：产品 22/24 MP 走整幅，基线同尺寸导出也不 tiling；
   上游整幅与分块路径在重采样区边界自身不等，因此没有「分块 = 不分块逐位」可验。
   61 MP 上两边同样不分块，原因在算法而不在内存：`ashift` 没有自己的分块回调，默认请求的
   factor = 1 + 出/入面积比，本波三个变体是 2.11–2.16，落在上游的「无增益」门内（factor < 2.2
   且 overhead < 0.2 × 输入平面，`src/develop/tiling.c:876-882`），与分辨率无关。面积比 ≥ 1.2
   且超出预算的参数才会进分块算法；基线按可用内存算预算、探针按 4 × 最大帧算，那条路径没有门。
   基线 61 MP 导出实读过（A7R5，旋转 2° + 竖移 0.2，`-d pipe -d tiling`）：`ashift` 只有一行
   整幅 `process`，ROI 行全在 `[export]` 下，没有 `process tiles`。上游只在「装不下且模块允许
   分块」时才进分块机制（`src/develop/pixelpipe_hb.c:1873`），本机 61 MP 装得下。

6. 61 MP 引擎路门（ASH61）：`apps/lightamer-cli/tests/ashift_gate.rs` 追加
   `ashift_engine_export_61mp_matches_probe`（rot3）与 `ashift_engine_export_61mp_chain_matches_probe`
   （rot 2° + 竖移 0.2）——设置里的 `ashift` 实例经引擎导出对探针链：尺寸相等 + 16 位 PNG 逐字节相等。
   两条都按 61 MP 内存线择机跑（`vm_stat` 可用内存 ≥5.0 GiB 且 `vm.swapusage` 已用 <8.5 GB），
   线关打印 `SKIPPED below memory line` 并按读数登记，不重试；不跑基线二进制，因此不比对
   `org.darktable` 偏好。两侧都走整幅：引擎 Export 管预算 `quota_for(Export, 16 GiB)` =
   2,748,779,069 B，大于最紧节点 footprint（ashift rot2-shift 约 2.37 GB），`demosaic` 恒整幅，
   其余节点 factor 2.0、ashift 2.113–2.157 落在 `NO_GAIN_FACTOR = 2.2` 门内，无分块；探针预算更大，
   同样整幅。本门把引擎保留上限抬到 4 GiB（默认 1 GiB，rot3 帧 1,086,414,336 B 会超线被逐出）；
   抬上限只在本门内，出图帧超过 1 GiB 时默认配置下取不回来（本批的 rot3 与 rot2-shift 两帧；
   不旋转的 61 MP 帧 976,089,088 B 不超线）。塔台实测：进程峰值 5091 MB；默认上限下
   `RenderReady` 照发、`rendered_image` 返回 `None`；缺陷立案为 GitHub issue #39。

## §13 曲线求值器对照面（B11-0，共享求值器 + 色度范数）

1. 逐字面：`src/common/curve_tools.c` 九段（求解器 `d3_np_fs`、三次样条 set/val、
   单调 Hermite set、Catmull-Rom set、set/val 分发表、Hermite 求值、采样器
   `CurveDataSample`，共九段）+ `src/common/curve_tools.h` 一段（类型码/常量/
   结构体）+ `src/gui/draw.h` 四段（曲线结构体、new/destroy、set/add 点、
   smaple/calc_values）+ `src/common/rgb_norms.h` 一段（枚举 + `dt_rgb_norm`）+
   `src/common/iop_profile.h` 两段（`get_rgb_matrix_luminance`、反补偿）+
   `src/common/colorspaces_inline_conversions.h` 一段（`dt_camera_rgb_luminance`），
   合计十七段，清单见 `crates/lightamer-oracle/tools/extract.sh` 的 `curves`
   case（17 行）与 `upstream/MANIFEST.md` 的 `curves` 节。不抽：
   `dt_draw_curve_calc_value`（GUI 取色器直估；`interpolate_set`/`interpolate_val`
   探针覆盖同款数学，不含钳制）与 V2 曲线 API（三模块不用）。复用已在册片段：
   `for_each_channel`/`max3f`、Lab/XYZ + 转置矩阵、TRC 编解码、`mixf`、`CLAMPS`。
   `curves` TU 只有四个直接入口探针、无链级（采样与范数是纯函数；`chain.c` 与
   Rust `run_*` 不动）。
2. 门（全逐位）：`crates/lightamer-iop-display/tests/curves_oracle.rs`——表门
   （`sample` 经回浮点式 `to_bits` 对探针 `calc_values` 全表；3 样条 × 7 节点组
   = 恒等/3 节点 S/20 节点密/x 不等距/首末不在 0·1/y 出界/重复 y）+ 直接求值门
   （`evaluate` 对 `interpolate_val` 探针，网格 + 端点 + 落点）+ 范数门
   （8 码 × 4 像素 × 无/线性/TRC 三配置；TRC 的 LUT 与系数由 Rust `ProfileInfo`
   实拼逐 `f32` 拷进 C 栈结构，线性通道走 `-1.0f` 哑 LUT）+ 反补偿门
   （`uncompensate_middle_grey` 对探针，线性/sRGB 双配置）+ 负测与 rc 门。
3. 已知偏离：盒恒 `[0, 1]`（`dt_draw_curve_new(0, 1)` 的唯一形态）；`double` →
   `int` 溢出时 Rust 饱和、C 未定义（模块节点范围到不了）；HDR 传递支恒 NONE
   （oracle 桩与产品工作配置皆非 HDR）；`MAX` 用 `f32::max`（maxNum 语义同
   `fmaxf`，NaN payload 除外，门避开 NaN）。`CurveDataSample` 返回 `CT_ERROR`
   时上游调用方不看返回值（采样数组保持 malloc 旧内容）：oracle 探针此时不写
   出表、只回码；Rust 侧为类型化错——该形态只由门 assert rc，不比像素。

## §14 rgbcurve 对照面（B11-1，提交期查表 + 右侧指数外推 + 三臂）

1. 逐字面：`src/iop/rgbcurve.c` 七段（枚举/节点/参数结构 `43-72`、管线数据
   结构 + 表/系数指针类型 `98-110`、节点钳制 `358-362`、`init` 默认值
   `1640-1653`、`_generate_curve_lut` `1673-1744`、`commit_params`
   `1746-1774`、`process` `1872-1946`）+ `src/common/iop_profile.h` 一段
   （正向补偿 `569-581`），合计八段，清单见 `extract.sh` 的 `rgbcurve`
   case（8 行）与 `upstream/MANIFEST.md` 的 `rgbcurve` 节。不抽：
   `init_presets`（机身曲线预设）、OpenCL 核、GUI。复用：曲线全套
   （B11-0）、`estimate_exp`/`dt_rgb_norm`/管线谓词 verbatim 片段。
   上游回调重名（`process`/`commit_params`/`init`）经 `rgbcurve_*` 宏改名，
   `.inc` 字节零触。TU 五个直接入口探针、无链级（`process` 恒先跑 verbatim
   LUT 派生）。
2. 门：`crates/lightamer-iop-display/tests/rgbcurve_oracle.rs`（全逐位）——
   默认门（`init` 建立的节点值 + `$DEFAULT` 注释的其余 shipped 默认）+
   表与系数门（3 插值 × 8 节点组 × 联动/独立 × 补偿开关 × 线性/sRGB；
   Rust 侧经公开 color API 独立重算）+ 外推直接门（退化四点对在内）+
   正补偿门（线性/sRGB × 四 x；注意正向读 input 腿）+ process 门（合成双尺寸
   浮点图 × 独立/联动全七范数 + 未知码 × alpha 直通）+ 中性门 + 负测（奇长/
   空/坏码拒、无序曲线恒等回落；3 通道平面不可达——`Plane` 只载 1/4 通道）。
   整链门 `apps/lightamer-cli/tests/rgbcurve_gate.rs`（22 MP 三变体：独立三
   插值 / 联动 LUMINANCE / 联动 NONE；四硬门 + 最佳偏移 + prefs 前后对；
   61 MP 主变体内存线另跑）。
3. 已知偏离（模块文档注释亦登记）：`curve_changed`/`type_work` 常驻缓存无
   对应物（commit 恒重建）；不可采样通道回恒等（stateless 无旧表；首次提交
   与上游 init_pipe 恒等一致）；表下标 `as` 饱和（C 未定义，在值域内一致）；
   无 work 配置 + 补偿开 = 素节点路径（上游 NULL 腿）；不可构建的 work 配置
   回线性 Rec2020（colorin 同款回落；HDR 工作类无对应）。
4. 评审级教训：`init` 只写节点值、`$DEFAULT` 由框架注释放置（门按此拆断言）；
   TU 探针须复刻 `init_pipe` 建曲线（零化 struct 的 `curve_changed` 全 FALSE，
   `set_point(NULL)` 即崩）；正向补偿读 input 腿（曾误喂 output 腿，sRGB 下
   现形；线性配置两腿一致故首轮门没抓到）。

## §15 对照架单一定义规则（B111F）

1. 外部链接函数在对照架里只许一个翻译单元定义。`curve_tools.c` 的 11 个
   外部符号定义唯一归 `csrc/curves_tu.c`，声明在 `csrc/curves_decls.h`
  （定义单元在 verbatim 之后含入，签名错即编译错）；后来者
   （B11-3 `tonecurve`）只含 `curve_tools_header.inc` + `curves_decls.h`，
   禁含 body 段。`static inline` 族可按需直含。
2. 同规则第二族（门自查发现）：`iopprofile_pipeget.inc` 3 个 verbatim getter
   定义唯一在 `overexposed_tu.c`，`rgbcurve_tu.c` 删含入、声明走 `dt_shim.h`
  （B7-2 `dt_iop_image_copy` 先例）。
3. 门：`cargo xtask check-oracle-symbols`（B111F 立）：对照架静态库内跨目标
   文件重复定义即失败，接进 `Scripts/rust-test.sh`，每条 lane 全套自动过门。

## §16 rgblevels 对照面（B11-2，提交期查表 + 右侧 `powf` 外推 + 双臂）

1. 逐字面：`src/iop/rgblevels.c` 六段（枚举/参数结构 `40-59`、管线数据结构
   `86-91`、`_compute_lut` `181-216`、`commit_params` `834-863`、`init`
   默认值 `909-923`、`process` `1239-1369`），清单见 `extract.sh` 的
   `rgblevels` case（6 行）与 `upstream/MANIFEST.md` 的 `rgblevels` 节。不抽：
   `legacy_params`（不存在）、OpenCL 核、GUI（自动色阶、区域拾取、绘制控件）。
   复用：`for_each_channel`（`highlights_simd.inc`）、`dt_rgb_norm` 与两个
   亮度帮手、TRC 内联腿、`mixf`、Lab/XYZ 帮手、`copy_pixel`。
   `init_pipe` 只有 malloc（默认拷贝与建表都在 `commit_params` 里）；提交期
   联动折叠（三通道全取第 0 通道）是 `commit_params` 原文。上游回调重名
   （`process`/`commit_params`/`init`）经 `rgblevels_*` 宏改名，`.inc` 字节
   零触。TU 三个直接入口探针、无链级（`process` 恒先跑 verbatim commit，
   LUT 派生在像素探针内确定性重跑）；唯一与 rgbcurve 不同的设计是
   work-profile 只有单一可选输入腿（`_compute_lut` 不读 profile）。
2. 门：`crates/lightamer-iop-display/tests/rgblevels_oracle.rs`（全逐位）——
   默认门（`init` 建立的三元组值；autoscale/preserve 在 verbatim `init` 里
   不写，门按零值断言，`$DEFAULT` 注释给余下 shipped 默认）+
   表门（独立重算公式对 oracle commit 全表 3×65536 + 三 `inv_gamma`；联动/
   独立 × 多组三元组，退化零宽/灰越界在内）+ process 门（合成双尺寸浮点图 ×
   独立/联动+NONE/联动+全七范数+未知码 × 线性/sRGB/无 profile；独立臂 alpha
   直通按就地等价断言；零宽三元组排除在像素门外，`(int)` 上溢在 C 未定义，
   Rust 侧饱和——值域内逐位一致）+ 默认恒等门 + 负测（坏码/短表拒收，未知
   范数码接受，退化提交不 panic，roi 不等拒收）。整链门
   `apps/lightamer-cli/tests/rgblevels_gate.rs`（22 MP 三变体：独立三通道 /
   联动 LUMINANCE / 联动 NONE；四硬门 + 最佳偏移 + prefs 前后对；另有
   rgbcurve+rgblevels 双模块探针序门；61 MP 主变体内存线另跑）。
3. 已知偏离（模块文档注释亦登记）：`commit` 恒重建（无 `curve_changed` 式
   缓存）；独立臂 alpha 直通（上游原地处理等价）；表下标 `as` 饱和（C 未定
   义，在值域内一致）；无 work 配置恒走 NULL 腿；不可构建的 work 配置回
   线性 Rec2020（colorin 同款回落）；退化参数在设置层拒绝、`commit` 永不
   拒绝（verbatim 行为）。
4. 评审级教训：`commit` 关括号是 863（不是 864），`process` 开头是 1239
   （不是 1238）；`for_each_channel` 的家是已在册的 `highlights_simd.inc`，
   不是新 shim；in/out 腿分离只适用于有 TRC 的模块，本模块只有单一输入腿；
   `levels` 是每通道 3 个 float 的平铺三元组，不是交替对；`pow`/`powf` 必须
   双钉（commit 端 f64、process 端 f32）。

## §17 tonecurve 对照面（B11-3，提交期 16 位表 + Lab 放缩 + 四臂 + 右侧/双侧幂律外推）

1. 逐字面：`src/iop/tonecurve.c` 八段（参数结构 `73-112`：通道枚举 +
   20 节点结构 + 联动枚举 + `preserve_colors`；管线数据 `137-148`：
   三曲线/三表/15 系数；`legacy_params` `191-303` v1/v3/v4→v5；
   `process` `384-506` 四臂 + 第 4 通道直通；`_tonecurve_nodes` `727-731`；
   `commit_params` `733-852`：重建/`set_point` 双路径 + 16 位采样 +
   Lab 放缩 + XYZ/RGB 改写 + 15 系数；`init_pipe` `861-887` 未钳制节点数
   恒等表；`init` `932-949` 默认 2/3/3 节点），清单见 `extract.sh` 的
   `tonecurve` case（9 行）与 `upstream/MANIFEST.md` 的 `tonecurve` 节。
   不抽：机身预设表、OpenCL 核、GUI。复用：11 曲线符号只声明
   （`curve_tools_header.inc` + `curves_decls.h`，B111F 规则，八段 body 禁含）、
   `draw_curve_*` 四段（`static inline`）、`estimate_exp`（B11-1 在册）、
   prophoto Lab 往返（`tonecurve_prophoto.inc` 新抽两 wrapper，
   逐像素矩阵复用在册 `colorspaces_prophoto.inc`）、`rgb_norms` +
   `iopprofile_luminance` + `colorspaces_luminance.inc`（RGB 臂）、
   `dt_ioppr_*` getter 声明走 `stubs/dt_shim.h`（定义唯一在
   `overexposed_tu.c`）。回调重名经 `tonecurve_*` 宏改名（含 `init_pipe`：
   rawprepare TU 已占该全局名），`.inc` 零触。两直接探针
   （`oracle_tonecurve_commit`：栈 params + verbatim `init_pipe` 建曲线 +
   verbatim `commit_params` → 三表 + L 系数 3 + ab 系数 12；
   `oracle_tonecurve_process`：同形 commit 后 verbatim `process` 跑整图，
   RGB 臂 profile 经 TU 内注入、可空腿只配 `preserve == NONE`）。
   修补史：初版探针预 malloc 的 `data` 被 verbatim `init_pipe` 覆盖
   （它恒新 malloc 并改写 `piece->data`），commit 拷了陈旧零块——
   全零表即此坑；修为 `piece.data` 回读（process 探针同坑同修，像素碰巧
   对因它读的是 `piece`）。
2. 门：`crates/lightamer-iop-display/tests/tonecurve_oracle.rs`（全逐位）——
   默认门（verbatim `init` 2/3/3 节点 + 恒等锚；shipped 开关走 `$DEFAULT`
   注释：type 2、RGB 联动、unbound、AVERAGE）+ 表门（4 模式 × 4 类型组 ×
   4 节点组，全表逐项 + 15 系数；XYZ/RGB 改写表单独覆盖）+ process 门
   （合成双尺寸 Lab 浮点图 × 独立双 unbound 档/Lab/XYZ/RGB×{NONE,AVERAGE,
   LUMINANCE} 四通道逐位；默认恒等逐位；`commit` 表函数 `pub` 直比，
   测试内不另抄公式）+ 负测。整链门
   `apps/lightamer-cli/tests/tonecurve_gate.rs`（22 MP 双变体：独立三通道 /
   RGB 联动默认保持；四硬门 + 最佳偏移 + prefs 前后对；61 MP 主变体内存线
   另跑）。逐位门教训：XYZ/RGB 臂的 L 必须被 Lab 重转换覆盖
   （初版只写 a/b 留了改写后 G/Y 表查出的 L，RGB 恒等即现形）。
3. 已知偏离（模块文档注释亦登记）：无状态管线恒重建三曲线（无
   `curve_nodes` 缓存）；不可采样通道落恒等（verbatim 返错）；表下标
   `as` 饱和（C 未定义在值域内一致）；不可达 prophoto 回线性 Rec2020；
   旧版本 XMP 按长度拒（只认 v5 520 字节，temperature/highlights 同例）。

## §18 混合对照面（B14-0b，均匀不透明度）

1. 写口：`develop-probe` 的 XMP 写口按条带 blend blob——无蒙版条目沿用
   `blendop_version="10"` + 压缩默认 blob（`blend.h` 缺省 = DISABLED，不混合）；
   带不透明度条目写 `blendop_version="15"` + 小写 hex 裸结构体（420 字节，
   `BlendParams::encode_le`；`exif.cc:4071-4135` 读入 hex 即裸解码）。
   `blend_mode`（偏移 8）可写十二个本波模式（`BlendParams.mode`，构造后经
   `with_blend_mode` 指定；`uniform`/`shaped` 仍写 `0x18` = NORMAL2，既有夹具字节不变），
   `blend_parameter`（偏移 12）恒 `0.0`——本写口只发 Lab / RGB 显示两个空间，行函数不读它。
   420 字节与 23 个字段偏移由对照架 `blend-params` 条目逐字钉死
   （`csrc/blend_params_tu.c` 的 `_Static_assert(sizeof == 420)` + 全 `offsetof`；
   `blend.h:187-236` @ `0217b5f1d5`）。
2. 基线行为（22 MP DNG 实测）：写口必须把 `blend_cst` 写成模块自己的混合
   空间（`BlendColorspace`：Lab 模块如 `tonecurve` = `DEVELOP_BLEND_CS_LAB (2)`；
   `workflow=none` 的 RGB 模块如 `exposure` = `DEVELOP_BLEND_CS_RGB_DISPLAY (3)`）。
   上游 `_default_blendop_params` 里的 `CS_NONE (0)` 只是模板——暗房经
   `dt_develop_blend_init_blend_parameters`（`blend.c:121-127`）覆盖成模块空间；
   `dt_develop_blend_process` 的两个 `switch (blend_csp)`（`blend.c:1244-1275` 的
   make_mask + `:1344-1365` 的混合算子）对 `0` 都落 `default: break;`，
   **既不乘不透明度也不执行混合**，模块 100% 原样放过。B14-0b 曾把 0 写死，
   `-d pipe` 因而是 `IOP_CS_NONE, BLEND_CS_NONE`（dt 侧完全没混合，B14-0bF
   首个变体 `exposure-0: mean_lsb 7941.84` 即此）。修正后 `-d pipe` 实测报
   `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`（`b140b_probe` 强断言，且禁止
   `BLEND_CS_NONE` 出现）；读入时 `mask_mode = 1` 就地迁成 flexi（17），
   两条渲染同像素（`migrate_legacy.c` 的 `_migrate_to_uniform` +
   `blend.c:1157-1225` 空组 `fill 1.0`）。`raw (1)` / `rgb_scene (4)` 暂不暴露，
   后者还需同步四个 `blendif_boost_factors = -6.64385619f`（`blend.c:100-119`）。
3. 门：`apps/lightamer-cli/tests/blend_gate.rs`（`exposure` +1EV ×
   不透明度 {0, 50, 100} 三档 + `tonecurve` RGB 联动 L × 同三档；
   Lab 缩放往返路在 tonecurve 三档里。四硬门 + 最佳偏移 + prefs 前后对，
   单遍 + 逐 PNG sha256 确定性记录（`print_png_shas`；重跑对哈希）；
   另有基线侧判别两对：0 对空历史、100 对无 blend 同模块，皆须过四硬门）。
   引擎路门：`develop.set` 置 exposure+blend → `Engine` 导出与探针 PNG
   逐字节相同（22 MP）。
4. 探针选项：`develop-probe --exposure EV --blend MOD:OPACITY[:MODE]`（可重复，
   末胜，模式也取最后一次；MODE 缺席 = `normal2`，名字只认 `BlendMode` 的线上名，
   用法错误的信息列出十二个；未知模块/无混合声明/域外一律类型化拒绝）。注意探针的
   MODE 缺席 = normal2，而引擎 `develop.set` 的 `blend` 缺席 = 保留已存模式——两者语义
   不同，别混用。演示：
   `blend-demo --input RAW --out DIR [--evidence DIR]`（三档 0/50/100 +
   禁用/缺席直通对字节同；`Scripts/rust-b14-blend-demo.sh` 一键跑）。
5. 实跑结论（2026-12-09 B14-0bF2，修正 `blend_cst` 后，22 MP）：
   六档最佳偏移全 `(0,0)`，`mean_lsb` = exposure 0/50/100 依次
   0.002137 / 0.002527 / 0.002728，tonecurve 依次 0.002651 / 0.004280 /
   0.005563；`max` = 1/1/1/1/12/24；`in_tol` 恒 1.0、coverage 1.0。
   判别四对：`exposure` at0-vs-empty 与 full-vs-noblend 均 0；`tonecurve`
   at0-vs-empty 0.001160、full-vs-noblend 0.000416（`max` ≤ 1）。
   引擎门：`Engine` 导出与探针 PNG 逐字节相同（5760×3840，16-bit）。
   `b140b_probe`：`-d pipe` 两路（`mask_mode` 1/17）均报
   `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`，无 `BLEND_CS_NONE`，两渲染像素相等、
   prefs 前后逐字节一致。

6. 十二模式整链门（B14-2c，2026-12-13）：`apps/lightamer-cli/tests/blend_mode_gate.rs`，
   三道 `#[ignore]`（`blend_modes_rgb_match_baseline` / `blend_modes_lab_match_baseline` /
   `blend_mode_engine_export_matches_probe`），日志前缀 `blend-mode-gate:`，门机件照
   `blend_gate.rs` 自带一份。XMP 与探针同参：`BlendParams::uniform/shaped(空间, 50).with_blend_mode(mode)`
   对 `--blend MOD:50:MODE`；带蒙版的组 = 圆心 0.5/0.5、半径 0.25、border 0.05（`mask_gate`
   同款）。每变体依次断言链序、舞台 `process_calls == 1`、尺寸、九偏移（**最优必须是
   `(0,0)`**，因为判别网格按同坐标比较）、覆盖率 ≥ 0.99、四硬门，并逐 PNG 记 sha256。

   - **RGB 段**：`rgbcurve` 联动单调 Hermite、luminance 保持，节点
     `(0,0)(0.15,0.25)(0.35,0.3)(0.6,0.65)(1,1)`，50% × 十二模式，另加
     `exposure` +1 EV + 圆蒙版的 multiply / normal2。**与任务书首稿的偏离**：首稿用
     `rgbcurve_gate` 的 S 曲线 `(0,0)(0.4,0.3)(0.7,0.75)(1,1)`，两个对角交点落在本样张
     曲线输入直方图（~0.15-0.45）之外，实测基线侧 `darken` 对 `normal2` 的判别均值
     **0.165 LSB16 < 1**（基线把 darken 当 normal 也会过门）；换成上面这条后，
     above-diagonal 带（0-0.28、0.48-0.6）与 below-diagonal 带（0.28-0.48）都落在
     实测区间，判别恢复正常。
   - **Lab 段**：`tonecurve` RGB 联动 L `(0,0)(0.35,0.28)(0.7,0.72)(1,1)`（`blend_gate`
     同款），50% × 十二模式，另加同一圆蒙版的 softlight / normal2。
   - **bounded 只报数**：`bounded` 与 `normal2` 的差只出现在 lerp 越出 [0,1] 的像素，
     导出又钳一次；实测基线侧均值 0.052（RGB）/ 0.185（Lab），不判红。
   - 实跑（release、单线程）：RGB 182 s、Lab 224 s、引擎 15 s。**全部 28 个变体**
     `best=(0,0)`、coverage 1.0、`in_tol` 1.0；逐变体 `mean` 0.000274-0.005407，
     `max` ≤ 17（`p99/p95/p50` 除少数 0 外全 0）。RGB 段各变体 mean：
     normal2 0.003090、average 0.002584、difference2 0.003130、bounded 0.003090、
     lighten 0.003055、darken 0.002172、screen 0.004090、multiply 0.001922、
     add 0.003219、subtract 0.000302、overlay 0.002159、softlight 0.002157、
     masked-multiply 0.002084、masked-normal2 0.002209。Lab 段：
     normal2 0.004280、average 0.003589、difference2 0.002975、bounded 0.004281、
     lighten 0.002801、darken 0.003963、screen 0.004364、multiply 0.003355、
     add 0.005407、subtract 0.003089、overlay 0.003573、softlight 0.003433、
     masked-softlight 0.002795、masked-normal2 0.003013。
   - **判别**（步长 8 的 u16 网格均值，LSB16；每格三行 = 基线 `mode` vs 基线
     `normal2`、交叉 `ours(normal2)` vs `dt(mode)`、交叉 `ours(mode)` vs `dt(normal2)`；
     全部 ≥ 1 才过）：RGB 均匀 average 1439/1439/1439、difference2 4701/4701/4701、
     lighten 62/62/62、darken 2966/2966/2966、screen 3184/3184/3184、
     multiply 7613/7613/7613、add 3847/3847/3847、subtract 22370/22370/22370、
     overlay 4599/4599/4599、softlight 3755/3755/3755、bounded 0.052/0.055/0.055（只报数）；
     RGB 蒙版 multiply 1405/1405/1405。RGB 专对 `ours(darken)` vs `dt(difference2)` 与
     反向各 1735。Lab 均匀 average 775、difference2 6472、lighten 1548、darken 198、
     screen 6750、multiply 5358、add 10095、subtract 12887、overlay 995、softlight 1067，
     bounded 0.185（只报数）；Lab 蒙版 softlight 176。
   - **反向对照**（改一处 → 只跑 `rgbcurve-multiply` 或 `engine-exposure-multiply` → 看红 →
     `git checkout --` 还原，树干净）：① `xmp.rs` 的 multiply 枚举值临时写成 `0x18` —
     红（mean 7614.9）；② `develop_probe::apply_blends` 不挂模式 — 同红；③
     `lightamer-blend` 的 `mix_rgb_multiply` 临时换成 normal 式子 — 同红；④ 引擎
     `parse_blend` 丢 `mode` 键 — 引擎导出与探针不再逐字节。
   - **引擎门**：`develop.set` 的 `{"opacity": 50.0, "mode": "multiply"}`（exposure +1 EV）
     与 `{"mode": "softlight"}`（tonecurve）各与探针链逐字节相同（5760×3840，sha 相同）。
   - **演示**（`Scripts/rust-b14-blend-demo.sh`，7 帧 × 两遍逐字节）：multiply 帧
     mean=62.08、`mad_vs_0`=16.691、`mad_vs_50`=33.739；screen 帧 mean=106.42、
     `mad_vs_0`=27.655、`mad_vs_50`=10.605（`mad_vs_50` 对 normal @50）；证据 7 张缩略图
     共 2812 KB，已有五张 sha256 不变。
   - **机器线**：2026-12-13 02:07-03:23 Data 卷 6.0-22.1 GB（他人 `Darktamer` 的
     `/private/tmp/dt*` 临时目录，未动），G4 恒红；内存空闲 37-62% 波动。本 lane 把
     `TMPDIR` 指向外置卷（Data 足迹清零），逐门/演示前记读数后运行（B2a 旁路先例，
     见 `waves/B142C-REPORT.md` §1）；无一个 22 MP 门超过 4 分钟、无 OOM。

## 19 成形蒙版对照面（B14-1a，2026-12-09）

**夹具形态（钉子 `0217b5f1d5` 实测可收）**：一条 `exposure` 历史，`blendop_version=15`，
`blendop_params` = 420 字节裸 `dt_develop_blend_params_t`：`mask_mode = 17`
（`DEVELOP_MASK_ENABLED | DEVELOP_MASK_FLEXI`）、`blend_cst = 3`（`RGB_DISPLAY`）、
`opacity`、`mask_id` = 组的 formid。`darktable:masks_history` 写 flexi 组：

- 组行：`mask_type = 4`（`DT_MASKS_GROUP`）、`mask_version = 7`、`mask_nb` = 1 + 成员数、
  `mask_points` = 240 字节组标记（`dt_masks_point_group_t`，`state = 1 << 18`
  `DT_MASKS_STATE_GROUP_MARKER`、`opacity = 1.0`、`group_opacity = 1.0`）后接每个成员的
  240 字节组点（`formid`/`parentid`/`state`/`opacity`/零 refinement/空 name/
  `group_opacity`/空 preset_note）。
- 成员行：圆 = `mask_type = 1`、16 字节 `dt_masks_point_circle_t`
  （center[2]/radius/border）；渐变 = `mask_type = 16`、28 字节
  `dt_masks_point_gradient_t`（anchor[2]/rotation/compression/steepness/curvature/
  state；state 1 = linear、2 = sigmoid）。
- 每行 `mask_num` = 该组所属历史条目号（单条目夹具 = 0）；`exif.cc` 的
  `_read_masks_v3` 按 `Xmp.darktable.masks_history[n]/darktable:mask_*` 读，
  `mask_src` 键必须存在（12 个零字节即可，`exif.cc:4606-4615`）。
- 布局钉死：`csrc/mask_tu.c` 对逐字片段 `_Static_assert` 了
  `sizeof(dt_masks_point_group_t) == 240`、`group_opacity` 偏移 172、
  circle 16、gradient 28、refinement 28；XMP 写口（`xmp::MaskGroup`）镜像这些字节。

**基线读数（22 MP `5G4A9394-compressed-lossless.DNG`，`tests/mask_gate.rs` 探针）**：

```
      1.5634 process                   CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB 675MB
      1.6624 blend with form           CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB, BLEND_CS_RGB_DISPLAY
```

正对照（同时不同于「有模块不混合」与「无模块」两个参照）：

| 夹具 | mean\|masked−noblend\| | mean\|masked−empty\| | 不透明点 −noblend / −empty | 空白点 −empty / −noblend |
|---|---|---|---|---|
| 圆（0.5/0.5，r 0.25，b 0.05） | 6572.348 | 1369.491 | 0 / 10615 | 0 / 6206 |
| 渐变（0.5/0.5，rot 0，comp 0.1，sigmoid） | 4196.690 | 3745.149 | 2 / 11472 | 1 / 10255 |

**门**：`crates/lightamer-pipeline/tests/mask_oracle.rs`（合成 ROI 对逐字
`_circle_get_mask_roi`/`_gradient_get_mask_roi`，全部采样按位相等）；
`apps/lightamer-cli/tests/mask_gate.rs`（22 MP 两形状四硬门 + 正对照 + 引擎路逐字节）；
黄金 `fixtures/oracle/expected-g12-exposure-circle.xmp`。

## 20 蒙版坐标架（B14-1aF，2026-12-09）

上游的蒙版形状按**未裁剪的整张传感器图**归一化，再经 rawprepare 的裁剪偏移映射进管线：

- 管线输入 = 未裁剪 raw 缓冲（`src/imageio/imageio.c:1236-1237` → `pixelpipe_hb.c:397-407`
  `pipe->iwidth/iheight`；装载器 `imageio_rawspeed.cc:323-336` 存 `getUncroppedDim()` 到
  `img->width/height`，管缓冲按它分配）。
- 形状中心/半径乘 `pipe->iwidth/iheight`（`masks/circle.c:1162-1168`、
  `masks/gradient.c:1293-1301`）。
- 圆的输入架外轮廓经 `dt_dev_distort_transform_plus`（`circle.c:1229-1231`）、网格点经
  `dt_dev_distort_backtransform_plus`（`:1305-1307`）进出模块坐标；rawprepare 的
  `distort_transform` / `distort_backtransform`（`iop/rawprepare.c:208-231` / `:233-256`）
  按 `(left, top)` 平移，`scale = buf_in.scale / iscale` 在 FULL 管线为 1。

**三张样张的解码读数**（`lightamer-cli decode --dump`）：

| 样张 | 有效区 | 未裁剪 | crop left/top/right/bottom |
|---|---|---|---|
| `5G4A9394-compressed-lossless.DNG`（22 MP 门） | 5760×3840 | 5920×3950 | 140 / 96 / 20 / 14 |
| `Panasonic_DC-S9_ISO200_3_2.RW2`（零裁剪回归） | 6016×4016 | 6016×4016 | 0 / 0 / 0 / 0 |
| `7RM5-LosslessCompressedLarge.ARW`（用户相机） | 9568×6376 | 9728×6656 | 0 / 0 / 160 / 280 |

DNG 上声明形状（0.5/0.5，r 0.25，b 0.05）→ 圆心 **(2820, 1879)**、半径 **987.5**、外缘
**1185**（管线坐标）；B14-1a 的「有效区 + 恒等空间」给出 (2880, 1920) / 960 / 1152，
与钉版基线差 `mean 119.755 LSB`。修正后的整链读数见 `waves/B141AF-REPORT.md`。

**逐字片段（新增，`mask` 条目 14 → 16 行，manifest 403 → 405）**：

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `mask_rawprepare_transform.inc` | `src/iop/rawprepare.c` | `79f724de` | 208-231 (`distort_transform`) |
| `mask_rawprepare_backtransform.inc` | `src/iop/rawprepare.c` | `79f724de` | 233-256 (`distort_backtransform`) |

对照架的 `dt_dev_distort_*` 桩不再恒等：它们按 `MaskRegion.crop_x/crop_y` 组一个栈上 piece
（`buf_in.scale = iscale = 1`）调上面两段。B14-1a 的「链上无几何模块 ⇒ 恒等」前提只对零裁剪
样张成立。

## 21 ellipse 成形蒙版（B14-1b，2026-12-09）

**形态**：`masks_history` 成员行 `mask_type = 32`（`DT_MASKS_ELLIPSE = 1 << 5`）、
`mask_version = 7`、`mask_points` = 28 字节小端 `dt_masks_point_ellipse_t`：
`center[2]`（8）+ `radius[2]`（8）+ `rotation`（4，度）+ `border`（4）+
`flags`（4，`DT_MASKS_ELLIPSE_EQUIDISTANT = 0` / `_PROPORTIONAL = 1`）。布局由
`csrc/mask_tu.c` 的 `_Static_assert(sizeof == 28)` 与 `offsetof(flags) == 24` 钉死；
写口 = `xmp::EllipseMask::encode_le`，成员循环与 group 行沿用 B14-1a 的形态。

**光栅化**（`_ellipse_get_mask_roi`，`masks/ellipse.c:1790-1998`；值函数 `_fill_mask`，
`:1472-1537`）：归一化尺寸 = `pipe->iwidth/iheight`（未裁剪），中心 × `(wi, hi)`、
两半径与 border × `MIN(wi, hi)`；ROI 路**不交换长短轴、角度不减 90°**；
`total[k] = (proportional ? radius[k] * (1 + border) : radius[k] + border) * MIN(wi, hi)`；
轮廓点数 `l = (int)(M_PI * (ta + tb) * (1 + (3λ²)/(10 + sqrtf(4 - 3λ²))))`（double 参与、
`λ = (ta - tb)/(ta + tb)`），`ellpts = MIN(360, l)`；轮廓经 `distort_transform_plus`、
网格点经 `distort_backtransform_plus`（rawprepare 的装载器裁剪，与我方 `CropSpace` 同构）；
外沿比值 `ratio = (total2 - l2)/(total2 - radius2)` 用 **`CLIP`**（`math.h:86-87`，NaN → 0，
与圆的 `CLAMP` NaN 穿透相反）。

**逐字片段（append 4，`mask` 条目 20 行，manifest 405 → 409）**：

| File | Upstream path | Blob | Ranges |
|---|---|---|---|
| `mask_ellipse_fill.inc` | `src/develop/masks/ellipse.c` | `b4b99a2e` | 1472-1537 (`_fill_mask`；1536 = 函数右括号、1537 = 空行) |
| `mask_ellipse_roi.inc` | `src/develop/masks/ellipse.c` | `b4b99a2e` | 1790-1998 (`_ellipse_get_mask_roi`) |
| `mask_ellipse_flags.inc` | `src/develop/masks.h` | `f9d1d368` | 200-204 (`dt_masks_ellipse_flags_t`) |
| `mask_ellipse_point.inc` | `src/develop/masks.h` | `f9d1d368` | 240-247 (`dt_masks_point_ellipse_t`) |

`mask_tu.c` 的 `run_ellipse` 与 `oracle_mask_ellipse_roi` 照 `run_circle` 的体例（先整幅
清零、带 extent 调逐字函数、同一套 rawprepare 桩栈）；Rust 侧入口
`lightamer_oracle::probe_mask_ellipse_roi`。

**门**：`crates/lightamer-pipeline/tests/mask_oracle.rs` 的 `ellipse_matches_oracle_bitwise`
（有效区帧：grid 4/3/2/1、rotation 0/30/−75、radius 次序两向、成比例 flags、ROI 偏移、
部分在外、全在外、`border = 0` 的 rim `0/0` → CLIP → 0）与
`cropped_ellipse_matches_oracle_bitwise`（未裁剪 5920×3950 + crop 140/96 三档，正对照 =
有效区 + 恒等；A7R5 帧：9728×6656 对有效区 9568×6376、crop 0，正对照 = 区域尺寸）。
`apps/lightamer-cli/tests/mask_gate.rs` 的 `ellipse_matches_baseline`（22 MP 两档 + 区域
正对照）与 `mask_engine_ellipse_export_matches_probe`（引擎 == 探针逐字节）。
黄金 `fixtures/oracle/expected-g13-exposure-ellipse.xmp`。

## 22 画出来的蒙版穿过几何模块（B14-3a-2，2026-12-14）

**门**：`apps/lightamer-cli/tests/mask_transform_gate.rs`（八条 `#[ignore]`：四道 22 MP 整链门、
可达性读数、分块差图、缓存命中、引擎两对）。蒙版夹具 = 圆 (0.30, 0.65)、半径 0.12、羽化 0.04
（按未裁剪 5920×3950 归一化；离轴，避开 flip/转置的不动点）。基线 XMP = 几何条目在前（旧式默认
blend）+ 带蒙版条目在后（`BlendParams::shaped`，RGB display 或 Lab）；`emit_mask_row` 硬编码
`mask_num="0"`，门内把两条历史的蒙版行替换为 1 并断言命中数 = 1 + 成员数。实测：不替换时基线
仍记 `blend with form`（该二进制不按 `mask_num` 归属这一夹具），替换是语义卫生，不是渲染前提。

**基线链序（`-d pipe` 原始行，flip 变体）**：`get dimensions` → `rawprepare`(100, 5920×3950 →
5760×3840) → `highlights`(500) → `demosaic`(900) → `flip`(1900, 5760×3840 → 3840×5760) →
`pipe starting`（3840×5760）→ `finalscale`(8900)；回程 ROI IN = flip → demosaic → highlights →
rawprepare。非几何模块（temperature / exposure / colorin / colorout）不出现在 ROI 表；exposure
的混合行在 flip 之后：`... [export] exposure ... 3840x5760 ... IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`。
四个几何的 `-d pipe` 日志都出现 `blend with form`。

**四道门读数**（最优偏移均 (0,0)，覆盖率 1.0；16 位 LSB）：

| 门 | 输出 | mean | max | p99 | p95 | in_tol | 三通道均差 |
|---|---|---|---|---|---|---|---|
| flip 5 + 蒙版 exposure | 3840×5760 | 0.002181 | 1 | 0 | 0 | 1.000000000 | 2.7e-9 / 1.2e-8 / 7.2e-9 |
| ashift rot3 + 蒙版 exposure | 5953×4136 | 0.149104 | 40251 | 1 | 1 | 0.999999553 | 1.7e-7 / 1.2e-7 / 9.4e-8 |
| lens auto + 蒙版 exposure | 5760×3840 | 0.002359 | 1 | 0 | 0 | 1.000000000 | 2.8e-9 / 1.2e-8 / 8.4e-9 |
| crop + 蒙版 tonecurve（Lab） | 2880×1920 | 0.003173 | 4 | 0 | 0 | 1.000000000 | 1.6e-8 / 1.8e-8 / 2.0e-9 |

ashift 的 max 40251 落在极少数边缘像素（p99 = 1、均值 0.149），四硬门按定义通过。

**判别**（同一蒙版、同一带蒙版模块，基线去掉几何条目）：
- flip：尺寸 3840×5760 对 5760×3840；crop：2880×1920 对 5760×3840；ashift：5953×4136 对 5760×3840。
- lens（同尺寸）：mean **2351.421522**、max 65535、p99 9676。
- 蒙版级正对照（flip 同几何、圆心换到 (0.65, 0.30)）：mean **695.393833**、max 17335、p99 12484。

**引擎两对**：`develop.set` 的 flip 5 + 蒙版 exposure、crop + 蒙版 tonecurve，导出与探针链
**逐字节**相同（带两边长度的 `assert!`）：3840×5760 与 2880×1920。

**分块差图**（`Pipe::with_budget_and_floor`）：
- lens 1.1 GB（lens 9 次 process；demosaic / exposure / colorin / colorout 各 1 次）：带蒙版
  untiled 对 tiled 的 PNG **max 119 / mean 0.089343 / p99 1**；去掉蒙版与 exposure 的对照
  **max 119 / mean 0.088681 / p99 1**。结论：lens 的分块不是逐位——逐块重采样的网格在块边界
  重启（与蒙版无关；同一接缝在无蒙版对照里复现）。任务书预期的 0/0/0 不成立，门用 max ≤ 1024
  （1 LSB8）的接缝上限。
- crop + 蒙版 tonecurve 580 MB：trace 里八个节点全 `calls=1`（断言钉住 `tonecurve` 的那一行），
  差图 **0 / 0 / 0**。结构原因：同尺寸节点的
  缺省 tiling factor = 2，`check_footprints` 的下界（输入+输出 = 2F）恰好等于 `decide` 的 fit
  门（2F ≤ 预算），所以这类节点恒不分块；「只有 exposure 自己被分块」不可达。
- 「lens 与 exposure 两行都 >1」同样不可达：exposure 即上述同尺寸节点。实测 trace 里 lens 9 次、
  exposure 1 次。

**缓存命中**（同一个 `Full` 管子，6 GiB 预算 / 8 槽 / 3 GiB 面额；链 = 带圆蒙版的 exposure，
无几何）：第二次渲染 rawprepare / temperature / highlights / demosaic `hit=true calls=0`；
exposure（半径 0.12 → 0.14）、colorin、colorout `hit=false calls=1`；两次 PNG 字节不同。

**反向对照**（临时改 → 跑门 → `git checkout --` 还原）：
1. `ChainSpace` 两个批量方法改恒等：四道门全红——flip mean 660.589564（in_tol 0.899274）、
   ashift 75.686597（0.972261）、lens 137.157879（0.963578）、crop 436.986001（0.874808）。
2. 探针链丢掉 flip 节点：flip 门在链序断言红（7 个 id 对 8 个）。
3. 引擎 `merged_settings` 不写 flip 的 orientation：引擎对在尺寸断言红（5760×3840 对 3840×5760）。

**耗时与机器线**：八条 release 单线程合计 146.50 s（过程轮 142.53 s）；每次门跑前 `Scripts/machine-guard.sh` 通过、
`memory_pressure` 空闲 61–66%。基线 PNG 的 sha 逐次不同（PNG 元数据块），像素门才是证据；我方
PNG 的 sha 跨轮稳定（flip `48cd3f83…`、ashift `0ccd4353…`、crop `a46231d1…`）。每条门在首次
基线前与最后一次后 `defaults export org.darktable`，两份逐字节相同（全部通过）。
