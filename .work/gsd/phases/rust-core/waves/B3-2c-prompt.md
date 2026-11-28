# 执行 lane B3-2c（omp）：转写 highlights 的第四个方法：小波重建（引导拉普拉斯）

## 背景

B3 这一波转写 darktable 的 raw 头段四个模块。`highlights` 有六个处理方法，用户已裁决六个全做。上一段（B3-2b，提交 `8376f796`）转写了剪切、LCH 外推、对向三个，其余三个方法现在返回分了类型的拒绝。你这一段转写**小波重建**（上游方法名 `DT_IOP_HIGHLIGHTS_LAPLACIAN`，界面上叫「引导拉普拉斯」）。补绘和基于分割归下一段。

这是**第一个带空间范围的 RAW 模块**：它的输出要看邻近的一片像素，所以是分块余量、流式边距这套机制第一次在真模块上受检验。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段的提交，先亲核。工作树里 `waves/VERIFY.md` 和 `waves/B3-2b-prompt.md` 有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- 阶段 0 只保证解 A7R5（A-27）。**取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- darktable 的上游基线钉在 `release-5.7.0`（参考克隆里 `github/master` 已经往前走了，**不要读它**，只用标签）。参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，用 `git show release-5.7.0:<路径>` 读。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。

## 先读

- `crates/lightamer-oracle/README.md` 和 `.work/gsd/phases/rust-core/waves/B3-2b-REPORT.md`（第一、三、六节）：对照架里 `highlights` 已经怎么加的、上一段纠正过哪些读法。
- 已落地的模块 `crates/lightamer-iop-display/src/modules/highlights/`（`mod.rs` 管参数、提交和分派，`lch.rs`、`opposed.rs` 各一个方法）和它的测试（`crates/lightamer-iop-display/tests/highlights_oracle.rs`、`highlights_mem.rs`；`crates/lightamer-testkit/tests/highlights_chain_oracle.rs`、`highlights_stream.rs`）：照它们的写法加一个方法。
- `crates/lightamer-iop-traits/src/tiling.rs`（`TilingReq`：内存系数、最大缓冲、固定开销、块间余量、对齐）和 `crates/lightamer-pipeline/src/{render,stream}.rs`：规划器怎么用这几个数切块、流式怎么给边距、模块要的区域盖不住时怎么拒绝。
- 上游 `src/iop/highlights.c`：`process` 里小波那一路（裁切线 = 剪切阈值乘上处理时刻链上的四路最大值，再传给 `process_laplacian_bayer`）、`tiling_callback` 里小波那一段（约 420–441 行：内存系数、最大缓冲、按小波半径算的块间余量）、`modify_roi_in`（小波不是「要整张」的那几个方法之一）。
- 上游 `src/iop/hlreconstruct/laplacian.c`（898 行）：`scale_type`、`_interpolate_and_mask`、`_remosaic_and_replace`、`guide_laplacians`、`heat_PDE_diffusion`、`wavelets_process`、`process_laplacian_bayer`。OpenCL 的那几个函数不要。它用到的 `src/common/bspline.h`、`src/common/box_filters.h`（纯头文件，内联函数）；`fast_guided_filter.h` 被调到才取。

## 要做的

**1. 对照架加这个方法**（照 README）。原样取 `laplacian.c` 的处理路径和它用的头文件。上一段没取这三个头文件，理由是「整取会拖进 C++ 和 SSE 的头链」——这次绕不开了：照上游在 ARM64 上的办法编过（官方的苹果芯片包就是这么编的），拖进来了什么写进报告。

**随机数**：这个方法最后一步会加噪声。先读清上游用的是什么随机源、种子从哪来。如果上游的序列是确定的（固定种子），转写必须逐位复现，对照门照常过。如果上游用的是不确定的随机（比如系统时间做种子），逐位比对做不到——那就停下来，把依据写进报告，**不要自己挑一个随机数生成器硬过门**。

**2. 转写**（新文件 `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs`，分派和参数接进 `mod.rs`）：

- 这一路用到的参数逐个核清（上游这个方法读的是哪些），校验在 `commit` 里，错误类型手写。
- `process` 逐行转写：浮点一步一步算，不许合并或换序；并行照上游的行划分，归约的顺序要和上游一样；分配失败尽量走分了类型的失败。
- 裁切线照上游：剪切阈值乘上处理时刻链上的四路最大值。
- `tiling()`：小波那一段的内存系数、最大缓冲、块间余量、对齐照上游原样。`roi_in / roi_out` 照上游。
- 输入是带余量的块时，只在好区域内写输出；读取越界时照上游在边缘处的做法。
- X-Trans 的图走不走这个方法，以源码为准：上游不支持就分了类型的拒绝，并在报告里写明依据。
- 不做：OpenCL；图形界面；蒙版。

**3. 测试**：

- **对上游**：每块瓦片当成「一整张图」，拜耳图案，参数扫一遍——小波直径取小的几档（测试要跑得完）、迭代次数 1 / 5 / 30、噪声水平 0 / 0.1、剪切阈值 0.5 / 1.0。真样张 4 块（其中两块做出过曝）。每块过门（平均绝对差 < 1/65535，容差 1/65535 内占比 > 0.9999）；**最大绝对差和逐位相等的比例写进报告**。这一路有幂、指数、对数，不保证逐位；差得比最后几位大要解释。
- **多模块链**（放测试工具 crate，同层不能互相依赖）：`rawprepare` → `temperature` → `highlights`（小波），4 块真瓦片。
- **分块等价**——这一段最重要的一组：
  - 同一张图，整帧算一遍；再用小预算逼规划器切块算一遍，块间按声明的余量取；比较两边的输出，**好区域内逐字节相等**。
  - 流式那条路同样和整帧逐字节相等。
  - 如果不相等，先怀疑声明的余量不够，回到上游的 `tiling_callback` 重新读；确实是上游自己的块缝（上游分块也会有的接缝）就在报告里写明差在哪、多大，不要靠加大余量把门混过去。
- 前三个方法的测试一个不改、照旧通过。

**4. 量内存和时间**：在 2048×2048 的样张区域上（当成整张图）用缺省参数跑一遍，`/usr/bin/time -l` 量**峰值常驻**和**峰值占用**，再记耗时。对照你声明的内存系数：对不上就以量出来的为准改声明，并在报告里写明。再推算到 A7R5 整帧（61 MP）。

## 每一步的内存约束

- 临时缓冲照仓库现有的做法：模块在 `tiling()` 里声明内存系数，规划器据此把块切到预算之内。模块拿不到预算句柄，不要新造分配器。
- 测试只用瓦片；取瓦片用解码 crate 的 `pipe_input(region)`，不要先转整帧。同一个测试二进制里不许并发加载多张。
- 迭代次数多、小波直径大时很慢：测试用小档位；量数那一次单独跑。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`Scripts/check-licenses.sh` 通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。机器上可能有别人自己的重活，负载高时计时步骤会报「测不准」，内存紧时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh highlights --check` 逐字节一致；前三个模块的 `--check` 照旧一致。
- 全部瓦片过门；最大绝对差和逐位比例写进报告；分块和流式与整帧逐字节相等（或者写明上游块缝的依据）。
- 选到补绘和基于分割：仍然是分了类型的拒绝（不许悄悄按别的方法处理）。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/B3-2c-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/B3-2c-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件（量数用的探针、`/tmp` 下的日志）→ 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-display/`、`crates/lightamer-iop-traits/` 和 `crates/lightamer-pipeline/`（只有在必须补一道缝的时候，改了要写明为什么）、`crates/lightamer-testkit/`、`apps/lightamer-cli/`（演示和 bench 里跟着改参数）、`Scripts/rust-*-demo.sh`（只许按真参数改）、`docs/PIPELINE.md`（只许补一两句）、`NOTICE`、`Cargo.lock`（只许多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/B3-2c-REPORT.md` 和 `B3-2c-review.log`。其它一律不动。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的，写清楚你的读法和依据。总墙钟不超过 6 小时。

## 交付

一个提交；`waves/B3-2c-REPORT.md`（对照架加了什么、拖进来哪些头文件、随机源的结论、转写做了哪些没做哪些、每块瓦片的门限、最大绝对差和逐位比例、分块和流式的等价结果、内存和时间两个数及推算、验收清单每条的命令与输出）；`waves/B3-2c-review.log`。stdout 最后一条消息一次性完整输出：结论、新增测试清单、没做的、commit 哈希。
