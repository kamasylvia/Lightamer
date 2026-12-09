# RV-1 报告：对照架 OpenMP 并行盘点 + rust-anything 接法设计

派发：2026-12-09 23:39 CST。基线 HEAD `a75f9ef5`（工作区另有一条 B14-1b′-3 lane 在改 `lightamer-blend` 的 path 部分；本文对 `path.rs` 的结论按 HEAD 读，凡该 lane 正在改的行只作位置指引，不作行为断言）。本 lane 只读：未跑 `cargo`，未运行 rust-anything 的任何写/编译子命令，未改任何产品代码。

## 0. 结论

- 对照架 66 个片段共 **166 行** OpenMP  pragma（`DT_OMP_FOR*` / `#pragma omp`），逐行对到了 Rust 侧：**140 行已转写、26 行未转写**。
- 已转写的 140 行里：**89 行已并行**（rayon 按行 80、按列 2、按像素块 7），**51 行串行**；串行按可并行性分：**甲 46 行**（可安全并行、逐位不变，是候选）、**乙 5 行**（归约/扫描/前后依赖，必须串行）。
- 候选 46 行里收益最高的是 **`lightamer-blend` 蒙版光栅化的 3 个全 ROI 写回循环**（circle/gradient/ellipse），其次 `flip` 的整幅置换、inpaint 的列通道、exposure 直方图、highlights/segbased 的一簇串行循环；点数组变换（ashift/crop/flip/lens 共 8 行）与一次性建表（draw_curve、lens 网格）不划算。
- **rust-anything 不适合作主通道**：其 C 桥只把「byte/char 指针 + 长度」转成切片，`const float *` 按原签名（裸指针）过桥，端口要么 `unsafe`（撞 `gate` 的 unsafe 检查）要么无法表达输入。建议走**自家随机差分 + 同进程计时**；rust-anything 只做一次 2 小时限时 spike 验证「float 缓冲能否过桥」，不预先承诺接入。
- 未转写的 26 行都不在生产渲染路径上（上游死代码、OpenCL 宿主路、source=TRUE 分支、gain map/多通道腿、软打样/HDR/色域腿、lens mask 腿、GUI 采样数组、linear-RAW opposed 腿）；51 行串行里没有一行缺门。

## 1. A：166 行完整表

机器可读副本：`.work/gsd/phases/rust-core/waves/RV1-omp-inventory.tsv`。列：`fragment / frag_line / upstream_path / upstream_line / loop / rust_loc / execution / class / gate`。`frag_line` 是 `.inc` 片段内行号（1 基），`upstream_line` 是按 `MANIFEST.md` 的钉版范围换算出的一基源码行（已抽查 5 处：ashift.c:1078、cacorrect.c:336、segbased.c:240、circle.c:1199、box_filters.cc:310 均为对应 pragma 行）。

| # | 片段:行 | 上游路径:钉版行 | 循环在做什么 | Rust 对应位置 | 现状 | 类 | 门 |
|---|---|---|---|---|---|---|---|
| 1 | `ashift_distort.inc:25` | `src/iop/ashift.c:1078` | homography over xy point pairs (distort) | `crates/lightamer-iop-geom/src/modules/ashift/mod.rs:651` | 串行 | 甲 | ashift_oracle.rs |
| 2 | `ashift_distort.inc:63` | `src/iop/ashift.c:1116` | inverse homography over xy point pairs (backtransform) | `crates/lightamer-iop-geom/src/modules/ashift/mod.rs:651` | 串行 | 甲 | ashift_oracle.rs |
| 3 | `ashift_process.inc:32` | `src/iop/ashift.c:3590` | whole output image inverse warp + resample | `crates/lightamer-iop-geom/src/modules/ashift/mod.rs:747` | rayon 按行 | 甲 | ashift_oracle.rs |
| 4 | `cacorrect_process.inc:80` | `src/iop/cacorrect.c:336` | copy non-green sensels to the half-width oldraw plane | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:1426` | rayon 按行 | 甲 | cacorrect_oracle.rs |
| 5 | `cacorrect_process.inc:878` | `src/iop/cacorrect.c:1134` | red/blue colour-shift factors from oldraw ratios | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:1671` | rayon 按行 | 甲 | cacorrect_oracle.rs |
| 6 | `cacorrect_process.inc:925` | `src/iop/cacorrect.c:1181` | apply blurred colour-shift factors to inner frame | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:1722` | rayon 按行 | 甲 | cacorrect_oracle.rs |
| 7 | `cacorrect_process.inc:943` | `src/iop/cacorrect.c:1199` | scaled writeout of the corrected frame | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:1744` | rayon 按行 | 甲 | cacorrect_oracle.rs |
| 8 | `cacorrect_scaled_copy.inc:18` | `src/common/imagebuf.c:261` | scaled copy of the input plane | `crates/lightamer-iop-geom/src/modules/cacorrect/mod.rs:442` | rayon 按行 | 甲 | cacorrect_oracle.rs |
| 9 | `cacorrectrgb_fcn.inc:8` | `src/iop/cacorrectrgb.c:214` | normalize guide/manifold sums by weights | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:758` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 10 | `cacorrectrgb_fcn.inc:81` | `src/iop/cacorrectrgb.c:288` | split pixels above/below guide average into manifolds | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:718` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 11 | `cacorrectrgb_fcn.inc:146` | `src/iop/cacorrectrgb.c:353` | refine manifold weights (log-domain) | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:807` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 12 | `cacorrectrgb_fcn.inc:288` | `src/iop/cacorrectrgb.c:495` | pack high/low manifolds into 6-lane plane | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:695` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 13 | `cacorrectrgb_fcn.inc:310` | `src/iop/cacorrectrgb.c:518` | apply manifold correction per pixel | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:871` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 14 | `cacorrectrgb_fcn.inc:380` | `src/iop/cacorrectrgb.c:589` | pack guided channels of input/output for one blur | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:926` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 15 | `cacorrectrgb_fcn.inc:409` | `src/iop/cacorrectrgb.c:618` | artifact-suppression weight from blurred channel deltas | `crates/lightamer-iop-geom/src/modules/cacorrectrgb/mod.rs:944` | rayon 按像素块 | 甲 | cacorrectrgb_oracle.rs |
| 16 | `colorin_hsm.inc:53` | `src/iop/colorin.c:271` | HSL-mode encode/decode per pixel | `未转写：Colorin 无 hsm 腿（Leg 枚举无该臂）` | - | — | 没有（未转写） |
| 17 | `colorin_process.inc:44` | `src/iop/colorin.c:1106` | full pipeline per pixel (tone curves, matrix, blue map) | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 18 | `colorin_process.inc:183` | `src/iop/colorin.c:1245` | chunked cmatrix fastpath per thread | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 19 | `colorin_process.inc:309` | `src/iop/colorin.c:1371` | chunked cmatrix proper per thread | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 20 | `colorin_process.inc:370` | `src/iop/colorin.c:1432` | blue-mapping per row | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 21 | `colorin_process.inc:413` | `src/iop/colorin.c:1475` | per-row correction / RGB output prep | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 22 | `colorin_process.inc:464` | `src/iop/colorin.c:1526` | RGB matrix leg per pixel | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 23 | `colorin_process.inc:532` | `src/iop/colorin.c:1594` | Lab to working RGB per pixel | `crates/lightamer-iop-color/src/modules/colorin/mod.rs:1095` | rayon 按行 | 甲 | colorin_oracle.rs |
| 24 | `colorin_process.inc:569` | `src/iop/colorin.c:1631` | hsm decode pass per pixel | `未转写：Colorin 无 hsm 腿（同 53）` | - | — | 没有（未转写） |
| 25 | `colorout_process.inc:12` | `src/iop/colorout.c:468` | output TRC LUT application per pixel | `crates/lightamer-iop-color/src/modules/colorout/mod.rs:216` | rayon 按行 | 甲 | colorout_oracle.rs |
| 26 | `colorout_process.inc:24` | `src/iop/colorout.c:480` | conditional output TRC LUT per pixel | `crates/lightamer-iop-color/src/modules/colorout/mod.rs:216` | rayon 按行 | 甲 | colorout_oracle.rs |
| 27 | `colorout_process.inc:51` | `src/iop/colorout.c:507` | Lab to output RGB (matrix leg) | `crates/lightamer-iop-color/src/modules/colorout/mod.rs:249` | rayon 按行 | 甲 | colorout_oracle.rs |
| 28 | `colorout_process.inc:81` | `src/iop/colorout.c:537` | Lab to linear RGB with per-channel LUT | `crates/lightamer-iop-color/src/modules/colorout/mod.rs:249` | rayon 按行 | 甲 | colorout_oracle.rs |
| 29 | `colorout_process.inc:133` | `src/iop/colorout.c:589` | lcms2 transform in chunks | `crates/lightamer-iop-color/src/modules/colorout/mod.rs:297` | rayon 按行 | 甲 | colorout_oracle.rs |
| 30 | `colorout_tooutput.inc:66` | `src/iop/colorout.c:663` | gamut alarm per proof block | `未转写：软打样/色域告警腿` | - | — | 没有（未转写） |
| 31 | `colorout_tooutput.inc:72` | `src/iop/colorout.c:669` | out-of-gamut marks per pixel | `未转写：软打样/色域告警腿` | - | — | 没有（未转写） |
| 32 | `colorout_tooutput.inc:85` | `src/iop/colorout.c:682` | paint gamut marks per pixel | `未转写：软打样/色域告警腿` | - | — | 没有（未转写） |
| 33 | `colorout_tooutput.inc:103` | `src/iop/colorout.c:700` | proof transform block | `未转写：软打样腿` | - | — | 没有（未转写） |
| 34 | `colorout_tooutput.inc:125` | `src/iop/colorout.c:722` | HDR encode per pixel | `未转写：HDR PQ/HLG 腿` | - | — | 没有（未转写） |
| 35 | `colorout_tooutput.inc:131` | `src/iop/colorout.c:728` | clip per pixel | `未转写：clip 腿（模块文档声明不转写）` | - | — | 没有（未转写） |
| 36 | `cropgeom_distort.inc:13` | `src/iop/crop.c:478` | shift points by crop origin (distort) | `crates/lightamer-iop-geom/src/modules/crop/mod.rs:483` | 串行 | 甲 | crop_oracle.rs |
| 37 | `cropgeom_distort.inc:35` | `src/iop/crop.c:500` | unshift points by crop origin (backtransform) | `crates/lightamer-iop-geom/src/modules/crop/mod.rs:502` | 串行 | 甲 | crop_oracle.rs |
| 38 | `demosaic_basics.inc:22` | `src/iop/demosaicing/basics.c:41` | 9-element median on one Bayer colour (pre_median_b) | `未转写：pre_median 只在 ppg thrs>0 走到，本管线 thrs=0` | - | — | 没有（未转写） |
| 39 | `demosaic_basics.inc:87` | `src/iop/demosaicing/basics.c:106` | 3x3 median colour smoothing per pass/channel | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:970` | 串行 | 甲 | demosaic_oracle.rs |
| 40 | `demosaic_basics.inc:143` | `src/iop/demosaicing/basics.c:163` | local green equilibration | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:835` | rayon 按行 | 甲 | demosaic_oracle.rs |
| 41 | `demosaic_basics.inc:191` | `src/iop/demosaicing/basics.c:211` | full-image green sums (f64 reduction) | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:906` | 串行 | 乙 | demosaic_oracle.rs |
| 42 | `demosaic_basics.inc:206` | `src/iop/demosaicing/basics.c:226` | apply green ratio | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:947` | rayon 按行 | 甲 | demosaic_oracle.rs |
| 43 | `demosaic_passthrough.inc:6` | `src/iop/demosaicing/passthrough.c:25` | monochrome passthrough to RGBA | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:749` | rayon 按行 | 甲 | demosaic_oracle.rs |
| 44 | `demosaic_passthrough.inc:27` | `src/iop/demosaicing/passthrough.c:46` | colour passthrough to one channel | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:773` | rayon 按行 | 甲 | demosaic_oracle.rs |
| 45 | `demosaic_ppg.inc:50` | `src/iop/demosaicing/ppg.c:69` | green interpolate interior (ppg main) | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:152` | rayon 按行 | 甲 | demosaic_oracle.rs |
| 46 | `demosaic_ppg.inc:119` | `src/iop/demosaicing/ppg.c:138` | red/blue interpolate using already-written greens | `crates/lightamer-iop-raw/src/modules/demosaic/rcd.rs:219` | 串行 | 乙 | demosaic_oracle.rs |
| 47 | `demosaic_rcd.inc:26` | `src/iop/demosaicing/rcd.c:72` | 3x3 colour box average (demosaic_box3) | `未转写：demosaic_box3 只在 mask_display==DISPLAY_PASSTHRU 分支调用（demosaic_process.inc:252），生产链不走` | - | — | 没有（未转写） |
| 48 | `dither_posterize.inc:23` | `src/iop/dither.c:639` | quantize pixels to N levels | `crates/lightamer-iop-display/src/modules/dither/mod.rs:457` | rayon 按行 | 甲 | dither_oracle.rs |
| 49 | `dither_random.inc:17` | `src/iop/dither.c:595` | per-pixel seeded random dither | `crates/lightamer-iop-display/src/modules/dither/mod.rs:427` | rayon 按行 | 甲 | dither_oracle.rs |
| 50 | `draw_curve_calc.inc:10` | `src/gui/draw.h:648` | sample x positions (GUI plotting array) | `未转写：x[] 仅 GUI 绘图（模块调用 x=NULL）` | - | — | 没有（未转写） |
| 51 | `draw_curve_calc.inc:16` | `src/gui/draw.h:654` | sample y values / table fill | `crates/lightamer-color/src/curve.rs:177（CurveDataSample + y 填充融合）` | 串行 | 甲 | curves_oracle.rs |
| 52 | `exposure_histogram.inc:152` | `src/common/histogram.c:190` | raw histogram row sweep (u32 bins) | `crates/lightamer-raster/src/histogram.rs:55` | 串行 | 甲 | exposure_oracle.rs |
| 53 | `exposure_process.inc:19` | `src/iop/exposure.c:568` | (in - black) * scale per float | `crates/lightamer-iop-display/src/modules/exposure/mod.rs:474` | rayon 按行 | 甲 | exposure_oracle.rs |
| 54 | `flip_buffers.inc:13` | `src/imageio/imageio.c:893` | row memcpy for identity orientation | `crates/lightamer-iop-geom/src/modules/flip/mod.rs:253` | 串行 | 甲 | flip_oracle.rs |
| 55 | `flip_buffers.inc:37` | `src/imageio/imageio.c:917` | scatter pixels through the orientation permutation | `crates/lightamer-iop-geom/src/modules/flip/mod.rs:283` | 串行 | 甲 | flip_oracle.rs |
| 56 | `flip_distort.inc:11` | `src/iop/flip.c:224` | flip/swap point coordinates (distort) | `crates/lightamer-iop-geom/src/modules/flip/mod.rs:397` | 串行 | 甲 | flip_oracle.rs |
| 57 | `flip_distort.inc:46` | `src/iop/flip.c:259` | flip/swap point coordinates (backtransform) | `crates/lightamer-iop-geom/src/modules/flip/mod.rs:427` | 串行 | 甲 | flip_oracle.rs |
| 58 | `gamma_copy.inc:6` | `src/iop/gamma.c:267` | copy RGB + opaque alpha | `crates/lightamer-iop-display/src/modules/gamma/mod.rs:118` | rayon 按行 | 甲 | gamma_oracle.rs |
| 59 | `gaussian_blur.inc:18` | `src/common/gaussian.c:216` | vertical Deriche pass per column | `crates/lightamer-raster/src/gaussian.rs:407` | rayon 按列 | 甲 | gaussian_oracle.rs |
| 60 | `gaussian_blur.inc:86` | `src/common/gaussian.c:284` | horizontal Deriche pass per row | `crates/lightamer-raster/src/gaussian.rs:474` | rayon 按行 | 甲 | gaussian_oracle.rs |
| 61 | `gaussian_blur4c.inc:18` | `src/common/gaussian.c:370` | 4-channel vertical pass per column | `crates/lightamer-raster/src/gaussian.rs:407` | rayon 按列 | 甲 | gaussian_oracle.rs |
| 62 | `gaussian_blur4c.inc:84` | `src/common/gaussian.c:436` | 4-channel horizontal pass per row | `crates/lightamer-raster/src/gaussian.rs:474` | rayon 按行 | 甲 | gaussian_oracle.rs |
| 63 | `highlights_bilinear.inc:11` | `src/common/fast_guided_filter.h:101` | bilinear upsample (fast guided filter) | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:603` | rayon 按行 | 甲 | highlights_oracle.rs |
| 64 | `highlights_boxmean_tpl.inc:230` | `src/common/box_filters.cc:310` | vertical box pass over column groups | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:426` | 串行 | 甲 | highlights_oracle.rs |
| 65 | `highlights_boxmean_tpl.inc:292` | `src/common/box_filters.cc:372` | horizontal box pass per row | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:450` | rayon 按行 | 甲 | highlights_oracle.rs |
| 66 | `highlights_bspline.inc:108` | `src/common/bspline.h:189` | B-spline vertical+horizontal decompose per row | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:560` | rayon 按行 | 甲 | highlights_oracle.rs |
| 67 | `highlights_clip.inc:17` | `src/iop/highlights.c:767` | clip each sensel to the clip line | `crates/lightamer-iop-display/src/modules/highlights/mod.rs:1065` | rayon 按行 | 甲 | highlights_oracle.rs |
| 68 | `highlights_copy.inc:23` | `src/common/imagebuf.c:165` | flat image copy (dt_iop_image_copy) | `crates/lightamer-iop-geom/src/modules/crop/mod.rs:308（copy_image_roi；dt_iop_image_copy 无独立副本）` | 串行 | 甲 | crop_oracle.rs |
| 69 | `highlights_copy.inc:72` | `src/common/imagebuf.c:214` | ROI copy fast path (row memcpy) | `crates/lightamer-iop-geom/src/modules/crop/mod.rs:319` | 串行 | 甲 | crop_oracle.rs |
| 70 | `highlights_copy.inc:84` | `src/common/imagebuf.c:226` | ROI copy generic path with zero fill | `crates/lightamer-iop-geom/src/modules/crop/mod.rs:341` | 串行 | 甲 | crop_oracle.rs |
| 71 | `highlights_distance.inc:47` | `src/common/distance_transform.c:105` | distance plane prefill from clip mask | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1302` | rayon 按行 | 甲 | highlights_oracle.rs |
| 72 | `highlights_fill.inc:14` | `src/common/imagebuf.c:286` | fill a plane with one value | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1292` | 串行 | 甲 | highlights_oracle.rs |
| 73 | `highlights_gauss.inc:59` | `src/common/gaussian.c:572` | 1-channel 9x9 fast blur | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:949` | rayon 按行 | 甲 | highlights_oracle.rs |
| 74 | `highlights_gauss.inc:133` | `src/common/gaussian.c:648` | 2-channel 9x9 fast blur | `未转写：2 通道变体无调用者（本管线只用 1 通道）` | - | — | 没有（未转写） |
| 75 | `highlights_gauss.inc:213` | `src/common/gaussian.c:729` | 4-channel 9x9 fast blur | `未转写：4 通道变体无调用者（本管线只用 1 通道）` | - | — | 没有（未转写） |
| 76 | `highlights_laplacian.inc:53` | `src/iop/hlreconstruct/laplacian.c:53` | bilinear interpolate + clip mask per pixel | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:810` | rayon 按行 | 甲 | highlights_oracle.rs |
| 77 | `highlights_laplacian.inc:189` | `src/iop/hlreconstruct/laplacian.c:189` | remosaic + opacity mix per pixel | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:915` | rayon 按行 | 甲 | highlights_oracle.rs |
| 78 | `highlights_laplacian.inc:220` | `src/iop/hlreconstruct/laplacian.c:220` | heat PDE diffusion per row | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:1165` | rayon 按行 | 甲 | highlights_oracle.rs |
| 79 | `highlights_laplacian.inc:407` | `src/iop/hlreconstruct/laplacian.c:407` | guided laplacian step per row | `crates/lightamer-iop-display/src/modules/highlights/laplacian.rs:1086` | rayon 按行 | 甲 | highlights_oracle.rs |
| 80 | `highlights_lch.inc:41` | `src/iop/hlreconstruct/lch.c:41` | LCh reconstruction per pixel | `crates/lightamer-iop-display/src/modules/highlights/lch.rs:108` | rayon 按行 | 甲 | highlights_oracle.rs |
| 81 | `highlights_lch.inc:142` | `src/iop/hlreconstruct/lch.c:142` | border pass with per-row ring buffer | `crates/lightamer-iop-display/src/modules/highlights/lch.rs:176` | rayon 按行 | 甲 | highlights_oracle.rs |
| 82 | `highlights_opposed.inc:137` | `src/iop/hlreconstruct/opposed.c:137` | linear-RAW leg clip-mask build | `未转写：_process_linear_opposed，非 mosaic 输入被拒` | - | — | 没有（未转写） |
| 83 | `highlights_opposed.inc:164` | `src/iop/hlreconstruct/opposed.c:164` | linear-RAW leg dilate clip masks | `未转写：_process_linear_opposed，非 mosaic 输入被拒` | - | — | 没有（未转写） |
| 84 | `highlights_opposed.inc:177` | `src/iop/hlreconstruct/opposed.c:177` | linear-RAW leg chrominance sums | `未转写：_process_linear_opposed，非 mosaic 输入被拒` | - | — | 没有（未转写） |
| 85 | `highlights_opposed.inc:222` | `src/iop/hlreconstruct/opposed.c:222` | linear-RAW leg per-pixel reconstruction write | `未转写：_process_linear_opposed，非 mosaic 输入被拒` | - | — | 没有（未转写） |
| 86 | `highlights_opposed.inc:307` | `src/iop/hlreconstruct/opposed.c:307` | second clip-mask build (keep arm) | `crates/lightamer-iop-display/src/modules/highlights/opposed.rs:189` | rayon 按行 | 甲 | highlights_oracle.rs |
| 87 | `highlights_opposed.inc:345` | `src/iop/hlreconstruct/opposed.c:345` | second dilate (keep arm) | `crates/lightamer-iop-display/src/modules/highlights/opposed.rs:234` | rayon 按行 | 甲 | highlights_oracle.rs |
| 88 | `highlights_opposed.inc:360` | `src/iop/hlreconstruct/opposed.c:360` | second chrominance sums (keep arm) | `crates/lightamer-iop-display/src/modules/highlights/opposed.rs:259` | 串行 | 乙 | highlights_oracle.rs |
| 89 | `highlights_opposed.inc:413` | `src/iop/hlreconstruct/opposed.c:413` | per-sensel reconstruction write | `crates/lightamer-iop-display/src/modules/highlights/opposed.rs:406` | rayon 按行 | 甲 | highlights_oracle.rs |
| 90 | `highlights_opposed.inc:432` | `src/iop/hlreconstruct/opposed.c:432` | output-window write | `crates/lightamer-iop-display/src/modules/highlights/opposed.rs:406` | rayon 按行 | 甲 | highlights_oracle.rs |
| 91 | `highlights_opposed.inc:587` | `src/iop/hlreconstruct/opposed.c:587` | OpenCL-path chrominance sums | `未转写：OpenCL 宿主路（编译时排除）` | - | — | 没有（未转写） |
| 92 | `highlights_opposed.inc:762` | `src/iop/hlreconstruct/opposed.c:762` | OpenCL-path chrominance sums (linear arm) | `未转写：OpenCL 宿主路（编译时排除）` | - | — | 没有（未转写） |
| 93 | `highlights_process.inc:104` | `src/iop/highlights.c:962` | X-Trans row interpolate (both directions) | `crates/lightamer-iop-display/src/modules/highlights/inpaint.rs:417` | rayon 按行 | 甲 | highlights_oracle.rs |
| 94 | `highlights_process.inc:110` | `src/iop/highlights.c:968` | X-Trans column interpolate | `crates/lightamer-iop-display/src/modules/highlights/inpaint.rs:427` | 串行 | 甲 | highlights_oracle.rs |
| 95 | `highlights_process.inc:119` | `src/iop/highlights.c:977` | Bayer row interpolate | `crates/lightamer-iop-display/src/modules/highlights/inpaint.rs:371` | rayon 按行 | 甲 | highlights_oracle.rs |
| 96 | `highlights_process.inc:127` | `src/iop/highlights.c:985` | Bayer column interpolate | `crates/lightamer-iop-display/src/modules/highlights/inpaint.rs:379` | 串行 | 甲 | highlights_oracle.rs |
| 97 | `highlights_segbased.inc:7` | `src/iop/hlreconstruct/segbased.c:240` | seed gradients from Scharr luminance | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:387` | rayon 按行 | 甲 | highlights_oracle.rs |
| 98 | `highlights_segbased.inc:31` | `src/iop/hlreconstruct/segbased.c:264` | max distance inside a segment | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:424` | 串行 | 甲 | highlights_oracle.rs |
| 99 | `highlights_segbased.inc:76` | `src/iop/hlreconstruct/segbased.c:309` | distance-ring gradient propagation | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:468` | 串行 | 乙 | highlights_oracle.rs |
| 100 | `highlights_segbased.inc:131` | `src/iop/hlreconstruct/segbased.c:364` | copy segment window into tmp | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:651` | 串行 | 甲 | highlights_oracle.rs |
| 101 | `highlights_segbased.inc:140` | `src/iop/hlreconstruct/segbased.c:373` | copy blurred window back into gradient | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:651` | 串行 | 甲 | highlights_oracle.rs |
| 102 | `highlights_segbased.inc:151` | `src/iop/hlreconstruct/segbased.c:384` | scale segment gradients by strength | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:717` | rayon 按行 | 甲 | highlights_oracle.rs |
| 103 | `highlights_segbased.inc:202` | `src/iop/hlreconstruct/segbased.c:435` | extend mask border sideways | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:186` | rayon 按行 | 甲 | highlights_oracle.rs |
| 104 | `highlights_segbased.inc:212` | `src/iop/hlreconstruct/segbased.c:445` | extend mask border top/bottom | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:208` | 串行 | 甲 | highlights_oracle.rs |
| 105 | `highlights_segbased.inc:298` | `src/iop/hlreconstruct/segbased.c:531` | populate colour planes, refavg, segments (u32/int reductions) | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1093` | 串行 | 甲 | highlights_oracle.rs |
| 106 | `highlights_segbased.inc:373` | `src/iop/hlreconstruct/segbased.c:606` | candidate chrominance writeback | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1204` | 串行 | 甲 | highlights_oracle.rs |
| 107 | `highlights_segbased.inc:416` | `src/iop/hlreconstruct/segbased.c:649` | luminance proxy + distance prefill | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1302` | rayon 按行 | 甲 | highlights_oracle.rs |
| 108 | `highlights_segbased.inc:463` | `src/iop/hlreconstruct/segbased.c:696` | per-segment Poisson noise (row-major PRNG chain) | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:743` | 串行 | 乙 | highlights_oracle.rs |
| 109 | `highlights_segbased.inc:482` | `src/iop/hlreconstruct/segbased.c:715` | output window write | `crates/lightamer-iop-display/src/modules/highlights/segments.rs:1058` | 串行 | 甲 | highlights_oracle.rs |
| 110 | `highlights_segmentation.inc:219` | `src/iop/hlreconstruct/segmentation.c:219` | morphological dilate | `crates/lightamer-iop-display/src/modules/highlights/segmentation.rs:439` | rayon 按行 | 甲 | highlights_oracle.rs |
| 111 | `highlights_segmentation.inc:290` | `src/iop/hlreconstruct/segmentation.c:290` | morphological erode | `crates/lightamer-iop-display/src/modules/highlights/segmentation.rs:462` | rayon 按行 | 甲 | highlights_oracle.rs |
| 112 | `hotpixels_bayer.inc:14` | `src/iop/hotpixels.c:124` | detect/fix hot pixels on Bayer (fix counter reduction) | `crates/lightamer-iop-raw/src/modules/hotpixels/mod.rs:527` | rayon 按行 | 甲 | hotpixels_oracle.rs |
| 113 | `hotpixels_mono.inc:14` | `src/iop/hotpixels.c:180` | detect/fix hot pixels on monochrome | `crates/lightamer-iop-raw/src/modules/hotpixels/mod.rs:582` | rayon 按行 | 甲 | hotpixels_oracle.rs |
| 114 | `hotpixels_xtrans.inc:55` | `src/iop/hotpixels.c:279` | detect/fix hot pixels on X-Trans | `crates/lightamer-iop-raw/src/modules/hotpixels/mod.rs:656` | rayon 按行 | 甲 | hotpixels_oracle.rs |
| 115 | `interpolation_resample.inc:62` | `src/common/interpolation.c:1039` | 1:1 copy fast path rows | `crates/lightamer-raster/src/interpolation.rs:434` | rayon 按行 | 甲 | interpolation_oracle.rs |
| 116 | `interpolation_resample.inc:106` | `src/common/interpolation.c:1083` | resample output rows | `crates/lightamer-raster/src/interpolation.rs:470` | rayon 按行 | 甲 | interpolation_oracle.rs |
| 117 | `iopprofile_hdr.inc:11` | `src/common/iop_profile.c:64` | HDR encode/decode rows | `crates/lightamer-color/src/transform.rs:188` | rayon 按行 | 甲 | transform.rs 内联单测 |
| 118 | `iopprofile_matrix.inc:7` | `src/common/iop_profile.c:351` | profile RGB to Lab per pixel | `crates/lightamer-color/src/transform.rs:229` | rayon 按行 | 甲 | transform.rs 内联单测 |
| 119 | `iopprofile_matrix.inc:25` | `src/common/iop_profile.c:369` | Lab to profile RGB per pixel | `crates/lightamer-color/src/transform.rs:229` | rayon 按行 | 甲 | transform.rs 内联单测 |
| 120 | `iopprofile_matrixrgb.inc:11` | `src/common/iop_profile.c:391` | profile-to-profile matrix per pixel | `crates/lightamer-color/src/transform.rs:246` | rayon 按行 | 甲 | transform.rs 内联单测 |
| 121 | `lens_backtransform.inc:26` | `src/iop/lens.cc:1914` | Lensfun subpixel distortion over points (backtransform) | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:997` | 串行 | 甲 | lens_oracle.rs |
| 122 | `lens_distort.inc:26` | `src/iop/lens.cc:1873` | Lensfun subpixel distortion over points (distort) | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:997` | 串行 | 甲 | lens_oracle.rs |
| 123 | `lens_distort_mask.inc:54` | `src/iop/lens.cc:1983` | distort the mask plane through the lens grid | `未转写：_distort_mask_lf 无 mask 腿` | - | — | 没有（未转写） |
| 124 | `lens_grid.inc:102` | `src/iop/lens.cc:1207` | build the coordinate grid (finite reduction) | `crates/lightamer-iop-geom/src/modules/lens/grid.rs:212` | 串行 | 甲 | lens_oracle.rs |
| 125 | `lens_grid.inc:129` | `src/iop/lens.cc:1234` | grid error probe (max reduction) | `crates/lightamer-iop-geom/src/modules/lens/grid.rs:240` | 串行 | 甲 | lens_oracle.rs |
| 126 | `lens_process.inc:67` | `src/iop/lens.cc:1460` | inverse grid resample rows | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:760` | rayon 按行 | 甲 | lens_oracle.rs |
| 127 | `lens_process.inc:136` | `src/iop/lens.cc:1529` | vignetting multiply rows (reverse arm) | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:771` | rayon 按行 | 甲 | lens_oracle.rs |
| 128 | `lens_process.inc:163` | `src/iop/lens.cc:1556` | vignetting multiply rows (forward arm) | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:778` | rayon 按行 | 甲 | lens_oracle.rs |
| 129 | `lens_process.inc:186` | `src/iop/lens.cc:1579` | forward grid resample rows | `crates/lightamer-iop-geom/src/modules/lens/mod.rs:783` | rayon 按行 | 甲 | lens_oracle.rs |
| 130 | `lens_vignette.inc:8` | `src/iop/lens.cc:2247` | manual vignette spline init (512 taps) | `crates/lightamer-iop-geom/src/modules/lens/vignette.rs:21` | 串行 | 甲 | lens_oracle.rs |
| 131 | `lens_vignette.inc:49` | `src/iop/lens.cc:2288` | vignette preprocess per pixel | `crates/lightamer-iop-geom/src/modules/lens/vignette.rs:56` | rayon 按行 | 甲 | lens_oracle.rs |
| 132 | `mask_circle_roi.inc:49` | `src/develop/masks/circle.c:1199` | sample circle outline (8 quadrants per step) | `crates/lightamer-blend/src/mask.rs:576` | 串行 | 甲 | mask_oracle.rs |
| 133 | `mask_circle_roi.inc:142` | `src/develop/masks/circle.c:1292` | bbox point grid to input space | `crates/lightamer-blend/src/mask.rs:641` | 串行 | 甲 | mask_oracle.rs |
| 134 | `mask_circle_roi.inc:169` | `src/develop/masks/circle.c:1319` | per-point quadratic falloff | `crates/lightamer-blend/src/mask.rs:653` | 串行 | 甲 | mask_oracle.rs |
| 135 | `mask_circle_roi.inc:193` | `src/develop/masks/circle.c:1343` | bilinear upsample of the point grid | `crates/lightamer-blend/src/mask.rs:667` | 串行 | 甲 | mask_oracle.rs |
| 136 | `mask_ellipse_fill.inc:29` | `src/develop/masks/ellipse.c:1500` | per-point ellipse falloff | `crates/lightamer-blend/src/mask.rs:925` | 串行 | 甲 | mask_oracle.rs |
| 137 | `mask_ellipse_roi.inc:60` | `src/develop/masks/ellipse.c:1849` | ellipse outline sampling | `crates/lightamer-blend/src/mask.rs:850` | 串行 | 甲 | mask_oracle.rs |
| 138 | `mask_ellipse_roi.inc:138` | `src/develop/masks/ellipse.c:1927` | bbox point grid to input space | `crates/lightamer-blend/src/mask.rs:905` | 串行 | 甲 | mask_oracle.rs |
| 139 | `mask_ellipse_roi.inc:177` | `src/develop/masks/ellipse.c:1966` | bilinear upsample of the point grid | `crates/lightamer-blend/src/mask.rs:945` | 串行 | 甲 | mask_oracle.rs |
| 140 | `mask_gradient_roi.inc:27` | `src/develop/masks/gradient.c:1264` | bbox point grid to input space | `crates/lightamer-blend/src/mask.rs:705` | 串行 | 甲 | mask_oracle.rs |
| 141 | `mask_gradient_roi.inc:79` | `src/develop/masks/gradient.c:1316` | gradient LUT build | `crates/lightamer-blend/src/mask.rs:736` | 串行 | 甲 | mask_oracle.rs |
| 142 | `mask_gradient_roi.inc:93` | `src/develop/masks/gradient.c:1330` | per-point gradient value | `crates/lightamer-blend/src/mask.rs:749` | 串行 | 甲 | mask_oracle.rs |
| 143 | `mask_gradient_roi.inc:118` | `src/develop/masks/gradient.c:1355` | bilinear upsample of the point grid | `crates/lightamer-blend/src/mask.rs:775` | 串行 | 甲 | mask_oracle.rs |
| 144 | `mask_path_pts_border.inc:375` | `src/develop/masks/path.c:1808` | shift source outline by dx/dy (source=TRUE) | `未转写：source=TRUE 分支，渲染链恒 FALSE` | - | — | 没有（未转写） |
| 145 | `mask_path_pts_border.inc:404` | `src/develop/masks/path.c:1837` | rotate source outline about its centroid (source=TRUE) | `未转写：source=TRUE 分支，渲染链恒 FALSE` | - | — | 没有（未转写） |
| 146 | `mask_rawprepare_backtransform.inc:16` | `src/iop/rawprepare.c:248` | shift mask points by raw crop (backtransform) | `未转写：rawprepare 无 distort_* 转换腿` | - | — | 没有（未转写） |
| 147 | `mask_rawprepare_transform.inc:16` | `src/iop/rawprepare.c:223` | shift mask points by raw crop (transform) | `未转写：rawprepare 无 distort_* 转换腿` | - | — | 没有（未转写） |
| 148 | `overexposed_process.inc:54` | `src/iop/overexposed.c:168` | any-RGB clipping marker | `crates/lightamer-iop-display/src/modules/overexposed/mod.rs:566` | rayon 按行 | 甲 | overexposed_oracle.rs |
| 149 | `overexposed_process.inc:75` | `src/iop/overexposed.c:189` | gamut marker (luminance) | `crates/lightamer-iop-display/src/modules/overexposed/mod.rs:566` | rayon 按行 | 甲 | overexposed_oracle.rs |
| 150 | `overexposed_process.inc:125` | `src/iop/overexposed.c:239` | luminance marker | `crates/lightamer-iop-display/src/modules/overexposed/mod.rs:566` | rayon 按行 | 甲 | overexposed_oracle.rs |
| 151 | `overexposed_process.inc:149` | `src/iop/overexposed.c:263` | saturation marker | `crates/lightamer-iop-display/src/modules/overexposed/mod.rs:566` | rayon 按行 | 甲 | overexposed_oracle.rs |
| 152 | `rawprepare_process.inc:21` | `src/iop/rawprepare.c:347` | uint16 mosaic arm：subtract/divide per sensel | `crates/lightamer-iop-raw/src/modules/rawprepare/mod.rs:588` | rayon 按行 | 甲 | rawprepare_oracle.rs |
| 153 | `rawprepare_process.inc:58` | `src/iop/rawprepare.c:384` | float mosaic arm（上游注释 unnormalized）：subtract/divide per sensel | `crates/lightamer-iop-raw/src/modules/rawprepare/mod.rs:588` | rayon 按行 | 甲 | rawprepare_oracle.rs |
| 154 | `rawprepare_process.inc:86` | `src/iop/rawprepare.c:412` | pre-downsampled multichannel leg | `未转写：multichannel 腿，本管线无此输入` | - | — | 没有（未转写） |
| 155 | `rawprepare_process.inc:117` | `src/iop/rawprepare.c:443` | DNG gain map resample + apply | `未转写：gain maps 未转写` | - | — | 没有（未转写） |
| 156 | `rgbcurve_process.inc:33` | `src/iop/rgbcurve.c:1904` | per-channel curve lookup per pixel | `crates/lightamer-iop-display/src/modules/rgbcurve/mod.rs:454` | rayon 按行 | 甲 | rgbcurve_oracle.rs |
| 157 | `rgblevels_process.inc:62` | `src/iop/rgblevels.c:1300` | independent-channel levels per pixel | `crates/lightamer-iop-display/src/modules/rgblevels/mod.rs:369` | rayon 按行 | 甲 | rgblevels_oracle.rs |
| 158 | `rgblevels_process.inc:97` | `src/iop/rgblevels.c:1335` | linked levels via luminance norm | `crates/lightamer-iop-display/src/modules/rgblevels/mod.rs:369` | rayon 按行 | 甲 | rgblevels_oracle.rs |
| 159 | `temperature_process.inc:107` | `src/iop/temperature.c:640` | X-Trans coefficient rows | `crates/lightamer-iop-color/src/modules/temperature/mod.rs:1131` | rayon 按行 | 甲 | temperature_oracle.rs |
| 160 | `temperature_process.inc:145` | `src/iop/temperature.c:678` | Bayer coefficient rows with alignment | `crates/lightamer-iop-color/src/modules/temperature/mod.rs:1174` | rayon 按行 | 甲 | temperature_oracle.rs |
| 161 | `temperature_process.inc:184` | `src/iop/temperature.c:717` | RGBA coefficient multiply | `crates/lightamer-iop-color/src/modules/temperature/mod.rs:1207` | rayon 按行 | 甲 | temperature_oracle.rs |
| 162 | `tiling_ptp.inc:183` | `src/develop/tiling.c:764` | gather input rows into the tile buffer | `crates/lightamer-pipeline/src/render.rs:1693` | 串行 | 甲 | tiling_roi_oracle.rs |
| 163 | `tiling_ptp.inc:223` | `src/develop/tiling.c:804` | scatter processed rows back to the output | `crates/lightamer-pipeline/src/stream.rs:1641` | 串行 | 甲 | tiling_roi_oracle.rs |
| 164 | `tiling_roi.inc:272` | `src/develop/tiling.c:1110` | gather input rows for the roi tiling | `crates/lightamer-pipeline/src/stream.rs:1611` | 串行 | 甲 | tiling_roi_oracle.rs |
| 165 | `tiling_roi.inc:299` | `src/develop/tiling.c:1137` | scatter the good region back | `crates/lightamer-pipeline/src/stream.rs:1641` | 串行 | 甲 | tiling_roi_oracle.rs |
| 166 | `tonecurve_process.inc:32` | `src/iop/tonecurve.c:415` | L/a/b curve lookup per pixel | `crates/lightamer-iop-display/src/modules/tonecurve/mod.rs:574` | rayon 按行 | 甲 | tonecurve_oracle.rs |
## 2. A：汇总

按「Rust 现状 × 甲/乙/丙」计数（丙 = 并行已在管线层做；本仓没有一行落丙——分块是管线层的事，模块内 Loop 仍是模块自己的循环）：

| 现状 | 甲 | 乙 | 合计 |
|---|---|---|---|
| rayon 按行 | 80 | 0 | 80 |
| rayon 按列 | 2 | 0 | 2 |
| rayon 按像素块 | 7 | 0 | 7 |
| 串行 | 46 | 5 | 51 |
| 未转写 | — | — | 26 |
| **合计** | **135** | **5** | **166** |

未转写 26 行的去向（每类都写明为何不转）：

- 上游死代码 1 行：`pre_median_b`（ppg 只在 `thrs>0` 调用，本管线 `thrs=0`）。
- mask 显示调试分支 1 行：`demosaic_box3`（`demosaic_process.inc:252-253` 的 `if(demosaic_mask)` 分支，`mask_display == DT_DEV_PIXELPIPE_DISPLAY_PASSTHRU`；生产渲染链不走，Rust 未接该视图）。
- OpenCL 宿主路 2 行：`highlights_opposed` 的 587/762，在 `process_opposed_cl` / `_process_linear_opposed_cl` 内，CPU 编译时排除。
- `source=TRUE` 分支 2 行：`mask_path_pts_border` 的平移/旋转，渲染链恒传 FALSE。
- 本管线无该输入的腿 4 行：`rawprepare` 多通道（86）、DNG gain map（117）、`colorin` HSM（53/569）。
- 软打样/色域/HDR/clip 腿 6 行：`colorout_tooutput` 全部。
- linear-RAW opposed 腿 4 行：`highlights_opposed` 的 137/164/177/222（`_process_linear_opposed`，Rust 对非 mosaic 输入直接报错）。
- GUI 采样数组 1 行：`draw_curve_calc:10` 的 `x[]` 只给 GUI 曲线控件画图，模块调用传 `x=NULL`；重活 `CurveDataSample` 已转写（`curve.rs:142/177`）。
- 未接的模块腿 5 行：`lens_distort_mask`（1）、`rawprepare` 的 mask 平移（2）、`highlights_gauss` 的 2/4 通道变体（2，本管线只用 1 通道）。

乙类 5 行（必须照串行）：

| 位置 | 原因 |
|---|---|
| `demosaic_basics:191` → `rcd.rs:906` | 全图绿通道和用 `f64` 顺序累加，归约换序即变位 |
| `demosaic_ppg:119` → `rcd.rs:219` | 逐行先读上一行已写好的绿、再读下一行，行间有序（另见 2 号偏差：这是 `PLAN-AMENDMENTS` 里已知待裁的那条） |
| `highlights_opposed:360` → `opposed.rs:259` | `sums` 是 `f64` 浮点归约，上游 `reduction(+:sums)` 本身就有顺序依赖 |
| `highlights_segbased:76` → `segments.rs:468` | distance ring 读自己上一轮写的平面，扫描语义 |
| `highlights_segbased:463` → `segments.rs:743` | Poisson 噪声的 PRNG 状态按行主序链式推进 |

甲类里有三个「归约但可并行」的特例，已在表里按甲记并在此说明：`exposure_histogram`（`u32` 直方图）与 `segment_maxdistance`（`max`）的归约分别满足交换律/结合律，换任何线程切分逐位相同；`hotpixels_*` 的上游 `reduction(+:fixed)` 只是像素修复计数，**本仓未转写该计数**（`run_bayer`/`run_mono`/`run_xtrans` 无计数器），所以它既不是现有归约、也不影响像素输出；将来若补，用每行局部计数再按固定行序求和即可。

## 3. A：候选清单（只列「串行 + 甲」）

下表覆盖全部 46 行（逐行核对 TSV 可复算），按预期收益从高到低。收益档：高 = 每次渲染走、整幅/整 ROI；中 = 特定方法或参数下走、整幅；低 = 点数组/一次性建表。

| 组 | 具体行（行数） | Rust 位置 | 为什么现在串行 | 预期收益 | 备注 |
|---|---|---|---|---|---|
| 1 | `mask_circle_roi:193`、`mask_ellipse_roi:177`、`mask_gradient_roi:118`（3） | `mask.rs:667/945/775` | 整个 `lightamer-blend` 无 rayon 依赖，光栅化全手写串行 | **高**：每个带绘制蒙版的局部调整、每次 ROI 渲染都走；ROI 全分辨率写回 | 蒙版小节见下 |
| 2 | `mask_circle_roi:169`、`mask_ellipse_fill:29`、`mask_gradient_roi:93`（3） | `mask.rs:653/925/749` | 同上 | 中：网格点级（ROI/grid²），比写回小一个量级 | 与 1 同批可做（点互不相交） |
| 3 | `mask_circle_roi:49`、`mask_ellipse_roi:60`、`mask_gradient_roi:27`（3） | `mask.rs:576/850/705` | 同上 | 低：轮廓/bbox 点网格，≤360 点 + ROI/grid² | 规模小，建议保持串行 |
| 4 | `mask_circle_roi:142`、`mask_ellipse_roi:138`、`mask_gradient_roi:79`（3） | `mask.rs:641/905/736` | 同上 | 低：bbox 点网格 / 梯度 LUT（≤数千项） | 同 3 |
| 5 | `flip_buffers:13/37`（2） | `flip.rs:253/283` | 手写 memcpy/像素置换，未并行 | **中高**：非零 orientation（竖拍/旋转）整幅走 | `37` 每个输出格只写一次；`SWAP_XY` 时按输入行切仍不相交 |
| 6 | `highlights_process:110/127`（2） | `inpaint.rs:427/379` | 列通道按 `c` 串行，行通道已并行 | 中：inpaint 方法整幅；O(width) 个独立列 | 读 `src`、写 `dst[..,c]`，不相交；strided 写局部性差，按列块切更稳 |
| 7 | `exposure_histogram:152`（1） | `histogram.rs:55` | 单线程扫全部像素、单份 bins | 中：deflicker 每次 commit 走；整幅 | 整数归约；并行需每线程一份 bins 再按 bin 求和（bins×线程内存） |
| 8 | `highlights_segbased:31/131/140/212/298/373/482`（7） | `segments.rs:424/651/651/208/1093/1204/1058` | 模块内保守串行（部分注释写明「上游并行但串行最简单」） | 中低：仅 highlights=segments + 剪裁时走 | `298 populate` 是 1/9 像素盒统计；`482 write_output` = 全 ROI 写回；`76`/`463` 是乙，勿动 |
| 9 | `highlights_fill:14`（1） | `segments.rs:1292` | 平面填一个值 | 低：整幅但是单值写 | 带宽瓶颈，收益有限 |
| 10 | `highlights_boxmean_tpl:230`（1） | `laplacian.rs:426` | 安全 `&mut` 切分切不开「列组交错」的平面 | 中：每次 box blur 迭代整幅 | 要并行得转置或 `unsafe` 按列切；不建议本轮做 |
| 11 | `tiling_ptp:183/223`、`tiling_roi:272/299`（4） | `render.rs:1693`、`stream.rs:1611/1641` | 管线层 gather/scatter 按行 `for` + memcpy | 中低：tile 通常不大，且是 memcpy 带宽瓶颈 | 行不相交；并行 memcpy 常打不过单线程带宽，需基准再定 |
| 12 | `highlights_copy:23/72/84`（3） | `crop/mod.rs:308/319/341`（helper；`dt_iop_image_copy` 无独立副本） | 行 memcpy / ROI copy 串行 | 低中：全幅复制路径 | 与 5 同批可做（同一复制语义） |
| 13 | `demosaic_basics:87`（1） | `rcd.rs:970` | 保守串行（注释写明上游并行、串行最简单） | 低：仅 `smoothing>0` 走 | 行不相交（读前一遍 lane 3） |
| 14 | `ashift_distort:25/63`、`cropgeom_distort:13/35`、`flip_distort:11/46`、`lens_distort:26`、`lens_backtransform:26`（8） | `ashift.rs:651`、`crop.rs:483/502`、`flip.rs:397/427`、`lens/mod.rs:997` | 点数组 `for pair in pts` 串行 | 低：蒙版/裁剪点列，几十到几百点；上游带 `if(points_count>N)` 门 | rayon 调度开销可能吃掉收益；如做，按块（≥256 点）切并保留小数组串行分支 |
| 15 | `lens_grid:102/129`（2） | `grid.rs:146/237` | 建网格是每次 commit 一次 | 低：非每帧 | `finite`/`err` 可换序（bool/`max`）；网格行独立 |
| 16 | `draw_curve_calc:16`（1） | `curve.rs:177` | 采样/填表循环串行 | 低：改参数时一次 64k 点 | 一次性成本，可忽略 |
| 17 | `lens_vignette:8`（1） | `vignette.rs:21` | 512 抽头建表 | 极低 | 一次性 |

### 3.1 蒙版光栅化小节（14 行，`lightamer-blend` 无 rayon）

14 行分布：circle 4（`mask.rs:576/641/653/667`）、ellipse 4（`850/905/925/945`）、gradient 4（`705/736/749/775`）、path 2（未转写，`path.rs` 的 source 分支）；已转写 12 行。真正的热点是三个**全 ROI 双线性写回**（`667/945/775`）：`for j in (bbym*grid)..endy { for i in ... }`，每个输出像素四种权重相加后写 `out[j*width+i]`；每个输出位置只写一次、只读 `points`（只读）。其次才是点级循环（`653/925/749`，ROI/grid² 个点）。`641/905/705` 是 bbox 点网格，`576/850` 是轮廓采样，规模都很小。

两条路：

1. **给 `lightamer-blend` 加 `rayon`**。`Cargo.lock` 里已有 rayon（workspace 8 个 crate 在用），但对该 crate 是**新的依赖边**——按本仓规矩属用户裁决（AGENTS「依赖最小化」+ ponytail「不为几行加依赖」）。代价：`Cargo.toml` 一行；构建时间增量为 0（rayon 已在依赖图里）。写法：写回循环 `out.par_chunks_mut(width)` 逐行，点级循环 `par_chunks_mut(2)`（或保持串行）。
2. **`std::thread::scope` 手写按行并行**。零新依赖，`chunks_mut` 按 CPU 数切行、每线程处理一段，末尾 join。代价：~15 行调度代码、没有 work-stealing（蒙版写回每行等长，无所谓）、线程数要跟 `std::thread::available_parallelism()`（不能用 rayon 的全局池，除非同时引入 rayon）。风险：切分必须按整行（`&mut [f32]` 的 `chunks_mut(width)`），不能按任意元素；`points` 只读借用即可跨线程 `&`。

**逐位风险**：写回循环的每个输出 `out[j*width+i]` 只依赖 `points` 与常量，四种权重相加的顺序在源码里固定（先两项、再两项，见 `mask.rs:671-676`），按行并行不改变这个顺序；点级循环每个 index 只写自己。唯一会破坏逐位的是把「点级与写回级合并成一遍」——不要做。`bbxm/bbym` 的 bbox 归约是串行的（每类 1 处），保持串行，不要改成并行归约（`f32` min/max 在 NaN 下语义不同）。

## 4. 逐位风险说明

**为什么「甲」按行/按块并行逐位不变**：这些循环的每个输出位置只由一个迭代写，读的输入在本循环内不被写；把迭代空间切成互不相交的行/块只改变**执行者**，不改变**每个位置上的运算与运算次序**。Rust 的 `par_chunks_mut`/`par_iter_mut` 保证切片互斥借用，编译器对同一段闭包体生成的浮点指令与串行版相同（同一个 `mul_add`/`*`/`+` 序列），因此结果逐位相同。

**会破坏逐位的改动**（本轮明确禁止）：

- 把 `f32`/`f64` 的累加、求和、点积改成并行归约或分块累加再合并：加法不结合，换序即变位（`demosaic_basics:191`、`opposed:360` 就是这类，已按乙保留）。
- 把 `a * b + c` 改成 `a.mul_add(b, c)`（或反向），或让并行版与串行版的 FMA 收缩不一致。
- 把四次加权和改写成 SIMD 水平加（`std::simd` / `#[repr(simd)]`）或重排为 `(a+b)+(c+d)`。
- 改变扫描方向（例如把逐行 min/max 的初值或 NaN 处理换掉）；`f32::min/max` 与 `fminf/fmaxf` 的 NaN 语义不同，本仓多处刻意用其中一个。
- 在并行闭包里做跨行共享的可变累加（计数可以，用 `AtomicU64` 或每行局部后按固定行序合并；浮点累加不行）。

**并行本身的两个非逐位风险**：`rayon` 线程池的首次初始化开销（小块循环会变慢，候选清单里点数组/小表已标注）；以及内存带宽抖动导致同一输入两次计时不同（计时结论必须取中位数并在安静机器上跑，仓库已有 `*_perf.rs` 的 `LIGHTAMER_PERF_PROBE` 惯例可复用）。

## 5. B：rust-anything 5.2.0 接法设计（七问）

依据：`rust-anything --version` = 5.2.0；`--help` 与 `bridge/record/diff/fuzz/bench/gate/build/analyze/profile/report/map --help`；Homebrew 安装包内的 `README.md` 与 `CHANGELOG.md`（5.2.0 的变更记录）。**未运行任何会写盘/编译的子命令**。

### 5.1 能不能把「原函数」指到我们已编好的 `oracle_*` 包装函数上

`bridge <ROOT> <UNIT>` 的 `<UNIT>` 可以是 `analyze` 的单元 id，也可以是「单元里的一个源文件」单独搭桥（帮助原文：`Unit id from analyze, or a source file inside a unit to bridge on its own`）。C 侧的产物是：`--out` 目录下的一个 crate，`src/port.rs` 放移植桩，构建产物是**共享库**（macOS `.dylib`）+ 静态库（`lib<name>_rs.a`）+ 头文件（`include/<name>_rs.h`）；`build` 对 C 就是「a shared library for the others」。

指针参数的支持面（变更记录原文归纳，5.2.0 帮助本身不展开）：

- `const` **byte** 指针 + 紧随的整数长度 → 端口 `&[u8]`；可写 byte 指针 + 长度/尺寸 → `&mut [u8]`，调用后的内容会被记录；单个标量的可变指针 → `Option<&mut T>` 并记录调用后的值；返回指向参数内部的指针 → 参数内偏移（`Option<usize>`）。
- 结构体只支持「标量字段」按值传；含指针/数组/位域/嵌套结构体的结构体留在 C。
- **`const float *` 不在上述 buffer 规则里**（规则只写 byte/char 指针）。按「其余指针参数按原签名过桥」，端口的参数会是裸指针（`*const f32`），需要 `unsafe` 解引用；而 `gate` 的完成定义包含 `unsafe` 检查（README：「fmt, clippy, `cargo test`, the `unsafe` check, the stub check」），裸指针端口大概率过不了门。这一条是 **spike 第一问**，不要在接入前当作已支持。
- 输入生成：内置生成器对每种参数给零、一、负一、字段最小/最大、小随机值；buffer 在用例里是 **hex 文本**（或「N 个零字节」的尺寸），长度参数从用例里省略。`record --inputs <JSONL>` 追加用例（`{"fn": name, "args": [...]}`；内置生成器仍按 `--count` 跑）；`fuzz --generator <命令>` 可**完全接管**输入生成（命令读 `RUST_ANYTHING_SEED`/`RUST_ANYTHING_CASES`，按 `record --inputs` 格式打印）。所以「输入由我们生成」这条可行，前提是参数能表达成 JSON（f32 数组只能经 byte buffer 的 hex 表达）。

### 5.2 Rust 侧要多薄的一层

- `src/port.rs` 的函数签名由 `bridge` 从 C 签名生成，我们在函数体里写移植；`refresh` 按 `port.rs` 的签名重生成 wrappers。所以「薄适配层」是：每个探针一个 crate，`port.rs` 里的函数体只做参数转换（裸指针/byte buffer → `&[f32]`/`&mut [f32]`）再调用我们已有的 `lightamer-blend` / `lightamer-iop-*` / `lightamer-pipeline`（`--out` 仓库外，`Cargo.toml` 用 `path = "<repo>/crates/..."` 依赖）。输出缓冲区按 `&mut [u8]`/`&mut [f32]` 回传，`diff` 比较的是调用后的缓冲区内容。
- 如果 5.1 的「float 指针按原签名」成立，适配层就要 `std::slice::from_raw_parts`（unsafe）；折中是把 C 包装函数改成 `(const uint8_t *bytes, int nbytes, ...)` 的 byte 视图（bridge 支持），Rust 端口里 `chunks_exact(4)` 解码成 f32——但这会改变被比较的「原函数」签名，必须重写我们自己的 `oracle_*` 包装（不能改对照架里已冻结的逐位函数），属于新工作。
- `build` 对 C 产出 `.dylib`；`diff`/`bench` 通过 ctypes 加载同一个库。因此计时包含 FFI 与缓冲拷贝（帮助原文：bench 的计时「bridge included」），C 侧与 Rust 侧都经过同一层 FFI，比较是公平的，但绝对值不等于纯函数耗时。

### 5.3 它会往哪里写

| 动作 | 写入位置 | 控制方式 |
|---|---|---|
| `bridge` | 默认 `<ROOT>/rust/<name>/`（crate 源码、`rust-anything.json`、Cargo 骨架），并对生成的 `.rs` 跑 rustfmt | `--out <仓库外目录>`；`ROOT` 用仓库外的临时副本 |
| `record` / `diff` / `fuzz` / `bench` / `gate` | crate 目录内（`record` 写 `cases.jsonl`；`known-diffs.jsonl`、`.rust-anything/last-gate.json`、构建产物） | crate 在仓库外即可 |
| crate 的 Cargo 构建 | `clean` 帮助写明共享缓存在 `CARGO_TARGET_DIR`，否则在「`rust-anything/target` in your cache folder」；build/diff/bench 是否照此走未文档化（§5.6 第 6 问） | 显式 `CARGO_TARGET_DIR=/tmp/...`，并让 spike 证实 |
| `map --write` | `<REPO>/rust/PORT_MAP.md` | 不跑 `--write` |
| `report` | `<crate>/report/`（REPORT.md、card.svg） | crate 在仓库外即可 |
| `log` | 读 `<repo>/rust/audit.jsonl`（展示命令；是否另有写入未文档化） | — |
| `enable` / `disable` | 改写原仓库源文件（加/删一个标记块） | 不跑 |
| `setup` | 写各 agent 的 MCP/skill 配置 | 不跑（与 AGENTS §13 冲突） |
| `analyze -o` | 指定文件；不带 `-o` 只到 stdout | 需要时写到 `/tmp` |
| `gate` | crate 内产物 + 可能追加 `<repo>/rust/audit.jsonl`（`log` 帮助：记录每次 gate 结果）+ 可能访问网络（RustSec：`cargo deny`/`audit`） | `ROOT` 在仓库外；断网或接受 |

要「一个字节都不落进本仓库」：`--out /tmp/rust-anything-spike-<日期>/crate`、`CARGO_TARGET_DIR=/tmp/rust-anything-spike-<日期>/target`、`ROOT` 用 `/tmp` 下从 `crates/lightamer-oracle/csrc` 复制的最小副本（不是本仓、不是 darktable 工作区）、不跑 `map --write`/`report`/`enable`/`setup`。收尾用 `git status --porcelain --untracked-files=no` 与本仓比较，`git -C /Volumes/UNITEK/Documents/Development/Lightamer-rust-spike/refs/dt-master status --porcelain` 与暗桌工作区比较。

### 5.4 与逐位门的关系

`--float-tolerance` 的帮助：相对容差，「0 removes it」（0 = 不要容差）。README 说 `diff`/`gate` 比对「what each call returns, throws and prints」，错误默认只比类别。**帮助与变更记录都没有承诺「0 = 按位相等」**：它只说明不施加相对容差；底层比较是否把 `-0.0` 与 `0.0`、不同 NaN 位型、以及 JSON 往返后的 `f32` 当作相等，文档没写。因此标 **「要 spike 才知道」**。spike 验证法：

1. 原函数返回一个 `union { float f; uint32_t u; }` 的 `f = -0.0f`，另一函数返回 `0.0f`；`record` 后用 `--float-tolerance 0` 跑 `diff`，若把两者判等，则 0 不是 IEEE 位相等（本仓的 `to_bits` 门会判不同）。
2. 原函数返回 `NAN`、`-NAN`、`f32::from_bits(1)`（次正规数）；看记录/回放是否把它们序列化成 JSON 能表达的值（NaN 通常变 `null`），以及 `diff` 是否报错。
3. 原函数返回 `1.0000001f32` 与 `1.0000002f32`；`0` 容差下应判不同，`1e-7` 下应判相同——确认容差方向（相对、绝对值低于 1 时按绝对）与文档一致。

### 5.5 不依赖它的自家方案

现状：逐位门（`crates/*/tests/*_oracle.rs`）用手挑用例 + `to_bits` 比较；`*_perf.rs` 只计 Rust 侧时间。随机差分与 C-vs-Rust 计时都还没有。

设计：

- **确定性 PRNG**：仓里已有 `splitmix32`/`xoshiro128plus`，但都是 `lightamer-iop-display` 里的私有函数（`laplacian.rs:207/215`、`segments.rs:127/135`）。加到 `lightamer-testkit`（已有 `compare.rs` 的 `compare_planes`）做 `pub struct Rng`（splitmix64 + xoshiro128+），一处实现、各测试复用；**不改生产路径**。
- **生成器**：每个转写函数族一个 `fn case(rng) -> Args`，参数域按模块语义裁剪（例如蒙版：ROI 尺寸/scale ∈ {1,0.7,0.5,0.25}、shape 半径/边界/旋转、grid 步长；色彩：像素值域含 0、1、次正规、负数、>1；CFA：Bayer 四相位 + X-Trans 六相位）。N=8 个种子 × M=4 组形状 = 32 例/族，先覆盖 3 族（蒙版、hotpixels/rawprepare 平面、colorin/colorout 平面）。
- **对照**：同一组输入喂 `probe_*`（C）与我们的函数（Rust），逐 `f32::to_bits` 比较；缓冲区输出逐元素；标量逐位。任何不一致打印种子与用例（可直接落成回归）。
- **计时**：同一进程内 `Instant::now()`，C 探针 vs Rust 函数，同一批输入、各跑 K 次取中位数；`#[ignore]` + 现有 `LIGHTAMER_PERF_PROBE` 门，release 跑；C 侧缓冲与 Rust 侧缓冲都预分配，不计分配。
- **工作量**：PRNG + 3 族生成器 + 比较 0.5–1 人日；计时 0.5 人日。后续每加一族 0.5–1 小时。
- **优点**：零新依赖、零外发；逐位（比 rust-anything 的容差更严）；直接复用现有 `probe_*` 与 `compare`；不碰构建指纹；可以按族增量落地。
- **缺点**：用例是我们自己挑的，覆盖靠人；没有 `fuzz` 的自动缩减（shrink）与 held-out 机制；22 个探针要逐个写生成器；没有现成报告/卡片。

### 5.6 spike 设计（给下一条 lane）

- 目录：`/tmp/rust-anything-spike-20261210/`（`ROOT=/tmp/.../src`、`--out /tmp/.../crate`、`CARGO_TARGET_DIR=/tmp/.../target`）。`ROOT` 是从 `crates/lightamer-oracle/csrc` 复制的两个最小 TU + 它们 include 的 shim/inc（不复制整个仓库；**不**在暗桌工作区或本仓里跑）。
- 只接 **两个** 探针，签名最简单的一类各一个：
  1. 点数组类：`oracle_mask_path_pts(const float *nodes, int count, ...)` 的极简替身（或真实 TU），先试原签名，再试 byte 视图。
  2. ROI 平面类：`oracle_mask_ellipse_roi(...)`（或 `spike_plane(const float *in, int w, int h, float *out)`）。
- 成功标准（全部满足才算过）：
  1. `bridge` 退出 0，生成的 crate 只落在 `/tmp`；本仓 `git status --porcelain --untracked-files=no` 前后为空；darktable 工作区 `git status --porcelain` 不变。若 `bridge` 把该函数「留在 C」并给出原因，也算有效答案（spike 成功，结论 = 此路不通），把原文记下即可，不要 `--force` 绕过。
  2. `record --inputs` 喂 ≥50 个我们生成的用例，且**每个用例真被调用**——用一个导出的 `int spike_calls(void)` 计数器（每次调用自增），在 `cases.jsonl` 里看到它逐例增长；或每个用例的返回值唯一可核对。
  3. `diff --float-tolerance 0` 全等（含 5.4 的 -0/NaN/次正规探针的判定结果记录在案）。
  4. `bench --min-ms 200` 出数，且记录「C 侧、Rust 侧各多少 ms/调用」。
  5. `rust-anything map`（不带 `--write`）能读出该 crate 的单元与用例数。
- 时间盒：**2 小时**。到点无论成败停手。
- 失败时保留：`bridge`/`record`/`diff` 的完整 stderr、生成 crate 的目录树与 `src/port.rs`、`cases.jsonl`、以及「哪个参数类型被留在 C」的原文（`bridge` 会打印 kept 的原因）。成功时保留：crate 的 `Cargo.toml`/`port.rs`/`cases.jsonl` 与 bench 输出。
- **只能靠 spike 回答的问题**（写进 spike 报告，不要预先假设）：
  1. `const float *` + 长度是否被当成 buffer（若是，端口类型是什么；若不是，是否按裸指针过桥）。
  2. 裸指针端口能否通过 `gate` 的 `unsafe` 检查（有无 `--keep`/规则可豁免）。
  3. `record --inputs` 能否表达 f32 数组（hex byte 视图是否唯一路）。
  4. `--float-tolerance 0` 是否 IEEE 位相等（含 -0/NaN）。
  5. `bridge` 对包含 `#include "*.inc"` 与我们 shim 的 TU 能否解析（头文件搜索路径、`-iquote`/`CFLAGS` 规则）。
  6. `CARGO_TARGET_DIR` 是否对 `build`/`diff`/`bench` 的 cargo 生效（帮助只在 `clean` 里提到）。
  7. 生成的 crate 是否会写 `rust/audit.jsonl` 到 `ROOT`（`log` 默认读 `<repo>/rust/audit.jsonl`）。

### 5.7 建议

**走自家方案（5.5），rust-anything 只做一次 5.6 的限时 spike**。理由：

1. 我们的门是逐位（`to_bits`），rust-anything 的比较是相对容差，0 容差是否逐位还未证实；即使证实，它的输入表达对 `float *` 也不友好（byte 视图 + unsafe 端口）。
2. 它的价值在「它主导迁移」：`analyze` 规划、`bridge` 搭 crate、`record` 生成用例。我们的移植已完成、对照架已把上游逐字编好，这层价值基本没有了；剩下的只是「随机用例 + 计时」，而这两件在现有测试里加 100 行就能做，且更严。
3. 唯一值得它做的，是「上游参考实现的独立第三方证据」（可写进 issue/报告）。若 spike 证明 `float*` 支持良好且 0 容差逐位，可对 1–2 个高风险探针（蒙版、colorin）补一份 rust-anything 记录，作为交叉证据，不接入 CI。

## 6. 偏差（技能建议 vs 本仓口径）

- **ohmyrust**：技能要求每步先 `doctor`/`audit`、收口 `gate`（fmt+clippy+nextest+doctest+deny+machete）。本仓 `gate` 会超时、用 `--all-features`、与在飞重活抢机器，且 `init --apply` 会改 lint/链接器配置——按 AGENTS 只取知识，不跑 `gate`/`doctor`/`clean`/`init`。本 lane 连只读 `audit` 也未重跑（塔台已跑：322 文件 211 error/276 warning，全是约定不合）。`unsafe` 的 `// SAFETY:` 形式：ohmyrust 要求紧邻上两行，本仓写多行 `// SAFETY (Send): …`，属约定差异，不是缺陷。
- **rust-best-practices**：建议 `thiserror`/`anyhow`、`#[expect]` 而非 `#[allow]`、一测一断言、类型状态、`proptest`。本仓用户裁决：错误类型手写、不引 `thiserror`；测试按 oracle 族组织、不追一断言；不引入类型状态；不用 `proptest`（改用固定 golden + 逐位）。借用优先、`&str`/`&[T]` 参数、避免循环内 clone 这几条本仓已在做（抽查的核对路径里没有发现反例；本 lane 未做全仓 review）。
- **migrate-to-rust**：`#![forbid(unsafe_code)]`、95% 覆盖、每文件 ≤400/600 LOC、PGO（`-Cprofile-use` + fat LTO）、`proptest` 与本仓冲突：对照架 FFI 必须 `unsafe`（`lightamer-oracle`、`lightamer-blend` 的 `erff`/`sincos`）；覆盖以逐位门为准而非行覆盖；文件长度不设硬上限；PGO 会改构建指纹，AGENTS 明确不换 codegen/不加 `RUSTFLAGS`。PGO 配方仅作未来「单独基准二进制」的参考，不进 `CI=1` 形态。
- **ponytail**：最小改动原则与「不加没人要的依赖」直接约束了本报告的候选排序——蒙版并行只推荐先做 3 个写回循环，并给出零依赖 `std::thread::scope` 方案；点数组/一次性建表明确「不做」。`rayon` 进 `lightamer-blend` 属新依赖，按 ponytail 与 AGENTS 交用户裁决，不在本 lane 决定。
- **塔台读数 vs 本 lane 复核**：166 行 / 66 片段一致；rayon 依赖 crate 一致（8 个）；`lightamer-blend` 无 rayon 一致。`audit` 计数未复核（本 lane 不跑）。「十几处并行循环逐处分了类」（`waves/VERIFY.md:608`）在本表里细化为 140 行已转写/26 行未转写、51 行串行/89 行并行。

## 7. 没做的与原因

- 没跑 `cargo build/test/clippy/bench/metadata`，没删 `target/`：塔台红线，且另一条 lane 在构建。
- 没实际运行 rust-anything 的 `analyze/bridge/record/diff/fuzz/bench/gate/build/map --write/report/enable/setup`：红线；B 的结论全部来自帮助文本 + 安装包内 README/CHANGELOG + 本仓源码，凡文档没写死的都标了「要 spike 才知道」。
- 没跑只读 `audit`：塔台已跑，重复无增量。
- 没量化并行收益：无基准（也不允许跑 release 基准与本 lane 的时间盒冲突）；候选表的收益档是「调用频率 × 循环规模」的定性判断，不是实测。
- 没逐个点开 22 个 `probe_*` 的 C 签名与 22 个测试文件：只按「探针清单 + 代表签名（`oracle_mask_path_pts` 的 `const float *`）」推断 rust-anything 的适配面；spike 前需要按 5.6 的两个真实探针再核一遍签名。
- 未转写行的「不在生产路径」是按模块文档与调用面（`rg` 无调用者/无枚举臂）推断，未做运行期验证（不跑二进制）。

## 8. 验收清单

- [x] 166 行逐行表（片段:行 → 上游路径:钉版行 → 循环语义 → Rust `文件:行` → 现状 → 甲/乙 → 门），`file:line` 均以 HEAD 工作区或 `git show` 核对。
- [x] A 汇总（现状×类别计数、未转写去向、乙类清单）。
- [x] 候选清单（串行+甲）按收益排序，蒙版小节含两条路与逐位风险。
- [x] 逐位风险说明（为何甲逐位不变、哪些改动会破坏）。
- [x] B 七问逐答（1 桥接可行性 / 2 薄层 / 3 写盘面 / 4 容差与逐位 / 5 自家方案 / 6 spike / 7 建议）。
- [x] 机器可读 TSV：`waves/RV1-omp-inventory.tsv`（167 行 = 表头 + 166 行）。
- [x] 偏差、没做的、验收清单齐备；无「待填」。
- [x] 自审（`RV1-review.log`，快照 sha256 `816b3ab0`）判 `FAIL / 2 error + 4 minor`；本版逐条修复：§3 组 8 成员/位置（error 1）、`demosaic_box3` 的理由（error 2，改为 mask 显示调试分支）、`rawprepare` 两臂命名（minor 3）、§5.3 的 `cases.jsonl` 归属与 `log`/`CARGO_TARGET_DIR` 两处推断（minor 4/5）、`hotpixels` 归约说明（minor 6）。修复未改计数（166/66/140/26/89/51/46/5 不变）。
