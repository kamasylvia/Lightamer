# UP1a 报告：对照架换钉 + rawprepare/hotpixels 追到 `679d594f5d`

lane UP1-a（omp）。HEAD 起点 `99abf1db`（已亲核，无塔台后记账提交）。
工作树里塔台未提交的改动（`PLAN-AMENDMENTS.md` 的 A-29 条等）一律未碰。
上游基线从 `release-5.7.0` 换到 `679d594f5d`
（`Lightamer-rust-spike/refs/dt-master` 的 `HEAD`，只读；`github/master`
未读；`darktable`/`darktamer` 工作树未读）。行号无前缀指新钉下的文件。
全程取样只用
`~/Library/Application Support/Lightamer/TestRAW/7RM5-LosslessCompressedLarge.ARW`；
用户照片库未读未列，`Cloud Drive` 下未写一个字。

结论：`rawprepare` 跟了 3 条提交（fma 除法、白点回落、乘法归一化 + 整数黑均值），
`hotpixels` 无像素改动（只换钉 + 重定锚）。对照门断言一行未改，全过。
`--pincheck` 绿：除登记等待的 60 个片段，其余 dt 片段全在 `679d594f5d`。

## 一、归类表（`release-5.7.0..679d594f5d`，两文件共 12 条）

逐条读 `git show` 的 diff 归类。拿不准按「跟」处理：本次无拿不准。

| 提交 | 标题 | 归类 | 依据（读 diff 说的） |
|---|---|---|---|
| `e21cd07382` | Less rawprepare CPU vs OpenCL diffs | 跟 | 动了 CPU 路径：`process` 三腿 `(in-sub)/div` 改 `(in-sub)*div`；`commit` mosaic 腿 `div` 改倒数，非 mosaic 腿归一化改乘法；黑均值 f32 累加改整数 `(2+sum)/4`。后被 `f33906d8bd` 部分替代，但归一化乘法式和整数黑均值留到新钉 |
| `f33906d8bd` | Identical rawprepare output using fma() | 跟（CPU 部分）+ OpenCL（不跟） | CPU：`commit` 数据结构加 `rdiv[4]`，`process` 三腿改倒数估计 + 两次 `fmaf` 精修（正确舍入除法）；OpenCL：`dev_rdiv` 上传 + 核参数加一位，不跟 |
| `56b0ca0081` | rawprepare: fall back to full range when white point is not above black (#22890) | 跟（像素部分）+ 界面（不跟） | 像素：`white <= max(black)` 时白点取 `UINT16_MAX`（`div<=0` 会全黑或反色），缓存的 `raw_white_point` 同取回落值；界面：`white_trouble` 字段 + 提示条 + 进出临界区，不跟（无对应物） |
| `c7d98b58ea` | dng_opcode: apply the GainMap from DNG OpcodeList3 | A-27 不做 | 给线性 DNG 加 OpcodeList3 增益图（`commit` 数据结构加 `gainmap_opcode3` 指针 + `commit`/`process` 两处新腿 + `process_cl` 一处）。阶段 0 只解 A7R5，增益图整族不转写；对照架侧以恒 NULL 桩承载（见 §三） |
| `0ae7ccaf7f` | rawprepare: accept a single DNG GainMap for all photosites | A-27 不做 | 重写 `_check_gain_maps`（单图 1x1 接受 + 四图 2x2 校验 + 日志）。增益图未转写（`flat_field=true` 照旧判错）；对照架片段逐字重抽，`dng_gain_maps=NULL` 桩下恒走 `n_maps==0` 返回 FALSE，与旧片段行为一致 |
| `dcb52f7ffe` | demosaic, rawprepare: do not read and write one image in the GainMap kernel | OpenCL（不跟） | 只动 `process_cl`（增益图核改写 scratch 图再读回，commit message 自述输出逐像素不变）。CPU 零改动 |
| `a9c3f56eac` | Fix module warning messages | 界面（不跟） | `rawprepare.c` 一处：`_image_set_rawcrops` 里 `set_module_trouble_message(self,NULL,NULL,NULL)` 改调 `clear_module_trouble_message`（后者定义即前者传 NULL，语义同）；`pixelpipe_hb.c` 一处纯换行。像素零改动；对照架加一个静默桩（见 §三） |
| `c2dd84a409` | Refactor checkboxes to bauhaus checkboxes | 界面（不跟） | `hotpixels.c`：GUI 结构两字段 `GtkToggleButton*` 改 `GtkWidget*` + `gui_update`/`gui_init` 调整。CPU 腿零改动 |
| `89cd4cef8b` | Fix gui_lock issues in hotpixels and denoiseprofile | 界面（不跟） | `hotpixels.c` 的 `process` 给 `pixels_fixed` 回写加 GUI 临界区 + `draw` 改读局部量。像素零改动；对照架加一对 no-op 桩（见 §四） |
| `fe1b4aa90f` | hotpixels: add an OpenCL code path | OpenCL（不跟） | 纯增：`#include opencl.h` + global 结构 + `process_cl` + `init/cleanup_global`，`process` 本体零改动（104 增 0 删） |
| `f30f439fd8` | Fix hotpixel count reporting | 界面（不跟） | 只动 `draw`（`g->pixels_fixed` 改读局部量 + 函数改名 `_draw`）。CPU 腿零改动 |
| `bf9320a523` | desktop file: fix StartupWMClass to match actual app_id | 无关（日志 artefact） | 本体只改桌面文件。`git log -- <两文件>` 列出它是因为参考克隆在该提交处 graft/shallow（`bf9320a523~1` 非法），`diff-tree --name-only` 为空、net diff 无其内容，属路径过滤假阳性 |

塔台预期（hotpixels 只有界面和 OpenCL 改动）与读 diff 结果一致。

## 二、换钉子基础设施

- 清单每行自带版本（`repo|rev|path|blob|ranges|dest[|pending=<波次>]`）。
  规矩写进 `crates/lightamer-oracle/README.md`「Re-pinning」节：**片段换钉
  当且仅当两钉下逐字节相同、或消费它的模块同波一起换**。`rs` 行钉的是
  rawspeed，不参与 dt 钉检查。
- `tools/extract.sh --pins`：列全部版本及片段数（先按版本，再按模块×版本）。
- `tools/extract.sh --pincheck`：断言除 `pending=` 登记外其余 dt 行全在
  `NEW_PIN=679d594f5d`，否则逐行报错退出 1。本波输出：
  `PINCHECK OK: all non-waiting dt fragments at 679d594f5d`。
- `--pins` 输出（本波终态）：
  ```
  fragments by version:
    dt|679d594f5d: 25
    dt|release-5.7.0: 60
    rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
  fragments by module and version:
    highlights|dt|release-5.7.0: 40
    hotpixels|dt|679d594f5d: 11
    hotpixels|dt|release-5.7.0: 1
    rawprepare|dt|679d594f5d: 14
    rawprepare|rs|0c16fee7772594e98897bded01fc31bc3409b4cb: 1
    temperature|dt|release-5.7.0: 19
  ```
- 还在等待的片段（60 个）：`temperature_*` 19 个（`pending=UP1-b`）、
  `highlights_*` 40 个（`pending=UP1-c`）、`pipe_type_enum.inc`
  （`pending=UP1-c`，见下）。
- `pipe_type_enum.inc` 是本波唯一的「共享但文本不同」片段：
  `pixelpipe.h:41-57` 上游重排了对齐和换行（枚举**值**全同：
  EXPORT=1/FULL=2/PREVIEW=4/THUMBNAIL=8），`chain.c` + 三个模块 TU 共用，
  按规矩留在 `release-5.7.0` 等 UP1-c（`MANIFEST.md` 有一行说明）。
  其余共享片段（`piece_cfa`、`pipe_predicates`、`image_predicates`、
  `hotpixels_fcn`、`rawspeed_crop`、`dng_gainmap_struct`）两钉逐字节相同，
  已随消费模块换钉（内容零变化，`git diff upstream/` 只动 8 个文件）。

## 三、rawprepare 跟到 `679d594f5d`

转写改动（`crates/lightamer-iop-raw/src/modules/rawprepare/mod.rs`）：

- 白点回落（`56b0ca0081`，`:812-819`）：`white <= max(black[4])` 时白点取
  `u16::MAX`，存入 `raw_white_point` 并参与 `div`；提示条无对应物不跟。
- 融合除法（`f33906d8bd`，`:365-370`）：`n=in-sub; q=n*rdiv;
  rem=(-q).mul_add(div,n); out=rem.mul_add(rdiv,q)`，`f32::mul_add`
  单步对应 `fmaf`，一步未换序；`commit` 加 `rdiv=1/div`（`:828`/`:844`，
  从舍入后的 `div` 回读）。
- 乘法归一化（`e21cd07382`，非 mosaic 腿 `:831-846`）：
  `normalizer=1/65535`，`white/sepi` 改乘法（旧式除法在转写侧已无残留）。
- 整数黑均值（`e21cd07382`，`:848-854`）：`(2+b0+b1+b2+b3)/4` 整数除法，
  与旧 `roundf` 式对一切 u16 输入同值（已推理 + 单测钉 514）。
- 行号锚全改到新钉（含 DESC 的 `flags/group/colorspace` 与测试手算式）；
  文件头 pin 改 `679d594f5d` 并追加 `Modified for Lightamer` 行。

对照架（逐字重抽 + 新桩）：

- `rawprepare_types.inc` 范围加一段：`commit_params` 新引用
  `dt_iop_rawprepare_gui_data_t`，按 hotpixels 先例把 GUI 结构逐字纳入
  （纯类型，`57-64`）。
- 新桩 5 个（`stubs.c` + `dt_shim.h` 声明 + README 行为替身表 4 行）：
  `dt_iop_clear_module_trouble_message`（静默）、GUI 临界区一对（no-op，
  调前恒短路，链接用）、`dt_dng_gain_map_opcode3`（恒 NULL：ARW 无
  OpcodeList3 图）、`dt_dng_gain_map_apply`（`abort()`，指针恒 NULL 不可达）。
  另加 `guint` 与 `DT_DEBUG_IMAGEIO=1<<18` 词汇（值抄上游注出处）。
- 无新增结构体字段：`piece->enabled`/`piece->colors` 替身里本来就有。

期望值变化：无。白点回落只在 `white<=max(black)` 触发，对照门全用
`white=15360/black=512` 类正常值；fma 式在黑/白/半量三点与旧除法逐位同
（开工前 `rustc` 单步探针亲测，探针已删）。

## 四、hotpixels 跟到 `679d594f5d`

- CPU 三腿（bayer/mono/xtrans）、`commit`、`reload_defaults`、参数/提交两
  结构：新旧两钉**逐字节相同**（`cmp` 亲核），转写零改动，只重定锚
  （腿内锚点一律 +6，两端亲核；DESC 三函数新行号亲核）。
- 对照架重抽：`process` 多两行 GUI 临界区（`89cd4cef8b`），GUI 结构两字段
  改 `GtkWidget*`（`c2dd84a409`），`pipe` 尾少两空行；其余字节不动。
- `MANIFEST.md` 的 hotpixels「不抽」行追加 OpenCL 路径说明
  （`fe1b4aa90f` 新增的 `process_cl`/`init_global`/`cleanup_global`/global 结构）。

## 五、没动等后波的

- `highlights` 用的 `lch.c`、`inpaint.c`：两钉 `git diff` 为空（连空白都无），
  留在 `release-5.7.0` 等 UP1-c（消费者未动，按规矩不动）。
- `temperature`/`highlights` 片段与对照门：字节与断言全未动，照旧过。

## 六、对照门结论

- rawprepare：10 测试/19 道门全过，`max_abs` 可读行全 0（`--nocapture` 亲测；
  4 行被测试状态行截断半行，其测试本身过）。
- hotpixels：12 测试/19 道门全过，`max_abs` 可读行全 0（同上口径）。
- temperature：`temperature_oracle` 12 过；`temperature_chain_oracle` 1 过。
  片段与断言全未动（`--check` 19/19）。
- highlights：`highlights_oracle` 主二进制 12 过；链门
  （`highlights_chain_oracle` 2、`chain_late` 1、`chain_laplacian` 1、
  `tiling_laplacian` 2）全过。片段与断言全未动（`--check` 40/40）。
- 对照门断言一行未改：提交内无 `tests/` 路径（终稿 `git show --name-only` 全文见 §八）。

## 七、新增测试清单

- `white_at_or_below_black_falls_back_to_full_range`（rawprepare 单测）：
  白点 100/520（≤ 黑位最大值 520）回落 `u16::MAX` + `div`/`rdiv` 精确值；
  521 不回落。全套总数 = 895 + 1 = 896。
- 其余为既有测试的改值（非新增）：rawprepare 两处手算像素改 fma 式、
  `missing_keys` 加 `rdiv` 精确断言。对照门断言一行未改。

## 八、验收清单（命令与输出）

- 机器守卫：`Scripts/machine-guard.sh` → 起工/全套前/重跑前/lint 前四次全
  `GUARD PASS (heavy=0 …)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → exit 0，
  `passed=896 failed=0 ignored=8`（895 + 新增 1；107 个 `ok` 行；
  `/tmp/up1a_suite.log` 采集：重跑轮 180s，前一轮 1044s 同绿）。
- 门数值：两对照二进制 `--nocapture`（exit 0/0），38 行门输出 max_abs 全 0
  （4 行截断半行，测试本身过）。
- `--check`（`LIGHTAMER_DT_REF` 指向参考克隆）：rawprepare 15、hotpixels 12、
  temperature 19、highlights 40，全 OK。`--pins` 见 §二；`--pincheck` OK。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked
  -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing
  -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic
  -D clippy::todo -D clippy::unimplemented` → exit 0，warning/error 行 0。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
  → exit 0，warning/error 行 0。
- 格式：`cargo fmt --all --check` → 过。
- 分层/同步/命名：`cargo xtask layers`（30 crates 无违反）、
  `check-order-sync`（97 模块 OK）、`check-no-iop-names`（97 名，4 roots clean）。
- 许可：`cargo deny check`（终端代理在）→ exit 0，
  advisories/bans/licenses/sources 全 ok。
- 五演示：`Scripts/rust-{session,history,render,decode,stream}-demo.sh`
  → exit 0 ×5，无测不准，守卫全 `GUARD PASS`（free 45-61%）。
- 第二轮（复审修完后重跑）：全套 exit 0（896/0/8，107 ok 行）；
  六 lint exit 0 零警告；文档 exit 0 零警告；`fmt --check` 过；
  五演示 exit 0 ×5 无测不准；四模块 `--check` 15/12/19/40 全 OK；
  `--pincheck` OK。
- 终稿 `git show --name-only HEAD` 全文（19 文件，无 `tests/`/`Cargo` 路径，
  无塔台文件）：
  ```
  .work/gsd/phases/rust-core/waves/UP1a-REPORT.md
  .work/gsd/phases/rust-core/waves/UP1a-review.log
  NOTICE
  crates/README.md
  crates/lightamer-iop-raw/src/modules/hotpixels/mod.rs
  crates/lightamer-iop-raw/src/modules/rawprepare/mod.rs
  crates/lightamer-oracle/README.md
  crates/lightamer-oracle/stubs/dt_shim.h
  crates/lightamer-oracle/stubs/stubs.c
  crates/lightamer-oracle/tools/extract.sh
  crates/lightamer-oracle/upstream/MANIFEST.md
  crates/lightamer-oracle/upstream/hotpixels_pipe.inc
  crates/lightamer-oracle/upstream/hotpixels_process.inc
  crates/lightamer-oracle/upstream/hotpixels_types.inc
  crates/lightamer-oracle/upstream/rawprepare_commit.inc
  crates/lightamer-oracle/upstream/rawprepare_gainmaps.inc
  crates/lightamer-oracle/upstream/rawprepare_process.inc
  crates/lightamer-oracle/upstream/rawprepare_rawcrops.inc
  crates/lightamer-oracle/upstream/rawprepare_types.inc
  ```

## 九、复审

- 结论头：`PASS / 1 error + 3 minor`（`waves/UP1a-review.log`，只读自审：
  9 个片段手工重抽逐字节 + 17 组共享字节恒等 + 12 条归类逐条核 + 转写逐行对；
  日志一个字未改）。
- E1（MANIFEST gainmaps 行范围）：MANIFEST 写 `705-726,728-795`，漏了两函数间
  727 空行，与清单 `705-795`/提交字节差一字节。修法：MANIFEST 改 `705-795`
  （改文档不改脚本；`--check` 走清单不受影响）。
- M1（`--pins` 模块列表硬编码）：模块列表改从 `manifest_for` 的 case 标签派生
  + 总数门（86 行）。正反测皆过（坏标签 → `want 86`，exit 1）。
- M2（`--pincheck` 不校验等待值）：等待标记收紧为允许集
  `pending=UP1-b|pending=UP1-c`，未知值逐行报错 exit 1（坏值 41 行全炸）。
  UP1-c 收尾再收紧为零 pending。
- M3（§六交叉引用悬空）：§六措辞已改 + §八贴终稿 `git show --name-only` 全文。
- 修完重跑：全套/lint/文档/五演示/四模块 `--check`（第二轮记录见 §八）。

## 十、纪律外与遗留说明

- `crates/README.md` 只动了对照架行（第 42 行）。同文件第 57 行（C/C++
  边界表）仍写 `release-5.7.0`，按纪律未动，UP1-c 单钉后再刷。
- `docs/LICENSE-AUDIT.md`、`docs/ORACLE-BASELINE.md` 不在纪律路径内，未动。
- `lightamer-decode/src/pipe.rs` 的 `imageio_rawspeed.cc @ release-5.7.0`
  锚是解码 crate 自己的转写锚，不属本波 iop 范围，未动。
- 越界：无（`git show --name-only` 见提交；塔台的 `PLAN-AMENDMENTS.md`
  未碰，未提交）。
- 教训：`cargo fmt -- <文件>` 不走包配置，会把无关代码重排成另一 fixpoint；
  本波误触后回退重做，以后只用 `cargo fmt -p/--all`（写模式）和
  `--check`（只读）。
