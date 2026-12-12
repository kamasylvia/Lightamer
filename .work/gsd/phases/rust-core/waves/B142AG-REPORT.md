# B14-2ag 报告（十二个混合模式两两不同键的门）

## 0. 摘要

- 时间盒：开工 2026-12-12 18:04:39，收工约 18:14，用约 10 分钟（≤ 30）。
- 提交清单：
  - `74bbf05a` `test(pipeline): pin a distinct cache key for every blend mode`（`crates/lightamer-pipeline/src/cache.rs`，+31 行，纯追加测试）。
  - 本报告与评审日志的 docs 提交（`docs(rust-core): record the B14-2ag lane`）。
- 读数（均为本机实跑）：
  - `CI=1 cargo test -p lightamer-pipeline --lib --locked`：**185 通过 / 0 失败 / 4 忽略**（基线 184/0/4，多出的即新测试；终态复跑同值）。
  - `CI=1 cargo test -p lightamer-blend --lib --locked`：**61 通过 / 0 失败 / 0 忽略**（与基线一致）。
  - `CI=1 cargo fmt --all --check`：干净。
  - clippy（`Scripts/rust-test.sh` 第 17 行原命令，`--workspace` 换 `-p lightamer-pipeline`，其余参数逐字）：`-D warnings` 等八项下零告警。
  - `CI=1 RUSTDOCFLAGS="-D warnings" cargo doc -p lightamer-pipeline --no-deps --locked`：干净。
- 自审：独立 omp 评审实例 **PASS（0 error + 0 minor）**，日志 = `.work/gsd/phases/rust-core/waves/B142AG-review.log`。

## 1. 偏差（源码与任务书对照）

基线全部对上：HEAD = `73cd0b21`；`cache.rs` 1163 行；`mode_tag` 在 `:239-252`；`BlendMode::Darken => 5` 恰在 `:246`、`BlendMode::Average => 1` 恰在 `:242`；`use lightamer_blend::BlendMode;` 在 `:537`；`use std::collections::HashSet;` 在 `:528`；`node`（`:540`）、`geo_pair`（`:549`）、`blend_node`（`:629`）体例与任务书一致；`BlendMode::ALL` 十二项次序一致。两处措辞级细节：

1. 任务书写「测试模块从 `:520` 起」——实读 `:520` 是 `#[cfg(test)]`，`:521` 是 `mod tests {`，无实质偏差。
2. 任务书写 `mode_tag` 在 `:237-254`——`:237-238` 是文档注释、函数体 `:239-252`、`:253-254` 为相邻函数间空行/下一函数注释，无实质偏差。

除此之外源码与任务书无出入。

## 2. 设计

新增一条测试 `each_blend_mode_gives_its_own_cache_key`（`cache.rs:1164-1194`，提交 `74bbf05a`）：

- 对 `BlendMode::ALL` 的每个模式，用现成 `node` / `blend_node` / `geo_pair` 建同一条三节点链 `[node("mod_a"), blend_node("mod_b", 50.0), node("mod_c")]`（几何 `geo_pair(8)` × 3），把中间节点的模式**显式**设成它（含 `Normal2`），各取 `chain_keys(PipeKind::Full, 7, 1, …)`；未新写辅助函数。
- 断言三族：
  1. 上游 `keys[0]` 十二个模式全等于基准（失败消息带模式名）；
  2. 混合节点 `keys[1]` 逐对比较——`enumerate()` + `&per_mode[index + 1..]` 嵌套两层，真两两、不是比集合大小，失败消息写出 `{mode_a:?} and {mode_b:?}` 两个模式名；
  3. 下游 `keys[2]` 同款逐对比较。
- 可选的那条 `mode_tag` 字节级直钉**没加**。理由：tag 字节值本身是任意实现细节，行为面（公共入口 `chain_keys` 折键后键互异）才是契约；把 0..11 的分配冻结成第二个契约，没有行为意义。评审实例独立复核后给出同结论（日志「挑剔面结论」节）。

## 3. 反向对照读数

每处单独做、做完还原；还原后 `git status --porcelain --untracked-files=no` 只剩本批自己的 ` M crates/lightamer-pipeline/src/cache.rs`（即新测试本身，突变零残留），提交后跟踪面为空。

- (a) `cache.rs:246` `BlendMode::Darken => 5` 改 `=> 4`（与 Lighten 撞）：新测试**红**，`cache.rs:1183`（混合节点断言）——
  `assertion `left != right` failed: blend node key shared by Lighten and Darken`。
- (b) `cache.rs:242` `BlendMode::Average => 1` 改 `=> 2`（与 Difference2 撞）：新测试**红**，同一条断言——
  `assertion `left != right` failed: blend node key shared by Average and Difference2`。证明 (a) 不是只对那一对灵。
- (c) 在 (a) 的改动下跑既有 `blend_mode_rekeys_only_its_node_and_downstream`：**绿**（`1 passed`）——塔台读数复现，正是本批来由：既有测试只走 无模式 → Screen → Multiply，撞键的 Darken/Lighten 对踩不到。

## 4. 评审

- 独立评审实例（`omp -p --auto-approve --thinking max`，任务书 `/tmp/b142ag-review-task.md`，未进仓库）只读评审提交 `74bbf05a`，结论 **PASS（0 error + 0 minor）**，日志由评审实例自己写入 `.work/gsd/phases/rust-core/waves/B142AG-review.log`。
- 评审自己做过的核验（据其日志）：`--numstat` 恰一个文件 +31/−0；非测试代码零改动；`grep` 删除行零命中；新测试复用现成辅助函数、真逐对比较、消息带两个模式名；实跑 lib 套件 185/0/4、单跑新测试 ok、fmt 干净；并核了 `mix` 单字节步双射 ⇒ tag 互异 ⇔ `keys[1]` 互异，`Normal2` 不折字节不影响结论（其「零折叠」由 `:1110` 黄金键 pin 与 `:1128` rekey 测试互补守卫）。
- 局限：评审实例受只读纪律约束，未复现 §3 的两处源码突变（其日志「未验项」已注明）；这两处转红读数由本 lane 实跑（§3），静态结构由评审复核，两侧合起来无缺口。

## 5. 技能偏差

- `rust-best-practices` 建议「一个测试一个断言」；本仓口径优先：本批任务书要求一条门同时钉上游不动、混合节点互异、下游互异，合在一条测试里语义内聚（拆三条反而重复搭链、且共享同一失败语境）。按本仓。
- `ohmyrust` 的 `audit` / `init` / `clean` / `gate` 按任务书全部未跑（本批只许小活；产品代码零改动）。未装任何工具、未引任何依赖、未改 lint / 格式化配置。
- `ponytail`：跳过可选的 `mode_tag` 字节级直钉（理由见 §2），只保留行为面的一条门；无新增抽象、无辅助函数。

## 6. 遗留

- 全套由塔台在本机资源线开了以后跑（本批按任务书未跑）。
- 无其它遗留：树干净、暂存区空、`/tmp/b142ag-*` 已清、无本 lane 的 omp 实例在跑（列表里唯一的 `omp -p` 是塔台派发的本实例自己）。
- 设计面备注：将来若加第十三个模式而 `mode_tag` 忘了配新字节，新测试会直接红在该模式对另一模式的逐对断言上（消息带名），即本门的预期行为。
