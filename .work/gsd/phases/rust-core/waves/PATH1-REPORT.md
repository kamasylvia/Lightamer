# PATH-1 — 跟踪文件本机绝对路径清扫（REPORT）

## 0 摘要

- 范围 = `git ls-files` 的**跟踪文本文件**；判据 = AGENTS.md Conventions「跟踪文件里不写本机绝对路径」（2026-12-14 用户裁决）与任务书 §1.1。
- 结果：清扫前 560 个跟踪文本文件命中（精盘点，例外文件另计 1）；清扫后 **0**。检查门 `Scripts/check-local-paths.sh` 在 HEAD 上 exit 0，末行 `check-local-paths: 0 hit(s) in 0 file(s)`。
- 提交：5 个（检查门 1 + 清扫 4）；报告与自审日志另行提交（见 `git log`）。
- 未动：workspace 的 `.rs`（无命中）；`fixtures/**`、`Cargo.lock`、例外外的 `*.lock`、`external/**`、二进制文件均零命中/零改动。仅两个 `.work` 归档 spike 副本的 `.rs` 字符串字面量被机械替换（不在 workspace）。

## 1 盘点

### 1.1 粗盘点（开工时按前缀直测，`git ls-files` + 文本判定）

| 目标 | 文件 | 处 |
|---|---|---|
| 外置卷前缀（真实卷名，打码形 `/Volumes/<volume>`） | 496 | 62,733 |
| 家目录前缀（真实用户名，打码形 `/Users/<user>`） | 121 | 97,659 |
| Darwin 用户目录 id（`/var/folders/<xx>/<id>/`，含 `/private` 形） | 45 | 72 |
| 另一个外置卷前缀（卷名含空格） | 1 | 5 |
| 其余 `/Volumes/<名>`（DMG 挂载名 3、全大写匿名卷名 1、`...` 2、`/System/Volumes/{Data,Preboot}` 若干） | 36 | 38 |
| 联合（任一命中） | 648 | — |

按顶层目录（原始命中文件数）：`.work` 606、`evidence` 32、`Scripts` 3、`docs` 2、`AGENTS.md` 1、`LightamerCore` 1、`Tests` 1、`crates` 1、`research` 1。
不替换但登记的：裸卷名（无 `/Volumes/` 前缀）62 处 / 44 文件；`/private/tmp` 31 处。

### 1.2 精盘点（按 §1.1 判据，例外除外）

联合 **560 文件 / 160,471 处**（卷前缀 62,740 / 家目录前缀 97,659 / Darwin id 72）。

| 顶层 | 文件 | 处 |
|---|---|---|
| `.work` | 545 | 160,428 |
| `evidence` | 8 | 13 |
| `docs` | 2 | 9 |
| `AGENTS.md` | 1 | 17 |
| `LightamerCore` | 1 | 1 |
| `Scripts`（`licenses-allow.txt`） | 1 | 1 |
| `crates`（registry fixtures README） | 1 | 1 |
| `research` | 1 | 1 |

例外文件 `Scripts/oracle-baseline.lock`：2 处（`prefix=` / `binary=`），不进清扫。
与粗盘点的差异来自判据：`/System/Volumes/*` 系统挂载、`/Users/{Shared,USER,*}`、`/Volumes/...` 占位、`/Volumes/X|X2|Field` 不算命中。

## 2 对照表（占位符版）

| 次序 | 命中的前缀（不写真实路径） | 换成 |
|---|---|---|
| 1 | spike 工作区前缀 | `<spike>` |
| 2 | gpui-spike 工作区前缀 | `<gpui-spike>` |
| 3 | 仓库根本身（边界判定，后不接路径字符） | `<repo>` |
| 4 | 开发目录前缀（`…/Documents/Development/`） | `<dev>/` |
| 5 | 照片库根 | `<photo-library>` |
| 6 | 云盘根前缀 | `<cloud-drive>/` |
| 7 | 外置卷的其余路径 | `<ext>` |
| 8 | `external volume` 卷前缀 | `<dev>` |
| 9 | 外置 SSD 卷前缀 | `<ext-ssd>` |
| 10 | 家目录前缀 | `~` |
| 11 | `/[private/]var/folders/<xx>/<id>/T/` | `$TMPDIR/` |
| 12 | `/[private/]var/folders/<xx>/<id>/C/` | `$CACHEDIR/` |
| 13 | `/[private/]var/folders/<xx>/<id>/<字母>/` | `$DARWIN_USER_DIR_<字母>/` |

后整理（除任务书列出的四条外，加两条把语义对齐）：`<dev>/Documents/Development/` → `<dev>/`（`external volume` 全路径形）、`<ext>/Cloud Drive`（无尾斜杠边界形）→ `<cloud-drive>`。
真实前缀与占位符的对应只在未跟踪的 `.work/local-paths.toml`（已 gitignore）。

## 3 提交与手工改写

| 提交 | 内容 | 文件数 / 行 |
|---|---|---|
| `d121c552` | 检查门 `Scripts/check-local-paths.sh` + 例外清单 `Scripts/local-paths-allow.txt` | 2 / +150 |
| `59ad2400` | `.work/**` 机械替换 | 545 / +67,390 −67,390 |
| `6a10ae43` | AGENTS.md、`docs/**`、`research/**`、`Scripts/licenses-allow.txt`、`crates/lightamer-registry/fixtures/README.md`、`.gitignore` 一行 | 7 / +34 −28 |
| `356edf8c` | `evidence/**` | 8 / +13 −13 |
| `9ff0b915` | `LightamerCore/.../ImageLinker.swift` 注释一处 | 1 / +1 −1 |

行数：除 `AGENTS.md` +1（占位符说明行）与 `docs/ORACLE-BASELINE.md` +2（头部占位符说明）外，其余全部增删相等；`git diff --summary` 为空（无模式变化）；561 个改动文件全部严格 UTF-8，无 U+FFFD。

手工改写（机械替换会破坏语义的）：
- `.work/.../13-system-integration-distribution/release-audit.md` 2 行：两条 grep 模式里的家目录前缀整段改写成「`/Volumes/`、`/Users/` 前缀」。
- `.work/.../decode-oracle-evidence/CMDS.md` 1 行、`SOURCES.md` 2 行：DMG 挂载卷名 3 处 → `/Volumes/<volume>`。
- `.work/.../gpui-viewport/traces/vmmap-summary.txt` 1 行：全大写匿名卷名的路径 → `/Volumes/<volume>/*`。
- `LightamerCore/Sources/Library/ImageLinker.swift` 1 行注释：真实卷名 → `/Volumes/<disk>`。
- `AGENTS.md`、`docs/ORACLE-BASELINE.md`：占位符说明行（`AGENTS.md` 的写法见 §2 末尾）。

抽样复核：随机种子 46 抽 30 个 hunk（全部落在大构建日志，分布如此），逐个看替换后语义：
`acc-1-build.log:6661/6783/7139/9648/15254`、`roundA-build.log:699/1506/2113/4743`、`lens-01-lensfun/fix-batch/build.log:3780/9158/11091`、`m9-3-upright/omp-evidence/build.log:7961`、`m9-4-smallpool/all-runs/m1p-fix-build.log:10734/20989`、`repair-build-all.log:2600`、`repair-build1.log:3957`、`repair-build3.log:1318/2442`、`r13-repairs/all-runs/build-head.log:5010/7451/9822`、`build-r13-2.log:1856`、`r3-fixes/all-runs/build3.log:678`、`build4.log:407`、`build5.log:1479`、`r7-repairs/all-runs/r7-build2.log:666`、`r7-repairs/omp-evidence/build.log:8072/8753/9406`。
另人工看非日志样本：`waves/B1-a-resume-prompt.md`（工作目录行）、`m9-1` 证据、`AGENTS.md`、`docs/ORACLE-BASELINE.md` 全 diff。

## 4 检查门

- `Scripts/check-local-paths.sh`：bash，无依赖，`git grep -n -I` 单遍粗筛（`/Volumes/`、`/Users/`、`/var/folders/`）+ awk 分类器按 §1.1 判据；`/System/Volumes/*` 整体除外；占位表 = `X`/`X2`/`Field`、`someone`/`username`/`Shared`/`USER`、`<...>`/`*`/`...` 起头的名字。
- 输出 `file:line:content`，卷名/用户名/id 打码为 `<volume>`/`<user>`/`<xx>/<id>`；末行 `check-local-paths: N hit(s) in M file(s)`；0 → exit 0，有命中 → exit 1，跑不起来 → exit 2。
- 清扫前：exit 1，`66929 hit(s) in 560 file(s)`（文件数与精盘点 560 一致），3.0 s。
- 清扫后：exit 0，`0 hit(s) in 0 file(s)`；全树单跑 2.1 s（热缓存）— 25.8 s（提交后冷缓存一轮，外置卷，同时段另有读盘）。
- 例外 `Scripts/local-paths-allow.txt` 仅一条：`Scripts/oracle-baseline.lock`（几十道门运行时读它的 `prefix=`/`binary=`，机器无关化是后续 lane），理由写在条目上方。

## 5 例外与不能替换的命中

- 例外 1 条（上）；清扫后该文件仍 2 处，门按 allow 跳过。
- 核对过零命中的排除面：`fixtures/**`、`Cargo.lock`、例外外的 `*.lock`、`external/**`、二进制文件。
- 不替换（按判据）：`/private/tmp` 31 处（系统通用路径）；裸卷名（无前缀）62 处（散文里的卷名，不构成绝对路径）；`/System/Volumes/Data` 6 处、`/System/Volumes/Preboot` 23 处。
- 占位允许（不算命中）：`/Users/Shared` 56、`/Users/USER` 36、`/Users/someone` 2、`/Users/*`、`/Volumes/X` 2、`/Volumes/X2` 1、`/Volumes/Field` 2、`/Volumes/...` 4。

## 6 偏差

1. 塔台读数为开工前一刻的快照，与本批实量有出入：Darwin id 52 文件/85 处 → 我 45/72；`Tests` 3 文件 → 真命中 0（唯一命中文件的路径面只有 `/System/Volumes/Data` 与 `/var/folders/...` 占位，按判据不算）；`Scripts` 2 → 3（多出的 `Scripts/machine-guard.sh` 只含 `/System/Volumes/Data`）。按目录加总 655 与按前缀加总 669 的 14 处差是口径差（同一处被两个前缀计数），未逐项追。
2. 占位允许表按判据语义扩了两项：`Shared`（macOS 标准共享目录，非用户名）与 `USER`（已是匿名化的样本输出占位）；名字 strip 后为空或以 `<`/`*`/`...` 起头视为占位；`/System/Volumes/*` 整体按系统路径除外。
3. 检查门实现是「一遍粗筛 + awk 分类」，不是字面上的两遍 `git grep`——等价且省一次全树扫描（任务书允许单遍正则）。
4. 任务书 §6 的「`*-prompt.md` 不进 cached 清单」按「未跟踪的流水线 prompt/日志」理解：本仓有一批**已跟踪**的 wave prompt（`waves/*-prompt.md` 等）被本批改写，必须随批提交，否则门仍红；提交 59ad2400 的清单里可见，均属已跟踪文件。
5. `.work/.../SPIKE-RUST-APPLE-src/{build.rs,src/s1r/main.rs}` 两个归档 spike 的 `.rs` 被机械替换了字符串字面量（spike 目录自带 Cargo.toml，但不在 workspace：members = `crates/*`、`apps/*`、`xtask`）。因此 `cargo test -p <crate>` 无对应 crate；`CI=1 cargo fmt --all --check` 与该 clippy 门照跑（§8）。
6. `$TMPDIR//`（双斜杠）出现在替换后的日志行：原路径就是 `…/T//sub`（`$TMPDIR` 自带尾斜杠再拼接），不是替换损坏，未修。
7. 技能：本批不写 Rust，`ohmyrust` / `rust-best-practices` 未用上（任务书要求注明）；`caveman` / `ponytail` / `ub-mode` 已加载并按之执行（提交按块、最小改动、先门后扫）。
8. 塔台任务书的口径与实读一致处：基线 HEAD `9e59ecb4`、`AGENTS.md`/`docs/ORACLE-BASELINE.md` 的命中位置、`Scripts/oracle-baseline.lock` 的功能性、`licenses-allow.txt:9` 的 `<spike>/Cargo.toml` 落点。

## 7 遗留

- `Scripts/oracle-baseline.lock` 的机器无关化（配置/环境变量化基线根）——后续 lane。
- `.work` 里裸卷名（无 `/Volumes/` 前缀）62 处与「外置卷」类散文表述：按规则保留。
- `/private/tmp` 31 处：系统通用路径，按任务书不处理。
- `docs/ORACLE-BASELINE.md:122` 的 `DT=` bash 块与 `evidence/gui` 两个 selfcheck.py 的路径常量在占位符政策下不能直接跑——归档证据，按政策属预期（自审 M-2 登记）。

## 8 收尾

- 开工 10:14，收工 10:52（最后提交落盘）；墙钟约 38 分钟（含自审 8 分钟与 fmt/clippy 门 1.5 分钟）。
- 提交：`d121c552`（门）、`59ad2400`（`.work`）、`6a10ae43`（指南/登记册）、`356edf8c`（evidence）、`9ff0b915`（core 注释）；报告与自审日志 = 本文件所在提交（哈希见 `git log`）。
- 检查门最后输出行：`check-local-paths: 0 hit(s) in 0 file(s)`。
- 机器检查：`CI=1 cargo fmt --all --check` exit 0（2.7 s）；`rust-test.sh:17` 原样 clippy 命令（`CI=1`，`-j6`）exit 0（`Finished dev profile … in 1m 26s`，1m27s）。
- `git status --porcelain --untracked-files=no` 空；`.work/local-paths.toml` 未被跟踪（`git ls-files --error-unmatch` 报错）。
- 自审：只读 omp 实例（10:41–10:48），日志 = `PATH1-review.log`，结论头 `FAIL / 4 error + 2 minor`。4 个 error 全在**本报告**（§1.1 对照表与 §5 曾直写真实卷名/用户名，以及一行引用全大写匿名卷名的旧形），已按建议改写成打码/叙述形并重跑门同款分类器到 0；2 个 minor 一并处置（裸卷名泛化；归档可执行片段登记于 §7）。
