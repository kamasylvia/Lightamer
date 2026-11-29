# 执行 lane UP1-b（omp）：`temperature` 追到基线提交 `679d594f5d`

## 背景

B3 把 darktable 的 raw 头段四个模块转写成了 Rust，对照的是 `release-5.7.0` 标签（2026-06-19）。项目的基线是 `master` 的 `679d594f5d`（2026-11-26，参考克隆的 `HEAD`）。用户 2026-11-29 定了规矩：**上游的改动要跟，只跟影响像素和提交数据的；界面和 OpenCL 的不跟**。换钉子分三段：UP1-a 换了对照架的基础设施，并把 `rawprepare`、`hotpixels` 追到了基线；你这一段把 **`temperature`** 追过去；UP1-c 追 `highlights`。

塔台已经看过的：`temperature.c` 从 5.7.0 到基线有 16 个非合并提交，多数是 gtk4 的界面准备；参数结构升到了 **v5**，多了一个布尔参数 `late_correction`（「为色彩校准准备数据」），原先靠预设值表达的「D65 晚校正」变了形态。可能有行为变化的提交（要你逐个读 diff 确认）：

- 11-14 `291009ffd5` give legacy params the same mode in the pipe and the GUI
- 11-10 `3b875937e5` as shot and camera reference use the image's multipliers
- 11-04 `fd7ddaf7cc` colorcalibration also for manual wb (#20304)
- 10-29 `36abf2dd8b` Fix chroma late_correction if temperature is disabled
- 11-12 的三条是相机预设的匹配和查找（界面侧；我们没有预设表，见下）

同一个钉子上 `src/common/colorspaces.c` 和 `colorspaces_inline_conversions.h` 也变了不少，温度模块用到的矩阵函数有没有变，要你看。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段（UP1-a）的提交，先亲核。工作树里 `waves/VERIFY.md`、`PLAN-AMENDMENTS.md` 和几份任务书可能有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- **只跟影响像素和提交数据的改动**。图形界面的不跟；OpenCL 的不跟；和界面绑在一起、我们没有对应物的行为，不跟，并在报告里列出。
- 阶段 0 只保证解 A7R5（A-27）。**机身的白平衡预设表没做**（归设置面板那一波）：依赖预设表的模式和查找不跟；某个预设或模式离开预设表就算不出正确结果的，返回分了类型的拒绝，并在报告里写明，**不许悄悄用别的值代替**。
- **取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- 参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，`HEAD` 就是 `679d594f5d`。用 `git show 679d594f5d:<路径>` 读，比较用 `git diff release-5.7.0 679d594f5d -- <路径>`。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。`github/master` 比基线还新，**不要读它**。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。
- darktable 的历史文件兼容不是强制项（A-12）：上游的 `legacy_params`（v4 到 v5 的迁移）不转写，报告里记一笔。

## 先读

- `crates/lightamer-oracle/README.md`（UP1-a 刚加的「一个片段什么时候可以换版本」的规矩、`tools/extract.sh --pins`、`--check`）。
- `waves/UP1a-REPORT.md`（归类表怎么列的、哪些片段还在等待）和 `.work/gsd/phases/rust-core/waves/` 下 B3-2a、B3-2d 的报告：温度模块当初怎么转写的，晚校正那两组系数（机内系数、D65 系数）上游在哪算、我们怎么对上的。
- `crates/lightamer-iop-color/src/modules/temperature/` 全部和它的测试；`crates/lightamer-iop-traits/src/state.rs` 里 `PipeState` 的温度子状态；`crates/lightamer-testkit/tests/` 里温度的链测试和晚校正的链测试。
- 上游 `src/iop/temperature.c` 在 `release-5.7.0..679d594f5d` 的提交（`git log --oneline release-5.7.0..679d594f5d -- src/iop/temperature.c`），逐个看 diff；再看 `src/common/colorspaces.c`、`colorspaces_inline_conversions.h` 里被温度模块调到的函数在两个版本下有没有变。

## 要做的

**1. 归类表。** 把动过这个文件的每个提交归成四类：**跟**（影响像素或提交数据）、**界面**（不跟）、**OpenCL**（不跟）、**预设表**（依赖机身预设表，不跟，见上）。每行写提交号、标题、归类的依据。拿不准的按「跟」处理，不要漏。

**2. 对照架里温度模块的片段换到 `679d594f5d`。** 它用到的公共片段（颜色空间矩阵函数、内联换算、CIE 表）按 README 的规矩：两个版本下逐字节相同的直接换；变了的，只有温度模块一个消费者就跟温度一起换，还有别的消费者在旧版本上就先不动并登记为等待。重抽、核对 blob 哈希；需要新的替身或结构体字段，照规矩加，写进行为替身表。

**3. 转写追到基线。** 归到「跟」的改动，改进 Rust：

- 参数：照基线的参数结构（四个系数、预设标签、新的布尔参数）。参数描述、校验跟着改。**这个模块的参数是存进会话库的编辑历史里的**：参数布局变了，旧测试数据里的条目怎么处理（读不出来的是分了类型的失败还是回落缺省），以仓库里历史模型的既有规矩为准，并在报告里写明。
- `commit`、`process`、往链上状态发布的那几样（启用标志、系数、晚校正标志、机内系数和 D65 系数两组数）：照基线的源码。「手动白平衡也做色彩校准」「温度模块关断时晚校正的修正」「机内和相机参考用图像自己的乘数」这几条，读清它们改的是哪一处，逐条落实。链上状态需要加字段就加（`PipeState` 是固定大小的栈数据，有测试钉着大小上限，放宽时写明现在的字节数）。
- 浮点一步一步算，不许合并或换序；lcms2 只经 `lightamer-color` 那层薄封装。
- 行号锚点注释跟着改到基线。

**4. highlights 先不动。** 它还在 5.7.0 上，由 UP1-c 追。多模块链（`rawprepare` → `temperature` → `highlights`）的对照测试照旧要过：对照架里温度模块是新版本、highlights 是旧版本，我们的 Rust 也是这个组合，两边应当一致。如果不一致，说明上游这两个版本之间通过链上状态传的东西变了形状——**停下来**，把差异写进报告，不要去改 highlights 的转写。

## 测试

- 原有的对照门在新钉子下过。断言一个不许放宽；某道门的**期望值**因为上游行为变了而变的，对着新版本的对照架照旧要过，并在报告里写明是哪条提交造成的。
- 新增（每条行为改动至少一道）：手动白平衡下两组系数的发布；温度模块关断时的晚校正；机内模式用图像自己的乘数；新布尔参数开和关各一遍；依赖预设表的模式是分了类型的拒绝。
- 下游不变：`highlights` 自己的对照门、`rawprepare`、`hotpixels` 的门照旧过。

## 每一步的内存约束

- 不变。两组系数是栈上的定长数组；测试只用瓦片，取瓦片用 `pipe_input(region)`，同一个测试二进制里不许并发加载多张。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh temperature --check` 逐字节一致（版本是 `679d594f5d`）；`--pins` 里温度模块的片段都在 `679d594f5d` 上；其它模块的 `--check` 照旧一致。
- 归类表完整：每个提交都有归类和依据。
- `NOTICE` 里对照架那一条、`crates/README.md` 里对照架那一行，跟着写清各模块现在钉在哪个版本；`docs/PIPELINE.md` 里链上状态的温度部分跟着改。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/UP1b-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/UP1b-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-color/`、`crates/lightamer-color/`（只有矩阵函数跟着上游变的时候）、`crates/lightamer-iop-traits/`（只许改温度子状态和那个大小测试）、`crates/lightamer-history/`（只有在参数布局变化确实需要历史模型配合的时候，改了要写明为什么）、`crates/lightamer-testkit/`、`docs/PIPELINE.md`、`NOTICE`（只许动对照架那一条）、`crates/README.md`（只许动对照架那一行）、`Cargo.lock`（只许因测试依赖多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/UP1b-REPORT.md` 和 `UP1b-review.log`。其它一律不动。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 5 小时。

## 交付

一个提交；`waves/UP1b-REPORT.md`（归类表、参数怎么变的、每条行为改动落在哪、哪些门的期望值因为上游行为变了而变、`PipeState` 现在的字节数、`--pins` 的输出、验收清单每条的命令与输出）；`waves/UP1b-review.log`。stdout 最后一条消息一次性完整输出：结论、归类表的摘要、没做的、commit 哈希。
