# UP2-b 报告：用新钉 `0217b5f1d5` 源码重建自建 `darktable-cli`

- 日期：2026-12-02
- lane：UP2-b（omp 执行，只重建对照二进制，不动 Rust，不跑 cargo）
- 开工 HEAD：`d9b98c02`（`git merge-base --is-ancestor 84ef363a HEAD` 成立；`84ef363a` 的下一提交即 `d9b98c02`）
- 构建根：`~/Library/Caches/LightamerOracle/dt-0217b5f1d5/`（`src/` 与 `build/` 保留；`tmp/` 按收尾要求删除）
- 安装前缀：`/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-0217b5f1d5/`
- 全程未装任何软件；未运行 `darktable` 图形二进制；未读写用户照片库；未读凭据文件；未改参考工作树 `refs/dt-master`。

## 1. 取源与子模块身份

开工磁盘（`df -h /`）：`229G` 总，**62 GB 可用**（≥ 40 GB 门）。

```
$ git init src
$ git remote add github https://github.com/darktable-org/darktable.git
$ git fetch --depth 1 github 0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2
From https://github.com/darktable-org/darktable
 * branch            0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2 -> FETCH_HEAD
real 0m11.749s
$ git checkout --detach FETCH_HEAD
HEAD is now at 0217b5f Merge pull request #23322 from jenshannoschwalm/fix_tiling_issues
$ git rev-parse HEAD
0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2
$ git log -1 --format='%H %ci %s'
0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2 2026-12-01 21:50:03 +0100 Merge pull request #23322 from jenshannoschwalm/fix_tiling_issues
```

子模块（只用 `file://` 参考仓 + `--depth 1`，不用 `--reference`；未在参考仓里构建、未改它）：

```
$ git -C src -c protocol.file.allow=always \
    -c submodule.src/external/rawspeed.url=file:///Volumes/UNITEK/Documents/Development/Lightamer/external/rawspeed \
    submodule update --init --depth 1 src/external/rawspeed
Submodule path 'src/external/rawspeed': checked out 'b94b92bf65996b7364b1f62950578fefea1fd299'

$ git -C src submodule update --init src/external/whereami
Submodule path 'src/external/whereami': checked out 'e07bc35ecd92ee4c3ac71cf0fb6b01132bfa50de'

$ git -C src rev-parse HEAD
0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2
$ git -C src/src/external/rawspeed rev-parse HEAD
b94b92bf65996b7364b1f62950578fefea1fd299
$ git -C src status --porcelain
（空）
```

其余子模块（`LibRaw`、`OpenCL`、`libxcf`、`lua-scripts`、`tests/integration`）按任务书未初始化。参考工作树 `refs/dt-master`：开工与收尾 `status --porcelain` 均为 0 行（HEAD 仍是 `679d594f5d`，未动）。

注：`git -C src submodule status src/external/rawspeed` 原先显示前缀 `-`（该路径没写进 src 的 `.git/config` 子模块表），但 `rev-parse HEAD`、`status --porcelain` 与 superproject gitlink 三方都是 `b94b92bf…`，构建用的就是它。收尾已 `git submodule init src/external/rawspeed` 归一（`submodule status` 显示空格，内容与 gitlink 未变、无网络动作）。

## 2. CMake 选项与编译旗标

### 2.1 选项表

`grep -n '^option(' src/DefineOptions.cmake` = **42 条，与 `B50-REPORT.md` §2.1 的 42 条逐条同名、同默认**。本钉点无新增、无删除、无默认值变化。

### 2.2 配置与偏离

配置命令按任务书，另加两个 Release flag 覆盖（见下）：

```sh
cmake -S src -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DOpenMP_ROOT=/opt/homebrew/opt/libomp \
  -DUSE_OPENCL=OFF -DUSE_LUA=OFF -DUSE_XCF=OFF \
  -DUSE_LIBRAW=ON -DDONT_USE_INTERNAL_LIBRAW=ON \
  -DBUILD_TESTING=OFF \
  -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG -Wno-unused-function" \
  -DCMAKE_CXX_FLAGS_RELEASE="-O3 -DNDEBUG -Wno-unused-function" \
  -DCMAKE_INSTALL_PREFIX=/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-0217b5f1d5
```

**偏离 1（必须偏离）**：首轮按任务书原样配置后，构建在 299/828 处失败：

```
src/src/develop/tiling.c:92:19: fatal error: unused function '_maximum_number_tiles_cl' [-Wunused-function]
```

根因：`_maximum_number_tiles_cl` 的两个调用点（`tiling.c:1295`、`tiling.c:1545`）在 OpenCL 代码臂内，`USE_OPENCL=OFF` 时该静态函数无人引用；上游 `src/src/CMakeLists.txt:1034` 对 git 检出（`NOT SOURCE_PACKAGE`）加 `-Werror -Wfatal-errors`，于是诊断变致命。该问题在旧钉 `679d594f5d` 不存在（B5-0 同 `USE_OPENCL=OFF` 构建无此错），属新钉代码变化带来的 latent 组合。处理：不改源码（对照必须原样），只在 C/C++ Release flag 追加 `-Wno-unused-function`；该旗标只压诊断，不改变优化级、`-ffast-math`/严格浮点旗标或代码生成（未使用的静态函数本来就不发射）。重配 1.1 s，`Configuring done` / `Generating done` 无 error。

**偏离 2（沿用 B5-0）**：`USE_LIBRAW=ON` + `DONT_USE_INTERNAL_LIBRAW=ON`，用系统 LibRaw 0.22.1（`/opt/homebrew/lib/libraw.dylib`）。只影响 CR3/X3F 与回退解码；主样张 ARW 走 rawspeed。

依赖探测与 B5-0 一致的关键项：

```
-- Found OpenMP: TRUE (found suitable version "5.1", minimum required is "4.5")
-- Found Pugixml 1.15
-- Found LCMS2: /opt/homebrew/lib/liblcms2.dylib
-- Using system LibRaw
-- Found libraw: /opt/homebrew/lib/libraw.dylib (found suitable version "0.22.1", minimum required is "0.21.0")
-- Found JXL: /opt/homebrew/lib/libjxl.dylib (found suitable version "0.11.2")
-- Found PNG: /opt/homebrew/lib/libpng.dylib (found version "1.6.58")
-- Found TIFF: /opt/homebrew/lib/libtiff.dylib (found version "4.7.2")
-- Wayland color management disabled: ...
-- AI features: disabled
-- no suitable iso-codes, there will be no language names in the preferences
-- OpenCV not found: HDR exposure-bracket auto-alignment disabled
-- No libcolord found, ...
-- Missing desktop-file-validate, ...
```

### 2.3 按目标严格浮点（`build/build.ninja` 原文摘录）

该钉点已在 `src/src/iop/CMakeLists.txt:88/100/127/135/173` 给部分模块加 `target_compile_options`。构建图展开后（`build.ninja` 的 `FLAGS`，省略 `-W`/`-D`/`-I` 之外的公共项，保留 `-O/-f` 与顺序）：

```
colorin:        -march=native -g -O3 -Wno-unused-function -O3 -ffast-math -fno-finite-math-only -std=c99 -fPIC -fvisibility=hidden -Werror -Wfatal-errors -Wno-error=pass-failed -include -include -fno-fast-math -ffp-contract=off
demosaic:       ... 同上 ... -fno-fast-math -ffp-contract=off
cacorrect:      ... 同上 ... -fno-fast-math -ffp-contract=off
channelmixerrgb:... 同上 ... -fno-fast-math -ffp-contract=off
highlights:     ... 同上 ... -fno-fast-math
colorout:       -march=native -g -O3 -Wno-unused-function -O3 -ffast-math -fno-finite-math-only -std=c99 -fPIC -fvisibility=hidden -Werror -Wfatal-errors -Wno-error=pass-failed -include -include
gamma:          ... 同 colorout（无严格浮点后缀）
```

即：`colorin` / `demosaic` / `cacorrect` / `channelmixerrgb` 的 `-fno-fast-math -ffp-contract=off` 出现在行尾，晚于 `-ffast-math`，确实生效；`highlights` 只有 `-fno-fast-math`；**`colorout` 与 `gamma` 仍带全局 `-O3 -ffast-math -fno-finite-math-only`**。B5-2 定整链门口径时必须按这个分模块事实写。

`_DARKTABLE_RELEASE`（`compile_commands.json` 统计）：C/ObjC 条目 **393 条中 390 条带宏**（缺的 3 条是 `osx.mm`、`presenter_quartz.m`、`whereami.c`，都不是 darktable 的 iop 代码）；C++ 条目 **105 条中 0 条**带宏。被引用的上述五个模块都在 C 编译行，宏在场。

`dt_fast_hypotf`（`src/common/math.h:435-438`）已是单腿：

```c
static inline float dt_fast_hypotf(const float x, const float y)
{
  return sqrtf(x * x + y * y);
}
```

不再分 `_DARKTABLE_RELEASE` 双腿。

## 3. 构建、安装与身份

`Scripts/machine-guard.sh`（构建前）：

```
GUARD PASS (heavy=0 free=61% swap=?M disk=?GB)
EXIT=0
```

构建：`ninja -C build -j6`，exit 0，墙钟 **46.66 s**（`/usr/bin/time -l`），目标图 **828**（首轮失败日志 `[299/828]`；重配后同图，全量完成）。`build/` 最终 **202–204 MB**（两次 `du -sh` 口径差约 1%）。安装：`ninja -C build install` exit 0，前缀 **61 MB**。

```
$ <prefix>/bin/darktable-cli --version
darktable 0217b5f
Copyright (C) 2012-2026 Johannes Hanika and other contributors.

See https://www.darktable.org/resources/ for detailed documentation.
See https://github.com/darktable-org/darktable/issues/new/choose to report bugs.
EXIT=0
```

`otool -L libdarktable.dylib` 关键行（lcms 仍是产品/对照架三边同一份）：

```
/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib (compatibility version 3.0.0, current version 3.18.0)
/opt/homebrew/opt/libomp/lib/libomp.dylib (compatibility version 5.0.0, current version 5.0.0)
/opt/homebrew/opt/libraw/lib/libraw.25.dylib (compatibility version 26.0.0, current version 26.0.0)
/opt/homebrew/opt/exiv2/lib/libexiv2.28.dylib (compatibility version 28.0.0, current version 0.28.8)
/opt/homebrew/opt/pugixml/lib/libpugixml.1.dylib (compatibility version 1.0.0, current version 1.15.0)
```

`share/darktable/` 18 项：`darktable.bash darktablerc gdb_commands latex masks_group_presets.json mcp_tools.json noiseprofiles.json pixmaps pswp rawspeed shortcutsrc shortcutsrc.de style styles themes tools watermarks wb_presets.json`；相机数据在 `share/darktable/rawspeed/cameras.xml`。

## 4. 冒烟、确定性与新旧钉像素对照（只用 CLI）

隔离目录（全部在 `~/Library/Caches/LightamerOracle/dt-0217b5f1d5/tmp/` 下）：新钉用 `tmp/new/{config,cache,tmpdir}`，旧钉用 `tmp/old/{config,cache,tmpdir}`。统一命令形：

```
<prefix>/bin/darktable-cli "$IN" <out>.png --out-ext png \
  --core [--threads 1] --configdir ... --cachedir ... --tmpdir ... \
  --conf plugins/imageio/format/png/bpp=16
```

`$IN` = `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 主样张）。

### 4.1 四跑

| 运行 | 二进制 | 线程 | 墙钟 | 峰值 RSS | 输出字节 | 跑前 uptime 负载 |
|---|---|---|---:|---:|---:|---|
| new-mt1 | 0217b5f1d5 | 默认（10） | 53.44 s | 2,526,887,936 | 310,964,617 | 3.05 |
| new-mt2 | 0217b5f1d5 | 默认（10） | 17.20 s | 2,448,457,728 | 310,964,617 | 3.04 |
| new-st1 | 0217b5f1d5 | 1 | 22.26 s | 2,509,979,648 | 310,964,617 | 2.87 |
| old-st1 | 679d594f5d | 1 | 29.66 s | 2,748,596,224 | 310,965,322 | 2.82 |

单线程日志确认 `using 1 threads of 10 for openmp parallel sections (static)`。机器上始终有别人的负载（`uptime` 2.8–3.0），墙钟按范围读。

四张 PNG 全是 **9568 × 6376、bit depth 16、color type 2（16-bit RGB）**，不是 8-bit 降采样。`iCCP` 每次运行都不同（8523 B，内嵌 lcms 创建时间），`iTXt`（XMP）与 `cICP` 四跑逐字节相同，所以文件级 sha 不同不代表像素不同。

### 4.2 三组真实 16-bit 像素比较

方法：`pngtopnm` 解出 `P6`、`maxval=65535` 的 16-bit 大端样本（四文件各 366,033,408 样本字节 + 19 B 头），Python 以 `>u2` 还原为 61,005,568 像素 × 3 通道，直接在样本域比较。未使用 Pillow 的 8-bit 路径。表内“解压扫描线 sha256”指 `zlib.decompress(IDAT)` 的原始过滤扫描线（含每行 1 B filter；`6376 × (1 + 9568×6) = 366,039,784 B`，与 B5-0 同口径），不是 PPM 样本流。

| 比较 | IDAT sha256（前 16 hex） | 解压扫描线 sha256（前 16 hex） | 不同样本 | 不同像素 | `max_abs` | `mean_abs` |
|---|---|---|---|---:|---:|---:|---:|
| new-mt1 vs new-mt2 | 均 `e8e5ab432aa0102b` | 均 `697ab472f8043ac0` | **0 / 183,016,704** | **0 / 61,005,568** | **0** | 0 |
| new-mt1 vs new-st1 | 均 `e8e5ab432aa0102b` | 均 `697ab472f8043ac0` | **0 / 183,016,704** | **0 / 61,005,568** | **0** | 0 |
| new-st1 vs old-st1 | `e8e5ab43…` vs `1c1439da…` | `697ab472…` vs `e4326f5d…` | **2,499,883 / 183,016,704（1.3659%）** | **2,459,539 / 61,005,568（4.0317%）** | **817 LSB16** | **0.013744 LSB16** |

新钉三跑的 IDAT、解压流与像素逐字节相同（PNG 文件本身因 iCCP 时间戳不同）；旧钉本次的 IDAT 前缀 `1c1439daf64cff18` 与 B5-0 报的五跑前缀一致，旧二进制跨会话可复现。

新旧钉差异的分布（样本数）：

| \|d\| LSB16 | 样本数 | 占全部样本 |
|---|---:|---:|
| 1 | 2,499,224 | 1.3657% |
| 2 | 164 | 9.0e-7 |
| 3–8 | 230 | 1.3e-6 |
| 9–16 | 82 | 4.5e-7 |
| 17–64 | 137 | 7.5e-7 |
| 65–256 | 36 | 2.0e-7 |
| >256 | 10 | 5.5e-8 |

即差异样本中 **99.9736% 恰为 ±1 LSB**；容差比例：`|d|≤1` = 0.999996399，`≤2` = 0.999997295，`≤4` = 0.999997973，`≤8` = 0.999998552，`≤16` = 0.999999000，`≤256` = 0.999999945。任一通道 >16 的像素仅 **133 / 61,005,568**，散布全图（bbox y 9–6366、x 410–8990，多在边缘）；最大差样本在 `(x=2210, y=3769)` 的蓝通道：new 14271 / old 15088（差 817）。`mean_abs` 归一化后为 2.10e-7。

### 4.3 偏好域

```
$ defaults export org.darktable prefs-before.plist   # EXIT=0, 1726 B
...（四次 CLI 全跑完）...
$ defaults export org.darktable prefs-after.plist    # EXIT=0, 1726 B
$ cmp prefs-before.plist prefs-after.plist           # EXIT=0（逐字节相同）
```

未执行 `killall cfprefsd`，未删任何偏好域；用户既有 `~/.config/darktable`（12-01 22:06）与 `~/Library/Application Support/darktable`（11-23 11:06）目录 mtime 未变。

## 5. 清理

- 删除 `~/Library/Caches/LightamerOracle/dt-0217b5f1d5/tmp/` 与 `prefs-{before,after}.plist`；保留 `src/` 与 `build/`。
- 删除旧钉两处：`~/Library/Caches/LightamerOracle/dt-679d594f5d/`（删前 308 MB）与 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-679d594f5d/`（删前 61 MB）。
- `df -h /`：清理前 `167G used / 59G avail`；清理后 `167G used / 62G avail`（229G 总）。
- `refs/dt-master` 工作树 `git status --porcelain` 0 行（开工、收尾各一次）。

## 6. 验收清单（命令与输出）

| # | 项 | 命令 | 结果 |
|---|---|---|---|
| 1 | 源码身份 | `git -C src rev-parse HEAD` | `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2` |
| 2 | rawspeed 身份 | `git -C src/src/external/rawspeed rev-parse HEAD` | `b94b92bf65996b7364b1f62950578fefea1fd299` |
| 3 | 工作树干净 | `git -C src status --porcelain` | 空 |
| 4 | 版本 | `<prefix>/bin/darktable-cli --version` | `darktable 0217b5f`（全文见 §3），EXIT=0 |
| 5 | 严格浮点旗标 | `build.ninja` 的 `FLAGS` | colorin/demosaic/cacorrect/channelmixerrgb 尾部 `-fno-fast-math -ffp-contract=off`；highlights `-fno-fast-math`；colorout/gamma 无（§2.3） |
| 6 | 全局旗标仍在 | 同上 | `-O3 -ffast-math -fno-finite-math-only` 在 colorout/gamma 行内；`_DARKTABLE_RELEASE` C 390/393、C++ 0/105 |
| 7 | lcms 链接 | `otool -L libdarktable.dylib` | `/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib` |
| 8 | 构建 | `ninja -C build -j6` + machine-guard | GUARD PASS；EXIT=0；46.66 s；828 目标 |
| 9 | 冒烟四跑 | 见 §4.1 | 全部 EXIT=0；16-bit RGB 9568×6376 |
| 10 | 确定性 | IDAT/解压流 sha + 16-bit 样本比较 | 新钉三跑 0 差；旧钉可复现 B5-0 |
| 11 | 新旧钉差异 | `pngtopnm` + `>u2` 样本比较 | 4.0317% 像素有差；max 817；mean 0.013744 LSB16；99.9736% 差异为 ±1 LSB |
| 12 | 偏好域 | `cmp prefs-before.plist prefs-after.plist` | EXIT=0 |
| 13 | 旧钉目录 | `ls` 两处 | 均已删净；只剩 `dt-0217b5f1d5` |
| 14 | 参考工作树 | `git -C refs/dt-master status --porcelain` | 0 行 |
| 15 | 不动 oracle.lock/oracle.sh | `git status --porcelain -- Scripts/oracle.lock Scripts/oracle.sh` | 0 行 |
| 16 | 文档纯追加 | `git diff --numstat -- docs` | `7 0 docs/LICENSE-AUDIT.md`、`2 0 docs/ORACLE-BASELINE.md`（0 deletions） |
| 17 | 提交边界 | `git diff --cached --name-only` / 提交后 `git show --name-only HEAD` | 暂存面 5 条允许路径（lock、两份 docs、报告、复审日志）；提交后 index 清空 |
| 18 | `Cargo.lock` | `git status --porcelain -- Cargo.lock` | 0 行（零变动） |

## 7. 复审

- 实例：独立 `omp -p --auto-approve --thinking max --no-context-files --no-skills --no-extensions`，只读产物（禁读执行过程日志与 `tmp/`），只许写 `UP2b-review.log`；日志首行 `PASS / 0 error + 3 minor`，原文未改。
- 通过项：lock 六值与磁盘一致；`--version` = `darktable 0217b5f`；lcms 链接 `/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib`；四模块严格后缀、highlights 单旗标、colorout/gamma 全局 fast-math、`_DARKTABLE_RELEASE` C 390/393 与 C++ 0/105；`dt_fast_hypotf` 单 `sqrtf` 腿；报告算术/桶表/容差自洽；docs 纯追加、`oracle.lock`/`oracle.sh`/`Cargo.lock` 零改动、index 空。
- 处置：
  - **M1（顶部“现状”仍指旧钉）**：未采纳。本 lane 的文档契约是“在 B5-0 段之后追加、不改历史行”，顶部“现状”是 2026-11-29 的历史结论；追加段已明确写“已换钉”，lock 也是新钉。保持 0 deletions。
  - **M2（“完全逐字节”未限定流）**：已改为“IDAT/解压流/像素逐字节相同（PNG 文件因 iCCP 时间戳不同）”，并在方法里写明两条流的口径与字节数。
  - **M3（rawspeed `submodule status` 显示 `-`）**：已 `git submodule init src/external/rawspeed` 归一（显示空格）；内容与 gitlink 未变，`src status` 仍空。
  - **O1（“唯一偏离”字面矛盾）**：标题改“配置与偏离”，§8 改“唯一新增偏离”。
  - **O2（两条 sha 流未命名）**：方法段写明“解压扫描线 = 含每行 filter 的 366,039,784 B 流（与 B5-0 同口径）”，PPM 样本流另列。
  - **O3（build 体积 204 vs 202 MB）**：改为“202–204 MB（两次 `du -sh` 口径差）”。
  - **O4（lock 未记 CXX 旗标）**：lock 的 `cmake` 行补 `CXXFLAGS_RELEASE=同 C`。
  - **O5（百分比舍入）**：确认是正确舍入，不改。
- 复审记录的“不可复核”项：PNG/prefs/旧钉计时等已随清理删除，按不可复核处理，不计 error。

## 8. 风险与边界

- **`-Wno-unused-function` 是唯一新增构建偏离**：只压诊断。它不改优化/浮点旗标，也不发射未使用的静态函数；但它是「本机可编译」的必要条件，换机器/换编译器时仍可能遇到别的 `-Werror` 组合。
- **新旧钉差异不是零**：默认链上 4.03% 像素、1.37% 样本有差，绝大多数 ±1 LSB，尾部有 133 个像素 >16 LSB（最大 817）。来源包含 112 个提交与「按目标严格浮点」落地本身，本报告只量化、不归因到单个提交。整链门必须用容差门；逐字节门只对同一二进制成立。
- **`colorout` / `gamma` 仍是全局 fast-math**：整链数值不是「全严格」身份，模块级门（对照架）与整链门（本二进制）不能互相替代。
- **ICC 时间戳**：iCCP 每次不同，文件级 `cmp`/sha 永远不等；像素对照要比 IDAT/解码样本。
- **系统 LibRaw 0.22.1**：不是钉点树内子模块；只影响 CR3/X3F 与回退解码，ARW/rawspeed 主链不受影响。
- **负载**：冒烟期间 `uptime` 2.8–3.0（别人的活），多线程墙钟 17–53 s 波动大；单线程 22.26 s（新）/29.66 s（旧）可作粗略参考，不是性能门。
- **未做**：未跑 OpenCL（构建关闭）、未跑 GUI、未测 CR3/X3F、未做分段计时；旧钉二进制已删除，其数字只能以本报告为准。
- **安装前缀在外置卷**：`/Volumes/UNITEK/...` 掉盘后对照不可用；重装只需 `ninja -C build install`（源码与构建目录在内置盘）。
