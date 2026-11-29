# 执行 lane B4-0（omp）：流式那条路要能在一半的地方换像素格式

## 背景

B3 把 RAW 头段四个模块转写成了 Rust，它们的输入输出都是单通道的马赛克。下一波 B4 是去马赛克：它是**第一个输出格式和输入格式不一样的模块**——进来是单通道浮点（4 字节每像素），出去是四通道浮点（16 字节每像素）。B3-0a 把整帧那条路改成了按格式记账，但**流式那条路遇到格式变化是直接拒绝的**（`StreamRefusal::FormatChange`：「流式让每个节点共用一对暂存平面」）。超过整帧上限的大图靠流式处理，所以去马赛克一来，大图就处理不了。你这一段把这个缺口补上，让流式能跨过格式变化继续跑。这一段只动管线，不转写任何模块。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是塔台的最新记账提交，先亲核。工作树里可能有塔台没提交的文件（`waves/` 下的任务书、`VERIFY.md`），不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- 超大图用按行带的流式处理（A-23、A-24）：内存里拼不出整帧时用磁盘文件，上限默认 8 GB、用户可设定；**不设固定的像素上限**，限制只来自资源；拒绝必须发生在分配之前，并且是分了类型的。
- 空间模块照 Lumen RAW 的做法用带余量的方块；带间余量由模块声明的 `overlap` 决定。
- **C 的边界**（用户 2026-11-29 裁决）：产品的功能代码全是 Rust。这一段不涉及任何 C。
- 这一段用合成数据，不用样张。不碰用户的照片库。

## 先读

- `docs/PIPELINE.md` 的「行带流式」和「预算」两节。
- `crates/lightamer-pipeline/src/stream.rs` 全文，重点：`plan_stream`（准入、余量累加、条带还是方块）、`block_side`、`render_stream_from`（现在在约 1130 行遇到格式变化就拒绝）、`run_stream_piece` 和它用的那对暂存平面 `StreamScratch`、`stage_piece_input`、`crop_piece_output`。
- `crates/lightamer-pipeline/src/spill.rs`（落盘的 `StreamSink`，输出平面带格式）和 `budgeted.rs`（按格式记账的分配）。
- `crates/lightamer-iop-traits/src/module.rs` 里 `output_format`（默认恒等）和 `tiling.rs` 的 `TilingReq`。
- B3-0a 的报告 `.work/gsd/phases/rust-core/waves/B3-0a-REPORT.md` 第二节（整帧那条路当时怎么改成按格式记账的），和 B1d-b、B1d-c 的报告（流式作业在引擎那一侧怎么走的，特别是「先探尺寸、放不下转流式」）。
- `crates/lightamer-pipeline/src/stream.rs` 里现成的测试（合成模块、条带、方块、落盘、拒绝），新测试照它们的写法。

## 我的读法（以源码为准，不一致时以源码为准并在报告里写明）

- 现在的流式是：每一块（条带或方块）的输入先按整条链的余量放大取出来，整条链在这块放大过的区域上依次跑，每个节点从一对暂存平面里读、往另一张写，最后把好区域裁出来交给落盘。
- 格式变化卡在两处：一是 `render_stream_from` 开头那个直接的拒绝；二是那对暂存平面从头到尾只有一种格式、按一种每像素字节数分配。

## 要做的

**1. 流式支持链中间换像素格式。**

- 去掉那个拒绝。链里有几个格式段（相邻的格式变化把链切成几段），**每个格式段一对暂存平面，按它自己的格式分配**。换格式的那一个节点，天然就是从上一段的平面读、往下一段的平面写——不需要额外拷贝一次。
- 每块的区域不变：放大过的输入区域在各段里是同一片像素，只是每像素字节数不同。
- 多次换格式也要能跑（比如以后单通道 → 四通道 → 单通道的调试模块）。

**2. 内存。**

- 规划的时候按**链里最大的每像素字节数**算方块边长（保守：块只会偏小，不会超）。规划用的那个工作集常数（`STREAM_BYTES_PER_PIXEL = 150`）是四通道链量的，单通道段偏保守，照旧沿用，在注释里写明。
- 实际分配按每个平面自己的格式从预算里领；预算不够是分了类型的失败，发生在分配之前能判定的部分都要前置。
- 落盘的平面是最终的格式（已经是这样，确认一下）。
- 量一遍：合成一张两亿像素的单通道图过一个「单通道 → 四通道」的测试模块再接一个有 `overlap` 的四通道模块，用 `/usr/bin/time -l` 量**峰值常驻**和**峰值占用**，和 B1d-b 报告里同尺寸的数并排写进报告。

**3. 其余的拒绝一个不许少。** 现有的分了类型的拒绝（要看整图的统计、声明的余量和实际长出去的对不上、超过磁盘上限……）都要照旧，而且照旧发生在分配之前。把 `StreamRefusal::FormatChange` 这个变体删掉（它不会再发生），调用它的测试改成正向测试。

## 测试（列出每个测试钉的是什么）

- **条带**：链里每个节点的 `overlap` 都是 0，中间有一个单通道 → 四通道的测试模块。流式的结果和整帧逐字节相等（落盘文件或内存接收都行）。合成图至少两亿像素。
- **方块**：格式变化之后有一个 `overlap` 不为 0 的四通道模块（比如 3×3 的均值），格式变化之前也可以有。流式的结果和整帧逐字节相等；块的边长按最大的每像素字节数算出来。
- **多次换格式**：单通道 → 四通道 → 单通道，流式和整帧逐字节相等。
- **预算记账**：每一对暂存平面按自己的格式计字节；给一个「只够单通道那一段、不够四通道那一段」的预算，得到的是分了类型的预算不足，而且在分配四通道平面之前就判定。
- **取消**：换格式之后取消，预算全部归还，落盘文件清掉。
- 现有的流式测试一个不改、照旧通过。

## 每一步的内存约束

- 每块的暂存平面：输入那一张按整条链的余量放大，两张输出也按放大的区域算；换格式的那一段按新格式的大小。全部走预算。
- 不要为了换格式再开一张过渡平面。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `git grep -n 'FormatChange' -- crates apps` 零命中。
- `docs/PIPELINE.md` 的「行带流式」一节跟着改。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增依赖，`Cargo.lock` 不变。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/B40-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/B40-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-pipeline/`、`crates/lightamer-iop-traits/`（只有在必须补一道缝的时候，改了要写明为什么）、`crates/lightamer-testkit/`、`apps/lightamer-cli/`（流式演示如果需要加一步）、`Scripts/rust-stream-demo.sh`（只许加演示步骤）、`docs/PIPELINE.md`、`.work/gsd/phases/rust-core/waves/B40-REPORT.md` 和 `B40-review.log`。其它一律不动。
- **命令被移到后台时，不许结束你的回合**：用短的命令反复查它的状态，直到它真的结束，再读它的输出文件，然后才做下一步。（有 lane 在后台跑全套测试时结束了，结果半成品留在工作树里。）
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 4 小时。

## 交付

一个提交；`waves/B40-REPORT.md`（怎么切的格式段、暂存平面怎么分配和记账、规划和拒绝各改了什么、内存两个数和 B1d 的对照、验收清单每条的命令与输出）；`waves/B40-review.log`。stdout 最后一条消息一次性完整输出：结论、新增测试清单、没做的、commit 哈希。
