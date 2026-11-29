# 执行 lane B4-1（omp）：转写 demosaic——RCD、passthrough、单色

## 背景

B3 把 RAW 头段四个模块转写成了 Rust，并且已经追到项目的基线 `master` 的 `679d594f5d`（2026-11-26，参考克隆的 `HEAD`）。这一波 B4 转写**去马赛克**：它是第一个输出格式和输入格式不一样的模块（进来是单通道马赛克，出去是四通道）。上一段 B4-0 让流式那条路能跨过格式变化。你这一段照同一条路做：把上游模块加进对照架，逐行转写，逐像素对。

**范围（计划卡片定的）**：拜耳图默认的 **RCD** 算法、**passthrough（单色）**（调试用）、**单色传感器**那条路，以及「photosite color（调试）」。**不做**：PPG、AMaZE、VNG、Markesteijn、LMMSE、各种 dual 模式、X-Trans 的算法、GPU、捕获锐化——这些选到了就返回分了类型的拒绝，绝不许悄悄换算法。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段（B4-0）的提交，先亲核。工作树里 `waves/` 下的任务书、`VERIFY.md` 可能有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- darktable 的源码钉在 `679d594f5d`。参考克隆只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，用 `git show 679d594f5d:<路径>` 读。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。`github/master` 比基线新，**不要读它**。
- **跟上上游的规矩**（用户 2026-11-29）：只跟影响像素和提交数据的；界面和 OpenCL 的不跟。
- 阶段 0 只保证解 A7R5（A-27）。**取样只用** `~/Library/Application Support/Lightamer/TestRAW/` 下的 CC0 样张：拜耳用 `7RM5-LosslessCompressedLarge.ARW`（主样张）；X-Trans 的回退用 `DSCF0021.RAF`。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。
- 模块自动发现、自动注册，不设中央清单。

## 先读

- `crates/lightamer-oracle/README.md`（加模块的六步、每行带版本的清单、`--pins`、`--pincheck`）。
- `waves/UP1a-REPORT.md`、`UP1c-REPORT.md`（换钉子的规矩；UP1-c 收尾时 `--pins` 只剩基线——你加的片段也必须在基线上）和 B3-2c、B3-2e 的报告（第一个带空间范围的模块怎么测分块和流式的等价、怎么证明缝是谁的）。
- 已落地的四个模块：`crates/lightamer-iop-raw/src/modules/`（rawprepare、hotpixels）和它们的对照测试，是这一段的样板。
- `crates/lightamer-iop-traits/src/{module,tiling,kind}.rs`（`output_format`、`roi_out / roi_in`、`tiling`、渲染种类 `PipeKind`）；`crates/lightamer-pipeline/src/negotiate.rs`（色彩空间的声明怎么对上的）。
- 上游 `src/iop/demosaic.c` 在基线的版本（2262 行，大头是界面、OpenCL 和别的算法）：参数和方法枚举、`commit_params`（约 1736 行起：方法的解析规则——拜耳、X-Trans、四拜耳、单色各落到哪个方法）、`default_colorspace`、`modify_roi_out / modify_roi_in`、`_tiling_requirements`（约 636 行起）、`process`（约 811 行起：先看它进入方法分派之前的那些前置处理，再只跟 RCD、passthrough、单色那几条分支）、绿色均衡和色彩平滑那几个静态函数；`src/iop/demosaicing/rcd.c`（598 行，CPU 的 `rcd_demosaic` 和它的小帮手）、`src/iop/demosaicing/basics.c` 里被调到的函数。

## 我的读法（以源码为准，不一致时以源码为准并在报告里写明）

- 去马赛克在链序里是第 8 位，在 hotpixels 之后。它声明的色彩空间是**进 Raw、出 Raw**（上游的 `default_colorspace` 返回 RAW，到 colorin 才换成 RGB）；变的是像素格式：单通道浮点 → 四通道浮点。
- 上游的 `process` 里有几样随渲染种类变的东西：预览和快速管线（`run_fast`）不做绿色均衡和色彩平滑；不到 16 像素宽高的块会改用 VNG；比例不是 1 的管线走另一条近似路。我们的渲染种类在 `commit` 里拿得到，在 `process` 里拿不到。
- 上游在 X-Trans 上遇到默认的 RCD 会**回落到 Markesteijn**（提交里解析方法时换掉）。Markesteijn 不在这一波的范围里。
- 绿色均衡和色彩平滑默认都是关的，算法很小；捕获锐度（`cs_*`）是一大块，默认关。

## 要做的

**1. 对照架加 demosaic。** 照 README 的六步，片段全部在 `679d594f5d` 上。原样取：参数和方法枚举、`commit_params`、`process` 的 CPU 路径、绿色均衡和色彩平滑、`rcd.c` 的 CPU 部分、用到的帮手。`process` 里调到的别的算法（PPG、AMaZE、VNG、Markesteijn、LMMSE、捕获锐度）在对照架里用**中止**顶掉——它们在测试里永远不会被选到，列进行为替身表。

**2. 转写**（`crates/lightamer-iop-raw/src/modules/demosaic/`）：

- 参数描述用 `ParamsDesc`，照上游的参数表；校验在 `commit` 里，错误类型手写。
- `commit`：照上游解析方法（拜耳 / X-Trans / 四拜耳 / 单色传感器各落到哪个方法，预设里的方法和传感器不匹配时怎么换）。`run_fast` 那类随渲染种类变的开关存进提交数据。
- 色彩空间声明进 Raw、出 Raw；`output_format` 是四通道浮点。
- `roi_out / roi_in / tiling` 照上游（输出原点归零；输入按比例 1 取全分辨率；RCD 的块间余量照上游的 `_tiling_requirements`）。
- `process`：RCD 逐行转写（浮点一步一步算，不许合并或换序；并行照上游的行划分）；passthrough（单色）、photosite color（调试）、单色传感器那条路；绿色均衡的两个变体和色彩平滑的各档（小，一起转写，让默认方法的参数都有人管）。
- **分了类型的拒绝**：范围外的算法；捕获锐度开着；四拜耳传感器；比例不是 1；小于 16 像素的块（上游会改用 VNG，我们不悄悄换）。
- **X-Trans**：上游回落 Markesteijn，我们还没有它——按计划卡片做：走 passthrough（单色），并且**发一条提示**。管线现在没有提示的通道，补一道最小的缝：渲染结果里带一个分了类型的提示列表（哪个节点、什么提示），引擎把它随结果带出来。不许用日志或打印代替。

**3. 流式和分块**：RCD 是固定半径的局部算法，余量够了的话分块和流式应当和整帧逐字节相等。不等就先怀疑声明的余量，回到上游重读；确实是上游自己的块缝，就用上游的分块仿真证明（照 B3-2c 的做法），不要靠加大余量把门混过去。

## 测试

- **对上游**（`crates/lightamer-iop-raw/tests/`）：
  - 真样张取 6 块 256×256（居中、左上角、右上角、左下角、右下角、最亮的一块），每块都带着它在外面一圈的余量一起喂进去，只比好区域。RCD 缺省参数过门；再扫绿色均衡两档、色彩平滑各档。
  - 合成：竖条纹、横条纹、两种斜纹、棋盘、纯色、渐变、一个孤立亮点、锐利的边。passthrough（单色）逐位；photosite color 逐位。
  - 最大绝对差和逐位相等的比例写进报告。RCD 里有开方和除法，两边调的是同一个系统的数学库，应该是逐位相等或只差最后几位。
- **多模块链**（放测试工具 crate）：`rawprepare` → `temperature` → `highlights`（缺省的对向法）→ `hotpixels` → `demosaic`，四块真瓦片对上游。
- **分块和流式**：同一张图整帧算一遍，再用小预算逼规划器切块算一遍，好区域内逐字节相等；流式那条路同样和整帧逐字节相等。
- **边界 8 例**：块的每一条边贴着图像的边、四种角、以及宽或高恰好是奇数的块——不越界，结果和对照架一致。
- **X-Trans**：`DSCF0021.RAF` 上走的是 passthrough（单色），结果里带着那条提示。
- **拒绝**：上面列的每一种拒绝各一道测试。
- **耗时**：正式构建，A7R5 整帧（61 MP），`--release`，量 RCD 一帧的时间，机器安静时量（负载高就等），记录线程数。**计划卡片的门是 120 毫秒（10 核）**。超了照实报，不许自己放宽；同时报单线程的时间和每百万像素的时间。
- **内存**：同一帧量峰值常驻和峰值占用。

## 每一步的内存约束

- 临时缓冲照仓库现有的做法：模块在 `tiling()` 里声明内存系数，规划器据此切块。模块拿不到预算句柄，不要新造分配器。
- 四通道的输出平面是单通道的 4 倍大：A7R5 整帧的输出是 969 MB。测试只用瓦片；取瓦片用解码 crate 的 `pipe_input(region)`，同一个测试二进制里不许并发加载多张。计时和量内存单独跑。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh demosaic --check` 逐字节一致；前四个模块的 `--check` 照旧一致；`--pincheck` 通过。
- 全部瓦片过门；最大绝对差和逐位比例写进报告；分块和流式与整帧逐字节相等。
- `lightamer-iop-raw::lookup_implemented("demosaic")` 查得到，描述表和 registry 里都有。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。**这道检查点**：三个小时的时刻如果 RCD 还没在真瓦片上过门，把已经绿的部分提交，写清卡在哪一步再退出，不要硬撑到超时。

**退出顺序**：先填完报告 `waves/B41-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/B41-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-raw/`、`crates/lightamer-iop-traits/`（只有在补提示那道缝的时候）、`crates/lightamer-pipeline/` 和 `crates/lightamer-engine/`（同上；改了要写明为什么）、`crates/lightamer-testkit/`、`apps/lightamer-cli/`（演示和 bench 里跟着改参数）、`docs/PIPELINE.md`（只许补一两句）、`NOTICE`、`crates/README.md`（只许动对照架那一行）、`Cargo.lock`（只许因测试依赖多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/B41-REPORT.md` 和 `B41-review.log`。其它一律不动。
- **长命令拆成小步，别让一条命令跑到被移到后台**：先单独跑一次 `cargo build --workspace --all-targets --locked -j6`（这一步最长），编完之后再跑测试和 lint，每条命令就能在前台结束。
- **命令万一还是被移到后台，不许结束你的回合**：用短的命令反复查它的状态，直到它真的结束，再读它的输出文件，然后才做下一步。（已经有两条 lane 在后台作业没结束时结束，半成品留在工作树里，要靠续做 lane 收。）
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的，写清楚你的读法和依据。总墙钟不超过 7 小时。

## 交付

一个提交（或检查点时的部分提交加清楚的断点）；`waves/B41-REPORT.md`（对照架加了什么、中止顶掉了哪些算法、转写做了哪些没做哪些、每块瓦片的门限、最大绝对差和逐位比例、分块和流式的等价结果、边界 8 例、X-Trans 的回退和提示、耗时和内存的数、验收清单每条的命令与输出）；`waves/B41-review.log`。stdout 最后一条消息一次性完整输出：结论、新增测试清单、耗时和门、没做的、commit 哈希。
