# 续做 lane UP1b-resume（omp）：把 temperature 追到基线这件事收完

## 发生了什么

上一条 lane（任务书是 `waves/UP1b-prompt.md`，**先完整读它**，背景、规矩、纪律、验收清单都在里面）做完了转写、测试、文档和报告的前半，然后在 14:43 **在后台的全套测试还没跑完的时候就结束了**——它的日志最后一行是「全套仍在跑（bg_6）…等 bg_6 唤醒后跑 lint/演示/收尾」。这是任务书明令禁止的。现在的工作树就是它留下的半成品：

- 25 个已跟踪文件被改（温度模块的转写和测试、链上状态、对照架的清单和温度模块的片段、对照架的构建脚本和胶水、三个链测试、文档、`NOTICE`），另有 4 个新片段没被跟踪（对照架 `upstream/` 下的 `temperature_equal_chroma.inc`、`temperature_feqf.inc`、`temperature_wb_neutral.inc`、`temperature_wb_struct.inc`）。
- **没有任何提交**，没有 stash。
- `waves/UP1b-REPORT.md` 写了前半（约 14 KB），验收清单的后半没填；`waves/UP1b-review.log` 不存在。
- 后台那个测试作业已经不在了，结果没人知道。

你来做收尾。**先盘点再动手，对半成品不推倒重写**：上一条 lane 做对的部分原样保留，你补的是它没做完的。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD = `d6793151`。全程中文，代码注释和标识符英文，commit message 英文。两个技能文件照原任务书先读：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。

## 要做的（按顺序）

**1. 盘点。** `git status` 和 `git diff --stat` 看全貌；读 `waves/UP1b-REPORT.md` 看上一条 lane 声称做完了什么；读温度模块的 diff（`crates/lightamer-iop-color/src/modules/temperature/mod.rs`）和对照架的清单改动，对照原任务书「要做的」四条逐条判断：做了、没做、做了一半。盘点结果（一张小表）写进报告的最前面。

**2. 把验证跑完——这次要跑到底。** 全套测试、六条不崩溃 lint、文档、`cargo fmt --check`、`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`、五个演示脚本、四个模块的 `tools/extract.sh <模块> --check`、`--pins`、`--pincheck`（原任务书的验收清单逐项）。

- **如果命令被移到后台：不许结束你的回合。** 用短的命令反复查它的状态，直到它真的结束，再读它的输出文件，然后才做下一步。上一条 lane 就是在这里出的错。
- 红了就修。修的时候照原任务书的规矩（以基线的源码为准；对照门的断言不许放宽）。

**3. 补完报告** `waves/UP1b-REPORT.md`：盘点小表；归类表的摘要；每道门的结论和哪些门的期望值因为上游行为变了而变；`PipeState` 现在的字节数；`--pins` 的输出；验收清单每条的命令与输出。上一条 lane 已经写对的部分留着。

**4. 自审。** 另起一个只读的 `omp -p` 实例审这次的改动（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现写进 `waves/UP1b-review.log`）。有发现就修，修法记进报告的一节「复审」。**修完之后把第 2 步整套再跑一遍。**

**5. 并成一个提交。** 逐路径 `git add`（包括那 4 个新片段和报告、复审日志），禁 `git add -A`。subject 用 `feat(rust-core): UP1-b re-pin temperature to 679d594f5d`，body 写 what + why，带 `refs #32`。**零 push。** `git show --name-only HEAD` 只含原任务书「纪律」里允许的路径（外加 `UP1b-REPORT.md`、`UP1b-review.log`）。

**6. 清掉你自己建的临时文件，退出。**

## 纪律（和原任务书一样，重申要紧的）

- **不碰**：`.mimosa/`（安全扫描钩子的目录，不是你的）、`evidence/gui/paste-tiers.csv`（以前波的未跟踪文件）、`.work/` 下塔台没提交的文件和以前各波的未跟踪文件。
- 允许改的路径就是原任务书「纪律」里列的那些。
- 构建之前跑一次 `Scripts/machine-guard.sh`。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。不跑 Swift，不开图形程序，不运行 darktable，不下载安装任何软件，不读凭据文件，不碰别人的 omp 会话和重活。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 3 小时。

## 交付

一个提交；填完的 `waves/UP1b-REPORT.md`；`waves/UP1b-review.log`。stdout 最后一条消息一次性完整输出：盘点小表的结论、验收清单每条的结果、复审的结论头、commit 哈希。
