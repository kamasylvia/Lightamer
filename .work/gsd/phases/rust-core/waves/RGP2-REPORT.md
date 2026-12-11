# RGP2 报告：对照架 shim 头的 x86_64 兼容

- 基线：`aea609e1`；本批提交：`85a25058`（未 push）
- 时间盒：`date` 起止 = `Fri Dec 11 07:57:21 CST 2026` / `Fri Dec 11 08:03 CST 2026`，实际约 6 分钟，30 分钟盒内
- 只动一个文件：`crates/lightamer-oracle/stubs/dt_shim.h`（+12 行）
- 自审：`PASS / 0 error + 2 minor`（`.work/gsd/phases/rust-core/waves/RGP2-review.log`）；两条 minor 已回注：before 耗时改 cargo 自报 25.13s、rc 取证口径注明（见 §③ 表后一句）。

## ① 偏差

1. **设计照原样落地，无替代写法**：本机 clang 对 `#define _Thread_local thread_local` 没有报 `-Wkeyword-macro`（`after.log` 里 `_Thread_local` 零命中、`^warning:` 零行），因此没有走自定义宏的例外路径；四行 `_Thread_local` 声明原样保留。
2. **本机资源线读数**（任务书 §1.5 口径）：
   - 起跑：loadavg 1 分钟 = `2.61`（< 5，过）；可用内存 = (12126 + 364816 + 1213) × 16384 / 2³⁰ = **5.77 GiB**（< 6，**未开**）。
   - 收尾：loadavg = `2.22`；可用内存 = (15939 + 372240 + 1072) × 16384 / 2³⁰ = **5.94 GiB**（仍 < 6）。
   - 处理：任务书 §1.5 明写「定向测试与 fmt / clippy / rustdoc 照跑；全套无论线开线关都不跑」，故定向门照跑、全套未跑；全程一次只跑一个重活。风险：内存线未开期间跑了定向 `cargo check/test/clippy`（单 crate，峰值有限，无异常）。
3. 仓库里塔台的未跟踪文件（含 `waves/RGP2-prompt.md`）一个没碰，未 `git clean`、未删非自建文件。

## ② 改动

提交 `85a25058`：`crates/lightamer-oracle/stubs/dt_shim.h`，插入在 include 块内、`#include <stdarg.h>`（:19）之后、`// --- glib vocabulary`（:32）之前。逐字如下（:21-30）：

```c
// x86_64 takes the SSE arm of upstream/vector_ops.inc (math.h:506-536); the
// pinned darktable gets the intrinsics from common/sse.h:19-21.
#ifdef __SSE__
#include <xmmintrin.h>
#endif
// C++ before C++23 has no `_Thread_local` keyword (clang accepts it as an
// extension, GCC does not); the three C++ TUs include this header.
#if defined(__cplusplus) && __cplusplus < 202302L && !defined(_Thread_local)
#define _Thread_local thread_local
#endif
```

配套空行两处（:20、:31）。其余字节零改动：`git diff aea609e1..HEAD --stat` = 1 file changed, 12 insertions(+)。

语义核对：
- `__SSE__` 在 arm64 macOS 未定义 → 第一段预处理为空，本机行为不变；x86_64 上 `upstream/vector_ops.inc` 的 SSE 臂拿到 `__m128` / `_mm_min_ps` / `_mm_max_ps`。
- C++ TU（`crop_tu.cpp`、`boxmean_tu.cpp`、`lens_tu.cpp`）的 `_Thread_local` 展开为同义的 `thread_local`；C 源不定义 `__cplusplus`，展开为空，`stubs/stubs.c` 四处定义仍是真关键字，声明/定义一致。

## ③ 本机验证

| 项 | 结果 |
|---|---|
| `cargo:warning=` 行数 before.log | **0**（rc=0，cargo 自报 25.13s） |
| `cargo:warning=` 行数 after.log | **0**（rc=0，17.70s） |
| `CI=1 cargo check -p lightamer-oracle --all-targets --locked` | rc=0 |
| `CI=1 cargo test -p lightamer-oracle --locked` | rc=0；**46 passed / 0 failed / 1 ignored**（29 + 1 + 16 + 0，`lens_oracle` 1 ignored） |
| `CI=1 cargo test -p lightamer-iop-geom --test crop_oracle --test lens_oracle --locked` | rc=0；**29 passed / 0 failed / 0 ignored**（7 + 22） |
| clippy 定向（`rust-test.sh` 同款六条 `-D`，`CARGO_INCREMENTAL=0 -j6`） | rc=0（25.02s） |
| rustdoc（`CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-oracle --no-deps --locked`） | rc=0 |
| `CI=1 cargo fmt --all --check` | rc=0 |
| `tools/extract.sh --pincheck` | `PINCHECK OK: all dt fragments at 0217b5f1d5`，rc=0 |

两份日志：`/tmp/tower-rgp2-20261211/before.log`、`after.log`（告警行数相等，均为 0；本批未引入新告警）。rc 取自 shell 包裹命令的 `echo $?`（cargo 日志本身不落 rc）；命令原文与 §3 清单一致，日志含 `Finished` 行可佐证。

## ④ Linux

**未验（Linux 实编：塔台代跑）**。本机只证明 arm64 macOS 侧编译/链接/行为不变。

## ⑤ 遗留

1. 无新增遗留。Linux 侧 `lightamer-oracle` 全量构建由塔台在容器复跑确认（本批修法在容器副本上已由塔台实测 rc=0）。
2. **观察（不修）**：塔台在容器里看到 GCC 对 glue 报两条 enum / integer 不匹配告警（`csrc/chain.c:15x` 对 `dt_shim.h:1168`、`:1170` 的 `colorin_input_colorspace` / `colorin_output_colorspace` 声明）。本机 clang 两份 `-vv` 日志里 **`^warning:` 0 行、无任何 `colorin_*_colorspace` 告警**——clang 侧不复现；按「不修」处理。
3. 本批无新测试（验收 = 告警数不变 + 定向门照过 + Linux 实编 rc=0）。
