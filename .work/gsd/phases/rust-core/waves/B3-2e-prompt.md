# 执行 lane B3-2e（omp）：highlights 的「基于分割」——分块、分割、距离变换那一套

## 背景

B3 这一波转写 darktable 的 raw 头段四个模块，`highlights` 的六个方法用户已裁决全做。到上一段为止做了五个：剪切、LCH 外推、对向、小波重建、补绘。你这一段做最后一个，也是最大的一个：**基于分割**（上游方法名 `DT_IOP_HIGHLIGHTS_SEGMENTS`）。它先走一遍对向法的预处理，再把过曝区分割成块，按块做重建。现在选到它是分了类型的拒绝。

上游的体量：`src/iop/hlreconstruct/segbased.c`（758 行）加 `segmentation.c`（664 行），再带两个有实现的帮手 `src/common/distance_transform.{h,c}` 和高斯快速模糊（自己找它在哪个文件），以及纯头文件 `box_filters.h`、`fast_guided_filter.h`、`bspline.h`、`noise_generator.h`。这一段以分块、分割、距离变换这套为主干。

和上一段一样的三条规矩：原样取上游，逐行转写成 Rust，对照架逐像素比。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段（B3-2d）的提交，先亲核。工作树里 `waves/VERIFY.md` 和几份任务书有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- 阶段 0 只保证解 A7R5（A-27）。**取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- darktable 的上游基线钉在 `release-5.7.0`（参考克隆里 `github/master` 已经往前走了，**不要读它**，只用标签）。参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，用 `git show release-5.7.0:<路径>` 读。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。

## 先读

- `crates/lightamer-oracle/README.md`；`waves/B3-2b-REPORT.md`（对向法怎么落地、整张图的三重门）、`waves/B3-2c-REPORT.md`（头文件怎么拖进来编过、分块等价怎么测）。
- 已落地的模块 `crates/lightamer-iop-display/src/modules/highlights/`：`opposed.rs` 是这一段的预处理，直接复用，**不要重抄一遍**。
- 上游 `src/iop/highlights.c` 的 `process` 里分割那一路（先 `_process_opposed`，再 `_process_segmentation`）、`modify_roi_in`（分割和对向一样要整张图）、`tiling_callback` 里分割那一段（它不切块，只算内存用于检查）、`commit_params`（这个方法不允许分块）。
- 上游 `hlreconstruct/segbased.c` 和 `segmentation.c` 全文；参数里「候选」「合并」「重建模式」三个是这一段用的。

## 三条要先查清的事（查清了再动手，结论写进报告）

1. **随机数**：重建的最后一步会加泊松噪声。上游用的是 `noise_generator.h` 里的 `splitmix32` 播种加 `xoshiro128plus`，种子由块的左上角坐标和两个常数定下来——**是确定的**。转写必须逐位复现这个序列；噪声里的指数和对数两边调的是同一个系统的数学库。如果对不上，先查种子和取整，不要换生成器。
2. **并行的归约顺序**：这两个文件里有十几处 OpenMP 循环。哪些是各写各的（可以并行），哪些有归约或前后依赖（顺序会影响结果），逐处分类；后者照上游的顺序写，前者用 rayon。
3. **整张图**：分割法要整张图，照对向法的做法表达（要求的输入区域是整张；流式路在分配之前拒绝；整帧被切块时核对区域）。

## 要做的

**1. 对照架加这个方法**（照 README）。原样取 `segbased.c`、`segmentation.c`、距离变换、高斯快速模糊和用到的头文件；拖进来了什么写进报告。

**2. 转写**（`highlights/` 下按文件对应着放）：逐行转写。浮点一步一步算，不许合并或换序；数据结构照上游（分割表的槽位、栈、边界），用 Rust 的安全写法表达，不许用 `unsafe`；分配失败尽量走分了类型的失败。`roi` 和分块声明照上游。内存系数、固定开销照上游的 `tiling_callback`。

**3. 测试**：

- **对上游**：每块瓦片当成「一整张图」。合成图（单通道、两通道、三通道过曝，分散的几小块过曝，连成一片的大块过曝）；真样张 4 块（两块做出过曝）。参数扫：剪切阈值 0.5 / 1.0，重建模式各一档，「候选」「合并」各两组。每块过门（平均绝对差 < 1/65535，容差 1/65535 内占比 > 0.9999）；**最大绝对差和逐位相等的比例写进报告**，差得比最后几位大要解释。
- **多模块链**（放测试工具 crate）：`rawprepare` → `temperature` → `highlights`（分割），4 块真瓦片。
- **流式**：分割法在流式路上是分配之前的拒绝。
- 前五个方法的测试一个不改、照旧通过。

**4. 量内存和时间**：在一块 2048×2048 的样张区域上（当成整张）用缺省参数跑一遍，`/usr/bin/time -l` 量**峰值常驻**和**峰值占用**，再记耗时；对照声明的内存系数，对不上就以量出来的为准改声明。推算到 A7R5 整帧（61 MP）。

## 每一步的内存约束

- 临时缓冲照仓库现有的做法：模块在 `tiling()` 里声明内存系数和固定开销。模块拿不到预算句柄，不要新造分配器。
- 这个方法不分块，所以整帧有多大、它的临时缓冲就跟着有多大；量出来的数要能支撑「A7R5 整帧在预算内放得下」这句话，放不下就写明。
- 测试只用瓦片；取瓦片用解码 crate 的 `pipe_input(region)`；同一个测试二进制里不许并发加载多张。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`Scripts/check-licenses.sh` 通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。机器上可能有别人自己的重活，负载高时计时步骤会报「测不准」，内存紧时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh highlights --check` 逐字节一致；前三个模块的 `--check` 照旧一致。
- 全部瓦片过门；最大绝对差和逐位比例写进报告。
- 六个方法都选得到，没有一个是「拒绝」。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。**这道检查点**：三个小时的时刻如果主干还没跑通（对照架里能跑、Rust 这边「分割表」那一步和上游逐位相等），把已经绿的部分提交，写清卡在哪一步再退出，不要硬撑到超时。

**退出顺序**：先填完报告 `waves/B3-2e-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/B3-2e-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-display/`、`crates/lightamer-iop-traits/` 和 `crates/lightamer-pipeline/`（只有在必须补一道缝的时候，改了要写明为什么）、`crates/lightamer-testkit/`、`docs/PIPELINE.md`（只许补一两句）、`NOTICE`、`Cargo.lock`（只许因测试依赖多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/B3-2e-REPORT.md` 和 `B3-2e-review.log`。其它一律不动。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的，写清楚你的读法和依据。总墙钟不超过 7 小时。

## 交付

一个提交（或检查点时的部分提交加清楚的断点）；`waves/B3-2e-REPORT.md`（三条先查清的事的结论、对照架加了什么、转写做了哪些没做哪些、每块瓦片的门限、最大绝对差和逐位比例、内存和时间两个数及推算、验收清单每条的命令与输出）；`waves/B3-2e-review.log`。stdout 最后一条消息一次性完整输出：结论、新增测试清单、没做的、commit 哈希。
