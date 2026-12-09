# ASH61-R 报告：61 MP 引擎路 `ashift` 门

## 0 结论头

**PASS（两道 61 MP 门实测通过，PNG 逐字节相同）。反向对照与默认上限那一次量未做：swap 已用越过 8.5 GB 线，未等线（读数见 §5/§8）。** 全套未跑，塔台收割时跑。

- 内存线：两道门起跑 / 收尾四次读数都在报告里（§4），第一次起跑 free=64%、swap 7234.62 MiB；第二次起跑 free=45%、swap 8086.62 MiB。
- 产品发现（只记录不修）：§8。
- 自审：`FAIL / 1 error + 4 minor`，5 条全处置（§10）；修正后复跑 fmt/build/常跑/clippy 通过，两道 61 MP 门未重跑（线关）。

## 1 设计

1. 新门两条，纯追加在 `apps/lightamer-cli/tests/ashift_gate.rs`，`#[ignore]` 文案逐字：
   - `ashift_engine_export_61mp_matches_probe`：
     `needs the CC0 A7R5 sample, the 61 MP memory line (free >=40%, swap used <8.5 GB), and two 61 MP renders (engine + probe)`；
     主变体 = `variants_22mp()[0]`（rot3，与 `ashift_61mp_matches_baseline` 同一组 13 格）。
   - `ashift_engine_export_61mp_chain_matches_probe`：同上文案，末段 `two 61 MP chain renders`；
     `rotation_and_shift(None, "rot2-shift")`（rot 2° + 竖移 0.2，与 `ashift_61mp_chain_matches_baseline` 同一组）。
   - 两条都不读 `Scripts/oracle-baseline.lock`、不跑 `darktable-cli`，`#[ignore]` 文案不提 pinned binary。
2. 每条体（helper `run_engine_61mp_gate(tag, variant, engine_ashift)`，引擎侧 13 格单独入参）：
   量内存线 → 引擎导出 → 探针链 → 尺寸相等 + PNG 逐字节相等 → 尾量内存线。
   引擎 = `develop.set` 写 `develop_probe::ashift_params(&engine_ashift)` → **`run_engine_export_retained`**
   （探针 16 位写盘器；先 `set_render_config` 把 `kept_bytes_limit` 抬到 4 GiB，理由见下一条）。
   探针 = `ProbeRequest` 字面量照 22 MP 引擎门（`:1112-1126`）：`with_gamma:false`、`with_lens:false`、
   `flip` 取 `variant.flip`、`crop:None`、`rgbcurve/rgblevels/tonecurve/exposure:None`、
   `blends:Vec::new()`、`mask:None`，只有 `ashift: Some(variant.ashift)` 取变体（字面量写死 `flip:None`；
   两个新门传入的变体 flip 都是 None，等价）。
   耗时（只打印不断言）：引擎侧 `Instant` 包导出、探针侧打 `report.total_ms`、末尾打两段合计。
3. 保留上限（第二轮 `[9]` 处置）：引擎默认 `kept_bytes_limit` = 1 GiB（`crates/lightamer-engine/src/render.rs:138`、
   缺省装配 `:164`）。61 MP 导出帧 rot3 = 9888×6867×16 = 1,086,414,336 B、rot2-shift = 1,129,180,304 B，
   都超过 1,073,741,824 B；`apply_delivery`（`render.rs:1547` 起）对「单张自己就超线」的图落地后立刻逐出自己，
   `rendered_image` 返回 `None`。本门先 `set_render_config` 把上限抬到 **4 GiB**
   （`GATE_KEPT_BYTES_LIMIT`）——本门被测对象是导出帧，不是保留策略；产品语义缺口另记 §8。
4. 复用：`sample_path`、`assert_sample_meta`、`temp_dir`、`rotation_and_shift`、
   `develop_probe::ashift_params`/`run`、`A7R5`。**新增三样**：`memory_reading()`/`describe_memory()`/
   `memory_line_open()`（线判）、`run_engine_export_retained()`（抬上限的导出包装，等待循环照
   `run_engine_export` 同形）、`run_engine_61mp_gate()`。`run_engine_export`（默认上限）不适用于本门，
   保留给 22 MP 门。`memory_reading()` 口径：free% 照 `Scripts/machine-guard.sh:22`
   （`System-wide memory free percentage:` 行去 `%`）；swap 已用 MiB 照 `Scripts/rust-budget.sh:79`
   同一正则（`used = NN.NNM`，允许小数）。任一项读不到 = 视为越线（fail-closed）。
5. 内存线：free ≥ **40%** 且 swap used < 8500 MiB 才起跑（用户 2026-12-10 裁决：61 MP 套用与 22 MP 相同的规矩——
   实测峰值两倍余量、不低于守门脚本 30% 底线；塔台按门类实测峰值定 40%）。否则打一条可 grep 的定式
   `ashift-gate: SKIPPED below memory line (free=…% swap_used=… MiB)` 后返回，不重试、不等线。
   **SKIPPED 不计入过门**。起跑前与收尾各量一次并 `eprintln!`。
6. 逐字节前提（两侧都是整幅，不分块、不分流）：
   - 输入面：A7R5 解码 9568×6376 = 61,005,568 px，MonoF32 输入平面 244,022,272 B，小于单缓冲上限
     1,240,171,806 B，不进 `run_stream_fallback`；RGBA f32 平面 976,089,088 B。
   - 引擎 Export 管 = `quota_for(Export, 16 GiB)` = 2,748,779,069 B（`engine.rs:143-160`、`kinds.rs:82-145`）；
     探针 = `max(quota, 4×最大帧)`（`develop_probe.rs:120-138`）。最紧节点 footprint（rot2-shift：
     976,089,088 + 1,129,180,304 + 2×134,217,728 = **2,373,704,848 B**）小于引擎预算，两侧整幅。
   - `demosaic` 恒整幅（`flags: NONE`）；其余节点 factor 2.0、ashift 2.113/2.157，过 fit 或落
     `NO_GAIN_FACTOR=2.2` 门（`tiling.rs:148`）→ 两侧全 NoTiling。
   - 佐证：打印探针 `report.nodes` 里 `demosaic`/`ashift` 的 `calls`（实测均为 1，§4）；引擎 trace 无公开读面，单侧佐证。
7. 预期读数：尺寸 = 探针尺寸（rot3 `9888×6867`、rot2-shift `10513×6713`，B103 §3 实测）；
   门只断言两侧相等，不钉数字。耗时预期：引擎一趟 + 探针一趟各数十秒级。
8. 反向对照落点：只改第二门调用 `run_engine_61mp_gate` 时的**引擎实参**（就地
   `ashift_cells(2.01, 0.2, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0)`），
   探针仍取 `variant.ashift`；改共享的 `rotation_and_shift` 会同时改探针侧，翻不红。
   预期：尺寸可能仍相等（0.01° 的 ROI 取整可能同尺寸），字节断言必红；报告记先红的是哪条。
9. 文档：`docs/ORACLE-BASELINE.md` §12 第 6 条（两门名 + 内存线 + 不跑基线 + 整幅前提 + 默认上限注记）；
   `apps/lightamer-cli/README.md` 门清单追加两门一行。测试文件头偏好句不改（纯追加红线）——
   在新段注释里写明本两门不调 `defaults`/`darktable-cli`，偏好规则不适用。
10. 不变项：产品代码、对照架、`Cargo.lock`/`Cargo.toml`、`Scripts/` 零改动。

## 2 两轮设计评审逐条对照

### 2.1 第一轮（`ASH61-design-review-r1.log`，`NO-GO / 8 issue`）

| # | 意见 | 处置 |
|---|---|---|
| 1 | 两侧 Export 管预算在 61 MP 上不同，逐字节前提需写明 | 已入 §1.6：两侧预算值 + 输入面 + 最紧节点 footprint + 整幅/无分块论证 |
| 2 | 缺耗时打印 | 已入 §1.2：引擎 `Instant`、探针 `report.total_ms`、合计；只打印不断言 |
| 3 | 文档面零交代 | 已入 §1.9；补齐 ORACLE-BASELINE §12 第 6 条与 README 行 |
| 4 | `memory_reading()` 口径来源写错、边界未定 | 已入 §1.4：free 照 `machine-guard.sh:22`、swap 照 `rust-budget.sh:79`（允许小数）、None = fail-closed |
| 5 | SKIPPED 与真过同形 | 已入 §1.5：可 grep 定式 + 「SKIPPED 不计入过门」；断言面不加（忙机断言会造假红） |
| 6 | 两条 `#[ignore]` 文案没给 | 已入 §1.1 逐字给出，不提 pinned binary |
| 7 | 反向对照没钉住改哪一处 | 已入 §1.8：只改第二门引擎实参，探针取变体；预期尺寸可能同、字节必红 |
| 8 | 探针 `ProbeRequest` 字面量未点名 | 已入 §1.2 逐字段列出 |

### 2.2 第二轮（`ASH61-design-review.log`，`NO-GO / 3 issue`）

| # | 意见 | 处置 |
|---|---|---|
| 1 | 输入面数字错（61,006,368 vs 61,005,568），佐证节点写 `lens`（`with_lens:false` 无 lens 节点） | 已按 9568×6376 重算：61,005,568 px、244,022,272 B、976,089,088 B、2,373,704,848 B，删「B×4」写法；佐证改 `demosaic`/`ashift`（§1.6） |
| 9 | 默认保留上限 1 GiB 使 61 MP 导出取不回来，复用 `run_engine_export` 不成立 | 已入 §1.3：抬上限到 4 GiB；§1.4 改「新增三样」、复用清单换成 `run_engine_export_retained`；产品缺口记 §8 |
| 结构 | 标题「处置见 §2」指向不存在的小节 | 本节即 §2，标题已改 |

## 3 新门清单

| 门 | 变体 | 断言 |
|---|---|---|
| `ashift_engine_export_61mp_matches_probe` | rot3（`variants_22mp()[0]`，13 格） | 尺寸相等 + 16 位 PNG 逐字节相等 |
| `ashift_engine_export_61mp_chain_matches_probe` | rot2-shift（`rotation_and_shift(None, "rot2-shift")`） | 同上 |

## 4 实跑读数

- `CI=1 Scripts/machine-guard.sh`：`GUARD PASS (heavy=0 free=59% swap=?M disk=?GB)`（01:27）。
- `CI=1 cargo build --release -p lightamer-cli --test ashift_gate --locked`：`Finished … in 50.73s`，无警告汇总行。
- 起跑前当场量（01:28:16）：`free=63%`，`swap used = 7234.62M`，线内。
- `CI=1 cargo test --release -p lightamer-cli --test ashift_gate --locked -- --ignored --nocapture --test-threads=1 ashift_engine_export_61mp`：`2 passed; 0 failed`，42.87 s。
- 原样粘贴（两次测试按名字序：chain 先、主变体后）：

```
ashift-gate: 61mp-chain-engine memory line before (free=64% swap_used=7234.62 MiB)
ashift-gate: 61mp-chain-engine probe demosaic whole-frame calls = 1
ashift-gate: 61mp-chain-engine probe ashift whole-frame calls = 1
ashift-gate: 61mp-chain-engine engine export took 11.0 s, probe took 10.5 s (total 21.5 s)
ashift-gate: 61mp-chain-engine memory line after (free=46% swap_used=8086.62 MiB)
ashift-gate: 61mp-chain-engine engine == probe at 10513x6713
ashift-gate: 61mp-engine memory line before (free=45% swap_used=8086.62 MiB)
ashift-gate: 61mp-engine probe demosaic whole-frame calls = 1
ashift-gate: 61mp-engine probe ashift whole-frame calls = 1
ashift-gate: 61mp-engine engine export took 10.2 s, probe took 10.6 s (total 20.8 s)
ashift-gate: 61mp-engine memory line after (free=48% swap_used=8556.00 MiB)
ashift-gate: 61mp-engine engine == probe at 9888x6867
```

- 探针节点耗时（chain 门）：rawprepare 55.4 / temperature 58.4 / highlights 257.0 / demosaic 406.7 /
  ashift 1468.0 / colorin 201.2 / colorout 557.4 ms，total 10461.1 ms；主变体同量级（total 10556.6 ms）。
- 收尾读数：第二次门尾 `swap_used=8556.00 MiB` 已越过 8.5 GB 线，之后（01:29:12）`free=57% swap=8556.00M`、
  （01:31:41）`free=62% swap=8548.00M`——线此后一直关着（见 §5/§8）。

## 5 反向对照

**未做 + 读数。** 两道门跑完时 swap 已用 8556.00 MiB > 8500 MiB（而 free 48% 在线上），线关；
按任务书不循环重试、不等线。留给塔台在线开时执行：只把第二门 `run_engine_61mp_gate("61mp-chain-engine",
&variant, variant.ashift)` 的第三实参换成
`ashift_cells(2.01, 0.2, 0.0, 0.0, 28.0, 1.0, 100.0, 1.0, 0, 0.0, 1.0, 0.0, 1.0)`，
跑 `ashift_engine_export_61mp_chain`，预期尺寸可能仍相等、字节断言必红（`engine export and probe are
not byte-identical`），随后手动改回。前后线读数：01:29:12 free=57%/swap 8556.00 MiB；01:31:41 free=62%/
swap 8548.00 MiB。

## 6 全套校验

| 命令 | 结果 |
|---|---|
| `CI=1 Scripts/machine-guard.sh` | PASS（heavy=0 free=59%） |
| `CI=1 cargo build --release -p lightamer-cli --test ashift_gate --locked` | Finished 50.73 s，无警告 |
| 两道 61 MP 门 | 2 passed / 0 failed，42.87 s（§4） |
| `CI=1 cargo fmt --all --check` | 通过（首轮报两处格式差，`cargo fmt --all` 只改本测试文件后复跑通过） |
| `Scripts/rust-test.sh` 那条 clippy（`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings …`） | 通过，1 m 14 s，无警告 |
| `CI=1 cargo test -p lightamer-cli --test ashift_gate --locked`（常跑部分） | `1 passed; 0 failed; 8 ignored` |

自审修正后复跑（仅 SKIPPED 分支与报告文字，02:02–02:03）：`cargo fmt --all --check` OK、
`build --release … --test ashift_gate` Finished 54.05 s（无警告）、常跑 `1 passed / 8 ignored`、
同一条 clippy Finished 54.31 s 退出 0。两道 61 MP 门未重跑（线关，改动不在断言路径）。

**全套（`CI=1 Scripts/rust-test.sh`，约 26 分钟）、rustdoc、四项 xtask、`cargo deny`、预算门：未跑，塔台收割时跑**，
预期 1520 / 0 / 61（本批 +2 忽略 → 61）。对照架 `extract.sh` 与 `cargo deny` 本批不动依赖与对照架，未重跑。

## 7 偏差

1. 同文件里既有的 61 MP 门 `#[ignore]` 文案（`:927`、`:963`、`:997`）与段注释（`:958`）仍写 `free >=55%`：
   它们在纯追加红线之外（`ashift_gate.rs` 只许追加），且自身不在运行时采样内存线（线由操作者手工把关）。
   ORACLE-BASELINE §12 第 5 条已按 2026-12-10 裁决改成 40%，故该条与这三句文案不再一致——塔台可一并改。
2. `run_engine_export_retained` 复制了 `run_engine_export` 的等待循环与写盘段（差一处 `set_render_config`）：
   复用需要改既有 helper（纯追加红线外），故按「新增一件」处理，未动原 helper。
3. `Duration::from_mins(30)` 与同文件既有 helper 同形（既有代码即如此），未改。
4. 反向对照与默认上限那次量都因线关未做（§5/§8），未等线。

## 8 产品发现：默认保留上限（1 GiB）下，超线的出图帧落地即被逐出——旋转后的 61 MP 导出帧取不回来（只记录，不修；不旋转的 61 MP 帧 976,089,088 B 不超线）

- 引擎默认 `kept_bytes_limit` = 1 GiB（`crates/lightamer-engine/src/render.rs:138`、装配 `:164`）。
- `apply_delivery`（`render.rs:1547` 起；函数头注释：「单张自己就超线的图先落地、再逐出自己：事件照发，但不保留」）
  对超线的图落地后立刻清掉。
- 于是 61 MP 导出帧在默认配置下取不回来：rot3 = 9888×6867×16 = 1,086,414,336 B、rot2-shift = 1,129,180,304 B，
  都超过 1,073,741,824 B——作业状态完成、`RenderReady` 事件照发，`rendered_image` 却返回 `None`。
- 产品入口可达性（自审核实，见 §10 [1]）：`lightamer-cli blend-demo` 的引擎腿是原生分辨率 Export、
  只加 exposure（`apps/lightamer-cli/src/blend_demo.rs:186-196` `ashift: None`），样本 22 MP，出图
  9568×6376×16 = 976,089,088 B < 1 GiB，落地不逐出——**按现文照做触发不了这个缺陷**。缺陷是引擎语义层
  （出图 > 上限即逐出），要触发需 ≥100 MP 级输入或带放大的几何；仓库里没有任何嵌入方改过这个上限
  （`stream_demo`/`stream_jobs` 两处 `set_render_config` 均未抬该值）。「现成产品入口」未证实，
  塔台立项时先定入口。
- **默认上限量一次：未量 + 读数。** 两道门收尾后 swap 已用 8556.00 MiB > 8500 MiB（01:29:12 free=57%、
  01:31:41 free=62%/swap 8548.00 MiB），线关；按任务书不重试、不等线。塔台在线开时的做法：
  临时把 `run_engine_export_retained` 里的 `kept_bytes_limit: GATE_KEPT_BYTES_LIMIT` 一行删掉（其余不动），
  跑 `ashift_engine_export_61mp_matches_probe`，预期 `rendered_image` 返回 `None`、作业状态 `Done`、
  panic 文案 `engine render produced no pixels (job status Done)`；改回后 `git diff --stat` 核对。
- 上一条 lane 是否撞到过这个 panic：**未观察到**（它的输出塔台没有，本 lane 不代写）。
- 本批不改引擎（产品语义，塔台立项报用户）。本门的 4 GiB 上限只适用于门内；ORACLE-BASELINE §12 第 6 条
  与测试注释均已写明「出图帧超过 1 GiB 时默认配置下取不回来」。
- 已立案 #39。

## 9 挂账与风险

- 产品缺陷：默认保留上限下 61 MP 导出 `rendered_image` = `None`（§8）——塔台立项报用户，本批不修。
- 反向对照未跑（线关，§5）；默认上限那次量未跑（线关，§8）——塔台在线开时补。
- 同一文件里旧 61 MP 门文案仍是 55%（§7.1）。
- 风险：门通过证明的是「引擎导出 == 探针链」，不是「引擎 == 上游 darktable」——后者由 61 MP 基线门（不常跑）覆盖；
  本门未跑基线，偏好不比对（设计即如此）。
- 风险：`kept_bytes_limit` 抬到 4 GiB 后内存占用升高；实测峰值未单独量（两道门串行、`--test-threads=1`），
  两次门内 swap 增量为 852 MiB / 469 MiB，未触发机器告警。

## 10 自审处置

自审实例 `waves/ASH61-review.log`：首行 `FAIL / 1 error + 4 minor`，33 行。

| # | 级别 | 意见 | 处置 |
|---|---|---|---|
| 1 | error | §8 的「产品入口 = blend-demo，会报 `engine rendered no pixels`」不成立：blend-demo 引擎腿无几何放大、样本 22 MP，出图 976,089,088 B < 1 GiB，不逐出 | 已改 §8：改为「引擎语义层缺陷；blend-demo 现路径触发不了，需 ≥100 MP 或放大；产品入口未证实」 |
| 2 | minor | SKIPPED 行打 `Option` 的 Debug（`free=Some(45)%`） | 已改：SKIPPED 行改用 `describe_memory`（`free=45% swap_used=… MiB`）；仅改未起跑分支，断言路径未触 |
| 3 | minor | 报告把 22 MP 引擎门字面量指针写成 `:1114-1140`，实际 `:1112-1126` 且 `flip:None` | 已改指针与表述（两门变体 flip 均 None，等价） |
| 4 | minor | §10 为空、§11 未列 | 本节已填；§11 追加自审项 |
| 5 | minor | ORACLE-BASELINE §12 第 5 条已改 40%，而旧三门 `#[ignore]` 仍 55% | 保留 40%（用户裁决为全局线；旧三门文案在纯追加红线外，报告 §7.1/§9 已披露并留塔台） |

处置后复跑：`cargo build --release -p lightamer-cli --test ashift_gate --locked`、`cargo fmt --all --check`、
clippy、常跑部分见 §6；两道 61 MP 门未重跑（线关；改动只在 SKIPPED 分支，不在断言路径）。

## 11 验收清单

- [x] 两条新门存在、带 `#[ignore]`（40% 线文案）、文件名/变体与设计一致。
- [x] 两条门实测通过：`engine == probe at 10513x6713` / `9888x6867`，PNG 逐字节相等。
- [x] 起跑 / 收尾内存线四次读数在报告（§4）。
- [x] 耗时打印（引擎 / 探针 / 合计）。
- [x] `SKIPPED` 不计入过门（本次未触发 SKIPPED，线内起跑）。
- [x] `docs/ORACLE-BASELINE.md` §12 第 6 条、`apps/lightamer-cli/README.md` 门清单行。
- [x] 两轮设计评审 11 条逐条处置（§2）。
- [x] fmt / clippy / 常跑测试通过（§6）。
- [x] 反向对照、默认上限量：线关未做（§5/§8），塔台补——已补，见 §12 第 3、4 条。
- [x] 自审实例跑过、结论头/条数/UTF-8 核过，5 条逐条处置（§10）。
- [x] 全套、rustdoc、xtask、deny、预算门：塔台收割时跑，结果见 §12 末。

## 12 塔台收割补记（2026-12-10）

塔台在 `2f343c4a` 的测试代码上加两条临时对照测试、跑完即还原，实测如下：

1. 两道新门都过：`61mp-chain-engine engine == probe at 10513x6713`（引擎 10.3 s、探针 10.3 s）；
   `61mp-engine engine == probe at 9888x6867`（引擎 10.1 s、探针 10.6 s）；两条合计 41.66 s。
2. 进程峰值 RSS = 5091 MB（引擎那一段开始两秒内就到 4481 MB，探针加比对推到 5091）；只跑引擎
   那一段（默认上限）也到过 4395 MB。
3. 反向对照：只把第二道门传给引擎的旋转格子 2.0 改成 2.01，门在尺寸断言处变红
   （`ashift_gate.rs:1336`，`tower-ctl: engine and probe sizes`）。
4. 默认保留上限下跑主变体的引擎导出：作业状态 `Finished { cancelled: false }`，事件依次有
   `JobFinished { job: 1, success: true, cancelled: false }` 与 `RenderReady { kind: "export", generation: 1 }`，
   `rendered_image` 返回 `None`。
5. 旁证：ASH61（01:02:18）建的 `61mp-chain-engine` 工作目录是空的——失败的门会留工作目录，说明它
   当时在引擎那一步就失败，没有写出 PNG。

据此本批收三处：

- 内存线回 55%：塔台在 ASH61-R 任务书里把 55% 改成 40%，依据「引擎门与别的门一个量级（峰值
  2.5–3 GB）」经上述实测证伪（5.1 GB，两倍余量约 10 GB，与整幅演示类 4.7–5.3 GB / 55% 同档）。
  `GATE_FREE_PERCENT_MIN` 及其注释、两条新门 `#[ignore]` 文案已回 55%；旧三道 61 MP 基线门
  （探针链对基线，峰值 2.5 GB 一档）文案对齐 `docs/ORACLE-BASELINE.md` 的 40%。
- 说过头的话收窄：「默认配置下 61 MP 导出取不回来」改为按帧大小说——出图帧超过 1 GiB 才逐出，
  不旋转的 61 MP 帧 976,089,088 B 不超线。`docs/ORACLE-BASELINE.md` §12 第 6 条与
  `GATE_KEPT_BYTES_LIMIT` 注释同批改；缺陷立案 #39（§8 已补记）。
- 反向对照先红的是尺寸断言（`engine and probe sizes`），与 §5 的设想相反：2.01 改了格子尺寸，尺寸断言先不等，没走到字节断言。

塔台填（最终提交 `b7d6fc91`，2026-12-10 02:08 → 02:38）：`CI=1 Scripts/rust-test.sh` **1520 通过 / 0 失败 / 61 忽略**
（183 个结果块全是 0 失败、154 条 `Running`、30 组文档测试；fmt / clippy / `check-oracle-symbols` 在内；12 分 34 秒；
跑前跑后树干净、无 `omp -p` 孤儿）。静态门八项全绿：rustdoc 0 警告（226 秒）；`layers` 31；`check-order-sync` 97；
`check-no-iop-names` 97 / 4；`check-ashift-manual` 13；`check-oracle-symbols` 465；`cargo deny check` 四项 ok
（两条 yanked 未动，升级已批、排在 B14-1b′-3 收割之后）；`Scripts/rust-budget.sh` overall PASS（`target/` 18953 MB ≤ 20 GB；
ui 重建 146 秒 ≤ 180 秒，交换区 8.4 GB、负载 2.0，脚本判 UNRELIABLE 的 advisory）。
