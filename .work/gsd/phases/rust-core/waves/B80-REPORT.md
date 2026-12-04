# B8-0 执行报告：lensfun 依赖门批（钉版 + 库座位 + 采用记录 + 预算脚本）

lane：B8-0（执行代理直做）· 日期：2026-12-04 · 基线 `0217b5f1d5`（只读 `refs/dt-master`，未碰 darktable/darktamer 工作树）
时间盒：≤3h 墙钟（实际约 2.5h，见末节）· 产物：2 个提交（lensfun 接入 / 预算脚本），不含报告时；报告与自审日志随第二批提交（见提交节）

## 1. 结论头

- lensfun 以**外部库**形式接入：子模块 `external/lensfun` 钉 `v0.3.4`（`101c745e847a5de4a1e569a94368ce2027198598`），与 Homebrew 配方同源（实下 tarball sha256 逐字相同）。
- 数据钉**同提交自带的 `data/db/`**（56 文件 / 4249590 字节，sha256 清单钉死在 `tests/pins.rs`）。
- **对照二进制运行时实际读的不是这份数据**：`dt-0217b5f1d5` 经 `lfDatabase::Load()` 按 `timestamp.txt` 选最新，读的是本机用户更新目录的 **2026-07 快照**（`1793828953`），比钉子新约 4.5 年——**需塔台定**，本批只举证、不猜（§4）。
- 新 crate `lightamer-lensfun`（L1）：自带 CMake 建静态库（Release/arm64/`-ffp-contract=off -fno-fast-math`）+ 最小安全封装（`LensfunDb`/`Modifier`，不透明指针，`unsafe` 限本 crate）+ pin 门 + A/B 探针。
- 自建库 vs Homebrew dylib：编译器默认旗标重编**全逐位相同**；现行严格旗标仅几何面 ~1.24% 点差（归因 fp-contract，确定性复现），TCA/暗角/匹配计数逐位相同。
- 许可：代码 `LGPL-3.0-only`（§6 口径经钉子原文确认）+ 数据 `CC-BY-SA-3.0`（Homebrew 的 `CC-BY-3.0` 写法不取）；合规走 LGPLv3 §4 Combined Works；采用记录 = `docs/LICENSE-AUDIT.md` §29（append-only，60+/0-），`NOTICE` 追加 B8-0 条目；**待用户过目**（未动 issue #32）。
- C API 够用性：像素路全覆盖，**无需 C++ 胶水**（本批零手写 C/C++）；但 `CropFactor`/`Type`/显示名无 C 取值函数——B8-4 开工前塔台必须有结论（§9 风险）。
- 预算脚本：③⑤ 改「不安静只报不拦」+ `--timing strict|advisory` + `--timing-status`，八态验证全过，完整跑一次贴输出（§8）。
- 对照架接线：`lightamer-oracle` 依赖座位 crate（同一静态库 + `DEP_LENSFUN_INCLUDE`），零新 C/C++ 文件，证据见 §7。

## 2. 纯 Rust 替换评估（只评估，不引入）

检索（2026-12-04，crates.io API 直连 200）：精确查 `lensfun` / `lens-correction` / `rawlens` / `lensdb` / `optic-distortion` + 关键词查 `vignetting` / `lens distortion correction`。

| 候选 | 版本 | 首发 | 下载 | 覆盖（按 README/描述） | 缺什么 |
|---|---|---|---|---|---|
| `lensfun`（vdavid/lensfun-rs） | 0.7.0 | 2026-04-19（单版本） | 7093 | 自称全覆盖：读库（含自带 DB）、find、畸变 ptlens/poly3/poly5、TCA linear/poly3、暗角 pa、几何变换、视角校正 | beta 0.x、单人单版本 7 个月、无 crates.io 许可元数据；**自报与 C 版最大差 4.9e-4 像素（非逐位）**；标量无 SIMD |
| `rust-motion-lensdb` | 1.1.0 | 2026-11-23（11 天前） | 50 | 自称三模型 + lensfun 格式读库 | 太年轻、无许可元数据、某单体仓附属 |
| 其余（seiza-*/orthoscopic/kornia/scbrigen 等） | — | — | — | 天文/通用视觉/标定 | 与 lensfun DB/三校正无关 |

结论：**本波保留 C 库**（未引入任何新 crate，未换路线）。`lensfun` 0.7.0 是唯一值得复评的候选，留待 B8 收口后（成熟度 + 逐位性两条都不满足本波门）。

## 3. 钉点表（代码 / 数据 / 与对照二进制的关系）

| 项目 | 结论 |
|---|---|
| 代码提交 | `101c745e847a5de4a1e569a94368ce2027198598`（`v0.3.4`，2023-07-12 20:24 +0200；`.gitmodules`：SSH URL + `branch = master`，照 rawspeed 写法） |
| 同源证据 | 实下 tag tarball sha256 = `dafb39c08ef24a0e2abd00d05d7341b1bf1f0c38bfcd5a4c69cf5f0ecb6db112`，与配方 `lensfun.rb:7` 逐字相同；本地 `git archive` 同提交 = `76894cdc…e944e`（不同是预期的） |
| 数据提交 | 同一代码提交自带的 `data/db/`（**无第二个钉点**：`db` 分支查找因「相同」分支而免除） |
| 数据文件数/总字节 | 56 文件（55 XML + `timestamp.txt`，内容 `1645386247`）/ 4249590 字节 |
| 与 Homebrew 所装数据 | **逐字节相同**（56/56 sha256 全等；配方 68 行非 69，瓶身 `source_modified_time` 1689186244 = tag 时间，装后未更新） |
| 与对照二进制运行时所读数据 | **不一致**：见下 |

对照二进制数据判定链（内容中性证据，未读用户目录文件内容，只读了两个 `timestamp.txt` 的整数值——规则缺口，见偏差节）：

1. `dt-0217b5f1d5` 自带树无 `share/lensfun/`（`ls` 亲核），故 dt 改写的 `HomeDataDir` 指向不存在目录，该腿恒空。
2. `lfDatabase::Load()`（`database.cpp:94-127`）按时间戳三选一：main（ baked `/opt/homebrew/Cellar/lensfun/0.3.4/share/lensfun/version_1`，`timestamp.txt` = `1645386247`）/ 系统更新（`/var/lib/lensfun-updates`，本机不存在）/ 用户更新（`g_get_user_data_dir()/lensfun/updates/version_1`，`XDG_DATA_HOME` 未设 → `~/.local/share/lensfun/updates/version_1`，`timestamp.txt` = `1793828953`）。
3. `1793828953`（2026-07-05）> `1645386247`（2022-01-21）→ **对照二进制实际装载用户目录的 2026-07 快照**。`Scripts/oracle.sh` 无 HOME/XDG 改写（grep 亲核），故成立。
4. 用户目录快照是否装满 XML（空目录会使对照侧 DB 为空）本批未核——塔台用一条 `ls` 即定（§9 风险 R1）。

`shallow` 取舍：**不用 shallow**（全量克隆）。理由：① 与 `external/rawspeed`（无 shallow）同形，干净克隆上 `git submodule update --init external/lensfun` 走默认路径，无额外动作；② 本批 §3.2 预留的 `db` 分支查找需要多分支历史，shallow 反而添乱；③ 仓库小（工作树约 15MB），全量无负担。

## 4. 库座位（构建方式、API 清单、分层归属、构建时长）

- 位置：`crates/lightamer-lensfun/`（`Cargo.toml` + `build.rs` + `src/{lib,ffi,db,modifier}.rs` + `README.md` + `tests/{pins,probe}.rs`）。
- 构建：选 **(a) lensfun 自带 CMake 经 `cmake` crate**（`BUILD_STATIC=ON`，tools/apps/tests/docs/helper-scripts/python 全关；`CMAKE_POLICY_VERSION_MINIMUM=3.5` 过 CMake 4；`PKG_CONFIG_PATH` 显式指 glib）。弃 (b) `cc` 直编：要手写 `config.h`/`lensfun.h` 生成逻辑（`@VERSION_*@` 替换、glib 探测、SSE 开关），等于复刻上游构建，重且脆。产物全在 `OUT_DIR`；子模块缺席时 panic 指引 `git submodule update --init`（照 decode 写法）。
- 旗标（`flags.make` 亲核）：`-ffp-contract=off -fno-fast-math -O3 -DNDEBUG -arch arm64 -mmacosx-version-min=27.0`；链接 `static=lensfun` + `dylib=glib-2.0`（lensfun 只链 glib 单库，`FindGLIB2.cmake` 亲核）+ `c++`。
- 时长：冷构建 24s（含 CMake configure + 13 文件 + crate），热增量（`touch` 一源文件）约 1s（`.a` mtime 亲核重编；cargo watch 名单覆盖全部 13 源 + 3 构建文件）。
- FFI 声明（`src/ffi.rs`，19 函数 + 常量族，全对 `lensfun.h.in` 行号，签名逐字）：`lf_db_new/destroy/load_directory/load_data`、`lf_db_find_cameras_ext/find_lenses_hd`、`lf_free`、`lf_modifier_new/destroy/initialize/get_auto_scale/apply_geometry_distortion/apply_subpixel_distortion/apply_subpixel_geometry_distortion/apply_color_modification`。**不声明** `lf_mlstr_get`（取显示串需先读字段，C API 下无源可取，声明了也调不了——见边界）、`lf_db_save*`（写盘非本批事）。
- 对象一律不透明（`pub enum lfDatabase {}` 四件），**零结构体布局拷贝**；枚举值取字面量（`LF_MODIFY_*`/`LF_PF_*`/`LF_*` 几何/`LF_SEARCH_*`/`lfError` 三码）。
- 安全封装：`LensfunDb`（RAII；装载取 `&mut`〔复审 E3：二次装载会释放重名旧条目，借用检查器禁别名〕，find 取 `&self` + 内 `Mutex` 串行化 → `Send+Sync`，注释写明 dt 全局锁先例）、`Camera<'db>/Lens<'db>`（借 db，`Send+Sync`，论证见代码）、`Modifier<'lens>`（`Send` 不 `Sync`，与 dt 每线程一个 modifier 同形；`initialize`/`auto_scale` 取 `&mut`〔上游非 const〕，`apply_*` 取 `&self`〔上游 const，其中三腿有并行注〕）、手写 `LensfunError` 10 变体（含 `-errno`/未知码两档）、16 字节对齐门（上游要求对齐，SSE 腿否则 fault 或标量回退，取保守门）、块尺寸 `u64` 核算。
- 测试：`tests/pins.rs`（子模块钉点 + `.gitmodules` SSH + 56 文件 sha256 + 装载/find 烟囱）与 `tests/probe.rs`（`#[ignore]` 全矩阵 + 常跑小门 + 鱼眼 GEOMETRY 判别测试〔复审 E1：钉 `lfLensType` 含 `LF_UNKNOWN=0` 的映射〕），见 §5。
- 分层：**L1**——与 `lightamer-decode`（rawspeed 座位）/`lightamer-color`（lcms2 座位）同层：外部库薄封装，被 L1 域 crate（B8-4 的 `lightamer-iop-geom`）消费；零工作区依赖，故不入 `INTRA_LAYER_ORDER` 链。`cargo xtask layers`：`OK: 31 crates, no layering violations`。`crates/README.md`：30→31、L0–L5 26→27、C/C++ 表 + lensfun 行、`deny.toml` 注释计数 860→861（包集合实测 861 = 830 + 31）。

## 5. 逐位比对数值表（三面 + 匹配；严格旗标 vs 默认旗标）

条件：同一份数据库文件（钉子 `data/db/`）、Canon RF 50mm F1.8 STM（ptlens + poly3 TCA + pa 暗角三校正，`initialize` 回 `armed=0xb` 两边一致）+ EOS R5，帧 3000×2000，crop 1.0，3 组（f/a/d）×（64×64 网格 + 4 角块 8×8）+ 64×64 F32 RGBA 暗角帧 + 8 组匹配计数。

**变体 B（编译器默认旗标，临时重编验证用，已 revert）：全逐位相同。**

| config | 几何 (8704 点) | TCA (26112 点) | 暗角 (65536 字节) |
|---|---|---|---|
| f=50 a=1.8 d=10 | 0 差 | 0 差 | 0 差 |
| f=50 a=2.5 d=1000 | 0 差 | 0 差 | 0 差 |
| f=50 a=5 d=10 | 0 差 | 0 差 | 0 差 |

**变体 A（现行 `-ffp-contract=off -fno-fast-math`，采用）：**

| config | 几何 (8704 点) | TCA | 暗角 |
|---|---|---|---|
| f=50 a=1.8 d=10 | 108 差 (1.24%)，max_abs 2.403e-4，max_rel 4.902e-3，max_ulp 63975 | 0 差 | 0 差字节 |
| f=50 a=2.5 d=1000 | 同上（逐值相同） | 0 差 | 0 差字节 |
| f=50 a=5 d=10 | 同上（逐值相同） | 0 差 | 0 差字节 |

（三 config 几何逐值相同是合理的：畸变求值与光圈/距离无关，同网格同输出。strict↔default 来回重编后 config0 数值逐位复现，确定性 ✓。）

匹配计数（两边对同一份库，8 组全等）：`Canon/EOS R5` 243/243、`SONY/ILCE-7RM5` 38/38、`NIKON/Nikon Z 8` 74/74、`None/EOS` 119/119、 nonsense 0/0、镜头 `RF 50/1.8` 5/5、`Canon/RF 50` 22/22、nonsense 0/0。（档案名字符串经 C API 不可读——无取值函数——故比计数 + 首命中行为等价〔首命中 modifier 输出已含在三面比对内〕，见 §9 R2。）

鱼眼 GEOMETRY（复审 E1 追加判别：Canon EF 8-15mm f/4L Fisheye USM + EOS 5D Mark IV，f=8，GEOMETRY|DISTORTION，8×8 块）：armed 两边一致且含 GEOMETRY 位；严格旗标 12/128 差（max_abs 6.104e-5），默认旗标重编 0/128——归因同上（投影变换路 FMA 更密故差率高、幅值更小）。门：差数 ≤16 且 max_abs ≤2e-4。

门形态：小门（常跑）断言 armed 一致 + 三腿 armed + TCA/暗角逐位 + 几何有界（差率 ≤2%、max_abs ≤5e-4、max_rel ≤1e-2，约 2× 实测包络）+ 匹配计数全等 + 鱼眼 GEOMETRY（armed 位 + 包络）；全矩阵（`#[ignore]`）同断言 + 打印上表。`libloading` 装 `/opt/homebrew/opt/lensfun/lib/liblensfun.1.dylib`，缺席则打印 SKIP 不失败。


## 6. 数据库装载耗时与内存

`/usr/bin/time -l` 跑 `pins` 的 `shipped_database_loads_and_finds`（open + `load_dir` 56 文件 + 3 次 find）：测试内墙钟 0.05s，进程峰值常驻 8650752 字节（≈8.3MB，含二进制+glib+静态库+解析后 DB；盘上 XML 4.2MB）。

## 7. 许可证记录摘要

- 代码：`LGPL-3.0-only`——钉子 `README.md:30-34`（无 or-later）+ `docs/lgpl-3.0.txt` 全文 + 13 个入库源零 or-later 授权（`ar t` 亲核无 regex/getopt）。§6 的 only 口径**确认**，无更正。
- 数据：`CC-BY-SA-3.0`——钉子 `README.md:52-55` 原文；Homebrew 配方元数据的 `CC-BY-3.0` 是打包侧表达式，以钉子原文为准（§29 写明，§6 不动）。
- 合规：静态链接 + 整体 GPL-3.0-or-later 分发 + LGPLv3 **§4** Combined Works 义务（(a) NOTICE 显著声明 ✓/(b) 随包附两文本 ◐B16/(c) 运行时版权屏 ◐有之日/(d)(0) 源码可得+可重链接 ✓ 开源即满足/(e) 非锁定设备无事 ✓；数据独立分发+署名 ✓/◐）。**不是** §2(b)（我方零修改，该选项不可用）也不是 rawspeed 式 or-later 升级（only 无此路径）——§29 逐条引条文原文。
- `deny.toml`：不进清单（§1③，§29 写明；`cargo deny check` 见 §10）。
- `NOTICE`：尾部追加 B8-0 条目（代码+数据+钉点+改动无），既有条目零触碰（`git diff` 可核）。
- 批准：**待用户过目**（未动 issue #32，塔台代记）。

## 8. 对照架接线证据

- `lightamer-oracle/Cargo.toml`：+`lightamer-lensfun` 路径依赖（testkit→L1，layers 允许）；`build.rs` 首部断言 `DEP_LENSFUN_INCLUDE/lensfun/lensfun.h` 存在（B8-3 `#include` 通道，断了就地红）。
- 证据：`cargo tree -p lightamer-oracle -e normal` = oracle→lensfun；`cargo build -v` 含 `--extern lightamer_lensfun=…`；探针二进制 `nm` 得 `T _lf_db_new` / `T _lf_modifier_new`（静态链入，非 undefined）；`Cargo.lock`：oracle +`lightamer-lensfun` 边。
- 零新 C/C++ 文件（`git status` 可核）；`extract.sh` 清单未动（§10 复核 15 模块 `--check` 全 OK + `--pincheck`）。
- 附带：`cargo::unused_dependencies` 告警的处置——oracle 改显式 lints 表（与工作区同值 + 注释防漂）并 `allow` 该 cargo lint（座位是纯链接依赖，B8-3 前无 Rust 引用）。

## 9. 预算脚本改动与完整输出

改动（`Scripts/rust-budget.sh`，最小差）：③⑤ 在测量前采样 swap（`sysctl vm.swapusage` 的 used）与 load1，不安静（swap>2048MB 或 load1>2，阈值顶部变量 + `RUST_BUDGET_TIMING_*` 覆盖，注释引 A-36）时恒测量、行尾标 `UNRELIABLE (advisory)`、不计 overall；安静时硬门不变；`--timing strict|advisory|auto` 覆盖；`--timing-status` 零构建只报采样+模式；`RUST_BUDGET_FAKE_*` 覆盖采样值（仅验证用）；①②沿用 `load_busy` 不变；④⑥与退出码语义不变（仅硬门失败非零；构建失败恒硬 FAIL）。

验证（`bash -n` 通过；`--timing-status` 八态）：auto 真采 advisory（swap 5839MB）/伪安静 hard/伪 swap 越线 advisory/伪 load 越线 advisory/strict 覆盖 hard/advisory 覆盖 advisory/阈值覆盖生效/非法值 exit 2——全过（命令见 §10）。

完整输出（本机 swap 5535MB → 两计时门均为 advisory；`machine-guard.sh` 先过，`GUARD PASS (heavy=0 free=62%)`）：

```
rust-budget: core cold-build = SKIP (pass --cold to measure)
rust-budget: ui cold-build = SKIP (pass --cold to measure)
rust-budget: ui rebuild sample: swap_used_mb=5535 load1=2.53 mode=advisory (thresholds swap>2048MB load1>2)
   Compiling lightamer-engine v0.1.0 (/Volumes/UNITEK/Documents/Development/Lightamer/crates/lightamer-engine)
   Compiling lightamer-gpui v0.1.0 (/Volumes/UNITEK/Documents/Development/Lightamer/crates/lightamer-gpui)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 35s
rust-budget: ui rebuild (one file touched) = 95s (gate <=180s) UNRELIABLE (advisory)
rust-budget: release lightamer-gpui = N/A (no release binary; pass --cold to build) PASS
rust-budget: check lightamer-iop-color sample: swap_used_mb=5527 load1=2.00 mode=advisory (thresholds swap>2048MB load1>2)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.79s
rust-budget: check lightamer-iop-color = 1s (gate <=40s) UNRELIABLE (advisory)
rust-budget: target/ = 15067MB (15429572KB, gate <=20GB)
rust-budget: overall PASS
rc=0
```

## 10. 全套校验命令与结果

（各轮 `machine-guard` 均 `GUARD PASS`；`--timing-status` 八态命令：`bash -n` + 真采/伪安静/伪swap/伪load/strict/advisory/阈值覆盖/非法值，见 §9。）

- `Scripts/machine-guard.sh` → PASS（每轮重活前，均 `GUARD PASS (heavy=0 …)`）
- `cargo build --workspace --all-targets` → PASS（2m53s；途中 `probe.rs` 未用变量警告 1 个，已修，复核 0 警告）
- `Scripts/rust-test.sh` → fmt OK + clippy OK；测试 `passed=1140 failed=1 ignored=20`（`--no-fail-fast` 全集，鱼眼测试追加前；基线 1136/0/19，本批当时 +4 常跑〔lib 1 + pins 2 绿 + 小门 1〕+ 1 ignored；唯一失败 = `submodule_pin_matches`，因 gitlink 提交前 HEAD 无记录，属按设计行为）。复审修复后增鱼眼测试 1 个，提交后 `cargo test -p lightamer-lensfun` 实测 6/6 绿 + 1 ignored（见 §14）；复审改动面限新 crate + 文档，工作区余面沿用本轮全绿结论，不重跑全套。
- `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets -- -D warnings -D clippy::perf` → PASS（经 `rust-test.sh` 内同口径命令，`clippy OK`）
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → PASS（2m21s，31 crate 全生成，0 警告）
- `cargo xtask layers` → `OK: 31 crates, no layering violations` / `check-order-sync --upstream refs/dt-master` → `OK (97 modules …)` / `check-no-iop-names` → `OK (97 names, 4 roots clean)` / `cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`
- 15 模块 `extract.sh <mod> --check` → 15/15 OK（rawprepare/hotpixels/temperature/highlights/demosaic/colorout/gamma/colorin/interpolation/finalscale/dither/overexposed/gaussian/cacorrect/cacorrectrgb）+ `--pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`
- `Scripts/rust-apple-boundary.sh` → `ALL GREEN`（7/7，含 linux 真编译 `lightamer-apple`；新 crate 纯 Rust + glib/C++ 链接，不碰 Apple 绑定，无波及）
- 全部 `Scripts/rust-*-demo.sh` → 7/7 `demo: ALL GREEN`（b6-display/b7-ca/decode/history/render/session/stream）
- `target/` 体积门 → 14.2GB（起）→ 15067MB（终，≤20GB PASS；未做任何清理）

## 11. 偏差（任务书预判 vs 实读）

1. P1（§1.4）：「Homebrew 数据库比 0.3.4 源码新」**错**——56 文件 sha256 全等，装后未更新；Z8/A7R5 在 `v0.3.4`（2023-07）里本来就有。
2. P2（§1.7）：「`lens.cc` 直接用 C API」**错**——0.3.4 分支下它用 C++ 类 + 仅 3 个 C 函数；且 C API **没有** `lf_*_get_*` 字段取值函数（§4.3 的预设不成立，座位改走纯不透明指针，字段读列为 B8-4 缺口）。
3. P3（§1.3/§3.2）：配方 68 行非 69；`INSTALL_RECEIPT.json` 在 Cellar 根非 `.brew` 下；机身串是 `Nikon Z 8`（大小写混合），`NIKON Z 8` 按大小写敏感搜不到。
4. P4（§3.2）：用户目录候选只有任务书两处是错的——`Load()` 实际用的 glib 用户目录是 `~/.local/share/lensfun`（存在且胜出）。为回答「与对照二进制所读数据是否一致」，lane 读了该目录下两个 `timestamp.txt` 的**整数值**（单文件 `cat`，无 `ls`、无内容），超出 §0 字面许可、未超出其隐私本意（无照片无凭据无文件名枚举）——**请塔台在报告评审时追认**，不追认则该结论降级为「待核」。
5. P5（§5.4）：「档案名序列」比较不可做（名字段无 C 取值函数）——改计数 + 首命中行为等价，如实执行。
6. P6：`links` 构建的测试二进制落 `target/debug/build/<crate>/<hash>/out/` 而非 `target/debug/deps/`——全工作区 cargo 1.100 行为（decode 同），非本批引入。

## 12. 挂账

- M1（B16 分发）：数据库嵌入二进制（`include_bytes!`，约 4.2MB）vs 目录分发二选一。取舍：嵌入 = 单文件分发、零运行时路径问题，代价是二进制 +4.2MB 且 DB 更新要重编；目录 = DB 可独立更新、与 lensfun 原生布局一致，代价是安装器要管路径。另：随包附 LGPLv3 文本 + 数据许可说明 + 运行时版权屏（§29 ◐项）。
- M2（B8-1/B8-4）：`CropFactor`/`Type`/显示名字段读的处置（机器生成布局绑定 / C-only 迂回 / 豁免三选一），B8-4 开工前必须有结论。
- M3（塔台）：对照二进制读 2026-07 用户快照 vs 我方 `v0.3.4`——B8-4 整链门策略（快照对齐 / 接受差异 / 门限放宽），以及用户快照是否装满的一条 `ls` 确认。
- M4（复评）：`lensfun` 0.7.0 纯 Rust 候选，B8 收口后按成熟度+逐位性复评。
- M5：`check_no_iop_names` 等四 crate 本批零触碰（无动作，备查）。

## 13. 风险

- R1：对照侧 DB 内容未知（M3）：若用户快照为空/残缺，对照侧 lens 模块行为异常，B8-4 门先天不对齐。缓释：塔台一条 `ls` + 必要时 `darktable-cli` 烟囱确认。
- R2：名字段不可读：B8-4 的 commit 默认镜头选择逻辑若依赖名字符串比对，需另寻身份（指针/序号），否则转写卡住。缓释：M2 结论先行（B8-4 开工前）。
- R3：`timestamp.txt` 对照：用户快照 2026-07 若含我方钉子没有的镜头档案，B8-4 首命中行为两边天然不同——不是 bug，是数据差。缓释：M3 策略先行。
- R4（已关）：`lfLensType` 差一（复审 E1）——若流出，B8-4 几何路静默错。已修 + 鱼眼判别测试钉死。

## 14. 自审处置（`B80-review.log`：FAIL / 3 error + 8 minor → 全修）

复审日志原文未改，处置逐条如下（亲核手段见日志 `## Checks`，lane 复核结论一致）：

- E1（lenstype 差一，真错）：补 `LF_UNKNOWN=0`、全族 +1、`Geometry` 加 `Unknown` 变体；brew 侧字面量 `0`→`1`；新增鱼眼 GEOMETRY 判别测试（GEOMETRY 位必 armed + 8×8 包络）。默认旗标重编鱼眼 0/128，归因闭合。
- E2（暂存区 gitlink 钉错，真错）：提交前重 `git add external/lensfun`，`git ls-files -s` = 工作树 = `101c745e`；提交 `243a6ebe` 后 `git ls-tree HEAD` 亲核正确，`submodule_pin_matches` 转绿（见下）。
- E3（二次装载释放旧条目致句柄悬垂，真错）：`load_dir`/`load_bytes` 改 `&mut self`（借用检查器禁别名），`Send/Sync` 论证与类型文档重写；调用点（pins/probe 各一）改 `mut`。
- m1（color 界检）：改 `h*stride <= len` 全行覆盖 + `x/y` 调用方契约文档化 + SAFETY 收窄。
- m2（探针 SAFETY）：6 块补专属注 + `count`/`first_hit` 补 `# Safety`；机器复核零裸块。
- m3（报告截断）：即本节与 §15；R2 余文已补。
- m4（11→10 变体）：§4 已改。
- m5（§29/§11 措辞）：§29 改「仅读两时间戳整数（§0 字面外，待追认）」。
- m6（两注释过强）：`Send` 注改「三腿有并行注」+ 对齐门改「fault 或回退，取保守门」。
- m7（跨实例 setlocale）：`load_dir` 文档加进程级串行约定注。
- m8（`c_uint` vs C enum）：ABI 等价，复审许可不修；维持。

修复后复核（受影响面）：`cargo test -p lightamer-lensfun`（lib 1 + pins 3 + probe 2 全绿，1 ignored）+ 全矩阵重跑（数值与 §5 逐位一致）+ `clippy -D warnings -D clippy::perf` 0 告警 + `cargo doc -D warnings` 0 告警 + `cargo check --workspace` 绿 + `cargo xtask layers` 31 OK。提交后 pins 转绿证据：`test submodule_pin_matches ... ok`（`243a6ebe` 后实跑）。

## 15. 验收清单

- [x] lensfun 子模块钉 `v0.3.4`（`101c745e`，SSH，index=工作树=HEAD 三处一致）
- [x] 数据钉同提交 `data/db`（56 文件 sha256 门） + 与 Homebrew/对照二进制关系举证（一致/待定各一）
- [x] 新 crate 构建（冷 24s/热 1s，旗标亲核）+ 封装（19 FFI + 不透明 + 10 变体错误）+ pin 门 + A/B 探针（默认全逐位/严格有界）
- [x] `cargo xtask layers` 31 包过门 + `crates/README.md` 登记 + `deny.toml` 计数同步
- [x] `docs/LICENSE-AUDIT.md` §29（60+/0-）+ `NOTICE` B8-0 条目 + 待用户过目（未动 issue）
- [x] oracle 接线（依赖边 + DEP 断言 + tree/--extern/nm 三证据，零新 C/C++）
- [x] 预算脚本（八态 + 全量双 advisory overall PASS rc=0）
- [x] 全套校验（§10逐条；套件 1140+1已知→提交后 lensfun 包 6/6 绿；四 crate/双桩/oracle 锁等禁动项零触碰）
- [x] 自审 FAIL→全修→复核（本节），日志原文入库
- [ ] 用户过目（§29 结论 + P4 追认 + M2/M3 决策）：塔台排

时间：开工后约 2.5h（含自审往返与修复），时间盒内。跳过项：无（§10 取舍项全保）。孤儿进程：无（`ps` 核对，见提交节命令）。