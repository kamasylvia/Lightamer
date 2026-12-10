# B14-1b′-3g — path 蒙版 ROI 光栅化的门加固

## 1. 结论头

**待定（自审收下后填 `PASS / 0 error + 0 minor` 或如实写）**。本 lane 只补门：产品代码一行不动（`path.rs` 的 `#[cfg(test)]` 行以上、`mask.rs`、其它 crate `src/` 逐字节不变）；新门与对照架逐位相等（浮点 `to_bits`）。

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
