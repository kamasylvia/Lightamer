# UP3-2F 报告：UP3-2 换钉后的上游行号锚点纠错（A-42）

## 摘要

本批只改注释与文档里的上游行号锚点，零代码、零片段、零清单行、`extract.sh` 零改动：14 个文件、34 行增删，全部是行号（必要时连同文件名）的变化。两笔提交：`12b8a3b5`（锚点纠错）与本报告/自审日志。基线 `7f647ef1`，跟踪面干净，未 push。

输入是塔台收割 UP3-2 时做的原文比对：`9f2c22cb..a4cd3e55` 里挪过的 150 处去重锚点中 17 处对不上——16 处本批修，1 处 `flip.c` 留 UP3-3；另有该挪没挪的 31 处——13 处 `flip.c`（留 UP3-3）、2 处 `docs/LICENSE-AUDIT.md` 带日期段（按历史行不改）、其余 16 处本批修。

做法：每一条都用参考克隆按提交读原文，`git -C "$LIGHTAMER_DT_REF" show <旧钉>:<旧文件> | sed -n '<旧范围>p'` 对 `git -C "$LIGHTAMER_DT_REF" show 932be3daa:<新文件> | sed -n '<新范围>p'`，逐字相同（或首尾相同、中间是上游自己的改动）才算过。旧钉 = `0217b5f1d5`（解析为 `0217b5f1d5cf`），新钉 = `932be3daa`；参考克隆只按提交读，未 checkout、未写任何文件。

## §1.1 挪错改回（15 处）

先核事实：`src/develop/imageop_math.h` 两钉 blob 相同（两侧都是 `5a44a62e16cffa7b3be4015679499751d7f55370`），所以前 13 处按 `src/common/math.h` 的 +11 位移挪动是错的；旧值 = `9f2c22cb` 时的写法，也是新钉的正确行号。

| # | 文件:行 | 原（错） | 改为 | 原文首行 | 核验 |
|---|---|---|---|---|---|
| 1 | `crates/lightamer-color/src/profile.rs:517` | `imageop_math.h:117-149` | `imageop_math.h:106-138` | `static inline void dt_iop_estimate_exp(…` | 新钉 106-138 整段 = `dt_iop_estimate_exp`，末行 `}`；旧钉同 blob 同段逐字相同 |
| 2 | `crates/lightamer-color/src/profile.rs:544` | `imageop_math.h:152-155` | `imageop_math.h:141-144` | `static inline float dt_iop_eval_exp(…` | 新钉 141-144 整段 = `dt_iop_eval_exp`，末行 `}` |
| 3 | `crates/lightamer-iop-color/src/modules/temperature/mod.rs:866` | `imageop_math.h:165-168` | `imageop_math.h:154-157` | `float *const __restrict__ out = …` | 新钉 154-157 为 `dt_iop_alpha_copy` 体内四行（末行 `for(size_t k = 3; …`），旧钉同段相同 |
| 4 | `crates/lightamer-iop-display/src/modules/highlights/mod.rs:470` | `imageop_math.h:173-176` | `imageop_math.h:162-165` | `static inline int FC(…` | 新钉 162-165 整段 = `FC`，末行 `}` |
| 5 | `crates/lightamer-iop-display/src/modules/highlights/mod.rs:493` | `imageop_math.h:229-236` | `imageop_math.h:218-225` | `DT_OMP_DECLARE_SIMD()`（其后是 `fcol`） | 新钉 218-225 = SIMD 宏 + `fcol` 整个函数，末行 `}` |
| 6 | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:17` | `src/develop/imageop_math.h:173-191` | `src/develop/imageop_math.h:162-180` | `static inline int FC(…` | 新钉 162-180 覆盖 `FC`(162-165)、`processed_maximum`(172-175) 与 `processed_minimum`(177-180)；旧钉同段相同 |
| 7 | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:179` | `imageop_math.h:173-176` | `imageop_math.h:162-165` | `static inline int FC(…` | 同 #4 |
| 8 | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:265` | `imageop_math.h:183-186` | `imageop_math.h:172-175` | `static inline float dt_iop_get_processed_maximum(…` | 新钉 172-175 整段，末行 `}` |
| 9 | `crates/lightamer-iop-raw/src/modules/demosaic/mod.rs:507` | `imageop_math.h:183-186` | `imageop_math.h:172-175` | 同 #8 | 同 #8 |
| 10 | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:20` | `develop/imageop_math.h:173-176,219-226` | `develop/imageop_math.h:162-165,219-226` | `static inline int FC(…` | 只改前半（`FC`→162-165）；后半 `219-226`=`fcol` 两钉逐字相同，保持 |
| 11 | `crates/lightamer-oracle/stubs/dt_shim.h:996` | `src/develop/imageop_math.h:91-108` | `src/develop/imageop_math.h:80-97` | `void dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f(…` | 新钉 80-97 为声明两行（末行 `const uint8_t (*const xtrans)[6]);`），旧钉同段相同 |
| 12 | `crates/lightamer-oracle/stubs/dt_shim.h:1061` | `src/develop/imageop_math.h:160` | `src/develop/imageop_math.h:149` | `static inline void dt_iop_alpha_copy(…` | 新钉 149 即函数首行 |
| 13 | `crates/lightamer-oracle/stubs/stubs.c:651` | `src/develop/imageop_math.h:160` | `src/develop/imageop_math.h:149` | 同 #12 | 同 #12 |
| 14 | `crates/lightamer-oracle/stubs/dt_shim.h:98`（Raw timing snapshot） | `src/common/darktable.h:811` | `src/common/darktable.h:795` | `static inline void dt_get_times(dt_times_t *t)` | 新钉 795 = `dt_get_times`；旧钉 `dt_get_times` 在 779，811 是空行。紧邻的 Perf line 仍为 811（`dt_show_times_f`，正确，不动） |
| 15 | `crates/lightamer-oracle/stubs/dt_shim.h:295`（Float pi） | `src/common/math.h:72` | `src/common/math.h:61` | `#define M_PI_F 3.14159265358979323846f` | 新钉 61 = `M_PI_F`；旧钉 `M_PI_F` 在 50，72 是空行。紧邻的 2π float 仍为 72（`DT_2PI_F`，正确，不动） |

实施说明：

- 前 13 处：`imageop_math.h` 两钉未变，脚本误按 `math.h` 的 +11 位移平移；改回 `9f2c22cb` 的写法即新钉正确值。
- #14/#15：两句在改前被写成与邻居相同的值（811/72）；按各自句子所指对象在新钉的真实行改（`dt_get_times` 795、`M_PI_F` 61）。这两条在脚本 part 1 里表现为 `OLD-EMPTY`——旧钉的 811/72 恰好是空行，旁证改前数字本身没有内容。
- #6 选了原值宽区间 `162-180`，未收紧到 `172-175`：该句同时点名 `FC` 与 `dt_iop_get_processed_maximum`，162-180 两处都覆盖；只写 172-175 会让 `FC` 失去锚点。末端多带 `processed_minimum` 属原值偏宽，按任务书允许项保留并在报告写明。
- 末行：15 条都按新钉原文复核过，塔台给的末行均正确（各行末行如表中「核验」列）。

## §1.2 挪漏补正（16 行 / 19 个引用点）

| # | 文件:行 | 原（旧钉行号） | 改为 | 怎么定位 / 核验 |
|---|---|---|---|---|
| 1 | `crates/lightamer-blend/src/blendif.rs:31` | `src/develop/imageop.h:690-710` | `src/common/darktable.h:1160-1181` | 整段搬到 `darktable.h`；首尾相同，中间上游新增一行（见下注） |
| 2 | `crates/lightamer-oracle/csrc/blendif_lab_tu.c:23` | `src/develop/imageop.h:690-710` | `src/common/darktable.h:1160-1181` | 同 #1 |
| 3 | `crates/lightamer-oracle/csrc/blendif_lab_tu.c:51` | `src/develop/imageop.h:690-710` | `src/common/darktable.h:1160-1181` | 同 #1（该文件第二句） |
| 4 | `crates/lightamer-oracle/upstream/MANIFEST.md:907` | `src/develop/imageop.h:690-710` | `src/common/darktable.h:1160-1181` | 同一句，只改文件名与行号 |
| 5 | `crates/lightamer-oracle/stubs/dt_shim.h:1060` | `src/develop/imageop.h:690-701` | `src/common/darktable.h:1160-1171` | 无 SSE2 腿 12 行逐字相同 |
| 6 | `crates/lightamer-oracle/stubs/stubs.c:639` | `src/develop/imageop.h:690-701` | `src/common/darktable.h:1160-1171` | 同 #5 |
| 7 | `crates/lightamer-oracle/stubs/dt_shim.h:1028` | `src/develop/imageop.h:641` | `src/common/darktable.h:1112` | `copy_pixel_nontemporal` 首行；上游把签名拆成两行，锚点取 1112 |
| 8 | `crates/lightamer-oracle/csrc/tiling_tu.c:31` | `src/develop/imageop.h:92-94` | `src/develop/imageop.h:78-80` | `IOP_FLAGS_ALLOW_TILING`…`TILING_FULL_ROI` 三行，两钉逐字相同 |
| 9 | `crates/lightamer-oracle/stubs/dt_shim.h:707` | `imageop.h:193` | `imageop.h:180` | `dt_dev_request_flags_t request_histogram;` 两钉同文（193→180） |
| 10 | `crates/lightamer-oracle/stubs/dt_shim.h:809` | `imageop.h:193` | `imageop.h:180` | 同 #9；该文件第二个 `request_histogram` 引用点 |
| 11 | `crates/lightamer-oracle/stubs/dt_shim.h:806` | `imageop.h:217` | `imageop.h:204` | `gboolean histogram_middle_grey;` 两钉同文 |
| 12 | `crates/lightamer-oracle/stubs/dt_shim.h:955` | `src/develop/imageop.h:348-354` | `src/develop/imageop.h:335-341` | `dt_iop_gui_enter/leave_critical_section` 两句首尾相同 |
| 13 | `crates/lightamer-oracle/stubs/dt_shim.h:953` | `src/develop/imageop.h:585` | `src/develop/imageop.h:572` | `dt_iop_clear_module_trouble_message` 声明，两钉同文 |
| 14 | `crates/lightamer-oracle/stubs/dt_shim.h:974` | `src/common/opencl.h:595` | `src/common/opencl.h:582` | 同一声明续行（`const int overlap);`），两钉同文 |
| 15 | `crates/lightamer-oracle/stubs/dt_shim.h:795` | `src/iop/iop_api.h:240-243` | `src/iop/iop_api.h:241-244` | `OPTIONAL(void, modify_roi_out, …)` 四行，两钉同文 |
| 16 | `crates/lightamer-blend/src/mask.rs:184` | `blend_gui.c:14466-14469` | `blend_gui.c:14506-14509` | 四行逐字相同（`// a range switched off…` 到 `(see _param_row_slider_callback)`） |
| 17 | `crates/lightamer-blend/src/mask.rs:528` | `blend_gui.c:14466-14469` | `blend_gui.c:14506-14509` | 同 #16（第二句） |
| 18 | `crates/lightamer-blend/src/mask.rs:504` | `src/develop/masks/masks.c:2508-2522` | `src/develop/masks/masks.c:2519-2533` | 旧首行是 `{`；按旧范围首个非空行 `dt_masks_point_path_t *ref = form->points->data;` 在新钉定位到 2520，整段 15 行逐字相同 |
| 19 | `apps/lightamer-cli/src/main.rs:1373` | `blend_gui.c:14641-14645` | `blend_gui.c:14681-14685` | 旧首行是空行；按首个非空行 `if(parameters[1] == 0.0f && parameters[2] == 1.0f)` 定位到 14682，5 行逐字相同 |

注：

- #1-#4 的块搬动：`diff` 为 `16a17 > #define DT_PREFETCH_T0(addr) _mm_prefetch(addr, _MM_HINT_T0)`——新钉 1176 是上游后来加的一行，故首尾相同、中间不同；`690-701 → 1160-1171`（#5/#6）逐字相同。
- #9/#10：塔台表把 `imageop.h:193` 记作一行，实际上 `dt_shim.h` 有两处引用（707 的 `dt_dev_pixelpipe_iop_t` 与 809 的 `dt_iop_module_t`，两处本地字段同名）；上游 `imageop.h` 只有一个 `request_histogram`（新钉 180），两处都指它，故一并改。因此 16 行表实际落了 19 个引用点（塔台表里的两个「两句」行各算 2，另加这处第二个 `imageop.h:193`）。
- `src/develop/imageop.h` 中未搬走的位移项（92-94、193、217、348-354、585）都按旧钉首行原文在新钉中找到同文行；`opencl.h`、`iop_api.h`、`blend_gui.c`、`masks.c` 同理。

## §1.3 留档读数（未改，供以后裁）

- `dt_imgid_t`：旧钉 `src/common/darktable.h:177`，新钉 `:193`。
- `dt_mask_id_t`：旧钉 `src/common/darktable.h:202`，新钉 `:218`。
- 现状：`dt_shim.h:225`（`dt_mask_id_t` 行）与 `:532`（`dt_imgid_t` 行）都写 `// src/common/darktable.h:197`；新钉 197 是 `#define dt_is_valid_imgid(n) ((n) > NO_IMGID)`，旧钉 165 是 `__DT_CLONE_TARGETS__` 宏——两处都不指 typedef。按任务书不改，读数留档。

## 验证读数

### 1. 原文比对脚本（塔台只读脚本，只写输出目录）

(a) 任务书命令：`bash anchoraudit.sh <audit-a> 7f647ef1 HEAD`（HEAD=`12b8a3b5`；`<audit-a>` = 本 lane 的临时输出目录，`up32f-` 前缀、退出前清理）。`summary.txt` 全文见附录 A。

- part 1（本批 30 个唯一 `(file, old, new)`）：12 SAME、2 ENDS-SAME、4 OLD-EMPTY、12 DIFF；无 `NO-SUCH-FILE`、无 manual 行。
- 2 ENDS-SAME：`imageop.h:690-710 -> darktable.h:1160-1181`（blendif.rs、blendif_lab_tu.c），首尾相同；中间差上游新增的 `DT_PREFETCH_T0` 一行（新钉 1176）。
- 4 OLD-EMPTY：`darktable.h:811->795`、`math.h:72->61`、`imageop_math.h:160->149`（dt_shim.h 与 stubs.c 各一）。旧钉 811/72/160 都是空行，说明改前数字本身在旧钉没有内容；改后新钉 795/61/149 分别是 `dt_get_times`、`M_PI_F`、`dt_iop_alpha_copy` 首行。
- 12 DIFF：part 1 的 old 文本取的是“改之前的错值”在旧钉的原文，与改后的正确新钉原文不同——这正是错值对不上的机器证据。逐条：rcd `173-176`（旧钉该段是 `{`）、profile `117-149`（`//`）、profile `152-155`（`{`）、temperature `165-168`（`}`）、highlights `173-176`（`{`）、cacorrect `173-176`（`{`）、cacorrect `183-186`（旧钉是 `FCxtrans`）、demosaic `183-186`（同上）、highlights `229-236`（旧钉是 `// vim:` modeline）、cacorrect `173-191`（`{`）、dt_shim `91-108`（旧钉是 `/** x-trans sensor downscaling */`）、dt_shim `641→darktable.h:1112`（同一函数，上游把签名拆成两行，首行文字由单行签名变为带参数首行）。
- part 2（本命令下）：961 个未动三元组、341 个指向两钉间变过的上游文件、153 条首行不同。这是全仓既有/更早的陈旧锚点清单（塔台在 `7f647ef1` 上的同款读数为 174），**不是**收割的 31 条“该挪没挪”清单；本批范围外的锚点（pipeline/raster/decode/docs 等）不在本批工作范围。

(b) 收割清单复现：`bash anchoraudit.sh <audit-b> 9f2c22cb HEAD`（`<audit-b>` = 第二个临时输出目录）。`summary.txt` 全文见附录 B。

- part 2：832 个未动三元组、199 个指向变过的文件、**17 条 stale**。构成：`flip` 三文件 13 条（`flip/mod.rs` 11、`flip_tu.c` 1、`mask_transform.rs` 1）+ `docs/LICENSE-AUDIT.md` 2 条 + 2 条数字跨句复用假阳性。
- 假阳性两条：`dt_shim.h` 的 `darktable.h:795` 与 `math.h:61`。原因：改前这两句写的是邻居句的值（811/72）；改后使用的 795/61 在 base 上又恰好被邻居句（Perf line、2π float 的历史值）用过——脚本按 `(我们的文件, 上游文件, 数字)` 三元组去重，把不同句子的同一数字当成同一锚点。两条各属句子的新钉原文都正确（§1.1 #14/#15 已逐条核）。
- 结论：删掉 16 处漏挪后，收割的 31 条只剩 `flip.c` 三文件与 `docs/LICENSE-AUDIT.md` 两类；`LICENSE-AUDIT` 按“历史行不改”留档。

### 2. 静态与路径门

- `CI=1 cargo fmt --all -- --check` → rc 0。
- `bash Scripts/check-local-paths.sh` → `check-local-paths: 0 hit(s) in 0 file(s)`，rc 0。

### 3. 编译

- 跑 cargo 前 `bash Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=72% swap=6901M disk=38GB)`，rc 0。
- `CI=1 cargo test -p lightamer-oracle --no-run --locked` → rc 0；日志零 `warning`、零 `duplicate symbol`；26.39s 完成。

### 4. 测试

`CI=1 cargo test -p lightamer-blend -p lightamer-oracle -p lightamer-color --locked` → rc 0，8 段 `test result` 全 ok：

- `lightamer-blend`：64 passed / 0 failed / 0 ignored。
- `lightamer-color`：22 passed / 0 failed / 0 ignored。
- `lightamer-oracle`：lib 29 passed + `alloc_oracle` 1 passed + `lens_oracle` 16 passed（1 ignored）；三个 Doc-tests 段各 0 测试。
- 合计：132 passed / 0 failed / 1 ignored。

### 5. ohmyrust audit（参考项，不作门）

- 位置参数不是范围选择器：`audit <crate>` 实际扫工作区根（407 文件 / 380 error / 309 warning / score 0，含 `.work/gsd/phases/gpui-spike` 的草稿）。改用 `--cwd crates/<crate>` 逐 crate 读数：
  - `crates/lightamer-color`：WARN，score 95，6 文件，0 error，1 warning（`RAW_BOOL_PARAM` `profile.rs:354`）。
  - `crates/lightamer-blend`：FAIL，score 5，5 文件，1 error（`PROD_UNWRAP` `blendif.rs:141`，本批未碰该行），16 warning。
  - `crates/lightamer-oracle`：FAIL，score 0，4 文件，138 error（136 `UNDOCUMENTED_UNSAFE` + 2 `PROD_UNWRAP`），55 warning（`ALLOW_WITHOUT_REASON`）。
- 与 AGENTS.md 记载的“本仓按该工具口径接近 0 分、大头是约定不匹配”一致；本批 34 行增删全部是注释/文档文字（无代码令牌），未据此改任何代码。

### 6. 范围外零 diff

- `git diff --name-only 7f647ef1..HEAD` = 本批 14 个文件，无别的路径。
- `flip` 三文件（`crates/lightamer-iop-geom/src/modules/flip/`、`crates/lightamer-oracle/csrc/flip_tu.c`、`crates/lightamer-pipeline/tests/mask_transform.rs`）与 `docs/LICENSE-AUDIT.md` 零 diff。
- `crates/lightamer-oracle/tools/`、`crates/lightamer-oracle/upstream/*.inc`、`Scripts/oracle-baseline.lock`、`Cargo.toml`/`Cargo.lock`、`NOTICE`、`external/` 零 diff；`MANIFEST.md` 只有 :907 一行（文件名 + 行号）。

## 偏差与未验项

1. 第二笔提交的 SHA 不可能写进本文件自身；提交① = `12b8a3b5`，提交② 主题见下节，核对用 `git log -2`。
2. 任务书 §2 给的 audit 命令（base=`7f647ef1`）的 part 2 是全仓陈旧锚点清单（153 条），与验收句里“清单只剩四类”不是同一张表；后者对应收割清单（base=`9f2c22cb`，17 条）。两种读数都已在上面与附录给出。没有改脚本、没有改塔台目录。
3. `cacorrect/mod.rs:17` 选 `162-180` 而非 `172-175`，理由见 §1.1 注。
4. `dt_shim.h` 的 `imageop.h:193` 两个引用点都改；塔台表按一行计。
5. 未验项：未跑任何 `--ignored` 门、未调 `darktable-cli`、未跑全套、未读图、未碰凭据；按任务书不跑。

## 自审

只读 omp 实例（`omp -p --auto-approve --thinking max`）逐项复核本批产物，12 项、约 9 分 49 秒；日志 `.work/gsd/phases/rust-core/waves/UP32F-review.log`，结论头 `PASS / 0 error + 1 minor`。

- 0 error：12 项中 11 项 PASS（提交文件清单、15 处改回、19 个引用点的挪漏、范围外零 diff、diff 仅行号、两份 audit 摘要、34 行行号、fmt/路径门、编译/测试读数、§1.3 读数、§1.1 #6 理由）。
- 1 minor：报告 §验证读数 两处 audit 命令参数写成系统临时目录绝对路径（原 `UP32F-REPORT.md:80,88`）。处置：改为 `<audit-a>` / `<audit-b>` 占位符（本 lane 临时目录，退出前清理）；`check-local-paths.sh` 本就 0 hit，改后仍 0。

## 收工时刻与提交

- 收工时刻：2026-12-14 17:26（自审与第二笔提交完成）。
- 提交①：`12b8a3b5` `docs(rust-core): correct line anchors after the UP3-2 re-pin`（14 文件，34 增/34 删）。
- 提交②：`docs(rust-core): record the UP3-2F anchor fixes and self-review`（本报告 + 自审日志）。
- 未 push。

## 附录 A：`7f647ef1..12b8a3b5` 的 `summary.txt`（任务书 §2(a) 命令，运行时 HEAD = `12b8a3b5`，全文）

```text
=== part 1: moved anchors (range 7f647ef1..HEAD) ===
unique (file, old, new): 30
     12 DIFF
      2 ENDS-SAME
      4 OLD-EMPTY
     12 SAME
--- not SAME ---
DIFF src/develop/imageop_math.h:173-176->162-165 ours=crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs
    old| {
    new| static inline int FC(const size_t row, const size_t col, const uint32_t filters)
DIFF src/develop/imageop_math.h:117-149->106-138 ours=crates/lightamer-color/src/profile.rs
    old|   //
    new| static inline void dt_iop_estimate_exp(const float *const x, const float *const y, const int num, float *coeff)
DIFF src/develop/imageop_math.h:152-155->141-144 ours=crates/lightamer-color/src/profile.rs
    old| {
    new| static inline float dt_iop_eval_exp(const float *const coeff, const float x)
DIFF src/develop/imageop_math.h:165-168->154-157 ours=crates/lightamer-iop-color/src/modules/temperature/mod.rs
    old| }
    new|   float *const __restrict__ out = (float *const)ovoid;
DIFF src/develop/imageop_math.h:173-176->162-165 ours=crates/lightamer-iop-display/src/modules/highlights/mod.rs
    old| {
    new| static inline int FC(const size_t row, const size_t col, const uint32_t filters)
DIFF src/develop/imageop_math.h:173-176->162-165 ours=crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs
    old| {
    new| static inline int FC(const size_t row, const size_t col, const uint32_t filters)
DIFF src/develop/imageop_math.h:183-186->172-175 ours=crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs
    old| static inline int FCxtrans(const int row, const int col, const dt_iop_roi_t *const roi,
    new| static inline float dt_iop_get_processed_maximum(dt_dev_pixelpipe_iop_t *piece)
DIFF src/develop/imageop_math.h:183-186->172-175 ours=crates/lightamer-iop-raw/src/modules/demosaic/mod.rs
    old| static inline int FCxtrans(const int row, const int col, const dt_iop_roi_t *const roi,
    new| static inline float dt_iop_get_processed_maximum(dt_dev_pixelpipe_iop_t *piece)
DIFF src/develop/imageop_math.h:229-236->218-225 ours=crates/lightamer-iop-display/src/modules/highlights/mod.rs
    old| // vim: shiftwidth=2 expandtab tabstop=2 cindent
    new| DT_OMP_DECLARE_SIMD()
DIFF src/develop/imageop.h:641 -> moved file -> src/common/darktable.h:1112 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| static inline void copy_pixel_nontemporal(
    new| static inline void copy_pixel_nontemporal(float *const __restrict__ out,
ENDS-SAME src/develop/imageop.h:690-710 -> moved file -> src/common/darktable.h:1160-1181 ours=crates/lightamer-blend/src/blendif.rs
    old| static inline unsigned int dt_mm_enable_flush_zero()
    new| static inline unsigned int dt_mm_enable_flush_zero()
ENDS-SAME src/develop/imageop.h:690-710 -> moved file -> src/common/darktable.h:1160-1181 ours=crates/lightamer-oracle/csrc/blendif_lab_tu.c
    old| static inline unsigned int dt_mm_enable_flush_zero()
    new| static inline unsigned int dt_mm_enable_flush_zero()
OLD-EMPTY src/common/darktable.h:811->795 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| 
    new| static inline void dt_get_times(dt_times_t *t)
OLD-EMPTY src/common/math.h:72->61 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| 
    new| #define M_PI_F 3.14159265358979323846f
OLD-EMPTY src/develop/imageop_math.h:160->149 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| 
    new| static inline void dt_iop_alpha_copy(const void *const ivoid,
OLD-EMPTY src/develop/imageop_math.h:160->149 ours=crates/lightamer-oracle/stubs/stubs.c
    old| 
    new| static inline void dt_iop_alpha_copy(const void *const ivoid,
DIFF src/develop/imageop_math.h:173-191->162-180 ours=crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs
    old| {
    new| static inline int FC(const size_t row, const size_t col, const uint32_t filters)
DIFF src/develop/imageop_math.h:91-108->80-97 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| /** x-trans sensor downscaling */
    new| void dt_iop_clip_and_zoom_demosaic_passthrough_monochrome_f(float *out, const float *const in,
--- lines naming no single file (manual): 0 ---
=== part 2: untouched anchors in upstream files that changed ===
untouched triples: 961; naming a changed file: 341; stale (first line differs): 153
--- stale by our file ---
     33 crates/lightamer-oracle/stubs/dt_shim.h
     11 crates/lightamer-iop-geom/src/modules/flip/mod.rs
     11 crates/lightamer-iop-geom/src/modules/ashift/mod.rs
     10 crates/lightamer-color/src/profile.rs
      7 crates/lightamer-blend/src/mask.rs
      5 crates/lightamer-pipeline/src/chain.rs
      5 crates/lightamer-oracle/csrc/chain.c
      5 crates/lightamer-oracle/README.md
      5 crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs
      4 docs/PIPELINE.md
      4 crates/lightamer-iop-color/src/modules/colorin/mod.rs
      3 crates/lightamer-oracle/src/lib.rs
      3 crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs
      3 crates/lightamer-iop-display/src/modules/highlights/segments.rs
      3 crates/lightamer-iop-display/src/modules/highlights/laplacian.rs
      3 crates/lightamer-decode/src/pipe.rs
      3 crates/lightamer-color/src/transform.rs
      2 docs/ORACLE-BASELINE.md
      2 docs/LICENSE-AUDIT.md
      2 crates/lightamer-oracle/stubs/stubs.c
      2 crates/lightamer-oracle/csrc/lens_tu.cpp
      2 crates/lightamer-oracle/csrc/exposure_tu.c
      2 crates/lightamer-oracle/csrc/blendif_lab_tu.c
      2 crates/lightamer-iop-geom/src/modules/crop/mod.rs
      2 crates/lightamer-iop-display/src/modules/dither/mod.rs
      2 crates/lightamer-iop-color/src/modules/temperature/mod.rs
      2 crates/lightamer-blend/src/path.rs
      1 crates/lightamer-raster/src/interpolation.rs
      1 crates/lightamer-raster/src/gaussian.rs
      1 crates/lightamer-pipeline/tests/mask_transform.rs
      1 crates/lightamer-pipeline/src/render.rs
      1 crates/lightamer-pipeline/src/cache.rs
      1 crates/lightamer-oracle/csrc/flip_tu.c
      1 crates/lightamer-iop-traits/src/roi.rs
      1 crates/lightamer-iop-traits/src/module.rs
      1 crates/lightamer-iop-raw/src/modules/demosaic/mod.rs
      1 crates/lightamer-iop-geom/tests/ashift_oracle.rs
      1 crates/lightamer-iop-geom/src/modules/lens/mod.rs
      1 crates/lightamer-iop-color/src/modules/colorout/mod.rs
      1 crates/lightamer-decode/src/facts.rs
      1 crates/lightamer-decode/src/exif.rs
      1 crates/lightamer-color/src/lab.rs
--- stale list ---
crates/lightamer-blend/src/mask.rs|src/common/math.h|86-87
    old| // functions to check for non-finite values
    new| // also does not force promotion of floats to doubles, but will use the type of its argument
    text now at new-pin lines: 97
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|4212-4224
    old|     {
    new| gboolean dt_dev_distort_transform_plus(dt_develop_t *dev,
    text now at new-pin lines: 74,108,128,186,200,212,218,223,228,233,238,244,251,264,296,302,305,317,324,327,338,348,360,363,376,379,402,405,415,418,429,471,490,505,508,540,542,552,565,570,572,578,597,604,611,623,635,64
crates/lightamer-blend/src/mask.rs|src/develop/masks.h|1846-1851
    old| {
    new| int dt_masks_roundup(const int num, const int mult)
    text now at new-pin lines: 37,61,142,156,172,178,184,191,201,207,215,224,233,241,254,256,259,268,278,290,301,311,326,349,362,367,515,533,540,552,560,570,715,862,923,974,986,1387,1503,1506,1514,1528,1533,1541,1551,155
crates/lightamer-blend/src/mask.rs|src/develop/pixelpipe_hb.c|4060
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-blend/src/mask.rs|src/develop/develop.c|4227-4239
    old| }
    new| gboolean dt_dev_distort_backtransform_plus(dt_develop_t *dev,
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-blend/src/mask.rs|src/develop/masks/path.c|5466
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-blend/src/path.rs|src/common/math.h|443-449
    old|       and might not be exact.
    new| // a faster, vectorizable version of hypotf() when we know that there
    text now at new-pin lines: 454
crates/lightamer-blend/src/path.rs|src/develop/masks/path.c|5466-5826
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-color/src/lab.rs|src/common/colorspaces_inline_conversions.h|49
    old|   // last component ins shuffle taken from 1st component of Lab to make sure it is not nan, so it will become
    new| static const dt_aligned_pixel_t d50 = { 0.9642f, 1.0f, 0.8249f };
    text now at new-pin lines: none
crates/lightamer-color/src/profile.rs|src/iop/colorin.c|67
    old| // grid of the LittleCMS transform baked for the GPU, see _bake_clut()
    new| #define LUT_SAMPLES 0x10000
    text now at new-pin lines: 68
crates/lightamer-color/src/profile.rs|src/common/colorspaces_inline_conversions.h|713-716
    old|   {
    new| static inline float dt_camera_rgb_luminance(const dt_aligned_pixel_t rgb)
    text now at new-pin lines: 28,41,49,50,54,59,66,67,68,71,77,81,89,98,99,100,101,102,121,125,126,127,128,152,153,165,166,178,189,204,211,225,234,243,252,268,281,290,297,307,310,311,312,313,321,327,332,336,345,347,348,
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|335-346
    old|   const float f = ft - t;
    new| static inline float extrapolate_lut(const float *const lut,
    text now at new-pin lines: 342
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|368-381
    old| }
    new|   {
    text now at new-pin lines: 58,260,273,346,354,374,375,387,393,394,405,411,412,421,431,453,460,480,483,502,505,528,532,533,547,551,567,573,581,582,588,596,597,605
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|378-394
    old|     copy_pixel(out, in);
    new| static inline void dt_ioppr_decode_rgb(const float *const in,
    text now at new-pin lines: 385,403
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|396-412
    old|     copy_pixel(out, in);
    new| static inline void dt_ioppr_encode_rgb(const float *const in,
    text now at new-pin lines: 385,403
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|437-460
    old|   float luminance = 0.f;
    new| static inline float dt_ioppr_get_rgb_matrix_luminance(const dt_aligned_pixel_t rgb,
    text now at new-pin lines: 444
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|576-588
    old|   dt_aligned_pixel_t linear, xyz;
    new| static inline float dt_ioppr_compensate_middle_grey
    text now at new-pin lines: 583
crates/lightamer-color/src/profile.rs|src/common/iop_profile.h|591-605
    old| 
    new| static inline float dt_ioppr_uncompensate_middle_grey
    text now at new-pin lines: 599
crates/lightamer-color/src/profile.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-color/src/transform.rs|src/common/iop_profile.c|1232-1242
    old|    float *const image_out,
    new| static inline gboolean _same_content(const dt_iop_order_iccprofile_info_t *const a,
    text now at new-pin lines: 57,88,172,265,300,346,364,382,1150,1245
crates/lightamer-color/src/transform.rs|src/common/iop_profile.c|1243-1297
    old|   {
    new| void dt_ioppr_transform_image_colorspace_rgb
    text now at new-pin lines: 39,47,49,60,66,71,74,93,107,110,121,142,149,178,188,196,209,220,238,249,272,276,283,290,305,318,320,321,324,327,328,329,349,353,367,371,386,393,412,415,420,435,449,459,461,478,487,504,517,5
crates/lightamer-color/src/transform.rs|src/common/iop_profile.h|423-431
    old|        + profile->matrix_in[1][2] * linear[2];
    new| static inline float dt_ioppr_rgb_luminance(const float *const rgb,
    text now at new-pin lines: 430
crates/lightamer-decode/src/exif.rs|src/common/image.c|2572
    old|   img->print_timestamp = 0;
    new|   img->orientation = ORIENTATION_NULL;
    text now at new-pin lines: 2577
crates/lightamer-decode/src/facts.rs|src/common/math.h|446
    old|   const float c47  = 0x1.79797ap-3f;
    new| static inline float dt_fast_hypotf(const float x, const float y)
    text now at new-pin lines: 457
crates/lightamer-decode/src/pipe.rs|src/iop/demosaic.c|1954
    old|   gtk_widget_set_visible(g->median_thrs, bayer && isppg);
    new|       img->flags |= DT_IMAGE_MONOCHROME_BAYER;
    text now at new-pin lines: 1941
crates/lightamer-decode/src/pipe.rs|src/common/image.c|2614
    old|   img->geoloc.elevation = NAN;
    new|   img->exif_iso = 0;
    text now at new-pin lines: 2619
crates/lightamer-decode/src/pipe.rs|src/common/image.c|2633
    old|   img->wb_coeffs[2] = NAN;
    new|   img->linear_response_limit = 1.0f;
    text now at new-pin lines: 2638
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1064-1085
    old| {
    new| static inline void _apply_blue_mapping(const float *const in, float *const out)
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1745-1889
    old|     piece->enabled = TRUE;
    new|   if(!dt_pipe_is_image_final(piece->pipe))
    text now at new-pin lines: 1746
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|1958-1976
    old|       d->xform_cam_nrgb = NULL;
    new|       cmsDeleteTransform(d->xform_cam_nrgb);
    text now at new-pin lines: 1719,1959,2056,2076
crates/lightamer-iop-color/src/modules/colorin/mod.rs|src/iop/colorin.c|2162-2413
    old| {
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-iop-color/src/modules/colorout/mod.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-color/src/modules/temperature/mod.rs|src/develop/develop.c|4494-4500
    old| 
    new| gboolean dt_dev_equal_chroma(const float *f, const double *d)
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-color/src/modules/temperature/mod.rs|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-display/src/modules/dither/mod.rs|src/common/math.h|424-432
    old|   float f;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 234,235,435,493,509
crates/lightamer-iop-display/src/modules/dither/mod.rs|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-display/src/modules/highlights/laplacian.rs|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|451-464
    old|                 + c162 * (p[-w] - p[w]);
    new| static inline float scharr_gradient(const float *p, const int w)
    text now at new-pin lines: 462
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-iop-display/src/modules/highlights/segments.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1042-1056
    old|   return(feqf(data->rotation, 0.0f, eps) &&
    new| static inline gboolean _isneutral(const dt_iop_ashift_data_t *data)
    text now at new-pin lines: 1047
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1199-1267
    old|   const dt_iop_ashift_data_t *data = piece->data;
    new| void modify_roi_out(dt_iop_module_t *self,
    text now at new-pin lines: 1204,1275,3503
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|1270-1342
    old|   const dt_iop_ashift_data_t *data = piece->data;
    new| void modify_roi_in(dt_iop_module_t *self,
    text now at new-pin lines: 1204,1275,3503
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|3496-3603
    old|              const dt_iop_roi_t *const roi_out)
    new| void process(dt_iop_module_t *self,
    text now at new-pin lines: 1139,3501,3611
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|5617-5655
    old| 
    new| void commit_params(dt_iop_module_t *self,
    text now at new-pin lines: 5319,5336,5386,5436,5489,5567,5890,5920
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|5686-5719
    old| 
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 5636
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/iop/ashift.c|811-1037
    old|                         const float shift_h,
    new| #define MAT3SWAP(a, b) { float (*tmp)[3] = (a); (a) = (b); (b) = tmp; }
    text now at new-pin lines: 816
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|255-268
    old|   }
    new| static inline void mat3mulv(float *const __restrict__ dest,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|269-288
    old|     {
    new| // multiply two 3x3 matrices
    text now at new-pin lines: 35,40,114,119,124,129,144,150,157,168,188,196,221,227,233,234,235,248,258,260,276,278,280,297,299,301,315,323,342,352,356,362,397,405,416,426,434,447,452,470,486,488,492,504,508,519,527,535
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-iop-geom/src/modules/ashift/mod.rs|src/common/math.h|834-837
    old|   for_four_channels(c)
    new| static inline float deg2radf(const float deg)
    text now at new-pin lines: 520,528,536,544,556,566,585,626,631,637,643,672,818,821,824,826
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|149-152
    old|   return fmaf(y - x, a, x);
    new| static inline float sqrf(const float a)
    text now at new-pin lines: 160
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|360-393
    old|   float p3 = MIN(p[3], p4);
    new| DT_OMP_DECLARE_SIMD(aligned(p:16))
    text now at new-pin lines: 371
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs|src/common/math.h|360-393
    old|   float p3 = MIN(p[3], p4);
    new| DT_OMP_DECLARE_SIMD(aligned(p:16))
    text now at new-pin lines: 371
crates/lightamer-iop-geom/src/modules/crop/mod.rs|src/common/image.c|1510-1515
    old| }
    new| float dt_image_get_sensor_ratio(const dt_image_t *img)
    text now at new-pin lines: 68,75,82,89,119,123,140,155,160,171,177,181,186,192,200,220,227,241,242,243,247,252,259,265,270,277,285,305,307,309,316,331,334,351,355,358,380,381,386,388,399,413,414,434,439,446,447,460,4
crates/lightamer-iop-geom/src/modules/crop/mod.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|183-212
    old| static void backtransform(const int32_t *x,
    new|     return n;
    text now at new-pin lines: none
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|214-247
    old| gboolean distort_transform(dt_iop_module_t *self,
    new|   a->w = _size(full, roi_out->scale);
    text now at new-pin lines: 292
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|249-281
    old| gboolean distort_backtransform(dt_iop_module_t *self,
    new|        && fabsf(fpiece->buf_in.height / piece->iscale - piece->buf_in.height) <= 1.0f)
    text now at new-pin lines: 330
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|299-313
    old| void modify_roi_out(dt_iop_module_t *self,
    new|   // nothing to be done if parameters are set to neutral values (no flip or swap)
    text now at new-pin lines: 384
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|315-350
    old| void modify_roi_in(dt_iop_module_t *self,
    new|       y = my - points[i + 1];
    text now at new-pin lines: 400
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|354-370
    old| void process(dt_iop_module_t *self,
    new|       x = points[i];
    text now at new-pin lines: 420
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|410-425
    old| void commit_params(dt_iop_module_t *self,
    new|   _axis(piece, d->orientation, roi_out, FALSE, &ay);
    text now at new-pin lines: 483
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|423-424
    old|   if(d->orientation == ORIENTATION_NONE)
    new|              void *const ovoid,
    text now at new-pin lines: 496
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|479-486
    old| void reload_defaults(dt_iop_module_t *self)
    new|   free(self->data);
    text now at new-pin lines: 552
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|57-61
    old| static void get_corner(const int32_t *aabb, const int i, int32_t *p)
    new| {
    text now at new-pin lines: none
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|63-69
    old| static void adjust_aabb(const int32_t *p, int32_t *aabb)
    new|   return _("rotation|flip|mirror");
    text now at new-pin lines: none
crates/lightamer-iop-geom/src/modules/lens/mod.rs|src/iop/lens.cc|2026-2027
    old| 
    new|   const float orig_w = roi_in->scale * piece->buf_in.width;
    text now at new-pin lines: 1430,1867,1908,1953,2030
crates/lightamer-iop-geom/tests/ashift_oracle.rs|src/iop/ashift.c|1254
    old|       dt_control_log
    new|   {
    text now at new-pin lines: 1259,2864,3276,3284,3296,3327,3373,3470,3477,4997
crates/lightamer-iop-raw/src/modules/demosaic/mod.rs|src/iop/demosaic.c|1829-1860
    old| }
    new| void reload_defaults(dt_iop_module_t *self)
    text now at new-pin lines: 78,114,115,123,133,142,174,201,283,301,311,326,351,360,365,370,377,403,421,437,452,462,470,485,496,507,524,539,554,571,574,581,588,601,604,614,628,727,733,756,768,787,807,856,861,866,868,88
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/darktable.h|302
    old| #define DT_FDC_TS 122
    new| #define DT_RCD_TILESIZE 112
    text now at new-pin lines: 318
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/math.h|148-161
    old|   if(a == 1.0f) return y;
    new| // We don't want to use the SIMD version sqf() in cases we might access unaligned memory
    text now at new-pin lines: 159
crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs|src/common/math.h|154-161
    old|    data/kernels/common.h, so CPU and OpenCL weights agree bit for bit in
    new| static inline float mixf(const float x,
    text now at new-pin lines: 165
crates/lightamer-iop-traits/src/module.rs|src/develop/imageop.c|1558-1589
    old|     // report if reload_defaults was called unnecessarily => this
    new| void dt_iop_reload_defaults(dt_iop_module_t *module)
    text now at new-pin lines: 1565
crates/lightamer-iop-traits/src/roi.rs|src/develop/pixelpipe_hb.c|4060-4098
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-oracle/README.md|src/common/colorspaces_inline_conversions.h|689-702
    old|     RGB[1] = min;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 575,581
crates/lightamer-oracle/README.md|src/common/darktable.h|933-946
    old| static inline GList *g_list_next_bounded(GList *list)
    new| static inline gboolean g_list_shorter_than(const GList *list,
    text now at new-pin lines: 949
crates/lightamer-oracle/README.md|src/common/math.h|141-146
    old| }
    new| static inline gboolean feqf(const float v1,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-oracle/README.md|src/iop/lens.cc|3934
    old|   if(g)
    new|   }
    text now at new-pin lines: 3937
crates/lightamer-oracle/README.md|src/develop/pixelpipe_hb.c|4072
    old| 
    new|     piece->buf_in = roi_in;
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/csrc/blendif_lab_tu.c|src/common/colorspaces_inline_conversions.h|689-702
    old|     RGB[1] = min;
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 575,581
crates/lightamer-oracle/csrc/blendif_lab_tu.c|src/common/math.h|69
    old| #endif
    new| #define M_SQRT2_F 1.41421356237309504880f
    text now at new-pin lines: 54,59,62,66,70,76,80,111,135,431,583,658,698
crates/lightamer-oracle/csrc/chain.c|src/iop/demosaic.c|576-581
    old|     return 0;
    new| dt_iop_colorspace_type_t input_colorspace(dt_iop_module_t *self,
    text now at new-pin lines: 484,506,523,538,553,570
crates/lightamer-oracle/csrc/chain.c|src/iop/demosaic.c|583-587
    old|                                           dt_dev_pixelpipe_t *pipe,
    new| dt_iop_colorspace_type_t output_colorspace(dt_iop_module_t *self,
    text now at new-pin lines: 373,577,584,1725,1818,1823
crates/lightamer-oracle/csrc/chain.c|src/common/image.c|2257
    old|     dt_image_cache_write_release(img, DT_IMAGE_CACHE_RELAXED);
    new|   {
    text now at new-pin lines: 2182,2262,2444,2849,3314,3445
crates/lightamer-oracle/csrc/chain.c|src/develop/pixelpipe_hb.c|4072
    old| 
    new|     piece->buf_in = roi_in;
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/csrc/chain.c|src/common/image.c|2237
    old|       supported = 1;
    new|   }
    text now at new-pin lines: 2242
crates/lightamer-oracle/csrc/exposure_tu.c|src/common/colorspaces_inline_conversions.h|690
    old|     RGB[2] = top;
    new| static inline void dt_Lab_2_LCH(const dt_aligned_pixel_t Lab, dt_aligned_pixel_t LCH)
    text now at new-pin lines: 570,576
crates/lightamer-oracle/csrc/exposure_tu.c|src/common/iop_profile.h|576
    old|   dt_aligned_pixel_t linear, xyz;
    new| static inline float dt_ioppr_compensate_middle_grey
    text now at new-pin lines: 583
crates/lightamer-oracle/csrc/flip_tu.c|src/iop/flip.c|231
    old|       x = piece->buf_in.width - points[i];
    new|     return;
    text now at new-pin lines: none
crates/lightamer-oracle/csrc/lens_tu.cpp|src/iop/lens.cc|2882
    old|                               dt_dev_pixelpipe_iop_t *piece)
    new| static void _commit_params_md(dt_iop_module_t *self,
    text now at new-pin lines: 325,2126,2885,2936,3627,3677,3684
crates/lightamer-oracle/csrc/lens_tu.cpp|src/iop/lens.cc|3934
    old|   if(g)
    new|   }
    text now at new-pin lines: 3937
crates/lightamer-oracle/src/lib.rs|src/iop/colorin.c|84-95
    old| {
    new| typedef struct dt_iop_colorin_params_t
    text now at new-pin lines: 76,85,98,105,113,146,151,161,166,173,180,182,193,200,202,226,230,231,232,241,256,260,271,274,276,279,285,299,312,328,337,342,348,351,357,375,377,391,393,430,448,450,488,506,508,547,565,567,
crates/lightamer-oracle/src/lib.rs|src/iop/demosaic.c|1731
    old|   free(self->data);
    new|   const gboolean true_monochrome = dt_image_is_mono_sraw(img);
    text now at new-pin lines: 1718
crates/lightamer-oracle/src/lib.rs|src/develop/masks/path.c|5466-5826
    old| // prerequisite: 'buffer' is all zeros, unless extent is given
    new| static int _path_get_mask_roi(const dt_iop_module_t *const module,
    text now at new-pin lines: 5465
crates/lightamer-oracle/stubs/dt_shim.h|src/iop/flip.c|412-412
    old|                    dt_dev_pixelpipe_t *pipe,
    new|   roi_in->x = ax.lo;
    text now at new-pin lines: 83,485,501,508
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|516-538
    old| }
    new| static inline void dt_vector_min(dt_aligned_pixel_t min,
    text now at new-pin lines: 37,42,116,121,126,131,146,152,161,181,193,218,223,229,234,235,244,250,266,267,286,287,288,307,308,309,318,335,347,354,358,393,399,410,421,432,437,449,464,482,486,495,498,511,514,522,530,538
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|1006
    old| 
    new| #define dt_unreachable_codepath() \
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|171
    old| #endif
    new| #if __has_attribute(target_clones) \
    text now at new-pin lines: 27,34,39,52,69,75,80,102,103,104,115,116,128,143,154,163,164,187,260,271,282,287,303,307,311,315,319,374,538,556,686,825,834,843,1032,1123,1142,1143,1157,1191,1193
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|197
    old| #define DT_OPENCL_OPTION_FAST_TILE 2    // --opencl-tiling:   use OpenCL tiling mode (debugging session)
    new| #define dt_is_valid_imgid(n) ((n) > NO_IMGID)
    text now at new-pin lines: 213
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|200
    old| #define DT_OPENCL_OPTION_NOFAST_TILE 16 // --opencl-notiling: disable OpenCL fast tiling mode (debugging session)
    new|   A dt_mask_id_t can be
    text now at new-pin lines: 216
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|205
    old| #define BLEND_RASTER_ID (0)
    new| 
    text now at new-pin lines: 221
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|206
    old| // testing for a valid form
    new| #define DT_DEVICE_CPU -1
    text now at new-pin lines: 222
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|322
    old| #define DT_IN_GUI_UPDATE() (dt_atomic_get_int(&darktable.gui->reset)>0)
    new| #define CLAMPS(A, L, H) ((A) > (L) ? ((A) < (H) ? (A) : (H)) : (L))
    text now at new-pin lines: 338
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|402
    old| 
    new|   DT_DEBUG_IMAGEIO        = 1 << 18,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|407
    old| 
    new|   DT_DEBUG_TILING         = 1 << 23,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|408
    old| typedef struct dt_sys_resources_t
    new|   DT_DEBUG_VERBOSE        = 1 << 24,
    text now at new-pin lines: 424
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|424-432
    old| } dt_backthumb_t;
    new| typedef struct dt_sys_resources_t
    text now at new-pin lines: 440
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|465
    old|   const struct dt_database_t *db;
    new|   int32_t unmuted;
    text now at new-pin lines: 481
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|472
    old|   struct dt_imageio_t *imageio;
    new|   struct dt_develop_t *develop;
    text now at new-pin lines: 488
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|511
    old|   int gui_running;		// atomic, access with g_atomic_int_*()
    new|   char *dump_pfm_module;
    text now at new-pin lines: 527
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|538-542
    old| #ifdef _WIN32
    new| #endif
    text now at new-pin lines: 48,554,676
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|573-574
    old|                       const int width,
    new| #define dt_print_pipe(thread, title, pipe, module, device, roi_in, roi_out, ...) \
    text now at new-pin lines: 589,600,607,616
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|584
    old|                  const int width,
    new| size_t dt_get_available_mem();
    text now at new-pin lines: 589,600,607,616
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|598-603
    old|                           const float *a,
    new| void dt_dump_pfm(const char *filename,
    text now at new-pin lines: 614
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|621
    old| 
    new| void *dt_alloc_aligned(const size_t size);
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|683-684
    old| 
    new| #else
    text now at new-pin lines: 700
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|769-772
    old|   return ru.ru_utime.tv_sec + ru.ru_utime.tv_usec * (1.0 / 1000000.0);
    new| static inline double dt_get_debug_wtime(void)
    text now at new-pin lines: 785
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|811
    old| 
    new| void dt_show_times_f(const dt_times_t *start,
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|848
    old| // a multiple of the cache line size.  Returns a pointer to the
    new| typedef uint64_t dt_hash_t;
    text now at new-pin lines: 864
crates/lightamer-oracle/stubs/dt_shim.h|src/common/iop_profile.c|1148
    old|   {
    new| void dt_ioppr_transform_image_colorspace(struct dt_iop_module_t *self,
    text now at new-pin lines: 39,47,49,60,66,71,74,93,107,110,121,142,149,178,188,196,209,220,238,249,272,276,283,290,305,318,320,321,324,327,328,329,349,353,367,371,386,393,412,415,420,435,449,459,461,478,487,504,517,5
crates/lightamer-oracle/stubs/dt_shim.h|src/common/iop_profile.c|968
    old|     color_profile = dt_ioppr_get_pipe_output_profile_info(pipe);
    new| dt_iop_order_iccprofile_info_t *dt_ioppr_get_pipe_current_profile_info(const dt_iop_module_t *module,
    text now at new-pin lines: 981
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|72
    old| 
    new| #define DT_2PI_F 6.28318530717958647693f
    text now at new-pin lines: 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59,60,61,62,63,64,65,66,
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|87
    old| // with -ffinite-math-only, the compiler is free to elide checks based
    new| #define CLIP(x) (((x) >= 0) ? ((x) <= 1 ? (x) : 1) : 0)
    text now at new-pin lines: 98
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.c|4560
    old| {
    new| const char *dt_iop_get_instance_id(const dt_iop_module_t *module)
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-oracle/stubs/dt_shim.h|src/develop/imageop.c|4655
    old| {
    new| gboolean dt_iop_have_required_input_format(const int req_ch,
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-oracle/stubs/dt_shim.h|src/iop/demosaic.c|329-334
    old|     return _get_thumb_quality(pipe->final_width, pipe->final_height);
    new| void amaze_demosaic(const float *const in,
    text now at new-pin lines: 323
crates/lightamer-oracle/stubs/stubs.c|src/develop/imageop.c|2875-2882
    old| }
    new| gboolean dt_iop_has_focus(const dt_iop_module_t *module)
    text now at new-pin lines: 75,80,91,92,93,94,95,96,97,106,114,122,129,136,143,150,155,160,165,173,180,187,195,214,219,223,227,231,236,299,308,309,321,324,325,361,366,371,396,440,442,462,465,473,496,506,508,524,533,54
crates/lightamer-oracle/stubs/stubs.c|src/develop/imageop.c|4721
    old|   return _iop_modify_roi_in != module->modify_roi_in;
    new| gboolean dt_iop_module_modifies_roi_out(const dt_iop_module_t *module)
    text now at new-pin lines: 4728
crates/lightamer-pipeline/src/cache.rs|src/develop/imageop.c|2569-2602
    old|     phash = dt_hash(phash, &module->instance, sizeof(int32_t));
    new|   module->commit_params(module, params, pipe, piece);
    text now at new-pin lines: 2576
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3277
    old|   }
    new|         transform(module, piece, points, points_count);
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|3293
    old| // once the image fills the viewport, e.g. at fit):
    new|         transform(module, piece, points, points_count);
    text now at new-pin lines: 3371
crates/lightamer-pipeline/src/chain.rs|src/develop/develop.c|4227-4239
    old| }
    new| gboolean dt_dev_distort_backtransform_plus(dt_develop_t *dev,
    text now at new-pin lines: 133,134,182,205,209,221,226,231,236,242,248,256,267,286,299,310,314,321,332,335,345,356,370,372,382,399,410,412,421,423,465,497,500,512,537,545,559,562,575,581,582,594,607,614,620,631,638,6
crates/lightamer-pipeline/src/chain.rs|src/develop/pixelpipe_hb.c|4060-4098
    old|   dt_pthread_mutex_lock(&pipe->busy_mutex);
    new|   dt_iop_roi_t roi_in = (dt_iop_roi_t){ 0, 0, width_in, height_in, 1.0f };
    text now at new-pin lines: 480,533,849,945,3755,3801,3943,4059
crates/lightamer-pipeline/src/render.rs|src/develop/imageop.c|2549-2551
    old|   {
    new|   // register if module allows tiling, commit_params can overwrite this.
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
crates/lightamer-pipeline/tests/mask_transform.rs|src/iop/flip.c|249-281
    old| gboolean distort_backtransform(dt_iop_module_t *self,
    new|        && fabsf(fpiece->buf_in.height / piece->iscale - piece->buf_in.height) <= 1.0f)
    text now at new-pin lines: 330
crates/lightamer-raster/src/gaussian.rs|src/common/math.h|94
    old| // a side-effect, these functions will not be inlined even though we
    new| #define CLAMPF(a, mn, mx) ((a) >= (mn) ? ((a) <= (mx) ? (a) : (mx)) : (mn))
    text now at new-pin lines: 105
crates/lightamer-raster/src/interpolation.rs|src/common/math.h|809-830
    old|  * </ul>
    new| static inline void dt_vector_sin(const dt_aligned_pixel_t arg,
    text now at new-pin lines: 805
docs/LICENSE-AUDIT.md|src/develop/imageop.c|1552-1575
    old| {
    new| 
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
docs/LICENSE-AUDIT.md|src/common/math.h|184-207
    old| static inline float hypotf_refined(const float x, const float y)
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 195
docs/ORACLE-BASELINE.md|src/common/math.h|86-87
    old| // functions to check for non-finite values
    new| // also does not force promotion of floats to doubles, but will use the type of its argument
    text now at new-pin lines: 97
docs/ORACLE-BASELINE.md|src/common/image.c|1510-1515
    old| }
    new| float dt_image_get_sensor_ratio(const dt_image_t *img)
    text now at new-pin lines: 68,75,82,89,119,123,140,155,160,171,177,181,186,192,200,220,227,241,242,243,247,252,259,265,270,277,285,305,307,309,316,331,334,351,355,358,380,381,386,388,399,413,414,434,439,446,447,460,4
docs/PIPELINE.md|src/develop/imageop.c|2569-2602
    old|     phash = dt_hash(phash, &module->instance, sizeof(int32_t));
    new|   module->commit_params(module, params, pipe, piece);
    text now at new-pin lines: 2576
docs/PIPELINE.md|src/develop/develop.c|3229-3299
    old| // beyond the canvas to reach mask handles that lie outside it.
    new| static gboolean _dev_distort_transform_locked(dt_develop_t *dev,
    text now at new-pin lines: 3307
docs/PIPELINE.md|src/develop/imageop.c|1559-1582
    old|     // should be considered a bug the whole point of reload_defaults
    new| {
    text now at new-pin lines: 1566
docs/PIPELINE.md|src/develop/imageop.c|2549-2551
    old|   {
    new|   // register if module allows tiling, commit_params can overwrite this.
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
```

## 附录 B：`9f2c22cb..12b8a3b5` 的 `summary.txt`（收割清单复现，运行时 HEAD = `12b8a3b5`，part 2 只看后半）

```text
=== part 1: moved anchors (range 9f2c22cb..HEAD) ===
unique (file, old, new): 152
      3 DIFF
      9 ENDS-SAME
      1 OLD-EMPTY
    139 SAME
--- not SAME ---
ENDS-SAME src/iop/ashift.c:3491-3623->3496-3603 ours=crates/lightamer-iop-geom/src/modules/ashift/mod.rs
    old| void process(dt_iop_module_t *self,
    new| void process(dt_iop_module_t *self,
ENDS-SAME src/iop/colorin.c:1063-1084->1064-1085 ours=crates/lightamer-iop-color/src/modules/colorin/mod.rs
    old| static inline void _apply_blue_mapping(const float *const in, float *const out)
    new| static inline void _apply_blue_mapping(const float *const in, float *const out)
ENDS-SAME src/common/colorspaces_inline_conversions.h:803-816->689-702 ours=crates/lightamer-oracle/README.md
    old| DT_OMP_DECLARE_SIMD()
    new| DT_OMP_DECLARE_SIMD()
DIFF src/iop/flip.c:338-339->412-412 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old|     backtransform(p, o, d->orientation, piece->buf_out.width * roi_out->scale,
    new|   roi_in->x = ax.lo;
ENDS-SAME src/develop/masks/path.c:5431-5463->5431-5462 ours=crates/lightamer-blend/src/path.rs
    old| static void _path_falloff_roi(float *buffer,
    new| static void _path_falloff_roi(float *buffer,
ENDS-SAME src/common/colorspaces_inline_conversions.h:803-816->689-702 ours=crates/lightamer-oracle/csrc/blendif_lab_tu.c
    old| DT_OMP_DECLARE_SIMD()
    new| DT_OMP_DECLARE_SIMD()
DIFF src/common/darktable.h:165->197 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| #define __DT_CLONE_TARGETS__ __attribute__((target_clones("default","cpu=power9")))
    new| #define dt_is_valid_imgid(n) ((n) > NO_IMGID)
OLD-EMPTY src/common/darktable.h:189->205 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| 
    new| 
DIFF src/develop/imageop.h:641 -> moved file -> src/common/darktable.h:1112 ours=crates/lightamer-oracle/stubs/dt_shim.h
    old| static inline void copy_pixel_nontemporal(
    new| static inline void copy_pixel_nontemporal(float *const __restrict__ out,
ENDS-SAME src/develop/imageop.h:690-710 -> moved file -> src/common/darktable.h:1160-1181 ours=crates/lightamer-blend/src/blendif.rs
    old| static inline unsigned int dt_mm_enable_flush_zero()
    new| static inline unsigned int dt_mm_enable_flush_zero()
ENDS-SAME src/develop/imageop.h:690-710 -> moved file -> src/common/darktable.h:1160-1181 ours=crates/lightamer-oracle/csrc/blendif_lab_tu.c
    old| static inline unsigned int dt_mm_enable_flush_zero()
    new| static inline unsigned int dt_mm_enable_flush_zero()
ENDS-SAME src/common/math.h:813-838->809-830 ours=crates/lightamer-raster/src/interpolation.rs
    old| static inline void dt_vector_sin(const dt_aligned_pixel_t arg,
    new| static inline void dt_vector_sin(const dt_aligned_pixel_t arg,
ENDS-SAME src/develop/masks/path.c:5430-5463->5430-5462 ours=crates/lightamer-oracle/src/lib.rs
    old| /** we write a falloff segment respecting limits of buffer */
    new| /** we write a falloff segment respecting limits of buffer */
--- lines naming no single file (manual): 124 ---
=== part 2: untouched anchors in upstream files that changed ===
untouched triples: 832; naming a changed file: 199; stale (first line differs): 17
--- stale by our file ---
     11 crates/lightamer-iop-geom/src/modules/flip/mod.rs
      2 docs/LICENSE-AUDIT.md
      2 crates/lightamer-oracle/stubs/dt_shim.h
      1 crates/lightamer-pipeline/tests/mask_transform.rs
      1 crates/lightamer-oracle/csrc/flip_tu.c
--- stale list ---
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|183-212
    old| static void backtransform(const int32_t *x,
    new|     return n;
    text now at new-pin lines: none
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|214-247
    old| gboolean distort_transform(dt_iop_module_t *self,
    new|   a->w = _size(full, roi_out->scale);
    text now at new-pin lines: 292
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|249-281
    old| gboolean distort_backtransform(dt_iop_module_t *self,
    new|        && fabsf(fpiece->buf_in.height / piece->iscale - piece->buf_in.height) <= 1.0f)
    text now at new-pin lines: 330
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|299-313
    old| void modify_roi_out(dt_iop_module_t *self,
    new|   // nothing to be done if parameters are set to neutral values (no flip or swap)
    text now at new-pin lines: 384
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|315-350
    old| void modify_roi_in(dt_iop_module_t *self,
    new|       y = my - points[i + 1];
    text now at new-pin lines: 400
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|354-370
    old| void process(dt_iop_module_t *self,
    new|       x = points[i];
    text now at new-pin lines: 420
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|410-425
    old| void commit_params(dt_iop_module_t *self,
    new|   _axis(piece, d->orientation, roi_out, FALSE, &ay);
    text now at new-pin lines: 483
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|423-424
    old|   if(d->orientation == ORIENTATION_NONE)
    new|              void *const ovoid,
    text now at new-pin lines: 496
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|479-486
    old| void reload_defaults(dt_iop_module_t *self)
    new|   free(self->data);
    text now at new-pin lines: 552
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|57-61
    old| static void get_corner(const int32_t *aabb, const int i, int32_t *p)
    new| {
    text now at new-pin lines: none
crates/lightamer-iop-geom/src/modules/flip/mod.rs|src/iop/flip.c|63-69
    old| static void adjust_aabb(const int32_t *p, int32_t *aabb)
    new|   return _("rotation|flip|mirror");
    text now at new-pin lines: none
crates/lightamer-oracle/csrc/flip_tu.c|src/iop/flip.c|231
    old|       x = piece->buf_in.width - points[i];
    new|     return;
    text now at new-pin lines: none
crates/lightamer-oracle/stubs/dt_shim.h|src/common/darktable.h|795
    old| void dt_show_times_f(const dt_times_t *start,
    new| static inline void dt_get_times(dt_times_t *t)
    text now at new-pin lines: 811
crates/lightamer-oracle/stubs/dt_shim.h|src/common/math.h|61
    old| #define DT_2PI_F 6.28318530717958647693f
    new| #define M_PI_F 3.14159265358979323846f
    text now at new-pin lines: 72
crates/lightamer-pipeline/tests/mask_transform.rs|src/iop/flip.c|249-281
    old| gboolean distort_backtransform(dt_iop_module_t *self,
    new|        && fabsf(fpiece->buf_in.height / piece->iscale - piece->buf_in.height) <= 1.0f)
    text now at new-pin lines: 330
docs/LICENSE-AUDIT.md|src/develop/imageop.c|1552-1575
    old| {
    new| 
    text now at new-pin lines: 72,78,90,91,92,93,94,95,96,100,112,120,127,134,141,148,153,158,163,171,178,185,190,203,217,221,225,229,234,239,253,255,290,295,301,328,350,352,376,392,430,436,458,470,477,490,500,522,527,53
docs/LICENSE-AUDIT.md|src/common/math.h|184-207
    old| static inline float hypotf_refined(const float x, const float y)
    new| DT_OMP_DECLARE_SIMD()
    text now at new-pin lines: 195
```
