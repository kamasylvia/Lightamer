# UP1d 报告：解码填值追到 `679d594f5d`（行号重钉）

lane UP1-d（omp）。HEAD 起点 `e9e3d96e`（塔台 UP1-c 记账提交，已亲核；
工作树里 `waves/` 下塔台未提交的改动未碰）。
上游基线 `679d594f5d`（`Lightamer-rust-spike/refs/dt-master` 的 `HEAD`，
只读；`github/master` 未读；`darktable`/`darktamer` 工作树未读）。
行号无前缀指新钉下的文件。全程只读两张索尼 ARW
（`7RM5-LosslessCompressedLarge.ARW`、`ColorChecker.ARW`）；
用户照片库未读未列，`Cloud Drive` 下未写一个字。

结论：解码填值路在两个版本之间**零行为变化**——`imageio_rawspeed.cc`
的 67 行差（48+/19-）全是互斥锁重构 + sRAW 四处 OpenMP 调度参数 +
头文件 include；`image.c` 的差全是数据库/缩略图/导入界面的新增函数
与 DNG 新字段；`exif.cc` 的 `linear_response_limit` 腿只动了一处
debug 打印 flag。本波 = 行号引用重钉到基线（`pipe.rs` 12 处〔含模块
pin 标注行〕+ `cie_tables.rs` 文件头 1 处，
`cie_colorimetric_tables.c` 经 diff 亲验零改动），逻辑零改动，
`RawFacts` 零改动，零新增测试（§四说明），全套总数与上一段持平。

## 一、逐字段对照表（`RawFacts` 每个字段一行）

读法：`git diff release-5.7.0 679d594f5d -- <路径>` 逐 hunk 读；
填值腿的旧代码与基线代码逐行比对（§二列出差的全部内容）。
「旧行」= B3-0b 报告 §2 引用的 5.7.0 行号（`pipe.rs` 的引用与之一致，
已逐条核对）；「基线行」= `git show 679d594f5d:<路径>` 亲核。

| 字段 | 现在怎么填（旧行） | 基线对应行 | 变了没有 | 归类 |
|---|---|---|---|---|
| `black` | 分离 2x2 有则用、无则标量复四份、负值钳 0（`imageio_rawspeed.cc:219-245`） | `:248-274`（黑块逐行 verbatim：`calculateBlackAreas` 强制、2x2 拷、`blackLevel==-1` 均值回填） | 没变（+29 行平移） | 只改行号 |
| `white` | `white_level` 原样、缺席 65535（`:220`）；HDR 且位型 `0x3F800000` 改写 1（`:287-288`） | `:249`（`value_or` 同式）；`:316-317`（magic 同式） | 没变 | 只改行号 |
| `wb` | `white_balance` 原样、缺席全 0，不归一化（`:256-264`） | `:285-293`（`wbCoeffs` 有则拷、无则 0，同式） | 没变 | 只改行号 |
| `xyz_to_cam_d65` / `cam_to_xyz_d65` | 直传 + `f64` 逆（B3-0b 表 `:265-275` 4x3 循环；`pipe.rs` 无行内引用） | `:294-304`（`msize` 循环同式，第 4 行补 0 同式） | 没变 | 只改行号（报告表；代码无引用可改） |
| `cfa` | `is_xtrans`→36 格、`2x2`→Bayer 前 4 格、异形拒绝（`:354-380`） | `:383-409`（`getDcrawFilter` + uncrop + `filters==9` X-Trans 臂，同式） | 没变 | 只改行号 |
| `crop_x` / `crop_y` | `crop.left/top`（B3-0b 表 `:304-305`） | `:332-334`（`cropTL` 声明 + 两赋值，同式） | 没变 | 只改行号（报告表；代码无引用可改） |
| `p_width` / `p_height` | `width/height` 裁后（B3-0b 表 `:311-312`） | `:340-341`（`width-crop_x-crop_right` 同式） | 没变 | 只改行号（报告表；代码无引用可改） |
| `linear_response_limit` | 恒 `1.0`（`image.c:2238` `dt_image_init` 默认；`exif.cc:925` 覆盖未读） | `image.c:2628`（仍 `1.0f`）；`exif.cc:1063`（赋值同式） | 没变 | 只改行号 |
| `hdr` | `mosaic_kind == F32`（`:280-282`） | `:309-311`（`TYPE_FLOAT32 → DT_IMAGE_HDR` 同式） | 没变 | 只改行号（代码无引用可改；B3-0b 表行） |
| `four_bayer` | dcraw 字命中 8 魔法值（`imageio_common.h:32-40`；装配点旧 `:358`） | 宏 `:32-40`（该区零改动）；装配点 `:387-388`（同式） | 没变 | 只改行号（宏行号不动，装配点报告表） |
| `s_raw` / `monochrome` | 恒 false：非 CFA 整单拒绝（`!isCFA` 进 sraw 旧 `:317-322`；`_sraw` 定义旧 `:495`；`cpp==1` 置 MONOCHROME 旧 `:523-524`） | `!isCFA` `:346-350`；`_sraw` 定义 `:524`；`cpp==1` 置位 `:552-553`（三处同式） | 没变 | 只改行号（`pipe.rs:157` 的 `:495`→`:524`；其余报告表） |
| `monochrome_bayer` | 恒 false：loader 永不置（`demosaic.c:1588` 运行时置） | `demosaic.c:1967`（同一 GUI 回调，置位/清除两行 verbatim） | 没变 | 只改行号 |
| `load_ok` | 恒 true（`temperature.c:209` 仅非 OK/CACHE_FULL 判失败） | `temperature.c:239`（`_ignore_missing_wb` 条件同式） | 没变 | 只改行号 |
| `camera_missing_sample` | shim 查 `supportStatus`（旧 `:419-424` / `:613-618`） | `:448-453` / `:642-647`（`SupportedNoSamples` 判同式） | 没变 | 只改行号（报告表；代码无引用可改） |

## 二、上游差中与填值有关的部分（归类：无一条跟）

`imageio_rawspeed.cc`（67 行差 48+/19-，`git diff` 全文已读）：

1. `#include <mutex>` + 文件级 `_mutex_guard` RAII 类（~25 行）→ 线程 disciplines，不跟。
2. `dt_rawspeed_load_meta` 改 `std::call_once`（`meta_once`）→ 线程 disciplines，不跟。
3. `readFile` 加锁域收窄到读调用本身（`_mutex_guard` 局部）→ 线程 disciplines，不跟。
4. sRAW 四处 `DT_OMP_PRAGMA(parallel for ...)` 加 `num_threads(darktable.num_openmp_threads)` → OpenMP 调度参数，结果同值；且 sRAW 路我们整单拒绝 → 双重不跟。

`image.c`（约 490 行差，hunk 头 16 个，全读）：

5. `dt_image_init` 新增：`dng_forward_matrix` 无效标记、`profile_hsm_*`、`dng_baseline_exposure`、`has_dng_noise_profile`、`camera_ratio_d/n`、`dng_gain_maps_opcode3`、`exif_shading_compensation` → 全 DNG/新功能字段；我们填的五处（黑/白默认、`linear_response_limit=1.0f`、wb NAN）逐行未动 → 不跟。
6. 其余 15 个 hunks：`dtdata` 边车、缩略图 DB 函数群、导入 XMP 偏好、重命名/本地拷贝 → 界面/数据库，不跟。

`exif.cc`（`_check_linear_response_limit` 单独看过）：

7. 函数体除 `dt_print` 加 `DT_DEBUG_VERBOSE` flag 外逐行相同（旧 `:921-932` → 基线 `:1059-1070`）→ debug 打印，不跟。

`image.h`（读 diff）：

8. 新 flag `DT_IMAGE_AI_DENOISED`（`1<<21`，导入时从 `Xmp.darktable.neural_restore` 派生）、`DT_IMAGE_FOREIGN_XMP_APPLIED`（`1<<22`）→ 新导入标记，无解码填值消费者（`RawFacts` 无对应字段；A7R5 ARW 不带该 XMP）；是否入 `RawFacts` 属 demosaic/denoise 波的消费侧决定，本波按「新功能字段」不跟，已记录。
9. DNG 新字段（`dng_forward_matrix`、`dng_noise_a/b`、panasonic 校正、`has_gainmap`）→ DNG 域，A-27 不跟；增益图本就不做（A-27）。
10. 余部已扫声明：`imageio_common.h` 的 +7（`dt_imageio_pq_light_level` 声明，非宏区）、`temperature.c` 679 行差、`demosaic.c` 651 行差、`exif.cc` 其余 hunks——本波核对了填值引用的读点（`temperature.c:239`、`demosaic.c:1967` 体零改仅平移），余部由复审独立扫完（DNG 域/GUI/OpenCL，无填值影响；见复审日志 c、M4）。本节标题收窄为「与填值有关的部分」，不再声称枚举上游全部差量。

## 三、三个布尔（基线置法 vs 我们填法）

去马赛克的 process 读 `four_bayer` 与 mono_sraw 对（`demosaic.c:323-324`
`_demosaic_full` 经 process `:831` 调用、`process` 内 `:833/:835` 经
`dt_image_is_mono_sraw` 即 `S_RAW+MONOCHROME` 双旗）；`monochrome_bayer`
的读点在 GUI（`:1847` 经 `dt_image_is_monochrome`）。
读法：基线 `git show` 亲核行号，条件逐字抄。

**`four_bayer`（`DT_IMAGE_4BAYER`）。**
基线置法：`imageio_rawspeed.cc:387-388`，`if(FILTERS_ARE_4BAYER(img->buf_dsc.filters)) img->flags |= DT_IMAGE_4BAYER;`
其中 `filters` 是 `:383-385` 经 `dt_rawspeed_crop_dcraw_filters(getDcrawFilter(), cropTL)` uncrop 后的字，
宏定义 `imageio_common.h:32-40`（8 个魔法字，两版逐字相同）。
我们填法：`is_four_bayer(meta.cfa_dcraw_filter)`，8 字逐字一致（`FOUR_BAYER_FILTERS`），
`four_bayer_words_match_upstream` 钉死（含 A7R5 `0x94949494` 否定）。
已知差：我们未做 uncrop（B3-0b §9#8，两样本偏移 `(0,0)` 故一致；非零偏移机身另案，
需与 oracle 对齐）——两版之间上游该处未变，故本波不改。
注：`imageio_libraw.c:799-801`（旧 `:525-527`）有同宏置位；镜像路只有
rawspeed，该置位点不属本波范围。

**`monochrome` + `s_raw`（`DT_IMAGE_S_RAW` / `DT_IMAGE_MONOCHROME`）。**
基线置法（loader 路）：`!isCFA` 进 `_sraw`（`:346-350`）；`_sraw` 内 `:531`
置 `S_RAW`，`:552-553` 仅 `cpp==1` 置 `MONOCHROME`（多分量 sRAW 只置
`S_RAW` 不置 `MONOCHROME`）。第二置位点 `exif.cc:3105`（旧 `:2319`）：
`dt_exif_img_check_additional_tags` 内 `(spp==1)&&(phi==34892)` 置
`MONOCHROME`——整段包在 `if(DNGVersion)` 内（`:3067`），DNG 专用；
A7R5 ARW 无 DNGVersion 且 phi=32803（CFA），双重不触发；两版逐行同式。
我们填法：`s_raw=false, monochrome=false` 恒值 + `pipe_image` 整单拒绝
（`!is_cfa` 拒非 CFA 在先，`cpp != 1` 拒多分量在后——两守卫重叠：
多分量非 CFA 落第一守卫；CFA + `cpp!=1` 属 incoherent 输入）。
拒绝点 = `pipe.rs` 的 `pipe_image` 入口两守卫（`UnsupportedFormat`），
`pipe_image_refuses_non_cfa_and_multi_component` 用合成数据钉死。
语义对账：凡能上游置 `S_RAW`/`MONOCHROME` 的输入（非 CFA 经 `_sraw`、
DNG 单色经 exif 腿）都过不了 `pipe_image` 的守卫（ARW 连 exif 腿都不进）；
故恒 false 与拒绝守卫合起来 = 上游语义在单通道入口下的正确投影，无需改。

**`monochrome_bayer`（`DT_IMAGE_MONOCHROME_BAYER`）。**
基线置法：唯一置位点 `demosaic.c:1967`（清除 `:1969`），位于 demosaic
面板方法切换的 GTK 回调内（`monomode != was_monomode` 才写库）；
两个 loader（rawspeed/libraw）全文件零置位（`grep MONOCHROME_BAYER`
只命中该回调 + 读点）。
我们填法：恒 false（「loader 永不置」注释已重钉 `:1967`）。
demosaic 波若实现单色直通方法，由它在运行时置，本波无动作。

## 四、测试

归到「跟」的改动 0 条 → 按任务书规则新增测试 0 个。
三个布尔已有覆盖：`pipe_input_matches_metadata_on_both_arw`
断言两 ARW 的 `hdr/four_bayer/s_raw/monochrome/monochrome_bayer`
全 false + `load_ok` 真；`pipe_image_refuses_non_cfa_and_multi_component`
用合成数据钉死两拒绝守卫；`four_bayer_words_match_upstream` 钉死 8 魔法字。
无样张缺口：A-27 之外的机型（X-Trans、四拜耳真机）仍无样张，
`four_bayer` 真分支除魔法字单元测试外无端到端覆盖（B3-0b 既有状态，未变）。

## 五、验收（命令与输出）

- machine-guard（构建前）：`Scripts/machine-guard.sh` →
  `GUARD PASS (heavy=0 free=64% swap=?M disk=?GB)`。
- 全套：`cargo test --workspace --locked --no-fail-fast -j6` → `EXIT=0`，
  `passed=913 failed=0 ignored=8`（上一段 UP1-c 终值 913 + 新增 0；§四依据）。
  首轮 613s（输出经 `tail`，总数由第二轮落盘日志 `/tmp/up1d-test.log` 取数 168s；
  日志按纪律删除，数字以本报告为准）。
- 六 lint：`CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` → `EXIT=0`（48s）。
- 文档：`RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` → 0 警告。
- `cargo fmt --all --check` → 0。
- `cargo xtask layers` → `OK: 30 crates, no layering violations`；
  `check-order-sync` → `OK (97 modules, fixture .../dt-order-679d594f5d.json)`；
  `check-no-iop-names` → `OK (97 names, 4 roots clean)`。
- `cargo deny check` → `EXIT=0`（`advisories ok, bans ok, licenses ok, sources ok`；终端代理在，直取公告库）。
- 五演示脚本逐个退出 0（顺序跑，单重活）：`rust-session-demo.sh` /
  `rust-history-demo.sh` / `rust-render-demo.sh` / `rust-decode-demo.sh` /
  `rust-stream-demo.sh` 皆 `demo: ALL GREEN`，无「测不准」、无守卫拦截。
- 对照架（`LIGHTAMER_DT_REF=<refs/dt-master>` 只读）：
  `tools/extract.sh {rawprepare,hotpixels,temperature,highlights} --check`
  全 `OK`（本波未碰对照架）。
- 引文门：`git grep -n 'release-5\.7\.0' -- crates/lightamer-decode crates/lightamer-iop-color` →
  零命中（exit 1）。
- 路径门（收口要求，squash 落定后复核 `git show --name-only` 闭门）：
  终态单提交只含 `crates/lightamer-decode/src/pipe.rs`、
  `crates/lightamer-iop-color/src/modules/temperature/cie_tables.rs`、
  `.work/gsd/phases/rust-core/waves/UP1d-REPORT.md`、
  `.work/gsd/phases/rust-core/waves/UP1d-review.log`。
  `Cargo.lock` 零改动（`git diff --stat` 无该文件），零新增依赖。


## 六、复审

- 自审：`omp -p` 只读实例（产物隔离：`git diff e9e3d96e..HEAD -- crates/` +
  本报告 + 上游对行；未构建/测试/编辑；唯一写动作 = 复审日志本身），
  结论见 `waves/UP1d-review.log`（HEAD=`adf306be` 时刻），结论头
  `PASS / 1 error + 5 minor`。日志一个字未改。
- E1（路径门前瞻误写）→ §五改述为收口要求，squash 后实测闭门（见本节末）。
- M1（三处数字）→ 结论段 57→67（48+/19-）、§二 hunk 15→16（#6 余部 14→15）、
  「12 处 + pin 标注」→「12 处〔含 pin 行〕」。
- M2（exif 旧范围 off-by-one）→ §二#7 更正 `:921-932`（`:921` 为声明行，已亲验）。
- M3（§三四瑕疵）→ 补 `exif.cc:3105`（旧 `:2319`）DNG 门内第二置位点 +
  ARW 双重不触发论证（无 DNGVersion + phi=32803≠34892）；§三引言精确化为
  process 读 four_bayer + mono_sraw 对（`:323-324/:833/:835`，
  **此处部分驳回复审**：复审称 demosaic 对 S_RAW/plain-MONOCHROME 零读取，
  实为经 `dt_image_is_mono_sraw` 辅助读取，有据 §三引言）；
  `monochrome_bayer` 读点订正为 GUI（`:1847`）；补 libraw 注
  （基线 `:799-801`，旧 `:525-527`）；守卫语义改述（重叠 + incoherent）。
- M4（§二标题过宽）→ 收窄为「与填值有关的部分」+ #10 余部已扫声明。
- M5（数字无留存证据）→ 收口批重跑全套复核 913（本节末），日志仍按纪律删除、
  数字以本报告为准；下波保留落盘日志至收口的建议记 §七。
- 观察段（temperature `:1541` 第二 load_status 读点）：两版同式、GUI 面，
  无动作（归 B3-0b 域）。
- 收口重跑（报告文案修后，代码零触碰）：全套 → EXIT=0，
  passed=913 failed=0 ignored=8（与修前同值）；六 lint EXIT=0；
  `cargo doc` 零警告；`cargo fmt --check` 0；五演示全 `demo: ALL GREEN`。
  路径门复核：squash 后 `git show --name-only HEAD` = 四文件（§五）。

## 七、没做的 / 偏离

1. 零新增测试（§四依据：0 条跟进改动；总数门 = 与上一段持平 913）。
2. B3-0b §9#7（12 元颜色矩阵整体 None）与 #8（dcraw 未 uncrop）仍挂账：
   两版之间上游对应代码未变，不属本波范围。
3. `DT_IMAGE_AI_DENOISED` 是否入 `RawFacts`：留给消费波决定（§二#8）。
4. 报告/日志路径：任务书说 `waves/`，实际落点
   `.work/gsd/phases/rust-core/waves/`（与 UP1-a/b/c 同）。
5. 落盘测试日志保留至收口的建议（复审 M5）：本波仍按纪律删 `/tmp` 日志；
   下波若要留证，落点改 `waves/` 并在收口提交前删除。
