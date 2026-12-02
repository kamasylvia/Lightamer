# UP2-a 报告：换钉至 darktable 0217b5f1d5 + rawspeed b94b92bf6

日期：2026-12-02。lane：UP2-a（omp 执行）。基线：`a70fe0b2`。
结论：**完成**。对照架 164 行清单全部换钉并 `--check`/`--pincheck` 通过；`external/rawspeed`
升到 `b94b92bf65996b7364b1f62950578fefea1fd299` 且 `ColorFilterArray.cpp` blob 未变；Rust 四处
像素改动完成；六模块对照门与六模块链门全部 `max_abs=0`、`bitwise=1.0`；全套构建/测试/lint/
文档/演示绿。

## §1 盘点：14 个上游文件的 blob 与片段行范围（旧钉 679d594f5d → 新钉 0217b5f1d5）

旧/新 blob 取 `git rev-parse 679d594f5d:<path>` / `0217b5f1d5:<path>`；行范围用提交的 `.inc`
在新文件里逐段比对得到（不一致时以源码为准）。未列出的上游文件 blob 不变，只换 `rev`。

| # | 文件 | 旧 blob | 新 blob | 片段：旧范围 → 新范围 |
|---|---|---|---|---|
| 1 | `src/common/math.h` | `ff243dc6` | `dea92cbe` | `temperature_isnormal` 114-117→117-120；`temperature_feqf` 127-132→130-135；`highlights_math` 314-322→339-347；`highlights_segmath` 80,127-132,135-138,406-423,425-438→83,130-135,138-141,432-438,440-453（`dt_fast_hypotf` 收成单 `sqrtf` 腿；`scharr_gradient` 改 `sqrt(gx*gx+gy*gy)`）；`demosaic_math` 127-145→130-135,137-141,143-150（`mixf` 早退 + `fmaf`）；`vector_ops` 491-521,723-783→506-536,738-798；新增 `mixf` 143-150 |
| 2 | `src/common/darktable.h` | `03c428c2` | `ddd30bdd` | `highlights_alloc` 613-678→605-670；`highlights_hash` 838-839,841-851→830-831,833-843；`highlights_thread` 811-818,829-836,860-869,879-883,899-900→803-810,821-828,852-861,871-875,891-892；`demosaic_rcddefs` 285-287,318-322→285-287（`DT_FMA` 删）；`demosaic_alloc` 644-648,654-659→636-640,646-651；`copy_pixel` 915-919→907-911 |
| 3 | `src/common/box_filters.cc` | `a3fb57b5` | `eb0864d9` | 删文件内 fast-math pragma：`highlights_boxmean_tpl` 19-25,32-42,47-131,183-386→19-20,28-38,43-127,179-382；`highlights_boxmean` 602-631→598-627 |
| 4 | `src/common/fast_guided_filter.h` | `1419acd6` | `dfc7a0a8` | `highlights_bilinear` 92-151→91-150（`MIN_FLOAT` 改 `0x1p-16f`，值相同） |
| 5 | `src/common/colorspaces.h` | `3c265cc1` | `fe8c98fa` | `temperature_d65` 37-40→43-46（+6 行 lcms2 兼容宏） |
| 6 | `src/common/colorspaces_inline_conversions.h` | `60a9c8fc` | `450cfcf9` | +19 行（`lab_f_m_sse2` 精确 `cbrtf` 臂）：`colorspaces_apply` 121-206→140-225；`colorspaces_prophoto` 439-470→458-489；`colorspaces_labprofile` 583-610→602-629；`colorspaces_xy` 245-269→264-288；`colorspaces_hsv` 613-755→632-774。ARM64 不走 SSE2，像素零变化（门已证） |
| 7 | `src/common/iop_profile.c` | `2d56f158` | `0d6639e4` | 删 GCC optimize pragma（-17 行）：`iopprofile_statics` 37-70→38-53；`iopprofile_unbounded` 328-361→311-344；`iopprofile_init` 449-595→432-578；`iopprofile_list` 596-700→579-683；`iopprofile_workpipe` 745-771→728-754 |
| 8 | `src/common/iop_profile.h` | `6ddfb9c0` | `bcbb22ad` | `iopprofile_inline` 327-405（行号不变，`extrapolate_lut` 改 `mixf`） |
| 9 | `src/iop/colorin.c` | `adbf178c` | `4946acf0` | `colorin_tonecurve` 795-842（行号不变，`lerp_lut`/`_lerp_lut` 改 `mixf`）；其余 7 片段行号不变、换 blob |
| 10 | `src/iop/demosaicing/rcd.c` | `6ab796c4` | `fea2566a` | 删头尾 pragma（-26 行）：`demosaic_rcd` 63-422→47-396 |
| 11 | `src/iop/demosaicing/capture.c` | `1a104d85` | `47b744f1` | 删头尾 pragma（-5 行）：`demosaic_variance` 49-77→44-72 |
| 12 | `src/iop/hlreconstruct/laplacian.c` | `fec9f2bf` | `0b104a59` | CPU `_remosaic_and_replace` 改 `mixf`（-1 行）：`highlights_laplacian` 1-692→1-691（OpenCL 尾段删除不在片段内） |
| 13 | `src/iop/temperature.c` | `f99d70da` | `9f94d78d` | 纯 GUI 改动（≥1446 行；1757 起 -3 行）：10 个片段行号全不变，换 blob |
| 14 | `src/develop/pixelpipe_hb.c` | `ee2e1eab` | `ed901b83` | 改动在 ≥2739 行：`piece_cfa` 1682-1697 字节与行号不变，换 blob |

顺序夹具：`src/common/iop_order.c` 两钉之间零改动（`git diff --stat` 未列入），
`crates/lightamer-registry/fixtures/dt-order-679d594f5d.json` 内容与文件名不动，
`cargo xtask check-order-sync` 通过（97 模块）。

rawspeed：旧 `0c16fee7772594e98897bded01fc31bc3409b4cb` → 新
`b94b92bf65996b7364b1f62950578fefea1fd299`。`ColorFilterArray.cpp` 新旧 blob 都是
`f349c81a96650bb187ecc4bdd2e0e30034fcff8d`（零 diff）；rawspeed diff 只有
`.github/workflows/docs.yml`、`data/cameras.xml`（+193/−165）、`data/cameras.xsd`、
`src/librawspeed/decoders/ArwDecoder.cpp`（4 行）。

## §2 对照架重抽与 TU 变化

- `tools/extract.sh`：`NEW_PIN=0217b5f1d5`；162→164 行（highlights 与 colorin 清单各加一行
  `mixf.inc`，同一文件、同一 blob）；所有 dt 行换 rev，14 个 blob 与上表行范围同步；rs 行换
  `b94b92bf65996b7364b1f62950578fefea1fd299`。总行数守卫改 164。
- `build.rs`：`UPSTREAM_SOURCES` 加 `upstream/mixf.inc`。
- TU：`highlights_tu.c`（`highlights_math.inc` 之后）、`colorin_tu.c`（`iopprofile_inline.inc`
  之前）、`iop_profile_tu.c`（同位置）各 include 一次 `mixf.inc`；`iop_profile_tu.c` 头注改成
  「上游 0217b5f1d5 已删 optimize pragma，oracle 的 `-ffp-contract=off -fno-fast-math` 直接生效」。
  `demosaic_tu.c` 不改（`demosaic_math.inc` 自带新的 `mixf`）。四个 TU 各自只定义一次，无重复符号。
- 去 pragma 的片段：`demosaic_rcd.inc`、`highlights_boxmean_tpl.inc`、`iopprofile_statics.inc`
  头尾 pragma 随上游删除；`demosaic_rcddefs.inc` 只剩 `DT_RCD_TILESIZE`。
- `upstream/MANIFEST.md`、`README.md`（Re-pinning 节）同步；README 记录 UP1-a..UP1-c → UP2-a
  的单钉状态。

重抽命令（六模块各一遍）：

```sh
export LIGHTAMER_DT_REF=/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master
crates/lightamer-oracle/tools/extract.sh <rawprepare|hotpixels|temperature|highlights|demosaic|colorin>
```

随后六个 `--check` 全 `OK`（逐文件行见 §6）：

```
OK: <每个片段>
```

`--pins`：

```
fragments by version:
  dt|0217b5f1d5: 163
  rs|b94b92bf65996b7364b1f62950578fefea1fd299: 1
fragments by module and version:
  colorin|dt|0217b5f1d5: 44
  demosaic|dt|0217b5f1d5: 23
  highlights|dt|0217b5f1d5: 42
  hotpixels|dt|0217b5f1d5: 12
  rawprepare|dt|0217b5f1d5: 14
  rawprepare|rs|b94b92bf65996b7364b1f62950578fefea1fd299: 1
  temperature|dt|0217b5f1d5: 28
```

`--pincheck`：`PINCHECK OK: all dt fragments at 0217b5f1d5`。

## §3 rawspeed 升版与重编证据

```sh
git -C external/rawspeed fetch origin b94b92bf65996b7364b1f62950578fefea1fd299
git -C external/rawspeed checkout b94b92bf65996b7364b1f62950578fefea1fd299
git -C external/rawspeed rev-parse HEAD
# b94b92bf65996b7364b1f62950578fefea1fd299
git rev-parse 0c16fee77:src/librawspeed/metadata/ColorFilterArray.cpp
# f349c81a96650bb187ecc4bdd2e0e30034fcff8d
git rev-parse b94b92bf6:src/librawspeed/metadata/ColorFilterArray.cpp
# f349c81a96650bb187ecc4bdd2e0e30034fcff8d   ← 零 diff
```

强制重编：`cargo clean -p lightamer-decode`（Removed 12423 files, 1.6GiB）+ `touch
crates/lightamer-decode/build.rs`，然后 workspace 全量构建。新 `OUT_DIR =
target/debug/build/lightamer-decode/5bf50a4a8975e41f/out`：

```
sha256 OUT_DIR/cameras.xml        ed2c24f0d4ba4504e54dcd06246f94f1f5e330cf9a62ce29cb943c7628f2f86b
sha256 external/rawspeed/data/cameras.xml  ed2c24f0…8f2f86b   （相同）
OUT_DIR/rs-oracle                 967592 bytes, 2026-12-02 18:45 重新生成
```

`lightamer-decode` 测试（8 个 test 目标）：19+3+7+3+11+20+1+9 = **73 passed / 0 failed**
（含 `rs-oracle` 对照与三张 CC0 样张；doc-tests 0）。

## §4 Rust 四处像素改动与门限结果

1. `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs::mixf`：
   `if a == 0.0 { x } else if a == 1.0 { y } else { a.mul_add(y - x, x) }`，锚 `math.h:143-150`；
   模块文档去掉 `DT_FMA`，改记 `common/darktable.h:286` 只留 `DT_RCD_TILESIZE`。
2. `crates/lightamer-iop-display/src/modules/highlights/segments.rs::scharr_gradient`：
   `let sum = gx * gx + gy * gy; f64::from(sum).sqrt() as f32`（先 f32 求和再提升，与 C
   `sqrt(gx * gx + gy * gy)` 的 float→double 提升、结果回落 float 一致），锚 `math.h:440-453`；
   `#[expect(clippy::cast_possible_truncation)]` 已在位。
3. `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs::remosaic_and_replace`：
   `*slot = mixf(entry, rebuilt, opacity)`（x=entry、y=rebuilt、a=opacity），本地 `mixf` 同 1。
4. `crates/lightamer-color/src/profile.rs::extrapolate_lut`：`mixf(l1, l2, f)`；colorin 的
   `apply_tone_curves` 经它同时对齐 `colorin.c` 两处 `lerp_lut`/`_lerp_lut` 与
   `iop_profile.h:extrapolate_lut`。

单测（新增 3 条）：`rcd.rs`、`laplacian.rs` 的 `mixf_endpoints_are_exact`（`a=0` 返回 x、
`a=1` 返回 y，逐位 `assert_eq!`）；`profile.rs` 的
`extrapolate_lut_is_exact_at_both_endpoints`（`v=0`→首元素、`v=1`→末元素逐位相等）。
`#[expect(clippy::float_cmp)]` 标在 `mixf`（端点比较就是上游语义）。

门限结果（全部 `-- --nocapture`）：见 §5；无一处需要放宽容差。

## §5 六模块与六模块链对照数字

| 门 | 测试数 | 统计行 | `max_abs` 非零行 | `bitwise` |
|---|---|---|---|---|
| rawprepare + hotpixels（同一次 cargo test 两条测试目标） | 12 + 10 | 38 | 0 | 全 1.0 |
| temperature + colorin（同一次 cargo test 两条测试目标） | 6 + 15 | 26 | 0 | 全 1.0 |
| demosaic（RCD 63 门） | 12 | 59 | 0 | 全 1.0 |
| highlights（clip/lch/inpaint/opposed/segmentation/laplacian） | 14 | 2506 | 0 | 全 1.0（1024/1024） |
| 五模块链 `demosaic_chain_oracle` | 2 | 116（四组链合计） | 0 | 262144/262144 等全满 |
| 六模块链 `colorin_chain_oracle` | 1 | 同上 | 0 | 同上 |
| `highlights_chain_laplacian` | 1 | 同上 | 0 | 同上 |
| `highlights_chain_oracle` | 2 | 同上 | 0 | 同上 |

`max_abs` 行数按日志里 `max_abs=` 计；raw 2 条、color 1 条“非零”是测试名与统计行交错打印的假象
（实际 `max_abs=0.000e0`），已逐行核对。去 pragma 后没有任何点从逐位相等退化——ARM64 上
`-ffp-contract=off -fno-fast-math` 与上游 per-target 严格编译身份一致。

## §6 验收清单与输出

（此处按任务书顺序逐条记录；命令与关键输出见下。过程日志 `UP2a-*.log` 为一次性运行记录，
未提交、收尾删除；提交内只有本报告与 `UP2a-review.log`。）

1. `git -C external/rawspeed rev-parse HEAD` = `b94b92bf65996b7364b1f62950578fefea1fd299`；
   gitlink 由 `git diff --cached` 记录（见 §3）。
2. `cargo build --workspace --all-targets --locked -j6` → exit 0（6m04s）。
3. `cargo test --workspace --locked --no-fail-fast -j6` → exit 0，**984 passed / 0 failed / 12 ignored**
   （B5-1 基线 981 + 本波新增 3：`rcd.rs::mixf_endpoints_are_exact`、
   `laplacian.rs::mixf_endpoints_are_exact`、`profile.rs::extrapolate_lut_is_exact_at_both_endpoints`）。
   复审后重跑（`UP2a-final-test.log`）：984 passed / 0 failed / 12 ignored，exit 0。
4. 六条 no-crash lint（`CARGO_INCREMENTAL=0`，`-D warnings -D clippy::perf
   -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used
   -D clippy::panic -D clippy::todo -D clippy::unimplemented`）→ exit 0（3m16s），`^error` 0 行。
   中途曾因 `clippy::float_cmp` 在两处新 `mixf` 上报错，按上游语义加 `#[expect]` 后重跑全绿。
5. `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` → exit 0（4m48s），
   `^warning` 0 行。
6. `cargo fmt --all --check` → exit 0。
7. `cargo xtask layers` → `OK: 30 crates, no layering violations.`；
   `cargo xtask check-order-sync` → `OK (97 modules, fixture dt-order-679d594f5d.json)`；
   `cargo xtask check-no-iop-names` → `OK (97 names, 4 roots clean)`；
   `cargo deny check` → exit 0，`advisories ok, bans ok, licenses ok, sources ok`。
8. 五个演示脚本全 exit 0（session/history/render/decode/stream；session 的
   `already open` 行是第 6 步“double open refused”负断言，脚本 `demo: ALL GREEN`）。
9. 六模块 `--check` 全 `OK`；`--pins` 只显示 `dt|0217b5f1d5` 与 `rs|b94b92bf…`；
   `--pincheck` = `PINCHECK OK`（输出见 §2）。
10. 六模块对照与链门：§5。
11. `git show --name-only HEAD` 路径边界、`Cargo.lock` 零改动：见 §8/提交注记。

## §7 复审

独立 `omp -p --auto-approve --thinking max` 只读自审（任务书不入提交，日志
`UP2a-review.log`，首行 `FAIL / 1 error + 8 minor`）。逐条处置：

- **error（已修）**：`MANIFEST.md` 18 行仍是旧 blob——内容未变但文件 blob 变了的片段
  （`piece_cfa` 1 行、`temperature_*` 10 行、`colorin_*` 7 行）。已全部换成新 blob
  （`ed901b83` / `9f94d78d` / `4946acf0`），重扫 156 行零 stale。
- **minor（已修）**：`dt_shim.h` 6 处行号锚（`dt_hash_t` 832、`dt_print_pipe` 557-558、
  `dt_unreachable_codepath` 990、`dt_dump_pfm` 582-587、`dt_alloc_aligned` 605、
  `g_file_test` `iop_profile.c:486`；顺带 `dt_free_align` 667-668、`colorspaces.h` CYGM
  610-622）；`lab.rs` D50 锚 163；`laplacian.rs` 内 `fast_guided_filter.h:92-150`；
  `profile.rs` `_ioppr_generate_profile_info` 472-577；`crates/README.md` 改为
  「164 行清单（156 个 .inc）」；`NOTICE` B4-1 清单去掉 `DT_FMA`；本报告「两条」改「三条」。
- 91 个未实现桩仍写旧基线（任务书禁改）已记入 §8。
- 复审后按退出顺序重跑：build exit 0（2m49s）；test **984/0/12** exit 0；clippy exit 0
  （`^error` 0）；doc exit 0（`^warning` 0）；fmt 0；三个 xtask 0；deny 0；五个演示全 0；
  `--check` 164 个片段全 OK、`--pincheck` OK。
- 重跑期间观察到一次全套偶发：`UP2a-rerun-test.log` 的 colorin 六模块链 `brightest` tile
  `in_tol=0.999691`（max_abs 5.72e-2），同一测试隔离重跑 3 次全逐位，随后两次全套
  （`UP2a-final-test.log` 等）也全逐位；期间提交面只有注释/文档改动。记入 §8 风险，未改门限。

## §8 未做与风险

- **未做**：自建新钉 `darktable-cli`（UP2-b）；`Scripts/oracle-baseline.lock`、
  `Scripts/oracle.lock`、`docs/ORACLE-BASELINE.md` 未动（留给 UP2-b 建完新钉二进制一起更新）；
  colorout/gamma（B5-2）。
- **风险/边界**：
  1. 六模块门是模块级对照架身份；整链门（UP2-b 的新钉二进制）仍需在新二进制上重跑。
  2. `src/common/colorspaces_inline_conversions.h` 的 +19 行只影响 SSE2 路径；ARM64 不走，
     本机门证零变化，x86-64 未在本机验证（阶段 0 只保证 A7R5/macOS ARM64）。
  3. `mixf` 的早退在 oracle 与 Rust 两侧都是新增语义；旧参数数据未变，历史输出若曾落在
     `a` 恰为 0/1 的端点上才会有 1 ulp 差异——本波六个门覆盖的样本无此退化。
  4. 91 个未实现桩（`crates/lightamer-iop-*/src/modules/*/mod.rs` 等）仍写旧基线
     `679d594f5d`；任务书禁止本波改桩，需下一波 `gen-iop-stubs` 重生成才清零。
  5. 一次全套偶发：colorin 六模块链 brightest tile 出现 `in_tol=0.999691`（3 次隔离 + 两次
     全套复跑均逐位）。无法归因到换钉（失败与两次绿轮之间只有注释/文档改动）；按「不放开
     门限」纪律保留原门，若后续复现需按测试隔离/共享状态方向查。
  6. `.work/` 与 `waves/` 下其它未跟踪文件未触碰；`crates/lightamer-oracle/upstream/.mimosa/`
     非本 lane 产物，未纳入提交。
