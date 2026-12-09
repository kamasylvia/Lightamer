# RA1 — `rust-anything` 接现有对照架探针：实测报告

> 基线 HEAD `7a9f3ca3`；全部实验在 `/tmp/ra1-spike-20261210`（拷贝 `repo/`、`mini/`、`work/`、`target/`、`home/`、`logs/`）里做，仓库与真实家目录零写入（§7）。证据 = 同目录 `RA1-evidence/`，日志原文在临时目录 `logs/`。

## 1. 结论头

1. **能接上，但每个探针都要手工造桥**：`record` / `diff` / `fuzz` / `bench` / `gate` 五件在 mask 与 blend 两个真探针上都跑通（59/59、60/60 逐位；blend bench 2.05x/1.28x），代价 = 手写 byte shim（28–41 行）+ `cc` 包装（38+ 行，bench 还要按探针分支）+ 端口（54–96 行）+ 生成器（14–27 行）。
2. **指针型参数：只认「byte/char 指针 + 紧邻其后的整数长度」**；`const float*`、无长度、可写缓冲大小不在参数里——一律把函数留在 C（`bridge` 直接拒绝，见 Q1）。我们的对照架全是 `float*` → 内置生成器完全不管用。
3. **`--float-tolerance 0` 对 ±0 / 次正规 / 1 ulp 是逐位；NaN 不是**：NaN 只存 `{"$num":"NaN"}`，符号与 payload 丢失，改 NaN 位型 `diff` 不报（Q3）。
4. **`gate` 能用但 C 端口少一条腿**：held-out 明确跳过（“fuzz is only tested for TS/JS napi and Python PyO3”），C 的完成定义 = 录制用例；`bench` 对 C 走自编 C harness，需按探针手改。
5. **建议：两条都留**——`float*` 为主的对照探针走自家路线（现有 `*_oracle.rs` 里加确定性 PRNG 差分 + 同进程 `Instant` 计时，约 100–150 行、无 shim、无全局写入）；天然 byte 缓冲的 C 接口可交给 `rust-anything` 开箱即用。

## 2. 九问逐答

### Q1 内置生成器对指针型参数会不会配对长度？

**只对 byte/char 指针，且长度必须紧邻该指针之后。** 实测三种形态（证据 `RA1-evidence/01-phase1-bridge.txt`、`02-phase1-cases.txt`）：

| C 原型 | `bridge` 结果 | 端口类型 |
|---|---|---|
| `void r2_get(const uint8_t *in, int n, int i)` | 接受 | `fn r2_get(in: &[u8], i: c_int)`，`n` 从 `args` 消失 |
| `void r2_copy(const uint8_t *in, int n, uint8_t *out, int m)` | 接受 | `fn r2_copy(in: &[u8], out: &mut [u8])` |
| `void r2_inplace(uint8_t *buf, int n, int k)` | 接受 | `fn r2_inplace(buf: &mut [u8], k: c_int)` |
| `void ra1_scale(const float *in, float *out, int n, float k)` | **拒绝**：`passes a pointer (\`const float*\`): ownership must be designed` | — |
| `void ra1_scale_bytes(const uint8_t *in, uint8_t *out, int n, float k)` | **拒绝**：`passes a pointer (\`const uint8_t*\`) with no length parameter after it`（`in` 后面是另一个指针） | — |
| `void r2_bytes(const uint8_t *in, int n, uint8_t *out)` | **整单元拒绝（exit 2）**：`writes to a buffer (\`uint8_t*\`) whose size is not a parameter` | — |
| `int oracle_mask_path_pts(const float *nodes, ...)` | **拒绝**：`const float*` → 留 C | — |

`cases.jsonl` 里缓冲区是 **hex 文本**，长度参数从 `args` 省略；可写缓冲用「尺寸整数」占位（确定性输入里 `r2_inplace` 的 `args=[1,7]` = 1 字节零初始化 + k=7；`r2_copy` 的 `args=["aabbccdd",1]` = 输入 hex + 输出尺寸 1；`r2_get` 的 `args=["",-2]` = 空输入 + i=-2，长度 n 已消失）。**缓冲区由驱动分配并零初始化**，调用后整段 hex 记录（`driver_c.py:102-131,183-186`）。带 `float*` 的函数在 record 里根本不出现（留在 C），没有崩溃。

### Q2 `--inputs` 与外部生成器能否完全接管输入？

**能。** 协议（`RA1-evidence/03-phase1-fuzz.txt`、`10-help.txt`）：

- `--inputs file.jsonl`：每行 `{"fn": 名, "args": [...]}`，缓冲区 = hex 或尺寸整数，长度参数省略。未知函数 → exit 2 并列出可用的 exports；坏 hex 不硬失败，存成错误用例（`{"error":"ValueError: non-hexadecimal number found..."}`）；**参数个数不做严格校验**（`["00",1,0]` 对两参函数也接受并返回）。
- `--generator <cmd>`：每轮调用一次；环境变量 `RUST_ANYTHING_SEED`（本轮种子，逐轮 +1）与 `RUST_ANYTHING_CASES`（每轮用例数）；stdout 必须是 `record --inputs` 同款 JSONL；**不校验行数**（`--cases 5` 给 3 行也照收）；坏行 → exit 2（带完整 codec 说明）；生成器非零退出 → exit 2 并带该 exit code；`--time N` 时按轮反复调用（实测 2 秒 220 轮、种子连续）。
- 实测：mask 探针 59 条确定性输入 + 200/轮随机输入全部由我们自己的脚本供给，内置生成器一条没用。

### Q3 `--float-tolerance 0` 是不是按位相等？

**除 NaN 外是按位。** 八个边界返回值录成（`RA1-evidence/02-phase1-cases.txt`）：

```
ra1_negzero   -> {"$num":"-0"}          ra1_poszero -> 0.0
ra1_nan       -> {"$num":"NaN"}          ra1_nan_neg -> {"$num":"NaN"}
ra1_nan_payload -> {"$num":"NaN"}        ra1_subnormal -> 1.401298464324817E-45
ra1_a -> 1.0000001192092896              ra1_b -> 1.000000238418579
```

逐项改端口跑 `diff`（`RA1-evidence/04-phase1-tolerance.txt`，每条单独 build+diff）：

| 端口改动 | diff 结果 |
|---|---|
| `-0.0` → `+0.0` | 32/33，报 `ra1_negzero` 差 |
| `+0.0` → `-0.0` | 32/33，报 |
| `NAN` → `from_bits(0x7fc0_1234)` | **33/33，不报** |
| `0x7fc0_0001` → `0x7fc0_0002` | **33/33，不报** |
| 次正规 `from_bits(1)` → `0.0` | 32/33，报 |
| `ra1_a` → `ra1_b` 的值（~1 ulp） | 32/33，报 |
| `ra1_add1` 结果 XOR 1（1 ulp） | 9/33（add1 的 24 条全差） |
| 同上 + `--float-tolerance 1e-6` | 30/33（21 条只在容差内相等） |
| `ra1_a==ra1_b` + `--float-tolerance 1e-7` | 32/33，**仍报**（1 ulp@1.0 = 1.19e-7 > 1e-7） |
| 同上 + `1e-6` | 33/33 通过 |

结论：±0、次正规、1 ulp 都逐位；NaN 按「NaN == NaN」处理，符号与 payload 不可见。真探针的录制集（去掉 NaN 节点用例后）`diff` 显示 `comparison: exact`，mask 59/59、blend 60/60 逐位（含负坐标/±0/1e30 节点）。

**附带发现（负面，必须单列）**：mask 探针第一次 200 条随机 fuzz 命中 **1 条 NaN 节点输入**，C 端返回 `0`（不 fit），Rust 端口 **SIGABRT**（`logs/2-fuzz.log`：`50/51 fresh cases match … got {"error":"crash: SIGABRT"}`，证据 `07`）。不是接线问题：产品 `path_points` 的 dynbuf 对负偏移有断言（`lightamer-blend/src/path.rs:111`），C 上游 TU 以 `NDEBUG` 编（不查），NaN 几何走到负偏移时 Rust 直接 panic，`extern "C"` 边界 abort。去掉 NaN 用例后同 seed 200/200（`2-fuzz-clean.log`）；`record`/`diff` 的 59 条也是去掉 NaN 后的集合。这正是「随机输入差分」该抓、而固定 golden 抓不到的东西。

### Q4 录下的用例是不是真的调用了原函数？

**是。** 三条独立证据（`RA1-evidence/06-phase2-diff.txt`）：

1. `record` 在端口还是 `unimplemented!` 时就成功产出了 `cases.jsonl`（mask 60 条）——没有原函数不可能。
2. 生成的 `original.so` 由 `cc -shared -fPIC -O1 -w -o … -I<root> <unit> -lm` 编出（`cc` 拦截实测）；用 `uv run python3` 直接 ctypes 调该 `.so`，三条样例的 `points_out` / `border_out` hex 与 `cases.jsonl` **逐字节相同**（`counts=40,0` / `40,40`，首点 `2880.0,1920.0` 非零几何）。
3. 录下的输出与**我方产品 Rust** 在同一批输入上 `diff` 逐位相等（59/59），而现网 `*_oracle.rs` 已保证 C==Rust；三方吻合，排除了占位/空值。

### Q5 它怎么编「原函数」？能不能用我们编好的静态库？每个探针多少手工？

- 编译命令固定：`cc -shared -fPIC -O1 -w -o <crate>/.rust-anything/original.so -I<ROOT> <unit> -lm`（记录/回放/模糊共用）。**没有 `build.rs` 钩子，不能加 include、不能链静态库**；`cc` 由 `PATH` 解析（我们拦截到）。
- `record` 的“original sources”一步会把**单元所在目录的所有 `.c`** 一起编（该目录 44 个 `.c` + `stubs/stubs.c`，共 45；`bench` 同样），所以在异构对照架目录里必然撞 `lcms2.h` / rawspeed 符号——必须用 `cc` 包装把真编译换成“只编本探针需要的那几个 TU”。
- 我们的三个候选都因 `float*` 被拒 → 只能走计划 (c) byte 视图：

| 探针 | shim | 端口 | 生成器 | cc 包装 | 合计 |
|---|---|---|---|---|---|
| mask path（最复杂） | 41 行 | 96 行 | 27 行 | 38 行 | ~200 行 |
| blend rgb（简单） | 28 行 | 54 行 | 14 行 | 同上 | ~96 行 |
| estimate_exp | — | — | — | — | 卡在 TU 依赖（见 §7） |

- 另一个法则：**`int*` 多元素输出表达不出来**。mask 的 C 入口用一个 `int counts[2]` 出两个计数，桥只当“一个标量指针”（`Option<&mut c_int>`）→ 第二个计数丢失；只能把 shim 拆成两个 `int*` 出口。（旁证：`probe_mask_path_pts` 本身是两遍调用，桥绕开后只测单遍。）

### Q6 `bench` 两侧怎么计时、什么 profile、噪声多大、与我们口径差多少？

（`RA1-evidence/08-phase2-bench.txt`）

- **阶段一（Python 驱动）**：`driver_c.py:276-300`，`time.perf_counter()` 循环整批用例直到 `--min-ms`，`ns/次` 含 ctypes 与缓冲拷贝。`mini` 的 `ra1_add1` 两次 = 1.908 / 1.159 ns，**同命令两次差 39%**（1 条用例的函数，噪声全在 FFI）。
- **阶段二（C 端口）**：`bench` 实际生成 `bench.c`，用 `clock_gettime(CLOCK_MONOTONIC)` 直接调 C 与 Rust dylib，**不是 ctypes**。mask 两轮（`--min-ms 50`，59 用例）：
  - 原函数 1.006 ms/用例，Rust 1.192 ms → 0.84x
  - 原函数 0.976 ms，Rust 1.222 ms → 0.80x
  - 编的是 Rust `--release`（`lto = true`）；C 侧被我们的包装钉成 `-O2 -ffp-contract=off -fno-fast-math`（工具原本 `-O1`）。
- **blend 探针同口径**（`--min-ms 50`，60 用例）：原函数 142.8→Rust 69.6 ns（2.05x）与 84.2→65.8 ns（1.28x）；两次差 ~40%，与阶段一同样的 FFI/byte 转换噪声。
- **我们口径**（同进程、同 57 条输入、`Instant` 取 3 轮最大、`bench_rs`）：`probe_mask_path_pts` 2.39–2.63 ms/用例 vs `path_points` 1.28–1.42 ms → Rust 约 2x 快。**差异来源**：`probe_*` 是两遍协商（先量后分配再跑），工具 bench 的单遍 shim 才是同工作量；把两遍的 C 与单遍的 Rust 并列会夸大 Rust。工具的 0.8x 与自家的 2x 不可直接相加，报告两套数并标注口径。

### Q7 它往哪里写文件？能不能保证一个字节不落进仓库？真实家目录有没有新增？

（`RA1-evidence/09-writes-home-git.txt`）

- **会往 `ROOT` 里写**：`ROOT/rust/audit.jsonl`（每次 gate/record 追加，实测 8 行，含 `"unit"`、`"cases"`、`"gate"`、`"commit"`）。用它时 `ROOT` 绝不能是真仓库；我们用拷贝根。
- 其余全在 `$SCRATCH`：`work/*/target`（cargo 用 `CARGO_TARGET_DIR` 编，工具随后把 dylib **复制回** `<crate>/target/release` 并在输出里报该路径——`target-probe` 实测 96 MB 构建产物 + 复制件，见 `RA1-evidence/12`）、`$SCRATCH/target`（我的 cargo）、`home/Library/Caches/com.apple.python/**.pyc`（驱动用系统 python 产生的 pyc，落在假 HOME）。临时目录总计 645 MB（上限 12 GB 未触）。
- **真实家目录前后逐行相同**：`ls -la ~/.config ~/.local/state ~/.cache` + `ls -d ~/.rust-anything ~/.config/rust-anything ~/.cache/rust-anything` 两份 `diff` 为空（`09` 存两份原文与 diff）。仓库 `git status --porcelain | sort`：开工基线 381 行（02:45），收工 384 行，**差异恰好是本 lane 三件产物**（`RA1-REPORT.md`、`RA1-evidence/`、`RA1-review.log`），无其它新增（`09` 存两份原文与 diff）。

### Q8 结果能不能机读？能不能当门？

- 退出码（实测 `RA1-evidence/12`）：`record` 0 / 2（坏输入）；`diff` 0=全等 / 1=有差（1 ulp 端口实测）；`fuzz` 0=全等 / 2=生成器坏行或非零退出；`bench` 0；`gate` 0=通过、1=失败。
- 机读：`diff --json` 给 `{total,passed,failed,missing,mismatches[]}`；`bench --json` 给 `[{fn,cases,original_ns,rust_ns,speedup}]`；`fuzz --json` 同类；`gate --json-events`（未试）。
- **当门可以，但 C 端只有录制用例**：`gate` 明确打印 `held-out skipped: fuzz is only tested for TS/JS napi and Python PyO3 ports, and this one is C`——即“随机新输入”这条腿对我们是空的；且 gate 会跑 `cargo deny advisories`（本次离线通过，未见下载）。

### Q9 接一个探针的全程工作量；对照自家路线

- 实测 mask（复杂）：起环境/拷贝 ~10 min，第一段最小 C 回路 ~25 min，真探针接线（shim/端口/包装/生成器/纠编译）~55 min，fuzz/gate/bench/写证 ~25 min（按 `logs/` 文件 mtime 粗估，非秒表）；**净手工 ~200 行 + 1 个 `cc` 包装脚本**。
- blend（简单）：桥+端口+生成器 ~20 min，~96 行，`cc` 包装复用。
- **自家路线**（按现有 `path_oracle.rs` / `blend_oracle.rs` 的结构估，不实现）：一个确定性 PRNG（仓里已有 `splitmix32`/`xoshiro128plus`）+ 生成 200 条覆盖边界的输入 + 调 `probe_*` 与产品函数逐位比 + `Instant` 计时，约 **100–150 行**，零 shim、零外部进程、零全局写入，且直接测产品函数而不是 byte 包装。

## 3. 证据摘录（命令 → 关键输出；全文见 `RA1-evidence/`）

### 3.1 第一段：最小 C 原仓

```
rust-anything analyze $SCRATCH/mini            exit 0  (1 unit, "Pointers and manual memory x6")
rust-anything bridge  $SCRATCH/mini ra1.c --out …/work/mini
  -> 9 个标量进入 crate；ra1_scale / ra1_scale_bytes / ra1_gather 全部留在 C
rust-anything record … --count 50 --float-tolerance 0   -> 33 cases
rust-anything build  …                          -> libra1_rs.dylib
rust-anything diff   …                          -> comparison: exact / 33/33
rust-anything fuzz   … --cases 200 --seed 2     -> "No fresh cases"（内置生成器只在小域里打转）
rust-anything fuzz   … --generator gen.sh       -> 3/3 fresh match；gen 被调用 1 次：seed=7 cases=5
rust-anything bench  … --min-ms 50 --json       -> add1 1.908/1.159 ns（两次）
rust-anything gate   …                          -> Gate passed（20 项，held-out 对 C skipped）
```

### 3.2 第二段：真对照架

```
bridge $SCRATCH/repo crates/lightamer-oracle/csrc/mask_path_tu.c
  -> error: every export … must stay in C (const float*: ownership must be designed)
# 写 41 行 byte shim，再 bridge：
bridge $SCRATCH/repo crates/lightamer-oracle/csrc/ra1_shim.c --out …/work/mask
  -> fn ra1_mask_path_pts_bytes(nodes: &[u8], nb, iw, ih, cx, cy, wb,
                                points_out: &mut [u8], border_out: &mut [u8],
                                points_count_out: Option<&mut c_int>,
                                border_count_out: Option<&mut c_int>) -> c_int
record … --count 0 --inputs 59 条确定性输入   -> 59 cases
diff   …                                      -> exact 59/59
diff   （端口 points_out[0]^=1）               -> 52/59，报 7 条
diff   （改回）                                -> 59/59
fuzz   … --cases 200 --generator gen_mask.py   -> 200/200
gate   …                                      -> Gate passed（fmt/clippy/test/unsafe/…/held-out skipped）
bench  … --min-ms 50 --json                    -> 0.84x / 0.80x（两轮）
```

blend 探针：`bridge` → `record` 60 条 → `diff` 60/60 → `fuzz` 184/184 → `gate` passed（`RA1-evidence/11-phase2-blend.txt`）。第一次 `record` 失败在“original sources”整目录编译的 `lcms2.h`，补 `-I/opt/homebrew/include` 后通过。

## 4. 生成的 crate 长什么样

（全文 `RA1-evidence/01-phase1-bridge.txt`、`05-phase2-setup.txt`）

- `Cargo.toml`：`crate-type = ["cdylib","staticlib","rlib"]`、`edition 2024`、`[profile.release] lto = true`、`lints.clippy all = warn`。
- `src/lib.rs`：`#[unsafe(no_mangle)] extern "C"` 导出原名；**全部 `unsafe` 集中在生成文件**，`src/port.rs` 带 `#![forbid(unsafe_code)]`，端口拿到 `&[u8]` / `&mut [u8]` / `Option<&mut c_int>`。
- `rust-anything.json`：`root`/`unit`/`language`/`crate_name`/`exports[]`（含 `prototype` 与每个参数的 `ts_type`，`len:N` 指向第 N 个参数）/`js_only[]`（留在 C 的函数 + 原文理由）。
- `cases.jsonl`：`{"fn","args","ok":{…}}` 或 `{"fn","args","error":…}`；缓冲 hex；`recorded-from.json` 存指纹与容差；`.rust-anything/` 存 `original.so`、`driver_c.py`、签名、录制中间态。
- 原函数编译：`cc -shared -fPIC -O1 -w -o original.so -I<ROOT> <unit> -lm`；Rust 侧 `#[unsafe(no_mangle)] extern "C"`，回放经 `driver_c.py`（ctypes）加载两侧 `.so`。

## 5. 还没法确定、只能再 spike 才能回答的

1. **bench 的 C 端能否免手写 harness**：我们靠硬编码 `bench.c` 的替换才跑通；通用做法（把探针目录隔离 + 只留必要 TU）未验证。
2. **`gate` 的 held-out 是否会随版本放开 C**：5.2.0 明确跳过；升级后需重测。
3. **`--json-events` / `map`（不带 `--write`）/ `record --from-tests --sandbox`** 未跑；C 的 `--sandbox` 是否可用未测。
4. **多元素 `int*`/`float*` 输出**（非 byte 视图）是否有别的桥法：未在文档里找到；本轮以拆参规避。
5. **`refresh`** 未跑（改了 `port.rs` 签名后重生成绑定是否需要它、会不会覆盖手写端口）——本轮的端口是桥后手写，未触发 `refresh`。

## 6. 偏差（本文/技能说 X，实际 Y）

1. **本文 §1.2 说 `record`/`diff`/`bench` 经 Python ctypes**：阶段一正确；**阶段二的 `bench` 实际编译 `bench.c` 直接调 C+Rust**（`clock_gettime`），不走 ctypes。`diff`/`record` 仍走 `driver_c.py`。
2. **本文 §1.1b 猜「byte/char 指针 + 紧随长度」**：证实，但补充两条边界——长度前面隔着另一个指针就失效；可写缓冲的尺寸不是参数时整个单元拒绝。
3. **`--float-tolerance 0` 的“按位”**：对 ±0/次正规/1 ulp 成立；对 NaN 不成立（符号/payload 不记录）。
4. **“`build` 在改文件后一定重编”**：不成立。把 `port.rs` 用 `mv` 恢复（同秒 mtime）后 `build` 复用了旧 dylib，`diff` 假失败；`touch port.rs` 后才重编。改端口后必须 `touch` 或确保 mtime 前进。
5. **“`CARGO_TARGET_DIR` 对工具自己的 `build` 不生效”**：**错**。实测把 `CARGO_TARGET_DIR` 指到空目录后，cargo 产物（96 MB）落在那；工具随后把 dylib 复制回 `<crate>/target/release` 并在输出里报复制件路径——看起来像忽略，实际是复制（`RA1-evidence/12`）。
6. **“`record` 只编单元文件”**：不成立。`record` 的“original sources”一步把单元所在目录的 **44 个 `.c` 加 `stubs/stubs.c`（共 45）** 全编；异构对照架目录必须 `cc` 包装兜底。
7. **gate 的 held-out**：对 C 端口跳过（原文理由见 Q8），不是“随机新输入 + 留出用例”双保险。
8. **技能 vs 本仓**：`ohmyrust` 的 `init`/`gate`/`clean` 与“新增 lint/依赖”一律未用（本仓口径优先）；`rust-best-practices` 的“一测一断言/thiserror”未套用（技能建议 X，本仓 Y，按 Y）。
9. **开工拷贝**：`git archive` 未含 `external/lensfun` 子模块，门 0 的 `cargo build -p lightamer-oracle` 起初失败；把仓库里现成的 `external/lensfun`（`du` = 7.3 MB，只读）复制进拷贝后才过。已在报告记录，未改仓库。
10. **漏报的负面结果（已补）**：mask 第一次 200 条 fuzz 有 1 条 NaN 节点输入让 Rust 端口 SIGABRT（C 返回 0）。这是「随机输入差分」的唯一真发现，已写入 Q3 与 `07`。

## 7. 没做的与原因

- **候选 1 `oracle_estimate_exp`**：bridge 拒绝 `float*` 后可写 byte shim，但 `rgbcurve_tu.c` 依赖 `CurveDataSample` / `dt_ioppr_get_pipe_work_profile_info` 等一长串 TU；为了 15 分钟的收益不值得继续拉整棵依赖树。结论按“同一 `float*` 拒绝 + byte 视图可行”类推，未实证到 `diff`。
- **候选手工链的“零手写”形态**：`cc` 包装是临时目录里的 hack，不是产品方案；未尝试把探针目录隔离成单文件（§5 第 1 条）。
- **`bench` 对 blend 探针**：已补做（2.05x/1.28x，`08`）；做法是把 `cc` 包装的 bench 分支再按探针名分叉一次。
- **`gate --json-events` / `map --check` / `record --from-tests` / `--sandbox`**：未跑（不在“能不能接上”的关键路径）。
- **自审**：见 §9。

## 8. 验收清单

- [x] 第 0 道门：拷贝内 `CI=1 cargo build -p lightamer-oracle --locked` 通过（补 `external/lensfun` 后；原文 `RA1-evidence/00` 末段 `logs/0-gate0.log`）。
- [x] 第一段 `analyze`→`bridge`→`record`→`build`→`diff`→`fuzz`→`bench`→`gate` 全跑（`RA1-evidence/01..04`）。
- [x] Q1 指针长度：byte 缓冲配长度、`float*` 拒绝、无长度/无尺寸拒绝（`01`、`02`）。
- [x] Q3 按位：±0/次正规/1 ulp 报，NaN 位型不报；容差方向（`04`）。
- [x] Q2 `--inputs` + `--generator` 协议、坏行/坏退出码（`03`）。
- [x] 第二段至少一个探针走到 `diff`：mask 59/59、blend 60/60（`06`、`11`）。
- [x] 反向对照：端口 1 ulp 改动 `diff` 报错（mask `06`；blend 未做逐位反向，靠 mask 同机制）。
- [x] `fuzz` 外接生成器 200/200；`--keep` 追加 5 条（`07`）。
- [x] `bench` 两轮（mask + blend）+ 同进程自家口径（`08`）。
- [x] `gate` 通过（mask、blend；held-out skipped 已记录）。
- [x] 写入面：`ROOT/rust/audit.jsonl`；家目录前后逐行相同；仓库收工相对基线只多本 lane 三件产物（`09`）。
- [x] 开工/收工各跑一次 `git status --porcelain | sort`：384 vs 381，差异仅本 lane 三件产物（`RA1-REPORT.md` / `RA1-evidence/` / `RA1-review.log`）。
- [x] 自审：独立只读 omp 已写 `RA1-review.log`（`FAIL / 6 error + 9 minor`），逐条处置见 §9。

## 9. 自审

独立只读 omp（不跑 cargo、不跑 rust-anything）对报告 + 13 份证据 + 临时目录做了核对，结论 **`FAIL / 6 error + 9 minor`**（原文 `RA1-review.log`，未改一字）。六个 error 的处置：

1. **§1「五件×两个探针」与 §7「blend bench 未做」自相矛盾** → 补跑 blend bench（2.05x/1.28x），§1/§6/§7 同批改正。
2. **Q3 的 NaN 坐标句与 `07` 的 50/51 冲突（漏报 SIGABRT）** → Q3 新增「附带发现」，§6 增第 10 条，证据 `07` 补 `diff --json` 的 `crash: SIGABRT` 原文。
3. **Q6 自家口径 2.86 ms 无证据** → 改为 2.39–2.63 ms / Rust 1.28–1.42 ms（只引 `08` 的原始行）。
4. **§6.5 CARGO_TARGET_DIR 结论未实测且方向错** → 重写：cargo 确实用它（96 MB），工具把 dylib 复制回 crate target；`12` 存实测。
5. **§7「收工 git status 逐行相同」不成立** → 改为「基线 381 → 收工 384，差异恰为本 lane 三件产物」，`09` 存两份原文与 diff。
6. **门 0 通过无证据** → 重跑 `CI=1 cargo build -p lightamer-oracle --locked` 存 `logs/0-gate0.log`，写入 `00`。

minor 处置：Q1 示例换成确定性输入里的真值（`02` 补原文）；Q4 的 ctypes 复现补脚本输出（`06`）；`05` 的行数由 `wc` 重算；lensfun 7.3 MB；Q8 退出码补实测表（`12`）；`mini/cases.jsonl` 重新录回 33 条；Q9 工时标注为按 `logs/` mtime 粗估。评审自身未改文件，本报告之外无其它产物。

## 10. 临时目录

`/tmp/ra1-spike-20261210`（645 MB，留塔台复核后删）：`repo/`（HEAD 拷贝 + 两个 shim）、`mini/`（最小 C 与生成器）、`work/mask`、`work/blend`、`work/mini*`（生成的 crate）、`target/`、`home/`（假家目录）、`logs/`（全部命令原文）、`bench_rs/`（同进程计时）。

## 11 塔台收割注（2026-12-10 03:30）

- 塔台在临时目录里复跑两条：`bridge` 对 `mask_path_tu.c` 的拒绝原文一致（exit 2）；`diff` 在 mask 探针 `comparison: exact` **64/64**（录 59 条，`fuzz --keep` 又留 5 条），在 blend 探针 60/60。
- 证据 `09` 入库前由塔台脱敏：原 957 行里的家目录清单与 `git status` 全文不进仓库，只留行数与比对结果。Q7 与 §8 里「`09` 存两份原文」的说法以本注为准。
- NaN 节点输入的崩溃不是可达的产品缺陷：设置写入器（`crates/lightamer-history/src/settings.rs:514`，`MaskSpec::has_non_finite`）与 XMP 解析（`apps/lightamer-cli/src/xmp.rs:1781`）都拒绝非有限值，到不了 `path_points`；那里的断言是照上游写的（上游 TU 以 `NDEBUG` 编时同处是越界访问）。差分生成器的输入域要与入口校验对齐。
- 真实家目录复核：lane 运行期间 `~/.cargo`、`~/.config`、`~/.cache`、`~/.local`、`~/.rust-anything` 没有被改动的文件。临时目录复核后由塔台删除。
