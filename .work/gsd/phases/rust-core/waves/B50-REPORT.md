# B5-0 报告：用基线源码自建 darktable（整条管线的对照）

- 日期：2026-12-02
- lane：B5-0（omp 执行，只构建、只验证，不转写模块）
- 开工 HEAD：`00220370`（任务书要求 `f8651a94` 或更新；`f8651a94` 的下一提交即 `00220370`）
- 构建根：`~/Library/Caches/LightamerOracle/dt-679d594f5d/`（`src/`、`build/`；`tmp/` 已按收尾要求删除）
- 安装前缀：`/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-679d594f5d/`
- 全程未装任何软件；未运行 `darktable` 图形二进制；未读写用户照片库；未读凭据文件。

## 1. 取源与子模块（身份核对）

`df -h /`：`229G` 总，`66G` 可用（守卫线 25 GB / 任务书 40 GB，均高于）。

```
$ git init src && git remote add github https://github.com/darktable-org/darktable.git
$ git fetch --depth 1 github 679d594f5d93cde043703ba8ff26873d0e475905
From https://github.com/darktable-org/darktable
 * branch            679d594f5d93cde043703ba8ff26873d0e475905 -> FETCH_HEAD
$ git checkout --detach FETCH_HEAD
$ git rev-parse HEAD
679d594f5d93cde043703ba8ff26873d0e475905
$ git log -1 --format='%H %ci %s'
679d594f5d93cde043703ba8ff26873d0e475905 2026-11-22 17:03:24 +0100 Ensure safe OpenCL maths
```

按提交号一次取成（6.9 s），没有退回 `master`。

子模块：

```
$ git -C src submodule update --init --reference /Volumes/UNITEK/.../external/rawspeed src/external/rawspeed
fatal: reference repository '/Volumes/UNITEK/Documents/Development/Lightamer/external/rawspeed' is shallow
fatal: clone of 'https://github.com/darktable-org/rawspeed.git' into submodule path ... failed
Failed to clone 'src/external/rawspeed' a second time, aborting
```

**偏差 1（与任务书不同）**：`--reference` 参考仓是 shallow，git 拒绝把它当 alternate。改用本地参考仓的 `file://` URL + `--depth 1`（参考仓 HEAD 恰好就是目标提交，未改它、未在它里面构建）：

```
$ git -C src -c protocol.file.allow=always \
    -c submodule.src/external/rawspeed.url=file:///Volumes/UNITEK/Documents/Development/Lightamer/external/rawspeed \
    submodule update --init --depth 1 src/external/rawspeed
Submodule path 'src/external/rawspeed': checked out '0c16fee7772594e98897bded01fc31bc3409b4cb'

$ git -C src submodule update --init src/external/whereami
Submodule path 'src/external/whereami': checked out 'e07bc35ecd92ee4c3ac71cf0fb6b01132bfa50de'
```

核对：

```
$ git -C src rev-parse HEAD
679d594f5d93cde043703ba8ff26873d0e475905
$ git -C src/src/external/rawspeed rev-parse HEAD
0c16fee7772594e98897bded01fc31bc3409b4cb
$ git -C src status --porcelain
（空）
```

其余子模块（`LibRaw`、`OpenCL`、`libxcf`、`lua-scripts`、`tests/integration`）未初始化。

## 2. 配置

### 2.1 选项表（源码为准）

**偏差 2（与任务书不同）**：选项不在 `src/CMakeLists.txt` / `cmake/*.cmake`，全部在 `DefineOptions.cmake`（`grep -n '^option(' DefineOptions.cmake`，42 条，原文抄录）：

| # | 选项 | 默认 |
|---|---|---:|
| 1 | USE_CAMERA_SUPPORT | ON |
| 2 | USE_COLORD | ON |
| 3 | USE_WAYLAND | ON |
| 4 | USE_MAP | ON |
| 5 | USE_LUA | ON |
| 6 | DONT_USE_INTERNAL_LUA | ON |
| 7 | USE_KWALLET | ON |
| 8 | USE_LIBSECRET | ON |
| 9 | USE_UNITY | OFF |
| 10 | USE_OPENMP | ON |
| 11 | USE_OPENCL | ON |
| 12 | USE_GRAPHICSMAGICK | ON |
| 13 | USE_IMAGEMAGICK | OFF |
| 14 | USE_DARKTABLE_PROFILING | OFF |
| 15 | CUSTOM_CFLAGS | OFF |
| 16 | BINARY_PACKAGE_BUILD | OFF |
| 17 | USE_XMLLINT | ON |
| 18 | USE_PORTMIDI | ON |
| 19 | USE_OPENJPEG | ON |
| 20 | USE_JXL | ON |
| 21 | USE_WEBP | ON |
| 22 | USE_AVIF | ON |
| 23 | USE_HEIF | ON |
| 24 | USE_XCF | ON |
| 25 | USE_ISOBMFF | ON |
| 26 | USE_LIBRAW | ON |
| 27 | USE_AI | OFF |
| 28 | DONT_USE_INTERNAL_LIBRAW | OFF |
| 29 | BUILD_CMSTEST | ON |
| 30 | USE_OPENEXR | ON |
| 31 | BUILD_PRINT | ON |
| 32 | BUILD_RS_IDENTIFY | ON |
| 33 | USE_MCP | ON |
| 34 | VALIDATE_APPDATA_FILE | OFF |
| 35 | BUILD_MSYS2_INSTALL | OFF |
| 36 | BUILD_NOISE_TOOLS | OFF |
| 37 | BUILD_CURVE_TOOLS | OFF |
| 38 | USE_GMIC | ON |
| 39 | USE_ICU | ON |
| 40 | USE_OPENCV | ON |
| 41 | FORCE_COLORED_OUTPUT | OFF |
| 42 | USE_SDL2 | ON |

`BUILD_TESTING` 是 CMake 标准变量且本树在 `CMakeLists.txt:421` 真正使用；`BUILD_DOCS` **不是顶层选项**——它只被 `src/external/rawspeed/CMakeLists.txt:110` 的 `option(BUILD_DOCS ...)` 认领，与 darktable 的文档构建无关（传了也只是存进 cache，没有 unused 警告）。

### 2.2 实际命令行

**偏差 3（与任务书不同，必须偏离）**：`USE_LIBRAW=OFF` 在该提交编不过——`src/imageio/imageio.c:301` 无条件引用 `dt_imageio_open_libraw`（CR3 与 X3F 两个表项），关掉 LibRaw 后符号不存在，第一轮构建在 339/827 处失败：

```
src/imageio/imageio.c:301:35: fatal error: use of undeclared identifier 'dt_imageio_open_libraw'; did you mean 'dt_imageio_open_ldr'?
```

不改源码（对照必须是原样的 `679d594f5d`），改用本机已装的系统 LibRaw（0.22.1，`/opt/homebrew/opt/libraw`）：

```
cmake -S src -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DOpenMP_ROOT=/opt/homebrew/opt/libomp \
  -DUSE_OPENCL=OFF -DUSE_LUA=OFF -DUSE_XCF=OFF \
  -DUSE_LIBRAW=ON -DDONT_USE_INTERNAL_LIBRAW=ON \
  -DBUILD_TESTING=OFF -DBUILD_DOCS=OFF \
  -DCMAKE_INSTALL_PREFIX=/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/oracle/dt-679d594f5d
```

`-- Using system LibRaw` / `-- Found libraw: /opt/homebrew/lib/libraw.dylib (found suitable version "0.22.1", minimum required is "0.21.0")`。LibRaw 只影响 CR3/X3F 与 rawspeed 失败时的回退解码，不进 rawspeed 的像素链；主样张是 ARW，走 rawspeed。

配置耗时：第一轮 `35.7 s`（含大量编译期探测），改选项后 `1.3 s`。`Configuring done` / `Generating done` 均无 error。

### 2.3 依赖（`cmake-configure.log` 原文摘录）

```
-- Found OpenMP_C: -Xclang -fopenmp (found suitable version "5.1", minimum required is "4.5")
-- Found OpenMP: TRUE (found suitable version "5.1", minimum required is "4.5")
-- Found Pugixml 1.15
-- Found JPEG: /opt/homebrew/lib/libjpeg.dylib (found version "80")
-- Found ZLIB: .../MacOSX.sdk/usr/lib/libz.tbd (found suitable version "1.2.12", minimum required is "1.2.11")
-- Found Glib 2.90.1
-- Found PkgConfig: /opt/homebrew/bin/pkg-config (found version "3.0.7")
--   Found gtk+-3.0, version 3.24.52
-- Found LibXml2: ... (found suitable version "2.9.13", minimum required is "2.6")
-- Found Potrace: /opt/homebrew/lib/libpotrace.dylib
-- Found Gphoto2: /opt/homebrew/lib/libgphoto2.dylib (Required is at least version "2.5")
-- Found JXL: /opt/homebrew/lib/libjxl.dylib (found suitable version "0.11.2", minimum required is "0.7.0")
-- Found WebP: /opt/homebrew/lib/libwebp.dylib;/opt/homebrew/lib/libwebpmux.dylib (Required is at least version "0.3.0")
-- Found LensFun: /opt/homebrew/lib/liblensfun.dylib
-- Found SQLite3: .../libsqlite3.tbd (found suitable version "3.54.0", minimum required is "3.26")
-- Found PNG: /opt/homebrew/lib/libpng.dylib (found version "1.6.58")
-- Found TIFF: /opt/homebrew/lib/libtiff.dylib (found version "4.7.2")
-- Found LCMS2: /opt/homebrew/lib/liblcms2.dylib
-- Found CURL: .../libcurl.tbd (found suitable version "8.7.1", minimum required is "7.56")
-- Found LibArchive: .../libarchive.dylib (found version "3.8.7")
-- Found Exiv2: /opt/homebrew/lib/libexiv2.dylib (Required is at least version "0.27.2")
-- Found PortMidi: /opt/homebrew/lib/libportmidi.dylib
-- Found Libsecret: ...
-- Found MacIntegration: /opt/homebrew/lib/libgtkmacintegration-gtk3.dylib
-- Found p11-kit 0.26.5
-- Found GraphicsMagick 1.3.47
-- Found GMIC
-- Found ICU: /opt/homebrew/opt/icu4c/include (found version "79.1")
-- Found Cups: ... (found version "2.3.4")
--   Found json-glib-1.0, version 1.10.8
-- Found X11: /opt/homebrew/include
```

被静默关掉的可选功能（与任务书列举的差异）：

```
-- Wayland color management disabled: it needs gdk-wayland-3.0, wayland-client >= 1.20 and wayland-scanner
-- AI features: disabled
-- iso-codes version  found but we need at least version 3.66
-- no suitable iso-codes, there will be no language names in the preferences
-- OpenCV not found: HDR exposure-bracket auto-alignment disabled
-- No libcolord found, this build will lack the ability to get the screen profile from colord
-- no colord support for darktable-cmstest. not cool.
-- Missing desktop-file-validate, problems in org.darktable.darktable.desktop might go unnoticed
-- The following OPTIONAL packages have not been found:
 * IsoCodes (required version >= 3.66)
 * Colord
```

**与任务书列举的差异**：任务书说本机没装 colord / iso-codes / jsonschema / libjxl——实测 colord、iso-codes 确实缺（静默禁用，不报错）；**libjxl 已装（0.11.2）并被启用**；本树没有 jsonschema 检查项。`OpenCL submodule not found` 那段提示在 `USE_OPENCL=OFF` 下仍被打印（源码检查早于选项门控），没有后果。

## 3. 构建

`Scripts/machine-guard.sh`（构建前）：

```
GUARD PASS (heavy=0 free=44% swap=?M disk=?GB)
EXIT=0
```

构建：

```
$ ninja -C build -j6
...
[681/681] Linking C executable bin/chart/darktable-chart
NINJA_EXIT=0
```

- 目标数 681；日志 1050 行，`Building` 407 行。
- 墙钟：`ninja` 于 09:19:49 启动，`build.log` 与 `build/bin/darktable-cli` 的 mtime 为 09:20:26 → **约 37 s**（其中 339 个目标已由前一次 `USE_LIBRAW=OFF` 的失败尝试编好；含那次失败尝试的总构建窗口约 2 分钟）。全程 `-j6`，未超。
- `build/` 最终 **200 MB**（远低于 15 GB 告警线；构建仅约 2 分钟，没有触发 20–30 分钟巡检节奏）。
- `ninja install`：09:21:17 → 09:21:21（4 s），安装前缀 **61 MB**。

## 4. 安装与身份

```
$ <prefix>/bin/darktable-cli --version
darktable 679d594
Copyright (C) 2012-2026 Johannes Hanika and other contributors.

See https://www.darktable.org/resources/ for detailed documentation.
See https://github.com/darktable-org/darktable/issues/new/choose to report bugs.
```

版本串里带短提交 `679d594`（不是标签；身份以 `rev-parse` 为准：`679d594f5d93cde043703ba8ff26873d0e475905`）。

```
$ <prefix>/bin/darktable-cli --help            # 帮助全文打印到 stderr；真实退出码 1（上游 usage 分支 exit(1)，不是 0）
$ otool -L <prefix>/bin/darktable-cli | head -20
<prefix>/bin/darktable-cli:
	@rpath/libdarktable.dylib (compatibility version 0.0.0, current version 0.0.0)
	/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1359.40.3)
	/opt/homebrew/opt/libomp/lib/libomp.dylib (compatibility version 5.0.0, current version 5.0.0)
	/opt/homebrew/opt/openexr/lib/libOpenEXR-3_4.33.dylib (compatibility version 33.0.0, current version 33.3.4)
	/opt/homebrew/opt/openexr/lib/libIlmThread-3_4.33.dylib (compatibility version 33.0.0, current version 33.3.4)
	/opt/homebrew/opt/openexr/lib/libIex-3_4.33.dylib (compatibility version 33.0.0, current version 33.3.4)
	/opt/homebrew/opt/openexr/lib/libOpenEXRCore-3_4.33.dylib (compatibility version 33.0.0, current version 33.3.4)
	/opt/homebrew/opt/imath/lib/libImath-3_2.30.dylib (compatibility version 30.0.0, current version 30.3.2)
	/opt/homebrew/opt/libavif/lib/libavif.16.dylib (compatibility version 16.0.0, current version 16.4.2)
	/opt/homebrew/opt/libheif/lib/libheif.1.dylib (compatibility version 17.0.0, current version 1.23.0)
	/usr/lib/libsqlite3.dylib (compatibility version 9.0.0, current version 408.0.0)
	/usr/lib/libcurl.4.dylib (compatibility version 7.0.0, current version 9.0.0)
	/opt/homebrew/opt/openjpeg/lib/libopenjp2.7.dylib (compatibility version 7.0.0, current version 2.5.4)
	/opt/homebrew/opt/icu4c@79/lib/libicui18n.79.dylib (compatibility version 79.0.0, current version 79.1.0)
	/opt/homebrew/opt/icu4c@79/lib/libicudata.79.dylib (compatibility version 79.0.0, current version 79.1.0)
	/opt/homebrew/opt/icu4c@79/lib/libicuuc.79.dylib (compatibility version 79.0.0, current version 79.1.0)
	/opt/homebrew/opt/glib/lib/libglib-2.0.0.dylib (compatibility version 9001.0.0, current version 9001.1.0)
	/opt/homebrew/opt/gtk+3/lib/libgtk-3.0.dylib (compatibility version 2421.0.0, current version 2421.32.0)
	/opt/homebrew/opt/gtk+3/lib/libgdk-3.0.dylib (compatibility version 2421.0.0, current version 2421.32.0)
```

`share/darktable/`（18 项）：`darktable.bash darktablerc gdb_commands latex masks_group_presets.json mcp_tools.json noiseprofiles.json pixmaps pswp rawspeed shortcutsrc shortcutsrc.de style styles themes tools watermarks wb_presets.json`。相机数据在 **`share/darktable/rawspeed/cameras.xml`**（740,801 B；不在 `share/darktable/` 根）。lensfun 用系统数据 `/opt/homebrew/share/lensfun/version_1/*.xml`（存在，`share/` 里没有副本）。

`_DARKTABLE_RELEASE`：**在，但只进 C 编译行**。`src/CMakeLists.txt:892` 把它追加到 `CMAKE_C_FLAGS_RELEASE`：

```
-O3 -ffast-math -fno-finite-math-only -D_DARKTABLE_RELEASE -std=c99 -arch arm64 -fPIC ...
```

`build/build.ninja` 里 560 处命中全是 C 行（`-std=c99`，并连带链接/LANGUAGE_COMPILE_FLAGS 行）；C++ 行（`-std=c++17`）只有 `-O3 -ffast-math -fno-finite-math-only`，**没有**这个宏（`build.ninja:1184` 为例）。`build/compile_commands.json` 同结论：C 条目 390/391 命中，C++ 条目 0/105 命中。故 `dt_fast_hypotf` 的快腿只在 C 翻译单元成立；C++ 翻译单元走 `hypotf` 精确腿。

## 5. 冒烟（只用 CLI）

隔离目录（`--print-paths` 亲证；均为 `build` 外的临时目录，跑完已随 `tmp/` 删除）：

```
configdir   .../dt-679d594f5d/tmp/config
cachedir    .../dt-679d594f5d/tmp/cache
tmpdir      .../dt-679d594f5d/tmp/tmpdir
datadir     <prefix>/share/darktable
moduledir   <prefix>/lib/darktable
localedir   <prefix>/share/locale
library     :memory:
```

**偏差 4（与任务书不同）**：`darktable-cli --help` 里 `--bpp <bpp>, unsupported`；16 位 PNG 由导出模块配置决定，用 `--core --conf plugins/imageio/format/png/bpp=16`（源码 `src/imageio/format/png.c:640` 读该键）。`--threads` 也不在 CLI 选项里，经 `--core --threads 1` 传给核心（日志确认 `using 1 threads of 10 for openmp parallel sections (static)`）。

统一命令形状：

```
<prefix>/bin/darktable-cli "$IN" "$OUT" --out-ext png \
  --core --configdir .../tmp/config --cachedir .../tmp/cache --tmpdir .../tmp/tmpdir \
  --conf plugins/imageio/format/png/bpp=16 [--threads 1]
```

`$IN` = `/Users/kamasylvia/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（主样张，在）。

### 5.1 默认出图（第 1 次，冷启动）

```
       46.41 real        21.72 user         2.24 sys
          2362966016  maximum resident set size
EXIT=0
```

输出：9568 × 6376，16 bit/样本（`sips` 确认），**310,965,322 B**（297 MiB）。跑前 `uptime` 负载 1.67（本机同时有别人的 mimosa `clang --analyze` 在跑）。

### 5.2 确定性

| 运行 | 线程 | 墙钟 | 峰值 RSS | 输出字节 |
|---|---:|---:|---:|---:|
| run1 | 默认（10） | 46.41 s | 2,362,966,016 | 310,965,322 |
| run2 | 默认（10） | 13.64 s | 2,445,361,152 | 310,965,321 |
| run3 | 1 | 21.21 s | 2,183,200,768 | 310,965,322 |
| run4 | 1 | 20.94 s | 2,442,002,432 | 310,965,322 |
| run5 | 默认（10） | 26.58 s | 2,545,123,328 | 310,965,322 |

文件级 `cmp`：

```
$ cmp tmp/run1.png tmp/run2.png
tmp/run1.png tmp/run2.png differ: char 37, line 3
$ cmp tmp/run3.png tmp/run4.png
tmp/run3.png tmp/run4.png differ: char 129, line 6
```

**差异不是像素，是 ICC 元数据**：唯一不同的 chunk 是 `iCCP`，其内嵌 lcms 生成的 ICC profile 头里的创建时间不同（`2026-12-02 01:22:10` vs `01:23:01` UTC），zlib 压出来的长度因此差 1 字节，后续 chunk 偏移连带变化。

像素级核对（`uv run --with pillow python3`，直接取 IDAT 流）：五次运行 **IDAT 压缩流 sha256 全部相同**（前缀 `1c1439daf64cff18`），解压后的原始扫描线流 sha256 也全部相同（前缀 `e4326f5d4b41ee7b`，366,039,784 B）：

- 多线程两次（run1/run2）像素差：**0 个像素，最大差 0**；单线程两次（run3/run4）同样 **0 / 0**；多线程与单线程（run1/run3）同样 **0 / 0**。
- 也就是说 B4-1 查明的 RCD 之后 PPG 那条 OpenMP 竞争，在默认链（RCD）与这份样张上没有表现出来；**它仍需在夹具里当已知风险对待**，本次只证明默认路径此刻逐字节一致。

### 5.3 整条链耗时

`darktable-cli` 不打分段，只有总时间，故只记总墙钟（含解码、全链处理、16 位 PNG 编码与写盘）。机器上持续有别人的负载（`uptime` 1.5–1.7，mimosa 静态分析 5 个进程），所以如实给范围：

- 多线程（默认 10 线程）：冷启动 46.41 s；暖缓存 13.64 s / 26.58 s（负载 1.54 / 1.68）。
- **单线程：20.94 s / 21.21 s（两次几乎重合，可当 CPU 参考耗时）**。
- 峰值 RSS：2.18–2.55 GB。

### 5.4 偏好域

```
$ defaults export org.darktable prefs-before.plist   # EXIT=0, 1726 B
...（全部冒烟）...
$ defaults export org.darktable prefs-after.plist    # EXIT=0, 1726 B
$ cmp prefs-before.plist prefs-after.plist           # EXIT=0（逐字节相同）
```

没有执行 `killall cfprefsd`，没有删任何偏好域。冒烟输出（`tmp/`）已删除。

## 6. 锁文件与文档

- 新增 `Scripts/oracle-baseline.lock`：`commit` / `rawspeed` / `built=2026-12-02` / `prefix` / `binary` / `cmake` 全部亲核（值见文件）。`Scripts/oracle.lock` 未动（`git diff --stat` 不含它）。
- `docs/ORACLE-BASELINE.md`：在「现状」段「……不按下文 5.6.2 的布局写。」之后插入一段 2026-12-02 追加（已就位 / 路径 / 提交 / 选项 / `--version` / 日期），历史行零改动。
- `docs/LICENSE-AUDIT.md`：末尾追加 `## §20`（来源、rawspeed 提交、只当开发对照工具、不进产物不分发、`Cargo.lock` 不变）。
- 两者 `git diff --numstat` 均为纯追加（`9 insertions(+), 0 deletions`）。
- 本段未改任何 `.rs`，未跑 cargo。

## 7. 验收清单（命令与输出）

| # | 项 | 命令 | 结果 |
|---|---|---|---|
| 1 | machine-guard | `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=44% swap=?M disk=?GB)`，EXIT=0 |
| 2 | 源码身份 | `git -C src rev-parse HEAD` | `679d594f5d93cde043703ba8ff26873d0e475905` |
| 3 | rawspeed 身份 | `git -C src/src/external/rawspeed rev-parse HEAD` | `0c16fee7772594e98897bded01fc31bc3409b4cb` |
| 4 | 工作树干净 | `git -C src status --porcelain` | 空（无子模块目录外条目） |
| 5 | 版本 | `<prefix>/bin/darktable-cli --version` | `darktable 679d594`（全文见 §4），EXIT=0 |
| 6 | 帮助 | `<prefix>/bin/darktable-cli --help` | 帮助全文打印（stderr），真实退出码 **1**（`src/cli/main.c:273` 的 `exit(1)`；任务书写的 0 与源码不符） |
| 7 | 冒烟出图 | 见 §5.1 | 9568×6376 / 16 bit / 310,965,322 B / 46.41 s / 2.36 GB |
| 8 | 多线程 `cmp` | `cmp run1.png run2.png` | 差（char 37），原因 = iCCP 时间戳；IDAT 逐字节相同 → 0 像素差 |
| 9 | 单线程 `cmp` | `cmp run3.png run4.png` | 差（char 129），同上；IDAT 相同 → 0 像素差 |
| 10 | 偏好域 | `cmp prefs-before.plist prefs-after.plist` | EXIT=0（逐字节相同） |
| 11 | 新锁存在 | `cat Scripts/oracle-baseline.lock` | 六个值均亲核 |
| 12 | 旧锁未动 | `git diff --stat` | 不含 `Scripts/oracle.lock` |
| 13 | 文档纯追加 | `git diff --numstat` | `docs/*` 均 0 deletions |
| 14 | 未动 Rust | `git status --porcelain` | 无 `.rs` |

## 8. 复审（omp 只读实例，2026-12-02）

- 实例：`omp -p --auto-approve --no-context-files --no-skills --no-extensions --thinking off --model=opencode-go/glm-5.3-flash`，隔离要求 = 只读产物、只许写 `B50-review.log`。日志原文见 `B50-review.log`（按用户要求一字未改）。
- 日志首行是 `2 ERROR + 2 MINOR`，没按约定的 `PASS / N error + N minor` 格式写；内容有效，未改。
- 复审发现与修法：
  1. **ERROR：`--help` 退出码**。报告原写 `EXIT=0`；实测 1，源码 `src/cli/main.c:273` 就是 `exit(1)`。已改 §4 与验收表第 6 行，按实际记 1。
  2. **ERROR：`_DARKTABLE_RELEASE` 覆盖范围**。报告原写「C 与 C++ 都是」；实际只进 `CMAKE_C_FLAGS_RELEASE`（`src/CMakeLists.txt:892`），C++ 行没有。已改 §4：560 处命中全在 C 行，`compile_commands.json` C 390/391、C++ 0/105；§9 增加对应风险条。
  3. **MINOR：锁文件 `cmake=` 少记 LibRaw 选项**。已补 `USE_LIBRAW=ON, DONT_USE_INTERNAL_LIBRAW=ON, BUILD_TESTING=OFF, BUILD_DOCS=OFF`。
  4. **MINOR：`BUILD_DOCS` 的「CMake 报 unused」无证据**。实测没有 unused 警告（该变量被 rawspeed 子项目的 `option()` 认领）。已改 §2.1：只说它不是顶层选项、不影响文档构建。
- 过程偏差（自记）：改锁文件那一行时误用了一次裸 `python3` 做字符串替换（没有计算逻辑）；此后未再使用，产物已人工核对。
- 修完后按 §7 清单重跑了可重跑项：lock 六值、两处 `rev-parse`、`--version`、`--help` 真实退出码、`git diff` 纯追加、prefs 比对、`src` 工作树；PNG 相关项已随 `tmp/` 删除，属不可复核事实（复审也如此记录）。

## 9. 未做 / 未验

- 没有跑任何模块转写或管线等价性对照——本段只构建与冒烟（按任务书）。
- 没有测 OpenCL 路径（二进制有意不含 OpenCL）。
- 没有测 CR3/X3F（系统 LibRaw 腿）；主样张是 ARW，走 rawspeed。
- 没有分段计时（`darktable-cli` 无此输出）；没有在真正空闲的机器上复测整链耗时。
- 没有验证 `--threads 1` 是否也作用于图像解码阶段（日志只证明 OpenMP 并行段降到 1 线程）。
- 没有跑 `darktable` 图形二进制，没有截屏，没有验证 GUI。
- 没有初始化 `LibRaw`/`OpenCL`/`libxcf`/`lua-scripts`/`tests/integration` 子模块。
- 未读 `darktamer`、`/Volumes/UNITEK/Documents/Development/darktable`、`github/master` 三个工作树。

## 10. 风险

- **构建身份里的 fast-math**：这份二进制用 darktable 自己的 Release 旗标（`-O3 -ffast-math -fno-finite-math-only -D_DARKTABLE_RELEASE`）。它是 `679d594f5d` 的正式 Release 行为，但和「同一份源码用 `-O0` 编译」不保证逐位一致；对照必须以这份二进制的输出为准，不要把它的数值当成数学定义。
- **`_DARKTABLE_RELEASE` 只覆盖 C**：C++ 翻译单元（`.cc`，`-std=c++17`）没有这个宏，`dt_fast_hypotf` 在那里走精确的 `hypotf` 腿。若拿 C++ 侧 iop 的数值当对照，别假设它走的是 release 快腿。
- **系统 LibRaw 0.22.1**：不是钉点源码树里的子模块版本；它只影响 CR3/X3F 与回退解码，不影响 ARW/rawspeed 主链，但报告里必须记住这个偏离。
- **ICC 时间戳**：每次运行的 iCCP 都带当前时间，文件级 `cmp` 永远不可能相等；B5 起做逐字节对照时必须比 IDAT/解码像素，或先在导出侧关掉 ICC 嵌入。这是最容易误判成「不确定」的坑。
- **机器负载**：冒烟期间有别人的 mimosa 静态分析在跑，多线程墙钟在 13.6–46.4 s 之间摆；B5 若要用耗时做门，得在空闲机器上重测（单线程 20.9–21.2 s 可先用）。
- **OpenMP 竞争**：默认链这次 0 像素差，不代表 PPG 路径安全；夹具对照时仍按 B4-1 的结论把多线程当不可复现源。
- **安装前缀在外置卷**：`/Volumes/UNITEK/...` 掉盘后这份对照不可用；重装只要 `ninja -C build install`（源代码与构建目录在内置盘）。
