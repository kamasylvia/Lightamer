# B14-0bF2 — `blend_cst` 根因修复与 22 MP 混合门实跑

**结论：PASS。** `blend_cst` 写口从硬编码 0（`CS_NONE`）改为模块自己的混合空间
（`exposure` = `RGB_DISPLAY (3)`、`tonecurve` = `LAB (2)`）；`b140b_probe` 两路
`-d pipe` 均报 `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`（无 `BLEND_CS_NONE`），
`blend_gate` 六变体 + 判别四对 + 引擎门全绿（最佳偏移全 `(0,0)`，`mean_lsb ≤ 0.005563`）。
全套 `CI=1 Scripts/rust-test.sh` = **1472 passed / 0 failed / 53 ignored**（与基线同数），
静态门全绿。独立只读自审 `PASS / 0 error + 2 minor`（见「自审处置」）。
基线 HEAD `1804965f`（本地 B14-0b + B14-0bF 未推），远端 `8870150c`。

## 1. 根因与修复

**根因**（上游 `0217b5f1d5` 逐行核过）：

- `_default_blendop_params`（`src/develop/blend.c:41-64`）里的
  `blend_cst = DEVELOP_BLEND_CS_NONE (0)` 只是模板。暗房给模块初始化混合参数走
  `dt_develop_blend_init_blend_parameters`（`blend.c:121-127`），它 memcpy 模板后
  把 `blend_cst` 写成 `dt_develop_blend_default_module_blend_colorspace(module)`
  （`blend.c:66-93`）：Lab 模块（`tonecurve`，`default_colorspace = IOP_CS_LAB`）
  → `DEVELOP_BLEND_CS_LAB (2)`；`workflow=none` 下 display-referred 的 RGB 模块
  （`exposure`）→ `DEVELOP_BLEND_CS_RGB_DISPLAY (3)`（`blend.h:39-46`）。
- `dt_develop_blend_process` 的两个 `switch(blend_csp)`——参数蒙版/不透明度乘
  （`blend.c:1244-1275`）与混合算子（`:1344-1365`）——对 0 都落 `default: break;`：
  既不乘不透明度也不混合，模块 100% 原样放过。
- B14-0b 把 `blend_cst` 写死 0，误读 `-d pipe` 的 `IOP_CS_NONE, BLEND_CS_NONE`
  为「原地无转换」；B14-0bF 实跑 `blend_gate` 首个变体即暴露
  `exposure-0: mean_lsb 7941.84`（dt 侧完全没混合）。

**修复**（只动本波允许的写口与相邻测试/文档）：

| 文件 | 改动 |
|---|---|
| `apps/lightamer-cli/src/xmp.rs` | 新 `BlendColorspace { Lab = 2, RgbDisplay = 3 }`（刻意不暴露 0；`Raw (1)`/`RgbScene (4)` 留后续波次，后者需同步四个 `blendif_boost_factors = -6.64385619f`）；`BlendParams.blend_cst`；`uniform(blend_cst, opacity)`；`encode_le` 偏移 4 写 `(blend_cst as i32)`；单测改为三活字段 + Lab 只移 4..8 + 往返拒 0/非法码 |
| `fixtures/oracle/expected-g11-exposure-blend50.xmp` | 偏移 4 的 4 字节 hex `00000000` → `03000000`，其余逐字节不变 |
| `apps/lightamer-cli/tests/b140b_probe.rs` | 手写 blob 偏移 4 = `3i32`；新增 `-d pipe` 强断言（存在 `blend without form` 行、含 `IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`、stdout 不含 `BLEND_CS_NONE`）；保留 `mask1 == mask17` 像素相等与 prefs 前后逐字节对 |
| `apps/lightamer-cli/tests/blend_gate.rs` | `Stage::Exposure` → `BlendColorspace::RgbDisplay`，`Stage::Tonecurve` → `BlendColorspace::Lab` |
| `docs/ORACLE-BASELINE.md` §18 | `blend_cst` 事实、`-d pipe` 实测读数、B14-0b 历史误读、六档/判别/引擎门实跑结论 |
| `fixtures/oracle/README.md` | 420B 表偏移 4 行（2 = LAB / 3 = RGB_DISPLAY；0 会让基线跳过混合）与 g11 说明 |

g1–g10 golden 与全部既有编码器零字节变化（g11 只差偏移 4 一个 4 字节字）。

## 2. 22 MP 实跑（`b140b_probe` → `blend_gate`，串行）

跑前 `memory_pressure` = 65% / 62%（门 ≥55%），`Scripts/machine-guard.sh` 两次 `GUARD PASS`。

### 2.1 `b140b_probe`（`--ignored --nocapture`，36.34s，1 passed）

`-d pipe` 原始行（两路 `mask_mode` 1 / 17，均为 exposure + 均匀 50）：

```
mask1:     19.5183 blend without form        CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB, BLEND_CS_RGB_DISPLAY
mask1:     19.4764 process                   CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB 675MB
mask17:      5.4833 blend without form        CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB, BLEND_CS_RGB_DISPLAY
mask17:      5.4104 process                   CPU [export]         exposure               2600       (0/0)  5760x3840 sc=1.0000 same; IOP_CS_RGB 675MB
```

- 零 `BLEND_CS_NONE`；两路像素相等（`mask1.samples == mask17.samples`，5760×3840 同尺寸）；
- `defaults export org.darktable` 前后逐字节一致。

### 2.2 `blend_gate`（`--ignored --nocapture --test-threads=1`，151.93s，2 passed）

**六变体**（每档完整 `best` 行，四硬门：16-bit/3ch/同尺寸、`mean_lsb < 1`、
`in_tol > 0.9999`、逐通道均值差 `< 1/255`）：

```
exposure-0   best=(0,0) mean=0.002137 max=1 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[2.657e-9,1.124e-8,7.084e-9]
exposure-50  best=(0,0) mean=0.002527 max=1 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[3.084e-9,1.290e-8,9.020e-9]
exposure-100 best=(0,0) mean=0.002728 max=1 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[3.331e-9,1.544e-8,1.033e-8]
tonecurve-0  best=(0,0) mean=0.002651 max=1 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[1.400e-8,1.756e-8,3.359e-9]
tonecurve-50 best=(0,0) mean=0.004280 max=12 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[2.582e-8,7.118e-9,4.654e-9]
tonecurve-100 best=(0,0) mean=0.005563 max=24 p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[3.364e-8,2.750e-9,1.168e-8]
```

**基线侧判别四对**：

```
disc-exposure-at0-vs-empty      best=(0,0) mean=0.000000 max=0  p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[0.000e0,0.000e0,0.000e0]
disc-exposure-full-vs-noblend   best=(0,0) mean=0.000000 max=0  p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[0.000e0,0.000e0,0.000e0]
disc-tonecurve-at0-vs-empty     best=(0,0) mean=0.001160 max=1  p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[2.285e-8,1.766e-10,9.542e-9]
disc-tonecurve-full-vs-noblend  best=(0,0) mean=0.000416 max=1  p99=0 p95=0 p50=0 in_tol=1.000000000 coverage=1.000000 ch_delta=[5.191e-9,5.151e-9,4.926e-9]
```

**引擎门**：`blend_engine_export_matches_probe` —— `Engine` 导出与探针 PNG
逐字节相同（`engine == probe at 5760x3840`）。

**`print_png_shas`（全部 20 张，单遍确定性记录，重跑对哈希）**：

```
2bbf1ac4c3d828427bada28f4e613ec52d33b1fa72ced2cf11e46b872d094e4c  disc-exposure-at0.png
e99ec1a88c3f744cb1cbee7cbda5d1699478669dff9cb9fba9095970e3f769a2  disc-exposure-empty.png
8527377be257e68b4d0384e9b4bc33f6221589a8e58861ebc29de2c7ad15a1db  disc-exposure-full.png
506b6ebeafe41428c51d0e364d840068727ca7ed11392d4da9a7bea30b9ebb0c  disc-exposure-nobl.png
822803d3970c6efc1f1d78293957eaca6b47446e787009d6351bfb4f22063d0b  disc-tonecurve-at0.png
36edaca1963602fa921596b8ddef0a95ea07983c55700429048154e4ac979633  disc-tonecurve-empty.png
93d79df48f20bc6b9db042628362fab687433512c1f06239d985201229a3cea3  disc-tonecurve-full.png
4927f63eef9b4c2d667958e3a1bea921ac17b4651dde4e86fc081f5fe690976f  disc-tonecurve-nobl.png
1c7aa161f94a747d1c126cc46698b9715fda8bd60f01ef2088bf2f16229b60bd  dt-exposure-0.png
8b17f9d9e629d1254199d456ff71e8669571b63c46ff7aeccd21db1499e77a11  dt-exposure-100.png
b357dce5fb494c462072060c11b5dd0437f84b4b5894b49bc74397b69e90b685  dt-exposure-50.png
321a9174f27cdbf107a4b6db4ca697962b57046f5ed049b8ad1f17b05ebaf8a1  dt-tonecurve-0.png
4bf5eb895d6ad180e63ae1492ec03393b19747d1f786a8e8d65a47a21af1aea6  dt-tonecurve-100.png
d589fa09b3e9a906a2e2f67d97ace73b872c75746814416aa7b4b5fde2df4310  dt-tonecurve-50.png
5ac8de282b8d888b6db26b7ee4f942a7ae9831170fd31356ef4ebfa1dea81fda  ours-exposure-0.png
c4796d3cf16e11dbd88e71e19d7d0d0235f93258f75149ac7d10d24d772020c6  ours-exposure-100.png
feae61530facb90f8b8d67cf15f4194e885278b4e2ea38fa65934124e5bd5b18  ours-exposure-50.png
d01685bc95ab33e252d8fa4cc590b0295e00bc59393a164c5ed2c7340178b864  ours-tonecurve-0.png
c5082282ba2cd3b6ce4b2d24055beb0051712014c7eb9150a9087eb9c4eb5516  ours-tonecurve-100.png
b3469df1a0e53a57f42c75df86b2a0712e643d3370d6375d614a83012c78cef4  ours-tonecurve-50.png
```

每轮 `defaults export org.darktable` 前后逐字节一致；基线运行隔离
（`--configdir/--cachedir/--tmpdir` + 空 `XDG_DATA_HOME`）。

## 3. 全套静态校验（最终代码上）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `Scripts/machine-guard.sh` | `GUARD PASS (heavy=0 free=57%)`（跑 22 MP 门前 65% / 62%） |
| 2 | `CI=1 cargo fmt --all --check` | 0 diff（先 `cargo fmt --all` 落格式） |
| 3 | `CI=1 cargo clippy --workspace --all-targets --locked -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` | 0 warning / 0 error（1m53s） |
| 4 | `CI=1 Scripts/rust-test.sh` | **1472 passed / 0 failed / 53 ignored**；151 `Running`（150 个测试二进制 + `xtask check-oracle-symbols` 一步）+ 30 doc 组 = 180 条 `test result`；零编译警告汇总行（唯一 `warning` 命中是测试名 `cli_session_verify_warning_only_stays_zero`） |
| 5 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | exit 0，31 个 crate 文档生成 |
| 6 | `cargo xtask layers` / `check-order-sync --upstream …/refs/dt-master` / `check-no-iop-names` / `check-ashift-manual` / `check-oracle-symbols` | 全 OK：31 crates 无层级违规 / 97 模块顺序同步 / 97 名 4 根干净 / 13 manual 字段无 auto-crop / 3 archives 459 符号无重复 |
| 7 | `extract.sh blend-params --check` + `blend --check` + `blend --pincheck` | 全绿（`--pincheck` 重写后 `git status` 无 `crates/**` 改动 = 字节未变） |
| 8 | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| 9 | `CI=1 Scripts/rust-budget.sh` | overall PASS（`target/` 18130MB ≤ 20GB；ui 单文件重建 63s ≤180s，标记 advisory UNRELIABLE = swap 9153MB/load1 2.27 环境噪声；cold 两项 SKIP） |

## 4. 自审处置

独立只读 omp 自审（`B140BF2-review.log`）：**PASS / 0 error + 2 minor**。反证对照：
偏移 4 临时改回 `0i32` → 3 条红（`blend_uniform_encodes_defaults_with_three_live_fields`、
`blend_params_round_trip`、`g11_matches_golden_byte_for_byte`），还原后 sha256
`eeb32dd7…` 与 diff sha256 `3b4c527c…` 与实验前同值，复跑 27 绿。

- minor ①「probe 首行匹配未钉模块」→ **接受不修**：该 probe 的 XMP `history_end=1`、
  链上仅 exposure 一个带混合模块，单条命中即 exposure 行；钉模块属未来加第二混合模块
  时的加固，本波不改门。
- minor ②「`b140b_probe.rs` 头注释仍写 `BlendParams` writer 待落地」→ **接受不修**：
  该句是 B14-0b 前既有文案、非本波引入；本波只改偏移值与断言，避免扩大 diff。
  两份 minor 均不阻断，不影响 22 MP 门的语义。

## 5. 验收清单

- [x] `blend_cst` 写 3（exposure）/ 2（tonecurve），0 不可达（类型层面 + 负测）
- [x] g1–g10 golden 零字节变化；g11 仅偏移 4 变 `03000000`
- [x] `b140b_probe`：`IOP_CS_RGB, BLEND_CS_RGB_DISPLAY`、零 `BLEND_CS_NONE`、
      `mask1 == mask17` 像素、prefs 前后逐字节一致
- [x] `blend_gate`：六变体 + 判别四对四硬门全绿（best 全 `(0,0)`，`mean_lsb ≤ 0.005563`）
- [x] 引擎导出 == 探针 PNG 逐字节（22 MP）
- [x] fmt / clippy / rust-test / doc / xtask×5 / oracle extract×3 / deny / budget 全绿
- [x] 独立自审 PASS；无禁改面改动（`crates/**`、`Cargo.toml`、`Cargo.lock`、`Scripts/**` 零变化）

## 6. 未验/风险

- 22 MP 门读数由本 lane 实跑记录，自审按约束未复跑（`docs/ORACLE-BASELINE.md` §18 与其一致）。
- `blend_gate` 判别对 `disc-tonecurve-full-vs-noblend` 的 `max=1` 属 Lab 缩放往返的
  末位舍入（`mean=0.000416`，四硬门内）；未放宽任何阈值。
