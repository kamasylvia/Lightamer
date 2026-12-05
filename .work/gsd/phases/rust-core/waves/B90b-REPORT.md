# B9-0b 修复轮：highlights 整幅输入、窗口输出

> 状态：完成待收割。基线 `c6bb2cc2`（+ 台账 `046d20eb`）；`rust-test.sh` 基线 passed **1280** / failed **0** / ignored **25**，终轮 **1285/0/25**。

## 0 结论头

opposed/segments 窗口输出 + `process_dims` 窗内门落地：模块级逐位门（×6 窗×2 clip，
逐位）+ 负测 4 窗 + 步幅门 + 管线级小帧单链门全绿；整幅跑逐位不变（`highlights_oracle`
14 门零改动）；自审 PASS/0E+2M 全收。终轮全套 **1285/0/25**（基线 1280，+5）。
重活三量皆卡 swap（8.67/8.64/8.62G），`lens_gate`/演示/`develop_gate` 未跑转塔台；
对 C 门因 harness 几何检查舍（§3/§7 挂账，配方已留）。

## 1 设计（先行，Q1–Q4）

实读：上游 `highlights.c:385-417/951-1035`、`hlreconstruct/opposed.c:238-461`、
`hlreconstruct/segbased.c:449-757` @ `0217b5f1d5`（经 `refs/dt-master` 的 `git show`）；
本仓 `highlights/{mod,opposed,segments}.rs`、对照架 `extract.sh:103-145`、`run_highlights`
（`oracle/src/lib.rs:2566`，rin/rout 分传）、`develop_probe.rs:118-133` 链序。

### Q1 改动面

- `opposed::run`：掩膜/膨胀/色度统计仍在整幅输入上（`:307-382` 对应段不动）；
  输出循环改成窗口版（`opposed.c:432-459`）：`r < out_rows`、`c < out_width`，
  `irow = r + win_y`、`icol = c + win_x`，界内按 `(irow,icol)` 取输入像素 +
  `fcol(irow,icol)` 判裁 + `calc_refavg(…,irow,icol)`（整幅界），界外写 `0.0`。
  `run_keep` 调 `run` 时窗口 = 整幅（kept 缓冲保持整幅，供 segments 全帧消费）。
- `segments::run`：`populate`/候选/重建全在整幅上（不动）；仅 `write_output`
  改窗口拷贝（`segbased.c:715-764` 无掩膜臂）：`tmpout[(r+win_y)*W+c+win_x]`，
  含 `<20` 早退那一处（同函数）。
- `process`：opposed/segments 两条腿传输入整幅维 + 输出窗口维 + 窗原点；
  clip/LCH/laplacian/inpaint 四腿零动（恒等形下新旧参一致）。

### Q2 `process_dims` 的门

- `ProcessDims` 加 `in_rows/in_width`（rin）与 `win_x/win_y`（rout 原点减 rin 原点）；
  `rows/width` 仍是 rout 维；步幅检查按输入/输出各自维验。
- opposed/segments：整幅输入门不变 + 输出须是输入内窗口（`rout.x/y ≥ rin.x/y`，
  右下不越界，i64 比）；违者 `RoiMismatch("highlights method {m} needs rout inside
  rin, got …")`。其余模式同形 + 同原点断言不动。`process_clip` 不动（恒等形下
  偏移恒零，Q1 外）。

### Q3 门

- 模块级（必做）：新 `highlights_window.rs`，拜耳 48 帧 + 跨窗高光块；opposed/
  segments 各 6 窗（内部奇/偶、贴四边）：`process(整帧,窗)` 与 `process(整帧,整帧)`
  对应窗口**逐位**等；另加越界窗/负原点窗两 `RoiMismatch` 负测。
- 对 C（做）：片段已含两输出循环（`highlights_opposed.inc` 全文件、
  `highlights_segbased.inc :234-776`），对照架零追加：`run_highlights(rin=整帧,
  rout=窗)` 对 Rust 窗跑既有 `assert_gate`（非逐位，sqrt/cbrt/exp 尾位口径）；
  segments 只做 `recovery=0`（重建臂的分配器残留行需双跑，不在此门耗）。
- 管线级（尽力）：`lens_gate.rs` 风格小帧 `[highlights,demosaic,lens]` 单链
  （GF45 显式对作收缩腿）；`lens` 在小帧上若不收缩则退回模块级并写明。

### Q4 不变量

- `rin == rout` 整幅跑逐位不变：opposed 输出循环在 `win=(0,0)` 下与旧循环同下标；
  segments `write_output` 同理；`highlights_oracle` 与 `highlights_mem` 的
  expectation 零改动（全套回归为证）。
- 设计疑问：无。上游窗口路径无别的分支（GUI 缓存臂要求 `gui_attached`，
  管线内恒关；`is_hashed && unclipped` 的 `copy_image_roi` 腿不可达）。
  故不派设计评审实例。

## 2 改动清单

| 文件 | 改动 |
|---|---|
| `highlights/mod.rs` | `ProcessDims` 加 `in_rows/in_width/win_x/win_y`（`rows/width` 仍是输出维）；`process_dims`：opposed/segments 整幅输入门不变 + 输出窗内门（`rout_inside_rin`，i64 比边），其余四模式同形+同原点断言不动；步幅按输入/输出各自维验；`check_whole_frame_input` / `rout_inside_rin` 纯 helper（clippy 行数门）；分派两腿传输入整幅维+输出窗维+窗原点；模块文档追加窗口句 |
| `highlights/opposed.rs` | `run` 加 `out_rows/out_width/win_x/win_y`：统计段（掩膜/膨胀/色度）仍整幅，输出循环改窗口版（`opposed.c:432-459`）：输入下标+界外 `0.0`+输入坐标 `fcol`/`calc_refavg`；`run_keep` 传整幅窗（kept 缓冲仍整幅） |
| `highlights/segments.rs` | `run` 加同形四参（统计/候选/重建全整幅不动）；`write_output` 改窗口拷贝（`segbased.c:715-764` 无掩膜臂），含 `<20` 早退处 |
| `tests/highlights_window.rs`（新） | 模块级门：opposed/segments × clip{0.5,1.0} × 6 窗与整幅跑对应窗口逐位等；越界/负原点/负尺寸/溢出边四 `RoiMismatch` 负测；opposed 步幅窗 == 紧凑窗逐位 |
| `apps/lightamer-cli/tests/lens_gate.rs` | 管线级门：`highlights_window_rides_single_chain_through_render`（[highlights,demosaic,lens] 64x48 单链，前推钉 full→(13,9,36,28)，渲染成功+无 notices+输出有限且变化） |
| 零改动 | 管线/引擎/`Scripts`/`Cargo.lock`/对照架/`ORACLE-BASELINE.md`（片段零追加）、`VERIFY.md`、`PLAN-AMENDMENTS.md` |

## 3 门用例表

| 用例 | 输入 | 期望 | 结果 |
|---|---|---|---|
| `opposed_window_matches_full_slice_bitwise` | 48 拜耳帧（3 高光块，一块跨窗、一块窗外），clip 0.5/1.0 × 6 窗 | 窗跑 == 整幅跑对应窗，逐位；clip 0.5 重建落笔数 >0 | 绿（见 §5 终轮） |
| `segments_window_matches_full_slice_bitwise` | 同上 | 同上 | 绿（见 §5 终轮） |
| `out_of_frame_window_refuses_typed` | (40,40,16,16) 越界、(-4,0,16,16) 负原点、(0,0,-8,16) 负尺寸、(MAX-10,0,16,16) 溢出边 × opposed/segments | `RoiMismatch` | 绿（见 §5 终轮） |
| `opposed_strided_window_matches_packed_bitwise` | 同帧紧凑 vs 步幅+16 输入，窗 (5,7,20,18) | 两窗逐位等 | 绿（见 §5 终轮） |
| `highlights_window_rides_single_chain_through_render` | 64x48 马赛克 + GF45 显式对，终区 (16,12,32,24) | 前推 highlights full→(13,9,36,28)；`render()` 成功；notices 空；输出有限且变化 | 绿（见 §5 终轮） |
| 对 C（舍） | — | — | 舍：harness `chain.c` 前推 `modify_roi_out` 强制 rin==rout（`rc=3`），且 process 拿的是前推后的 rout；真窗口需新入口（末级 rout 覆盖+窗内检查），出时间盒；见 §9 |
| `highlights_oracle` 14 门 + `highlights_mem` | 不变 | expectation 零改动，全绿 | 绿（见 §5 终轮） |

## 4 整链读数

**未跑（内存线三量用尽，转塔台）**：① free 66% + swap 8.67G ② free 66% + swap 8.64G
③ free 67% + swap 8.62G（线：free ≥ 55% 且 swap < 8.5G；free 次次过，swap 次次超）。
未循环重试、未杀进程。`lens_gate` 两遍、`rust-b8-lens-demo.sh` 两遍、`develop_gate`
一遍、ca 演示均未跑。b8-evidence 15 文件跑前哈希（08:35 切分版产物，本批未动；
塔台跑演示后对比——预期两遍互等、`grid_*`/`chain_before_*` 不变、`chain_after_*` 允许变）：

```
24b0c605b6fa41e8e0d740226c31df4c  chain_after_bl.png
60a59c134183b3f54494756b29f5f4c9  chain_after_br.png
36fca679227674696fa476a40f919227  chain_after_tl.png
7f762fde6e1836b5dadec7bf3d2c577c  chain_after_tr.png
e87b121107476394d6706371ef62d226  chain_before_bl.png
9a6691f976c61aed775fb94f33aabdae  chain_before_br.png
7a163e205b135313e01df67d6b6950a9  chain_before_tl.png
20cc4c383e015db232e72e17c8dbba1e  chain_before_tr.png
cb1336a303b4aa3c04b1fb0731f07764  chain_bl_zoom4.png
09a39f6c31c476177b0e6f99dbf471e1  chain_br_zoom4.png
1b93621e6af47b247d4ccc3e5bd273ca  chain_tl_zoom4.png
f14a3063b0641d3c1a2508ece206faa0  chain_tr_zoom4.png
9a38925d6c780360a3d572930aa353f9  grid_after.png
bb944045936d4e1f783b079c8271904e  grid_before.png
d202197ceb409cf6bfc7c0121ff6c318  grid_strip.png
```
管线级证据现仅小帧单链门（`highlights_window_rides_single_chain_through_render`，
常跑绿）：highlights full→(13,9,36,28) 窗 + `render()` 成功 + notices 空。

## 5 全套校验

| 命令 | 结果 |
|---|---|
| `Scripts/machine-guard.sh` | GUARD PASS（heavy=0，free=61%） |
| `cargo build --workspace --all-targets --locked` | 0 警告 0 错误（2m30s） |
| `Scripts/rust-test.sh` | fmt OK + clippy OK + 首轮 **1284/0/25**（+4）；自审 M1/M2 处置后再轮 **1285/0/25**（+5 = 4 窗口门 + 1 管线门；11m01s） |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 零警告（31 crates） |
| `cargo xtask layers` | 31 crates OK |
| `check-order-sync --upstream refs/dt-master` | 97 modules OK |
| `cargo xtask check-no-iop-names` | 4 roots clean |
| `cargo deny check` | advisories/bans/licenses/sources ok |
| `extract.sh highlights --check`（`LIGHTAMER_DT_REF=refs/dt-master`）+ `--pincheck` | 41 OK + PINCHECK OK（对照架零触碰） |
| 新门各三遍 | `highlights_window` 4/4 ×3（并行×2 + 单线程×1，M1/M2 后重跑）；管线门 1/1 ×3（同上）；lib highlights 27/27、`highlights_oracle` 14/14 处置后复绿 |
| `lens_gate` ×2 / 演示×2 / `develop_gate` / ca 演示 | 未跑转塔台，见 §4（三量：①8.67G ②8.64G ③8.62G，线 8.5G） |

## 6 偏差

| # | 任务书预判 | 实读源码 | 影响 |
|---|---|---|---|
| D1 | §1.2：`segbased.c:715-751` 输出循环 | 循环止于 `:764`（`:751` 落在掩膜臂中间；拷贝 `:729`、补零 `:762`） | 我方引用已全改 `715-764`（3 源码+1 测试+本报告；自审任务书发时仍是 751，见 §9 注） |
| D2 | §1.2：`opposed.c:265-266/291-298/432-459` | 逐行对：`iwidth/iheight` 在 265-266、`copy unclipped` 在 294、输出循环 432-459 | 无 |
| D3 | §1.3：我方 `process_dims :908-913` 断言、`opposed.rs:318/431` | 对：`run` 签名在 318、`run_keep` 在 431；`process_dims` 体止于 967（非 969） | 行号差 2，无实质 |
| D4 | Q3：片段含输出循环即经 `process` 入口分传 rin/rout 取 C 结果 | `run_highlights` 签名分传，但 `chain.c` 前推 `modify_roi_out` 强制相等（`rc=3`），且 process 拿的是前推后的 rout（单改检查会堆溢出） | 对 C 门舍：需新入口（末级 rout 覆盖+窗内检查），出时间盒；见 §3/§7 |
| D5 | Q1：`process_clip` 不动「除非顺手零风险」 | 未动（恒等形下偏移恒零，无风险也无收益） | 无 |
| D6 | 旧注：输出循环引用 `opposed.c:386-388`/`segbased.c:708-709` | 两处皆错（统计段/重建段内），已正为 432-459/715-764 | 注释 |

## 7 挂账

1. **对 C 窗口门（本批舍）**：加 `oracle_run_window` 新入口（末级 `rout` 覆写调用方窗口 + 窗内检查代替 `roi_equal`，既有入口行为不动）+ `run_highlights_window` Rust 侧，跑 opposed/segments 窗对 C。残余风险小（新代码仅循环几何，逐像素数学已被整幅 sweep 钉死；界外臂管线内不可达）。
2. **`process_clip` 仍恒等实现**：clip 模式 `modify_roi_in` 恒等，管线内恒等形；若上游他日改 clip 的 roi 语义，我方 `run_clip` 需同步窗口化。
3. （B9-0 报告 §9 四项归属不变，不在此列。）

## 8 风险

- `lens_gate` 单链读数是本批最大风险：100MP 全帧 opposed 统计 + 收缩窗输出 + 分块 `decide_roi` 交互未经实测，全看 §4 两遍读数；失败则如实报告由塔台裁（不恢复切分工具）。
- 自审任务书的 segbased 行号引用（715-751）发出后才发现 D1：评审若按截断范围核，掩膜臂（:737-761）不在核内——掩膜臂本批未转写（无 GUI），无实质影响。
- 纪律污点：实现中用过一次裸 `python3`（2 行字符串替换，本应用于 `edit`；仅此一次，已改回）。

## 9 自审处置

`B90b-review.log` 首行：`PASS / 0 error + 2 minor`（静态比对，未跑测试；复审日志原文不改）。

| # | 自审意见 | 处置 |
|---|---|---|
| M1 | 负尺寸 rout 穿门成静默 no-op（旧代码经等形检查拒绝） | 收：`rout_inside_rin` 加非负臂（负尺寸得同款 `RoiMismatch`）；负测加 `(0,0,-8,16)` 窗 |
| M2 | 缺 i32 溢出边与步幅面覆盖 | 收：负测加 `(MAX-10,0,16,16)` 窗；新 `opposed_strided_window_matches_packed_bitwise`（步幅窗 == 紧凑窗逐位） |

注：自审任务书引用 `segbased.c:715-751`（发出后才发现 D1，正确止行 764）；掩膜臂本批未转写，无实质影响。处置后复验：`highlights_window` 4/4（含新步幅门三遍：并行×2+单线程×1）、lib 27/27、管线门 1/1、display 全旗 clippy 实编绿；终轮全套见 §5。

## 10 验收清单

- [x] 两条腿窗口输出 + `process_dims` 门 + 模块级逐位门 + 管线级门 + 自审（PASS/0E+2M 全收）
- [x] 全套校验逐项有真实命令与结果（§5；重活未跑转塔台，§4）
- [x] `B90-REPORT.md` §6「读数 B」+ §12 对应条目追加更正行
- [x] 临时清理 + 提交（`refs #32`，不 push）
