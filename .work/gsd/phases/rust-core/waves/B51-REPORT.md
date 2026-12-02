# B5-1 报告：colorin（相机矩阵 → 工作空间）

日期 2026-12-02。lane B5-1（omp）。基线 `679d594f5d`；起点 HEAD `23ae24b6`。

## 0. 结论

- 对照架新增 `colorin`：`colorin.c` 的 CPU 路径、参数/提交、`colorspaces.c`
  的档案机器、`iop_profile.c` 的 profile-info 全在 `679d594f5d` 上逐字抽取；
  界面、OpenCL、`legacy_params`、显示/软打样注册表、DNG look 表不抽。
- Rust 转写落在 `lightamer-iop-color::modules::colorin`，共享数学在
  `lightamer-color`（`matrix`/`lab`/`profile`）。默认链的相机矩阵路
  **逐位相等**：真 ARW 六块 256×256、合成纯色/渐变/三原色三补色全
  `max_abs = 0`。
- ICC 路：显式 sRGB `.icc` 与 DNG 嵌入矩阵（EMBEDDED_MATRIX）各一例过门；
  前者逐位 0（`max_abs=0`，见 §4），后者逐位 0。
- 分块/流式：模块级强制分块（带偏移）逐字节等于整帧；管线流式逐字节等于
  整帧。规划器的 no-gain 门（上游 2.2）按上游行为不切 factor 2 的模块。
- 六模块链 `rawprepare → temperature → highlights → hotpixels → demosaic →
  colorin` 四块真瓦片对上游逐位 0。
- lcms2 链的是系统 Homebrew `little-cms2` 2.19，与对照架同一 dylib。

## 1. 对照架加了什么

`crates/lightamer-oracle`：

- 新片段 43 行（`tools/extract.sh colorin`，全部 `679d594f5d`）：
  - `colorin.c`：参数/数据 struct、flags/colorspace 回调、
    `_lookup_hsm`/`_srgb_to_linear`/`_linear_to_srgb`/`_process_dng_look`、
    `_commit_hsm`、`lerp_lut`/`_lerp_lut`/`_apply_tone_curves`、
    `_apply_blue_mapping`、cmatrix fast/bm/proper 三条、
    `process_lcms2_bm`/`process_lcms2_proper`、`_process_rgb_matrix`、
    `process`、`commit_params`、`init_pipe`/`cleanup_pipe`。
  - `colorspaces.c`：D65/原色常量、矩阵/TRC 提取、Lab/预量化/传递曲线/
    档案构造、XYZ/线性/ProPhoto 档案、XYZ 矩阵档案、档案 I/O、名字相等、
    注册表查找、原色/白点读取。
  - `iop_profile.c`：非矩阵标记、LUT 清空、无界拟合、profile-info
    初始化/清理/生成、列表查找/添加、work profile setter。
  - `iop_profile.h` 的 TRC 应用与 decode/encode；`colorspaces_inline_conversions.h`
    的矩阵/Lab/ProPhoto/HSV/xyY；`dttypes.h` 的转置/打包/乘法；
    `math.h` 的向量 min/max/mul/div/clip；`matrices.c` 的 `mat3inv`/`mat3SSEinv`；
    `imageop_math.h` 的 exp 拟合与 processed max；`format.h` 的 WB
    校正/晚校正谓词；`pixelpipe_hb.h` 的 preview/image-final 谓词；
    `darktable.h` 的 `copy_pixel`；`utility.c` 的
    `dt_strlcpy_fixed_to_fixed`。
- 新增 `csrc/colorin_tu.c`（colorin 片段 + 内联转换）、`csrc/colorspaces_tu.c`
  （档案机器 + 空测量矩阵表）、`csrc/iop_profile_tu.c`（profile-info，
  带上游 `fp-contract=fast` pragma）、`csrc/colorin_glue.c`（参数
  fill/read + 内置档案注册表）。`chain.c` 加 colorin 行与
  `oracle_run_color`；`oracle_abi.h` 加 `oracle_color_facts`。
- 行为替身（README 表已登记）：测量矩阵表空表（A7R5 上游无条目，双方同
  走嵌入/标准矩阵回退）；colorin `reload_defaults` 空操作（调用方传显式
  参数）；input-profile 记账 stub；嵌入 ICC 字节经 `ColorFacts.profile`
  （ARW 为 NULL）；lcms2 变换 flags 0 + 每变换一把互斥锁（float 变换不走
  8/16-bit 缓存，字节一致）；`dt_iop_have_required_input_format` 对 4
  通道恒真；`g_file_test` 用 `access`；HDR 传递曲线 stub；DNG look 表
  恒 NULL。

`--check` 六个模块全部 `OK`；`--pincheck` `PINCHECK OK`；`--pins`：
`dt|679d594f5d: 161`、`rs|0c16fee7…: 1`（162 行 manifest，155 个 `.inc`）。

## 2. 转写

`crates/lightamer-color`：

- `matrix.rs`：填充 3×3 转置/乘法/float 逆（`mat3inv`/`mat3SSEinv` 的
  同一表达式顺序）。
- `lab.rs`：XYZ↔Lab（D50）、ProPhoto↔XYZ、Lab↔ProPhoto、RGB→Lab、HSV。
- `profile.rs`：lcms2 档案机制——内置 sRGB/AdobeRGB/linear Rec709/linear
  Rec2020/XYZ/Lab 构造、`create_xyzmatrix_profile`（注意：白点用
  `cmsXYZ2xyY({0.95045471,1,1.08905029})`，不是 `D65xyY` 常量——这是
  逐位门的第一个关键点）、`create_xyzimatrix_profile`、矩阵/TRC 提取
  （输入/输出方向、CLUT 拒绝、线性标记）、profile-info（矩阵、LUT、
  无界拟合、nonlinearlut）、decode/encode RGB、float RGBA 变换。

`crates/lightamer-iop-color/src/modules/colorin/mod.rs`：

- v8 参数：`type`/`filename`/`intent`/`normalize`/`blue_mapping`/
  `type_work`/`filename_work`/`output_rgb`；缺省值与 `$DEFAULT` 一致
  （ENHANCED、PERCEPTUAL、OFF、false、LIN_REC2020、TRUE）。两个文件名字段
  从 params 读 text，但 `ParamsDesc` 暂不列（我们的设置模型还没有 text
  类型；`lightamer-history` 不在本段允许路径）。
- `commit`：按上游分支解析输入档案（ENHANCED/VENDOR/ALTERNATE → 空表 →
  EMBEDDED_ICC → 无嵌入字节 → EMBEDDED_MATRIX → 无 DNG 矩阵 →
  STANDARD_MATRIX → `xyz_to_cam_d65`；FILE 打不开 → linear Rec709；
  SRGB/ADOBERGB/LIN_REC709/LIN_REC2020/XYZ/LAB 内置）；work profile
  解析（失败回退 linear Rec2020）；normalize 档案；矩阵/TRC 或 lcms2
  变换；`rgb_matrix = work.matrix_out * cmatrix`；`rgb_lmatrix`。
- `process`：RGB 矩阵路（tone curves → blue mapping → 矩阵 → 可选
  clip → work encode）、Lab 输出 cmatrix 路（fast/bm/proper）、lcms2
  proper/bm、Lab 输入路；WB 晚校正（`state.temperature`）；`PipeState`
  的 coeffs/maxima 发布与上游 process 同位置。
- 声明：`default/input/output_colorspace` 的**默认**回答都是 RGB（提示词
  写的「进 Raw」与源码不符，按源码）；`type=LAB` / `output_rgb=false` 的
  Lab 输入/输出是每提交的遗留臂。为此在 `IopModule` 加了一条默认方法
  `colorspaces_for(&self, data)`（返回静态声明），协商 `negotiate` 改用它；
  colorin 覆盖为 Lab→RGB / Lab→Lab。静态描述符仍写 RGB→RGB，与上游默认
  回调一致，管线在提交后拿到真实空间。
- 拒绝：DNG forward matrix（facts 不携带）、DNG look 表（facts 不携带）、
  四色 Bayer 需要相机矩阵时、PQ/HLG/P3/ProPhoto/Rec709 gamma/BRG/
  Infrared/Display 等未转写类型。FILE 缺失按上游回退 linear Rec709
  （不是拒绝——v8 没有 DCP 字段，任务书里的「DCP 无文件」在本参数表
  不存在）。

## 3. 矩阵路的逐位结果

命令：`cargo test -p lightamer-iop-color --locked --test colorin_oracle -- --nocapture`。

- 真 ARW 六块 256×256（左上/右上/左下/右下/居中/最亮）：
  `mean_abs=0.000e0 max_abs=0.000e0 in_tol=1.000000`，逐块
  `bitwise=262144/262144`。
- 合成：纯色（三原色/三补色/中灰）与 RG 渐变：同上 `max_abs=0`。
- DNG `5G4A9394-compressed-lossless.DNG` 的 EMBEDDED_MATRIX 路：
  `max_abs=0`。
- 分块（模块级，带 tile 偏移的两条 128 行带 vs 整块）：
  `assert_eq!(whole, stitched)` 通过。

## 4. ICC 路

- 显式 sRGB `.icc`：测试用 lcms2 生成 sRGB v2.4 档案写临时文件，双方都从
  同一文件打开；`add_file_profile` 把它注册进对照架注册表。结果
  `mean_abs=0.000e0 max_abs=0.000e0 in_tol=1.000000`（逐位相等）。
  两侧调同一份系统 lcms2。
- DNG 嵌入矩阵：见 §3，逐位 0。**测试边界**：测试把
  `image.raw.xyz_to_cam_d65` 同一矩阵填给对照架的 `d65_color_matrix`，
  验证的是「两边同一矩阵时 `create_xyzimatrix_profile` 逐位一致」，
  **没有独立解析该 DNG 的 EXIF ColorMatrix2**。管道目前把 rawspeed 的
  D65 矩阵当作嵌入矩阵事实（`RawFacts.xyz_to_cam_d65`），darktable 的
  EXIF `d65_color_matrix` 只多 AnalogBalance/CameraCalibration/illuminant
  适应；语料 DNG 上两者是否逐位同源未独立验证。这是登记过的近似与测试
  边界，不是完整 EXIF 路。
- DNG look 表：本管道不携带 HSM 事实，`TYPE_DNG_LOOK` 在 commit 拒绝；
  该 DNG 是否带 look 表未解析（未做，见 §11）。

## 5. lcms2 链接身份

`otool -L target/debug/build/lightamer-iop-color/*/out/colorin_oracle-*`：

```
/opt/homebrew/opt/little-cms2/lib/liblcms2.2.dylib (compatibility version 3.0.0, current version 3.18.0)
```

`pkg-config --modversion lcms2` → `2.19`；`pkg-config --libs lcms2` →
`-L/opt/homebrew/opt/little-cms2/lib -llcms2`。`lcms2-sys` 4.2.0 的
`dynamic` 特性生效，没有落到自带 2.22。对照架 `build.rs` 显式链同一
dylib；两边同一份。

## 6. 分块与流式

- 模块级：点运算、`tiling()` 用上游默认（factor 2、overlap 0）。强制
  分块（两条带、不同 `rout.y`）逐字节等于整帧。
- 管线流式：`colorin_tiled_and_streamed_match_whole_frame` 的
  `render_stream` 逐字节等于整帧。
- 管线整块 vs 小预算：规划器的 no-gain 门（`tiling.c:599-610`，factor
  < 2.2）按上游行为不切 colorin；因此管线 tiled 路对 colorin 不可达，
  模块级强制分块覆盖了这一要求。没有给 colorin 加任何余量。

## 7. 六模块链

`crates/lightamer-testkit/tests/colorin_chain_oracle.rs`：
`rawprepare → temperature → highlights(opposed) → hotpixels → demosaic(RCD)
→ colorin`，四块真瓦片（左上/居中/最亮/最暗），双方同一参数、同一 facts。
结果每块 `bitwise=262144/262144`（`max_abs=0`）。这是第一次把色彩接在
去马赛克后面比。

## 8. 耗时与内存

探针：`crates/lightamer-iop-color/tests/colorin_perf.rs`（`#[ignore]`，
`LIGHTAMER_PERF_PROBE=1` 才跑）。release 构建
（`cargo test --release -p lightamer-iop-color --test colorin_perf --no-run`），
A7R5 整帧 9568×6376（61.0 MP），commit 一次、整帧 process 三次。
机器负载 `load average 2.47 / 2.04 / 1.97`（10 核，不安静，如实记）：

```
perf: run 0: 438.9 ms (7.20 ms/MP)
perf: run 1: 117.1 ms (1.92 ms/MP)
perf: run 2: 66.1 ms (1.08 ms/MP)
perf: 9568x6376 (61.0 MP) median 117.1 ms = 1.92 ms/MP, threads 10
perf: buffers input 976.1 MB + output 976.1 MB + mosaic 244.0 MB
/usr/bin/time -l: 1.31 real, 1.85 user, 0.94 sys
                 2299953152  maximum resident set size
```

- 首跑 438.9 ms 含首次触页/PSO 类冷态；第二次 117.1 ms；第三次 66.1 ms
  （热）。中位数 117.1 ms，热态 66.1 ms（1.08 ms/MP）。计划卡片没给
  colorin 单独的门，照实报。
- 线程数 = rayon 默认 10（机器 10 核）。
- 峰值常驻 2.30 GB（2.14 GiB），与持有缓冲 976.1 + 976.1 + 244.0 MB
  吻合；没有 MEMFAIL，没有触发 8G 运行门。
- 计时只量 `process`，不含解码与 commit；解码在探针外。

## 9. 验收清单（命令与输出）

| # | 项 | 命令 | 结果 |
|---|---|---|---|
| 1 | 工作区构建 | `cargo build --workspace --all-targets --locked -j6` | EXIT=0，2m55s |
| 2 | 全套测试 | `cargo test --workspace --locked --no-fail-fast -j6` | EXIT=0，981 passed、0 failed（`TOTAL=981`） |
| 3 | 六条 lint | `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked -j6 -- -D warnings -D clippy::perf -D clippy::indexing_slicing -D clippy::unwrap_used -D clippy::expect_used -D clippy::panic -D clippy::todo -D clippy::unimplemented` | EXIT=0 |
| 4 | 格式 | `cargo fmt --all --check` | EXIT=0 |
| 5 | 文档 | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | EXIT=0，1m36s |
| 6 | 分层 | `cargo xtask layers` | `OK: 30 crates, no layering violations.` |
| 7 | 顺序 | `cargo xtask check-order-sync` | `OK (97 modules, fixture …)` |
| 8 | op 名 | `cargo xtask check-no-iop-names` | `OK (97 names, 4 roots clean)` |
| 9 | 许可证 | `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| 10 | 对照架 | `extract.sh <m> --check` ×6 + `--pincheck` | 六个 `OK`、`PINCHECK OK` |
| 11 | 演示 | 五个 `Scripts/rust-*-demo.sh` | 全部 EXIT=0，`demo: ALL GREEN` |
| 12 | 模块可见 | `lookup_implemented("colorin")` | 单元测试覆盖，描述表与 IMPLEMENTED 表都有 |
| 13 | 边界 | `git show --name-only HEAD` | 见提交后的清单（只含允许路径） |

## 10. 复审

只读自审（omp `-p`，隔离：只读产物、不读过程日志、只写
`.work/gsd/phases/rust-core/waves/B51-review.log`；日志原文不改）。结论头
`PASS / 2 error + 12 minor`。已修：

1. **error：静态描述符 RGB→RGB 与 Lab 遗留臂不符**。加
   `IopModule::colorspaces_for`（默认返回静态声明），`negotiate` 改用每
   提交实例的空间；colorin 覆盖 Lab→RGB / Lab→Lab。静态描述符仍按上游
   默认回调写 RGB。新增两个单测（Lab 输入、Lab 输出）核对该覆盖。
2. **error：对照架注册表无锁，并行测试数据竞争**。Rust 侧所有 colorin
   入口（`run_color_chain` / `probe_colorin` / `add_file_profile`）串行
   在一把 `COLORIN_LOCK` 上（测试侧隔离，C 片段保持逐字）；README 行为
   表登记。
3. **minor：lcms2 变换失败直接报错**。改为与上游一致：`cam_out` 建失败
   不致命，走 `!valid(cmatrix) && no xform` 的 linear Rec709 重试。
4. **minor：MANIFEST 的 `temperature_d65.inc` 范围过期**。改为 `37-40
   (D50xyY, D65xyY)`。
5. **minor：`docs/PIPELINE.md` 两处不实**。改为「静态 RGB，Lab 臂经
   `colorspaces_for` 覆盖」与「读 `state.temperature` 并回写」。
6. **minor：AdobeRGB/linear Rec709/linear Rec2020 档案版本 2.1**。按上游
   `_create_lcms_profile(..., TRUE)` 改为 2.4；`xyzmatrix` 保持 2.1；
   描述性 MLU/header tag 不镜像，已写进 `builtin_profile` 文档
   （不达像素/矩阵）。
7. **minor：未转写的工作档案类型被静默回退**。`type_work` 20..=26 现在
   typed 拒绝（`Backend`），不再悄悄落到 Rec2020；新增单测。
8. **minor：`nmatrix`/`lmatrix` 提取生成并丢弃 64k LUT**。这两次提取改
   传 `lutsize=1`（上游同款哑数组；只消费矩阵）。
9. **minor：ICC 测试门 1e-6 非逐位**。改为 `assert_eq!(max_abs, 0.0)`；
   实测 0。
10. **minor：DNG 测试没有独立解析 EXIF**。测试注释与报告 §4 已写明这是
    「同一矩阵的机制测试」，不是完整 EXIF 路。
11. **minor：build.rs 漏 `colorspaces_xy.inc` rerun**。补进
    `UPSTREAM_SOURCES`。
12. **minor：文档漂移**。`crates/README.md` 的 `lightamer-color` 行、
    `NOTICE` 的「look 表函数抽取但数据不携带」、报告 #13/#10 已补。

未改（登记为已知/边界）：lcms 路逐行 scratch 分配（`shortcut` 注释，
ICC 路非默认热路径）；DNG EXIF 独立解析；嵌入 ICC 字节通道；测量矩阵表；
四色矩阵；`skip!` 的「ok」语义（本轮六个 colorin 测试都打印了统计，
实际全跑，无 skip）。

复审日志见 `B51-review.log`。

## 11. 未做 / 风险

- **嵌入 ICC 字节**：`ImageInfo`/`RawFacts` 是 `Copy`，没有嵌入 ICC 字节
  通道；`TYPE_EMBEDDED_ICC` 目前按「图像无嵌入档案」回退到矩阵路，与
  上游在无档案图像上的行为一致。真正带嵌入 ICC 的 RAW/栅格图需要给
  `ImageInfo` 加 owned 字节（后续波次），届时补 EMBEDDED_ICC 腿。
- **测量矩阵表**（ENHANCED/VENDOR/ALTERNATE）：`colormatrices.c` 的三张表
  没有进产品，也没有进对照架（空表）。A7R5 上游无条目，双方同走回退；
  其它在表里的相机与上游会不同。这是阶段 0「只保证 A7R5」的显式边界。
- **DNG look 表**：事实不携带 HSM，`TYPE_DNG_LOOK` 拒绝；语料 DNG 是否
  带表未解析。
- **DNG forward matrix**：事实不携带，拒绝。
- **四色/sRAW**：四色需要 4×3 矩阵，拒绝；monochrome 按上游回退
  linear Rec709（可用）。
- **Lab 输出/输入的静态描述**：模块描述符固定 RGB→RGB；`type=LAB` 或
  `output_rgb=false` 的 Lab 臂在 process 里支持，但管线协商看到的是
  RGB。遗留臂（v7 及更早）不影响默认链。
- **参数版本**：我们的设置模型没有 darktable 的 v1..v8 迁移；参数键按
  v8 命名。B12 读历史时若遇到旧版本需要迁移层。
- **lcms2 bm 腿的 alpha**：`process_lcms2_bm`（blue_mapping 且 Lab 输出）
  上游的 `_apply_blue_mapping` 只写 3 个通道，变换输入的第 4 通道是未初始化
  的 `out` alpha；我们的实现从输入复制 alpha。该腿不在默认链与现有门内
  （默认 output_rgb=true、normalize off），登记为已知差异。
- **过程偏差（自记）**：本轮多次用裸 `python3` 做字符串替换（无计算
  逻辑），违反「Python 一律 uv run」的纪律；产物已人工核对。以后只用
  `edit`/`perl`/`uv run python3`。
