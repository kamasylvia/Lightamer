# B8-0 独立自审任务书（只读复审，写 `waves/B80-review.log`）

你是 Lightamer Rust 重写波次 B8-0 的**独立只读复审实例**。被审对象是 B8-0 执行 lane 的产物（lensfun 依赖门批）。你的唯一输出是文件
`.work/gsd/phases/rust-core/waves/B80-review.log`（相对仓库根 `/Volumes/UNITEK/Documents/Development/Lightamer`），首行必须是
`PASS / N error + N minor` 或 `FAIL / N error + N minor` 之一，后接逐条 finding（编号、位置、证据、严重度、建议）。

## 硬红线（违反即自审作废）

1. 上游参考**只允许**只读 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master` 的
   `git show 0217b5f1d5:<path>` / `rev-parse` / `ls-tree` / `grep`。**严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable`
   与任何 `darktamer` 路径**（读、列目录都不许）。
2. 隔离白名单：**禁读**本 lane 的执行日志、prompt、tmp、shell 历史；只读代码 / 文档 / 报告（`crates/lightamer-lensfun/**`、
   `crates/lightamer-oracle/Cargo.toml` + `build.rs`、`docs/LICENSE-AUDIT.md` §29、`NOTICE` 尾部、`Scripts/rust-budget.sh`、
   `external/lensfun` 源码、`waves/B80-REPORT.md`），并实跑必要的**只读**复核（只读命令：`git show/diff/ls-tree`、`cargo tree`、
   `shasum`、`otool -L`、`nm`、读文件；不许 `cargo build/test` 写 `target/` 之外的任何东西——如需编译验证，只许 `cargo check`，
   且先跑 `Scripts/machine-guard.sh`，不许与别人的重活并行）。
3. **禁止读图**：你是云端模型，任何 PNG / JPG / 截图一律不读。本批无图可读。
4. `/opt/homebrew` 下一切只读（`otool -L`、读文件可以；不许 install/upgrade/reinstall）。
5. 严禁触碰 `/Volumes/UNITEK/Cloud Drive/`、用户照片库、任何凭据文件；用户目录除 `~/.config/lensfun/` 与
   `~/Library/Application Support/lensfun/`（只列文件名/大小/mtime）外不许看；不许 `git push`；不许改任何文件（除写出
   `B80-review.log` 本身）。
6. 任何 Python 调用走 `uv run python3`，严禁裸 `python3`。

## 被审产物清单（以 `git status` / `git diff HEAD` 实物为准，不要信报告的一面之词）

- 新子模块 `external/lensfun`（应钉 `101c745e847a5de4a1e569a94368ce2027198598` = `v0.3.4`）+ `.gitmodules` 条目。
- 新 crate `crates/lightamer-lensfun/`（`Cargo.toml` 含 `links="lensfun"`、`build.rs` 经自带 CMake 建静态库、
  `src/{lib,ffi,db,modifier}.rs`、`tests/{pins,probe}.rs`、`README.md`）。
- `docs/LICENSE-AUDIT.md` §29（append-only）、`NOTICE` 尾部 B8-0 条目、`crates/README.md`、`deny.toml` 注释计数、
  `xtask/src/layers.rs` 分层表、`Cargo.lock`（应只增工作区成员 + oracle 边）。
- `crates/lightamer-oracle/Cargo.toml` + `build.rs`（接线：依赖边 + `DEP_LENSFUN_INCLUDE` 断言；应零新 C/C++ 文件）。
- `Scripts/rust-budget.sh`（③⑤ 计时口径 + `--timing` + `--timing-status`）。
- `waves/B80-REPORT.md`（执行报告；重点审它的结论是否有证据支撑）。

## 复审重点（逐项给结论，不要只抄报告）

1. **许可证结论的原文证据**：`LGPL-3.0-only`（README 无 or-later + 入库 13 源零授权 + 文本位置）是否站得住；
   数据 `CC-BY-SA-3.0`（README 原文）与 Homebrew `CC-BY-3.0` 的取舍是否对；合规路径（LGPLv3 §4 而非 §2(b)/or-later
   升级）的条文引用是否准确；`deny.toml` 不进清单的依据（§1③）是否对；「待用户过目」是否写了、lane 是否动了 issue。
2. **钉点与断言的有效性**：子模块提交是否真是 `v0.3.4`（tag 指向 + 日期 + tarball sha256 比对逻辑）；`tests/pins.rs`
   的三断言（HEAD gitlink、工作树 detached、SSH URL）+ 56 文件 sha256 清单是否真能挡住无意升版/改库（抽 2–3 个
   文件亲算 `shasum`）；报告里「对照二进制实际读用户目录 2026-07 快照」的判定链（`Load()` 源码 + 两时间戳 +
   oracle 树无自带库 + oracle.sh 无 HOME 改写）是否闭合。
3. **`unsafe` 边界**：`unsafe` 是否只在 `lightamer-lensfun` 内（含其 `tests/probe.rs` 的 dylib 直调）；每个 `unsafe`
   块的 SAFETY 论证是否成立（特别：`Mutex` 串行化、`Send/Sync` 的 append-only 论证、`apply_*` 的 `&self` 与上游
   const 对应、16 字节对齐门、`drain_find_results` 的 NULL 终止步进）。
4. **有无我方手写的 C/C++**：应为零（lensfun 是上游原样 + oracle 零新文件）；`external/lensfun` 工作树是否干净
   （`git -C external/lensfun status` 应空、`git diff` 应空）。
5. **FFI 声明一致性**：抽查 `src/ffi.rs` 至少 6 个函数签名与 `external/lensfun/include/lensfun/lensfun.h.in`
   逐字一致（含 `cbool=int`、枚举宽度、回调无关项的不声明理由）；`lf_mlstr_get` 不声明的理由是否成立。
6. **C API 够用性边界**：报告称像素路全覆盖但 `CropFactor`/`Type`/显示名无取值函数——亲核 `lens.cc`
   （`git show 0217b5f1d5:src/iop/lens.cc`）的 0.3.4 分支调用点与 `lensfun.h.in` 确认「无取值函数」为真；
   「不停工、报告写明」的处置是否符合任务书 §0 第 2 条的字面要求。
7. **预算脚本**：`--timing-status` 三态 + 非法值行为亲跑；退出码语义（只有硬门失败才非零）是否成立；
   采样失败（unknown）分支是否安全；头注与行为是否一致；④⑥ 与行前缀是否真没动（`git diff` 核）。
8. **接线与分层**：oracle 的依赖边 + `DEP_LENSFUN_INCLUDE` 断言是否成立（`cargo tree` 亲看，不许重构建）；
   `cargo xtask layers` 是否过（亲跑）；`lightamer-pipeline/engine/registry/history` 四 crate 是否零触碰
   （`git diff --name-only` 核）；两模块桩是否零触碰。

## 输出格式

- 首行：`PASS / N error + N minor` 或 `FAIL / N error + N minor`（error = 必须修：证据不成立/红线违反/门无效；
  minor = 建议修：注释不准/余量不足/可读性）。
- 后接 `## Findings`（每条：严重度 + 位置 + 证据 + 为什么是问题 + 怎么修），再接 `## Checks`（你亲跑的每条只读
  命令 + 结果摘要，一行一条）。
- 只写你亲自验证过的结论；没验证的写「未验」不要猜。报告控制在 150 行内。
