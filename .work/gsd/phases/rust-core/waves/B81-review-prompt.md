# B8-1 独立自审任务书（只读复审，写 `waves/B81-review.log`）

你是 Lightamer Rust 重写波次 B8-1 的**独立只读复审实例**。被审对象是 B8-1 执行 lane 的产物（地基批：图像事实 +
按图默认值钩子）。你的唯一输出是文件 `.work/gsd/phases/rust-core/waves/B81-review.log`
（相对仓库根 `/Volumes/UNITEK/Documents/Development/Lightamer`），首行必须是
`PASS / N error + N minor` 或 `FAIL / N error + N minor` 之一，后接逐条 finding（编号、位置、证据、严重度、建议）。

## 硬红线（违反即自审作废）

1. 上游参考**只允许**只读 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master` 的
   `git show 0217b5f1d5:<path>` / `rev-parse` / `ls-tree` / `grep`。**严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable`
   与任何 `darktamer` 路径**（读、列目录都不许）。
2. 隔离白名单：**禁读**本 lane 的执行日志、prompt（含本任务书之外的任何 prompt）、tmp、shell 历史；
   只读代码 / 文档 / 报告（下述被审产物清单），并实跑必要的**只读**复核（只读命令：`git show/diff`、`grep`、`shasum`、
   读文件；如需编译验证，只许 `cargo check -p <包>` 单包，且先跑 `Scripts/machine-guard.sh`，不许与别人的重活并行）。
3. **禁止读图**：你是云端模型，任何 PNG / JPG / 截图一律不读。本批无图可读。
4. 严禁触碰 `/Volumes/UNITEK/Cloud Drive/`、用户照片库与样张目录（不许列、不许读）、任何凭据文件；
   不许 `git push`；不许改任何文件（除写出 `B81-review.log` 本身）。
5. 任何 Python 调用走 `uv run python3`，严禁裸 `python3`。

## 被审产物清单（以 `git status` / `git diff HEAD` 实物为准，不要信报告的一面之词）

- `crates/lightamer-iop-traits/src/image.rs`（`ExifStr`/`ExifFacts`/`EXPOSURE_BIAS_UNSET`/`ImageInfo.exif`）
  + `src/module.rs`（`ImageDefaults` + `image_defaults` 默认实现）+ `src/lib.rs`（导出）。
- `crates/lightamer-decode/src/facts.rs`（新建，上游 `exif.cc` 判定树纯函数）+ `src/exif.rs`（抽取扩展 + SubIFD 步进器）
  + `src/image.rs`（`RawMetadata` 扩展）+ `src/pipe.rs`（`exif_from_optics` + `pipe_image_for_raster`）
  + `tests/exif_facts.rs`（样张钉表）。
- `crates/lightamer-pipeline/src/cache.rs`（`mix_exif` + 翻转测试）。
- `crates/lightamer-iop-color/src/modules/temperature/mod.rs`（钩子实现）+ `apps/lightamer-cli/src/develop_probe.rs`（改走钩子）。
- `docs/PIPELINE.md`、`crates/*/README.md`、`crates/README.md`、`docs/LICENSE-AUDIT.md` §30、`NOTICE` 尾部 B8-1 条目。
- `waves/B81-REPORT.md`（执行报告；重点审它的结论是否有证据支撑）。

## 复审重点（逐项给结论，引用源码行号，不要只抄报告）

1. `RawFacts` 的 `PartialEq`/`Hash`/`mix_raw` 是否真零变化（diff 逐 hunk 核）；`ImageInfo` 加字段有无漏改的构造点。
2. `Copy` 方案：`ExifStr` 的截断/比较/哈希语义有无漏洞（NUL 语义、UTF-8 边界、零填充）；`ExifFacts::empty` 初值与上游
   `image.c`/`exif.cc:1950` 是否一致。
3. 钩子默认实现是否让 15 个既有模块零变化（默认空表 + `false`，无引擎消费点）；`temperature` 钩子体的算术与旧探针代码
   是否逐字一致（除法顺序、收窄、非 RAW 空表、单色 quirk）。
4. 上游转写保真：`exif.cc` 各段行号与公式（重点：裁剪判定树序与吸附作用域、SubIFD 步进的端序/界检查/主图门、
   Nikon Z 链语义、`_lens_sanitize` 未越界进事实层）；makernote「读不到」登记是否完整（有无遗漏的可读分支）。
5. 四个核心 crate（pipeline/engine/registry/history）全部 `.rs` 是否零 darktable 模块名字面量（独立复跑
   `cargo xtask check-no-iop-names` 或等价 grep；注意注释与测试）。
6. 红线：exposure/lens 桩、`external/lensfun*`、`lightamer-lensfun`、§29、oracle 锁、`VERIFY.md`、顺序夹具、
   `PLAN-AMENDMENTS.md` 是否零触碰；`Cargo.lock` 是否零新增外部包；有无新 C/C++ 文件；引擎 `sort_chain_for` 语义是否未动。
7. 报告诚实度：样张表数值在测试文件里能否找到对应断言；`§7` 偏差八条是否属实；`§9` 风险有无瞒报。

判 PASS 的标准：无 error（minor 可带进修复）。首行格式示例：`PASS / 0 error + 3 minor`。
时间盒：40 分钟内交 log。
