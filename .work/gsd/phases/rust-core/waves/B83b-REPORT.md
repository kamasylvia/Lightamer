# B8-3b REPORT — oracle defines uninitialized memory as zero

结论头：**PASS** — 红测试转绿（12/12 ×6），全套 `passed=1218 failed=0 ignored=23`，产品零 diff。

## 1. 改动清单（相对 `63b55ee7`，14 tracked + 2 untracked）

| 文件 | 动作 |
|---|---|
| `crates/lightamer-oracle/build.rs` | R1：三处 `cc::Build` 加 `-ftrivial-auto-var-init=zero`（各带 why 注释）；R4：338-341 陈旧注释改写；片段清单删 `highlights_aligned.inc` |
| `crates/lightamer-oracle/stubs/stubs.c` | R2：加 `dt_alloc_aligned`（round→posix_memalign→memset 零→返回）+ `dt_round_size`（上游同算式）；顶补 `#include "highlights_simd.inc"` 取 `DT_CACHELINE_BYTES` |
| `crates/lightamer-oracle/stubs/dt_shim.h:842-850` | R2：两声明保留，注释改「由桩提供，清零」 |
| `crates/lightamer-oracle/upstream/highlights_aligned.inc` | R2：删除（29 行） |
| `crates/lightamer-oracle/csrc/highlights_tu.c` | R2：删 `#include "highlights_aligned.inc"` 一行 |
| `crates/lightamer-oracle/tools/extract.sh` | R2：删清单行，守卫 297→296 |
| `crates/lightamer-oracle/upstream/MANIFEST.md` | R2：删表格行；exposure 节复用句改述 stub |
| `crates/lightamer-oracle/csrc/gaussian_tu.c`、 `csrc/cacorrectrgb_tu.c` | 链接注释 `highlights TU`→`stubs.c`（偏差 4） |
| `crates/lightamer-oracle/README.md` | 行为表加分配器行；新节「Uninitialized memory reads as zero」；新节「B8-3b additions」（297→296 记此处，B8-3 的 `:379` 历史行不动） |
| `crates/lightamer-oracle/tests/alloc_oracle.rs` | R6 新文件：单测 `stub_allocator_zeroes_aligns_and_rounds`（extern 直接调 + `#[link]`，见偏差 3） |
| `crates/lightamer-oracle/tests/lens_oracle.rs` | R7：派生参数加 `--include-ignored` 一处 |
| `crates/lightamer-iop-raw/tests/demosaic_oracle.rs` | R5：红测试上加 5 行注释（纯注释 diff） |
| `Scripts/rust-test.sh` | R3：`--no-fail-fast` + 汇总 `passed=N failed=M ignored=K` |
| `docs/ORACLE-BASELINE.md` §8 | 加第 6 条（塔台核对数，无绝对路径） |

## 2. 红 → 绿证据（原文）

动手前（`cargo test -p lightamer-iop-raw --test demosaic_oracle`）：

```text
---- patternless_rcd_runs_on_zero_filters stdout ----
rcd-nocfa/64: mean_abs=6.036e-4 max_abs=8.010e-3 in_tol=0.906860 bitwise=0.906860

thread 'patternless_rcd_runs_on_zero_filters' (22818026) panicked at crates/lightamer-iop-raw/tests/demosaic_oracle.rs:292:5:
rcd-nocfa/64: mean_abs 0.0006035906726538087 over gate

test result: FAILED. 11 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.99s
```

改完后同一命令连跑五遍 + `-- --test-threads=1` 一遍：

```text
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.91s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.66s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.66s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.72s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.66s
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.00s
```

## 3. 全套校验（命令与结果）

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=73% swap=?M disk=?GB)`（开工前）。
- `cargo build --workspace --all-targets --locked` → `^warning|^error` 计数 0，`Finished` 0 警告 0 错误。
- 链接对照架的 7 包 ×2 遍（默认线程 + `--test-threads=1`）：`lightamer-iop-color/-display/-geom/-raw`、`lightamer-raster`、`lightamer-testkit`、`lightamer-oracle`——全部 `ok`，零 `FAILED`/panic；serial 轮 `test result: ok` 行数 6/10/6/6/5/16/4（= 各包二进制数，全对）。
- `Scripts/rust-test.sh` → `rust-test: tests total passed=1218 failed=0 ignored=23`（fmt+clippy 先过，`set -e` 下能到汇总行即二者 OK；1218 vs 任务书 1217 见偏差 1）。
- 17 模块 `extract.sh <mod> --check` 全 OK（`rawprepare hotpixels temperature highlights demosaic colorout gamma colorin interpolation finalscale dither overexposed gaussian cacorrect cacorrectrgb exposure lens`）+ `--pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`。
- `cargo test -p lightamer-oracle --test lens_oracle` ×3 → `16 passed; 0 failed; 1 ignored`（ignored = `user_snapshot_differs`，本 lane 未跑）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → exit 0；`cargo xtask layers` → `OK: 31 crates`；`check-order-sync --upstream …/refs/dt-master` → OK (97 modules)；`check-no-iop-names` → OK (97 names)；`cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`。
- 产品零 diff：`git diff --stat` 14 文件除 `demosaic_oracle.rs`（5 行纯注释）与 `docs/ORACLE-BASELINE.md`（§8 一行）外全在 `crates/lightamer-oracle/**` 与 `Scripts/rust-test.sh`；`upstream/*.inc` 现存文件零字节改动（只删 `highlights_aligned.inc`）。
- 演示脚本与 61MP 门：未跑（理由：产品零 diff）。

## 4. 偏差（任务书 vs 实读）

1. **全套数 1218 ≠ 1217**：1216（基线 passed）+ 1（红转绿）+ 1（R6 新测）= 1218；任务书「1216 + 分配器测试」漏算了红测本身回流到 passed。非问题。
2. **红 panic 行是 `:292`**（`assert_gate` 断言处），`:864` 是测试函数行——任务书两处都对得上，只是行号所指不同。
3. **`alloc_oracle.rs` 需 `#[link(name = "lightamer_oracle_glue")]`**：测试二进制不引用 rlib 的任何符号时，rustc 不链接其 native 静态库（实测 link 行零 `-l`），直接 extern 调会 `Undefined symbols`。加 `#[link]` 显式命名 glue 归档（`-L` 由 build.rs 到位），无新 C 入口，约束内。附带：undo 一次误编辑（PUT 行号错位致文件损坏，重写恢复，已核对最终内容）。
4. **两处 TU 头注释顺手改**：`gaussian_tu.c:4-5`、`cacorrectrgb_tu.c:10` 的「links from the highlights TU」随分配器搬家改 `stubs.c`；README 历史节（B6-1 `:230`、B7-1/2/3、`:379`）按任务书一律不动。
5. **`dt_alloc_aligned` 的 `DT_CACHELINE_BYTES`** 取自 `#include "highlights_simd.inc"`（本机 Apple arm64 = 128）；测试断言 `% 64 == 0`（任务书口径，128 对齐蕴含 64 对齐）。
6. **第 17 个模块名是 `interpolation`**（任务书只点名了 highlights 所在模块按其名；`crop` 非模块，试之报 unknown，改用正确名后 17/17 OK）。

## 5. 挂账

无新增。R6/R3 均交付（§5.4 的舍项未触发）。

## 6. 风险

- `user_snapshot_differs` 本 lane 未跑（R7 只走查 + 隔离测仍绿）；塔台收割时自跑。
- `-ftrivial-auto-var-init=zero` 是 clang 扩展：换编译器/版本若不支持会直接报错（fail-loud，非静默退化）。

## 7. 自审处置

自审结论头：`PASS / 0 error + 2 minor`（`.work/gsd/phases/rust-core/waves/B83b-review.log`，进程已完全退出；复审日志原文未动）。

- M1（alloc 对齐断言 64 vs 本机 128）：接受、不改——64 是任务书指定口径，且 128 对齐蕴含 64 对齐，断言恒真（见 §4.5）。
- M2（`rust-test.sh` 失败时 `set -e` 在汇总行前退出）：接受、不改——任务书明定 `set -euo pipefail` 不动且只做两处改动；本批绿跑汇总行已如实打印。失败跑无汇总是沿用旧结构，已记于此供塔台后批裁决。

## 8. 验收清单

- [x] 红先证（FAILED 11+1 原文）后证绿（12/12 ×5 + serial ×1）
- [x] 全套 1218/0/23 + 新汇总行
- [x] 17 模块 --check + --pincheck
- [x] lens_oracle 16/16 ×3（`user_snapshot_differs` 未跑）
- [x] doc/layers/order-sync/no-iop-names/deny 全过
- [x] 产品零 diff（唯一例外 = 红测 5 行注释）
- [x] 自审结论头已读、无 error（见 §7）
- [x] 单提交、`refs #32`、未 push
