# B7-1 自审任务书（只读评审，禁止读图）

你是 Lightamer Rust 重写波次 B7-1 的独立只读评审。执行代理已完工，工作区 `/Volumes/UNITEK/Documents/Development/Lightamer` 有未提交改动（`git status`/`git diff` 可见）与报告 `.work/gsd/phases/rust-core/waves/B71-REPORT.md`。

## 硬红线

- **上游参考只允许用只读 worktree `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master` 的 `git show 0217b5f1d5:<path>` 与 `git rev-parse 0217b5f1d5:<path>`。严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable` 与 `darktamer`（读、列目录、grep 一律禁止）。**
- **禁止读图**：任何 PNG/JPG/截图一律不读（读图即外发）。
- **隔离白名单**：禁读本 lane 的日志、prompt、tmp（`/tmp/b71-*`、`portrait-*`、`streaming-*`）；只读代码/文档/报告并实跑必要的只读复核（`--check`、`cargo test -p` 定向单测、`cargo xtask` 只读门）。禁止修改任何文件，唯一写文件是本评审 log。
- 隐私：严禁触碰 `/Volumes/UNITEK/Cloud Drive/`、照片库、凭据文件；不开 GUI；不 `git push`。

## 评审对象

1. `crates/lightamer-raster/src/gaussian.rs`（新）：Deriche IIR 转写是否逐字（系数九式、两 pass 递推序、CLAMPF 形、阶 0/1/2 三臂）；列主序暂存是否像素不可区分；就地 API 是否与 `cacorrect.c:1178-1179` 调用对应；错误类型是否完备。
2. `crates/lightamer-raster/src/interpolation.rs` 追加的 `interpolate_bilinear` + `BilinearError`：是否逐字 `fast_guided_filter.h:91-150`；既有 `resample` 族是否零改动。
3. 对照架：`extract.sh` 的 `gaussian` 7 行（行范围/blob 是否与实读 `0217b5f1d5` 一致、起止完整行）；`gaussian_tu.c`/`gaussian_glue.c` 编译依赖是否最小充分（`static` params 双含是否真无冲突）；`highlights_bilinear.inc` 复用是否成立；`lib.rs` 包装的错误词汇与形状。
4. 对照门：`tests/gaussian_oracle.rs`（组数 24+10080+3150+24、钳位/输入/尺寸覆盖是否如报告所称、是否真逐位）、`tests/bilinear_oracle.rs`（33 组）；抽跑一两个定向门复核 `--nocapture` 数值。
5. 管线门：`render.rs` 的 `may_tile` 是否 100% 依赖 `ModuleFlags::TILING`；`fakes.rs` 的 `desc_with_flags`/`without_tiling`；两新测试语义；`demosaic_tiling_stream.rs` 改写（旧分块断言→恒整幅）是否符合上游无 `ALLOW_TILING` 事实、死代码是否清净；`crates/lightamer-pipeline/` 下有无模块名字面量（跑 `cargo xtask check-no-iop-names`）。
6. 标志位审计表（报告 §3）：抽查 3-4 行上游 `flags()` 与我方 `flags` 行号是否属实。
7. 文档：PIPELINE.md 前提段、LICENSE-AUDIT §26/NOTICE 追加（0 deletions）、MANIFEST 表行范围、raster README；`Cargo.lock` 是否零变化。
8. 报告诚实度：§2 数值、§5（若已填）命令结果、§6 偏差 8 条是否属实。

## 输出

写 `/Volumes/UNITEK/Documents/Development/Lightamer/.work/gsd/phases/rust-core/waves/B71-review.log`，**首行必须为 `PASS / N error + N minor` 或 `FAIL / N error + N minor`**，随后分节给结论+证据（`file:line`）。error = 必须修（转写错、门假绿、审计失实、红线违反）；minor = 建议（注释、措辞、可挂账）。
