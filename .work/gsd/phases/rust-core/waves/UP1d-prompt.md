# 执行 lane UP1-d（omp）：解码 crate 的 RAW 事实填值追到基线提交 `679d594f5d`

## 背景

B3-0b 把解码 crate 的元数据填进了管线的 `ImageInfo`（黑位、白点、机内白平衡、颜色矩阵、CFA 图案、裁切、几个布尔事实），每一处都注明了依据——**上游 `src/imageio/imageio_rawspeed.cc` 在 `release-5.7.0` 的行号**。之后用户定了规矩（2026-11-29）：上游的改动要跟，只跟影响像素和提交数据的；界面和 OpenCL 的不跟。四个头段模块已经追到了基线 `master` 的 `679d594f5d`（UP1-a/b/c），对照架的片段也全在基线上。**只剩这一处还照着旧标签**：`imageio_rawspeed.cc` 在两个版本之间变了 57 行，`src/common/image.c`（图像字段的后处理）变了约 490 行。你这一段把填值逻辑对着基线重新核一遍，有变的跟上去。

这是去马赛克之前要做的：去马赛克的提交函数要读图像事实里的 CFA 图案、四拜耳标志、单色标志，填错了它就会选错算法。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD 是塔台的最新记账提交，先亲核。工作树里 `waves/` 下的任务书可能有塔台没提交的改动，不是你的，别碰。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。项目自己的优先级：公开的项写 `///`，其余注释只写为什么；错误类型手写（不引 thiserror / anyhow）；不跟「一个测试只断言一件事」和类型状态；没人要的代码不写。

## 用户已定的几条（不许动）

- **只跟影响像素和提交数据的改动**。图形界面的不跟；OpenCL 的不跟；DNG 增益图不做（A-27）；凡是我们现在就拒绝的输入（非 CFA、多分量的 sRAW、线性 RAW），只改了那些路的改动不跟，并在报告里列出。
- 阶段 0 只保证解 A7R5（A-27）。**取样只用** `~/Library/Application Support/Lightamer/TestRAW/` 下的两张索尼 ARW：`7RM5-LosslessCompressedLarge.ARW` 和 `ColorChecker.ARW`（CC0 样张）。样张不在就跳过并写明。**不碰用户的照片库** `/Volumes/UNITEK/Cloud Drive/QSync/Medias/Photos/Workspace`（不读、不列目录）；`/Volumes/UNITEK/Cloud Drive/` 下面一个字都不写。
- 参考源码只读，在 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master`，`HEAD` 就是 `679d594f5d`。用 `git show 679d594f5d:<路径>` 读，比较用 `git diff release-5.7.0 679d594f5d -- <路径>`。不改它、不构建它、不运行 darktable。**不读** `/Volumes/UNITEK/Documents/Development/darktable` 和 `darktamer` 这两个工作树。`github/master` 比基线新，**不要读它**。
- **C 的边界**（用户 2026-11-29 裁决）：产品里的功能代码全是 Rust。解码 crate 里那一层很薄的 C++ 接口是包着 rawspeed 的，不动。
- rawspeed 的钉子不变（`0c16fee77`）。

## 先读

- `crates/lightamer-decode/src/pipe.rs` 全文（填值逻辑和每处引用的上游行号）；`crates/lightamer-decode/src/image.rs` 里 `RawMetadata` 的定义；`crates/lightamer-decode/tests/probe.rs`（事实相等的测试）。
- `crates/lightamer-iop-traits/src/image.rs` 里 `RawFacts` 的字段。
- `.work/gsd/phases/rust-core/waves/B3-0b-REPORT.md` 第二节：每个字段从 `RawMetadata` 的哪里来、上游出处是哪一行（当时是对着 5.7.0 写的）。
- 上游：`git diff release-5.7.0 679d594f5d -- src/imageio/imageio_rawspeed.cc`（57 行）和 `-- src/common/image.c`（约 490 行）里和我们填的那些字段有关的部分；再对 `src/common/exif.cc` 里 `linear_response_limit` 那一处看一眼有没有变。

## 要做的

**1. 逐字段对照表。** `RawFacts` 的每个字段一行：我们现在怎么填（引用 5.7.0 的哪一行）；基线上对应的代码是哪一行；两个版本之间这一处**变了没有**；变了的话属于哪一类（跟 / 界面、OpenCL / 我们已经拒绝的输入，不跟）。拿不准的按「跟」处理。表写进报告。

**2. 跟。** 归到「跟」的，改填值逻辑；所有的行号引用改到基线。没变的，只改行号引用。

**3. 顺手的两件小事：**

- `crates/lightamer-iop-color/src/modules/temperature/cie_tables.rs` 文件头还写着 `@ release-5.7.0`。塔台核过：那张表在两个版本下逐字节相同，只把标注改到基线。
- 去马赛克马上要读 `RawFacts` 里的三个布尔：四拜耳、单色（sRAW）、单色拜耳。读清上游在基线上这三个标志各是怎么置的（哪一行、看什么条件），我们现在各是怎么填的；**填得和上游不一样的，改对**；如果我们因为拒绝某种输入而永远填不了某个值，写明是哪种输入、在哪一步被拒。

**4. 测试。** 原有的事实相等测试（探出来的元数据和完整解码后的逐字段相等，两张 ARW）照旧过。每一条跟了的改动加一道测试。如果第 3 条里改了布尔的填法，用能触发它的样张或合成数据钉住；没有样张（A-27 之外的机型）就写明没测到。

## 每一步的内存约束

- 不变。探尺寸不分配像素；测试取瓦片用 `pipe_input(region)`，同一个测试二进制里不许并发加载多张。

## 验收清单（命令和输出写进报告）

- `cargo test --workspace --locked --no-fail-fast -j6` 绿、零失败；测试总数不少于上一段的总数加上你新增的（逐个列出）。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`，`-D warnings`）和文档零警告；`cargo fmt --all --check`；`cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`cargo deny check`（终端里有代理才取得到安全公告库）通过。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。负载高时计时步骤会报「测不准」，内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- 对照架四个模块的 `tools/extract.sh <模块> --check` 照旧一致（这一段不动对照架，只是确认没碰）。
- `git grep -n 'release-5\.7\.0' -- crates/lightamer-decode crates/lightamer-iop-color` 只剩 `docs` 之外的零命中（`pipe.rs` 和 `cie_tables.rs` 的标注都改到基线）。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；不新增外部依赖，`Cargo.lock` 不变。

## 产物先落盘，再收尾

代码第一次全绿就提交；之后每完成一小块提交一次，最后 squash 成一个（Conventional Commits，subject 用 `feat(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**命令被移到后台时，不许结束你的回合**：用短的命令反复查它的状态，直到它真的结束，再读它的输出文件，然后才做下一步。（有 lane 在后台跑全套测试时结束了，结果半成品留在工作树里。）

**退出顺序**：先填完报告 `waves/UP1d-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/UP1d-review.log`）→ 有发现就修，修法记进报告的一节「复审」→ **修完之后把全套测试、lint、文档、五个演示重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`crates/lightamer-decode/`（`src/pipe.rs`、测试；很薄的 C++ 接口只有在 rawspeed 自己的元数据不够的时候才动，动了要写明为什么）、`crates/lightamer-iop-traits/src/image.rs`（只有在 `RawFacts` 必须跟着上游变的时候，改了要写明为什么）、`crates/lightamer-testkit/`、`crates/lightamer-iop-color/src/modules/temperature/cie_tables.rs`（只许改文件头的标注）、`.work/gsd/phases/rust-core/waves/UP1d-REPORT.md` 和 `UP1d-review.log`。其它一律不动。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。`.mimosa/` 不是你的，不碰。
- 新文件带 SPDX 头（`// SPDX-License-Identifier: GPL-3.0-or-later`）。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。上游那块拿不准的，写清楚你的读法和依据。总墙钟不超过 4 小时。

## 交付

一个提交；`waves/UP1d-REPORT.md`（逐字段对照表、跟了哪些、三个布尔在基线上怎么置的我们现在怎么填、没测到的、验收清单每条的命令与输出）；`waves/UP1d-review.log`。stdout 最后一条消息一次性完整输出：结论、对照表的摘要、没做的、commit 哈希。
