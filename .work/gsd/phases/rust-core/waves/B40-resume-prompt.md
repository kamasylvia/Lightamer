# 续做 lane B40-resume（omp）：把「流式跨过像素格式变化」收完

## 发生了什么

上一条 lane（任务书 `waves/B40-prompt.md`，**先完整读它**）已经写完了生产代码和 6 个测试：流式那条路能在一半的地方换像素格式，管线 crate 自己的测试 137 个全过，`FormatChange` 这个拒绝变体已经删干净，`docs/PIPELINE.md` 也改了。然后它在 19:13 **在后台的工作区 clippy 还没跑完的时候结束了**——日志最后一行是「工作区 clippy（bg_4）在飞，等它注入后继续」。它自己列的没做完的：复验管线 clippy、全量测试、内存测量、五个演示、报告后半、提交、自审。

现在的工作树就是它留下的半成品：`crates/lightamer-pipeline/src/stream.rs` 和 `docs/PIPELINE.md` 被改（没有提交），`waves/B40-REPORT.md` 写了一部分（约 6 KB），没有复审日志。

你来做收尾。**先盘点再动手，对半成品不推倒重写**。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD = `fe73dc52`。全程中文，代码注释和标识符英文，commit message 英文。两个技能文件照原任务书先读：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。

## 要做的（按顺序）

**1. 盘点。** `git status`、`git diff --stat`、读 `waves/B40-REPORT.md`、读 `stream.rs` 的 diff。对照原任务书「要做的」三条和「测试」六条逐条判断：做了、没做、做了一半。盘点小表写进报告最前面。

**2. 把验证跑完。** 原任务书验收清单逐项：六条不崩溃 lint（`CARGO_INCREMENTAL=0`，全工作区、所有目标）、全量测试（`--workspace --locked --no-fail-fast -j6`，总数不少于 913 加新增的）、文档、`cargo fmt --all --check`、`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`、五个演示脚本、`git grep -n 'FormatChange' -- crates apps` 零命中。

- **长命令拆成小步，别让一条命令跑到被移到后台**：先单独跑一次 `cargo build --workspace --all-targets --locked -j6`（这一步最长），编完之后再跑测试和 lint，每条命令就能在前台结束。
- **万一命令还是被移到后台：不许结束你的回合。** 用短的命令反复查它的状态，直到它真的结束，再读它的输出文件。上一条 lane 就是在这里出的错。
- 红了就修（照原任务书的规矩：预算不够是分了类型的失败、发生在分配之前能判定的部分都要前置；流式和整帧逐字节相等）。

**3. 内存测量**（原任务书第 2 条）：合成一张两亿像素的单通道图，过一个「单通道 → 四通道」的测试模块再接一个有 `overlap` 的四通道模块，用 `/usr/bin/time -l` 量峰值常驻和峰值占用；和 B1d-b 报告里同尺寸的数并排写进报告。量之前先看一眼内存够不够（上一条 lane 提醒过：两亿像素的条带测试常驻约 7 GB）；不够就等，或用一亿像素量并写明。

**4. 补完报告** `waves/B40-REPORT.md`：盘点小表；怎么切的格式段、暂存平面怎么分配和记账（上一条 lane 写了的部分留着）；规划和拒绝各改了什么；内存两个数和 B1d 的对照；验收清单每条的命令与输出。

**5. 自审。** 另起一个只读的 `omp -p` 实例审这次的改动（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现写进 `waves/B40-review.log`）。有发现就修，修法记进报告的一节「复审」。**修完之后把第 2 步整套再跑一遍。**

**6. 并成一个提交。** 逐路径 `git add`，禁 `git add -A`。subject 用 `feat(rust-core): B4-0 stream across a mid-chain pixel-format change`，body 写 what + why，带 `refs #32`。**零 push。** `git show --name-only HEAD` 只含原任务书「纪律」里允许的路径（外加报告和复审日志）。

**7. 清掉你自己建的临时文件，退出。**

## 纪律（和原任务书一样，重申要紧的）

- 允许改的路径就是原任务书「纪律」里列的那些。
- **不碰**：`.mimosa/`（安全扫描钩子的目录）、`evidence/gui/paste-tiers.csv`、`.work/` 下塔台的文件和以前各波的未跟踪文件。
- 构建之前跑一次 `Scripts/machine-guard.sh`。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。不跑 Swift，不开图形程序，不运行 darktable，不下载安装任何软件，不读凭据文件，不碰别人的 omp 会话和重活。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 3 小时。

## 交付

一个提交；填完的 `waves/B40-REPORT.md`；`waves/B40-review.log`。stdout 最后一条消息一次性完整输出：盘点小表的结论、验收清单每条的结果、内存两个数、复审的结论头、commit 哈希。
