# UP3-1 报告：把基线对照二进制换钉到 `932be3daa`

- 日期：2026-12-14
- lane：UP3-1（omp 执行；只重建对照二进制、冒烟、量像素差、换锁、同步文档——不动 Rust 代码、不跑 cargo）
- 开工 HEAD：`7491296c`（跟踪面干净）
- 开工时刻：14:12:56（墙钟计时起点）；收工时刻见文末
- 跟踪 issue：#51（提交尾注 `refs #51`）
- 构建根：`~/Library/Caches/LightamerOracle/dt-932be3daa/`（`src/`、`build/` 保留；`tmp/` 按收尾要求删除）
- 安装前缀：`<spike>/oracle/dt-932be3daa/`（`<spike>` = Lightamer-rust-spike）
- 全程未装任何软件；未运行 `darktable` 图形二进制；未读写用户照片库；未读凭据文件；未碰参考克隆 `refs/dt-master`、`external/rawspeed` 子模块与同级 `darktable`/`darktamer`。

## §0 摘要

- 新钉：darktable `932be3daa01f0d1bb765bcf2bb868acfcb995fb7`（`nightly-45-g932be3daa`，2026-12-13 23:03 +0100）+ rawspeed `0247e2382cabbb3bb3f74b482e208e027a6c41b8`（develop）。Release 配方与 UP2-b 相同；唯一构建偏离仍是 C/C++ Release 旗标追加 `-Wno-unused-function`（`tiling.c` 的 OpenCL 专属静态函数撞上游 `-Werror`，只压诊断）。
- `<spike>/oracle/dt-932be3daa/bin/darktable-cli --version` = `darktable 932be3d`。
- 严格浮点落地（`build.ninja` 亲核）：`colorin` / `demosaic` / `cacorrect` / `channelmixerrgb` / `lens` 编译行末尾带 `-fno-fast-math -ffp-contract=off`，`highlights` 带 `-fno-fast-math`；`colorout` / `gamma` / `flip` 仍走全局 `-O3 -ffast-math -fno-finite-math-only`。**本钉把 `lens.cc` 也纳入了严格旗标**（与任务书预设「lens 仍走全局 fast-math」不同，以源码为准单列于 §2.7）。
- 结构变化：本钉把每个 iop 编成独立插件模块 `lib/darktable/plugins/lib<name>.so`（生成的 `introspection_<src>.c` 直接 `#include` 原 iop 源）；iop 像素代码不再全部链进 `libdarktable.dylib`。
- 三跑确定性：新二进制默认线程两跑 + 单线程一跑，IDAT、解压扫描线与解压后的 16 位样本逐字节相同（IDAT sha256 前缀 `1e7c67067e206a61`，解压流 `41d4bb53728260dd`）。
- 新旧钉默认链像素差（单线程 16 位 PNG）：61,005,568 像素中 **1,905 像素（0.0031%）**有差，183,016,704 样本中 1,908 个不同（0.0010%），**全部恰为 ±1 LSB16**（`max_abs` 1，`mean_abs` 1.04e-5 LSB16），没有任何通道差 >1。旧二进制输出与 UP2-b 报的 `0217b5f1d5` 读数逐字节一致（可复现）。
- 偏好域 before/after 逐字节相同（1726 B，`cmp` exit 0）；旧安装目录 `<spike>/oracle/dt-0217b5f1d5/` 保留。

## §1 取源与子模块身份

开工磁盘 `df -m /System/Volumes/Data`：**41,197 MB 可用**（≥ 30 GB 门）。

```
$ git init src
$ git remote add github https://github.com/darktable-org/darktable.git
$ git fetch --depth 1 github 932be3daa01f0d1bb765bcf2bb868acfcb995fb7   # real 7.0s
$ git checkout --detach FETCH_HEAD
HEAD is now at 932be3d src/tests/integration: Update sub-module.
$ git rev-parse HEAD
932be3daa01f0d1bb765bcf2bb868acfcb995fb7
$ git log -1 --format='%H %ci %s'
932be3daa01f0d1bb765bcf2bb868acfcb995fb7 2026-12-13 23:03:11 +0100 src/tests/integration: Update sub-module.
```

`.gitmodules` 的 rawspeed URL = `https://github.com/darktable-org/rawspeed.git`（`branch = develop`）；superproject gitlink = `0247e2382cabbb3bb3f74b482e208e027a6c41b8`。子模块只初始化两个，都从上游取：

```
$ git -C src submodule update --init --depth 1 src/external/rawspeed   # real 3.8s
Submodule path 'src/external/rawspeed': checked out '0247e2382cabbb3bb3f74b482e208e027a6c41b8'
$ git -C src submodule update --init src/external/whereami             # real 2.2s
Submodule path 'src/external/whereami': checked out 'e07bc35ecd92ee4c3ac71cf0fb6b01132bfa50de'
$ git -C src/src/external/rawspeed rev-parse HEAD
0247e2382cabbb3bb3f74b482e208e027a6c41b8
$ git -C src status --porcelain
（空）
```

其余子模块（`LibRaw`、`OpenCL`、`libxcf`、`lua-scripts`、`tests/integration`）按任务书未初始化（`submodule status` 显示 `-` 前缀）。**未**用工作区 `external/rawspeed` 当来源。

## §2 CMake 选项、配置与编译旗标

### 2.1 选项表

`grep -c '^option(' src/DefineOptions.cmake` = **42 条**。对比方法：从 GitHub raw 取旧钉 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2` 的同一文件（54 行），`diff` 两份的 `^option(` 行——**零差异**（同名、同默认，42/42）。

### 2.2 配置（无偏离首轮）与依赖

```sh
cmake -S src -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DOpenMP_ROOT=/opt/homebrew/opt/libomp \
  -DUSE_OPENCL=OFF -DUSE_LUA=OFF -DUSE_XCF=OFF \
  -DUSE_LIBRAW=ON -DDONT_USE_INTERNAL_LIBRAW=ON \
  -DBUILD_TESTING=OFF \
  -DCMAKE_INSTALL_PREFIX=<spike>/oracle/dt-932be3daa
```

首轮配置成功：`Configuring done (28.1s)` / `Generating done (1.2s)`，无缺依赖。关键探测（configure 输出 + `CMakeCache.txt` 实读）：

```
-- Found OpenMP: TRUE (found suitable version "5.1", minimum required is "4.5")   # /opt/homebrew/opt/libomp
-- Found Pugixml 1.15                                                              # /opt/homebrew/lib/libpugixml.dylib
-- Found LCMS2  # LCMS2_LIBRARY=/opt/homebrew/lib/liblcms2.dylib
-- Using system LibRaw
libraw_LIBRARY:FILEPATH=/opt/homebrew/lib/libraw_r.dylib                           # 0.22.1，libraw::libraw_r
LensFun_LIBRARY:FILEPATH=/opt/homebrew/lib/liblensfun.dylib                        # Cellar/lensfun/0.3.4
JXL_LIBRARY:FILEPATH=/opt/homebrew/lib/libjxl.dylib                                # 0.11.2
PNG_LIBRARY_RELEASE:FILEPATH=/opt/homebrew/lib/libpng.dylib                        # 1.6.58
TIFF_LIBRARY_RELEASE:FILEPATH=/opt/homebrew/lib/libtiff.dylib                      # 4.7.2
```

cmake 4.4.3、ninja 1.13.2；`AI features: disabled`；`OpenCV not found`（HDR 自动对齐关闭）；无 `IsoCodes`/`Colord`（与 UP2-b 同类提示）。

### 2.3 唯一偏离（与 UP2-b 同因）

首轮构建在 **300/829** 处失败（与 UP2-b 的 299/828 同一条诊断，目标数 +1）：

```
FAILED: bin/CMakeFiles/lib_darktable.dir/develop/tiling.c.o
src/src/develop/tiling.c:92:19: fatal error: unused function '_maximum_number_tiles_cl' [-Wunused-function]
```

根因：该静态函数的调用点都在 OpenCL 代码臂内，`USE_OPENCL=OFF` 时无人引用；上游对 git 检出加 `-Werror -Wfatal-errors`。处理与 UP2-b 相同：不改源码，只把 C/C++ Release 旗标改为 `-O3 -DNDEBUG -Wno-unused-function`（只压诊断；未使用的静态函数本来就不发射，不改变优化级与浮点旗标）。重配 1.3 s，`Configuring done` / `Generating done` 无 error。

### 2.4 按目标严格浮点（`build/build.ninja` 原文摘录）

本钉的 iop 是 `add_iop` 生成的 MODULE_LIBRARY 目标；编译对象是 `lib/darktable/plugins/CMakeFiles/<name>.dir/introspection_<src>.c.o`（该生成文件 `#include` 原 iop 源，见 §2.7）。各对象 `FLAGS` 行尾（原文子串，可在 `build.ninja` 中逐字检索）：

```
colorin:         -D_DARKTABLE_RELEASE -std=c99 -arch arm64 -fPIC -fvisibility=hidden   -Werror -Wfatal-errors -Wno-error=pass-failed -include common/module_api.h -include iop/iop_api.h -fno-fast-math -ffp-contract=off
demosaic:        … 同上，行尾 -fno-fast-math -ffp-contract=off
cacorrect:       … 同上，行尾 -fno-fast-math -ffp-contract=off
channelmixerrgb: … 同上，行尾 -fno-fast-math -ffp-contract=off
highlights:      … -include iop/iop_api.h -fno-fast-math
lens:            -stdlib=libc++ -Xclang -fopenmp -march=native -g -O3 -DNDEBUG -Wno-unused-function -O3 -ffast-math -fno-finite-math-only -std=c++17 … -include iop/iop_api.h -fno-fast-math -ffp-contract=off
colorout:        -march=native -g -O3 -DNDEBUG -Wno-unused-function -O3 -ffast-math -fno-finite-math-only -D_DARKTABLE_RELEASE -std=c99 … -include iop/iop_api.h
gamma:           … 同 colorout（无严格浮点后缀）
flip:            … 同 colorout（无严格浮点后缀）
```

即：`colorin` / `demosaic` / `cacorrect` / `channelmixerrgb` 的 `-fno-fast-math -ffp-contract=off` 出现在行尾，晚于全局 `-ffast-math`，确实生效；`highlights` 只有 `-fno-fast-math`；`lens` 本钉新增双旗标；`colorout` / `gamma` / `flip` 仍带全局 `-O3 -ffast-math -fno-finite-math-only`。源码座位：`src/src/iop/CMakeLists.txt:88/100/127/135/173/192-194`。

### 2.5 `lib_darktable` 的 libraw

`build.ninja` 的 `bin/libdarktable.dylib` 链接行含 `/opt/homebrew/lib/libraw_r.dylib`（两次：libraw 与 rawspeed shim；另有 `lib/darktable/rawspeed/librawspeed.a`）。源码：`src/src/CMakeLists.txt:1415` 为 `target_link_libraries(lib_darktable PRIVATE libraw::libraw_r)`——即本钉 `USE_LIBRAW` 的系统 `libraw_r`（reentrant 变体），dylib 名从上一钉的 `libraw.25` 变为 `libraw_r.25`。

### 2.6 `_DARKTABLE_RELEASE`

按编译边统计（`build.ninja` 的 `FLAGS` 行）：C 编译边 **392 条，391 条带宏**；缺的唯一条 = `bin/external/CMakeFiles/whereami.dir/whereami/src/whereami.c.o`（非 darktable iop 代码）。C++ 编译边 **105 条，0 条带宏**。即宏仍只进 C 编译行。

### 2.7 与任务书预设不同的两处（以源码为准单列）

1. **`lens` 已有严格浮点旗标**：`src/src/iop/CMakeLists.txt:192-194` 为 `target_compile_options(lens PRIVATE -fno-fast-math -ffp-contract=off)`，`build.ninja` 对应对象行尾两份旗标俱在。任务书写「`lens` 是否仍走全局 `-O3 -ffast-math`」——本钉答案是否定的（只在全局旗标之前叠加，严格后缀在行尾生效）。
2. **iop 插件化**：`add_iop` 宏把每个 iop 编成独立 MODULE；`set_source_files_properties(... LANGUAGE "")` 使原 `.c` 不作为独立对象编译，实际由生成的 `introspection_<src>.c` 第 119 行 `#include "…/src/src/iop/<src>"` 带入。`nm` 显示 `libcolorin.so` 导出 `_process`/`_commit_params` 等 25 个 `T` 符号。因此「按目标的编译行」= 模块对象的 `FLAGS` 行（上表即按此摘录），`libdarktable.dylib` 不再包含 iop 像素代码。

## §3 构建、安装与身份

`Scripts/machine-guard.sh`（两次构建前各一次）：

```
GUARD PASS (heavy=0 free=59% swap=5990M disk=40GB)
GUARD PASS (heavy=0 free=59% swap=5990M disk=39GB)
```

`/usr/bin/time -l ninja -C build -j6`：exit 0，墙钟 **51.57 s**，目标图 **829**。`build/` 最终 **204 MB**（`du -sh`）。`ninja -C build install`：exit 0，5.5 s，前缀 **62 MB**；`bin/` 七件 = `darktable darktable-chart darktable-cli darktable-cmstest darktable-generate-cache darktable-mcp darktable-rs-identify`；`lib/darktable/plugins/` 99 项（97 个 `lib*.so` + 子目录 `imageio/`、`lighttable/`）。

```
$ <prefix>/bin/darktable-cli --version
darktable 932be3d
Copyright (C) 2012-2026 Johannes Hanika and other contributors.

See https://www.darktable.org/resources/ for detailed documentation.
See https://github.com/darktable-org/darktable/issues/new/choose to report bugs.
EXIT=0
```

`otool -L lib/darktable/libdarktable.dylib` 关键行：

```
/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib (compatibility version 3.0.0, current version 3.18.0)
/opt/homebrew/opt/lensfun/lib/liblensfun.1.dylib (compatibility version 1.0.0, current version 0.3.4)
/opt/homebrew/opt/exiv2/lib/libexiv2.28.dylib (compatibility version 28.0.0, current version 0.28.8)
/opt/homebrew/opt/libomp/lib/libomp.dylib (compatibility version 5.0.0, current version 5.0.0)
/opt/homebrew/opt/pugixml/lib/libpugixml.1.dylib (compatibility version 1.0.0, current version 1.15.0)
/opt/homebrew/opt/libraw/lib/libraw_r.25.dylib (compatibility version 26.0.0, current version 26.0.0)
```

`share/darktable/` 18 项：`darktable.bash darktablerc gdb_commands latex masks_group_presets.json mcp_tools.json noiseprofiles.json pixmaps pswp rawspeed shortcutsrc shortcutsrc.de style styles themes tools watermarks wb_presets.json`。

## §4 冒烟、确定性与新旧钉像素对照（只用 CLI）

隔离目录（全部在 `~/Library/Caches/LightamerOracle/dt-932be3daa/tmp/` 下）：新钉 `tmp/new/{config,cache,tmpdir}`，旧钉 `tmp/old/{config,cache,tmpdir}`。命令形：

```
<prefix>/bin/darktable-cli "$IN" <out>.png --out-ext png \
  --core [--threads 1] --configdir … --cachedir … --tmpdir … \
  --conf plugins/imageio/format/png/bpp=16
```

`$IN` = `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 主样张，只读）。开始前 `defaults export org.darktable tmp/prefs-before.plist`（EXIT=0，1726 B）。

### 4.1 四跑

| 运行 | 二进制 | 线程 | 墙钟 | 峰值 RSS（B） | 输出字节 | 跑前 uptime 负载 |
|---|---|---|---:|---:|---:|---|
| new-mt1 | 932be3daa | 默认（10） | 49.54 s | 2,440,511,488 | 310,964,563 | 2.52 |
| new-mt2 | 932be3daa | 默认（10） | 13.86 s | 2,746,023,936 | 310,964,563 | 3.27 |
| new-st1 | 932be3daa | 1 | 19.68 s | 2,757,787,648 | 310,964,563 | 3.00 |
| old-st1 | 0217b5f1d5 | 1 | 27.78 s | 2,761,326,592 | 310,964,616 | 3.14 |

单线程日志确认 `using 1 threads of 10 for openmp parallel sections (static)`；mt1 首跑含冷缓存，墙钟按范围读（机器上始终有别人负载，2.5–3.3）。

四张 PNG 全是 **9568 × 6376、bit depth 16、color type 2（16-bit RGB）、非隔行**；行过滤类型直方图同为 `{1:36, 2:127, 3:1888, 4:4325}`；块序 `IHDR iCCP iTXt cICP IDAT… IEND`（iCCP body 8522 B，每次运行内容/时间戳不同；iTXt 2400 B、cICP 4 B）。

### 4.2 三组真实 16 位像素比较

方法：标准库 `zlib` 解 `IDAT` 得解压扫描线流（含每行 1 B filter；`6376 × (1 + 9568×6) = 366,039,784 B`）；另一路用 `pngtopnm` 独立解码成 `P6 / maxval=65535` 大端样本。自写 C 工具（`/tmp` 一次性，退出前删除）把两条流解 filter 后逐样本比较，并在每第 97 行把自查的「zlib 解压 + 解 filter」结果与 `pngtopnm` 的样本逐字节对照：**66 行全等、0 不符**（证明两路解码一致，且确为 16 位样本，未降 8 位）。

| 比较 | IDAT sha256（前 16 hex） | 解压流 sha256（前 16 hex） | 不同样本 | 不同像素 | `max_abs` | `mean_abs` |
|---|---|---|---|---:|---:|---:|---:|
| new-mt1 vs new-mt2 | 均 `1e7c67067e206a61` | 均 `41d4bb53728260dd` | **0 / 183,016,704** | **0 / 61,005,568** | **0** | 0 |
| new-mt1 vs new-st1 | 均 `1e7c67067e206a61` | 均 `41d4bb53728260dd` | **0 / 183,016,704** | **0 / 61,005,568** | **0** | 0 |
| new-st1 vs old-st1 | `1e7c6706…` vs `e8e5ab43…` | `41d4bb53…` vs `697ab472…` | **1,908 / 183,016,704（0.001043%）** | **1,905 / 61,005,568（0.003123%）** | **1 LSB16** | **0.000010425 LSB16** |

旧钉本次的 IDAT/解压流前缀 `e8e5ab432aa0102b` / `697ab472f8043ac0` 与 UP2-b 报的 `0217b5f1d5` 新钉读数完全一致——旧二进制跨会话可复现。

新旧钉差异的分布：

- 全部 1,908 个差异样本都恰为 ±1 LSB16（桶 `|d|=1: 1908`，其余桶全 0）；**没有任何通道差 >1 的像素**（`>1: 0`，`>16: 0`）。
- 按通道：R=1,003 / G=239 / B=666 个差异样本；1,905 个差异像素中 3 个像素有两个通道同时差 1。
- 最大差样本（也是唯一量级）：`(x=7498, y=0)` 的 R 通道，new=3754 / old=3753。
- `mean_abs` 归一化后 1.0425e-5 LSB16（= 1908 / 183,016,704）。

### 4.3 偏好域

```
$ defaults export org.darktable …/tmp/prefs-before.plist   # EXIT=0, 1726 B
...（四次 CLI 全跑完）...
$ defaults export org.darktable …/tmp/prefs-after.plist    # EXIT=0, 1726 B
$ cmp prefs-before.plist prefs-after.plist                 # EXIT=0（逐字节相同）
```

未执行 `killall cfprefsd`，未删任何偏好域；用户既有 `~/.config/darktable`（12-14 01:04）与 `~/Library/Application Support/darktable`（11-23 11:06）目录 mtime 未变。

## §5 清理

- 删除构建根 `tmp/`（含四次 PNG、日志、prefs、隔离 config/cache/tmpdir；删前 **1.2 GB**）与 `/tmp/up31-*` 全部中间产物（raw/ppm/脚本/日志）。
- `df -m /System/Volumes/Data`：清理前 **36,154 MB 可用**；删 `tmp/` 后 **37,376 MB 可用**。
- 保留 `src/` 与 `build/`；旧钉安装目录 `<spike>/oracle/dt-0217b5f1d5/` **未删**（#45 用），新钉目录已在位。

## §6 验收清单（命令与输出）

| # | 项 | 命令 | 结果 |
|---|---|---|---|
| 1 | 源码身份 | `git -C ~/Library/Caches/LightamerOracle/dt-932be3daa/src rev-parse HEAD` | `932be3daa01f0d1bb765bcf2bb868acfcb995fb7` |
| 2 | rawspeed 身份 | `git -C …/src/src/external/rawspeed rev-parse HEAD` | `0247e2382cabbb3bb3f74b482e208e027a6c41b8` |
| 3 | 工作树干净 | `git -C …/src status --porcelain` | 空 |
| 4 | 版本 | `<prefix>/bin/darktable-cli --version` | `darktable 932be3d`（全文 §3），EXIT=0 |
| 5 | 严格浮点旗标 | `build.ninja` 的 `FLAGS` | colorin/demosaic/cacorrect/channelmixerrgb/lens 行尾 `-fno-fast-math -ffp-contract=off`；highlights `-fno-fast-math`；colorout/gamma/flip 无（§2.4） |
| 6 | 全局旗标仍在 | 同上 | `-O3 -ffast-math -fno-finite-math-only` 在 colorout/gamma/flip 行内；`_DARKTABLE_RELEASE` C 391/392、C++ 0/105（§2.6） |
| 7 | libraw 链接 | `build.ninja` 链接行 + 源 | `/opt/homebrew/lib/libraw_r.dylib`；`src/src/CMakeLists.txt:1415` = `libraw::libraw_r` |
| 8 | lcms 链接 | `otool -L libdarktable.dylib` | `/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib`（3.18.0） |
| 9 | 构建 | `machine-guard.sh` + `ninja -C build -j6` | 两次 GUARD PASS；EXIT=0；51.57 s；829 目标 |
| 10 | 冒烟四跑 | 见 §4.1 | 全部 EXIT=0；16-bit RGB 9568×6376 |
| 11 | 确定性 | IDAT/解压流 sha + 16 位样本 | 新钉三跑 0 差；旧钉复现 UP2-b 读数 |
| 12 | 新旧钉差异 | zlib 解 IDAT + `pngtopnm` 双路 + 逐样本比较 | 1,905 像素（0.0031%）有差；全部 ±1 LSB16；`max_abs` 1；`mean_abs` 1.0425e-5；>1 的 0 个 |
| 13 | 偏好域 | `cmp prefs-before.plist prefs-after.plist` | EXIT=0 |
| 14 | 旧钉目录 | `ls <spike>/oracle/` | `dt-0217b5f1d5` 与 `dt-932be3daa` 均在 |
| 15 | 不动 oracle.lock/oracle.sh/NOTICE | `git status --porcelain -- Scripts/oracle.lock Scripts/oracle.sh NOTICE external/rawspeed` | 0 行 |
| 16 | 文档纯追加 | `git diff --numstat -- docs` | `6 0 docs/LICENSE-AUDIT.md`、`2 0 docs/ORACLE-BASELINE.md`（0 deletions） |
| 17 | 提交边界 | `git diff --cached --name-only` / 提交后 `git show --name-only --format= HEAD` | 暂存面 = 5 条允许路径（lock、两份 docs、本报告、复审日志）；提交后 index 清空 |
| 18 | 本机路径检查 | `bash Scripts/check-local-paths.sh` | exit 0 |
| 19 | `Cargo.lock` 零变动 | `git status --porcelain -- Cargo.lock` | 0 行 |

## §7 复审

- 实例：独立只读 `omp -p --auto-approve --thinking max --no-context-files --no-skills --no-extensions`，只读产物 + 构建根与安装前缀的只读检查 + 一次 `--version`；不改文件、不跑 cargo、不运行 `darktable` 图形程序、不重跑冒烟、不读图。日志 = `waves/UP31-review.log`（56 行），首行结论 **`PASS / 0 error + 2 minor`**。
- 通过项（12 条全核）：锁文件六键与报告一致；源码/rawspeed 身份与工作树干净；`--version` 首行 `darktable 932be3d` 全文一致；§2.4 旗标摘录在 `build.ninja` 逐字命中（严格旗标 13 处、global fast-math 580 处），`libraw_r.dylib` 恰 2 次；lcms 链接；像素数字算术自洽且旧钉前缀与 UP2b 报告一致；docs 纯追加（6/0、2/0）；`oracle.lock`/`oracle.sh`/`NOTICE`/`external/rawspeed`/`Cargo.lock` 零改动；新旧安装目录均在；无本机绝对路径（锁文件 `prefix=`/`binary=` 两行为既定例外）；提交边界面只有三份 tracked 改动。
- 处置：两条 minor 均采纳并已改 §3——**M1** 插件目录实为 99 项 = 97 个 `lib*.so` + `imageio/`、`lighttable/` 两个子目录；**M2** `share/darktable/` 实为 18 项。改后复审日志原样保留，未触碰被复审文件之外的任何内容。

## §8 风险与边界

- **本批只量化、不归因**：168 个上游提交里，任务书提到的三处浮点末位改动（`dt_XYZ_to_Lab`、RGB 均值、`lens` 网格求值）与「±1 LSB16、1,905 像素」的读数相容，但未逐项隔离验证；`lens` 网格求值只影响开镜头校正的图，本批默认链未激活，其影响未单独量化。
- **结构变化影响后续对照口径**：iop 已是独立插件模块，模块级旗标/产物要从 `lib/darktable/plugins/lib<name>.so` 取；整链门（B5-2）按 §2.4 的分模块事实写，`lens` 这一行需要从「全局 fast-math」改为「严格」。
- **新旧钉差异不是零但极小**：整链门仍需容差口径；逐字节门只对同一二进制成立。
- **iCCP 时间戳**：iCCP 每次运行不同（8522 B body），文件级 `cmp`/sha 永远不等；像素对照走 IDAT/解码样本。
- **系统 LibRaw 0.22.1 `libraw_r`**：不是钉点树内子模块；只影响 CR3/X3F 与回退解码，ARW/rawspeed 主链不受影响。dylib 名与上一钉不同（`libraw_r.25`）。
- **构建偏离**：`-Wno-unused-function` 是「本机可编译」的必要条件（上游 `-Werror`），只压诊断；换编译器仍可能遇到别的 `-Werror` 组合。
- **未做**：未跑 OpenCL（构建关闭）、未跑 GUI、未测 CR3/X3F、未做分段计时；旧钉二进制保留但本批只用于一次单线程对照。
- **安装前缀在外置卷**：`<ext>` 掉盘后对照不可用；重装只需 `ninja -C build install`（源码与构建目录在内置盘）。

收工时刻：14:48（开工 14:12:56，墙钟 35 分钟，时间盒 100 分钟内）。
