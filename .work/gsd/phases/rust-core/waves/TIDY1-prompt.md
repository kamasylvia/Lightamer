# 执行 lane TIDY-1（omp）：把工作区整成 cargo new 的默认样子

## 背景

B3 这一波已经收口（两个远端都在 `e8b48a03`，全套 895 个测试全过）。用户 2026-11-28 交待过：「等 B3 完成，把几处和 cargo new 的默认样子不同的地方改正」，随后又定了两件：依赖审查换 cargo-deny 要「装」；装的办法用 `cargo install cargo-deny`。所以你这一段做三件事，都是整顿，不改任何行为：

1. **`xtask` 搬到仓库根。** cargo 的惯例是仓库根下的 `xtask/`，我们在 `crates/xtask/`。
2. **每个 package 一份 `README.md`。** `cargo new` 会给每个包生成 README，我们只有一张总表 `crates/README.md`，29 个包自己没有（对照架 `lightamer-oracle` 已经有一份英文的，保留不动）。
3. **依赖审查换成 cargo-deny。** 现在用自家的 `Scripts/check-licenses.sh`，惯例是仓库根上的 `deny.toml`。

**不动的三处**（用户已认可）：lint 配置写在 `Cargo.toml` 的 `[workspace.lints]` 里（cargo 原生支持）；格式化用默认配置；单元测试写在 `src/` 里。根 `Cargo.toml` 是工作区清单（没有 `[package]`），也不动。搬 Swift 那些目录不在范围内。

工作目录 `/Volumes/UNITEK/Documents/Development/Lightamer`，HEAD = `e8b48a03`，先亲核。构建目录刚清空过，**第一次构建是冷的，要十几分钟**。全程中文，代码注释和标识符英文，commit message 英文。

**先读这两个技能文件并照做**：`/Users/kamasylvia/.agents/skills/ponytail/SKILL.md`、`/Users/kamasylvia/.agents/skills/rust-best-practices/SKILL.md`。

## 先读

- 根 `Cargo.toml`、`.cargo/config.toml`（别名 `xtask = "run --package xtask --"`，按包名找，搬家后不用改）、`crates/xtask/Cargo.toml`。
- `crates/README.md`（包的总表；里面两处写着 `crates/xtask/src/…`）、`docs/APPLE-BOUNDARY.md`（一处）、`NOTICE`（一处写着 `crates/xtask/src/layers.rs`）。
- `crates/xtask/src/layers.rs` 的分层表：`("xtask", Class::Exempt)` 按包名登记，搬家后不用改。
- `Scripts/check-licenses.sh`、`Scripts/licenses-allow.txt`、`Scripts/licenses-exceptions.txt`、`Scripts/rust-ci-lite.sh`、`docs/LICENSE-AUDIT.md`。
- 每个 package 的 `Cargo.toml` 和 `src/lib.rs` 开头的文档注释（写 README 的依据）。

## 要做的

**1. 搬 `xtask`。** `git mv crates/xtask xtask`（用 `git mv`，让历史能 `git log --follow` 追到旧路径）；根 `Cargo.toml` 的 `members` 加上 `"xtask"`；更新 `crates/README.md`、`docs/APPLE-BOUNDARY.md`、`NOTICE` 里的路径。`.work/gsd/` 下历史报告里的旧路径**不改**（那是历史记录）。

**2. 写 README。** 29 个包各一份 `README.md`（28 个 crate 加 `apps/lightamer-cli`；`xtask` 搬家后也要有）。每份 5 到 12 行：包名做标题；这个包做什么；它是哪一层、哪一类（照 `crates/README.md` 的总表）；主要入口（一两个类型或命令）；怎么单独跑它的测试（`cargo test -p <包名>`）。内容照各包的 `Cargo.toml` 和源码写，**别编**；还是空壳的包如实写「骨架，计划在哪一波填」并指向总表里那一行。正文用中文，和 `crates/README.md` 一致。

**3. 换成 cargo-deny。**

- **安装**：`cargo install --locked cargo-deny --jobs 6`（从源码编译，装到 `$CARGO_HOME/bin`，本机是 `/Volumes/UNITEK/.cargo/bin`，在外置盘上）。不走 brew，不进「应用程序」。取源码要联网，代理的环境变量已经在终端里。编译要几分钟到十几分钟，**被移到后台就轮询等它结束**。网络断了先探测本机 10809 端口，不通就停下来写明，不自己拉代理。装好的版本号写进报告。
- **`deny.toml`**（仓库根）：
  - `licenses`：允许清单就是 `Scripts/licenses-allow.txt` 的内容，加上我们自己包的 `GPL-3.0-or-later`；`licenses-exceptions.txt` 里现有的例外照搬。
  - `advisories`、`bans`、`sources`：配成对现状合理、且 `cargo deny check` 能过——比如 `bans` 里同一个包的多个版本先设成只警告；`sources` 只允许 crates.io（锁文件里没有从 git 来的包）。每一处偏离最严默认值的地方写一句为什么。
  - 文件头写清是哪个 cargo-deny 版本验证过的。
- **接线**：`cargo deny check` 接进 `Scripts/rust-ci-lite.sh`，放在原来许可证检查的位置。
- **旧脚本**：`Scripts/check-licenses.sh` 如果管的只是 cargo 包的许可证，就退役，并在 `docs/LICENSE-AUDIT.md` 里写明由谁接管；如果它还有别的职责（比如随仓库带的 C 源码、NOTICE 的一致性），就只留下那部分。它现在直接调 `python3`，退役或收窄之后这个问题顺带解决。
- `docs/LICENSE-AUDIT.md` 更新；`crates/README.md` 里提一句。

## 验收清单（命令和输出写进报告）

- `cargo metadata --no-deps --format-version 1` 的工作区包数不变（29 个）；`xtask` 的清单路径在仓库根的 `xtask/`。
- `cargo xtask layers`、`check-order-sync`、`check-no-iop-names`、`check-apple-boundary` 照常可用，输出和搬家前一样（把搬家前的输出先记下来）。
- 29 份 `README.md` 都在、都不空（列出清单）。
- `cargo deny check` 退出 0。
- `Scripts/rust-ci-lite.sh` 退出 0。全套测试数不少于 895——README 和搬目录不改行为。负载高时预算那两步会报「测不准」，照实记录，不要绕。
- `git grep -n 'crates/xtask' -- ':!.work'` 零命中。
- `git log --follow --oneline -- xtask/src/layers.rs | tail -n 1` 能追到搬家前的历史。
- 六条不崩溃 lint（`CARGO_INCREMENTAL=0`）和文档零警告；`cargo fmt --all --check`。
- 五个演示脚本都退出 0（`Scripts/rust-session-demo.sh`、`rust-history-demo.sh`、`rust-render-demo.sh`、`rust-decode-demo.sh`、`rust-stream-demo.sh`）。内存紧或内置盘低于 25 GB 时守卫会拦，等它，不要绕。
- `git show --name-only HEAD` 只含「纪律」里允许的路径；`Cargo.lock` 不变（cargo-deny 是全局工具，不是工作区依赖）。

## 产物先落盘，再收尾

每完成一件提交一次（搬 `xtask` 一次、README 一次、cargo-deny 一次；冷构建过了再提第一笔），最后 squash 成一个（Conventional Commits，subject 用 `chore(rust-core): …`，body 写 what + why，带 `refs #32`）。绿之前离开要留带路径的 stash 说明。

**退出顺序**：先填完报告 `waves/TIDY1-REPORT.md` → 再起一个 `omp -p` 实例做只读自审（隔离：只读产物，不读你的过程；第一行写结论头 `PASS / N error + N minor`；发现回写 `waves/TIDY1-review.log`）→ 有发现就修 → **修完之后把全套测试、lint、文档、五个演示、`cargo deny check` 重跑一遍** → 把报告和复审日志并进那一个提交 → 删掉临时文件 → 退出。复审日志一个字不改。自审的任务书不要放进提交。

## 纪律

- **只允许新增或修改这些路径**：`xtask/`（搬家过来的）、`crates/xtask/`（搬走之后不应存在）、根 `Cargo.toml`（只许加成员）、各 package 的 `README.md`、`deny.toml`、`Scripts/rust-ci-lite.sh`、`Scripts/check-licenses.sh`、`Scripts/licenses-*.txt`（只在 cargo-deny 的清单需要同步时）、`docs/LICENSE-AUDIT.md`、`crates/README.md`、`docs/APPLE-BOUNDARY.md`、`NOTICE`（只许改那一条路径）、`.work/gsd/phases/rust-core/waves/TIDY1-REPORT.md` 和 `TIDY1-review.log`。其它一律不动。
- 命令被移到后台就轮询等它结束，**不许在后台作业还没结束时收工**。
- 构建之前跑一次 `Scripts/machine-guard.sh` 并记录输出。并行度 6 以内。不用 `caffeinate`。一次只跑一个重活。
- 不跑 Swift 的构建和测试，不打开任何图形程序，不运行 `darktable`，除了 cargo-deny 不下载安装任何软件。不读、不打印任何凭据文件。机器上别人的 omp 会话和重活，不碰。
- `.work/` 下以前各波留下的未跟踪文件不碰也不提交。
- 数字不编。哪一项没做成，写没做成和卡在哪一步。总墙钟不超过 4 小时。

## 交付

一个提交；`waves/TIDY1-REPORT.md`（搬家前后 `cargo xtask` 各子命令的输出对照、README 清单、cargo-deny 的版本和 `deny.toml` 每处偏离默认值的理由、旧脚本的去向、验收清单每条的命令与输出）；`waves/TIDY1-review.log`。stdout 最后一条消息一次性完整输出：结论、没做的、commit 哈希。
