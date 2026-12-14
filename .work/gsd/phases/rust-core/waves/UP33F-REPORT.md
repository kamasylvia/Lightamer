# UP3-3F — `flip` 模块头注两处 rustdoc 链接修复

- 日期：2026-12-14
- Lane：UP3-3F（跟踪 issue #51）
- 基线：`233f43b3`（派发时 HEAD，跟踪面干净）
- 代码提交：`08fedb71`（`refs #51`）

## §0 摘要

UP3-3 的提交 `544d07d3` 在 `crates/lightamer-iop-geom/src/modules/flip/mod.rs` 的模块头注（`//!`）里写了两处裸名文档内链接 `` [`RoiCtx`] `` 与 `` [`RoiCtx::processed_scale`] ``。rustdoc 解析模块头注里的链接不以本文件后面的 `use` 为准，于是全工作区的 `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` 以两条 `broken-intra-doc-links` 报错退出 101。本批把这两处链接改成全路径 `` [`lightamer_iop_traits::RoiCtx`] `` 与 `` [`lightamer_iop_traits::RoiCtx::processed_scale`] ``，并按文件既有的 78 列行宽重排同一段文字（文字逐词未变），不动代码。三项验证（fmt / clippy / 全工作区 rustdoc）全部 exit 0，rustdoc 门由红转绿。

## §1 改了什么

唯一改动文件：`crates/lightamer-iop-geom/src/modules/flip/mod.rs`。

改前（树 `233f43b3`，`:26-27`）：

```text
//! point transforms through [`RoiCtx`] — so only the main arm (`:258-260`) is
//! transcribed, fed by [`RoiCtx::processed_scale`].
```

改后（树 `08fedb71`，`:26-28`）：

```text
//! point transforms through [`lightamer_iop_traits::RoiCtx`] — so only the
//! main arm (`:258-260`) is transcribed, fed by
//! [`lightamer_iop_traits::RoiCtx::processed_scale`].
```

- 文字（prose）逐词未变，只是两处链接拼写改为全路径、折行位置重排；最长注释行 78 列，与文件其余注释一致。
- `git show --stat --format= 08fedb71`：`1 file changed, 3 insertions(+), 2 deletions(-)`。
- 提交里没有任何代码行：`git diff 233f43b3 08fedb71 -- crates apps | grep -cE '^[-+][^-+]'` = 5（3 增 + 2 删，全部是 `//!` 注释行）。

## §2 同类扫描

命令（窗口 = 换钉前修订 `9f2c22cb` → 修复前 HEAD `233f43b3` 的新增行）：

```text
git diff 9f2c22cb 233f43b3 -- crates apps | grep -E '^\+' | grep -n '\[`'
```

原始输出（6 行、6 处链接，4 个文件）：

```text
293:+//! point transforms through [`RoiCtx`] — so only the main arm (`:258-260`) is
294:+//! transcribed, fed by [`RoiCtx::processed_scale`].
719:+    /// [`RoiCtx::new`] leaves it at `1.0`, the full-resolution pipe this
742:+    /// per node; [`PipeState::from_image`] starts it at the whole image so
958:+/// [`OracleError::BadInput`] when a region or the input buffer is malformed;
959:+/// [`OracleError::Chain`] when the C probe refuses.
```

逐条判定（行号 = 当前树实际行号）：

| 位置 | 形态 | 判定 |
|---|---|---|
| `crates/lightamer-iop-geom/src/modules/flip/mod.rs:26` `` [`RoiCtx`] `` | 模块头注 `//!` | **解析不到**（rustdoc 实测报错），已修为全路径 |
| 同文件 `:27` `` [`RoiCtx::processed_scale`] `` | 模块头注 `//!` | **解析不到**（同上），已修为全路径 |
| `crates/lightamer-iop-traits/src/roi.rs:55` `` [`RoiCtx::new`] `` | 字段 `processed_scale` 上的项级 `///` | 可解析：`RoiCtx` 就定义在同一模块内 |
| `crates/lightamer-iop-traits/src/state.rs:12` `` [`PipeState::from_image`] `` | 模块头注 `//!` | 可解析：`PipeState` 就定义在该模块内（模块头注的链接对**本模块定义**的名字可解析，对 `use` 进来的名字不可——与 flip 的失败相对照） |
| `crates/lightamer-oracle/src/lib.rs:7344` `` [`OracleError::BadInput`] `` | `flip_process` 的 `# Errors` 项级 `///` | 可解析：`OracleError` 是本 crate 公开类型 |
| 同文件 `:7345` `` [`OracleError::Chain`] `` | 同上 | 同上 |

结论：扫描窗口内没有第二处解析不到的链接，无需扩范围。另以全工作区 `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` 退出 0 作权威覆盖（同时覆盖窗口外的全部既有链接）。

## §3 验证

环境：本机 Apple M4 / 16 GiB。起跑前 `Scripts/machine-guard.sh` 判 `GUARD PASS (heavy=0 free=67% swap=10877M disk=27GB)`（exit 0）；跑全工作区 rustdoc 前再核一次 `GUARD PASS (heavy=0 free=67% swap=10869M disk=27GB)`，且无其它 `cargo` / `rustc` 在跑。

### 3.1 格式

```text
$ CI=1 cargo fmt --all -- --check
exit 0（4.3 s）
```

### 3.2 Clippy

```text
$ CI=1 cargo clippy -p lightamer-iop-geom --all-targets --locked -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 13.89s
exit 0
```

### 3.3 全工作区 rustdoc（由红变绿）

**改前**（树 `233f43b3`，未改任何文件）：

```text
$ CI=1 RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
error: unresolved link to `RoiCtx`
  |
  = note: the link appears in this line:

          point transforms through [`RoiCtx`] — so only the main arm (`:258-260`) is
                                    ^^^^^^^^
  = note: no item named `RoiCtx` in scope
  = help: to escape `[` and `]` characters, add '\' before them like `\[` or `\]`
  = note: `-D rustdoc::broken-intra-doc-links` implied by `-D warnings`
  = help: to override `-D warnings` add `#[allow(rustdoc::broken_intra_doc_links)]`

error: unresolved link to `RoiCtx::processed_scale`
  |
  = note: the link appears in this line:

          transcribed, fed by [`RoiCtx::processed_scale`].
                               ^^^^^^^^^^^^^^^^^^^^^^^^^
  = note: no item named `RoiCtx` in scope

error: could not document `lightamer-iop-geom`
warning: build failed, waiting for other jobs to finish...
exit 101（78.9 s）
```

该轮只到达 `lightamer-iop-geom` 就中止，依赖它的 crate 未进入文档阶段；两条错误之外无别的报错。

**改后**（树 `08fedb71`，最终树）：末 3 行（路径前缀按本机路径规则写作 `<repo>`，不改任何字节）：

```text
$ CI=1 RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
 Documenting lightamer-iop-traits v0.1.0 (<repo>/crates/lightamer-iop-traits)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 32s
   Generated <repo>/target/doc/lightamer_ai/index.html and 30 other files
exit 0（92.2 s）
```

## §4 自审

只读评审实例（本 lane 的 omp subagent，未改文件、未跑 cargo）对 `08fedb71` 逐条核了任务书 §1.4 的五项；完整输出见 `waves/UP33F-review.log`。

结论头：`PASS / 0 error + 0 minor`（5 项全 PASS）。要点：

1. 提交只动 `crates/lightamer-iop-geom/src/modules/flip/mod.rs`，全部改动行都是 `//!` 注释；`git diff 233f43b3 08fedb71 -- crates apps | grep -cE '^[-+][^-+]'` = 5（3 增 2 删，折行重排所致）。
2. 两处链接拼写与要求逐字一致；`RoiCtx` 经 `crates/lightamer-iop-traits/src/lib.rs:55` 的 `pub use roi::{Roi, RoiCtx}` 在 crate 根公开（`…::roi::RoiCtx` 反而是私有的），`processed_scale` 是 `roi.rs:57` 的公开字段。
3. 头部块（`mod.rs:7-28`）内方括号链接恰为这两处，无别的裸链接。
4. `Scripts/check-local-paths.sh` → `0 hit(s) in 0 file(s)`，exit 0。
5. 提交信息无本机绝对路径，字节级确认最后一行恰为 `refs #51`；跟踪面干净（`git status --porcelain --untracked-files=no` 空）。

评审另做了散文未变的机械验证：把新链接文本替换回旧链接文本后，`233f43b3` 与 `08fedb71` 的同段落逐字相同。

## §5 偏差与未验项

1. **改动行数 5 而非任务书预估的 4**：两处链接变长后，同一段文字按 78 列重排为 3 行（原 2 行），实际 `+3/−2`。任务书明确允许「折行可以按需重排（文字不变）」，prose 逐词比对未变；自审 checklist ① 的期望值相应写 5。
2. **rustdoc 输出里的路径前缀**：报告把本机绝对路径前缀写成 `<repo>`（跟踪文件禁写本机绝对路径，红线 4；`Scripts/check-local-paths.sh` 必须 exit 0），其余字节原样。
3. 未跑：全套 `Scripts/rust-test.sh`、任何像素门、61 / 100 MP 重测（红线 5 不跑）；ohmyrust `audit` 未跑（纯注释改动，任务书允许不跑）。
4. `cargo doc` 在 `target/doc/` 落构建产物（未跟踪，不入库）；未删除、未清理 `target/`。
