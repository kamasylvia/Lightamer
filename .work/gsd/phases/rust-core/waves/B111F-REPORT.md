# B111F 报告：对照架重复符号修复 + `check-oracle-symbols` 门

> 结论头：设计评审 GO（`B111F-design-review.log` 首行 `GO / 3 issue`，§1 末表 1:1 处置）；自审 PASS（`B111F-review.log` 首行 `PASS / 0 error + 0 minor`）；全套 1393/0/40。

## 1 设计（先行；Q1–Q4；实读为准）

实读：本仓 `crates/lightamer-oracle/csrc/{curves_tu,rgbcurve_tu}.c`、
`upstream/curve_tools_*.inc`（9 段）、`draw_curve_*.inc`（4 段）、
`rgb_norms.inc`、`iopprofile_{luminance,uncompensate,compensate}.inc`、
`colorspaces_luminance.inc`、`build.rs`、`xtask/src/{main,no_names}.rs`、
`Scripts/rust-test.sh`、`docs/ORACLE-BASELINE.md`（§14 末节）、
`crates/lightamer-oracle/README.md`（B11-1 节末节）；
上游签名经 `refs/dt-master` 的 `git show 0217b5f1d5:<path>` 核对（只读该克隆）。

缺陷定位：`rgbcurve_tu.c:32-50` 把 `curves_tu.c:23-41` 已编过的同一组
`curve_tools.c` 片段又含了一遍。外部链接（非 `static`）的 11 个符号
（`d3_np_fs`、`spline_cubic_set`、`spline_cubic_val`、`catmull_rom_set`、
`catmull_rom_val`、`monotone_hermite_set`、`interpolate_set`、
`interpolate_val`、`CurveDataSample`、`spline_val[]`、`spline_set[]`）
在两个目标文件各一份定义；`draw.h`（全 `static inline`）、`rgb_norms.h`、
`iop_profile.h` 两腿、`colorspaces_inline_conversions.h`（全 `static inline`）
每翻译单元一份，不冲突。`spline_cubic_set_internal` 与
`curvedata_anchors_max` 是 `static`，天然单翻译单元，不在处理范围。

### Q1 修法（采用塔台倾向：声明头，不拆翻译单元）

- 新建 `crates/lightamer-oracle/csrc/curves_decls.h`（胶水头，纯追加，
  `#pragma once`）：11 个符号的手写原型 + 两个函数指针数组的 `extern`
  声明（`extern float (*spline_val[])(int, float[], float, float[], float[]);`
  与 `extern float *(*spline_set[])(int, float[], float[]);`，
  与 `curve_tools_solve.inc:13-16` 定义式逐字兼容）。
  前提写进头注释：调用方先含 `curve_tools_header.inc`
 （`CurveData`/`CurveSample` 类型来源）与 `<stdint.h>`，本头不自含
 （`curve_tools_header.inc` 无包含守卫，自含即一翻译单元双定义）。
- `curves_tu.c`：定义所在翻译单元，在 9 段 verbatim 之后追加
  `#include "curves_decls.h"` 一行——C 要求先定义后声明的原型彼此兼容，
  手写签名错即编译错误。
- `rgbcurve_tu.c`：删 8 段 curve body 含入（`curve_tools_solve/cubic/monotone/catmull/dispatch/hermite_val/cubic_val/sample`，
  原 `:33-40`；`:32 curve_tools_header.inc` 保留——`MAX_ANCHORS` 在 `:22` 用），
  在 `curve_tools_header.inc` 之后含 `curves_decls.h`。其余含入（`draw_curve_*` 4 段、`rgb_norms`、
  luminance 对、`uncompensate`、`compensate` 等 `static inline` 族与
  `estimate_exp` 等独占片段）不动——`static inline` 每翻译单元一份，
  本就是允许的形态（B7-1 `interpolate_bilinear` 先例）。
- 不拆第三翻译单元的理由：共享函数只有声明需求方（`draw_curve_calc.inc`
  经 `CurveDataSample` 间接引用），独立成编单元还要在 `build.rs`
  加 TU 并处理 `spline_val/spline_set` 数组的跨单元可见性，收益为零。
- `build.rs`：`rerun-if-changed` 链加 `csrc/curves_decls.h` 一行（纯追加；
  TU 列表不动）。`extract.sh` 守卫数不动（366；新头是胶水非抽取片段，
  如 `dt_shim.h`）。
- 上游签名核对点（`git show 0217b5f1d5:src/common/curve_tools.c` 行段与
  本仓 `.inc` 字节一致，`--pincheck` 已钉）：`float *d3_np_fs(int n, float a[], float b[])`、
  `float *spline_cubic_set(int n, float t[], float y[])`、
  `float spline_cubic_val(int n, float t[], float tval, float y[], float ypp[])`、
  `float *catmull_rom_set(int n, float x[], float y[])`、
  `float catmull_rom_val(int n, float x[], float xval, float y[], float tangents[])`、
  `float *monotone_hermite_set(int n, float x[], float y[])`、
  `float *interpolate_set(int n, float x[], float y[], unsigned int type)`、
  `float interpolate_val(int n, float x[], float xval, float y[], float tangents[], unsigned int type)`、
  `int CurveDataSample(CurveData *curve, CurveSample *sample)`。

### Q2 立门（选 B；A 否决）

- **B（采用）**：`xtask` 加子命令 `check-oracle-symbols`——先
  `cargo build -p lightamer-oracle --locked`，再在 `target/` 下找
  `liblightamer_oracle_*.a`（glue/verbatim/cpp 三个；同名多份并存时只取
  mtime 最新的一份——刚构建出的那份，陈旧指纹目录的忽略），对每个跑
  `nm -g --defined-only` 按 `member.o:` 分目标文件归集全局定义符号，
  同一符号在 >1 个目标文件出现即退出 1（`U` 未定义跳过，`W`/`V` 弱符号
  跳过——`shiftDcrawFilter` 弱定义是合法先例）。接进
  `Scripts/rust-test.sh`（clippy 行之后、测试之前；该处 `set -e` 生效中，
  门失败即整脚本非零退出，不再跑测试），每条 lane 全套自动过门。
- **A（否决）**：`-D linker_messages` 是工作区全局 rustflags，任何无害的
  链接器提示（未来 macOS 链接器版本注记亦算）都挡全工作区构建；
  B 已精确覆盖本缺陷类（对照架静态库内跨目标文件重复定义），A 的边际
  收益为零而误伤面是全仓。附带：修复后复现命令的 stderr 为空
  （判据写入 §5），A 技术上可行但不取。
- 反向对照（必须）：临时把一处重复定义放回（`rgbcurve_tu.c` 末尾重加
  `#include "curve_tools_dispatch.inc"`），门变红；还原后门绿、
  `git status` 净。命令与输出记 §5。

### Q3 行为零变化

- `rgbcurve_oracle` 7 法、`curves_oracle` 5 法、`xmp` 单测 17 个读数不变；
  `cargo build --workspace --all-targets --locked` 的 stderr 无
  `linker stderr`/`duplicate symbol` 行；全套 failed 0。
- 整链门（22MP/61MP `rgbcurve_gate`）不跑，归塔台。

### Q4 后续规矩（写进两处文档）

- `crates/lightamer-oracle/README.md` 加 B111F 节：曲线函数定义唯一归属
  `curves_tu.c`；后来者（B11-3 `tonecurve`）只含 `curve_tools_header.inc`
  + `curves_decls.h`，禁含 body 段；`static inline` 族（draw/norms/TRC 腿）
  可按需直含（B7-1 先例）；新翻译单元落地即跑 `check-oracle-symbols`。
- `docs/ORACLE-BASELINE.md` 加 §15：本条规矩 + 本道门（一句话 + 门名）。

### 评审意见 → 处置

`B111F-design-review.log` 首行 `GO / 3 issue`，编号 1:1：

| # | 意见 | 处置 |
|---|---|---|
| 1 | Q1「删 9 段 body」数错：9 行 = 1 header + 8 body，多删一行必吃 header 或 draw 段 | 收：改删 8 段（原 `:33-40`），`:32` header 保留（本节已改） |
| 2 | rust-test.sh 插入点与退出码合成未定（末行 `exit` 追尾不可达；`set -e` 下状态覆盖） | 收：插 clippy 后/测试前，`set -e` 下门失败即非零退出不跑测试（本节已改） |
| 3 | 裸 glob 扫到陈旧指纹目录 `.a`（假红/假绿） | 收：同名只取 mtime 最新（本节已改） |

## 2 改动（两提交）

- `4c0ff81b` fix(oracle): `csrc/curves_decls.h` 新建（11 原型 + 2 数组 extern，
  前提注释）/ `curves_tu.c` +1 行（verbatim 后含入）/ `rgbcurve_tu.c` -8 行
  （删 body 含入，留 header + decls）/ `build.rs` rerun 链 +1 /
  oracle README B111F 节 / `ORACLE-BASELINE.md` §15。
- `c45ead6c` feat(xtask): `xtask/src/oracle_symbols.rs` 新建（含 4 单测）
  / `xtask/src/main.rs`（mod + arm + usage）/ `Scripts/rust-test.sh` +2 行
  （clippy 后、测试前）/ `stubs/dt_shim.h` +9 行（3 pipeget 声明）/
  `rgbcurve_tu.c` -1 行（删 `iopprofile_pipeget.inc` 含入）/
  README B111F + BASELINE §15 追 pipeget 两行。
- 实现期发现（设计之外，门自查抓出）：`iopprofile_pipeget.inc` 3 个 verbatim
  getter（`dt_ioppr_get_pipe_{work,input,output}_profile_info`）在
  `overexposed_tu.o` 与 `rgbcurve_tu.o` 各一份——B11-1 加第二处含入时引入，
  链接器未告警（未到选择点）。同缺陷类、同先例（B7-2 `dt_iop_image_copy`
  的 shim 声明复用）修掉：定义留 `overexposed_tu.c`，`rgbcurve_tu.c` 删含入、
  声明走 `dt_shim.h`。`extract.sh` 守卫数不动（366；片段仍被含入一次）。

## 3 反向对照记录

- 修前复现（塔台命令）：`CI=1 cargo rustc -p lightamer-iop-display --test curves_oracle --locked -- -C debuginfo=0`，
  stderr 共 9 行 `duplicate symbol`（`_CurveDataSample`、`_catmull_rom_set`、
  `_catmull_rom_val`、`_d3_np_fs`、`_monotone_hermite_set`、
  `_spline_cubic_set`、`_spline_cubic_val`、`_spline_set`、`_spline_val`；
  `interpolate_set/val` 未告警——同对象内自洽，无选择点）。
- 修后同命令：stderr 零 `duplicate symbol`/`linker stderr` 行，且零 warning。
- 门反向：`rgbcurve_tu.c` 末尾追 `#include "curve_tools_sample.inc"` →
  `cargo xtask check-oracle-symbols` 报 `1 duplicate symbols:
  _CurveDataSample in liblightamer_oracle_verbatim.a(…-curves_tu.o),
  liblightamer_oracle_verbatim.a(…-rgbcurve_tu.o)`，exit 1；删回后绿
  （`3 archives, 441 global symbols, no duplicates`，exit 0）、
  `git status` 净（仅本批文件）。
- 反向形状注记：初试追 `curve_tools_dispatch.inc` 编译失败（`extern []`
  不完全类型上 `sizeof` 非法）——门经「build 失败」路径变红，同样 exit 1；
  采用 `sample.inc` 形状走 nm 探测路径，与设计 Q2 的门本体一致。

## 4 偏差（设计 vs 实现）

1. 缺陷数 9 → 12：链接器只告警了 curve 族 9 个（有选择点的）；门扫出 pipeget
   族 3 个（`overexposed`/`rgbcurve` 双含入，无选择点故静默）。同类同修。
2. 反向形状由 `dispatch.inc` 换 `sample.inc`（见 §3 注记）。
3. `is_hard_definition` 只认大写七型（`A/B/D/G/R/S/T`）：`C`（commons 合并）、
   `W`/`V`（弱符号，`shiftDcrawFilter` 先例）、`U`、小写（TU-local）跳过。

## 5 全套校验命令与结果

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=74% …)`（实现前）。
- `cargo build --workspace --all-targets --locked`（stderr 捕获）→ exit 0，
  `linker stderr`/`duplicate symbol` 0 行，`warning` 0 行（修前同命令 9 行重复符号）。
- `Scripts/rust-test.sh` → fmt OK / clippy OK / `oracle-symbols OK` /
  `tests total passed=1393 failed=0 ignored=40`（基线 1389/0/40；+4 = 本批
  xtask 4 单测；`curves_oracle` 5、`rgbcurve_oracle` 7 均在内，无读数变化）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → exit 0。
- `cargo xtask layers` → OK（31 crates）；`check-order-sync --upstream …/refs/dt-master` → OK（97 modules）；
  `check-no-iop-names` → OK（97 names, 4 roots clean）；`check-ashift-manual` → OK；
  `cargo deny check` → advisories/bans/licenses/sources ok。
- 对照架：24 模块 `extract.sh <mod> --check` 全 OK（含 `curves`/`rgbcurve`/`lens`/`interpolation`）；
  `--pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`。
- 新门：`cargo xtask check-oracle-symbols` 连续 3 遍绿
  （`3 archives, 441 global symbols, no duplicates`）；`cargo test -p xtask` 连续 3 遍 43/0/0。
- `cargo test -p lightamer-iop-display --test curves_oracle` → 5/5；
  `--test rgbcurve_oracle` → 7/7（修后首跑；全套内复绿）。
- clippy 修补记：首版门 3 处 clippy error（`assigning_clones`/`format_push_string`×2，
  新版 clippy 才有），改 `clear+push_str`/`writeln!` 后 `cargo clippy -p xtask` 净、
  `cargo fmt --all --check` 净；逻辑零改，自审 PASS 不受影响。

## 6 挂账

- `tonecurve`（B11-3）：`curves_decls.h` + 本门已就位，直接按 §15 写。
- `scripts` 兼容：门调 `nm`（Apple LLVM，`/usr/bin/nm`），跨平台未验——
  本仓 macOS 专属（AGENTS 约束），不算缺口，记一笔。

## 7 风险

- 门扫 `target/` 下全部指纹目录、同名取 mtime 最新：`cargo build` 与扫之间
  若另有并发构建写入更新的 `.a`，门读到别人的包——本仓机器级单重活
  （AGENTS 机器上限）下不发生；多人同机场景门报错偏严（fail-closed）。
- `C`/`W` 跳过是语义决定（合并/弱链接合法）：真重复若以 tentative 形态
  出现，门看不见——对照架片段全是函数定义（`T`），该形态不在本仓出现。

## 8 自审处置

`B111F-review.log` 首行 `PASS / 0 error + 0 minor`：零 error/minor，无处置项。
四条核过注记（结论性，非 findings）：①单一定义成立（11 符号归 curves_tu、
3 getter 归 overexposed_tu，rgbcurve 零 body/pipeget 含入，shim 签名逐字同形）；
②错签名即编译错成立（含入顺序正确）；③门覆盖正确（三包/取最新/跳过集/接线点均对）；
④数量与文档对得上（5/7/4 法，§13-15 连续，rerun 链全）。
`[OUT-OF-SCOPE]` 一条：评审实例禁命令，未亲执行 `git show` 核上游——
本 lane 设计期已亲执行（§1 Q1 签名清单即核对产物），覆盖。

## 9 验收清单

- [x] 设计节 + 设计评审 GO（`B111F-design-review.log` 首行 `GO / 3 issue`，已 1:1 处置）
- [x] 修复：curve 11 符号 + pipeget 3 符号单一定义；build stderr 零链接器警告
- [x] 门：`check-oracle-symbols` 接进 `rust-test.sh`，反向对照红/绿 + 树净
- [x] 行为零变化：`rgbcurve_oracle` 7 / `curves_oracle` 5 / XMP 读数不变，全套 failed 0
- [x] 自审 PASS（0 error + 0 minor，§8；OUT-OF-SCOPE 一条由设计期 git show 覆盖）
- [x] 三提交（修复/门/报告与评审日志），`refs #32`，不 push
