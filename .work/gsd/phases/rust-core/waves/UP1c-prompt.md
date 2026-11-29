# 执行 lane UP1-c（omp）：`highlights` 追到基线提交 `679d594f5d`

## 背景

B3 把 darktable 的 raw 头段四个模块转写成了 Rust，对照的是 `release-5.7.0` 标签（2026-06-19）。项目的基线是 `master` 的 `679d594f5d`（2026-11-26，参考克隆的 `HEAD`）。用户 2026-11-29 定了规矩：**上游的改动要跟，只跟影响像素和提交数据的；界面和 OpenCL 的不跟**。换钉子分三段：UP1-a 把 `rawprepare`、`hotpixels` 追到了基线，UP1-b 把 `temperature` 追到了基线；你这一段把 **`highlights` 的六个方法**追过去，换钉子到此收尾。

塔台已经看过的：从 5.7.0 到基线，`highlights.c` 有 22 个提交、对向法 14 个、基于分割和分割表 8 个、小波 8 个；不算空白的改动约 1070 行，大头在对向法（约 590 行）。可能有行为变化的提交（要你逐个读 diff 确认）：

- 10-28 `8dc85d38b1` Various fixes for highlights opposed and segmentation
- 09-29 `8482e4cff2` Code update for opposed highlights
- 09-05 `5254c02ef4` Fix opposed initial masks
- 11-05 `41db6dfd1a` apply the late WB correction only where white balance ran（和温度模块 v5 的新参数连着，UP1-b 已经追了温度那一侧）
- 11-04 `fd7ddaf7cc` colorcalibration also for manual wb (#20304)
- 10-29 `36abf2dd8b` Fix chroma late_correction if temperature is disabled
- 10-13 `997a26cc3b` Fix highlights segmentation best candidate selection
- 11-01 `74538a6c33` test each channel against its clip in the linear opposed mask（线性 RAW 的路，我们没有这种输入）
- 10-02 `a42d70c8bc` Auto-disable opposed highlights for unclipped raw images（像是界面侧的自动切换，要看它有没有动提交数据）
- 09-16 `cf76d9ea14` Post demosaicer downscaling（缩放不是 1 的管线）
- 10-15 `1a4c3687a2` Move loop-invariant calls out of the loop in laplacian HL reconstruction（重构，结果应该不变）
- 其余多是 OpenCL、gtk4 的界面准备、蒙版导出

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是上一段（UP1-b）的提交，先亲核。工作树里 `waves/VERIFY.md`、`PLAN-AMENDMENTS.md` 和几份任务书可能有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- **只跟影响像素和提交数据的改动**。图形界面的不跟；OpenCL 的不跟；蒙版导出那一路不做（我们还没有蒙版）；和界面绑在一起、我们没有对应物的行为，不跟，并在报告里列出。
- 阶段 0 只保证解 A7R5（A-27）。线性 RAW（非马赛克）那两条输入路不转写（留给普通图片的输入来源那一波），上游只改了那两条路的改动不跟。
- **两个方法要看整张图**（对向法、基于分割）：用户 2026-11-29 说先接受。整张图的那三道门（要求的输入区域是整张、流式在分配前拒绝、整帧被切块时核对区域）保持。
- **取样只用** `~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- 参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，`HEAD` 就是 `679d594f5d`。用 `git show 679d594f5d:<路径>` 读，比较用 `git diff release-5.7.0 679d594f5d -- <路径>`。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。`github/master` 比基线还新，**不要读它**。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust，上游的 C 一行都不进产品。对照架里的上游 C 只当测试用。
- GPL 同许可复制纪律：转写来的代码保留 darktable 的版权声明，SPDX 用 `GPL-3.0-or-later`，加一行 `Modified for Lightamer: <日期> <改了什么>`；`NOTICE` 同步。
- 随机数是确定的（`splitmix32` 播种、`xoshiro128plus`），换钉子之后序列如果变了，照新版本逐位复现。

## 先读

- `crates/lightamer-oracle/README.md`（UP1-a 刚加的「一个片段什么时候可以换版本」的规矩、`tools/extract.sh --pins`、`--check`）。
- `waves/UP1a-REPORT.md`、`waves/UP1b-REPORT.md`（归类表怎么列的、哪些片段还在等待）和 B3-2b、B3-2c、B3-2d、B3-2e 的报告：highlights 当初怎么转写的，哪些读法被源码纠正过（对向法的裁切系数是 0.987、三个方法的裁切线各不相同、小波法的分块缝是上游自己的）。
- `crates/lightamer-iop-display/src/modules/highlights/`（`mod.rs` 和六个方法各一个文件）和它的测试；`crates/lightamer-iop-traits/src/state.rs` 里温度子状态（UP1-b 可能改了它的形状）。
- 上游 `src/iop/highlights.c` 和 `src/iop/hlreconstruct/*` 在 `release-5.7.0..679d594f5d` 的提交，逐个看 diff。

**UP1-b 留给你的交接**（它追完了温度模块，报告 `waves/UP1b-REPORT.md` 第四节末尾，自己核一遍再信）：

- 基线上 highlights 读白平衡的侧换成了 `pipe->wb`（`wb.coeffs`、`wb.D65coeffs`、`wb.late_correction`），外加两个还没抽进对照架的辅助函数：`dt_dev_wb_get_rgb_correction`（基线 `src/develop/format.h` 约 43–57 行）和 `dt_dev_wb_late_correction`（同文件约 105–109 行）。你抽。
- 对向法里的哈希不再折晚校正（「已经是温度模块参数的一部分」）；剪切那一路重新加上了「温度模块启用」这个门。
- 温度模块这一侧已经追到基线：往链上状态发布的是启用标志、系数、晚校正布尔、机内系数和 D65 系数两组数；`PipeState` 是 152 字节。你只读它发布的，不在 highlights 里另算。
- 对照架的 `build.rs` 里还缺 9 个 highlights 条目（UP1-b 发现的），一起补上。

## 要做的

**1. 归类表。** 把动过这些文件的每个提交归成四类：**跟**（影响像素或提交数据）、**界面**（不跟）、**OpenCL**（不跟）、**不做**（蒙版导出、线性 RAW 的路——A-27 和阶段范围）。每行写提交号、标题、归类的依据。拿不准的按「跟」处理，不要漏。

**2. 对照架里 highlights 的片段全部换到 `679d594f5d`**，包括 lch 和补绘那两个只有空白差异的。换钉子到此收尾：**清单里不再有登记为等待的片段，`--pins` 只出现 `679d594f5d`**（rawspeed 自己的钉子不算）。UP1-a 留下的那个断言这时要变成「全部都是基线」。重抽、核对 blob 哈希；需要新的替身或结构体字段，照规矩加，写进行为替身表。

**3. 转写追到基线。** 归到「跟」的改动，逐条改进六个方法的 Rust 转写：

- 对向法改动最大，按上游的新结构重排；复用上次的做法——逐行对着上游的函数转写，浮点一步一步算，并行照上游的行划分，归约的顺序要和上游一样。
- 「只在白平衡生效过的地方施晚校正」：读清它怎么判断「白平衡生效过」，和温度模块发布到链上状态的哪几样有关；**只读温度模块发布的东西，不在 highlights 里另算**（那是跨层重复上游的逻辑）。
- 「未过曝的图自动停用对向法」：如果上游是在界面做的，我们不跟；如果它改了提交数据（比如某处把它变成直通），就照做。
- 「去马赛克之后的缩放」：只改了缩放不是 1 的管线的那些路，我们的模块级测试都在比例 1 下；照上游转写，在报告里写清比例不是 1 时现在的行为，有没有测试覆盖。
- 小波那条「把循环不变的调用挪出循环」是重构，结果应该不变：重构后的对照门逐位相等就是证明。
- 行号锚点注释跟着改到基线。
- 内存系数：对向法和基于分割的代码结构变了，**重新量一遍内存**（和 B3-2b、B3-2e 同样的探针：15 MP 和 2048²），对不上声明就以量出来的为准改。

**4. 分块和流式的门不变**：对向法和基于分割在流式路上仍是分配之前拒绝；剪切、LCH、补绘照旧能流式；小波的分块缝仍然是上游自己的——上游的块间余量如果变了，照新版本，并用上游的分块仿真重新证明一遍「缝是谁的」。

## 测试

- 原有的全部对照门（合成、真瓦片、多模块链、晚校正链、流式）在新钉子下过。断言一个不许放宽；某道门的**期望值**因为上游行为变了而变的，对着新版本的对照架照旧要过，并在报告里写明是哪条提交造成的。
- 新增：每条行为改动至少一道（比如晚校正只在白平衡生效过的地方、分割最佳候选的修正、对向法的初始掩码修正）；上次的合成图案（单通道、两通道、三通道过曝，分散的小块，连片的大块）都留着用。

## 每一步的内存约束

- 不变。测试只用瓦片，取瓦片用 `pipe_input(region)`，同一个测试二进制里不许并发加载多张；量内存的探针单独跑。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `LIGHTAMER_DT_REF=<参考克隆> tools/extract.sh highlights --check` 逐字节一致（版本是 `679d594f5d`）；四个模块的 `--check` 都一致；`--pins` 只出现 `679d594f5d`（rawspeed 的钉子除外）。
- 归类表完整：每个提交都有归类和依据。
- `NOTICE` 里对照架那一条、`crates/README.md` 里对照架那一行，写清全部片段现在钉在 `679d594f5d`。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 只许因测试依赖多出工作区内部的边。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。**这道检查点**：三个小时的时刻如果对向法还没在新钉子下过门，把已经绿的部分提交，写清卡在哪一步再退出，不要硬撑到超时。

**退出顺序**：先填完报告 `waves/UP1c-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/UP1c-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示、`--check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-oracle/`、`crates/lightamer-iop-display/`、`crates/lightamer-iop-traits/`（只有在必须补一道缝的时候，改了要写明为什么）、`crates/lightamer-pipeline/`（同上）、`crates/lightamer-testkit/`、`docs/PIPELINE.md`（只许补一两句）、`NOTICE`（只许动对照架那一条）、`crates/README.md`（只许动对照架那一行）、`Cargo.lock`（只许因测试依赖多出工作区内部的边）、`.work/gsd/phases/rust-core/waves/UP1c-REPORT.md` 和 `UP1c-review.log`。其它一律不动。
- **命令被移到后台时，不许结束你的回合**：用短的命令反复查它的状态，直到它真的结束，再读它的输出文件，然后才做下一步。（上一条 lane 就是在后台跑全套测试时结束了，结果半成品留在工作树里。）
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 7 小时。

## 交付

一个提交（或检查点时的部分提交加清楚的断点）；`waves/UP1c-REPORT.md`（归类表、每条行为改动落在哪个方法、哪些门的期望值因为上游行为变了而变、内存重新量的两个数和推算、`--pins` 的输出、验收清单每条的命令与输出）；`waves/UP1c-review.log`。stdout 最后一条消息一次性完整输出：结论、归类表的摘要、没做的、commit 哈希。
