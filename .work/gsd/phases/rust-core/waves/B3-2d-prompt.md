# 执行 lane B3-2d（omp）：highlights 的补绘 + 白平衡晚校正补齐

## 背景

B3 这一波转写 darktable 的 raw 头段四个模块，`highlights` 的六个方法用户已裁决全做。剪切、LCH、对向（B3-2b）和小波重建（B3-2c）已经或正在落地。你这一段做两件相关的小事，把 `highlights` 和 `temperature` 之间的两个缺口补上：

1. **补绘**（上游方法名 `DT_IOP_HIGHLIGHTS_INPAINT`，界面上叫「reconstruct color」）：在 `highlights.c` 的 `process` 里（`release-5.7.0` 的 913–955 行，四个方向的插值循环）加 `src/iop/hlreconstruct/inpaint.c`（287 行）。自成一体的局部算法，没有随机数，不需要块间余量。现在选到它是分了类型的拒绝。
2. **白平衡晚校正**：白平衡选「D65 晚校正」时，`highlights` 的剪切和对向两条路要读温度模块额外发布的两组系数（`dev->chroma` 里的 `as_shot[4]` 和 `D65coeffs[4]`）。我们的温度模块现在不发布，所以那几条路是分了类型的拒绝（上游这个组合能用）。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段（B3-2c）的提交，先亲核。工作树里 `waves/VERIFY.md` 和几份任务书有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- 阶段 0 只保证解 A7R5（A-27）。**取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- darktable 的上游基线钉在 `release-5.7.0`（参考克隆里 `github/master` 已经往前走了，**不要读它**，只用标签）。参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，用 `git show release-5.7.0:<路径>` 读。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。

## 先读

- `crates/lightamer-oracle/README.md`；`.work/gsd/phases/rust-core/waves/B3-2b-REPORT.md` 第三、六节（晚校正那条缺口在第六节第 3 条）；`waves/B3-2c-REPORT.md`。
- 已落地的模块 `crates/lightamer-iop-display/src/modules/highlights/`（`mod.rs`、`lch.rs`、`opposed.rs`、小波那一个文件）和它的测试；温度模块 `crates/lightamer-iop-color/src/modules/temperature/`（它已经转写了「机内白平衡 → 系数」和「色温、色调 → 系数」的纯函数，并且往链上状态里发布系数和晚校正标志）。
- `crates/lightamer-iop-traits/src/state.rs`：`PipeState` 的 `temperature` 子状态。
- 上游：`src/iop/highlights.c` 的 `process` 里补绘那一路（裁切线 = 剪切阈值乘上处理时刻链上的四路最大值，第四个是 1.0；拜耳和 X-Trans 各四个循环）和 `tiling_callback`（补绘不需要余量）；`src/iop/hlreconstruct/inpaint.c` 全文。
- 上游晚校正：`src/develop/develop.h` 的 `dt_dev_chroma_t`（`as_shot[4]` 和 `D65coeffs[4]` 是双精度，注释说「来自 EXIF 或最佳猜测」）；`highlights.c` 约 729–742 行（剪切路：温度模块启用且晚校正时，裁切线乘 `as_shot[k] / D65coeffs[k]`）；`hlreconstruct/opposed.c` 约 231–243 行（对向路：晚校正时乘 `D65coeffs[k] / as_shot[k]`）；**`src/iop/temperature.c` 里写这两组数的地方**（自己找全：建链、重载缺省、界面更新各看一眼），以及它们依赖的矩阵。

## 要做的

**1. 补绘加进对照架并转写。**

- 对照架：原样取 `inpaint.c` 和 `process` 里那几段循环，`run_highlights` 支持这个方法；多模块链入口照旧。
- 转写：新文件 `highlights/inpaint.rs`，分派接进 `mod.rs`。四个方向的循环逐行转写，浮点一步一步算，不许合并或换序；并行照上游的划分；逐像素的 CFA 颜色照仓库已有的查法；`roi` 和分块声明照上游（恒等，余量 0）。裁切线照上游读处理时刻链上的四路最大值。
- 选到「基于分割」仍然是分了类型的拒绝（归下一段）。

**2. 晚校正补齐。** 修在温度模块这一侧，不在 highlights 里另算（那是跨层重复上游的逻辑）。

- `PipeState` 的 `temperature` 子状态加两组数：机内系数和 D65 系数。精度照上游用双精度。`PipeState` 是固定大小的栈数据，有一个测试钉着它的大小上限——放宽它并在报告里写明现在的字节数。
- 温度模块的 `commit` 照上游写这两组数的地方把它们算出来发布出去（机内系数用已转写的「机内白平衡 → 系数」；D65 系数用已转写的「色温、色调 → 系数」加相机矩阵；矩阵拿不到时的回落照上游）。
- `highlights` 的剪切路和对向路照上游读它们；去掉那两处分了类型的拒绝。
- 以后别的模块（colorin、channelmixerrgb）也会读这两组数，所以放在链上状态里，不放进 highlights 自己的数据。

## 测试

- **补绘对上游**：拜耳四相位、X-Trans 两个原点，合成图（单通道、两通道、三通道过曝）加真样张 4 块（两块做出过曝），剪切阈值 0.5 / 1.0。每块过门（平均绝对差 < 1/65535，容差 1/65535 内占比 > 0.9999），最大绝对差写进报告。
- **晚校正链**（放测试工具 crate）：`rawprepare` → `temperature`（D65 晚校正）→ `highlights`（剪切、对向各一遍）对上游，4 块真瓦片；链上状态里新发布的两组数和上游的相等（对照架把它们暴露出来）。机内和 D65 晚校正以外的预设下，原来 160 道门一个不改、照旧通过。
- 多模块链和流式的测试照上一段的先例：对向在流式路上仍是分配前拒绝；剪切照旧能流式。

## 每一步的内存约束

- 补绘不额外分配；两组系数是栈上的定长数组。
- 测试只用瓦片；取瓦片用解码 crate 的 `pipe_input(region)`；同一个测试二进制里不许并发加载多张。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`Scripts/check-licenses.sh` 通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。机器上可能有别人自己的重活，负载高时计时步骤会报「测不准」，内存紧时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh highlights --check` 逐字节一致；前三个模块的 `--check` 照旧一致。
- 全部瓦片过门；最大绝对差写进报告。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/B3-2d-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/B3-2d-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-display/`、`crates/lightamer-iop-color/`、`crates/lightamer-iop-traits/`（只许改 `PipeState` 的温度子状态和那个大小测试）、`crates/lightamer-testkit/`、`docs/PIPELINE.md`（只许补一两句）、`NOTICE`、`Cargo.lock`（只许多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/B3-2d-REPORT.md` 和 `B3-2d-review.log`。其它一律不动；确有必要动别处，先在报告里写明为什么。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的，写清楚你的读法和依据。总墙钟不超过 5 小时。

## 交付

一个提交；`waves/B3-2d-REPORT.md`（补绘做了哪些、两组系数上游在哪算的我们怎么对上、每块瓦片的门限和最大绝对差、`PipeState` 现在的字节数、验收清单每条的命令与输出）；`waves/B3-2d-review.log`。stdout 最后一条消息一次性完整输出：结论、新增测试清单、没做的、commit 哈希。
