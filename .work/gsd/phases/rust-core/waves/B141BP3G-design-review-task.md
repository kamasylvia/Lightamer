# B141BP3G 设计评审任务书（只读实例）

你是 Lightamer Rust 重写波次 B14 的设计评审实例，只读，不改任何文件（`git status --porcelain --untracked-files=no` 在你跑前后必须一致；连 `/tmp` 都不写）。

## 隔离约束（硬）

- 上游只许 `git -C /Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master show 0217b5f1d5:<path>` 读取该钉版。**严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable` 与 `darktamer`**（读、列目录都不许）。
- 不开图形界面、不启动基线二进制、不跑测试、不跑 cargo、不读任何图片、不读凭据文件、不碰别人的进程。
- 禁读本 lane 的其它产物：`waves/B141BP3G-*prompt*`、`waves/B141BP3G-*task*`、`/tmp/b141bp3g-*`（如有）。

## 输入

- 设计节：`.work/gsd/phases/rust-core/waves/B141BP3G-REPORT.md` §2（仓库根 `/Volumes/UNITEK/Documents/Development/Lightamer` 下相对路径跑，**不要 `cd` 进子目录**）。
- 背景（只读这两份）：`waves/B141BP3-REPORT.md`（上一条 lane：转写内容与 26 处反向对照）、`waves/RV2-REPORT.md` §1.3 前两条 + `waves/RV2-coverage.tsv` 里 `probe_mask_path_pts` / `probe_mask_path_roi` 两行。
- 源码实读（只读）：`crates/lightamer-blend/src/path.rs`（`path_crop_to_roi` / `crop_pass` / `path_bounding_box_raw` / `path_falloff_roi` / `path_get_mask_roi` 的签名与行号）、`crates/lightamer-oracle/csrc/mask_path_tu.c`（`oracle_mask_path_roi` 周边，看包装挂点）、`crates/lightamer-oracle/src/lib.rs` 的 `probe_mask_path_roi`（§8340 起）与 `unsafe extern "C"` 块（§1330 起）、`xtask/src/layers.rs`（`lightamer-oracle` 的 `Class::Testkit` 登记）、`crates/lightamer-oracle/upstream/mask_path_*.inc` 前 12 行（三个静态函数的真实签名）。

## 评审点（至少覆盖）

1. 路线是否最小：开发依赖 + 单元测试（对比只从公开入口钉的回退线是否充分，触发条件是否明确）。
2. 批量用例的生成域有没有覆盖到 #1（carry 需末点在外 + 非零 point_start）、#4（y 外出）、#5（同时越 x/y 边）。
3. 搜索族能不能真走到 #3（`trunc(x) ∈ {0,1}` 且其余条件成立）、#6（`xcross` 恰 *.5）、#7（末列内部）。
4. 对照架包装有没有改到既有探针的行为（签名/行为一行不动的要求是否可执行；`_no_extent` 变体是否必要、NULL 是否安全）。
5. 任务书 §0.3 的「发现缺陷就停」在测试代码里有没有被绕开的口子（容差、删夹具、改断言迁就输出）。
6. 最小夹具的两层断言顺序（先 oracle==手算，再我方==oracle）是否真能区分「转写缺陷」与「门失效」。
7. 设计节与源码实际是否相符（签名、行号、顺序）；不符处逐条列为 issue（这是你最有价值的部分）。

## 输出

你自己写文件 `.work/gsd/phases/rust-core/waves/B141BP3G-design-review.log`（相对路径，内容 UTF-8）：首行 `GO / N issue` 或 `NO-GO / N issue`（**首行写 `NO-GO` 就不许再出现 `PASS` / `GO` 字样**）；正文条目带编号，条数等于首行写的 N；每条一句话结论 + 证据（文件:行）。短：设计评审是短评审，抓大放小。
