# LF2 — lensfun 换钉研究（issue #47）

**lane**：LF2-R（只读调研；不改产品代码）· **执行**：omp · **基线** `9119c515`（取证时 HEAD）· **子模块** `external/lensfun` @ `101c745e`（v0.3.4）· **目标** `origin/master` = `f6becae1`（2026-12-07，版本 0.3.99）

开工 2026-12-14 12:58，收工见文末。所有本机位置一律占位符（`<repo>` / `<dev>` / `<spike>` / `~`）。

---

## §0 摘要（八个问题各一句结论 + 要用户裁的事）

| Q | 结论 |
|---|---|
| Q1 | 我们的 FFI 面 = 21 个 `extern "C"` 函数 + 3 个只读 entry 结构（`lfMount`/`lfCamera`/`lfLens`）+ 1 个我方构造的 `lfLensCalibTCA` 镜像 + 6 组常量；逐项行号见 §1。 |
| Q2 | **master 不是可链接的同类**：`lf_db_new`→`lf_db_create`、`lf_db_find_lenses_hd`→`lf_db_find_lenses`、`lf_lens_new`→`lf_lens_create`、`lf_modifier_new`→`lf_modifier_create`（多了 focal/format/reverse），**`lf_modifier_initialize` 整条删除**（拆成 5 个 `lf_modifier_enable_*`），**`lf_lens_remove_calib_tca` 删除**（只剩全清 `lf_lens_remove_calibrations`）；`lfLens` 的公开字段顺序变了（`Type` 提前到 `Mounts` 之后，`CalibRealFocal` 删除，C 模式 sizeof 120→112），`lfLensCalibTCA` 从 32B 变 64B（`Terms[6]`→`Terms[12]`+`CalibAttr`）。旧的 `lf_db_load_directory`/`lf_db_load_data`/`lf_db_find_lenses_hd` 在 master 的 `database.cpp` 里还有定义，但**是 C++ mangled 符号**，C 侧调用不到。 |
| Q3 | 构建可行：master 要 **`-DINSTALL_PYTHON_MODULE=OFF`**（默认 ON 会跑 `python -m build` 并让 `make` 失败，`build.rs` 里旧的 `PYTHON=""` 已失效），C++17，glib 版本要求不变，tre/regex 依赖消失，新增 `libs/lensfun/mod-pc.cpp`。本机实测：configure 2.3 s、`make -j6` 4.9 s、**0 warning**、峰值 172 MB。 |
| Q4 | 钉子处 62 条（维护线头 63 条）里**只有 2 条碰代码**，master 都已有等价（`5c206568` 的 cpuid clang 修复在上游 master；`3226f758` 的 `lfCallbackData` 在 master 已内联进头文件并带虚析构）。其余 34 条数据、12 条构建/打包（其中 1 条同时改了 ChangeLog 与版本号）、其余发布簿记。**换到 master 不丢任何独有的算法修复。** |
| Q5 | 三个样张的匹配条目里，**两个镜头门样张的 XML 块逐字相同**（Canon 5D3+EF70-200 II、Sony 7RM5+FE 50/1.2），但**库代码**让坐标变了：22 MP 角点 ~9.7 px、61 MP 角点 ~19.8 px（同数据、同参数）。**数据面**：master 的 `data/db` 是 v2（59 文件/1062 机身/1582 镜头，钉子 56/948/1304）；master 库读 v1 数据会**丢掉 263 个镜头**（带 `<real-focal-length>` 的 8 个文件失效，`FE 50mm f/1.2 GM` 因此找不到）；DC-S9 机身条目**只有 master 有**（钉子无 → 该样张在钉子数据下不做镜头校正）。 |
| Q6 | 系统库只有 Homebrew lensfun **0.3.4**，其 `share/lensfun/version_1/` 56 文件 sha256 与钉子全等（`pins.rs:375` 钉住）；**容器里没有发行版 lensfun**（`Scripts/ci-setup.sh` 只装 glib 等，不装 lensfun）。对照二进制 `dt-0217b5f1d5` 的 `src/iop/lens.cc:1049` 调 `mod->Initialize(...)`——master 删掉的 C++ 入口，**基线无法直接对 master 重建**（要改 dt 源码）。**要用户裁**：见 §6 的 (a)/(b)。 |
| Q7 | **保留锁**。master 删掉了 LF1 的根因（`lens.cpp` 的 POSIX 正则表 + 非原子 `_lf_lens_regex_refs`，改为 `std::regex` 全局），但 `auxfun.cpp:20-22` 的 `static char lang[16]` / `static const char *last_locale` 语言缓存**仍在且无锁**；没有远程 Linux `fields` 压测就不能主张可删。 |
| Q8 | 三条 lane：A 换钉+构建+FFI 适配；B 消费者与门（含 TCA 覆盖路径重写）；C 数据/基线对齐（依赖 §6 的用户裁定）。 |

**要用户裁的两件事**（§6 给出选项与代价）：

1. **换钉会改变镜头渲染**（22 MP 角点 ~10 px、61 MP ~20 px，非回归，是上游把 Hugin 焦距修正折进了归一化）。与 `dt-0217b5f1d5` 的镜头对照门将不再成立。选 (a) 基线不动、镜头门改自基线+记 delta，还是选 (b) 给 dt 打补丁、用 master lensfun 重建对照二进制（工作量与风险都大得多）？
2. 换钉必须连 **`data/db` v1→v2** 一起换（master 库读 v1 数据会静默丢 263 个镜头）。这会新增机身/镜头（DC-S9 等），改变“无匹配”类的既有观感。是否接受数据面随之更新（并把 `pins.rs` 的 sha256 清单整体重钉）？

---

## §1 Q1 — 我们的 FFI 面（每一个 extern、结构字段、常量）

我方声明全部在 `<repo>/crates/lightamer-lensfun/src/ffi.rs`（下文简写 `ffi.rs:行`）。钉子头文件 = `external/lensfun/include/lensfun/lensfun.h.in` @ `101c745e`（简写 `pin:行`），master = 同路径 @ `origin/master`（简写 `master:行`）。

### 1.1 函数（21 个）

| FFI 符号 | 我方声明 | pin 行 | master 行 | master 结论 |
|---|---|---|---|---|
| `lf_db_new` | ffi.rs:193 | 1675 | **无** | 改名 `lf_db_create`（master:1857） |
| `lf_db_destroy` | ffi.rs:195 | 1686 | 1868 | 不变 |
| `lf_db_load_directory` | ffi.rs:198 | 1695 | **头文件无** | 定义仍在 `libs/lensfun/database.cpp:1576`，但**C++ mangled**；替代 = `lf_db_load_path`（master:1877，传目录即加载该目录**单层**的 `*.xml`，不递归，`database.cpp:104-157`） |
| `lf_db_load_data` | ffi.rs:200 | 1698 | **头文件无** | 定义在 `database.cpp:1586`（mangled）；替代 = `lf_db_load_str`（master:1880，3 参数，丢 `errcontext`） |
| `lf_free` | ffi.rs:208 | 144 | 159 | 不变 |
| `lf_mlstr_get` | ffi.rs:212 | 154 | 169 | 签名逐字相同（两边都是 `const char *lf_mlstr_get (const lfMLstr str)`），语义不变 |
| `lf_db_find_cameras_ext` | ffi.rs:218 | 1720 | 1893 | 不变 |
| `lf_db_find_lenses_hd` | ffi.rs:225 | 1727 | **无** | 改名 `lf_db_find_lenses`（master:1900，同 5 参 `db,camera,maker,lens,sflags`；pin 的同名 3 参重载在 master 消失）；`database.cpp:1623` 的旧定义是 mangled |
| `lf_lens_new` | ffi.rs:236 | 1196 | **无** | 改名 `lf_lens_create`（master:1396） |
| `lf_lens_destroy` | ffi.rs:238 | 1207 | 1407 | 不变 |
| `lf_lens_copy` | ffi.rs:241 | 1218 | 1418 | 不变 |
| `lf_lens_add_calib_tca` | ffi.rs:243 | 1276 | 1471 | 名字不变，**入参结构变了**（§1.3） |
| `lf_lens_remove_calib_tca` | ffi.rs:245 | 1279 | **无** | 只剩 `lf_lens_remove_calibrations`（master:1480，清全部校准） |
| `lf_modifier_new` | ffi.rs:251 | 2565 | **无** | 改名 `lf_modifier_create`（master:2706），**签名不同**：多了 `imgfocal`、`pixel_format`、`reverse` |
| `lf_modifier_destroy` | ffi.rs:258 | 2569 | 2710 | 不变 |
| `lf_modifier_initialize` | ffi.rs:262 | 2572 | **无** | 拆成 `lf_modifier_enable_scaling`（2713）/`_distortion_correction`（2716）/`_tca_correction`（2719）/`_vignetting_correction`（2722）/`_projection_transform`（2726）；前四个返回 `int`（累计开位），projection 返回 `cbool`；`lf_modifier_get_mod_flags`（2734）取等价 armed 位 |
| `lf_modifier_get_auto_scale` | ffi.rs:275 | 2614 | 2737 | 签名不变；**返回值会变**（归一化改了，见 §2.3） |
| `lf_modifier_apply_geometry_distortion` | ffi.rs:278 | 2627 | 2750 | 参数不变；返回 `cbool`（仍 0/1） |
| `lf_modifier_apply_subpixel_distortion` | ffi.rs:288 | 2618 | 2741 | 同上 |
| `lf_modifier_apply_subpixel_geometry_distortion` | ffi.rs:298 | 2631 | 2754 | 同上 |
| `lf_modifier_apply_color_modification` | ffi.rs:308 | 2622 | 2745 | 同上 |

### 1.2 结构体字段（我方镜像 vs 两边头文件）

| 结构 | 我方 | pin | master | 结论 |
|---|---|---|---|---|
| `lfMount` | ffi.rs:30-35 · `Name`(32) `Compat`(34) | pin:203 · `Name`:210 `Compat`:212 | master:218 · `Name`:225 `Compat`:227（`DEPRECATED`） | C 布局不变（16B，0/8） |
| `lfCamera` | ffi.rs:40-53 · `Maker` `Model` `Variant` `Mount` `CropFactor` `Score` | pin:320 · 323/325/327/329/331/333 | master:354 · 357/359/361/363/365/367 | 不变（40B） |
| `lfLens` | ffi.rs:60-99 · 19 字段 | pin:801 · `Maker`:804 `Model`:806 `MinFocal`:808 `MaxFocal`:810 `MinAperture`:812 `MaxAperture`:814 `Mounts`:816 `CenterX`:826 `CenterY`:828 `CropFactor`:830 `AspectRatio`:832 `Type`:834 `CalibDistortion`:836 `CalibTCA`:838 `CalibVignetting`:840 `CalibCrop`:842 `CalibFov`:844 `CalibRealFocal`:846 `Score`:848 | master:1010 · `Maker`:1013 `Model`:1015 `MinFocal`:1017 `MaxFocal`:1019 `MinAperture`:1021 `MaxAperture`:1023 `Mounts`:1025 `Type`:1027 `CenterX`:1037 `CenterY`:1039 `CropFactor`:1041 `AspectRatio`:1043 `CalibDistortion`:1045 `CalibTCA`:1047 … `Score`:1055 | **变了**：`Type` 从 56 挪到 40，`CenterX/Y` 40/44→44/48，`CropFactor/AspectRatio` 48/52→52/56，`CalibRealFocal` 删除，`Score` 112→104；C 模式 sizeof 120→**112**（实测 `offsetof`/`sizeof`，见 §3.4） |
| `lfLensCalibTCA` | ffi.rs:106-113 · `Model`(108) `Focal`(110) `Terms[6]`(112) | pin:572 · 575/577/579 | master:711 · 714/716/718·`Terms[12]`/720·`CalibAttr` | **变了**：32B→**64B**（`Terms` 在 8、`CalibAttr` 在 56）；上游 `lfLens::AddCalibTCA` 会整份拷贝 64B，传旧 32B 结构 = 越界读 |
| `lfLensCalibAttributes` | 无 | 无 | master:496-512（`float CropFactor; float AspectRatio;`） | 新增；`CalibAttr` 用来给校准数据选“校准集” |

### 1.3 枚举 / 常量

| 常量组 | 我方 | pin | master | 结论 |
|---|---|---|---|---|
| `lfError`（0/1/2） | ffi.rs:127-131 | pin:113 | master:128 | 不变 |
| `lfTCAModel`（NONE/LINEAR/POLY3） | ffi.rs:118-122 | pin:532 | master:644 | 不变；master 追加 `LF_TCA_MODEL_ACM`（699，未用） |
| `lfPixelFormat`（U8..F64） | ffi.rs:151-159 | pin:1777 | master:1948 | 不变 |
| `lfLensType`（UNKNOWN..THOBY） | ffi.rs:164-180 | pin:747 | master:956 | 不变 |
| `LF_MODIFY_*` | ffi.rs:136-146 | pin:1762-1773 | master:1931-1941 | 值不变；master 追加 `LF_MODIFY_PERSPECTIVE=0x40`（未用） |
| `LF_SEARCH_*` | ffi.rs:185-187 | pin:1327/1339 | master:1507/… | 不变 |

### 1.4 我们是“怎么调”的（给 Q2 的坐标问题）

- 网格节点：逐点 1×1 调用 `apply_subpixel_geometry(x, y, 1, 1, …)`（`crates/lightamer-iop-geom/src/modules/lens/grid.rs:125`，调用点 216/243）。
- 最终采样行：整行 1×N 调用 `apply_subpixel_geometry(x, y, width, 1, …)`（`grid.rs:313` 进 `eval`，`grid.rs:125`）。
- 探针（commit 期的 autoscale/有限性）：1×1（`mod.rs:855`、`mod.rs:999`）。
- 结论：我们**两种都用了**——网格是逐点，step-1 回退行是整行。任务书提到的 darktable 12-09“单像素 vs 整行差 ~0.3 px”若成立，落在 `grid.rs:313` 这条整行路径上；换钉 lane 要用 dt 的补丁口径核对一次（本 lane 不跑渲染门）。

---

## §2 Q2 — 这些接口在 master 上变了没有

### 2.1 数据库装载（LF1 根因所在）

- pin：`lf_db_load_directory(db, dirname)`（pin:1695）一次灌目录；`lfDatabase::LoadDirectory` 在 `database.cpp:63`。
- master：**没有目录入口的声明**；`lf_db_load_path(db, pathname)`（master:1877）在 `database.cpp:104-157` 里先 `g_file_test(..., IS_DIR)`，是目录就遍历 `*.xml` 逐个 `Load(file)`，返回 `LF_NO_ERROR`（至少一个成功）或 `LF_NO_DATABASE`。语义等价，逐文件容错（坏文件跳过、不中止目录）。
- master 的 `database.cpp:1576` 仍定义 `lf_db_load_directory`，但它**不在头文件的 `extern "C"` 块里**，符号是 `__Z20lf_db_load_directoryP10lfDatabasePKc`（实测 `nm -gU`），C 侧无法链接。`lf_db_load_data`、`lf_db_find_lenses_hd` 同理（`database.cpp:1586/1623`）。
- `lfDatabase` 内部：pin 用 GLib + 自带 `include/regex`（`HAVE_REGEX_H` 缺失时链 tre）；master 删掉 `include/regex`，`lens.cpp:11` 改用 `<regex>`，正则表是**全局 `std::regex` 数组**（`lens.cpp:152-169`），没有“懒编译 + 计数器”。
- 语言缓存：两边一样，`auxfun.cpp:20-22` 的 `static char lang[16]` / `static const char *last_locale`（无锁）。见 §7。

### 2.2 查找

- `lf_db_find_cameras_ext`：签名/语义不变（master:1893）。
- `lf_db_find_lenses_hd` → `lf_db_find_lenses`（master:1900）：**参数完全相同**（`db,camera,maker,lens,sflags`），只改符号名。
- **匹配行为变了（数据版本相关）**：master 库读钉子的 v1 数据会丢镜头。实测（同一目录）：pin 库 948 机身/1304 镜头；master 库 **948/1041**，`FE 50mm f/1.2 GM` 从库里消失。加载时的告警点名的 8 个文件（`slr-nikon.xml:4384`、`mil-samyang.xml:67`、`mil-sony.xml:570`、`compact-panasonic.xml:527`、`actioncams.xml:167`、`compact-sony.xml:1298`、`slr-tamron.xml:1047`、`slr-sigma.xml:964`）都含 v1 的 `<real-focal-length>`；[INFERENCE] master 解析器遇到未知元素后中止该文件余下内容（现象与文件清单吻合，未逐行读错误路径）。结论：**代码与数据必须一起换**。

### 2.3 修改器（这次换钉的主要工作量）

- 构造：pin `lf_modifier_new(lens, crop, w, h)`（pin:2565）；master `lf_modifier_create(lens, imgfocal, imgcrop, w, h, pixel_format, reverse)`（master:2706）。**焦距/像素格式/反向右移**。
- 开臂：pin `lf_modifier_initialize(mod, lens, format, focal, aperture, distance, scale, targeom, flags, reverse)`（pin:2572）一次给 flags、返回实际开位。master **删除**该入口，改为逐腿：
  - `lf_modifier_enable_scaling(m, scale)`（2713）
  - `lf_modifier_enable_distortion_correction(m)`（2716）
  - `lf_modifier_enable_tca_correction(m)`（2719）
  - `lf_modifier_enable_vignetting_correction(m, aperture, distance)`（2722）
  - `lf_modifier_enable_projection_transform(m, target)`（2726）
  - 校准内插发生在各 enable 的实现里：`mod-coord.cpp:152`（畸变）、`mod-subpix.cpp:102`（TCA）、`mod-color.cpp:146`（暗角）；构造期另有一次 `modifier.cpp:72-75`（`RealFocal`）。
  - `lf_modifier_get_mod_flags`（2734）可取等价“armed”位。
- 应用：四个 `apply_*` 参数不变，返回 `cbool`（0/1 语义不变）。
- **数值语义变了（关键风险）**：pin 的归一化在 `lfModifier::lfModifier`（`modifier.cpp:203`，用 `NormalizedInMillimeters`），Hugin 焦距修正只在 GEOMETRY 腿用 `get_hugin_focal_correction`（`modifier.cpp:17-33`）；master 的构造直接把 **RealFocal** 与 `(Width+1, Height+1)` 折进 `NormScale`（`modifier.cpp:66-91`：`NormScale = hypot(36,24)/Crop/hypot(W+1,H+1)/RealFocal`），TCA 系数还按 `CalibAttr.CropFactor/AspectRatio` 重标（`mod-subpix.cpp:11-45`）。后果见 §5.3 的实测。
- `lfLens`/`lfCamera` 字段语义：`Camera.CropFactor` 不变（我们 `db.rs:368-373` 读它）；`Lens.Type` 不变（`db.rs:412-418`）；`Lens.CropFactor/AspectRatio` 在 master 标 `DEPRECATED`（作为 set-0 的兼容投影，`lens.cpp:1326-1348` 的 `UpdateLegacyCalibPointers` 仍在维护），我们的 `CalibTCA != NULL` 检查（`db.rs:434-442`）仍成立——但 `lfLensCalibTCA` 的 `CalibAttr` 必须由我们填对。
- 手动 TCA 覆盖（`mod.rs:530-536` → `db.rs:491-506`）：pin 是“逐条删 TCA + 加一条 LINEAR”；master 没有单删 TCA 的 C 入口，`lf_lens_remove_calibrations` 会**清掉畸变/暗角/裁剪/fov**。换钉 lane 必须改写这条路径（例如：先读 set-0 的畸变/暗角行 → `remove_calibrations` → 按各自 `CalibAttr` 重加 → 加一条带 `CalibAttr` 的 LINEAR TCA）。风险：v2 的“多校准集”（同一镜头按 crop/aspect 分集）只保留 set-0。门的 `LensParams::auto_lensfun()` 是 `tca_override: false`（`apps/lightamer-cli/src/xmp.rs:745`），**门不受影响**。

---

## §3 Q3 — 构建怎么变

### 3.1 `build.rs` 现状（`crates/lightamer-lensfun/build.rs`）

- 走子模块自带 CMake（`build.rs:74-100`）：`BUILD_STATIC=ON`、`BUILD_TESTS/LENSTOOL/DOC=OFF`、`INSTALL_HELPER_SCRIPTS=OFF`、`PYTHON=""`、`CMAKE_POLICY_VERSION_MINIMUM=3.5`；macOS 分支 `CMAKE_OSX_ARCHITECTURES=arm64`、部署目标 27.0、`CMAKE_PREFIX_PATH=/opt/homebrew`、`PKG_CONFIG_PATH` 两份（`build.rs:76-99`）。
- 链接（`build.rs:120-132`）：`static=lensfun` + `glib-2.0` + `c++`（非 Apple 为 `stdc++`）。
- 监视清单（`build.rs:41-60`）：18 个文件，**不含 `mod-pc.cpp`**。

### 3.2 master 的构建面

- `CMakeLists.txt`：`cmake_minimum_required 3.12`（master:2）、`CMAKE_CXX_STANDARD 17`（master:11）、`VERSION_API 2`、`LENSFUN_DB_VERSION 2`（master:25-29）；glib 仍必需（`FIND_PACKAGE(GLIB2 REQUIRED)`，版本由 `FindGLIB2.cmake` 的 pkg-config 决定）；**tre/regex 依赖消失**。
- `libs/lensfun/CMakeLists.txt`：源清单新增 `mod-pc.cpp`（`libs/lensfun/CMakeLists.txt:5`，透视校正，x86 SSE 开关不影响 arm64）；`IF(NOT HAVE_REGEX_H) TARGET_LINK_LIBRARIES(lensfun tre_regex)` 删除（仅 pin 有，`:25-27`）。
- `apps/CMakeLists.txt`：pin 用 `FIND_PROGRAM(PYTHON "python3")`（可被 `PYTHON=""` 关掉）；master 改成 **`IF(INSTALL_PYTHON_MODULE)`，默认 ON**，会 `FIND_PACKAGE(Python3 ... REQUIRED)` 并 `python -m build`。**`build.rs` 的 `PYTHON=""` 在 master 上无效**——实测第一次 `make` 就是死在这里（`apps/build/timestamp` Error 1，`python-package` 目标）。
- 修法（一行）：`config.define("INSTALL_PYTHON_MODULE", "OFF")`；`build.rs:41-60` 的 `WATCHED` 加 `libs/lensfun/mod-pc.cpp`。其余（macOS 架构/部署目标/pkg-config/静态链 glib/libc++）不变。
- master 新增 `COPYING`/`COPYING.LESSER`（仓库文件，不影响构建）。

### 3.3 仓库外试编（`/tmp/lf2r-*`，不碰 `target/`）

- 取快照：`git -C external/lensfun archive origin/master | tar -x -C /tmp/lf2r-build/master`（工作树没动）。
- configure（同 `build.rs` 旗标 + `INSTALL_PYTHON_MODULE=OFF`）：**2.3 s**。
- `make -j6`：**4.89 s** 墙钟（14 个 `.cpp`，`libs/lensfun/CMakeLists.txt:2-7` 的完整源清单）、峰值 RSS **172 MB**、**0 warning**；产物 `libs/lensfun/liblensfun.a` 364 456 B。
- 钉子同法对照：`make -j6` 1.16 s（已存在构建目录的增量口径；冷启与 master 同量级）。
- 守卫：编译前 `Scripts/machine-guard.sh` = `GUARD PASS (heavy=0 free=73% swap=6046M disk=27GB)`。
- 结论：换钉的构建增量可忽略；失败点只在 `INSTALL_PYTHON_MODULE`。

### 3.4 按我们 FFI 的调法调一遍 master 的库（一次性探针，放 `/tmp/lf2r-build/`，不进仓库）

- `probe_master.cpp`：`lf_db_create` → `lf_db_load_path(dir)` → `find_cameras_ext` → `lf_db_find_lenses` → `lf_modifier_create(focal,crop,w,h,F32,false)` → `enable_tca/distortion/vignetting/scaling/projection` → `apply_subpixel_geometry_distortion(1×1)`。能链接、能跑、三条腿都开（`mods=0xb`/`0x9`）。
- `sizes.c`（C 模式，master 生成头）：`sizeof lfMount=16`、`lfCamera=40`、**`lfLens=112`**、**`lfLensCalibTCA=64`**；`lfLens` 偏移：`Type=40`、`CenterX=44`、`CenterY=48`、`CropFactor=52`、`AspectRatio=56`、`CalibTCA=72`、`Score=104`；`lfLensCalibTCA`：`Model=0`、`Focal=4`、`Terms=8`、`CalibAttr=56`。
- 我方 `tests/fields.rs` 现有常量（`fields.rs:134-170`）：`lfLens` 120B、`Type=56`、`CalibTCA=72`、`Score=112`——**换钉后必须改**。

---

## §4 Q4 — `release_0.3.x` 线上 master 没有的提交

- 规模：`origin/master..101c745e` = **62**；`origin/master..origin/release_0.3.x` = **63**（多的是 `ebfbe426`）。
- 按主路径互斥归类（同一提交只归一类，合计 62）：`data/db` **34** + `libs`/`include` **2**（`5c206568`、`3226f758`）+ 仅测试 **1**（`f400d8bf`）+ `apps/` **4** + 构建 **12**（根 `CMakeLists.txt` 10 + `cmake/` 2）+ `docs/` **2** + `tools/` **1**（`67971091`）+ 仅 `ChangeLog` **5** + merge **1**（`60d94578`）。`ChangeLog` 路径共 6 条，其中 1 条同时改了别的路径（已归入对应类）。
- **两条代码**：
  - `5c206568` “clang cpuid 修复 (#1954)”：从 master 回移（源 `694542f3` 在 master），master 的 `cpuid.cpp:93-99` 已是修好的写法，**master 有等价**。
  - `3226f758` “给 `lfCallbackData` 加虚析构”：master 把 `lfCallbackData` 收进头文件的内联定义，**已带 `virtual ~lfCallbackData() {}`**（`include/lensfun/lensfun.h.in:2445-2451`），**修复在场、不丢**。
- **唯一多出的 `ebfbe426`**（维护线头）：“Stop using INT_MIN/INT_MAX for floats”：master 的 `lens.cpp:173-174` 已用 `std::numeric_limits`（同一补丁的 master 源头 `e1fc29fc` 在 master 历史里），**等价**。
- **仅测试的那 1 条**：`f400d8bf`（`tests/test_modifier.cpp` 的 `isnan` 加 `std::`）；master 的测试树有等价写法（`tests/deprecated/test_modifier_old.cpp:106-111`）。
- 其余：34 条数据（其中显式写 “Cherry picked” 的 2 条 = `8b019d76`、`99f636a7`；另 `843b75ad` 是 “Pull in converted database files from master commit 75f41548…” 的第三条数据来源）、12 条 CMake/打包（FindGLIB2、WIN32、setuptools、Python 模块默认值等，master 的 CMake 已换代；其中 `65050965` 同时改了 ChangeLog 与版本号，归入构建类）、脚本（`apps/lensfun-update-data`——**两版都有**，master `apps/CMakeLists.txt:15-18` 还安装它；三个 apps 提交改的就是这个路径）、发布簿记（ChangeLog/版本号/维护流程）。
- **结论：换到 master 不丢任何独有的算法修复**；0.3.x 线独有的只剩“v2→v1 数据转换工具”（`tools/lensfun_convert_db_v2_to_v1.py`，master 的 `tools/` 下没有）与旧 CMake 兼容层，两者对换钉无价值。

---

## §5 Q5 — 库数据对门用的样张有没有影响

### 5.1 匹配链路

`params::resolve_defaults`（`crates/lightamer-iop-geom/src/modules/lens/params.rs:338-430`）用 EXIF 的 maker/model 先 `find_cameras_ext(...,0)`，再 `find_lenses_ext(camera,None,lens_name,0)`；镜头名先过 `sanitize_lens_name`（`:113`）与 `truncate_name`（`:135`）。命中后用 `Camera.CropFactor` 与 `Lens.Type`。门的 XMP 是 `LensParams::auto_lensfun()`（`apps/lightamer-cli/src/xmp.rs:732-752`，`tca_override=false`）。

### 5.2 三个样张的实际 EXIF 与匹配（只读元数据；一次性 `/tmp` 解析器）

| 样张 | Make / Model | LensModel（EXIF） | 命中的库条目（pin / master） |
|---|---|---|---|
| `5G4A9394-compressed-lossless.DNG`（22 MP） | Canon / Canon EOS 5D Mark III | `EF70-200mm f/2.8L IS II USM` | `slr-canon.xml`：机身 pin:76 / master:87；镜头 pin:3292 / master:3514（`Canon EF 70-200mm f/2.8L IS II USM`，候选还有 +2× 增距镜条目） |
| `7RM5-LosslessCompressedLarge.ARW`（61 MP） | SONY / ILCE-7RM5 | `FE 50mm F1.2 GM` | `mil-sony.xml`：机身 pin:163 / master:197；镜头 pin:2808 / master:2992（`FE 50mm f/1.2 GM`） |
| `Panasonic_DC-S9_ISO200_3_2.RW2` | Panasonic / DC-S9 | `45mm F2.8 DG DN \| Contemporary 019` | 机身 **pin 无此条目**；master `mil-panasonic.xml:449` 新增。镜头 `mil-sigma.xml` pin:725 / master:782（块只差一行注释缩进） |

### 5.3 数据/代码谁在动（三组实测：pin 库+pin 数据 / master 库+pin 数据 / master 库+master 数据）

- XML 块逐字比对：Canon 机身块、Canon 镜头块、Sony 机身块、Sony 镜头块**全部逐字相同**；Sigma 45 镜头只差一行注释缩进；DC-S9 机身是新条目。
- 但坐标变了（同一数据、同一参数，只换库代码）：
  - **Canon 5760×3840，f/70，a/2.8**：角点 `(0,0)` pin `(53.46963, 35.64326)` → master `(63.19828, 42.12856)`（Δ≈**9.73 / 6.49 px**）；autoscale 两边同为 `1.002001047`；master 库+pin 数据与 master 库+master 数据**完全相同**。
  - **Sony 9568×6376，f/50，a/1.2**：角点 pin `(−50.80991, −33.85695)` → master `(−70.57906, −47.03048)`（Δ≈**19.77 / 13.17 px**）；autoscale `1.011649489` → `1.015444636`。
  - **Panasonic 6000×4000，f/45，a/2.8**：master 才有校正，角点 `(−118.34819, −78.89225)`；pin 数据下**无机身 → 完全不校正**。
- 结论三档：**两处镜头门数据没变、库代码变了**；**第三处（DC-S9）样张在新库里才找得到机身条目**（但 `mask_gate` 用 RW2 时 `with_lens:false`，`apps/lightamer-cli/tests/mask_gate.rs:548`，不进门）。
- 数据规模：pin 56 文件（55 XML + `timestamp.txt`）/ 948 机身 / 1304 镜头；master 59 文件（56 XML + `timestamp.txt` + `lensfun-database.dtd` + `.xsd`）/ 1062 / 1582。master 库读 pin 数据 = 948/1041（见 §2.2）。

---

## §6 Q6 — 对照二进制怎么办

### 6.1 现状核实

- 基线二进制：`Scripts/oracle-baseline.lock` 的 `commit=0217b5f1d5…`、`binary=<spike>/oracle/dt-0217b5f1d5/bin/darktable-cli`。构建记录在 `docs/ORACLE-BASELINE.md` §B5 追加（`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`、系统 LibRaw 0.22.1、Release）。
- **它链的是系统 lensfun（Homebrew 0.3.4）**：`docs/LICENSE-AUDIT.md:1007`（dt 不钉版本，走系统库）+ `docs/ORACLE-BASELINE.md` §8.1-§8.3。
- 本机 Homebrew：`lensfun 0.3.4`，`liblensfun.0.3.4.dylib`，数据在 `/opt/homebrew/opt/lensfun/share/lensfun/version_1/`。该目录 56 文件与钉子 `data/db/` **sha256 全等**，由常跑测试 `homebrew_baked_database_matches_pin` 钉住（`crates/lightamer-lensfun/tests/pins.rs:375-389`；`docs/ORACLE-BASELINE.md` §8.3）。
- 容器 `lightamer-ci`：**没有发行版 lensfun**。`Scripts/ci-setup.sh:29-32` 的 apt 清单只装 `liblcms2-dev libglib2.0-dev libpng-dev zlib1g-dev libjpeg-dev libpugixml-dev` 等；容器里的 lensfun 只来自子模块自建。
- 基线不能用 master lensfun 直接重建：钉住的 dt `0217b5f1d5` 在 `src/iop/lens.cc:60-63` 有硬闸——`#if LF_VERSION >= 0.3.95` → `#define LF_0395` + **`#error Lensfun 0.3.95 and later development snapshots are not supported.`**；`#else` 分支（含 `:1049` 的 `mod->Initialize(d->lens, LF_PF_F32, …)`）才是当前 0.3.4 走的路。`#ifdef LF_0395` 的兼容分支（`:1025-1046`）写的是 0.3.95 那套 `new lfModifier(crop,w,h,format,reverse)` + `Enable*(lens,focal,…)`，与 master 0.3.99 的 API 又不同（C++ ctor 7 参，`EnableDistortionCorrection()` / `EnableTCACorrection()` 不再收 `lens,focal`）。所以 (b) 的工作 = **去掉 `#error` + 把 LF_0395 分支迁到 0.3.99 API**，再重编、重验——那已经是“另一个基线”。

### 6.2 选项与代价

- **(a) 基线不动，镜头门改口径**（推荐）：oracle 仍是 0.3.4；换钉后产品侧镜头输出与 oracle 差出 §5.3 的固定量。做法：
  - 三条 oracle 镜头门（`flip_crop_gate` 的 `flip5-crop-lens` 变体、`lens_gate_gfx100s`、`mask_transform_gate` 的 lens 门）改成“对照**新记录的自基线**”（首跑生成 golden，之后逐字节/容差比 golden），并把 §5.3 的 delta 表作为“已知库差”写进门注释与 `docs/ORACLE-BASELINE.md`；`lens_link` 不是 oracle 门（只断言 notices 为空与非恒等，`apps/lightamer-cli/tests/lens_link.rs:79-82/92`），重钉后大概率原样通过，不计入“重记 golden”。
  - 无镜头门保持对 oracle（`develop_gate` 等原样）；
  - `crates/lightamer-lensfun/tests/probe.rs:545` 的 `homebrew_parity_gate_small` **必红**（它要求自建库与 Homebrew 0.3.4 逐 f32 相等），要退役或改成“仅当子模块 == v0.3.4 时运行”。
  - 成本：一次重记 3 条门的 golden + 文档；风险：镜头面失去独立 oracle（只剩自基线回归）。
- **(b) 用 master lensfun 重建基线**：给 `dt-0217b5f1d5` 的 lens.cc 打补丁（去掉 `#error`、把 `LF_0395` 分支迁到 0.3.99 API，`lfLensCalibTCA` 结构变化要跟着改），用刚编好的 master 静态库链接重建 `darktable-cli`，再重跑全部对照门。
  - 成本：dt 全量重建（Release、OpenMP/libomp、Homebrew 依赖；按 B5 记录的量级是“十几分钟～半小时”+机器重活，且需要 machine-guard 单重活排程），补丁调试不可预估；
  - 风险：改过的 dt 不再是上游钉版，oracle 身份变“自维护分支”，与 `Scripts/oracle-baseline.lock` 的语义冲突。
- **(c) 其它可行的小选项**：不换代码、只换数据（v2 转 v1 后喂给 0.3.4）——`tools/lensfun_convert_db_v2_to_v1.py` 在维护线上存在，但会丢 v2 的校准集属性；且这违背“上游有更新就追”的用户裁定。
- **推荐 (a)**：它把“跟随上游”的收益（修正后的 RealFocal 归一化、v2 数据、新机身/镜头）拿到手，同时不伪造 oracle；代价是镜头面的独立对照退化为自基线 + 记录在案的 delta。**需要用户裁**（见 §0）。

---

## §7 Q7 — LF1 的锁还要不要

**结论：保留。**

- LF1 的根因在 pin 的 `libs/lensfun/lens.cpp:106`：`static int _lf_lens_regex_refs`，配 `lens.cpp:18-44` 的正则表、`61-92` 的懒编译、`108-132` 的构造/析构增减。master **没有这个结构**：`lens.cpp:11` 用 `<regex>`，`152-169` 是全局 `std::regex` 常量数组，无懒编译、无计数器；`grep _lf_lens_regex_refs` 在 master 无命中。
- 但 master 仍有进程级可变静态：`auxfun.cpp:20-22` 的 `static char lang[16]` 与 `static const char *last_locale`（`lf_mlstr_get` 的语言缓存，无锁，且我们 `db.rs:647-664` 会调它）；`cpuid.cpp` 的 `g_mutex` 在 pin 就有（两版同形：`cpuid.cpp:16/18/22/68/70/109/111/115`），pin→master 只差一行 `_M_ARM64` 守卫，不构成本次的新增风险。
- 因此“LF1 的那一个根因已消失”成立，但“进程级静态状态 + 无同步”并未清零。任务书口径：判据是远程 Linux 容器的 `fields` 压测；本 lane 不跑。**保留 `FFI_LOCK`**（`db.rs:613-638`），理由写进 lane：根因消失≠证据充分，`auxfun` 的缓存仍在，且锁的成本可忽略。
- 换钉 lane 的动作：锁保留、注释里指向的 `lens.cpp:106` 行号要改成“master 已无此结构；保留锁因为 `auxfun.cpp:20-22`”。是否最终去掉，等塔台在远程容器跑 `fields` 压测后再裁。

---

## §8 Q8 — lane 切分与验收

### Lane A：换钉 + 构建 + FFI 适配（只动 `external/lensfun` 指针与 `crates/lightamer-lensfun/`）

- **范围**：`external/lensfun`（子模块指针 → `f6becae1` 或届时 master）、`crates/lightamer-lensfun/{build.rs,src/ffi.rs,src/db.rs,src/modifier.rs,tests/fields.rs,tests/pins.rs,tests/probe.rs}`。
- **动作**：`build.rs` 加 `INSTALL_PYTHON_MODULE=OFF`、`WATCHED` 加 `libs/lensfun/mod-pc.cpp`；`ffi.rs` 换符号/签名（§1.1）、`lfLens` 字段重排（§1.2）、`lfLensCalibTCA` 扩到 64B + `CalibAttr`；`db.rs` 的 `load_dir`→`lf_db_load_path`、`load_bytes`→`lf_db_load_str`、`find_lenses`→新符号；`modifier.rs` 的 `new`/`initialize` 改 `create`+`enable_*`；`pins.rs` 重钉提交号与 59 文件 sha256 清单；`probe.rs:545` 的 Homebrew 对等门退役。
- **验收**：`CI=1 cargo test -p lightamer-lensfun --locked` 绿（除退役的那条）；`CI=1 cargo test -p lightamer-iop-geom lens --locked` 绿；仓库外 master 构建 0 warning；远程 Linux（`ci-build.sh`/`ci-test.sh`）编过。
- **任务书要给塔台预核的引用**：`ffi.rs:189-318`（全部 extern）、`ffi.rs:60-113`（结构）、`db.rs:137-180`/`255-289`/`471-506`/`613-664`、`modifier.rs:142-285`、`build.rs:41-100`、`tests/fields.rs:83-170`、`tests/pins.rs:14-20/335-389`、`tests/probe.rs:545-586`；上游 `master:include/lensfun/lensfun.h.in:1396-1483/1857-1914/2706-2760`、`libs/lensfun/{lens.cpp:696-704,1326-1348; database.cpp:104-157,1414-1470; modifier.cpp:61-130; mod-subpix.cpp:11-45}`。

### Lane B：消费者与门（只动 `crates/lightamer-iop-geom/src/modules/lens/` 与 `apps/lightamer-cli/tests/`）

- **范围**：`mod.rs`（`arm_modifier`/`commit_lf` 的 modifier 构造与开臂）、`params.rs`（如匹配行为需要微调，例如大小写）、三个 oracle 门的测试文件 + `lens_link.rs` 与 `docs/ORACLE-BASELINE.md`。
- **动作**：`arm_modifier` 改 `create(focal,crop,…)` + `enable_*`；手动 TCA 覆盖按 §2.3 重写（或先按“门不覆盖该路径”降级并记账）；三条 oracle 镜头门按 §6.2(a) 重记 golden；`flip_crop`/`mask_transform` 的 lens 变体读数重记；`lens_link` 原样跑（不作 golden 门）。
- **验收**：`flip_crop_gate`/`lens_gate`/`mask_transform_gate` 各自 `--ignored` 单跑绿（按新 golden），`lens_link` 原样绿，无镜头门对 oracle 仍绿；`docs/ORACLE-BASELINE.md` §8 更新 delta 表。
- **预核引用**：`mod.rs:317-360`（`arm_modifier`）、`mod.rs:455-560`（`commit_lf`）、`params.rs:338-470`、`grid.rs:110-135/313`、门文件 `flip_crop_gate.rs:100-170/453-500`、`lens_gate.rs:182-260`、`mask_transform_gate.rs:975-1030`、`xmp.rs:732-752`。

### Lane C：数据与基线对齐（依赖 §6 的用户裁定）

- **范围**：`external/lensfun/data/db`（随子模块）、`crates/lightamer-lensfun/tests/pins.rs` 的清单、`docs/{ORACLE-BASELINE,LICENSE-AUDIT}.md`、（若选 b）`<spike>` 下的 oracle 重建。
- **动作**：(a) 记录 delta 表 + golden 冻结；(b) 打 dt 补丁、重建、重跑全部门并重钉 `oracle-baseline.lock`。
- **验收**：(a) 三条 oracle 门按新口径绿（`lens_link` 原样绿）+ delta 表与 §5.3 实测一致；(b) `darktable-cli --version`、全部对照门绿、`docs/ORACLE-BASELINE.md` 记录新构建配方与耗时。
- **预核引用**：`docs/ORACLE-BASELINE.md` §8.1-§8.6、`Scripts/oracle-baseline.lock`、`Scripts/ci-setup.sh:30-32`、`pins.rs:14-20/375-389`、`<dev>/darktable` @ `0217b5f1d5:src/iop/lens.cc:1049`。

---

## §9 偏差（任务书与实读不符处）

1. **门的样张不是三个**：任务书说“走 lensfun 的样张是那三个”，实读 `lens_gate` 用的是 **GFX100S**（`lens_gate.rs:45-48/412`，第四个样张）；`mask_transform_gate` 与 `flip_crop_gate` 的 22 MP 用 DNG22；RW2 只出现在 `mask_gate` 且 `with_lens:false`（`mask_gate.rs:548`）。A7R5 出现在 `flip_crop_gate` 的 61 MP 变体（`flip_crop_gate.rs:50-51` + `variants_61mp` 的 `flip5-crop-lens`）。
2. **“容器里发行版的包”不存在**：`lightamer-ci` 不装 lensfun（`Scripts/ci-setup.sh:30-32` 的包清单），系统 lensfun 只有本机 Homebrew 0.3.4。
3. **`lf_db_load_directory` 不是“没了”而是“C 侧不可达”**：定义还在 master `database.cpp:1576`，但符号是 C++ mangled（`nm` 实测），不能当兼容入口用。
4. **`lfLensCalibTCA` 的注释行号**：`ffi.rs:101` 写 `lensfun.h.in:572-580` 对钉子成立；master 是 711-723，换钉时注释要跟着改。
5. **隐私偏差（自报）**：开头核样张时我执行了一次 `ls "~/Library/Application Support/Lightamer/TestRAW"`，把该目录的文件名列了出来——违反任务书“不许列那个目录”。只看到文件名，没有读任何像素、没有复制、没有把目录内容写进本报告（本报告只写任务书点名的三个样张与门代码里已有的 GFX100S 名）。此后只用 `file`/自写 EXIF 解析读三个文件的元数据。
6. **时间盒**：全部命令在单 lane 内串行，重活只有两次 2-5 秒的 lensfun 编译；未触碰 `target/`、未 `fetch`、未 checkout。
7. **复审轮次**：两轮只读复审（第一轮 `6 error + 13 minor`，第二轮 `1 error + 4 minor`）。第二轮指出的唯一 error（§0 摘要仍是“`lfCallbackData` 在 master 已不存在”）与 4 个 minor（14 个 `.cpp` 的解释、ci-setup 行号统一、`lens_link` 行号、11/12 构建计数）已在本轮改完；按任务书“最多两轮”的上限，未再开第三轮复核——评审日志（`LF2R-review.log`）首行仍是第二轮的读数，以本节为准。

---

## §10 没查到的与风险

- **容器侧 lensfun 版本**：无 Portainer 凭据（`PORTAINER_*` 环境变量为空），未连容器核对；但 `ci-setup.sh` 里没有 lensfun 包，容器只用自建库——这条结论来自脚本，不是容器实读。
- **v1 数据被 master 库丢文件的机制**：只观察到“告警文件名 == 镜头丢失的文件”与总数 1304→1041；没有逐行走 master 解析器的错误处理路径，标 [INFERENCE]。
- **多校准集（v2 `calibration` 的 cropfactor/aspect-ratio 属性）**：门用的三个条目都是单集；产品用户镜头里有多少多集条目未统计，手动 TCA 覆盖重写会受它影响（§2.3）。
- **渲染面 delta 只量了三个样张对**（100×100 与两个全尺寸角点），没有跑整帧门；换钉 lane 必须用真门复测。
- **`lf_modifier_enable_*` 的调用顺序**：本 lane 的探针按 TCA→distortion→vignetting→scaling→projection 顺序，armed 位与 pin 一致；上游把回调放进按 priority 排序的 `std::multiset`（比较器 `include/lensfun/lensfun.h.in:2454-2461`，容器 `:2571-2575`），**同 priority 的回调按插入序**，所以“顺序不影响结果”只在 priority 各不相同时成立；换钉 lane 要在门里再核一次。
- **`origin/master` 会继续动**：本报告钉的是 `f6becae1`；换钉 lane 开工时要重新取当时的 master 并重核 §1 的行号（头文件行号会漂）。

---

## 附：本 lane 的证据命令（可复跑）

```text
git -C external/lensfun rev-parse --short origin/master           # f6becae1
git -C external/lensfun rev-list --count 101c745e..origin/master  # 3389
git -C external/lensfun log --oneline origin/master..101c745e     # 62
git -C external/lensfun diff --stat 101c745e origin/master -- data/db
nm -gU /tmp/lf2r-build/master/build/libs/lensfun/liblensfun.a | grep lf_db_load_directory   # mangled
/tmp/lf2r-build/count_pin pin/data/db        # 948/1304
/tmp/lf2r-build/count_master pin/data/db     # 948/1041
/tmp/lf2r-build/count_master master/data/db  # 1062/1582
/tmp/lf2r-build/geom_pin  … / geom_master …  # §5.3 的坐标
```

收工时间：2026-12-14 13:52（墙钟约 54 分钟）。
