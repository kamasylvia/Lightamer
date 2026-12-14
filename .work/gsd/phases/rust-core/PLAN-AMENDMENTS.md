# PLAN-AMENDMENTS — 对 PLAN.md 的修订（执行 lane 必须与 PLAN.md 一起读）

## A-1 基线改为上游 master 的指定提交（2026-11-26，用户裁决）

- 用户使用的 darktable / darktamer 版本是 5.7+2314（构建时的版本号）；本机 darktamer 工作树现在是 `release-5.7.0-2316`。它的上游基座是 darktable `master` 的提交 `679d594f5d`（2026-11-22，`release-5.7.0-2234`），上面加了 darktamer 自己的 82 个提交。
- 因此：参数布局、模块版本号、默认模块顺序一律钉上游 `master` @ `679d594f5d`，不钉 `release-5.7.0` tag。计划里凡是写 `release-5.7.0` 的地方（§1.3、§2.4、A3、A4b、A5，以及 `PLAN-TABLES.md` 的 T5、T7）都按这条改。
- 读 5.7.0 或 5.6.2 发布版写的历史，走 darktable 自己的迁移链，例如 `temperature` 从版本 4 到 5、`colorin` 从 7 到 8。
- 官方对照包：有 5.7.0 的官方 macOS 包就用它，没有就降到 5.6.2。给官方包用的 XMP 夹具按该发布版的格式写，我们这一侧经迁移链读。A4b 的验收「官方包回读的 modversion 与我们的描述表相等」改为「官方包回读的 modversion 在我们的迁移链里，并且能迁移到钉住的版本」。
- A5 多一项产出：官方包的版本与 `679d594f5d` 之间，第 0 期 21 个模块的差异报告（参数版本、默认值、渲染行为）。
- 源码位置不变：`<spike>/refs/dt-master` 就是 `679d594f5d`。

## A-2 阶段 A 连跑（2026-11-26，用户裁决）

- 阶段 A 的九波不停下等用户，逐波连跑，每波完成在 #32 记一条；只有遇到需要用户裁决的事才停。
- 阶段 B 仍然每波停下给用户看，共 20 次。阶段 C 起连跑。

## A-3 许可证变体已确认

- 用户是唯一版权人，已确认 `GPL-3.0-or-later`。A1 可以直接落到 README、NOTICE 和源文件头。

## A-4 Rust 工作区的位置已确认

- 放在仓库根目录（`Cargo.toml` 加 `crates/`），与冻结的 Swift 代码树（`App/`、`LightamerCore/`、`LightamerIOP/`、`Tests/`、`Project.swift` 等）并存。旧树在 B20 之后再决定去留。

## A-5 脚本目录

- 所有新的 shell 脚本放进已有的 `Scripts/`，与 `machine-guard.sh` 同目录，不另建小写的 `scripts/`。计划里写的 `scripts/check-licenses.sh` 即 `Scripts/check-licenses.sh`。这个卷是大小写敏感的 APFS，两个名字会成为两个目录，容易混。

## A-6 rawspeed 的版本

- darktable `679d594f5d` 钉的 rawspeed 提交是 `0c16fee77`。我们以这个提交为准，许可证文本也按它取。此前 spike 用的是 `718eae2`，只是实验用。

## A-7 推送

- 用户 2026-11-26 凌晨下令推送：`main` 已推到两个远端（`50a01c13`）。之后阶段 A 结束时推一次，阶段 B 每个检查点推一次。

## A-8 阶段 A 的脚本文件名

- 这个仓库里已有给 Swift 版用的 `Scripts/test-direct.sh` 等脚本。为了不和它们混，计划里写的 `Scripts/{guard,build,test,budget}.sh` 的实际文件名是 `Scripts/rust-{guard,build,test,budget}.sh`，另有一个总入口 `Scripts/rust-ci-lite.sh`。`oracle.sh` 和 `perf.sh` 的名字不变。

## A-9 框架学 LightCraft，兼容 darktable（2026-11-26，用户裁决）

- 用户原话：「我要求框架上要学 LightCraft，兼容 dt。」
- **框架**按 LightCraft 的做法来：引擎优先的分层工作区，依赖方向由检查强制；「一切皆命令」，界面、命令行、MCP 共用同一个命令分发口，下层不知道界面的存在；图库带每张照片的处理版本号；CPU 参考管线，GPU 孪生在后面。LightCraft 的源码在本机 `<dev>/lightcraft`，许可证是 MIT 或 Apache-2.0，设计和代码都可以取用，取用代码要在 `NOTICE` 里署名。
- **兼容 darktable**是搭在这个框架上的要求：模块、模块顺序、参数格式、历史的读法都照 darktable，验收对照是 darktable 官方版。两条要求拉不到一起的地方，逐处写明怎样调和。
- 对计划的影响：
  - A3（模块描述与自动发现注册）照跑。它的产物与 crate 怎么摆无关，描述、顺序、夹具都留得住。
  - A3 之后插一波重排：按框架调研的结论重排 crate 和分层，加上强制依赖方向的检查。A2 建的包都还是空壳，现在重排最便宜。
  - A7a 的「核心对界面接口」按「一切皆命令」的命令分发口来做。A4a 不变。A4b、A5、A6、A7b 和阶段 B 的各波，按框架调研给出的对照表重新指到新的 crate。
  - 解码仍用 rawspeed，不学 LightCraft 自研解码器；界面仍用 gpui 族，不用 egui；Apple 能力仍独占一个模块，只在 macOS 构建里存在。模块仍自动发现和注册。
- 框架调研的产物：`.work/gsd/phases/rust-core/FRAMEWORK.md`。重排那一波以它为输入。

## A-10 性能目标取 LightCraft 的实测数（2026-11-26）

- 第 0 期以 LightCraft 的实测数为门：热切换一张图不超过 0.72 秒；一万张批量粘贴在 1 秒内；改过的图的可见缩略图在约 0.5 秒内刷新。在 B15、B16、B20 各量一次，量的口径沿用 #26。

## A-11 每张照片带处理版本号（2026-11-26）

- 学 LightCraft：凡改观感的变更开新的处理版本号，旧版本冻结，老照片的渲染不漂移，直到用户手动升级。我们自己的历史写进 XMP 的自有命名空间时带上版本号。读 darktable 的历史时，以 darktable 自己的迁移行为为准。
- 落在 B13（历史写与图库数据库）。

## A-12 darktable 历史兼容不再是强制需求（2026-11-26，用户裁决）

- 用户原话：「兼容 dt 历史不作为强制需求」。它不卡第 0 期，也不排期（#34）。
- 因为验收对照仍是 darktable 官方版，保留两样：默认模块顺序与 darktable 相同；给对照工具单向写 darktable 格式的 XMP 夹具（只写不读，不做版本迁移链）。
- 对计划的影响：A4a 的「读一份 darktable 真实的 XMP」不再是必过项；A4b 从「darktable 的参数布局、迁移链、历史读」改成我们自己的历史模型；B12（读历史）移出第 0 期；B14（蒙版与混合）退回基础范围。
- `FRAMEWORK.md` 里凡是按「读 darktable 历史」写出来的部分（C1 的「以整块参数为真相」、C7 的「迁移链管参数」、A4b 的 lane 数）都按这条重新理解，由架构定稿调研给出修订。

## A-13 暂停执行（2026-11-26，用户裁决）

- 用户原话：「暂停派遣的 lane，先调研清楚架构。」
- A3 在运行中被停下，没有提交。它的半成品（13 个改动过的文件和 113 个新文件）在 `git stash` 里，说明文字是 `A3 partial work …`。工作区是干净的。
- `.work/config.toml` 的 `paused` 已置为 `true`，保活巡检不再推进。
- 架构定稿之前不派任何执行 lane。恢复要等用户过目架构结论后发话。

## A-14 照 Capture One 的方式管理照片（2026-11-26，用户裁决）

- 用户原话：「学习 capture one 的管理，每一组照片是一个 session，有一个数据库，默认创建 Capture/Output/Selects/Trash 四个子文件夹。」出处是 Capture One 官方的 Sessions 指南。
- 用户同时提了一个问题，要由架构调研回答：「修改历史记录在 db 中吗？xmp 不需要了？如果放弃兼容 dt 是不是可以这么做？」
- 落实到哪几波、会话包在磁盘上长什么样、历史存在哪，由架构定稿调研给出方案，用户过目后写进这里。

## A-15 架构定稿（2026-11-26，用户裁决「全部采纳推荐」）

依据是 `.work/gsd/phases/rust-core/ARCHITECTURE.md`。逐件如下。

1. **修改历史只存会话数据库**（三个选项里的甲）。没有 XMP，也没有每张图的设置文件。`ARCHITECTURE.md` 推荐的是乙，§2、§3、§6、§7 都按乙写的；以下各条按甲理解，与那几节不同的地方以这里为准：
   - 会话包里没有 `Lightamer/` 子文件夹。历史栈、元数据、每张照片的处理版本号都在 `<Name>.lmsessiondb` 里。
   - 写历史只有一处，就是 SQLite 的一次事务。没有「先写库、后台再刷文件」的队列，也没有文件和库对不上的风险（`ARCHITECTURE.md` 列的 R1 不存在了）。B13 因此比文档估的少做一块。
   - 移进 Selects、移进 Trash、从 Trash 拖回：先动文件，再在同一条命令里改库里的路径。打开会话时核对，文件和库对不上就报告，并给出修法。
   - 备份就是拷会话文件夹，库加图，`Cache/` 可以不拷。升级库的版本之前自动留一份 `.backup`。`session.verify` 做完整性检查。
   - 单张图单独拷出会话不带修改。第 0 期不做导出调整的命令，排到第 1 期，可选。
2. **会话库用 SQLite，开 WAL**。一个会话一个库文件 `<Name>.lmsessiondb`。建表、版本迁移、数据访问在 B12′ 做。一次事务写一万行要多久，到时实测。
3. **导入默认复制进 `Capture/`**。「原地引用」是导入对话框里的显式选项，第 0 期就有。
4. **目录模式先不做**，只有会话。
5. **其余按 `ARCHITECTURE.md` §2**：四个子文件夹的行为、把已有的文件夹当会话打开、最近的会话和模板与偏好存在应用层、多个会话各开一个窗口、同一个会话只许一个写入者。
6. **分层按 `FRAMEWORK.md` 的 T-F9**：会话库和检索在 L3 的 `dt-catalog`，历史栈和处理版本号在 L2 的 `dt-history`，会话命令在 L4 的 `dt-engine`，会话浏览器在 L5 的 `dt-gpui`。
7. **计划按 `ARCHITECTURE.md` §7 改**：A4a 取消；A4b 改成我们自己的历史模型；B12 换成会话包与库；B14 退回基础范围；B15 和 B19 加上会话的行为和会话浏览器。另有 `FRAMEWORK.md` 的 A3R（重排）和 A7a（命令分发口）。
8. **执行恢复**，阶段 A 继续连跑。A3 的半成品从 `git stash` 取回，续做。

## A-16 第 0 期的模块按官方包能验证的版本来（2026-11-26，塔台的技术取舍，用户可翻）

- 官方只有 5.6.2 的发布包，`release-5.7.0` 只有源码标签。`docs/ORACLE-BASELINE.md` 查清了第 0 期的 21 个模块在 5.6.2、5.7.0 标签和 `master` 的 `679d594f5d` 之间的差别：17 个三处相同；4 个只在 `master` 上变了模块版本和参数布局，是 temperature、highlights、demosaic、colorin；默认值有三处变化，也都只在 `master` 上：demosaic 的 `cs_radius` 从 0.0 变成 0.5，exposure 的 DNG 基线曝光，crop 的机内画幅自动启用。
- 验收对照用的是官方 5.6.2。要让对照的门过得干净，**第 0 期这 21 个模块的行为按 `release-5.7.0` 标签实现**。那份报告查明它在这 21 个模块上与 5.6.2 的模块版本和结构体都相同；行为上还有没有差别，由对照来判。
- `master` 上那 4 个模块的变化和 3 处默认值，推迟到单独的一波，等有了能验证它们的对照再做，清单就是 `docs/ORACLE-BASELINE.md`。
- 模块顺序的夹具不变，仍取 `master` 的 97 个模块，它是超集。
- 这一条收窄 A-1 的适用范围：A-1 钉 `master` 是为了读 darktable 的历史，那个需求已经不是强制项。

## A-17 A7a 的命令分发口按 LightCraft 的形态做（2026-11-26，塔台的技术取舍，用户可翻）

- 用户定的是「框架上要学 LightCraft，一切皆命令」。计划 §2.5 和 A7a 那张卡写的却是另一套：命令、查询、事件三个枚举，走 `crossbeam-channel`，查询是带超时的同步远程调用，同一个输出面只留最新的一帧。那是按「界面用 Swift 或 AppKit，和核心不是一种语言」的年代设计的。
- 现在界面定了 gpui，和核心同进程、同语言。所以改成 LightCraft 的形态：`dt-engine` 的 `execute` 是唯一入口，界面、命令行、MCP 都调它；读状态直接拿快照；事件是状态变更的通知，一条命令改完之后再按顺序送出；费时间的活不放在命令里做，由命令启动成一个作业，作业在工作线程上跑，能取消，进度经事件报回来。
- 「同一个输出面只留最新的一帧」是渲染请求的事，留给 B1。
- 原来的 `dt-api`、`dt-app` 已在 A3R 删掉，职责并进 `dt-engine`（T-F9）。
- A7a 这一波只做分发口和编辑类的命令，接在 A4b 的历史模型上，数据先放内存。会话类的命令（T-A8）等 B12′ 有了会话库，再逐条加进来。
- 菜单位置和快捷键不写进引擎的命令里，那是界面层的事（LightCraft 把它们另放在一张界面表里）。

## A-18 用户签了阶段 B 的计划，并定了五件事（2026-11-26 下午，用户裁决）

- **阶段 B 的计划签了。** `PLAN-B.md` 取代 `PLAN.md` §3 的 B1 到 B20。塔台的六处修订 T1 到 T6 也签了。
- **三条推荐，两条照推荐，一条反过来**：
  - `Output/` **要进图库预览**。这和规划 lane 的推荐相反。后果：B15 多一条 lane——图库加一个「显示导出」的过滤开关，加一条防止把导出产物再当源图导入或再导出的规则；阶段 B 的合计从 81 条 lane 变成 82 条。`PLAN-B.md` 的 §0、§4 第 1 条、B15 卡和 T-B3 里的相应文字还没改，等蒙版调研回来（B14 的范围也要跟着调）由一条修订 lane 一起同步。
  - `Trash/` 第 0 期只手动清空，按容量或保留期的自动规则排到第 1 期。
  - 引用式导入失联，第 0 期只做标记加 `library.relink`。
- **A7b 开工。** 用户给了口令：它可以开自己的窗口、合成指针事件，前提是开窗口的那一刻机器空闲。
- **装一个编译目标，直接验证非 macOS 的构建。** 已装 `x86_64-unknown-linux-gnu`。装完当场量了：`dt-apple` 在这个目标上检查通过；整个工作区连全部测试目标检查通过，零警告。A6 唯一的未验项由此关闭。A7b 把这一步接进边界脚本。
- **修改历史只存会话数据库，用户再次确认。** 调研报告推荐过的「每张图一个设置文件」不是用户的意思，这件事不再提。
- **新开一件事：蒙版。** 用户原话：「蒙版项，先看下所有参考项目（先 pull 到最新）中蒙版是怎么写的。基础蒙版参考 dt。AI 蒙版：皮肤、人物、背景、天空、面部、身体等蒙版，如果参考项目中有，抄过来。」调研先走，产物在 `.work/gsd/phases/masks-research/`。
- **一个待用户答的问题**：工作区的 crate 都带 `dt-` 前缀，那是按「兼容 darktable」的年代起的；历史兼容不作要求之后这个前缀已经没有技术上的用处。要不要改名、改成什么，等用户定。要改的话最合适的时候是 A7b 之后、B12′ 之前。

## A-19 蒙版、crate 改名（2026-11-26 下午，用户裁决）

- **蒙版。** 用户原话见 A-18。调研（`.work/gsd/phases/masks-research/`，issue #38）之后用户对五件事说「全部按推荐」：
  - B14 做基础包：四种手绘形状、经典组合（五个算子，含求和）、不透明度和反转、12 种核心混合模式、蒙版身份折进缓存键。约 10 条 lane / 30 小时。
  - AI 蒙版在阶段 B 里紧跟 B14 单开一波，编号 B14A。推理后端用 `ort`（ONNX Runtime 的 Rust 绑定，MIT）；Apple 一侧不产生同层依赖——推理的编排放 `lightamer-ai`，它定义「执行提供者」接口，Apple 模块实现其中 Apple 的那一个，引擎在启动时接上。
  - 抄 Lumen RAW 的四类（天空、人物、主体、背景）和点选物体（EfficientViT-SAM），边缘细化转写它的 `selection.py`；另收它的风光组和近景深度两类——这一条是塔台按用户「参考项目里有的就抄」的规矩提出的，用户已确认。
  - 皮肤、面部、身体三类参考项目里没有。外部来源调研之后，用户对三件事说「按建议」：皮肤和面部的像素级引入 `yakhyo/face-parsing` 的权重（项目 MIT；权重没有单独的许可声明，按 MIT 理解是推断），接受训练数据 CelebAMask-HQ 只许非商业研究使用这个背景；**模型权重第一次使用时下载，不进代码仓、不随安装包**；身体部位细分先不做，整人用 Apple 的 Vision 先行，精细边缘引 RVM 作可选。
  - 许可证那一条，塔台先把理由说过头了（说成「非商业条款只约束数据集的再分发」）。独立评审核了协议原文：它含「派生数据」和「商业利用」，没有点名模型权重，留有解释空间。塔台把更正后的事实告诉了用户，用户回「第 1 件『维持』」。支撑的理由是我们不碰数据集、不分发权重、项目免费非商业开源。**将来若商用，皮肤这一条要重新过一遍许可。**
- **估时的一处调整，是塔台的裁定。** 修订 lane 沿用了 12 条 lane / 36 小时，没有把后来加进来的皮肤面部、身体、风光与深度算进去。塔台把 B14A 调成 15 条 / 45 小时，阶段 B 合计 105 条 / 295 小时（21 波）。
- **crate 改名。** 用户问 `dt-` 前缀还有没有必要；塔台答没有必要，建议改。用户：**「改，但不改 `la-`。改全称 `lightamer-`。」** 占位的 `dt-lightamer` 取名 `lightamer-ai`（塔台定，用户已确认）。不改的名字：顺序夹具的文件名 `dt-order-679d594f5d.json`、模块标识、引用的 darktable 源码名、`.work/` 下此前的研究与核验日志。改名在 A7b 之后、B12′ 之前执行。
- `PLAN-B.md` 和 `PLAN-B-TABLES.md` 已按 A-18 和这一条修订（`PLAN-B-REVISION-2.md` 是修订记录）。

## A-20 非 macOS 的范围收窄（2026-11-26 晚，用户质疑后，塔台更正自己的越界）

- 用户问：「为什么在地基阶段做 Linux 适配？」答案是不该做。计划里 Linux 从来不是阶段 A 或 B 的目标：`PLAN.md` 里它只是最后阶段的一项可选（D-10，Windows 和 Linux 构建），调研还明确写了不学 LightCraft 的跨平台底座。
- 阶段 A、B 里唯一和「非 macOS」有关的，是用户的那条裁决：Apple 的代码只在 Apple 模块里，只在 macOS 构建里存在。要证明它守住了，只能拿一个非 Apple 的目标编一次。所以装了 `x86_64-unknown-linux-gnu` 这个目标（用户同意），边界脚本里有一步查 Apple 模块在那个目标上编得出来、依赖树只有它自己。**这一步留着，用户 2026-11-26 晚答复「留」。**
- 越界的地方，都是塔台加出来的：从 A7b 起任务书和核验清单里要求「整个工作区（或排除界面）在 Linux 目标上通过检查」；每份汇报把它列成未验项；B12′-a 的任务书里写了「Linux 和 macOS 都要能用」。这些都没有人定过。从这份修订起：
  - 任务书、核验清单、汇报里不再出现「整个工作区的 Linux 检查」，它不是欠着的。
  - 非 macOS 目标上只查 Apple 模块那一步。
  - 核心各 crate 不为 Linux 做任何适配。写代码时顺手保持中性（不用 macOS 独有的接口）是边界本来的要求，不为它多花时间。
- B12′-a 的 lane 是带着那句越界的话跑的。它照做了一部分（会话标识读操作系统的随机源，macOS 和 Linux 都有），如实报了「Linux 目标检查没过」——内嵌的 SQLite 是一段 C 代码，要给 Linux 编就得有 Linux 的交叉编译器。按这份修订，那一项不算欠账。
- 真正的 Linux 或 Windows 支持什么时候做：只有用户把它定成目标的时候。那是一项独立的工程，要在那种系统的机器上做。

## A-21 同步档改成每次提交都同步；机械盘上的门先修（2026-11-27 早上，用户裁决）

- **一个事实**：仓库所在的 `<ext>` 是 USB 机械硬盘（系统报告非固态，13 TB）。此前所有的数都是在内置固态盘上量的。用户的会话多半也建在这样的盘上。
- **同步档**。塔台量了每次提交的代价（200 次单行提交，各成一次事务）：内置盘 `NORMAL` 0.05 毫秒、`FULL` 0.07 毫秒、`FULL` 加 `fullfsync` 0.3 到 0.6 毫秒；机械盘 0.8 到 2.0 毫秒、2.0 到 3.3 毫秒、41 到 55 毫秒。用户答「改」：默认从 `NORMAL` 改成 `FULL`。`fullfsync` 不开，它在机械盘上太贵。这一条关掉 T3 留下的那个「改不改由用户定」。
- **硬门在机械盘上没过**。发行版、机器安静、会话建在机械盘上：一万张粘贴三轮 1275、1067、787 毫秒，中位数 1067 毫秒，门是一秒（内置盘上 298 毫秒）。用户答「先修」：修复的 lane（B13′-c）排在 B1 之前。目标是机械盘上中位数不超过 600 毫秒；门不许放宽，事不许少做。
- **下一波仍然是 B1 管线内核**（用户「按推荐」），修完就做。
- **顺带记一个数**：往机械盘上的会话里登记三万张占位照片要 122 秒，内置盘上 14 秒。导入那一波（B15）必须成批登记，不能一张一张提交。

## A-22 机械盘忙时不加保险；更正 A-21 的一个数（2026-11-27 上午，用户裁决）

- **修复做完了**（B13′-c，`bcace6f4`）：会话库同步档是 `FULL`；批量的编辑命令不为没加载过的照片读整段历史；写入器少碰盘。塔台把修前、修后两个发行版在同一块盘上交错各量三组，每组三轮，每组建在三万张的新会话上，机器安静：

  | 盘 | 修前中位数 | 修后中位数 |
  |---|---|---|
  | 机械盘 | 404 / 452 / 538 毫秒 | 238 / 269 / 344 毫秒 |
  | 内置盘 | 305 / 339 / 357 毫秒 | 150 / 161 / 168 毫秒 |

- **更正 A-21**：那里写的「机械盘上中位数 1067 毫秒、门没过」是磁盘忙时量到的样本。安静时修前本来就过门。
- **磁盘忙时**（同一块机械盘上另一个会话正在导入三万张）：修后两组中位数 551 和 1121 毫秒，修前 918 和 1352 毫秒。一秒的门在这种时候两个版本都保证不了，拉长的是写的那一段。
- **用户裁决「按推荐」**：忙时现在不加保险，门不放宽也不加码。缓解放到导入那一波（B15），两条：导入必须成批提交；同一块盘上导入和编辑提交互相让路，不让一次粘贴排在一串小的同步提交后面。已写进 B15 的卡片。
- **留给后面的三件**：计时工具判断「机器安静」只看处理器的负载，要加上磁盘活动，打印的门和任务书里的目标要统一说法；同一个会话上反复粘贴，中位数逐组升高（照片的步数越多写得越长），等有了真实的历史步数，在每张几十步的会话上把这道门重量一次；登记三万张占位照片在机械盘上 43 秒（`NORMAL`）到 80 秒（`FULL`），内置盘 3 到 4 秒。

## A-23 超大图用按行带的流式处理；借鉴 Alcedo 和 Lumen RAW 的人像功能（2026-11-27 下午，用户裁决）

- **起因**：B1 收口时问了用户两件。① 下一波做 B2（rawspeed 解码）——用户答「做 B2」。② 超过上限的图怎样处理（16 GB 的机器上完整分辨率的最大帧是 7751 万像素）——三个选项里（第 0 期不做、调大预算、按行带的流式处理），**用户选「按行带的流式处理」**。
- **含义**：整条链按水平的行带处理，内存里只留带、不留整帧，两帧放不下的图也能在完整分辨率下处理。darktable 没有整链的流式（它只按模块分块，每个模块仍要两帧整图），这是我们比它多出来的一项能力。**先调研再立项**：怎样切带、每个节点的空间支持怎样沿几何链传递、需要看整图的模块怎样对待、缓存和分块怎样配合、接在 B1 的哪里、模块接口要加什么声明。调研完把待用户定的事呈上，再排实现的那一波。
- **人像功能**：用户同日指出参考项目 Alcedo 和 Lumen RAW 都在更新人像功能，令「借鉴」。先把两个仓库拉到最新，盘点它们的人像相关功能（做什么、怎样实现、模型和许可），对照我们的蒙版两波（B14、B14A）提出借鉴清单和估算，呈用户定之后再修订计划。

## A-24 行带流式：五件事、磁盘上限、空间模块照 Lumen 走方块、不设固定的像素上限（2026-11-27 傍晚到晚上，用户裁决）

- **调研的结论**（`.work/gsd/phases/rust-core/streaming-research/`，自审 `PASS / 0 error + 6 minor`）：darktable、LightCraft、Alcedo 都没有整链的流式。Lumen RAW 有：只有逐点运算的链走 64 行一条的条带；有空间模块时走方块——方块把输入区按累加的余量放大后跑完整条链，结果和整帧逐位相同；要看整图的模块用缩小的代理图算统计；超过 256 MiB 的缓冲落成内存映射文件；硬上限四亿像素。RawLab 只有 HDR 导出链是整链流。我们这边，模块的处理函数和几何链不用改；缺的是按带的执行器、「要不要看整图」的声明、输入来源只给一块区域的接口。马赛克每像素 2 字节放得下，流式从去马赛克之后开始。
- **五件事用户答「都按推荐」**：超过上限时自动转流式；允许输出帧用内存映射的磁盘文件；代理统计的精度门先用「平均误差小于半个 8 位灰阶」，到实现的那一波实测回填；预览和缩略图不跟进。五件里的第一件（起步范围）被下面第三条改掉。
- **磁盘上限默认 8 GB，用户可以设定**（用户追加）。流式那一波先做成引擎的配置项，设置面板那一波再给界面。
- **空间模块照 Lumen 做**（用户：「Lumen 是怎么做的？照抄」）。有空间范围的模块不走走带、走方块：边长 = 根号(可用内存 × 0.25 ÷ 每像素字节数) − 2 × 余量，钳在 512 到 8192 之间；余量是链上各空间模块影响范围的和（我们用模块接口里分块请求的 `overlap`）；每一块把输入区按余量放大后跑完整条链，和整帧逐位相同。不按「影响范围不超过 64 像素」设白名单，也不对大的余量拒绝。出处：Lumen RAW 的 `lumen/large_image.py`（`block_size`、分派）和 `lumen/engine.py`（`spatial_margin`、`process_region`）。
- **不设固定的像素上限**（用户：「好，按推荐」）。上限由资源定，超了返回分了类型的错误：马赛克放不进内存（解码器整幅分配，每像素 2 字节、浮点的 4 字节；16 GB 的机器上十亿像素量级，待实测）；磁盘文件超过上限；以及时间。按区域解码或瓦片金字塔第 0 期不做。
- **排期**：新开 B1d，紧跟 B2 之后、第一个像素模块（B3）之前——接口的声明要先于任何一个模块。B1d 做：条带、余量方块、输入来源的区域接口、输出帧落磁盘、「要不要看整图」的声明；代理统计随第一个需要整图统计的模块做；改几何的模块随各自的波（在那之前返回分了类型的拒绝）。估算 5 lane 约 12 h，方块模式再加约 2 lane 6 h。Lumen RAW 是 MIT，`NOTICE` 署名。

## A-25 借鉴 Lumen RAW 和 Alcedo 的人像功能（2026-11-27 夜，用户裁决「都按推荐」）

- **调研的结论**（`.work/gsd/phases/portrait-research/`；自审 `5 error + 17 minor`，错误全在证据的陈述上、结论都成立）：两个仓库都是最新的。Alcedo 近两个月和人像有关的只有 AI 蒙版的四类（整人、点选主体）。Lumen RAW 2.3.0 有「人像」面板，七项修饰（磨皮、美白、祛痘、去黑眼圈、白牙、大眼、瘦脸）是纯算法、不用神经网络、MIT；它的检测用 YuNet 和 Face Mesh，这两个权重的许可和训练数据没有单独声明。两家都没有：人像虚化、背景替换、眼神光、人脸感知曝光、身体部位细分。
- **四件事**：① 新开 PORTRAIT 波，排在 B14A 之后，6 lane 约 18 h，不新增任何权重；② YuNet 和 Face Mesh 的权重暂不收——macOS 上用 Vision 取关键点不需要权重；皮肤掩膜那条 lane 实测比较 76 个点够不够，不够再收（那时加 2 lane 约 6 h）；③ Lumen 的柔和人像预设和鲜艳度里的肤色保护顺带收——预设和 vibrance 都不在第 0 期，到 C 期各自的波里做，不单独立项；④ Alcedo 的每人单独开关、权重分发和许可的纪律写进 B14A 的设计注记，B14A 的估算不变。
- **不收**：Alcedo 的 S3OD、自训模型、SAM2.1；两家都没有的那几样。
- **PORTRAIT 波的内容**：七项修饰的算法转写（4 lane，以 Lumen 同参数的输出做对照）；皮肤掩膜的算法（1 lane，含和 yakhyo 皮肤分割的实测对照）；设计约束（不占 lane）：检测结果存进修图配方、每张脸只算自己的窗口、分块与整图一致；面板和命令面（1 lane）。大眼和瘦脸是会挪动像素的有界窗口模块，要和行带流式（B1d）对齐。Lumen 是 MIT，`NOTICE` 署名。

## A-26 Rust 代码遵循两个技能文件（2026-11-27 夜，用户裁决）

- 用户问：「我们的 Rust 代码有用 `rust-best-practices` 和 `ponytail` 吗？」如实答：ponytail 只体现在塔台的任务书里（范围限制、不加计划外的东西），lane 没被要求读它；`rust-best-practices` 没用过。
- **从此每一条执行 lane 的任务书写明**：先读 `~/.agents/skills/ponytail/SKILL.md` 和 `~/.agents/skills/rust-best-practices/SKILL.md` 并照做。
- **优先级**（两个技能打架的地方按这个来）：公开的项写 `///` 文档，其余的注释只写代码表达不了的「为什么」；错误类型保持手写，不引入 `thiserror` / `anyhow`；项目自己的门优先（六条不崩溃 lint、分层检查、许可证清单、rustdoc 零警告、格式）。
- **不跟两条**：一个测试只断言一件事（我们是一条行为一个测试，可以多处断言）；用类型编码状态。
- **存量**：HYG-1 清理 lane，排在 B2 收口之后、B1d 之前——`#[allow]` 换 `#[expect]` 并写理由，`missing_docs` 改成 `deny` 并补文档，`clippy::perf` 进常设的 clippy 命令，删掉「以后再填」的字段和函数、扫一遍零调用的公开项（给后面的波和界面留的接缝不删）。不改行为，不加依赖。
- **塔台自己的教训**：ponytail 的违规（「先留着位置以后填」）出在塔台的任务书里。以后任务书不预先留位，等那一波自己加。

## A-27 解码的支持范围：第 0 期只保证 A7R5（2026-11-27 夜，用户裁决）

- **起因**：B2 查明钉住的那一版 rawspeed 没有 CR3 解码器，佳能无反的 RAW 在主路径上打不开。塔台在 B2 收口前把三个选项（苹果的解码器做后备、另接 LibRaw、第 0 期不支持）呈给用户。
- **用户裁决**：「不管，我们只要解 A7R5 就够了。」
- **含义**：第 0 期解码的保证范围是用户自己的机型（Sony A7R5 的 ARW）。rawspeed 顺带能解的格式（RAF、NEF、DNG，B2 已逐值核过三张样张）照常可用，但不为它们逐家保证；CR3 不支持，也不做任何后备——不接 LibRaw，不拿 CIRAW 做后备，苹果的解码器仍然只在 C 期按那时的需要再议。
- **连带**：后面各波拿来做对照验收的样张以 A7R5 的 CC0 样张为准（`7RM5-LosslessCompressedLarge.ARW`、`ColorChecker.ARW`）；机内色温和色调如果哪个模块要用，只解析索尼的厂商备注（makernote），不做三家通吃。

## A-28 B3 的改法：模块级对照架、链上状态、highlights 六个方法全做、C 的边界（2026-11-28 到 29，塔台的技术取舍 + 用户裁决，用户可翻）

- **验收方法改了**。卡片写「四 `oracle compare` 过门」，指的是整条管线渲染后再比；但 B3 做完时管线只有头段，整条管线要到 B5 才能出图。卡片引用的 `Scripts/oracle.sh compare --module` 也不存在。改成**模块级对照架** `crates/lightamer-oracle`：把上游模块的 C 按 `release-5.7.0` 逐字抽进一个只给测试用的 crate，Rust 转写在同一块输入上跑，逐像素对它；门限沿用 golden 门的那两个数（平均绝对差 < 1/65535，容差 1/65535 内占比 > 0.9999）。整条管线对照从 B5 起照旧。这座架后面每个模块波都复用（README 里有加模块的六步）。
- **C 的边界**（用户 2026-11-29 裁决「对照架留在仓库里」）：产品的功能代码全是 Rust，上游的 C 一行不进产品；C 和 C++ 只以外部库（rawspeed、lcms2、SQLite）和测试用对照架的形式存在；新增任何 C 源码之前先问用户。已写进 `crates/README.md` 和 `NOTICE`。
- **拆段**。卡片估 6 段 × 2 小时，实际 10 段：B3-0a 管线准备、B3-0b 解码接入、B3-1a 链上状态、B3-1b 对照架 + rawprepare、B3-1c hotpixels、B3-2a temperature、B3-2b highlights 的剪切 / LCH / 对向、B3-2c 小波重建、B3-2d 补绘 + 晚校正补齐、B3-2e 基于分割。多出来的是三样前置（单通道格式与 RAW 事实、解码接入管线、模块之间沿链传递的状态）和 highlights 的拆分。
- **新接口**。`IopModule::commit(params, image, state: &mut PipeState, kind: PipeKind)` 和 `process(…, state: &mut PipeState)`：上游的模块沿链读写一份共享状态（`pipe->dsc`），我们用随链传递的 `PipeState` 等价表达；缓存平面旁边存一份状态，命中时恢复（上游 `pixelpipe_cache.c` 同构）；分块时四路最大值每块从该节点入口处的值重置（上游 `tiling.c`）。渲染种类（完整分辨率 / 导出 / 预览 / 缩略图）来自上游「缩略图和导出管线」的判定。`PipeState` 不落库、不跨请求保留（用户 2026-11-28 问过，答案是「不用数据库」）。
- **highlights 的范围**。钉住的 5.7.0 里是六个处理方法（卡片按四个估的）；用户 2026-11-28 裁决「都做」。它住在显示效果那个 crate（`lightamer-iop-display`），不在 RAW 那个 crate。
- **lcms2 的落点**：`lightamer-color`（计划卡片指定的），里面只放色温 → xy 白点的薄封装；分层规则的例外表加了同层顺序「`lightamer-color` 在前，`lightamer-iop-color` 在后」。`Cargo.lock` 只多了 `lcms2` 和 `lcms2-sys`。
- **结果**：逐段的数见 `waves/VERIFY.md` 的 B3 各节。四个模块、highlights 的六个方法，对上游的对照门全部逐位相等（最大绝对差 0）。
- **带出去的事**（B3 收口时呈给用户）：
  1. 小波重建分块或流式处理和整帧处理的结果不一样，缝是上游自己的（用上游的分块仿真证明过）；它的内存系数 11.5 让 A7R5 整帧超过单个节点的预算（16 GiB 机 2.56 GiB），规划器会切块。怎么处理（放宽预算、给迭代类模块加大余量、还是接受）等能出图之后拿真图量过再定。
  2. 对向法和基于分割要看整张图；超过整帧上限的超大图走不了流式，要换剪切、LCH 或小波重建。
  3. 上游追踪：每天 09:00 一次的只读追踪任务；dt 的 `master` 上 temperature、highlights、demosaic、colorin 比 5.7.0 新（A-16 推迟的那一波）。
  4. 其余小缺口（B3-0b 留下的几处、对照架里上游片段关着断言、X-Trans 上小波法拒绝等）见 VERIFY 的 B3 收口节。

## A-29 B3 之后用户定的四件事：开工 B4、缝的处置、整图方法、跟上上游（2026-11-29，用户裁决）

- **B4 开工**，需要代理就起。开工之前先做下面第四条，让 B4 从同一个钉子做。
- **小波重建的块缝**：按塔台的推荐——现在不动。等整条管线能出图（B5 之后）拿真图量一遍，再决定是放宽预算、给迭代类模块加大块间余量，还是接受。
- **要看整张图的两个方法**（对向法、基于分割）：先接受。超过整帧上限的超大图在这两个方法下走不了流式，要换方法。
- **跟上上游**。用户问「已转写模块已经跟进了吗」，答：没有——B3 逐位对齐的是 `release-5.7.0`（2026-06-19），上游之后的改动一条没跟。用户定的规矩：**上游的改动要跟，只跟影响像素和提交数据的；界面和 OpenCL 的不跟**。
  - 量出来的差：`release-5.7.0` 到项目的基线 `679d594f5d`（2026-11-26 的 master）之间，四个已转写的模块不算空白的改动约 2100 行（temperature 673、highlights 和它的算法文件约 1070、rawprepare 239、hotpixels 132），去马赛克约 1600 行。这是一次换钉子，不是补几个小改动。
  - 做法：对照架的清单每行带自己的版本，从 `release-5.7.0` 逐模块换到 `679d594f5d`。三段：UP1-a（基础设施 + rawprepare + hotpixels）、UP1-b（temperature）、UP1-c（highlights）。做完之后 B4 直接从 `679d594f5d` 做。
  - 这一条**收回 A-16**（「第 0 期的模块按 `release-5.7.0` 做，master 上的变化推迟」）：现在的钉子是 `679d594f5d`。
  - 连带：整条管线对照用的官方包是 5.6.2，和这个钉子的行为不一样了。B5 之前要用 `679d594f5d` 的源码自己构建一份 darktable 当对照（排在 B5 之前，另立一段）；`docs/ORACLE-BASELINE.md` 到时改。
  - 基线 `679d594f5d` 之后的 71 个提交（追踪任务在报）暂时不跟，什么时候再换钉子由用户定。

## A-30 B4 去马赛克的改法，以及没过的耗时门（2026-11-30 凌晨，塔台的技术取舍，耗时门那一条等用户裁决）

- **换钉子的收尾**：UP1-a/b/c/d 把 B3 的四个模块、对照架的全部片段、解码 crate 的事实填值都追到了 `679d594f5d`（A-29 第四条的做法）。对照架的清单每行带自己的版本，`tools/extract.sh --pincheck` 断言没有别的版本。
- **拆段**：卡片估 4 段 × 3 小时，实际两段——B4-0（流式那条路能跨过像素格式的变化：去马赛克是第一个输出格式和输入格式不一样的模块，卡片没有这一段的前置）和 B4-1（对照架加 demosaic，转写 RCD、passthrough、单色）。
- **源码按基线**，不是卡片写的 `release-5.7.0`（A-29）。
- **范围**照卡片：RCD、passthrough（单色）、单色传感器那条路，外加绿色均衡和色彩平滑（小，一起转写，让缺省方法的参数都有人管）。PPG、AMaZE、VNG、Markesteijn、LMMSE、各种 dual 模式、X-Trans 的算法、捕获锐度、四拜耳，选到了都是分了类型的拒绝，不悄悄换算法。
- **和上游不一样的地方**（都有依据，详见 `waves/B41-REPORT.md` 第七节）：
  1. X-Trans 的图遇到缺省的 RCD：上游回落到 Markesteijn，我们还没有它，按卡片走 passthrough（单色）并发一条提示。管线原来没有提示的通道，加了一道最小的缝。
  2. `roi_out` 取恒等，不把原点归零（像素零影响；归零会让规划器和流式的检查拒收它）。
  3. `RawFacts` 加了感光度字段（上游的绿色均衡要用）。
  4. 上游的 PPG 在窄缓冲上会死循环，转写加了能终止的守卫。
- **结果**：RCD 对上游逐位相等（63 道对照门最大差 0）；分块 25 块、流式 4 块都和整帧逐字节相等。全套 950 过 / 0 败。
- **耗时门没过**：卡片要求 A7R5 整帧 ≤ 120 毫秒，实测 10 线程 423 毫秒、单线程 948 毫秒。原因是上游在 RCD 之后跑的那遍 PPG 只能串行（逐行原地改写，读上一行刚改过的结果），上游自己在这一处用 OpenMP 是有数据竞争的；对照架钉的是串行结果。**门没有放宽，等用户裁决**：
  - （甲）保留串行那一遍，等于上游单线程的输出，放宽门；
  - （乙）改成按行带并行、段首读没改过的上一行，等于上游多线程时典型的输出，估计能到门的附近——要先在对照架里加一份带 OpenMP 的版本来比。
  - 塔台推荐先试（乙），量出来再定门。
- **追记（2026-12-10 00:10，用户看过四组待裁后答「其它按推荐」）**：改走（丙）先量——在 A7R5 整幅上量出 PPG 红蓝那一遍串行占去马赛克总耗时的多少（61 MP 级重活，等内存线）；量完若它确是大头，就按（甲）办：保留串行那一遍（等于上游单线程的输出，逐位门守得住），把门放宽到实测值加余量，数字报用户；量出来不是这个情形再回来问。（乙）不默认采用：多线程的输出随线程调度变，这一处没法再做逐位门。上面「塔台推荐先试（乙）」是 11-30 的旧意见，以本条为准。423 ms 是 11-30 的读数；12-10 00:23 第四道 61 MP 同链门里去马赛克节点的读数是 281.4 ms（`develop-probe: node demosaic: 1x, 281.4 ms`——release、链上单次，不是独立基准）。
- **追记二（2026-12-10 00:33，塔台实测；临时打点已还原，`git status` 干净）**：量出来的情形与上面的归因不同。release、机器空闲、A7R5 整幅（61.0 MP）：10 线程全程 207–215 ms，单线程 1024–1036 ms。分段——PPG 预处理的绿遍（按行并行）10 线程 0.94 ms、单线程 2.45 ms；PPG 红蓝那一遍（串行）10 线程 1.5–1.9 ms、单线程 1.6 ms；PPG 整体（含循环前的准备）9–9.4 ms；**RCD 分带 198–205 ms（10 线程）、1014–1025 ms（单线程）**。串行的那一遍只占全程的 0.7–0.9%，不是瓶颈；时间全在 RCD 本体，「加速比低是因为那遍串行」不成立。线程数扫描（全程，三次取中位）：4 线程 312 ms、6 线程 261 ms、8 线程 232 ms、10 线程 209 ms、12 线程 208 ms。本机 CPU 读数 = Apple M4，4 个性能核 + 6 个能效核；4 线程全落在性能核时并行效率约 83%（1036 → 312），10 线程比 4 线程只再快 1.5 倍——剩下的差距是核间不均衡，乐观估计再快两成（约 170 ms）。**120 ms 这道门在这台机器上用现在的算法到不了**。（乙）没有意义：并行化那 1.5 ms 换不来什么，还要放弃一处逐位门。11-30 的 423 ms 与今天的 209 ms 差一倍，原因没查（单线程两次都是 950–1040 ms，差的是并行部分）。**塔台建议**：按（甲）办——门改成「10 线程全程 ≤ 250 ms」（实测 209 ms 加两成余量），作为 `demosaic_mem` 报数探针的参考线，不拦路；数字等用户点头。RCD 本体的并行效率（分带粒度约 68 条带、每条约 15 ms 单线程）记进优化候选，收益上限两成左右，优先级低。
- **追记三（2026-12-10 上午，用户答「按推荐」）**：追记二的建议生效——去马赛克的计时参考线改为**「10 线程全程 ≤ 250 ms」**，只作 `demosaic_mem` 报数探针的**参考线、不拦路**；原来的 120 ms 计划门不再当门用。串行那一遍保留（等于上游单线程的输出，逐位门守得住），（乙）不做。落地 = 小批 CFG-1 改 `crates/lightamer-iop-raw/tests/demosaic_mem.rs` 的头注释（正本 = `waves/VERIFY.md`「用户 2026-12-10 第二轮四条裁决」）。
- **带出去的**：去马赛克范围外的算法什么时候做；B5 之前要用基线的源码自己构建一份 darktable 当对照（见 A-29）。

## A-31 参考项目追平（2026-12-01，用户令「追平所有参考项目，能吸取到计划书的功能现在就更新计划书」）

**取回结果**：六个克隆全部取回。darktable 基线树 `github/master` 从 `679d594f5d` 走到 **`bca8212f62`**（+96 提交，无新发布标签）；AlcedoStudio 快进到 `da7bd88c8`（+1530）；lightcraft 到 `6f3819ab4`（+1002）；RawLab 到 `79544472`（+245，v0.14.1）；lumen-raw 无更新（`f520192`）。**SpektraLab 的本地副本与远端是两条不相干的历史**（本地 431 个提交、远端根为 `243d3a36`「SpektraLab 2.2.0 for the Mac」，`merge-base` 为空），快进被拒；本地无未提交改动，按只读参考处置，不改它、不改用它当版本依据——以后引 SpektraLab 一律写远端 `origin/main` 的提交号（现为 `e6fdcdb7`）。

### A-31.1 四条已转写模块的上游改动：B4-1 的对照门要重做（最关键的一条）

上游 `0b0c303c75`「Make sure demosaicers and highlights don't use fast-math」把 **`src/iop/demosaicing/rcd.c`、`capture.c` 的 `#pragma GCC optimize ("fp-contract=fast","finite-math-only","no-math-errno")` 整段删除**，`5dda313b3c` 同样删掉 `src/common/box_filters.cc` 的 `#pragma GCC optimize(..., "fast-math")`。我们的对照架 `demosaic_rcd.inc:1-3` 与 `highlights_boxmean_tpl.inc:1-3` 是**原样抽的**，所以 B4-1 的「63 道门最大差 0」是在**开 fast-math 的对照**上得到的；上游现在的正确答案是关掉它之后的输出。

处置（不改已发布结论的口径，只标注效期）：
1. B4-1 的逐位结论对 `679d594f5d` 成立；对上游当前 master **不再成立**，B4 的验收要在下一次换钉子时按新对照重跑一遍 RCD 的门（预期差异在 1-2 LSB，因为 `rcd.c` 的 `mixf` 与 `dt_mitchell_weight` 的 fma 嵌套也变了）。
2. 对照架两条片段的下次抽取必须同时删掉那两段 pragma（`extract.sh` 按行号抽，行号会随之上移 7/5 行，清单要整批重算）。（2026-12-02 补注：**机制以 A-32.1 为准**——上游不是全局关 fast-math，是给 `demosaic`、`highlights`、`cacorrect` 三个 CMake 目标单独加了 `-fno-fast-math`，Release 的全局 `-ffast-math` 一直在；结论不变。）
3. Rust 侧对应位置：`crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs` 的 `mixf` 注释写的是「`DT_FMA` 是 `fmaf`」，而上游已经**删掉 `DT_FMA` 宏**（`darktable.h` 的 `FP_FAST_FMAF` 分支整块没了），`math.h` 的 `mixf` 改成 `if(a==0) return x; if(a==1) return y; return fmaf(...)`。**这是语义变更不是等价改写**：`a==0` 时上游现在返回精确的 `x`，我们的 `mul_add` 在 `a==0` 时返回 `fma(y-x,0,x) = x`（数学上相同、位模式也相同），但 `a==1` 时上游返回精确的 `y` 而 `fma(y-x,1,x)` 可能不等于 `y`（`y-x` 先舍入）。**要补一条针对 `a==1` 的负测**，并在换钉子时按新 `mixf` 重跑。
4. `math.h` 另两处：`scharr_gradient` 的 `hypotf(gx,gy)` 改成 `sqrt(gx*gx+gy*gy)`（`highlights` 的 segbased 用），`dt_fast_hypotf` 的 `_DARKTABLE_RELEASE` 双分支收成单分支。我们的 `segments.rs:168` 写的是 `gx.hypot(gy)`，**上游现在是 `sqrt(gx²+gy²)`，两者在 float 下不等**——这条要在下一次换钉子时改，并重跑 segbased 的门。

### A-31.2 收进计划的其它上游改动（只列影响像素/提交数据的）

- **rawspeed 子模块换版**：`0c16fee77` → **`b94b92bf6`**（`974510a7fa`）。17 个提交全是相机数据修正（Hasselblad X1D/X2D/H5D/H6D 裁剪与矩阵、Canon PowerShot G2/G3/G5/S30/S40/S45/S50/10D/300D/D30/D60 矩阵）。**解码主路径跟着换钉子**，A-6 的 rawspeed 版本随之更新；对我们只影响这些机身的裁剪框与颜色矩阵（A7R5 不在其中），但 `cameras.xml` 要重取。
- **`colorharmonizer` 两处语义修正**（`421136cf91` 色域限幅、`776bebf1d6` 节点跨区混合）：C-1 转写它时按新语义，**不要在旧版本上做**。
- **`nlmeans`/`denoiseprofile` 的 `decimate` 修正**（`43419c7849`）：只动 OpenCL 新路径与预览/缩略图的 `decimate` 标志，CPU 路径不变；我们把预览/缩略图当独立管线种类，转写时照抄 `dt_pipe_is_preview||dt_pipe_is_thumb` 的判定即可。
- **`lighttable` 预览不糊**（`9c0b5157f2`/`c108f589ff`，`dtgtk/thumbnail.c`）：B15 缩略图的最近邻判定要允许浮点小差。**这是界面侧但改变渲染观感**，收进 B15 的验收注释。
- **蒙版存储位置错位修正**（`5138ff0226`，`pixel_mask.c` 87 行）：从整幅渲染映射回输入帧时走渲染自己的管线而不是预览管线的 mipmap，否则裁剪+镜头校正的图上偏移 5-10 像素并留光晕。**B14 若做「从模块取栅格」的蒙版，必须按新代码**；B14 当前范围不含它，记为 C-6 的前置。
- **`temperature` 的「user modified」修复**（`0180286036`）：纯 GUI 状态（`mod_temp == -FLT_MAX` 的判据反转 + 换图时清记忆），**像素零影响**，不跟。
- **`pixelpipe_hb.c` 的 `input_format->cst` 修正**（`53c1be4871`）：OpenCL 原地转换后 CPU 回退会二次转换导致发黑。只在 OpenCL 路径，**我们不移植 OpenCL，不跟**；但同一语义在纯 CPU 管线上不存在，记为「不需要」。
- **新增 iop 而且在 5.7.0 之外**：`contrastntexture`、`demosaicscale`、`satcurvergb`、`spektrafilm`（计划 §1.3 已记）；本次确认 master 另有 `src/common/ai/restore_raw_bayer.c`（+34 行，`dac75e39f6` 修绿色只计一次）与 `restore_raw_linear/rgb`——**AI 去噪/修复不属于本期**，C-9 的 AI 面若要做得单独立段。

### A-31.3 三个参考项目里可以直接进计划的功能

- **AlcedoStudio `99af8b992`「Skip duplicate sources in ordinary collections」**（+227 行 `import_service.cpp`，新 `ordinary_import_sources.cpp`）：导入时按源文件去重（同一卷重复导入不产生第二条）。**收进 B15**：我们的导入器要有「同一路径+同一 mtime/size 不重复入库」的判定；现在的卡片只写了「导入 101 张 ≤ 4 s」，没有去重项。
- **lightcraft `6a165c782`「show the crop's size in pixels while cropping」**：裁剪时实时显示像素尺寸。**收进 B9** 的 UI 面（B18 视口做出来之后才有地方显示，先记在 B9 验收）。
- **lightcraft `6f08524d5`「AI Defringe」**：需要用户自装 ONNX 模型。**不进本期**（AI 面归 C-9），但记一条：defringe 的 AI 版在 C-1 有对应模块（`defringe`）时一并评估。
- **RawLab v0.14.0/0.14.1 的 MPF / GContainer 增益图**（`ff0fcf95`、`0e4d3c47`、`b7f95024`）：读 Apple legacy HDR（`apple-legacy-macos26.jpg`）、ISO 21496-1 辅助 JPEG、`GContainer Item:Semantic="GainMap"`，并在 macOS 14 SDR 会话里按 SDR 打开。**收进 B16 导出与 B2 解码的「HDR 元数据」备注**：我们本期不做 HDR 输出（计划 §1.2），但**读入**侧要认这些容器，否则用户的 iPhone HDR 照片会被当普通 SDR 解错。这条与 dt 的 `rawprepare_gainmaps.inc`（DNG 增益图）是同族。
- **AlcedoStudio Vulkan 后端**（VK1..VK19，十几个阶段）：**不跟**（我们是纯 CPU 参考管线 + gpui，不引入 Vulkan）。
- **AlcedoStudio 人像相关**：2026-11-25 以来**没有**人像提交（A-25 的「人像功能照 Lumen/Alcedo」暂无可吸收的新料）。
- **SpektraLab `5e31e3c8`「93 new film profiles from manufacturers' published data sheets」**：C-2 的 spektrafilm 需要 profile 数据。**记一条**：C-2 立项时先看这 93 个 profile 的许可（SpektraLab 是 GPL-3.0 代码 + CC BY-SA 4.0 资产，与我们同许可方向相容，但要逐条核）。

### A-31.4 不跟的（明确写下，免得下次再判一遍）

OpenCL 全部（`d750d9f71e` sigmoid、`be89d8aba3`、`5efe83d1fc`、`c11f226316`、`e1fd3ca5b6`、`46a5176e7e`、`f93eeaa262`、`c247126f9a`、`622a781a8c`、`785c62fd1d`、`5a8d1e9077`、`fa210c321a`、`7134d4fa81`、`9fbe55e68`、`d9fbe55e68` 等）；GUI/CSS/翻译/文档（`e7de1cb11b` 历史标记分类、`b5a268e780` 渐变控件顺序、`665db14c57`、`9fa517f024`、`b8892b89d8`、各 `.po`）；打包/CI（`4d7b33f2bd` SDL3、`337d47b88e` ONNXRuntime NuGet）；`satcurvergb` 的 QAP 曝光（`d6fe2d74d6`，模块未转写）。

## A-32 去马赛克范围外的算法不阻塞 B5；拜耳可选算法立 B12a（2026-12-02，用户裁决 + 塔台核对）

用户问「去马赛克的其它算法只是 X-Trans 适配吗？不影响索尼 A7R5 就先进 B5，否则先补」。塔台按基线源码核对后的答复与落点：

- **不是只有 X-Trans**，但对 A7R5 的**默认路径零影响**，所以进 B5。逐类：
  1. **X-Trans 专用**（Markesteijn 1/3-pass、frequency domain chroma、Markesteijn 3-pass 的 dual、`demosaicing/xtrans.c`）：A7R5 是拜耳，上游 `commit_params` 自己会把「拜耳机上选了 X-Trans 算法」换回 RCD，我们照抄了（`mod.rs` 的 `bayer && xmethod`）。**不排**（第 0 期只保证 A7R5，A-27）。
  2. **拜耳可选算法**（PPG、VNG4、AMaZE、LMMSE、RCD-dual、AMaZE-dual）：A7R5 的下拉菜单里能选，但默认是 RCD；只有「用户在 dt 里显式选过」的图才碰到，碰到是 demosaic 模块类型化拒绝。**第一次真正读到用户旧历史的是 B12**，所以**新立 B12a 排在 B12 之前**（5 lane × 3 h 估算）。PPG 那一遍 RCD 路径里已经在跑，独立成方法只是接线，便宜。
  3. **捕获锐度**（`cs_enabled`，上游默认 `FALSE`）：拜耳功能，用户开过才碰到。并入 B12a。
  4. **四拜耳、单色 sRAW**：A7R5 没有，拒绝照旧。
- **核出一条不在原清单里、A7R5 默认会走的路**：缩略图管线里的**半尺寸近似去马赛克**。上游 `demosaic.c` 的 `_demosaic_full` 对 thumbnail 按 `_get_thumb_quality` 判定，看的是 `plugins/lighttable/thumbnail_hq_min_level`（基线默认 `720p`）——**比 720p 小的缩略图不走完整 RCD，走 `dt_iop_clip_and_zoom_demosaic_half_size_f`**；暗房预览、全尺寸、导出恒走完整 RCD（`_demosaic_full` 对它们返回 TRUE）。A7R5 在灯箱里默认会碰到它；我们的缩略图管线现在跑完整 RCD（`run_fast` 只认 Preview），能出图、更慢、和 dt 的缩略图不逐位。**归 B15**（已写进卡片风险项）：要么转写那条近似路，要么明确接受「比上游好但慢」并量代价。
- **顺手记两条上游细节**（B15/B12a 转写时用）：上游 `run_fast = dt_pipe_is_fast(pipe) || dt_pipe_is_preview(pipe)`，fast 是管线类型里的一个独立标志位（快速滚动时用），我们只认了 Preview；上游宽或高小于 16 像素的块会改用 VNG4，我们拒绝。
- **B5-0 已派**（2026-12-02）：用 `679d594f5d` 的源码在隔离目录自建一份 `darktable-cli`（Release、`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`、libomp），装到 `Lightamer-rust-spike/oracle/dt-679d594f5d/`，新锁文件 `Scripts/oracle-baseline.lock`（不动官方包的 `oracle.lock`），冒烟含确定性双跑——上游 RCD 之后那遍 PPG 有数据竞争，多线程两次可能不逐位，这个数正好给 B4 耗时门的（甲/乙）当证据。
- 计划正文同步：§0 表与 §3 标题、§5.3 检查点计数改为 21 波 / 81 lane；新增 B12a 卡片；B4 范围行、B15 风险行、抬头各加一句。

### A-32.1 B5-0 收口与更正 A-31.1 的机制（2026-12-02 上午，塔台收割；提交 `9a87b3cf`）

- **自建基线 darktable 已就位**：`679d594f5d` 的 `darktable-cli`，装在 `<spike>/oracle/dt-679d594f5d`，锁文件 `Scripts/oracle-baseline.lock`（官方包的 `oracle.lock` 不动）。Release、`USE_OPENCL=OFF`、`USE_LUA=OFF`、`USE_XCF=OFF`、系统 LibRaw 0.22.1（钉子上关 LibRaw 编不过；只管 CR3 / X3F 与 rawspeed 失败的回退，**A7R5 不受影响**）。塔台自己重跑了版本、两次冒烟、像素比对、偏好前后比对，数见 VERIFY 的 B5-0 收口节。
- **更正 A-31.1 的机制描述**（结论不变）：上游 `0b0c303c75` 除了删文件内的 pragma，还给 `demosaic`、`cacorrect` 两个 CMake 目标加了 `-fno-fast-math -ffp-contract=off`、给 `highlights` 加了 `-fno-fast-math`；**Release 的全局 `-ffast-math`（C 与 C++ 都有）从钉子到现在一直都在**。在钉子上没有任何按目标的例外。
- **两个对照的浮点身份不同，B5 起要分清**：对照架（模块级）是严格编译 + 片段里的 pragma；自建二进制（整链）的 Release 行是 `-O3 -ffast-math -fno-finite-math-only`，C 行另带 `_DARKTABLE_RELEASE`、C++ 行没有。模块级门继续以对照架为准；整链门以二进制为准并走容差门，**比像素不比文件**（PNG 的 iCCP 带当前时间）。
- **`_DARKTABLE_RELEASE` 只在 C 翻译单元** → `dt_fast_hypotf` 的快腿只在 C 文件里成立。已转写的五个模块里没人经它；**B10 的 ashift、B14 的蒙版用到它**，到时候对照架的片段要按 Release 的腿编（给来自 C 文件的片段定义 `_DARKTABLE_RELEASE`）。已写进 B10 卡。
- **对 B4 耗时门的新证据**：上游 Release 二进制在默认链、主样张上，**多线程与单线程逐字节相同，七次运行全同**。B4-1「上游多线程的输出随调度而变」的推断在这张图上没有表现出来。方案（乙）失去了对照上的理由；塔台改推荐（甲）（保留串行、门按实测定）。**裁决仍归用户。**
- **CLI 用法两条（给后面的任务书）**：16 位 PNG 用 `--core --conf plugins/imageio/format/png/bpp=16`；`--threads N` 是核心选项，**必须紧跟 `--core`**，放在 `--conf` 之后会打成用法并退出 1。

## A-33 B4 的耗时门定甲；换钉子尽早、卡在 B5-1 之后（2026-12-02，用户裁决）

- **耗时门：甲**（用户 2026-12-02）。RCD 之后那遍 PPG **保留串行**，代码零改动。理由有了实测支撑：上游 Release 二进制在默认链上多线程与单线程逐字节相同（A-32.1），我们的串行结果就是上游实际给出的结果；（乙）「按行带并行」不做。卡片上「A7R5 全分辨率 ≤ 120 ms」作废，**门 = 安静机器上复测的基线 × 1.25**；复测前以 423 ms（10 线程）/ 948 ms（单线程）为临时基线。超门 = 退化要查；低于基线不要求继续提速。复测排在机器没有别的重活的时候（B5-1 在飞时负载高，不测）。
- **换钉子时机：尽早，卡在 B5-1 收割之后、B5-2 派出之前**（UP2）。理由三条：
  1. **在飞的不动**：B5-1 正按 `679d594f5d` 转 colorin，在飞纪律是跑完；同一工作树、一次一个重活，UP2 不能与它并行。
  2. **存量越小越便宜**：现在是五个模块 + 对照架 90 个片段；每多收一波就多一波要追。B5-2（colorout / gamma / 整链门）直接从新钉子做，不产生新的存量。
  3. **换钉子后两个对照的身份趋同**：上游给 `demosaic` / `highlights` 按目标关了 fast-math，对照架片段去掉 pragma 之后两边都严格编，模块级门和整链门在去马赛克与高光上不再有身份分歧（别的 C 模块仍带全局 `-ffast-math`）。
- **钉哪个提交**：**UP2 开工那一刻的 `github/master`**（今天早上是 `0217b5f1d5`，2026-12-01 21:50），开工时亲核并写进 A-34。此后每天 09:00 的追踪报增量；**不再为追新推迟换钉子**——上游一直在动，钉的是一个时刻。
- **存量里要追的实质改动（已核，钉子 `679d594f5d` → `0217b5f1d5`）**：
  - `src/common/math.h`：`mixf` 加 `a==0 → x`、`a==1 → y` 早退并用 `fmaf`；`scharr_gradient` 从 `hypotf(gx,gy)` 改 `sqrt(gx*gx+gy*gy)`；`dt_fast_hypotf` 收成单腿 `sqrtf(x²+y²)`；新增 `dt_mitchell_weight`（只有 `spektra_sim.c` 用）。`darktable.h` 删 `DT_FMA` 宏。
  - `src/iop/demosaicing/rcd.c`、`capture.c`、`lmmse.c`：删文件内 fast-math pragma；CMake 给 `demosaic` 加 `-fno-fast-math -ffp-contract=off`。
  - `src/common/box_filters.cc`：删 fast-math pragma；`fast_guided_filter.h` 的 `MIN_FLOAT` 改字面量（值相同）。
  - `src/common/colorspaces_inline_conversions.h`：`dt_XYZ_to_Lab()` 在 SSE 上的精确路径（+19）。
  - **`src/iop/colorin.c` 与 `colorout.c` 各 2 行**（`50ad1e5142`）：LUT 插值 `lerp_lut` / `_lerp_lut` 从 `l1 * (1.0f - f) + l2 * f` 改成 `mixf(l1, l2, f)`。**这是 B5-1 正在转的模块**——它的产物换钉后要补这两行并重跑门。
  - `src/iop/hlreconstruct/laplacian.c`、`pixelpipe_hb.c`、`tiling.c`：OpenCL 与日志，不跟。
  - rawspeed 子模块 `0c16fee77` → `b94b92bf6`（17 个相机数据提交，Hasselblad / Canon 老机型；A7R5 与 Z8 不在其中）。
  - **参数版本号一个都没动**（colorin / colorout / gamma / temperature / highlights / demosaic / rawprepare / hotpixels 都没有 `.version` 改动）。
- **UP2 的范围（任务书在 B5-1 收割后写）**：对照架全部片段按新钉重抽并逐个比对（多数只是行号与 blob 变，内容变的是 `demosaic_math` / `rcddefs` / `rcd` / `highlights_segmath` / `highlights_boxmean_tpl` / `highlights_bilinear` 与 colorin 的片段）；Rust 侧四处像素改动（`rcd.rs` 的 `mixf`、`segments.rs` 的 `scharr`、colorin 的两处 `lerp_lut`、以及对照架去掉 pragma 后若有不再逐位的地方）；`external/rawspeed` 升到新钉的 gitlink 并重跑解码门；自建二进制按新钉重建并换锁；六个模块的门全部重跑；文档与许可审计同步。估一到两条 lane。
- **这条不收回 A-29 的规矩**（「什么时候再换钉子由用户定」）：用户这次定的就是时机——B5-1 之后，以后再换仍由用户定。

## A-34 B5-1 结束后暂停（2026-12-02，用户指令）

- 用户令「B5-1 结束后暂停」。**在飞的 B5-1（colorin）跑完为止**；塔台收割核验之后**不派 UP2（换钉子）、不派 B5-2、不派任何新 lane**，直到用户示意继续。A-33 定的「B5-1 之后立刻换钉子」**顺延到恢复之后**，钉的是恢复那一刻的 `github/master`（不是今天早上的 `0217b5f1d5`）。
- `.work/config.toml [gsd] paused` 已置 `true`（守卫脚本不读这个字段，不影响在飞 lane）；它只表达「不派新 lane」，B5-1 自己的收尾（自审、全套重跑、提交、推送）照常做完。
- 恢复 = 用户示意；届时先改回 `false`，再按 A-33 派 UP2。

## A-35 恢复推进与 UP2 正式钉点（2026-12-02，用户指令「恢复任务，继续推进」）

- **恢复执行**：`.work/config.toml [gsd] paused` 改回 `false`，按 A-33 启动 **UP2 换钉子**，完成后接 **B5-2**（colorout + gamma + 整链门）。
- **UP2 正式钉点**（开工时刻 fetch `refs/dt-master` 的 `github/master` 亲核）：
  - **darktable**：`0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`（短 `0217b5f1d5`，2026-12-01 21:50:03 +0100，`Merge pull request #23322 from jenshannoschwalm/fix_tiling_issues`，距 `679d594f5d` 领先 112 提交）。
  - **rawspeed 子模块**：`b94b92bf65996b7364b1f62950578fefea1fd299`（短 `b94b92bf6`，+17 提交：`data/cameras.xml` Hasselblad/Canon 老机型数据、`data/cameras.xsd`、`ArwDecoder.cpp` 4 行〔支持 Hasselblad 入口 + `decodeSRF` 改 `getSubView` 边界检查〕；A7R5 零语义变化、`ColorFilterArray.cpp` 零改动）。
  - **顺序表**：`src/common/iop_order.c` 零改动，顺序夹具 `dt-order-679d594f5d.json` 内容及 97 桩不动（不无谓改名）。
- **精读 diff 补出的三处 A-33 漏项**（全纳入 UP2-a）：
  1. `src/iop/hlreconstruct/laplacian.c:197`（CPU 路径 `_remosaic_and_replace`）从 `opacity * rebuilt + (1 - opacity) * input` 改为 `mixf(input, rebuilt, opacity)`——此前误以为 `laplacian.c` 仅 OpenCL 改动。Rust `highlights/laplacian.rs:934` 同步改 `mixf`。
  2. `src/common/iop_profile.h:338`（`extrapolate_lut`）改用 `mixf(l1, l2, f)`，且 `src/common/iop_profile.c` 删除 GCC `fp-contract=fast` optimize pragma。Rust `lightamer-color/src/profile.rs:412`（colorin 复用它，一改即同时对齐 `colorin.c` 两处 `lerp_lut`/`_lerp_lut` 与 `iop_profile.h`）同步改 `mixf`，对照架去掉该 pragma。
  3. `src/iop/CMakeLists.txt` 给**五个**目标加了严格浮点选项（`colorin`/`demosaic`/`cacorrect`/`channelmixerrgb` `-fno-fast-math -ffp-contract=off`，`highlights` `-fno-fast-math`）——换钉后不仅 demosaic 与 highlights，连 **colorin** 在自建 Release 二进制与对照架上的浮点身份也收敛。
- **UP2 拆两条串行 lane**：
  1. **UP2-a**（代码 + 对照架 + rawspeed）：`crates/lightamer-oracle/` 全部片段重抽到 `0217b5f1d5`（14 个上游 blob 变更，补 `mixf` 对 highlights/colorin/iop_profile 的可见性、去 `DT_FMA`、去 fast-math/optimize pragma）+ `external/rawspeed` 升 `b94b92bf6` 并强制重编 `lightamer-decode`（`cameras.xml` 重拷）+ Rust 四处像素改动（`rcd.rs::mixf` 早退、`highlights/segments.rs::scharr_gradient` 改 `sqrt((gx*gx+gy*gy) as f64) as f32`、`highlights/laplacian.rs::remosaic_and_replace` 改 `mixf`、`lightamer-color/src/profile.rs::extrapolate_lut` 改 `mixf`，以及去 pragma 后若有不再逐位处）+ 全套六模块对照门/六模块链门/解码门/演示重跑 + 锚点与许可审计同步。
  2. **UP2-b**（自建新钉二进制）：用 `0217b5f1d5` 源码（rawspeed 复用 UP2-a 已升好的 `external/rawspeed`）在隔离目录自建 `darktable-cli` 装到 `Lightamer-rust-spike/oracle/dt-0217b5f1d5/`，换 `Scripts/oracle-baseline.lock`，跑默认出图 + 确定性双跑冒烟，同步 `docs/ORACLE-BASELINE.md` 与 `docs/LICENSE-AUDIT.md`，验证无误后清理旧 `dt-679d594f5d` 目录防混淆。
- **仍留到 B5-2 之前由用户或塔台定夺的三件小缺口**（来自 B5-1）：`filename`/`filename_work` 进描述表（设置模型缺 text 类型，B12 前必补）；嵌入 ICC 字节通道（`ImageInfo` 为 `Copy`）；DNG 路是否独立解析 EXIF `ColorMatrix2`。不阻塞 UP2。

## A-36 B7 收口后的三项裁决：计时门暂挂、预算脚本计时口径、B8 开工（2026-12-04，用户裁决「裁决项按推荐，现在开始 B8」）

- **B7 的 300 ms 计时门暂挂，不定门**：卡片「61MP 单模块 ≤ 300 ms」未达（`cacorrect` 61 MP 默认档两轮独立测量 487–498 ms；`cacorrectrgb` 默认档因 swap 越线未量，半幅外推约 890 ms 属估算），全部读数产生于 swap 已用 7–10 GB、负载 2–3.5 的机器状态，不可靠（`waves/VERIFY.md` B7-3 节）。**先在安静机器上复量两模块默认档（含 `cacorrectrgb` `radius` 50），复量后再由用户定门**（放宽 / 接受 / 立优化项）。复量前不立优化项、不改算法；`cacorrect` 单线程比上游慢约 29% 一并留给复量后判。
- **预算脚本 `Scripts/rust-budget.sh` 的计时门改成「机器不安静时只报不拦」**：`ui rebuild ≤ 180 s` 与 `check lightamer-iop-color ≤ 40 s` 两门在测量前先判机器状态——不安静（沿用 B7-2 起写进任务书的判定：swap 已用 > 2 GB 或 1 分钟负载 > 2）时照常测量、打印并标 `UNRELIABLE (advisory)`，不计入整体退出码；安静时维持硬门；提供显式覆盖。体积门（`target/ ≤ 20 GB`）不变。依据 = 同一条门在 B7 三批代码上五次读数 94 / 140 / 157 / 188 / 457 s，B7-1 与 B7-3 收割时各误报一次。**由 B8-0 lane 落地**（塔台不写代码）。
- **B8 曝光与镜头开工**：lensfun 作为**外部库**接入，**先过依赖表**——`docs/LICENSE-AUDIT.md` 追加采用记录（代码许可按钉子原文取证、数据许可单独登记、链接方式与义务、版本钉点、纯 Rust 替换评估结论），`NOTICE` 同步；对齐「C 的边界」裁决（产品功能代码纯 Rust，C/C++ 只以外部库与测试用对照架的形式存在）。B8 整波收口后照每波停等规则停下。
- **钉点事实（塔台 2026-12-04 预检，lane 以实物复核为准）**：
  - 上游在 `0217b5f1d5` **不自带 lensfun**（`cmake/modules/FindLensFun.cmake` 走系统库，无版本要求）；自建对照二进制 `dt-0217b5f1d5` 链的是 Homebrew lensfun **0.3.4**（`/opt/homebrew/opt/lensfun/lib/liblensfun.1.dylib`，formula 源 `…/archive/refs/tags/v0.3.4.tar.gz`），数据库在 `/opt/homebrew/opt/lensfun/share/lensfun/version_1/`（56 个文件，约 4.2 MB）。→ 代码钉 **`v0.3.4`**；数据要核清 Homebrew 那份的来源并与我方钉的快照比对；自建库与 Homebrew 那份是否逐位相同要实测。
  - `LICENSE-AUDIT.md` §6 已预登记 lensfun（代码 LGPL-3.0〔按 only 口径执行〕、数据库 CC-BY-SA-3.0、无纯 Rust 替代候选；替换评估留待本波）。Homebrew 元数据写数据库是 CC-BY-3.0，与 §6 的 CC-BY-SA-3.0 不一致——以钉子原文为准，在新节更正，不改 §6 原文。
- **B8 的范围更正（卡片对不上钉子，以源码为准）**：
  1. lens 模块在钉子上是 **`src/iop/lens.cc`（C++，5209 行，参数版本 10）**，不是卡片写的 `lens.c`；标志位 `ALLOW_TILING | TILING_FULL_ROI | UNSAFE_COPY`。非界面逻辑约两千行，分两条 lane（对照架与库座位 → 模块转写、门、演示）。
  2. 模块有三条路：Lensfun 数据库（默认）、内嵌元数据（v1 / v2）、仅手动暗角。**内嵌元数据这条路本波不做**：它的数据来自厂商注释里的校正数组（Sony `exif.cc:1743`、Fuji `:1767`）与 DNG opcode（`dng_opcode.c`），解码 crate（rawspeed）现在不提供，`ImageInfo` 也没有通道——登记为缺口，单独再议。
  3. 卡片「曝光三模式」在钉子上是「手动 / 自动（去闪烁）」两种模式加黑电平、去闪烁百分位与目标、两个补偿开关，照源码转写。
  4. 卡片写的 `release-5.7.0` 输入已被 A-35 取代，源码与对照架一律钉 `0217b5f1d5`。
- **B8 要先补的两块地基（卡片没写，预检发现；设计先行，单独一条 lane）**：
  1. **按图默认值与默认启用**：上游 `exposure` 的 `reload_defaults`（`exposure.c:346`）对 RAW 首个实例默认 `exposure = 0.7 + DNG 基线曝光`、`black = −0.000244`、补偿开关默认开；`init_presets`（`:310`）在场景 referred 工作流下自动应用「scene-referred default」预设（`FOR_RAW`）。`lens` 的默认参数取自照片的相机 / 镜头 / 焦距 / 光圈 / 对焦距离 / 裁剪系数（`lens.cc:3813`）。我们的框架**没有 `reload_defaults` 这类按图默认值钩子**（`CORE-DESIGN.md §1` 把它列为「可选」，一直没落），`develop.reset` 后实例数为 0、渲染走隐式链。
  2. **图像光学事实进 `commit`**：`lens` 要读 `exif_maker` / `exif_model` / `exif_lens` / `exif_focal_length` / `exif_aperture` / `exif_focus_distance` / `exif_crop`；解码 crate 手里有这些（`lightamer-decode` 的 `make` / `model` / `lens_model` / `focal_length` / `aperture`），但 `commit` 看到的 `ImageInfo` 是 `Copy`、注释写明「字符串事实推迟到后续波」。
  另：`lens` 带 `TILING_FULL_ROI`，管线的这一支自 B6-1 立位以来一直没有实现（B7-1 挂账），随 lens 模块那条 lane 落地。
- **B8 拆分**：B8-0（lensfun 依赖门、钉版、库座位、与 Homebrew 那份逐位比对；顺带预算脚本口径）→ B8-1（地基：按图默认值与默认启用、光学事实）→ B8-2（`exposure`）→ B8-3（`lens` 对照架与 C++ 片段）→ B8-4（`lens` 模块、`TILING_FULL_ROI`、门、演示）。串行，一次只有一个重活。
- **B8-0 收割复核后的塔台裁决（2026-12-04；提交 `243a6ebe` / `11132626` / `2d8ec1ac`；以下各项待用户过目，用户可翻）**：
  1. **对照数据口径**：钉子不变——lensfun 代码 `101c745e`（`v0.3.4`）加它自带的 `data/db`（56 文件，与 Homebrew 所装数据逐字节相同，塔台复核）。新查明的事实：基线对照二进制 `dt-0217b5f1d5` 在本机默认读的**不是**这份数据，而是 glib 用户数据目录下的更新快照（2026-07，比钉子多一个文件、41 个文件内容不同）——`lfDatabase::Load()` 按 `timestamp.txt` 在「库自带 / 系统更新 / 用户更新」三处取最新，而现有对照启动方式（`develop_gate.rs`）只隔离了 config / cache / tmp，没隔离它。规则：凡启动基线对照二进制且链上含 `lens` 的门，一律设 `XDG_DATA_HOME=<空临时目录>`，让它回落到与钉子相同的 Homebrew 自带数据；前置检查进常跑测试（Homebrew 自带数据须与钉子清单逐文件相等，不等即红）。产品分发用哪一份数据快照（更新的快照覆盖更多镜头）留到分发波 B16，由用户裁决。官方包对照（5.6.2）用隔离 HOME 与包内自带数据，不受影响。
  2. **浮点旗标**：自建 lensfun 改用编译器默认旗标。理由：对照二进制链的 Homebrew 库是默认旗标编的，B8-0 探针实测默认旗标重编四面逐位相同，而任务书原定的 `-ffp-contract=off` 在几何面有差（108/8704 点，最大 2.4e-4 像素），会让镜头几何门永远带容差。原定旗标是塔台的过度规定，也与 rawspeed 座位（不带浮点旗标）不一致。代价如实登记：数值可能随编译器版本的乘加融合选择而变（本仓库不做可复现构建）。
  3. **结构体字段读取**：`lens.cc` 直读 `lfCamera.CropFactor`、`lfLens.Type` 等成员，而 lensfun 的 C API 没有取值函数。裁决 = Rust 侧手写 `#[repr(C)]` 只读镜像（是 Rust 的 FFI 声明，不是 C 源码；不引 bindgen，零新依赖），带两道守卫：表头成员顺序比对测试、已知值数据测试。头文件已核：三个公开结构在 C++ 段只有成员函数声明、无数据成员。
  4. **P4 追认**：B8-0 lane 为回答「对照二进制读的是哪份数据」读了用户更新目录里两个 `timestamp.txt` 的整数值，在任务书字面许可之外（任务书给的两个候选目录本身是错的）；内容是 lensfun 公共数据库的时间戳，无个人信息。追认，登记在案。
  5. **`.gitmodules` 的 lensfun 分支名**：写的是 `master`，但钉点在 `release_0.3.x` 上（master 已分叉），更正。
  6. **落地方式**：以上 2、3、5 与第 1 条的前置检查由短 lane B8-0b 落地；之后按原拆分 B8-1 → B8-2 → B8-3 → B8-4。
  7. **lensfun 采用记录待用户过目**：`docs/LICENSE-AUDIT.md` §29（代码 LGPL-3.0-only、数据 CC-BY-SA-3.0、LGPLv3 §4 Combined Works 合规路径、纯 Rust 候选评估结论 = 本波保留 C 库）；塔台在 issue #32 代记。

## A-37 B9 拆四条、B1 回环验收退役、`highlights` 窗口输出缺口（2026-12-05，用户口令「开工」后的塔台技术取舍；待用户过目，可翻）

- **B9 的拆分更正**：卡片写的「3 lane × 2 h」改成四条串行 lane，外加一条修复轮。**B9-0** 链语义（尺寸行当数据、底缓冲由管线裁、钩子带尺寸行上下文；已落地 `c6bb2cc2`）→ **B9-0b** 修复轮（`highlights` 的窗口输出，见下）→ **B9-1** `flip` + `crop` 转写与对照架门 → **B9-2** 接线（引擎取最终画幅、对基线二进制的整链门与 ROI 日志门、裁剪比例演示）→ **B9-3** 原片默认态。B9-0 与 B9-3 卡片上都没有：前者出自 B8 收口时登记的缺口 A，后者出自缺口 D（用户裁决归到 B9）。
- **退役 B1 的回环验收**：`PLAN.md:305` 与 `PLAN-B.md:202` 的「roi 链 8 例（含 crop/scale 的 round-trip）」所验收的 `backward_check` 已随 B9-0 删除。理由：上游的尺寸行是数据不是断言——`modify_roi_out` 全文件只有一处调用（`pixelpipe_hb.c:4078`），`modify_roi_in` 只有一处（`:2575`），两趟之间没有任何比较；把它当等式断言用，真校正的 `lens` 和以后的 `crop` / `ashift` 都会被拒。B1 的 roi 前推测试本身保留。替代的门：对照架里逐字抽 `dt_dev_pixelpipe_get_dimensions`，拿 `flip` / `crop` / `finalscale` 的尺寸行对 `chain::dimensions`（B9-1 落地）。
- **B9-1 增补一项（卡片没有）**：`finalscale` 的尺寸读点改到尺寸行。上游读 `piece->buf_in`（`finalscale.c:125-149`），`finalscale` 排在 `crop` 之后；B9-3 之后竖拍照片默认带 `flip`，缩略图与预览（scale < 1）会立刻踩到。`highlights` / `cacorrect` / `lens` 排在 `flip` / `crop` 之前，保持提交期封存的尺寸并注释写明，等预裁剪缺口（B）一起换。
- **新登记的缺口（B9-0 收割时实测抓到）**：`highlights` 的 opposed / segments 两条腿没有转写「整幅输入、窗口输出」——上游 `process` 整幅处理后只写 `roi_out` 窗口（`opposed.c:433-452`、`segbased.c:716-747`），我方断言了等形。B9-0 之前这条路径不可达，所以 B5 的门没照到。归 **B9-0b**，验收 = 模块级「窗口跑 = 整幅跑的对应窗口，逐位」加 `lens_gate` 单链两遍。
- **crop 的机内画幅自动启用不做**：重申 `PLAN-B.md` B9 第 9 条（归 C-0）。
- **clip&zoom 不在初版**：链首 `scale != 1.0` 是类型化拒绝。它不在 A–G 七项里；B9-2 接线时确认引擎不会产生这种链首。
- **B8 收口挂账第 7 条结清**：`Pipe::render_unchecked` 与 `last_state` 作为开发工具用的公开面已删除。

## A-38 B9 收口：几何链的流式路不做、`finalscale` 缩放等价性归 B15、设置获胜不镜像上游纠偏（2026-12-06，塔台技术取舍；待用户过目，可翻）

- **B9 实际走了五条 lane**：B9-0 → B9-0b（修复轮）→ B9-1 → B9-2 → B9-3，各自的自洽提交与塔台重跑读数见 `waves/VERIFY.md` 的 B9-0 至 B9-3 五节。计划书 B9 的三条验收与实况：下游看到的 ROI 与 dt 同（B9-2 的 ROI 日志门——基线 `-d pipe` 的行对 `forward()` 逐节点五字段相等，22 MP 五个变体）；对基线二进制的整链门（B9-2 的 22 MP 五变体门两遍、100 MP `lens_gate` 两遍；61 MP 的 flip / crop 门与引擎门的状态以台账为准）；裁剪演示（`crop-demo` 四个出图尺寸断言）。
- **两份真模块链门搬家**（B9-2 落地 `af81efe0`）：B9-1 把它们放在管线 crate 的 `tests/` 里、按序号查表取模块 id，`check-no-iop-names` 的字面过了、用意被绕开。门收下，搬家后的版本模块名用字面量；`Cargo.lock` 只多一行工作区内的对照架 dev-dependency。
- **引擎渲染带几何腿的照片补门**：B9-2 的 61 MP 门走的是 `develop-probe`，引擎路原本没有门。归 B9-3 的 `default_gate.rs`（「引擎几何对探针」）。
- **裁剪比例演示的口径收窄**：上游定比例盒的 `_commit_box` 是界面代码、不在转写范围，`ratio_n / ratio_d` 在管线里只喂导出对齐。演示因此是四个显式盒（含一个对齐修剪的变体），不是「给比例出盒」。
- **几何链的流式路不做**（不影响 A7R5：初版不做、往后拖）：流式入口对 `flip` 的非转置方向在偶数帧上放行，对转置方向和 `crop` 一律类型化拒绝——契约维持「拒绝透传、不静默回落」，拒绝信息带帧尺寸与整帧上限。路由仍按输入尺寸，大入小出的 `crop` 链输出再小也会被送进流式然后被拒；只有超过整帧上限的帧才走这条路，A7R5 走整帧。链首恒为输入整帧、scale 1.0（`base` 恒经 `final_roi_for`），A-37 里「引擎不会产生 clip&zoom 式链首」已由 B9-2 核实。
- **`finalscale` 默认关的偏离**（B9-3 默认态表）：上游 `finalscale` 默认开、在提交期按管线种类门控；我方管线用 `final_out` 原生定尺寸，未缩放渲染下恒等有据（22 MP 五变体门全尺寸通过）。**缩放渲染（缩略图 / 预览）的等价性没有证据**——定为 **B15 缩略图波的前置门**：缩略图对基线之前先立「缩放出图对基线」的门，过了才算缩略图路径成立；B18 视口同依赖。
- **设置获胜，不镜像上游纠偏**：上游 `_dev_pixelpipe_synch` 在 RAW 上把历史里关掉的 demosaic / rawprepare 强制开回去，提交期还有 gamma 的导出窗、finalscale、overexposed 的门控。我方一律以设置为准、用户关掉的不复活。这三个模块在界面上关不掉或不可见，只有程序化 / XMP 设置能造出分歧；登记为已知偏离，不改。
- **`image_defaults` 保持 `bool`**：钩子文档里记的「三态」债不还——「无意见」与「默认关」在引擎里行为相同（都不补默认实例），不为没有行为差的区分加类型。签名加 `kind`（`gamma` 的回答随渲染种类变）。
- **样张事实更正**（塔台此前记错）：`7RM5-LosslessCompressedLarge.ARW`（ILCE-7RM5）与 `ColorChecker.ARW`（ILCE-7RM4，不是 A7R5）解码后都是 9568×6376，不是 9504×6336；后者方向 EXIF 8，是五张样张里唯一方向非零的。

## A-39 用户放行 B9 的塔台裁决；`target/` 回收做成仓库脚本；B10 开工（2026-12-06，用户裁决）

- **A-37、A-38 原样放行**：B9 拆分与修复轮、B1 回环验收退役、`finalscale` 读点、`highlights` 窗口缺口、两份真模块门搬家、引擎几何门归 B9-3、裁剪比例演示收窄、几何链不做流式路、`finalscale` 缩放等价性归 B15 前置门、设置获胜不镜像上游纠偏、`image_defaults` 保持 `bool`——全部生效，不再标「待用户过目」。
- **`target/` 回收做成仓库脚本**（用户在「做成脚本」与「并进预算检查」之间选了前者）：短 lane 落地 `Scripts/` 下的回收脚本，排在 B10 第一条 lane 之前。依据 = B9 收口时塔台手工清的那一次（`waves/VERIFY.md` 的 B9 收口节与追记）。
- **B10 透视（`ashift`）开工**：按卡片走（手动路径 + 单应矩阵；求解器与交互取点不做）；61 MP 九门的读数作为 B10 之前的几何基线。

## A-40 B14-1 / B14-2 / B14-3 与计划卡的出入；UI 层开工前停下（2026-12-10，用户裁决 + 塔台核对；标「塔台取舍」的各条可翻）

- **用户裁决：开做 UI 层之前停下**（19:46，原话「现在做到 UI 层了吗？我决定在开做 UI 层之前停下。之前计划用 GPUI 做，现在想换 Rune。」）：核心照做，做完 B16 停、B17（界面）不开。界面的框架从 GPUI 改为 Rune；仓库地址由用户给出，选型侦察届时重做，B17–B19 的卡片重排。
- **B14-1c 的组合算子是七个，不是五个**（塔台核对）：钉版 `group.c` 的 flexi 组折叠一共七个算子，对应我方 `MaskOperator` 的 `Maximum` / `Screen` / `Minimum` / `Product` / `Sum` / `Difference` / `Exclusion`，B14-1c 全做（1c-a 已落）。
- **B14-2 的模式表是 37 个名字、其余 25 个，不是 36 / 24**（塔台核对，经 `git show 0217b5f1d5:` 读）：钉版 `src/develop/blend_gui.c:60-143` 的表逐行数出来 37 行（33 个现行的 + 4 个标 deprecated 的）；我方本波做其中 12 个，表内其余 25 个不在本波范围。
- **B14-2 实际拆成三条 lane**（计划估两条；塔台取舍）：2a = 十二个模式的运算本体 + 对照架片段 + 逐位门；2b = 编解码与接线（引擎参数、探针、XMP、面板），不渲染；2c = 三道 22 MP 整链门 + 演示。
- **B14-3 的「降采样预览腿」移出本波**（塔台取舍，20:25 已报用户）：管线没有降采样渲染这条路（`RenderRequest` 只有整幅全分辨率的输入），「降采样预览与全分辨率观感一致」的容差门没有东西可跑。按 A-38，缩放渲染的等价性本来就是 B15 缩略图波的前置门——蒙版的链级容差门并进那道前置门，届时连缩放管线一起立。蒙版规格级的缩放逐位门已经在（圆 / 渐变 / 椭圆 / 路径在 0.25 / 0.5、圆与椭圆另有 0.7 上对对照架逐位），B14-3 不另加。
- **B14-3 的「ROI 接线」实际是蒙版坐标变换链**（塔台核对）：带蒙版的节点前面有 `flip` / `crop` / `ashift` / `lens`（开了校正）时，现在两道守卫直接拒（`ChainError::MaskGeometry` 与 `apply_blend` 的整幅守卫）。B14-3a 的大头 = 撤这两道守卫、按上游 `_dev_distort_transform_locked` 的次序在管线侧实现蒙版坐标变换链，配四道 22 MP 门。缓存键一项在 B14-1a / 1b 已基本到位（管线键一级与 `MaskSpec::hash64` 一级的「改之必变」负测都在），3a 只补路径坐标、成员不透明度与反转、组设置三类的管线键负测，模式由 B14-2a 加。分块接缝：带蒙版的节点在拼装之后整幅混合一次（与上游同构，不是逐块混），3a 补 22 MP 上强制分块的差图读数。
- **B14-3 的 latest-wins 一项在机制层已成立**（塔台核对）：引擎的代际机制（新请求顶掉在飞的、旧投递到达时丢弃）与蒙版无关，而且已有测试；3b 只补一条带蒙版参数的用例。流式：节点自带的均匀混合可以逐片原地做（输入面还在），画出来的蒙版继续类型化拒绝——上游的蒙版也是在整个 ROI 上一次光栅化。

## A-41 AI 蒙版整个移出计划；人像修饰另立 issue（2026-12-11，用户裁决，当天两次、后一次为准）

- **AI 蒙版不在计划里了**（后一次裁决，原话「算了，先把 AI 蒙版功能从计划中去除。将来人像功能中的面部蒙版我已经在其它项目中有眉目了，等落地后我会引入的。」）：计划卡 B14A 取消，连同原定先做的只读调研；不排 AI 蒙版波。`#38` 只跟基础包（画出的形状、经典的组合算子、混合模式、接线），B14 不变。前一次裁决（「只做官方 darktable 中已有的」）作废；按它读钉版得到的数（两个蒙版模型、对象 / 栅格两类形式、Lua 接口）留在 `#38` 的评论里备查。
- **人像修饰延后，另立 `#40`**：原计划卡 PORTRAIT（A-25）不进 B 阶段的队列；将来做的时候以用户另一个项目里定型的实现为准。人像要的面部蒙版也从那个项目来，本仓不先做。`#35` / `#36` / `#37`（磨皮、皮肤蒙版、重塑）是等同一个项目的占位。
- **随卡悬空的连带项**（塔台核对；随卡挂起，不另清理）：B14A 原定登记的命令 `mask.generate`、T-B5 里 B14A 的两条性能门（AI 单类生成 ≤ 3 s/张、AI 点选响应 ≤ 2 s/点）、依赖清单里的 `ort` 与 `lightamer-ai`。计划正文和表里提到 B14A / PORTRAIT 的行保留原文，只加状态注记；计数以台账 `#23` 为准。
- **台账**：`#23` 的 B 阶段行改为 20 波 / 90 lane，A + B 合计 108 lane / 约 295 小时。
- **队列**：B14（波后停下汇报）→ `#39` 方案 A → `lightamer-blend` 上 rayon → 仓内 PRNG 差分 → B15 → B16 → UI 层之前停（A-40）。

## A-42 追平上游：UP3 换钉到 `932be3daa`（2026-12-14，用户令「上游待追的各项，追平」）

- **用户令**：对 12-14 09:00 追踪报告里的待追各项追平——`flip.c` 缩放镜像重写、三处末位数值改动、`lens.cc` 逐像素调用、rawspeed 指针移动。做法照 A-33 / A-35：追平作为一波，重抽片段、更新对照架、转写差异、重跑对照门。跟踪 issue = **#51**。
- **UP3 正式钉点**（塔台 2026-12-14 午后取回 `refs/dt-master` 的 `github/master` 亲核；与当天 09:00 追踪读到的同一个提交）：
  - **darktable**：`932be3daa01f0d1bb765bcf2bb868acfcb995fb7`（短 `932be3daa`，2026-12-13 23:03:11 +0100，`src/tests/integration: Update sub-module.`，`git describe` = `nightly-45-g932be3daa`；距 `0217b5f1d5` 领先 168 个提交，非合并 139；没有新的发布标签，仍是 5.7.0 / 5.6.2）。
  - **rawspeed 子模块**：`0247e2382cabbb3bb3f74b482e208e027a6c41b8`（短 `0247e2382`，2026-12-09，在 rawspeed 的 `develop` 分支上；距 `b94b92bf6` 22 个提交：`cameras.xml` 加 Sony ILX-LR1、Fujifilm X-T6 占位、Nikon Z70 占位、Leica Q3 43 Monochrom 归一化；`RafDecoder` 拒绝不合预期的 FUJI_BLACKLEVEL 计数、`Rw2Decoder` 校验 Panasonic V8 条带数、`Cr2sRawInterpolator` 拒绝 4:2:0 sRaw 版本 0、`JpegDecompressor` 拒绝溢出缓冲的尺寸、`DeflateDecompressor` 不再截断 tile 缓冲长度；其余是基准测试与 CI）。两个 rawspeed 片段（`ColorFilterArray.cpp:143-170`、`src/imageio/imageio_rawspeed.cc:144-152`）零改动。
  - **顺序表**：`src/common/iop_order.c` 零改动，顺序夹具 `dt-order-679d594f5d.json` 不动；`src/iop/CMakeLists.txt` 零改动，按目标的严格浮点旗标不变。
- **塔台预检读数**（只读；对照 = `git diff -U0 0217b5f1d5 932be3daa` 对 MANIFEST 的 94 个上游路径）：
  - 23 个已转写的上游路径变了。片段清单 470 行里 **113 行**的行号要挪（`math.h` 的在 +11、`darktable.h` +16、`develop.c` +112、`colorspaces_inline_conversions.h` −114、`lens.cc` +3 等），**18 行**的文本变了。
  - 18 行里**改到 Rust 的 8 行**：`flip.c` 五个片段（`flip_corners` 上游已删、`flip_backtransform` / `flip_distort` / `flip_roi_in` / `flip_process` 重写）、`dt_XYZ_to_Lab`（`colorspaces_apply.inc`：`(kappa * x + 16.0f) / 116.0f` → `* (1.0f / 116.0f)`）、RGB 均值（`rgb_norms.inc`：`/ 3.0f` → `mean3f`，即 `sum3f * DT_ONE_THIRD`，`DT_ONE_THIRD = 0x1.555556p-2f`）、`lens` 网格求值（`lens_grid.inc`：`ApplySubpixelGeometryDistortion(x, y, n, 1, out)` 改成逐像素 `for k … (x + k, y, 1, 1, out + 6 * k)`）。
  - **只在对照架里的真变化 1 行**：`dt_Lab_2_LCH` 的 `hypotf` → `dt_fast_hypotf`（`blendif_lab_to_lch.inc`）；Rust 这边没有转写它。
  - **文本漂移、CPU 数值不变的 9 行**：`sum3f` 三处（`colorin_process.inc`、`colorspaces_xy.inc` 两处，`sum3f` 就是 `a[0] + a[1] + a[2]`）、`dt_fast_hypotf` 同式改写（`highlights_bspline.inc:51`、`mask_path_pts_border.inc:1542/1555`、`mask_path_falloff_roi.inc:5438-5439`）、`vector_sin.inc` 的十六进制字面量（逐位同）、`vector_ops.inc` 去 SSE 分支（只有 NaN 有差）、`demosaic_tiling.inc`（只挂 `gpu`）、`iopprofile_outpipe.inc`（新函数插在片段前，正文没动）。
  - 树里指向这 23 个路径的源码与文档引用 **183 处**要挪或要改（23 处指着被改动的行）。`flip` 相关的留给 UP3-3。
  - **不跟**（没转写到的）：`temperature.c` 的 `flags()` 换成 `IOP_FLAGS_INPUT_SPECIFIC_COPY`（白平衡只在输入数据相同的图之间随历史复制；引擎还没有历史复制粘贴，做那块时带上）；`capture.c` 锐化段的 `a975ff1fc`；界面与 OpenCL。
- **UP3 拆三条串行 lane**（与 UP2 的次序相反：先建二进制——之后每条 lane 跑门时对的就是新二进制，上游要是编不过也最早知道）：
  1. **UP3-1**（自建对照二进制）：用 `932be3daa` 源码、rawspeed `0247e2382` 在隔离目录自建 `darktable-cli`，装到 `<spike>/oracle/dt-932be3daa/`，换 `Scripts/oracle-baseline.lock`，冒烟 + 确定性双跑 + 新旧钉默认链像素差。**旧目录 `dt-0217b5f1d5` 先留**，等 #45（LENS-T）在新旧两份上各量一遍再删。
  2. **UP3-2**（对照架 + rawspeed + 数值）：清单全部行换到新钉（`flip` 的五个片段先挂 `pending=UP3-3`）、锚点同步、`external/rawspeed` 升到 `0247e2382` 并强制重编 `lightamer-decode`、`dt_XYZ_to_Lab` / RGB 均值 / `lens` 网格求值三处 Rust 跟着改。
  3. **UP3-3**（`flip` 重写的转写）：五个片段清掉 pending，`flip/mod.rs` 按新上游重写 `modify_roi_in` / `process` / `distort_transform` / `distort_backtransform`，对照架加新门的测试。
- **换钉期间的门**：UP3-1 换锁之后、UP3-2 / UP3-3 落地之前，对基线二进制的门会红（我方还停在旧钉的行为上）；UP3-2 之后剩的红应当只有「带翻转的蒙版」一族，UP3-3 之后由塔台跑全量（全套、静态门含 `--pincheck`、27 道门扫描、远程链）。
- **收尾由塔台做**：参考克隆的 HEAD 挪到新钉、09:00 追踪 automation 的钉同步、`PLAN-B.md` 里的基线说法、账本与 issue。


