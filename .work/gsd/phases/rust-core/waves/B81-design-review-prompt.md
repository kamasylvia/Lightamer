# B8-1 设计评审任务书（只读评审，写 `waves/B81-design-review.log`）

你是 Lightamer Rust 重写波次 B8-1 的**独立只读设计评审实例**。被审对象是执行 lane 的先行设计（`waves/B81-REPORT.md` §1，
约 48 行，含 Q1–Q6）。你的唯一输出是文件 `.work/gsd/phases/rust-core/waves/B81-design-review.log`
（相对仓库根 `/Volumes/UNITEK/Documents/Development/Lightamer`），首行必须是 `GO / N issue` 或 `NO-GO / N issue` 之一，
后接逐条 issue（编号、位置、证据、严重度、建议改法）。

## 硬红线（违反即评审作废）

1. 上游参考**只允许**只读 `/Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master` 的
   `git show 0217b5f1d5:<path>` / `rev-parse` / `ls-tree` / `grep`。**严禁触碰 `/Volumes/UNITEK/Documents/Development/darktable`
   与任何 `darktamer` 路径**（读、列目录都不许）。
2. 隔离白名单：**禁读**本 lane 的执行日志、prompt（含本任务书之外的任何 prompt）、tmp、shell 历史；只读设计文档与源码证据
   （`waves/B81-REPORT.md`、`waves/B81-prompt.md` 任务书、`crates/lightamer-iop-traits/src/{image,module}.rs`、
   `crates/lightamer-decode/src/{pipe,image,exif,raster}.rs`、`crates/lightamer-pipeline/src/cache.rs`、
   `crates/lightamer-iop-color/src/modules/temperature/mod.rs`、`apps/lightamer-cli/src/develop_probe.rs`、
   `.work/gsd/phases/rust-core/PLAN-AMENDMENTS.md` A-36 节）。只许**只读**复核（读文件、`git show/diff`、`grep`、`wc`；
   不许 `cargo build/test/check`，不许写任何文件除 `B81-design-review.log` 本身）。
3. **禁止读图**：你是云端模型，任何 PNG / JPG / 截图一律不读。本批无图可读。
4. 严禁触碰 `/Volumes/UNITEK/Cloud Drive/`、用户照片库（样张目录也不许列）、任何凭据文件；不许 `git push`；不许改任何文件。
5. 任何 Python 调用走 `uv run python3`，严禁裸 `python3`。

## 评审对象摘要（以 `B81-REPORT.md` §1 原文为准，不要信本摘要的一面之词）

- Q1 选丙：`ExifStr<const N>` 定长数组（64/64/128），`Copy` 保留；称 `ImageInfo::new` 136 处、字面量 50 处、按值 162 处、70 文件。
- Q2：`pipe_image` 签名不变（`RawMetadata` 增 `Option` 字段）；栅格路新 `pipe_image_for_raster(&RasterImage, &Path)`。
- Q3：`exif.cc` 可读分支照抄 + makernote 分支纯函数保留公式/抽取喂 `None`；baseline ±10 在填值层，bias ±5 / hilite −1..4 在 B8-2 消费点。
- Q4：`fn image_defaults(&self, image: &ImageInfo, first_instance: bool) -> ImageDefaults`，默认空表 + `false`；`commit` 不动。
- Q5：唯一消费点 `develop_probe.rs::temperature_params` 改走钩子，逐字节不变。
- Q6：`mix_image` 追加 `ExifFacts` 逐字段折；`RawFacts` 比较/哈希零改。

## 评审重点（逐项给结论，引用源码行号，不要只抄设计）

1. 上游锚点是否属实：`imageop.c` reload 顺序（设计称任务书顺序写反）、`exposure.c:345-381`、`lens.cc:3813-3837`、
   `temperature.c:1615-1745`、`image.c` 初值（crop=1.0？bias 哨兵？）、`exif.cc` 各段行号是否对得上 `0217b5f1d5`。
2. Q1：调用点数字是否属实（独立复数）；丙方案的容量/截断/比较语义有无漏洞；甲乙否决理由是否成立。
3. Q2：`RawMetadata` 扩展 vs 签名变更的权衡；栅格路 `&Path` 按需读 EXIF 是否与现有 `read_exif` 适配面（JPEG/RAF/容错语义）一致。
4. Q3：可读/不可读划分是否准确（kamadak-exif 0.6.2 的 Tag/Value/In 面：标准标签、SRATIONAL、DNG 私有标签原生 `Tag(Context::Tiff, n)`、
   SubImage1 `In(1)`）；钳制分层（baseline 填值层 vs bias/hilite 消费点）与上游是否一致且单点；哨兵 `-FLT_MAX` 表达。
5. Q4：签名对象安全性、默认语义（`enabled=false` 对不实现模块的含义）、`first_instance` 定义与 `dt_iop_is_first_instance` 的对应、
   缺工作流上下文是否真不影响本批行为等价。
6. Q5/Q6：temperature 接线是否真能逐字节等价（除法顺序、收窄、非 RAW 空表）；缓存键追加是否破坏既有键稳定性（旧键是否漂移——设计称追加在后，
   判这句话对 FNV 链式 mix 是否成立）；`RawFacts` 零改是否可实现（`ImageInfo` 加字段对 50 处字面量的影响——设计是否漏了这笔改动量）。
7. 红线冲突：设计有无违反任务书 §0（四 crate 模块名、引擎不消费、桩不动、零新依赖、持久化零变化）之处；有则判 NO-GO 并指明。

判 GO 的标准：上述 7 项无 error 级问题（minor 可带进实现修）。判 NO-GO：任一 error，或设计与任务书红线冲突。
首行格式示例：`GO / 3 issue` 或 `NO-GO / 2 issue`。时间盒：30 分钟内交 log。
