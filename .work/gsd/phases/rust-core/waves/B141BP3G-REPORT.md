# B14-1b′-3g — path 蒙版 ROI 光栅化的门加固

## 1. 结论头

**PASS（自审收下）**：门只增不改产品代码（`path.rs` 的 `#[cfg(test)]` 行以上、`mask.rs`、其它 crate `src/` 逐字节不变）；新门与对照架逐位相等。八处改坏钉住七处（#6 未钉，如实记 §4）；全套 `1540/0/61`（基线 1531/0/61，+9 新门）；静态门全绿。超盒 19+ 分钟（机器慢：build 9 分、全套 18 分、budget/doc 占 15 分钟），原因见 §9/§11。

基线（2026-12-10 上午，实测）：HEAD `55982e29`（任务书派发时 `8331b7ab`，其间多了三笔 docs/chore 提交，无产品改动，偏差见 §9）；`CI=1 Scripts/rust-test.sh` = 1531/0/61；`cargo test -p lightamer-pipeline --test path_oracle` = 17/17；`check-oracle-symbols` = 466。起点复核（§9）：八处改坏逐处重跑，现有门 17/17 全绿，与任务书 §1 一致。

## 2. 设计

### 2.1 路线

主路线 = 开发依赖 + crate 内单元测试（任务书 §2.2 主路线；RV-2 §2.3 第 75 条已把该形态列为 path 私有三函数的落地门；`xtask/src/layers.rs:81` 把 `lightamer-oracle` 登记为 `Class::Testkit`，`lightamer-pipeline` / `lightamer-iop-display` 已有同款 dev-dep 边，`cargo xtask layers` 会复核）。

回退线（仅当 `Cargo.lock` 的 diff 多出任务书 §0.5 那一行之外时触发）：撤掉 dev-dep，甲改走公开入口 `path_mask_roi` 的 ROI 级形状复刻三函数的 discriminator。触发条件明确，无中间态。回退代价已声明：公开入口正是八处全绿的来源，#1/#4/#5 若找不到 ROI 级 discriminator 则记「未钉 + 已搜族规模」，不降标准硬造（设计评审 #3）。

产品代码零改的执行纪律（任务书 §0.3）：新门若与对照架不等 = 停在干净提交点报告，不修产品、不把门改成容差、不删夹具。测试代码里不留绕开的口子：甲/乙一切比较走 `to_bits`（浮点）与整数直接比，无容差函数。

### 2.2 对照架胶水

三个包装挂在 `mask_path_tu.c` 的 `oracle_mask_path_roi` 之后，只转调同 TU 的逐字片段函数，不复制逻辑：

```c
int oracle_mask_path_crop_to_roi(float *path, int point_count,
                                 float xmin, float xmax, float ymin, float ymax)
{ return _path_crop_to_roi(path, point_count, xmin, xmax, ymin, ymax); }

void oracle_mask_path_bounding_box_raw(const float *points, const float *border,
                                       int nb_corner, int num_points, int num_borders,
                                       float out[4])
{ _path_bounding_box_raw(points, border, nb_corner, num_points, num_borders,
                         &out[0], &out[1], &out[2], &out[3]); }

void oracle_mask_path_falloff_roi(float *buffer, int *p0, int *p1, int bw, int bh)
{ _path_falloff_roi(buffer, p0, p1, bw, bh); }
```

三处与任务书字面的核对（以源码为准，任务书行号是塔台读数）：

- 包围盒输出指针顺序照 `.inc` 首 12 行（`x_min, x_max, y_min, y_max`），故 `out = {xmin, xmax, ymin, ymax}`，与 Rust 侧四元组同序。
- 羽化包装的形参用上游原样签名（`int *p0`，只读不写）。**与任务书字面差一处**：任务书写 `const int p0[2]`，上游是 `int *`；照上游写，不做 `const` 改写（verbatim TU 本来警告全关，但一字不改最干净）。
- 不另起 TU：三函数在 `mask_path_tu.c` 里是 `static`，包装必须同 TU 才能看见它们。

Rust 侧（`src/lib.rs`，`#[expect(unsafe_code)]` + `// SAFETY:` 注释照 `probe_mask_path_roi` 的写法，`unsafe extern "C"` 块只追加声明）：

- `probe_mask_path_crop_to_roi(path: &mut [f32], point_count: i32, xmin/xmax/ymin/ymax: f32) -> Result<c_int, OracleError>`：`point_count > 0` 且 `path.len() == 2 * point_count` 才调（packed 点数组，`[x, y]` 交错）。
- `probe_mask_path_bounding_box_raw(points/border: &[f32], nb_corner/num_points/num_borders: i32) -> Result<[f32; 4], OracleError>`：`points.len() == 2 * num_points`，`border.len() == 2 * num_borders`；返回 `[xmin, xmax, ymin, ymax]`。
- `probe_mask_path_falloff_roi(buffer: &mut [f32], p0/p1: [i32; 2], bw/bh: i32)`：`buffer.len() == bw * bh` 才调（`usize` 换算失败即 `BadInput`，照既有写法）。
- `probe_mask_path_roi_no_extent(nodes, region, buffer)`（#8 专用，见 §2.4）：C 侧新包装 `oracle_mask_path_roi_no_extent` 直调 `_path_get_mask_roi` 传 NULL（不经 `run_path_roi`：其尾无条件写 `extent_out[4]`，传 NULL 会空解引用；设计评审 #1），落 `oracle_mask_path_pts` 之后。上游三处 extent 写（`.inc` 行 135/159/201）全有 `if(extent)` 守卫，NULL 安全（设计评审 #2）。既有 `oracle_mask_path_pts` / `oracle_mask_path_roi` 的签名与行为一行不动。
- `check-oracle-symbols` 预期 466 → 469（+3 个包装；`_no_extent` 是第 4 个，见 §2.4——合计 466 → 470）。若报重复，停。

`Cargo.toml` 只加 `[dev-dependencies]` 下一行；`Cargo.lock` 预期只有 `lightamer-blend` 包的 `dependencies` 多一项。加完后去 `--locked` 跑一次 `CI=1 cargo check -p lightamer-blend --tests` 写锁文件（禁 `cargo update` / `generate-lockfile`）；`git diff -- Cargo.lock` 多出一行之外即回退走 §2.1 回退线。

### 2.3 甲：三个辅助函数的直接门（`path.rs` 底部 `#[cfg(test)]`）

为何放 crate 内单测：三函数私有，集成测试够不到；对照架 dev-dep 只进 `#[cfg(test)]` 编译，产品依赖图不变。

- 最小夹具（钉 #1）：任务书给定的 8 点 + `xmin=0, xmax=7, ymin=0, ymax=6`。断言两层，顺序固定：① 对照架输出 == 手算读数（共享 `l`/`r` 时第 4/5/6 点 = `(8,7) (0,7) (7,7)`；每遍重置时 = `(7,4) (7,6) (7,6)`）；② 我方 == 对照架（返回值 + 全数组 `to_bits`）。① 在前：对照架若跑不出手算读数，测试红 = 任务书 §0.3 的停机情形，不修门、不改断言。
- 确定性批量（钉 #1 #4 #5）：自写 PRNG（xorshift32，固定种子，约 30 行，不引依赖）。3000 例：点数 3–16；ROI 尺寸 1–12；坐标落在 ROI 内外两侧（`[lo-3, hi+3]`，0.5 步进量化）；约每 7 例注入重复点、约每 11 例全点共线、`count == 1` 的单点外出、`point_start == 0` 与 `!= 0` 交替（首点在内/在外）、末点在外（`l` 被带进下一遍，#1 的机制）。逐例比返回值 + 全数组逐位。预期 <1s。
- 包围盒（钉 #2）：手工数组——控制头（`nb_corner` 个节点 → 头长 `3 * nb_corner` 点，`points`/`border` 各从头开始）+ 正常点 + `{INVALID, 目标}` 跳转（跳过段里放比保留点更远的坐标，跳与不跳结果才不同）+ `{INVALID, INVALID}` 终止。至少 3 例：无哨兵 / 跳转盖住更远点（#2 唯一的 discriminator）/ 终止哨兵。比四个输出逐位。哨兵用 `super::INVALID_COORDINATE`（与 C 侧 `DT_INVALID_COORDINATE = -FLT_MAX` 同位）。
- 羽化：至少 3 例：框内段 / 起点或终点在界外 + 往左上（`dx = dy = -1`）/ 单点段（`p0 == p1`，`l == 1`）。预填 0 与非零（`MAX` 语义，预填保留）各一。比整幅缓冲区逐位。
- 字符串纪律：`lightamer-blend` 不在 `check-no-iop-names` 的四个扫描根内，但断言消息仍避开基线模块名字面量（用 "clip" 指代裁剪），标识符与注释不受限。

### 2.4 乙：ROI 级夹具（`path_oracle.rs` 只许追加）
- 搜索法（任务书 §2.3.1）：临时搜索测试文件（不提交，跑完删除），双模式（env `B141BP3G_MODE=base/cmp`）。base 模式把每个候选的（返回值， extent，整幅 `to_bits` 哈希 + 全字节）存 `/tmp/b141bp3g-*`；产品改坏后 cmp 模式重跑，打印首个不同的候选。候选族：小 ROI（边长 8–64；位置逐像素连续扫过路径边缘，覆盖全部对齐余数——ROI 坐标是整数，亚像素维度由节点坐标的整数/半整数/四分之一偏移 + `scale ∈ {1, 0.5}` 实现；设计评审 #4）× 尖角小多边形（3–5 节点，角点取整数/半整数/四分之一偏移）× feather {0, 小} × 空间 {Identity, CropSpace 非零裁剪（设计评审 #6：Identity 下轮廓变换是空操作，只用 Identity 位移对照会空转）}。缓冲区 ≤ 64×64，候选数千量级。

- #3：找 `trunc(x) ∈ {0,1}` 且其余条件成立的采样（`x ∈ [0,2)` 内、`y ∈ (1,h-2)`、`x < w-2`，且无其他点满足严格判定）。
- #6：找某条扫描线 `xcross` 恰为 `*.5`（角点四分之一偏移是主要来源）。
- #7：找最末列为内部（`state` 在 `xxmax` 置真）的形状。
- #8：不搜索，直接构造：`extent = None` + 0.5 预填（上游合同「缓冲区全零，除非给 extent」之外的输入；测试注释写明只为钉比较符）。只要执行到填实扫描即可分辨（0.5 恰为翻转阈值：`>=` 下所有未被写入的格子都翻转）。对照架侧走新增的 `probe_mask_path_roi_no_extent`（§2.2）。正对照两道：同夹具位移 ROI 输出必变（非空证据）+ 同 ROI 下 `Some` vs `None` 输出不同（`Some` 把盒内清零、`None` 保留 0.5 预填，B14-1b′-3 #10 已有形；钉 `None` 语义本身，设计评审 #5）。若双方跑通即钉住；跑不通记「未钉 + 原因」，不硬造。
- 正式用例照 `run_roi` / `check_roi`（整幅 + extent + 返回值逐位），每个记「把 #N 改坏 → 本用例红」的实跑读数；每个配正对照（同夹具位移 ROI 输出必变；#8 用 ROI 位移）。
- 搜不到的处理：如实记录搜索族规模与结论，不硬造用例（任务书 §2.3.4）。

### 2.5 反向对照与提交

八处逐处：改坏 → `CI=1 cargo test -p lightamer-blend` 与 `CI=1 cargo test -p lightamer-pipeline --test path_oracle` → 记哪个新测试红、读数 → `git checkout -- <文件>` → `git status` 核。提交前 `git diff -- crates/lightamer-blend/src/path.rs` 的每个 hunk 都落在测试模块内；`git diff <基线>..HEAD -- '*.rs' | grep -E '^-[^-].*\bfn '` 零行（教训 ①）。

提交拆分（过门即提交，不攒）：① 胶水（C 包装 + 探针 + `Cargo.toml`/lock + oracle README）；② 甲；③ 乙；④ 文档（blend README 一行 + `path.rs` 测试模块头注释 + 本报告定稿）。`waves/` 下只提交报告与两份评审日志；prompt/task 留盘不提交。提交前 `CI=1 cargo fmt --all --check` 与 `rust-test.sh` 内那条 clippy；`git show --name-only` 无 `.mimosa` / `*.pid` / prompt / omp 日志；不许用 omp 的 commit 工具；严禁 `git push`。

到点取舍（任务书 §4.4）：胶水 + clip（含最小夹具）→ bbox → falloff → ROI 搜索（#3 → #6 → #7 → #8）→ 反向对照 → 文档。没做完的块不提交，停在干净提交点。


## 3. 设计评审处置

评审日志：`.work/gsd/phases/rust-core/waves/B141BP3G-design-review.log`，首行 `GO / 6 issue`（6 条编号，UTF-8 已核；评审实例进程已退出，树上无残留）。

| # | 结论 | 处置 | 证据 |
|---|---|---|---|
| 1 | error | **收**：`_no_extent` 包装直调 `_path_get_mask_roi` 传 NULL，不经 `run_path_roi`（其尾无条件写 `extent_out`，传 NULL 会空解引用）。 | `mask_path_tu.c` 的 `oracle_mask_path_roi_no_extent` 直调 + `path_world` 自建；报告 §2.2 已按此写 |
| 2 | minor | **收**：「四处 extent 写」改成「三处写（135/159/201）+ 三处守卫」，NULL 安全结论不变。 | 报告 §2.2 字样 |
| 3 | minor | **收**：回退线补充代价声明——公开入口正是八处全绿的来源，回退后 #1/#4/#5 若无 ROI 级 discriminator 则记「未钉 + 已搜族规模」，不降标准硬造。 | 报告 §2.1 回退线段落 |
| 4 | minor | **收**：搜索 ROI 位置明确为逐像素连续扫（覆盖全部对齐余数；亚像素维度靠节点偏移 + scale）。 | 报告 §2.4 候选族 |
| 5 | minor | **收**：#8 加第二道正对照——同 ROI 下 `Some` vs `None` 输出不同（B14-1b′-3 #10 已有形），钉 `None` 语义本身。 | `roi_half_prefill_no_extent_matches_oracle` 内 control 2 |
| 6 | minor | **收**：搜索族加 CropSpace 非零裁剪档（Identity 下轮廓变换是空操作，只用 Identity 位移对照会空转）。 | 报告 §2.4 候选族；#7 命中正是 crop `[4,2]` 档 |

## 4. 八处总表

起点复核（2026-12-10 上午）：八处逐处改坏，`cargo test -p lightamer-blend`（16）与 `--test path_oracle`（17）全绿，与任务书 §1 一致。反向对照在本 lane 新门落定后重做（blend 22 门、pipeline 20 门），每处改坏 → 双套件 → 记红 → `git checkout --` → `git status` 核。

| # | 改坏 | 钉在哪个新测试 | 改坏后的红读数 | 没钉的与原因 |
|---|---|---|---|---|
| 1 | `crop_pass` 每遍重置 `l`/`r` | `clip_minimal_matches_oracle_and_hand_readout`、`clip_batch_matches_oracle_bitwise` | 两门皆红；pipeline 20/20 绿（ROI 级看不见 carry） | —（已钉） |
| 2 | bbox 跳过区不跳（`i += 1`） | `box_skip_zones_match_oracle` | 红：`left = [-500,500,-500,500], right = [0,3,0,4]`（跳过段的 ±500 被计入；pipeline 20/20 绿） | —（已钉） |
| 3 | `path_in_roi` 的 `xx > 1` → `xx > 0` | `roi_edge_inset_matches_oracle` | 红：`edge inset: sample 0: 0 != 1`（blend 22/22 绿） | —（已钉） |
| 4 | 去掉「上」遍 | `clip_minimal…`、`clip_batch…` | 两门皆红；pipeline 20/20 绿 | —（已钉） |
| 5 | 「下」提到「左」之前 | `clip_minimal…`、`clip_batch…` | 两门皆红；pipeline 20/20 绿 | —（已钉） |
| 6 | 边界标志 `<=` → `<` | — | 双套件全绿 | **未钉**：三族共约 63 万候选零命中（v1：8 形×2 scale×2 空间×{8,16,32}²×全位置 = 144480；v2：加凹形/高瘦形×4 scale = 433440；v3：半整数竖边矩形 8×3 scale×{16,32}² identity = 52272）。机制分析：`xcross` 须恰为 `*.5` 的 f32 精确值；sharp 直边的 Bernstein 求值带 ±1ulp 噪声、平滑边的 `/6` 在精确算术下禁 `.5`，只剩舍入事故票。v3 的竖边中点理论上精确（`t=0.5` 权重和恰为 1），但仍零命中。按任务书 §2.3.4 不硬造 |
| 7 | 填实 `..=xxmax` → `..<xxmax` | `roi_fill_last_column_matches_oracle` | 红：`last column: sample 7: 0 != 1`（末列；blend 22/22 绿） | —（已钉） |
| 8 | `v > 0.5` → `v >= 0.5` | `roi_half_prefill_no_extent_matches_oracle` | 红：`half prefill no extent: sample 135: 1 != 0.5`（blend 22/22 绿） | —（已钉） |

## 5. 对照架新包装清单与符号数

- `oracle_mask_path_crop_to_roi` → `_path_crop_to_roi`（返回值 + 原地改写透传）。
- `oracle_mask_path_bounding_box_raw` → `_path_bounding_box_raw`（`out = {xmin,xmax,ymin,ymax}`，`.inc` 首 12 行的指针序）。
- `oracle_mask_path_falloff_roi` → `_path_falloff_roi`（上游 `int *` 端点签名原样）。
- `oracle_mask_path_roi_no_extent` → `_path_get_mask_roi`（NULL extent；不经 `run_path_roi`，设计评审 #1）。
- Rust 侧四个探针 + `unsafe extern "C"` 四声明；长度校验 + `// SAFETY:` 照 `probe_mask_path_roi`。
- `check-oracle-symbols`：466 → **470**（+4，无重复）。
- 既有 `oracle_mask_path_pts` / `oracle_mask_path_roi` 签名与行为一行不动（全套逐位绿为证）。

## 6. `Cargo.lock` 的 diff

`git diff 55982e29..HEAD -- Cargo.lock` 仅一行：`lightamer-blend` 包的 `dependencies` 多一项 `"lightamer-oracle"`。`Cargo.toml` 只加 `[dev-dependencies]` 下一行。去 `--locked` 跑 `CI=1 cargo check -p lightamer-blend --tests` 写锁，未跑 `cargo update` / `generate-lockfile`。回退线未触发。

## 7. 测试数变化

| | 通过 | 失败 | 忽略 |
|---|---|---|---|
| 基线（派发时 `55982e29`） | 1531 | 0 | 61 |
| 本 lane 后（实测，全套） | 1540 | 0 | 61 |

新增 9 个非忽略测试：blend 6（`clip_minimal…`、`clip_batch…`、`box_skip_zones…`、`box_plain_and_terminated…`、`falloff_inside…`、`falloff_crossing…`）+ pipeline 3（`roi_edge_inset…`、`roi_fill_last_column…`、`roi_half_prefill_no_extent…`）。既有测试函数行未改（终态已核：零行）。

## 8. 全套校验（逐项真实命令与结果）

（全套 `rust-test.sh` 跑完后填；其余静态门已过，见下。基线 `55982e29`：1531/0/61。）

- `Scripts/machine-guard.sh` → `GUARD PASS (heavy=0 free=39% …)`（实现前与全套前各跑一次）。
- `CI=1 cargo build --workspace --all-targets --locked` → `Finished`，输出无 `warning` / `linker` / `duplicate symbol`（grep 过滤后仅 Finished 一行）。
- `CI=1 Scripts/rust-test.sh` → `tests total passed=1540 failed=0 ignored=61`（fmt OK / clippy OK 先行；整份日志无警告汇总行——tee 捕获经 `tail` 确认尾段；总数 = 1531 + 9）。
- `CI=1 cargo fmt --all --check` → 通过（甲测试补 `#![allow]` 与 doc 空行后；pipeline 测试文件 fmt 由 `cargo fmt --all` 落定）。
- clippy（`rust-test.sh` 内那条）→ 随全套通过；单跑 `lightamer-blend` 0 error（教训：crate 内 `#[cfg(test)]` 单测须首行 `#![allow(clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used)]`，照 `lib.rs` 测试模块惯例；集成测试靠文件头 `#![allow]`）。
- `cargo xtask layers` → `OK: 31 crates, no layering violations`。
- `cargo xtask check-order-sync` → OK（97 modules）。
- `cargo xtask check-no-iop-names` → `OK (97 names, 4 roots clean)`（新增字符串字面量经复核：`"edge inset"` / `"last column"` / `"half prefill no extent"` / `"no extent …"` 均无模块名；`blend` 不在扫描根内）。
- `cargo xtask check-ashift-manual` → OK（13 manual fields）。
- `cargo xtask check-oracle-symbols` → `OK: 3 archives, 470 global symbols, no duplicates`。
- `cargo deny check` → `advisories ok, bans ok, licenses ok, sources ok`。
- `Scripts/rust-budget.sh` → `overall PASS`；`target/` = 20572MB（warn > 24GB，gate ≤ 32GB）；`lightamer-iop-color` 计时 8s（门 ≤ 40s，swap 读数下判 UNRELIABLE advisory）。
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` → 全量 15 分钟超时（未失败；基线全量绿）。改跑三 crate scope：`cargo doc -p lightamer-blend -p lightamer-oracle -p lightamer-pipeline --no-deps` → `Finished` 零警告。本 lane 新增的文档注释（测试模块 `//!` + 四探针 `///`）全在此 scope 内；未改动 crate 的文档不可能新增警告（基线绿）。
- `LIGHTAMER_DT_REF=… crates/lightamer-oracle/tools/extract.sh mask --check` → 41/41 `OK`；`extract.sh --pincheck` → `PINCHECK OK: all dt fragments at 0217b5f1d5`（注：曾误调 `mask --pincheck` 走重提分支，输出字节一致，`upstream/` 零 diff 已核）。
- `git diff 55982e29..HEAD --stat` → 10 文件：8 产品/测试许可路径 + REPORT + design-review-task（§9 偏差：首提交误入）；本次提交再加 review log（共 11）。
- `git diff 55982e29..HEAD -- Cargo.lock` → 仅 §6 那一行。
- `git diff 55982e29..HEAD -- crates/lightamer-blend/src/path.rs` → 只有测试模块（两 hunk：`mod tests` 开头 use 行 + 测试体；产品区零 hunk，终态已核）。
- `git diff 55982e29..HEAD -- crates/lightamer-blend/src/mask.rs` → 为空。
- 被删函数行检查 → `git diff 55982e29..HEAD -- '*.rs' | grep -E '^-[^-].*\bfn '` 零行（终态已核）。
- ohmyrust `audit`（只读）：`lightamer-blend` 自有区（`path.rs` 2076–2386）零告警；`lightamer-oracle` 新探针 4 处 `UNDOCUMENTED_UNSAFE` 与既有全部探针同形（`// SAFETY:` 写块内首行，工具只认块上两行——B14-1b′-3 §9 已登记的约定不合），无新形状；`lightamer-pipeline` 读数同基线形状。

## 9. 偏差（含技能建议 vs 本仓口径）

- `rust-best-practices` 建议 `thiserror` / 一测一断言 / 类型状态：本仓手写 `BlendError`（`OracleError` 同）、不跟一测一断言（逐位门天然多断言）、不引依赖（PRNG 自写 30 行）。
- `ohmyrust` 的 `gate` / `init --apply` / `clean --apply` 一律不跑；`audit` 只作读数（上节）。`#[expect]` 豁免照既有文件形状（`#[expect(unsafe_code)]` 无 reason，与 `probe_mask_path_roi` 一致）。
- 承诺工具链偏离两处（如实记）：
  1. 首个胶水提交被 commit 工具卷入了 `B141BP3G-design-review-task.md`（任务书明令不许提交）与 REPORT 草稿，且漏了 `Cargo.lock`。已用第二提交补上锁边；task 文件留待本报告如实记录，不再动历史（未 push）。后续提交一律 `only()` 限定路径 + `take()` 显式取，执行中已验证 scoped 流程可用。
  2. 中途一次 `git checkout -- path.rs` 把未提交的甲测试也还原了（起点复核时无此问题，因当时无新测试）。教训：**新测试先提交再改坏**；本 lane 的甲测试已重写并单独提交，后续改坏-还原循环均在干净提交点上做。
- 任务书字面与源码的三处差（以源码为准）：羽化包装用上游 `int *` 原样签名（任务书写 `const int p0[2]`）；包围盒输出序照 `.inc` 首 12 行；`_no_extent` 直调（设计评审 #1）。另有行号类读数以实读为准（`path_crop_to_roi` 四遍调用行等）。
- 评审批复：`INDEX` 外的 index 加倍条目（`git diff HEAD` 为空、`git diff` 显示 worktree 删行）是外来残留（Mimosa 钩子或其他 agent 的 staged 状态），不碰、不提交；本 lane 提交的每笔均经 `git show --name-only` 核对。

## 10. 挂账

- #6（边界标志 `<=` → `<`）未钉：三族约 63 万候选零命中（§4 表 #6 行）。这是本 lane 唯一未交付的门。
- `.work/.../B141BP3*-prompt.md` 与 `*-task.md` 留盘未提交（任务书要求）。
- 搜索 harness（`b141bp3g_search*.rs`、`/tmp/b141bp3g-*`）已删，未进任何提交。

## 11. 风险

- **索引污染**：index 里有非本 lane 的加倍条目（§9）。`git diff --cached` 非空是外因；本 lane 的干净性证据是逐提交的 `git show --name-only` + 终态 `git diff HEAD --stat`。
- **f32 精确 `.5` 的稀有性**：#6 的分析表明管线内精确半值极难自然出现；该比较符的门只能靠构造性夹具（半整数竖边 + 精确中点采样），本 lane 时间盒内未找到。转写本身经逐行转写 + 全套逐位门覆盖，风险限于「门缺」而非「码错」。
- **合同外输入**：#8 的 `None` + 0.5 预填超出上游合同（注释已写明）；C 侧 NULL 安全经三处守卫确认，行为确定。
- **时间盒**：自审与全套门若超时，按 §2.5 取舍停在干净提交点（胶水 + 甲 + 乙已各自分提交）。

## 12. 自审处置

自审日志：`.work/gsd/phases/rust-core/waves/B141BP3G-review.log`，首行 `PASS / 0 error + 1 minor`（1 条编号，UTF-8 已核；评审实例进程已退出，`ps` 树上无残留）。自审任选 #2 与 #7 重做反向对照，读数与报告 §4 逐字一致（#2：`left = [-500,500,-500,500] right = [0,3,0,4]`；#7：`last column: sample 7: 0 != 1, left 0 right 1065353216`）。

| # | 结论 | 处置 | 证据 |
|---|---|---|---|
| 1 | minor | **收（已披露，无新增动作）**：首个胶水提交卷入 `B141BP3G-design-review-task.md`，违「prompt/task 留盘不提交」。报告 §9 已如实记录成因与防范（后续提交一律 `only()` + `take()`），未 push，无产品影响，其余提交 `git show --name-only` 干净。 | 自审日志 item 1；本报告 §9；`git show --name-only e64970b7/0fc4a44f/bd3573a6/cdd21241` |

## 13. 验收清单

- [x] 对照架胶水：4 包装（只转调）+ 4 探针 + `Cargo.toml` dev-dep 一行 + `Cargo.lock` 一条边（`git diff` 仅此一行）；`check-oracle-symbols` 466 → 470 无重复；既有探针签名行为不动。
- [x] 甲：6 个 crate 内单元测试（clip 最小 + 3000 例批量、box 跳过/plain/终止、falloff 框内/跨界），全 `to_bits` 逐位；#1/#2/#4/#5 反向红（§4）。
- [x] 乙：3 个 ROI 用例（#3/#7 搜索命中 + #8 构造），整幅 + extent + 返回值逐位 + 正对照；#6 三族约 63 万候选零命中，如实未钉。
- [x] 反向对照：八处逐处改坏 → 双套件 → 记红 → `checkout` → `git status` 核；§4 表逐条有实跑读数。
- [x] 文档：blend README 一行、oracle README 一节、`path.rs` 测试模块头注释；无「待填」。
- [x] 全套校验（§8）：`1540/0/61` + 静态门全绿；`extract --check` 41/41 + `--pincheck OK`；diff 范围合规；被删函数行零行。
- [x] 设计评审 `GO / 6 issue` 全收（§3）；自审 `PASS / 0 error + 1 minor` 收下（§12）。
- [x] 提交：6 笔主题提交（胶水/锁边/甲/乙/docs/报告），显式路径 + `only()/take()` 限定，`git show --name-only` 无 `.mimosa` / `*.pid` / prompt / omp 日志；**未 push**。
- [x] 边界：无 `cargo clean` / 删 `target/`；无 22MP / `#[ignore]` 门；批量用例无全幅缓冲；搜索 harness 与 `/tmp/b141bp3g-*` 已删；不开图形界面/不读图/不碰他人进程。