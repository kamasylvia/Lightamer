# 执行 lane UP1-a（omp）：对照架和 rawprepare、hotpixels 追到基线提交 `679d594f5d`

## 背景

B3 这一波把 darktable 的 raw 头段四个模块（`rawprepare`、`hotpixels`、`temperature`、`highlights`）转写成了 Rust，对照的是 **`release-5.7.0` 标签**的源码（2026-06-19）。但项目的基线一直是 **`master` 的 `679d594f5d`**（2026-11-26，参考克隆的 `HEAD`）。用户 2026-11-29 定了规矩：**上游的改动要跟，但只跟影响像素和提交数据的；界面和 OpenCL 的不跟**。两个版本之间这四个模块的改动不小（不算空白约 2100 行），所以这是一次「换钉子」，分三段做：

- **UP1-a（你这一段）**：对照架换钉子的基础设施；`rawprepare` 和 `hotpixels` 追到 `679d594f5d`。
- UP1-b：`temperature` 追到 `679d594f5d`（参数布局升到了 v5）。
- UP1-c：`highlights` 追到 `679d594f5d`（对向法和基于分割有一批修复）。

三段做完之后，B4（去马赛克）直接从 `679d594f5d` 做。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是 `99abf1db` 或其后塔台的记账提交，先亲核。工作树里 `waves/VERIFY.md` 和几份任务书可能有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- **只跟影响像素和提交数据的改动**。图形界面的不跟；OpenCL 的不跟；和图形界面绑在一起的行为（比如界面上的提示、自动切换方法的提示）没有对应物的，不跟，并在报告里列出。
- 阶段 0 只保证解 A7R5（A-27）：DNG 增益图不做（已经没转写，上游之后的增益图改动也不跟，报告里列出）。
- **取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- 参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，它的 `HEAD` 就是 `679d594f5d`。用 `git show 679d594f5d:<路径>` 读，比较用 `git diff release-5.7.0 679d594f5d -- <路径>`。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。`github/master` 比基线还新，**不要读它**。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。

## 先读

- `crates/lightamer-oracle/README.md` 和 `crates/lightamer-oracle/tools/extract.sh`（清单每行是 `仓库名|版本|上游路径|blob 哈希|行范围|目标文件`；版本现在全是 `release-5.7.0`，版本字段用 `git rev-parse` 解析，所以填提交号也行）；`crates/lightamer-oracle/upstream/MANIFEST.md`。
- `.work/gsd/phases/rust-core/waves/` 下 B3-1b（rawprepare）、B3-1c（hotpixels）的报告和 VERIFY.md 里对应的节：当初转写时哪些地方刻意没做、哪些读法被源码纠正过。
- `crates/lightamer-iop-raw/src/modules/rawprepare/`、`crates/lightamer-iop-raw/src/modules/hotpixels/` 和它们的对照测试。
- 上游这两个文件在 `release-5.7.0..679d594f5d` 之间的提交：`git log --oneline release-5.7.0..679d594f5d -- src/iop/rawprepare.c src/iop/hotpixels.c`，逐个提交看 diff，再逐个归类。

## 要做的

**1. 对照架换钉子的基础设施。**

- 清单里每一行带自己的版本。规矩写进 README：**一个片段只有在两个版本下逐字节相同、或者消费它的模块在同一段里一起换钉子时，才可以把版本从 `release-5.7.0` 改成 `679d594f5d`**。几个模块共用的片段（比如按区域派生 CFA 表的那个函数、管线种类的判定）如果两个版本下文本不同，就先留在 `release-5.7.0`，等最后一个消费它的模块换钉子时再动；在 `MANIFEST.md` 里给这类片段加一行说明。
- 加一个检查：`tools/extract.sh --pins` 列出清单里出现过的全部版本，以及每个版本下有多少片段；再加一个单元测试或在 `--check` 里断言「除了清单里登记为等待的片段，其余都是 `679d594f5d`」。这一段做完时，`rawprepare` 和 `hotpixels` 用到的片段都必须在 `679d594f5d` 上。
- 如果 `679d594f5d` 的代码需要新的替身或者结构体字段，照 README 的规矩加，写进行为替身表。

**2. `rawprepare` 追到 `679d594f5d`。**

- 把 `release-5.7.0..679d594f5d` 之间动过这个文件的每个提交归类成四类之一，列成一张表写进报告：**跟**（影响像素或提交数据）、**界面**（不跟）、**OpenCL**（不跟）、**A-27 不做**（DNG 增益图）。每一行写提交号、标题、归类的依据（看 diff 说的）。
- 归到「跟」的，改 Rust 转写；上游的行号锚点注释跟着改。特别留意这几条：白点不高于黑位时回落到全范围（#22890）；用融合乘加让输出一致（Rust 里对应 `f32::mul_add`，一步都不能换序）；「减少 CPU 和 OpenCL 的差异」那几条里有没有动到 CPU 路径。
- 对照架里 `rawprepare` 的片段换成 `679d594f5d` 的版本，重抽、核对 blob 哈希。原来的对照门一个不许改断言，全部照旧过；如果上游的改动让某道门的**期望值**变了（比如缺省裁切不再是 0），那是上游的行为变了——门对着新版本的对照架照旧要过，并在报告里写明是哪条提交造成的。

**3. `hotpixels` 追到 `679d594f5d`。**

- 同样先归类。塔台的预期是这一段里只有界面和 OpenCL 的改动（修像素计数的显示、加 OpenCL 路径、复选框、`gui_lock`），没有要跟的；**以你读 diff 的结果为准**。
- 片段换成 `679d594f5d` 的版本，对照门照旧过。

**4. 没变的片段。** `highlights` 用到的 `lch.c`、`inpaint.c` 在两个版本下应该只有空白差异；确认之后它们留在 `release-5.7.0` 不动，等 UP1-c 一起换（它们的消费者还在旧版本上）。

## 测试

- `rawprepare`、`hotpixels` 的全部对照门在新钉子下过，断言不改。
- `--pins` 的输出符合预期；「除了登记为等待的片段都是 `679d594f5d`」的断言在这一段做完时成立。
- `temperature`、`highlights` 的对照门照旧过（它们的片段还没动）。
- 多模块链的对照门照旧过。

## 每一步的内存约束

- 不变。测试只用瓦片，取瓦片用 `pipe_input(region)`，同一个测试二进制里不许并发加载多张。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于 895 加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh rawprepare --check` 和 `hotpixels --check` 逐字节一致（版本是 `679d594f5d`）；`temperature --check`、`highlights --check` 照旧一致。
- 归类表完整：两个文件在 `release-5.7.0..679d594f5d` 之间的每个提交都有归类和依据。
- `NOTICE` 里对照架那一条写清了现在每个模块钉在哪个版本；`crates/README.md` 里对照架那一行跟着改。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/UP1a-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/UP1a-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-raw/`、`crates/lightamer-testkit/`、`NOTICE`（只许动对照架那一条）、`crates/README.md`（只许动对照架那一行）、`.work/gsd/phases/rust-core/waves/UP1a-REPORT.md` 和 `UP1a-review.log`。其它一律不动；确有必要动别处（比如共享片段的版本牵连到别的模块的测试），先在报告里写明为什么，改动压到最小。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的归类（比如一条提交里界面和像素的改动混在一起），写清楚你的读法和依据，拿不准的按「跟」处理，不要漏。总墙钟不超过 5 小时。

## 交付

一个提交；`waves/UP1a-REPORT.md`（归类表、换钉子的规矩和「还在等待」的片段清单、`--pins` 的输出、每道门的结论、哪些门的期望值因为上游行为变了而变、验收清单每条的命令与输出）；`waves/UP1a-review.log`。stdout 最后一条消息一次性完整输出：结论、归类表的摘要（跟了几条、不跟几条、各是什么）、没做的、commit 哈希。
