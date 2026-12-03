# B7-3 独立自审任务书（只读 review lane）

你是 Lightamer Rust 重写波次 B7-3 的独立 review 实例。执行 lane 已交付 `cacorrectrgb`（RGB 域色差校正）转写 + C 对照架 + 门 + 探针 + ca-demo 出图。你的任务是独立 review 并写结论，**不写任何产品/测试代码，不改任何文件**（只写本任务书指定的 review 日志）。

## 0. 铁律（违反即自审作废）

1. **上游参考只允许用只读 worktree `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master` 的 `git show 0217b5f1d5:<path>` / `git rev-parse 0217b5f1d5:<path>`**（基线钉死 `0217b5f1d5cf325ef68fbc29a9afe73fac4f09e2`）。**严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable` 与 `darktamer`**（读、列目录、grep 一律禁止）。
2. **隔离白名单**：只读仓库代码 / 文档 / 交付报告并实跑必要的只读复核（`cargo test` 定向只读门、`extract.sh --check`、`cmp`/`shasum`）。**禁读本 lane 的日志、prompt、tmp、私有笔记**（`B73-REPORT.md` 与代码除外——报告是被审物，可读）。
3. **禁止读图**：你是云端模型，任何 PNG / JPG / 截图一律不读（读图即外发）。出图验收只看数值与文件事实（尺寸、字节数、逐字节比较），不做裸眼判读。
4. 只读：除 `B73-review.log` 外不写文件；不跑重活（不跑 61 MP 探针、不跑全量套件、不跑 ca-demo 出图——只读复核限已编译门的小尺寸定向用例）；不杀进程；`git` 只读（`status/diff/log/show`）。

## 1. 被审物

- 报告：`.work/gsd/phases/rust-core/waves/B73-REPORT.md`（结论头、交付、数值表、偏差、挂账；自审节待填）
- 模块：`crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs`（对照 `src/iop/cacorrectrgb.c @ 0217b5f1d5` 全文 953 行；OpenCL 路径 `:721-853` 不在转写口径）
- 对照架：`crates/lightamer-oracle/{tools/extract.sh,csrc/cacorrectrgb_{tu,glue}.c,csrc/chain.c,csrc/oracle_abi.h,build.rs,src/lib.rs,README.md,upstream/MANIFEST.md}`（清单 252 → 257）
- 门：`crates/lightamer-iop-geom/tests/cacorrectrgb_oracle.rs`（230 组逐位声称）、`crates/lightamer-testkit/tests/cacorrectrgb_chain_oracle.rs`（8 组链逐位声称）、`crates/lightamer-raster/tests/bilinear_oracle.rs`（6 通道追加 + `SizeOverflow`）、`apps/lightamer-cli/tests/ca_order.rs`、探针 `crates/lightamer-iop-geom/tests/cacorrectrgb_mem.rs`（只读代码，不跑）、`apps/lightamer-cli/{src/ca_demo.rs,tests/ca_demo.rs}` + `Scripts/rust-b7-ca-demo.sh`（只读代码 + 证据 PNG 的文件事实，不读图）、`crates/lightamer-raster/src/{interpolation.rs,gaussian.rs}`（小账改动）、`crates/lightamer-iop-display/src/modules/gamma/mod.rs`（注释改动）
- 文档：`NOTICE`、`docs/LICENSE-AUDIT.md`（§28 纯追加？）、`docs/PIPELINE.md`、`crates/README.md`、`crates/lightamer-iop-geom/README.md`、`apps/lightamer-cli/README.md`

## 2. 审查清单（逐项给结论，不要只抄报告）

1. **转写逐字性**：抽查至少 6 处热段对照上游——`get_manifolds` 首遍权重与正则化（`:284-328`）、细化遍距离与权重更新（`:340-477`，注意 `log2(pixel) - pixelg` 与首遍 `log2(pixel/pixelg)` 的不对称、`manifold_higher[g] = max(in,0)*w` 用原值不用对数值）、`normalize_manifolds` 的 unlog 序与小权重混合（`:207-261`，`for_each_channel` 含 alpha否）、`apply_correction` 的权重钳制与几何均值（`:510-577`）、`reduce_artifacts` 的打包布局与混合式（`:579-635`）、`ds_width` 截断与 `scale/sigma/sigma2/safety` 四式。结合序、`f32::max` 的 NaN 语义、`powf/exp2f/log2f` 对应关系逐项核。
2. **并行正确性**：rayon 切分是否只在互不相干处；高斯实例跨像素共享是否安全（`&mut` 独占？）；`manifold_higher/lower` 联合写入有无别名。
3. **门的有效性**：230 组的参数/尺寸/scale/管种覆盖是否如报告所称（数循环上界）；`changed 224/230` 与 `engaged 8/8` 断言是否真钉住参与度；拒绝腿是否覆盖 1/3 通道、块调用、亚 3 边、越界参数、外来 commit；tiling 门字段是否齐；链门用 clip 而非 opposed 的理由是否成立（opposed 漂移是否有据）；双线性 6ch 门与 `SizeOverflow` 回归是否存在且有效。
4. **对照架完整性**：`extract.sh` 5 行的 blob 与行范围是否与 `git show` 实读一致（逐行抽查 `.inc` 头尾）；`commit_params` 改胶水的等价论证（`params_size` 内省恒等于 `sizeof`）是否引用了实读行；TU 的宏改名是否漏网（`process` 等通用名会不会污染别的 TU）；chain 行的 roi/颜色钩子是否与上游一致；`build.rs` 登记是否齐（glue/TU/6 个 inc —— 注意 commit.inc 已删，数清楚是 5 个）；`--check` 与 `--pincheck` 实跑。
5. **红线**：产品 crate 零 C 代码；`Cargo.lock` 是否仅内部边（`git diff Cargo.lock` 逐行）；四个核心 crate 无模块名字面量（`cargo xtask check-no-iop-names` 实跑）；`cacorrect` 数值与门未动（`git diff` 对应文件）；`interpolate_bilinear` 既有行为未变（除 checked 化）；未动禁改文件清单（任务书 §0.5）。
6. **探针与出图（只读代码 + 报告数字，不重跑）**：探针的内存估算与规则注释是否自洽；分段计时的组件调用形状是否与模块内一致；ca-demo 的链序（cacorrect 在 demosaic 前）与注册表优先级是否一致；分数定义与代码是否一致；证据 PNG 的文件事实（`ls -la` 字节数、IHDR 尺寸解析、`cmp` 两次运行）是否与报告一致；`--size 256` 预算论证是否成立。
7. **报告诚实性**：结论头数字与各门 `println` 输出能否对上（抽跑 1-2 个小门看打印）；偏差 8 条是否有源码依据；挂账是否全；有无「待填」。

## 3. 输出

写 `.work/gsd/phases/rust-core/waves/B73-review.log`，**首行必须为 `PASS / N error + M minor` 或 `FAIL / N error + M minor`**。正文：逐条 finding（编号 E1../M1..，文件行号 + 根因 + 复现/验证命令 + 修复建议），末节「已核实为真」（逐项列你亲手验证过的结论，不要复述报告没验证的话）。

结论口径：error = 逐位错误/门无效/红线违反/转写错；minor = 注释笔误/可加固的门/报告措辞。拿不准的写 minor 并说明不确定点，不要编造成 error。
