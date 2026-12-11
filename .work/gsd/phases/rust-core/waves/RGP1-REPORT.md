# RGP1 报告：三个原生构建脚本的 Linux 分支

- 时间盒：派出 2026-12-11 07:11:50（首条 `date`），收尾 07:34:48，墙钟 23 分钟。
- 基线 `9809b213` → 提交 `aea609e1`（单提交，三个 build.rs；先 `d1d8350d`，按复核 minor-1 改注释后 amend 成 `aea609e1`）。
- 提交：`fix(rust-core): build the native deps on Linux too`，尾注 `refs #32`。
- 复核：第一轮 `PASS / 0 error + 1 minor`（注释），修复后终审 `PASS / 0 error + 0 minor`，正本 = `waves/RGP1-review.log`（两节都在里面）。

## ① 偏差

**行号**：任务书给的行号逐条命中 `9809b213` 实际内容（decode `37-38/45-47/75/78-83/115-120/122/140`、lensfun `70-72/82-85/111/113`、oracle `534/538/550/555/571/588/599`）。无偏差。

**设计调整（三处，均有理由）**：

1. 平台判别写成小函数 `fn is_macos() -> bool`（decode、lensfun 各一份，三处调用），oracle 只在一个函数里用，写成局部 `let macos`。build script 是独立 crate，跨脚本不能共享；不为三行代码新建 crate 或抽公共模块。
2. 链接行保持**原顺序**的做法是逐条 `if macos { println!(…) }` 包住 search 行，而不是把三条 search 归组到三个 `-l` 之前。理由：任务书要求 macOS 的 `cargo:` 行含顺序不变，归组会改变输出顺序（`rustc-link-search` 与 `-l` 的相互次序对链接器解析有影响）。只有 `omp`/`gomp` 与 `c++`/`stdc++` 用 `if/else` 二选一，这两处顺序天然不变。
3. **验证口径调整**（关键）：`cargo -vv` 里三个 crate 的构建脚本并发执行，跨 crate 行序每次不同，直接 `diff` 会出假差异。因此按 crate 分组做「有序 diff」（组内顺序 = 脚本自身输出顺序），并剔除 cmake 自身计时行（`-- Configuring done (0.7s)`）与 cc 的编译器探测行（`detect_compiler_family.c` 的临时文件名每次随机）。过滤脚本在 `/tmp/tower-rgp1-20261211/filter2.sh`，口径写在文件头；复核实例另用一套更宽的过滤做交叉校验，两套口径下没有一条差异落在 `cargo:` 行、cmake `-D…`、或编译命令上。
4. `--shell-escape` 无关；`CC_ENABLE_DEBUG_OUTPUT=1` 实测有效：decode 的 shim 编译、ar 序列、oracle 的 44 条 C 编译命令都在日志里（第 ③ 节读数）。

**技能偏差**：

- `ohmyrust`：只取知识 + 只读 `audit`（三个 crate 各跑一次，经分发器）。读数：decode 15 error / 3 warning、lensfun 34 / 8、oracle 115 / 55，全部是既有的 `expect`（`PROD_UNWRAP`）与 `src` / `tests` 里的旧项——三个 build.rs 顶部本就有 `#![allow(clippy::expect_used, clippy::panic)]`（build script 的失败通道就是 panic/expect），属「技能只认紧挨的 `reason=`/`SAFETY:`」的口径不匹配；**没有一条落在本次新增分支上**。`gate` / `init` / `clean` / `doctor` 一律未跑（本仓口径：全套只认 `CI=1 Scripts/rust-test.sh`，`clean` 走 `Scripts/rust-target-gc.sh`）。
- `rust-best-practices`：「一个测试一个断言」「thiserror」不适用（build script 没有测试位置、本仓错误类型手写）。其余按其惯用法：`&str` 参数、无多余 clone、注释只写为什么。
- `ponytail`：最小完整改动——不加环境变量开关、不加平台判断 crate、不引依赖、不改 lint/格式化配置；三份 `is_macos` 重复两行而非抽公共件。

## ② 改动

### `crates/lightamer-decode/build.rs`

| 项 | macOS 分支（= 旧值） | 非 Apple 分支（新值） |
|---|---|---|
| cmake | `CMAKE_OSX_ARCHITECTURES=arm64`、`CMAKE_OSX_DEPLOYMENT_TARGET=27.0` | 不发 |
| cmake | `CMAKE_PREFIX_PATH=/opt/homebrew`、`OpenMP_ROOT=/opt/homebrew/opt/libomp`、`.cxxflag("-I/opt/homebrew/opt/libomp/include")` | 不发（CMake 自己用 GCC 的 `-fopenmp`） |
| `rs-oracle` c++ | `-I /opt/homebrew/opt/libomp/include` | 不发 |
| `rs-oracle` link | `-L…/pugixml/lib -lpugixml`、`-L…/libjpeg-turbo/lib -ljpeg`、`-L…/libomp/lib -lomp` | `-lpugixml -ljpeg -lgomp`（三个 `-L` 全去） |
| `cargo:` | 三条 Homebrew `rustc-link-search`、`dylib=pugixml`、`dylib=jpeg`、`dylib=omp`、`z`、`c++`（原顺序） | 三条 search 不发；`dylib=pugixml`、`dylib=jpeg`、`dylib=gomp`、`z`、`stdc++` |
| shim cc | `.include("/opt/homebrew/opt/libomp/include")` | 不加 |
| 不变 | rawspeed 的 search + `static=rawspeed`、`-lz` 两边一致；`cameras.xml` 拷贝与 `rerun-if-changed` 未动 |

### `crates/lightamer-lensfun/build.rs`

| 项 | macOS（旧值） | 非 Apple（新值） |
|---|---|---|
| cmake | `CMAKE_OSX_ARCHITECTURES`、`CMAKE_OSX_DEPLOYMENT_TARGET`、`CMAKE_PREFIX_PATH=/opt/homebrew` | 不发 |
| env | `PKG_CONFIG_PATH=/opt/homebrew/lib/pkgconfig:/opt/homebrew/opt/glib/lib/pkgconfig` | 不设（系统 pkg-config 默认路径有 glib） |
| `cargo:` | `rustc-link-search=native=/opt/homebrew/opt/glib/lib`、`dylib=glib-2.0`、`c++` | search 不发；`dylib=glib-2.0`、`stdc++` |
| 不变 | `CMAKE_POLICY_VERSION_MINIMUM=3.5`、`BUILD_*`/`PYTHON=""` defines、static lensfun search + `static=lensfun`、`cargo:include=`、`rerun-if-changed` | 同 |

### `crates/lightamer-oracle/build.rs`

| 项 | macOS（旧值） | 非 Apple（新值） |
|---|---|---|
| `cargo:` glib | `rustc-link-search=native=/opt/homebrew/opt/glib/lib` | 不发 |
| C 标准（glue 与 verbatim 两份） | `.std("c11")` | `.std("gnu11")`（glibc 严格 ISO 模式藏 `pthread_rwlock_t`/`posix_memalign`；上游 CMake 默认就是 GNU 扩展） |
| includes（两份 C + 一份 C++） | `upstream`、`stubs`、`csrc`、`/opt/homebrew/opt/lcms2/include`（C++ 再追加 `lf_include`） | 前三个不变，`/opt/homebrew/opt/lcms2/include` 不发（C++ 仍追加 `lf_include`） |
| `cargo:` lcms2 | `rustc-link-search=native=/opt/homebrew/opt/lcms2/lib`、`dylib=lcms2` | search 不发；`dylib=lcms2` 保留 |
| 不变 | `dylib=glib-2.0`、static lensfun 的 search + `static=lensfun`、`opt_level(2)`、`-ffp-contract=off`、`-fno-fast-math`、`-ftrivial-auto-var-init=zero`、verbatim 的 `-w`/`NDEBUG`、C++ 的 `std("c++17")`/`-w` | 同 |

平台判别：decode `build.rs:36-40`、lensfun `build.rs:34-38` 的 `is_macos()`，oracle `build.rs:504-506` 的 `let macos`——三处都只读 `CARGO_CFG_TARGET_OS`，三个文件 `grep -rn 'cfg!(target_os'` 零命中。

## ③ 本机验证

**资源线**：起跑 07:11:50 读数 loadavg `5.26 4.80 5.17`、（Pages free 6016 + inactive 344308 + speculative 991）× 16384 = **5.36 GiB** → 两条线都关；07:15 复读 loadavg `2.38`、可用 **4.53 GiB** → 内存线仍关。按任务书「定向 check / fmt / clippy / rustdoc 照跑、全套不跑」，只跑了定向项。

**基线与改后**（两条命令完全相同，仅改前多一次 `touch`）：

```
CI=1 CC_ENABLE_DEBUG_OUTPUT=1 cargo check -p lightamer-decode -p lightamer-lensfun -p lightamer-oracle -vv
```

| 轮 | 日志 | 行数 | 退出码 | 用时 |
|---|---|---|---|---|
| 改前（`9809b213` 内容，`touch` 三个 build.rs 强跑） | `mac-before.log` | 1512 | 0 | 68.7s |
| 改后（`aea609e1` 内容） | `mac-after.log` | 1509 | 0 | 31.5s |

**滤出与 diff**（按 crate 分组，有序）：

| crate | 改前行 | 改后行 | `diff` 退出码 | hunk |
|---|---|---|---|---|
| lightamer-decode | 102 | 102 | 0 | 0 |
| lightamer-lensfun | 111 | 111 | 1 | 1 |
| lightamer-oracle | 686 | 686 | 0 | 0 |

全量（不分 crate）滤出后两份各 899 行；该口径下另有一批差异，全部是跨 crate 并发造成的行序与 cmake 计时（`(0.7s)`）、cc 探测临时文件名，故以分组口径为准。

唯一那条差异：cmake install 状态 `-- Up-to-date: …/out/lib/liblensfun.a` → `-- Installing: …/out/lib/liblensfun.a`。判定为**构建目录自身状态翻转，不是改动引起**，三条证据：

1. 没有重编：`target/debug/build/lightamer-lensfun/e97789a3f7caca15/out/build/libs/lensfun/CMakeFiles/lensfun.dir/*.o` 全部仍是 `2026-12-07 07:54`；构建副本 `out/build/libs/lensfun/liblensfun.a` 也是 `2026-12-07 07:54:51`、163768 字节。
2. 对照实验：07:23 把 `lensfun/build.rs` 临时换回 `9809b213` 版本重跑（`lensfun-old-rerun.log`）与 HEAD 版重跑（`lensfun-new-rerun.log`）**都打印 `Installing`**，两份按同口径滤出后逐行相同；换回的文件与 HEAD 文件 `diff -q` 相同。
3. 装出来的库内容未变：`out/lib/liblensfun.a` 逐成员 `ar p` 比对 14/14 字节一致（整档 md5 不同只因 ar 头里的 mtime/uid 被重写）。

**macOS 侧关键读数抽检**（改后日志）：decode 10 条 `running:` 行，含 shim 的 `"c++" … "-std=c++20" "-I" … "-I" "/opt/homebrew/opt/libomp/include" … "-DRS_CAMERAS_XML_DEFAULT=…"` 与 `ar cqD/cq/s` 序列；oracle 63 条 `running:` 行，其中 `"-std=c11"` 出现 **44** 次、`gnu11` **0** 次、lcms2 头目录 `-I "/opt/homebrew/opt/lcms2/include"` 出现 **47** 次；两份 cmake configure 命令行（含 11 个 `-D…` 与 `-DCMAKE_CXX_FLAGS= -I/opt/homebrew/opt/libomp/include …`）逐字节相同。

**`rs-oracle` 实参表**（脚本自起子进程，任何日志都不打印；旧 = `git show 9809b213:crates/lightamer-decode/build.rs` 的 `compile_oracle`，新 = 改后 macOS 分支）：

| # | 旧 | 新（macOS） |
|---|---|---|
| 1-2 | `-std=c++20`、`-O2` | 同 |
| 3-8 | `-I` ×3 + `librawspeed`、`external`、`<rs_build>/src` | 同 |
| 9-10 | `-I`、`/opt/homebrew/opt/libomp/include` | 同（`if is_macos()`） |
| 11-12 | `tools/rs-oracle.cpp`、`<rs_lib>` | 同 |
| 13-18 | `-L…/pugixml/lib`、`-lpugixml`、`-L…/libjpeg-turbo/lib`、`-ljpeg`、`-L…/libomp/lib`、`-lomp` | 同（非 Apple 臂折成 `-lpugixml -ljpeg -lgomp`） |
| 19-21 | `-lz`、`-o`、`<OUT_DIR>/rs-oracle` | 同 |

**门**（均在最后一次编辑之后跑）：

| 门 | 命令 | 结果 |
|---|---|---|
| fmt | `CI=1 cargo fmt --all --check` | 0（先 `cargo fmt --all` 格式化过三个文件） |
| clippy | `CARGO_INCREMENTAL=0 cargo clippy -p lightamer-decode -p lightamer-lensfun -p lightamer-oracle --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented`（`Scripts/rust-test.sh:17` 那条的定向版） | 0（57.98s） |
| rustdoc | `CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p <crate> --no-deps --locked` ×3 | 0 / 0 / 0 |
| 定向 check | `CI=1 cargo check -p lightamer-decode -p lightamer-lensfun -p lightamer-oracle --locked --all-targets` | 0（两次：改后 07:17、注释修复后 07:29） |

**提交面**：`git show --name-only --format= aea609e1` 恰好三个 build.rs；`git diff --cached` 空；`git status --porcelain --untracked-files=no` 空。范围外零触达：`Cargo.toml` / `Cargo.lock` / `.cargo/config.toml` / `csrc/**` / `stubs/**` / `upstream/**` / `tools/**` / `src/**` 一律未动（`git show --stat` 只列三个文件）。

## ④ Linux 未验 + 塔台代跑时可能撞上的地方（推断）

**Linux 未验，塔台代跑**。本机没有 Linux 目标，本轮只做了静态对照。以下是凭源码的推断，全部**未验**：

1. **`cargo check` 不链接**：容器里那条 `cargo check` 根本不会验证 `-lstdc++`、`-lgomp`、`-lpugixml`、`-ljpeg`、`-lz` 与 `-o rs-oracle` 的编译/链接是否成立（`rs-oracle` 是 build script 起的外部进程，`cargo check` 也只是编译它——这一点倒是会验到）。要验链接语义，塔台需要 `cargo build -p lightamer-decode`（或 `cargo test --no-run -p lightamer-decode`），否则本批第 3 个失败点只被「编过」而非「链过」。
2. **oracle 的 C TU 在 x86_64 上会走到本机从未编过的分支**：macOS arm64 上 darktable 源码走 NEON/通用臂；x86_64 上可能启用 SSE2/AVX2 的 `#if` 分支与 `__attribute__((target(...)))` 代码，本机从没编过（`-w` 只压 warning，压不住 error）。这是最可能的下一处编译失败。
3. **`-ftrivial-auto-var-init=zero`**：GCC 12 起支持，容器是 GCC 15.2，推断可用；若容器实际用 clang 则同样支持。
4. **OpenMP**：`libgomp` 在 GCC 的私有目录，用 `cc`/`c++`（即 gcc/g++）时驱动自己找得到；若容器把 `CC`/`CXX` 指到 clang，`-lgomp` 是否可链就另说（不在本批范围）。
5. **lcms2 版本差**：macOS 侧是 Homebrew 2.19，Ubuntu 26.04 的系统 lcms2 版本不同。`cmsWhitePointFromTemp` 若在末位有差异，`lightamer-oracle` 的逐位门在 Linux 上会失败——这不是构建脚本的错，但会让远程门「编过、测不过」。
6. **glib / pugixml / libjpeg / zlib 头文件**：塔台已确认运行时库在位；编译期头文件（`*-dev` 包）是否齐全未验，`lensfun` 的 CMake 已过（说明 glib 的开发文件在），`lcms2.h` 与 `pugixml.hpp` 的头文件是否在容器里**未验**（`pkg-config --cflags` 能找到 glib 不等于 lcms2 头存在）。
7. **`rpath`/`soname`**：macOS 走绝对 install name；Linux 走系统路径，`libgomp.so` 有 SONAME、`libstdc++.so.6` 在默认路径——推断不需要额外 rpath。

## ⑤ 遗留

- **全套未跑**（任务书明确：改构建脚本会让全部 crate 重编，塔台收割时跑一次）。
- **Linux 实编未验**：本报告第 ④ 节全是推断。
- **注释里仍有裸 `cfg!` 字样**（`Not a cfg! test …`）：终审指出这是上一轮处方原文、本轮验收口径 `cfg!(target_os` 已零命中；若将来机检改成裸 `cfg!` 会误报这三行，届时换词。
- **Homebrew 前缀仍写死在 macOS 分支**：按任务书，Intel Mac、自定前缀、Linux 上的 clang 都不在本批范围，未做环境变量化。
- `Installing:` 状态行会随构建目录状态反复出现；若嫌它污染今后的人工 diff，可在过滤口径里把它与 `Up-to-date:` 一并归为安装状态行。
- 本报告与 `waves/RGP1-review.log` 均为未跟踪文件，未纳入提交（提交只装三个 build.rs）。
